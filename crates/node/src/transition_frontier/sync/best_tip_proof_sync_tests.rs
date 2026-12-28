//! The proof a peer sends with its best tip must link that tip to its root.
use super::{
    block_contents_sync_tests::{
        drop_status, fail_coinbase, overpay_prover, set_timing, with_its_body_reference,
    },
    webrtc_pipeline_sync_tests::{at, node, run},
    *,
};
use crate::{
    p2p::{
        callbacks::P2pCallbacksAction,
        channels::rpc::{BestTipWithProof, P2pRpcResponse},
    },
    transition_frontier::candidate::{
        TransitionFrontierCandidateState, TransitionFrontierCandidateStatus,
    },
};
use mina_p2p_messages::v2::MinaBaseStateBodyHashStableV1;

/// `block` with its real hash, which the node computes for a peer's blocks.
/// Its frontier has a root and two more blocks.
pub(super) fn hashed(id: u64, parent: Option<&ArcBlockWithHash>, height: u32) -> ArcBlockWithHash {
    let mut template = template_block();
    template.header.protocol_state.body.constants.k = 2.into();
    let consensus = &mut template.header.protocol_state.body.consensus_state;
    let length = consensus.blockchain_length.as_u32();
    consensus.blockchain_length = length.saturating_add(height).into();
    let mut block = (*block(&template, id, parent, 7).block).clone();
    let previous = &block.header.protocol_state.previous_state_hash;
    block.header.delta_block_chain_proof = (previous.clone(), std::iter::empty().collect());
    BlockWithHash::try_new(block.into()).unwrap()
}

pub(super) fn body_hash(block: &ArcBlockWithHash) -> MinaBaseStateBodyHashStableV1 {
    block.header().protocol_state.body.try_hash().unwrap()
}

/// A synced node with a verified candidate that forks from its best chain
/// two blocks back, and the answer of a peer asked for that chain.
pub(super) struct Fork {
    pub(super) state: crate::State,
    pub(super) peer: crate::p2p::PeerId,
    pub(super) chain: Vec<ArcBlockWithHash>,
    pub(super) middle: ArcBlockWithHash,
    pub(super) candidate: ArcBlockWithHash,
}

impl Fork {
    fn new() -> Self {
        Self::with_root(|root| root)
    }

    /// The same, after a change to the root block, which the chains build on.
    fn with_root(change: impl FnOnce(Block) -> Block) -> Self {
        Self::with(change, |middle| middle)
    }

    /// The same, after a change to the root and to the block between it and
    /// the candidate.
    pub(super) fn with(
        root: impl FnOnce(Block) -> Block,
        middle: impl FnOnce(Block) -> Block,
    ) -> Self {
        let changed = |block: ArcBlockWithHash, change: &mut dyn FnMut(Block) -> Block| {
            BlockWithHash::try_new(change((*block.block).clone()).into()).unwrap()
        };
        let (mut change_root, mut change_middle) = (Some(root), Some(middle));
        let (mut state, peer) = node(true, 0);
        state.config.consensus_constants.k = 2;
        let root = changed(hashed(100, None, 0), &mut |b| {
            change_root.take().unwrap()(b)
        });
        let second = hashed(101, Some(&root), 1);
        let third = hashed(102, Some(&second), 2);
        let middle = hashed(201, Some(&root), 1);
        let middle = changed(middle, &mut |b| change_middle.take().unwrap()(b));
        let candidate = hashed(203, Some(&middle), 3);
        let chain = vec![root, second, third];

        state.transition_frontier.best_chain = chain
            .iter()
            .map(|block| AppliedBlock {
                block: block.clone(),
                just_emitted_a_proof: false,
            })
            .collect();
        state.transition_frontier.sync = TransitionFrontierSyncState::Synced { time: at(0) };
        let mut candidates = serde_json::to_value(&state.transition_frontier.candidates).unwrap();
        candidates["ordered"] = serde_json::json!([TransitionFrontierCandidateState {
            block: candidate.clone(),
            status: TransitionFrontierCandidateStatus::SnarkVerifySuccess { time: at(0) },
            chain_proof: None,
            chain_proof_asked: Default::default(),
        }]);
        state.transition_frontier.candidates = serde_json::from_value(candidates).unwrap();

        Self {
            state,
            peer,
            chain,
            middle,
            candidate,
        }
    }

    /// What the node syncs to after the peer's answer.
    fn answer(
        mut self,
        root: &ArcBlockWithHash,
        body_hashes: Vec<MinaBaseStateBodyHashStableV1>,
    ) -> TransitionFrontierSyncState {
        self.send_proof(root, body_hashes);
        self.state.transition_frontier.sync
    }

    pub(super) fn send_proof(
        &mut self,
        root: &ArcBlockWithHash,
        body_hashes: Vec<MinaBaseStateBodyHashStableV1>,
    ) {
        let response = P2pRpcResponse::BestTipWithProof(BestTipWithProof {
            best_tip: self.candidate.block.clone(),
            proof: (body_hashes.into_iter().collect(), root.block.clone()),
        });
        run(
            &mut self.state,
            P2pCallbacksAction::P2pChannelsRpcResponseReceived {
                peer_id: self.peer,
                id: 0,
                response: Some(Box::new(response)),
            },
            at(1),
        );
    }
}

/// The hashes of the blocks being synced, once only blocks are missing.
fn blocks(sync: &TransitionFrontierSyncState) -> Vec<StateHash> {
    match sync {
        TransitionFrontierSyncState::BlocksPending { chain, .. } => {
            chain.iter().map(|b| b.block_hash().clone()).collect()
        }
        _ => vec![],
    }
}

