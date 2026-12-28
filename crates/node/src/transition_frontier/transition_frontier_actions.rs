use std::{collections::BTreeSet, sync::Arc};

use mina_core::{block::ArcBlockWithHash, ActionEvent};
use mina_p2p_messages::v2::StateHash;
use serde::{Deserialize, Serialize};

use super::{
    candidate::TransitionFrontierCandidateAction,
    genesis::TransitionFrontierGenesisAction,
    genesis_effectful::TransitionFrontierGenesisEffectfulAction,
    persist::TransitionFrontierPersistAction,
    persist_effectful::TransitionFrontierPersistEffectfulAction,
    sync::{SyncError, TransitionFrontierSyncAction, TransitionFrontierSyncState},
};

pub type TransitionFrontierActionWithMeta = redux::ActionWithMeta<TransitionFrontierAction>;
pub type TransitionFrontierActionWithMetaRef<'a> =
    redux::ActionWithMeta<&'a TransitionFrontierAction>;

#[derive(derive_more::From, Serialize, Deserialize, Debug, Clone, ActionEvent)]
pub enum TransitionFrontierAction {
    Genesis(TransitionFrontierGenesisAction),
    GenesisEffect(TransitionFrontierGenesisEffectfulAction),
    /// Inject genesis block into the transition frontier.
    ///
    /// Unless we already have a better block there.
    ///
    /// If this node is block producer, we produce proof for the genesis
    /// block, otherwise we don't need it so we use dummy proof instead.
    #[action_event(level = debug)]
    GenesisInject,
    VerificationRecorded {
        update: Box<crate::verification::VerificationUpdate>,
    },
    #[action_event(level = info)]
    GenesisProvenInject,

