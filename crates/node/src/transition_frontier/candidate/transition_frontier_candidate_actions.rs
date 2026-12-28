use mina_core::{
    block::{prevalidate::BlockPrevalidationError, ArcBlockWithHash},
    consensus::consensus_take,
    ActionEvent,
};
use mina_p2p_messages::v2::StateHash;
use mina_snark::block_verify::SnarkBlockVerifyError;
use serde::{Deserialize, Serialize};

use crate::{
    p2p::{channels::rpc::P2pRpcRequest, PeerId},
    snark::block_verify::SnarkBlockVerifyId,
};

pub type TransitionFrontierCandidateActionWithMeta =
    redux::ActionWithMeta<TransitionFrontierCandidateAction>;
pub type TransitionFrontierCandidateActionWithMetaRef<'a> =
    redux::ActionWithMeta<&'a TransitionFrontierCandidateAction>;

// NOTE: `debug(hash)` must be used instead of `display(hash)` because
// for some reason the later breaks CI. `hash = display(&hash)` works too.
#[derive(Serialize, Deserialize, Debug, Clone, ActionEvent)]
#[action_event(level = debug, fields(debug(hash), debug(error)))]
pub enum TransitionFrontierCandidateAction {
    P2pBestTipUpdate {
        best_tip: ArcBlockWithHash,
    },
    BlockReceived {
        block: ArcBlockWithHash,
        chain_proof: Option<(Vec<StateHash>, ArcBlockWithHash)>,
    },
    BlockPrevalidateSuccess {
        hash: StateHash,
    },
    BlockPrevalidateError {
        hash: StateHash,
        error: BlockPrevalidationError,
    },
    BlockChainProofUpdate {
        hash: StateHash,
        chain_proof: (Vec<StateHash>, ArcBlockWithHash),
    },
    /// The root of this candidate's chain breaks a rule, whoever sends it.
    #[action_event(level = warn)]
    BlockChainRootInvalid {
        hash: StateHash,
        chain_proof: (Vec<StateHash>, ArcBlockWithHash),
    },
    BlockSnarkVerifyPending {
        req_id: SnarkBlockVerifyId,
        hash: StateHash,
    },
    #[action_event(level = debug)]
    BlockSnarkVerifySuccess {
        hash: StateHash,
        req_id: SnarkBlockVerifyId,
    },
    #[action_event(level = warn)]
    BlockSnarkVerifyError {
        hash: StateHash,
        req_id: SnarkBlockVerifyId,
        error: SnarkBlockVerifyError,
    },
    TransitionFrontierSyncTargetUpdate,
    /// Ask a peer for the chain proof of the best verified candidate, if it
    /// needs one (`chain_proof_wanted`). Peers that advertised the candidate
    /// as their best tip go first; others once none of those is left to ask,
    /// or after `CHAIN_PROOF_ADVERTISER_WAIT` if those left are busy or out
    /// of budget. Each peer is asked once per candidate, one at a time,
    /// within its best tip budget.
    ///
    /// Dispatched when the candidate is verified, on every `CheckTimeouts`,
    /// and when a peer's RPC slot frees up, before the answer's own
    /// follow-ups ask the next ledger or block query of it, so that the proof
    /// doesn't wait behind them.
    ChainProofPeersQuery,
    #[action_event(level = debug, fields(hash = display(hash), peer_id = display(peer_id)))]
    ChainProofPeerQueryInit {
        hash: StateHash,
        peer_id: PeerId,
    },
    Prune {
        best_tip: ArcBlockWithHash,
    },
}