/// An honest proof starts the sync to the candidate through its parent.
#[test]
fn a_linked_best_tip_proof_is_used() {
    let fork = Fork::new();
    let root = fork.chain[0].clone();
    let want = [&root, &fork.middle, &fork.candidate].map(|b| b.hash().clone());
    let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
    assert_eq!(blocks(&fork.answer(&root, hashes)), want);
}

/// A proof that leaves out the blocks between is refused, as OCaml hashes the
/// list from the root to the tip. Used, it would have the candidate applied
/// on a block that isn't its parent, and so blacklisted.
#[test]
fn a_best_tip_proof_with_an_unlinked_root_is_ignored() {
    for index in 0..3 {
        for with_tip in [false, true] {
            let fork = Fork::new();
            let root = fork.chain[index].clone();
            let hashes = match with_tip {
                true => vec![body_hash(&fork.candidate)],
                false => vec![],
            };
            let sync = fork.answer(&root, hashes);
            assert!(sync.is_synced(), "{index} {with_tip}: {:?}", blocks(&sync));
        }
    }
    // The wrong body hash for the tip.
    let fork = Fork::new();
    let root = fork.chain[0].clone();
    let hashes = vec![body_hash(&fork.middle), body_hash(&root)];
    assert!(fork.answer(&root, hashes).is_synced());
}

/// A root closer to the tip than k blocks is refused unless it's the genesis
/// block, as in OCaml. With the tip as its own root, the node would apply the
/// tip on top of itself.
#[test]
fn a_best_tip_proof_with_a_later_root_is_ignored() {
    let fork = Fork::new();
    let (parent, tip) = (fork.middle.clone(), fork.candidate.clone());
    assert!(fork.answer(&parent, vec![body_hash(&tip)]).is_synced());
    assert!(Fork::new().answer(&tip, vec![]).is_synced());
}

/// The root's hash doesn't cover its body, nor its proof of the blocks before
/// it. The node may apply the root, so another peer is asked if either is
/// wrong, as for a block fetched on its own.
#[test]
fn a_best_tip_proof_with_a_changed_root_block_is_ignored() {
    let changes: [fn(&mut Block); 3] = [
        |root| {
            let commands = &mut root.body.staged_ledger_diff.diff.0.commands;
            commands.pop_back().expect("a command");
        },
        |root| root.header.delta_block_chain_proof.0 = StateHash::from_fp(Fp::from(1)),
        |root| root.header.current_protocol_version.transaction = 0.into(),
    ];
    for (i, change) in changes.into_iter().enumerate() {
        let fork = Fork::new();
        let honest = fork.chain[0].clone();
        let mut root = (*honest.block).clone();
        change(&mut root);
        let root = BlockWithHash::try_new(root.into()).unwrap();
        assert_eq!(root.hash(), honest.hash());
        let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
        assert!(fork.answer(&root, hashes).is_synced(), "change {i}");
    }
}

/// Nor is a root used that holds what no block may hold.
#[test]
fn a_best_tip_proof_with_an_ill_formed_root_block_is_ignored() {
    let is_used = |change: fn(&mut Block)| {
        let mut fork = Fork::with_root(|mut root| {
            change(&mut root);
            with_its_body_reference(root)
        });
        let root = fork.chain[0].clone();
        let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
        fork.send_proof(&root, hashes);
        // No other peer has a valid root for the candidate, which must not
        // hide the best of the other candidates.
        let is_used = !fork.state.transition_frontier.sync.is_synced();
        let candidates = &fork.state.transition_frontier.candidates;
        assert_eq!(candidates.best_verified_block().is_some(), is_used);
        is_used
    };
    assert!(is_used(|_| ()));
    assert!(!is_used(set_timing));
    // The root is never applied, which would refuse these.
    assert!(!is_used(drop_status));
    assert!(!is_used(overpay_prover));
    // Nor is this one, but OCaml accepts it in a root.
    assert!(is_used(fail_coinbase));
}

fn genesis(mut root: Block) -> Block {
    let fork = mina_core::constants::constraint_constants().fork.as_ref();
    let height = fork.map_or(1, |fork| fork.blockchain_length + 1);
    let consensus = &mut root.header.protocol_state.body.consensus_state;
    consensus.blockchain_length = height.into();
    root
}

/// The tip is two blocks after the root. A root k blocks before the tip is
/// used, and the genesis block if it's closer. From a tip more than k blocks
/// after genesis, no peer has the blocks that such a list leads through.
#[test]
fn a_best_tip_proof_is_no_longer_than_k_blocks() {
    let is_used = |k: u32, root: fn(Block) -> Block| {
        let mut fork = Fork::with_root(root);
        fork.state.config.consensus_constants.k = k;
        let root = fork.chain[0].clone();
        let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
        !fork.answer(&root, hashes).is_synced()
    };
    let used_with = |root| [1, 2, 3].map(|k| is_used(k, root));
    assert_eq!(used_with(genesis), [false, true, true]);
    assert_eq!(used_with(|root| root), [false, true, false]);
}

/// The genesis block's delta proof isn't made as other blocks' are, but its
/// body is the header's.
#[test]
fn a_genesis_root_has_its_contents_checked_too() {
    let answer = |change: fn(&mut Block)| {
        let fork = Fork::with_root(genesis);
        let mut root = (*fork.chain[0].block).clone();
        change(&mut root);
        let root = BlockWithHash::try_new(root.into()).unwrap();
        assert!(root.is_genesis());
        assert_eq!(root.hash(), fork.chain[0].hash());
        let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
        fork.answer(&root, hashes).is_synced()
    };
    assert!(!answer(
        |root| root.header.delta_block_chain_proof.0 = StateHash::from_fp(Fp::from(1))
    ));
    assert!(answer(set_timing));
}