    Candidate(TransitionFrontierCandidateAction),
    Sync(TransitionFrontierSyncAction),
    /// The frontier store (R20).
    Persist(TransitionFrontierPersistAction),
    PersistEffect(TransitionFrontierPersistEffectfulAction),
    /// Transition frontier synced.
    Synced {
        /// Required protocol states for root block.
        needed_protocol_states: BTreeSet<StateHash>,
    },
    /// A local ledger fault: quarantine the frontier and bootstrap afresh.
    LedgerRecovery {
        block_hash: StateHash,
        error: String,
    },
    SyncFailed {
        best_tip: ArcBlockWithHash,
        error: SyncError,
    },
    /// Load the genesis ledgers deferred at startup (I5d2), as the restore
    /// from the frontier store didn't replace them and the node bootstraps.
    #[action_event(level = info)]
    GenesisLedgersLoadInit,
    #[action_event(level = info)]
    GenesisLedgersLoadSuccess,
    #[action_event(level = warn, fields(error))]
    GenesisLedgersLoadError {
        error: String,
    },
    /// Speculatively prefetch root staged ledger parts and catch-up blocks
    /// while snarked ledgers are syncing.
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchPoll,
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchStagedPartsPending {
        block_hash: StateHash,
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
        is_streaming: bool,
    },
    #[action_event(level = debug)]
    #[from(ignore)]
    PrefetchStagedPartsSuccess {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
        parts: Arc<crate::p2p::channels::rpc::StagedLedgerAuxAndPendingCoinbases>,
    },
    #[action_event(level = debug)]
    #[from(ignore)]
    PrefetchStagedPartsError {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchBlockPending {
        block_hash: StateHash,
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchBlockSuccess {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
        block: ArcBlockWithHash,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchBlockError {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchSnarkedPending {
        ledger_hash: mina_p2p_messages::v2::LedgerHash,
        address: Option<crate::ledger::LedgerAddress>,
        expected_hash: mina_p2p_messages::v2::LedgerHash,
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchSnarkedSuccess {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
        response: super::sync::ledger::snarked::PeerLedgerQueryResponse,
    },
    #[action_event(level = trace)]
    #[from(ignore)]
    PrefetchSnarkedError {
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    },
    #[action_event(level = debug)]
    #[from(ignore)]
    PrefetchSnarkedAdopt {
        ledger_hash: mina_p2p_messages::v2::LedgerHash,
        num_accounts: u64,
        contents_hash: mina_p2p_messages::v2::LedgerHash,
        dirty_leaves: Vec<(
            crate::ledger::LedgerAddress,
            mina_p2p_messages::v2::LedgerHash,
        )>,
    },
}

impl redux::EnablingCondition<crate::State> for TransitionFrontierAction {
    fn is_enabled(&self, state: &crate::State, time: redux::Timestamp) -> bool {
        match self {
            TransitionFrontierAction::VerificationRecorded { .. } => true,
            TransitionFrontierAction::LedgerRecovery { .. } => true,
            TransitionFrontierAction::Genesis(a) => a.is_enabled(state, time),
            TransitionFrontierAction::GenesisEffect(a) => a.is_enabled(state, time),
            TransitionFrontierAction::GenesisInject => {
                !state.transition_frontier.ledger_recovery_pending()
                    && state.transition_frontier.root().is_none()
                    && state
                        .transition_frontier
                        .genesis
                        .block_with_real_or_dummy_proof()
                        .is_some()
            }
            TransitionFrontierAction::GenesisProvenInject => {
                if state.transition_frontier.ledger_recovery_pending() {
                    return false;
                }
                let Some(genesis) = state.transition_frontier.genesis.proven_block() else {
                    return false;
                };
                state
                    .transition_frontier
                    .root()
                    .is_none_or(|b| b.is_genesis() && !Arc::ptr_eq(&genesis.block, &b.block))
            }
            TransitionFrontierAction::Candidate(a) => a.is_enabled(state, time),
            TransitionFrontierAction::Sync(a) => a.is_enabled(state, time),
            TransitionFrontierAction::Persist(a) => a.is_enabled(state, time),
            TransitionFrontierAction::PersistEffect(a) => a.is_enabled(state, time),
            TransitionFrontierAction::Synced { .. } => matches!(
                state.transition_frontier.sync,
                TransitionFrontierSyncState::CommitSuccess { .. }
            ),
            TransitionFrontierAction::GenesisLedgersLoadInit => {
                state.transition_frontier.genesis_ledgers_needed()
            }
            TransitionFrontierAction::GenesisLedgersLoadSuccess
            | TransitionFrontierAction::GenesisLedgersLoadError { .. } => matches!(
                state.transition_frontier.genesis_ledgers,
                super::GenesisLedgersState::Pending { .. }
            ),
            TransitionFrontierAction::SyncFailed { best_tip, error } => {
                let sync = &state.transition_frontier.sync;
                sync.best_tip().is_some_and(|b| b.hash() == best_tip.hash())
                    && sync
                        .block_state(error.failed_block().hash())
                        .is_some_and(|s| match error {
                            SyncError::BlockInvalid(..) => s.fetch_pending_hash().is_some(),
                            SyncError::BlockApplyFailed(..)
                            | SyncError::RestoredBlockApplyFailed(..) => s.is_apply_error(),
                        })
            }
            TransitionFrontierAction::PrefetchPoll => {
                state.p2p.ready().is_some()
                    && state.p2p.config().limits.fast_sync()
                    && matches!(
                        state.transition_frontier.sync,
                        TransitionFrontierSyncState::StakingLedgerPending(_)
                            | TransitionFrontierSyncState::NextEpochLedgerPending(_)
                            | TransitionFrontierSyncState::RootLedgerPending(_)
                    )
            }
            TransitionFrontierAction::PrefetchStagedPartsPending { .. } => matches!(
                state.transition_frontier.sync,
                TransitionFrontierSyncState::StakingLedgerPending(_)
                    | TransitionFrontierSyncState::NextEpochLedgerPending(_)
                    | TransitionFrontierSyncState::RootLedgerPending(_)
            ),
            TransitionFrontierAction::PrefetchStagedPartsSuccess {
                peer_id, rpc_id, ..
            }
            | TransitionFrontierAction::PrefetchStagedPartsError { peer_id, rpc_id } => state
                .transition_frontier
                .prefetch
                .staged_parts_in_flight
                .iter()
                .any(|in_flight| in_flight.peer_id == *peer_id && in_flight.rpc_id == *rpc_id),
            TransitionFrontierAction::PrefetchBlockPending { .. } => matches!(
                state.transition_frontier.sync,
                TransitionFrontierSyncState::StakingLedgerPending(_)
                    | TransitionFrontierSyncState::NextEpochLedgerPending(_)
                    | TransitionFrontierSyncState::RootLedgerPending(_)
            ),
            TransitionFrontierAction::PrefetchBlockSuccess {
                peer_id, rpc_id, ..
            }
            | TransitionFrontierAction::PrefetchBlockError { peer_id, rpc_id } => state
                .transition_frontier
                .prefetch
                .blocks_in_flight
                .values()
                .any(|(p, id, _)| p == peer_id && id == rpc_id),
            TransitionFrontierAction::PrefetchSnarkedPending { .. } => matches!(
                state.transition_frontier.sync,
                TransitionFrontierSyncState::StakingLedgerPending(_)
                    | TransitionFrontierSyncState::NextEpochLedgerPending(_)
            ),
            TransitionFrontierAction::PrefetchSnarkedSuccess {
                peer_id, rpc_id, ..
            }
            | TransitionFrontierAction::PrefetchSnarkedError { peer_id, rpc_id } => state
                .transition_frontier
                .prefetch
                .has_snarked_rpc(*peer_id, *rpc_id),
            TransitionFrontierAction::PrefetchSnarkedAdopt { ledger_hash, .. } => state
                .transition_frontier
                .sync
                .ledger()
                .and_then(|l| l.snarked())
                .is_some_and(|s| s.is_num_accounts_query_next() && s.ledger_hash() == ledger_hash),
        }
    }
}