impl redux::EnablingCondition<crate::State> for TransitionFrontierCandidateAction {
    fn is_enabled(&self, state: &crate::State, time: redux::Timestamp) -> bool {
        match self {
            TransitionFrontierCandidateAction::P2pBestTipUpdate { .. } => true,
            TransitionFrontierCandidateAction::BlockReceived { block, .. } => {
                let candidates = &state.transition_frontier.candidates;
                !block.is_genesis()
                    && !candidates.contains(block.hash())
                    && !candidates.is_proof_invalid(&block.proof_digest())
            }
            TransitionFrontierCandidateAction::BlockPrevalidateSuccess { hash }
            | TransitionFrontierCandidateAction::BlockPrevalidateError { hash, .. } => state
                .transition_frontier
                .candidates
                .get(hash)
                .is_some_and(|block| block.status.is_received()),
            TransitionFrontierCandidateAction::BlockChainProofUpdate { hash, .. } => state
                .transition_frontier
                .candidates
                .is_chain_proof_needed(hash),
            // Anyone can make up a chain for a tip whose proof isn't verified.
            // Once it is, its chain is asked for again.
            TransitionFrontierCandidateAction::BlockChainRootInvalid { hash, .. } => state
                .transition_frontier
                .candidates
                .get(hash)
                .is_some_and(|s| s.chain_proof.is_none() && s.status.is_snark_verify_success()),
            TransitionFrontierCandidateAction::BlockSnarkVerifyPending { req_id, hash } => {
                state
                    .transition_frontier
                    .candidates
                    .get(hash)
                    .is_some_and(|block| block.status.is_prevalidated())
                    && state.snark.block_verify.jobs.contains(*req_id)
            }
            // The result is of the copy that was verified. That one may have
            // been pruned, and another with the same hash be a candidate now.
            TransitionFrontierCandidateAction::BlockSnarkVerifySuccess { hash, req_id }
            | TransitionFrontierCandidateAction::BlockSnarkVerifyError { hash, req_id, .. } => {
                state
                    .transition_frontier
                    .candidates
                    .get(hash)
                    .is_some_and(|block| block.status.is_snark_verify_pending(*req_id))
            }
            TransitionFrontierCandidateAction::TransitionFrontierSyncTargetUpdate => {
                let Some(best_candidate) =
                    state.transition_frontier.candidates.best_verified_block()
                else {
                    return false;
                };
                // do not need to update transition frontier sync target.
                if IntoIterator::into_iter([
                    state.transition_frontier.best_tip(),
                    state.transition_frontier.sync.best_tip(),
                ])
                .flatten()
                .any(|b| {
                    b.hash() == best_candidate.hash()
                        || !consensus_take(
                            b.consensus_state(),
                            best_candidate.consensus_state(),
                            b.hash(),
                            best_candidate.hash(),
                        )
                }) {
                    return false;
                }

                // has enough data
                state
                    .transition_frontier
                    .candidates
                    .best_verified_block_chain_proof(&state.transition_frontier)
                    .is_some()
            }
            TransitionFrontierCandidateAction::ChainProofPeersQuery => state
                .transition_frontier
                .candidates
                .chain_proof_wanted(&state.transition_frontier)
                .is_some(),
            TransitionFrontierCandidateAction::ChainProofPeerQueryInit { hash, peer_id } => {
                let Some(candidate) = state
                    .transition_frontier
                    .candidates
                    .chain_proof_wanted(&state.transition_frontier)
                else {
                    return false;
                };
                let Some(p2p) = state.p2p.ready() else {
                    return false;
                };
                candidate.block.hash() == hash
                    && !candidate.chain_proof_asked.contains(peer_id)
                    // As for the request itself: the peer counts as asked
                    // from here on, so it has to go out.
                    && p2p.get_ready_peer(peer_id).is_some_and(|p| {
                        p.channels
                            .can_send_rpc(&P2pRpcRequest::BestTipWithProof)
                    })
                    && p2p.is_best_tip_request_within_budget(peer_id, time)
            }
            TransitionFrontierCandidateAction::Prune { .. } => true,
        }
    }
}

impl From<TransitionFrontierCandidateAction> for crate::Action {
    fn from(value: TransitionFrontierCandidateAction) -> Self {
        Self::TransitionFrontier(crate::TransitionFrontierAction::Candidate(value))
    }
}
