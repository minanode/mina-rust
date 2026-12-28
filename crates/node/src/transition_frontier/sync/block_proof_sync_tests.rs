//! A block's hash doesn't cover its proof. A peer can send an honest block
//! with another proof, and the node must still take the honest one.
use mina_core::block::BlockHeader;
use mina_p2p_messages::{binprot::BinProtWrite, gossip::GossipNetMessageV2};

use super::{nearest_peer_sync_tests::initialized_node, webrtc_pipeline_sync_tests::run, *};
use crate::{
    p2p::{
        network::pubsub::{pb, P2pNetworkPubsubMessageCacheMessage},
        P2pPeerState, P2pPeerStatus, P2pPeerStatusReady, PeerId,
    },
    snark::block_verify::{SnarkBlockVerifyAction, SnarkBlockVerifyError, SnarkBlockVerifyId},
    transition_frontier::{
        candidate::TransitionFrontierCandidateAction, genesis::TransitionFrontierGenesisState,
    },
};

/// A synced node, a new block it can take, and when the block is due.
fn node_and_block() -> (crate::State, ArcBlockWithHash, Timestamp) {
    let (mut state, _) = initialized_node();
    let block = BlockWithHash::try_new(Arc::new(template_block())).unwrap();
    let genesis = BlockWithHash {
        hash: block.header().genesis_state_hash().clone(),
        block: block.block.clone(),
    };
    state.transition_frontier.genesis = TransitionFrontierGenesisState::ProveSuccess {
        time: Timestamp::ZERO,
        genesis,
    };
    let now = block.timestamp();
    (state, block, now)
}

/// The same block with a proof that isn't its own, another for each `n`.
fn with_another_proof(block: &ArcBlockWithHash, n: u64) -> ArcBlockWithHash {
    let mut copy = (*block.block).clone();
    let proof = Arc::make_mut(&mut copy.header.protocol_state_proof);
    proof.0.prev_evals.ft_eval1 = Fp::from(n).into();
    let copy = BlockWithHash::try_new(Arc::new(copy)).unwrap();
    assert_eq!(copy.hash(), block.hash());
    assert_ne!(copy.header(), block.header());
    copy
}

/// Adds a peer with this best tip.
fn add_peer(state: &mut crate::State, id: u8, best_tip: &ArcBlockWithHash) {
    let mut ready = P2pPeerStatusReady::new(false, Timestamp::ZERO, &Default::default());
    ready.best_tip = Some(best_tip.clone());
    let peer = P2pPeerState {
        is_libp2p: true,
        dial_opts: None,
        identify: None,
        status: P2pPeerStatus::Ready(Box::new(ready)),
    };
    let peers = &mut state.p2p.ready_mut().unwrap().peers;
    peers.insert(PeerId::from_bytes([id; 32]), peer);
}

fn receive(state: &mut crate::State, block: &ArcBlockWithHash, now: Timestamp) {
    let best_tip = block.clone();
    run(
        state,
        TransitionFrontierCandidateAction::P2pBestTipUpdate { best_tip },
        now,
    );
}

/// The copy whose proof is being verified, if any, and the request.
fn verifying(state: &crate::State) -> Option<(BlockHeader, SnarkBlockVerifyId)> {
    let jobs = state.snark.block_verify.jobs.iter();
    let mut pending = jobs.filter(|(_, job)| job.is_pending());
    let (id, job) = pending.next()?;
    assert!(pending.next().is_none());
    Some((job.block().header_ref().clone(), id))
}

/// Verification of the current candidate fails.
fn fail(state: &mut crate::State, now: Timestamp) {
    let (_, req_id) = verifying(state).unwrap();
    let error = SnarkBlockVerifyError::VerificationFailed;
    run(state, SnarkBlockVerifyAction::Error { req_id, error }, now);
}

#[test]
fn a_block_is_taken_after_a_copy_with_a_bad_proof() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    receive(&mut state, &copy, now);
    fail(&mut state, now);
    assert!(verifying(&state).is_none());

    // The copy isn't verified again, but the block is.
    receive(&mut state, &copy, now);
    assert!(verifying(&state).is_none());
    receive(&mut state, &block, now);
    assert_eq!(&verifying(&state).unwrap().0, block.header());

    let (_, req_id) = verifying(&state).unwrap();
    run(&mut state, SnarkBlockVerifyAction::Success { req_id }, now);
    let candidates = &state.transition_frontier.candidates;
    let verified = candidates.best_verified().unwrap();
    assert_eq!(verified.block.header(), block.header());
}

#[test]
fn a_block_that_came_while_a_bad_copy_was_verified_is_taken() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    receive(&mut state, &copy, now);
    add_peer(&mut state, 1, &copy);
    add_peer(&mut state, 2, &block);
    receive(&mut state, &block, now);
    assert_eq!(&verifying(&state).unwrap().0, copy.header());

    fail(&mut state, now);
    assert_eq!(&verifying(&state).unwrap().0, block.header());

    // Each copy is verified once, however many peers have it.
    fail(&mut state, now);
    assert!(verifying(&state).is_none());
}

/// The peer gossips a copy of the block, after `seqno` others, and it passes
/// prevalidation.
fn gossip(state: &mut crate::State, id: u8, block: &ArcBlockWithHash, seqno: u64, now: Timestamp) {
    let mut bytes = vec![0; 8];
    let content = GossipNetMessageV2::NewState(block.block.clone());
    content.binprot_write(&mut bytes).unwrap();
    let len = bytes.len() as u64 - 8;
    bytes[..8].copy_from_slice(&len.to_le_bytes());
    let message = pb::Message {
        data: Some(bytes),
        seqno: Some(seqno.to_be_bytes().to_vec()),
        ..Default::default()
    };
    let p2p = state.p2p.ready_mut().unwrap();
    let mcache = &mut p2p.network.scheduler.broadcast_state.mcache;
    let peer_id = PeerId::from_bytes([id; 32]);
    let message_id = mcache.put(message.clone(), content, peer_id, now).unwrap();
    let checked = P2pNetworkPubsubMessageCacheMessage::PreValidatedBlockMessage {
        block_hash: block.hash().clone(),
        proof_digest: block.proof_digest(),
        message,
        peer_id,
        time: now,
    };
    mcache.map.insert(message_id, checked);
    add_peer(state, id, block);
}

/// The good copy is gossiped by a peer that then sends another bad one, so it
/// is no peer's best tip. As the message was seen, no other peer's copy of it
/// is looked at.
#[test]
fn a_gossiped_block_is_taken_after_a_copy_with_a_bad_proof() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    receive(&mut state, &copy, now);
    gossip(&mut state, 1, &copy, 0, now);
    gossip(&mut state, 1, &block, 1, now);
    gossip(&mut state, 1, &with_another_proof(&block, 1), 2, now);
    assert_eq!(&verifying(&state).unwrap().0, copy.header());

    // Each copy is verified once.
    let mut verified = vec![];
    for _ in 0..3 {
        verified.push(verifying(&state).unwrap().0);
        fail(&mut state, now);
    }
    assert!(verifying(&state).is_none());
    assert!(verified.contains(block.header()));
}

/// The result of a verification is only of the copy that was verified, which
/// may no longer be a candidate when it comes.
#[test]
fn a_result_is_not_taken_for_another_copy() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    let candidates = |state: &crate::State| {
        let candidates = &state.transition_frontier.candidates;
        let verified = candidates.best_verified().map(|s| s.block.header().clone());
        (candidates.contains(block.hash()), verified)
    };
    let error = SnarkBlockVerifyError::VerificationFailed;

    // A copy is dropped while it's verified, and the other one comes.
    receive(&mut state, &block, now);
    let (_, first) = verifying(&state).unwrap();
    state.transition_frontier.candidates = Default::default();
    receive(&mut state, &copy, now);
    let success = SnarkBlockVerifyAction::Success { req_id: first };
    run(&mut state, success, now);
    assert_eq!(candidates(&state), (true, None));
    fail(&mut state, now);
    assert_eq!(candidates(&state), (false, None));

    // The other way around.
    receive(&mut state, &with_another_proof(&block, 1), now);
    let (_, first) = verifying(&state).unwrap();
    state.transition_frontier.candidates = Default::default();
    receive(&mut state, &block, now);
    let failure = SnarkBlockVerifyAction::Error {
        req_id: first,
        error,
    };
    run(&mut state, failure, now);
    let (header, req_id) = verifying(&state).unwrap();
    assert_eq!(&header, block.header());
    run(&mut state, SnarkBlockVerifyAction::Success { req_id }, now);
    assert_eq!(candidates(&state), (true, Some(block.header().clone())));
}

/// A best tip that a peer sent in an RPC isn't checked when it comes. The hash
/// doesn't cover its delta block chain proof either.
#[test]
fn a_copy_that_fails_prevalidation_does_not_end_the_retry() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    let mut malformed = (*with_another_proof(&block, 1).block).clone();
    malformed.header.delta_block_chain_proof.0 = StateHash::from_fp(Fp::from(1));
    let malformed = BlockWithHash::try_new(Arc::new(malformed)).unwrap();
    assert_eq!(malformed.hash(), block.hash());

    add_peer(&mut state, 1, &malformed);
    receive(&mut state, &copy, now);
    fail(&mut state, now);
    assert!(verifying(&state).is_none());

    add_peer(&mut state, 2, &block);
    receive(&mut state, &with_another_proof(&block, 2), now);
    // Whichever is looked at first.
    for n in 0..8 {
        let (mut state, now) = (state.clone(), now + n);
        fail(&mut state, now);
        assert_eq!(&verifying(&state).unwrap().0, block.header());
    }
}

/// Its body is hashed for the check, so a peer mustn't be able to have that done
/// again with every bad proof.
#[test]
fn a_best_tip_that_fails_prevalidation_is_checked_once() {
    let (mut state, block, now) = node_and_block();
    let mut malformed = (*block.block).clone();
    malformed.header.delta_block_chain_proof.0 = StateHash::from_fp(Fp::from(1));
    let malformed = BlockWithHash::try_new(Arc::new(malformed)).unwrap();
    add_peer(&mut state, 1, &malformed);
    receive(&mut state, &with_another_proof(&block, 0), now);
    fail(&mut state, now);
    assert!(verifying(&state).is_none());

    // The peer isn't asked about this block again, but another one is.
    add_peer(&mut state, 1, &block);
    receive(&mut state, &with_another_proof(&block, 1), now);
    fail(&mut state, now);
    assert!(verifying(&state).is_none());
    add_peer(&mut state, 2, &block);
    receive(&mut state, &with_another_proof(&block, 2), now);
    fail(&mut state, now);
    assert_eq!(&verifying(&state).unwrap().0, block.header());
}

/// A bad copy can be sent at the end of the block's slot, or its verification
/// be held up by others.
#[test]
fn a_block_that_came_in_time_is_taken_after_its_slot() {
    let (state, block, now) = node_and_block();
    let later = now + 600_000_000_000;
    for gossiped in [true, false] {
        let mut state = state.clone();
        receive(&mut state, &with_another_proof(&block, 0), now);
        if gossiped {
            gossip(&mut state, 1, &block, 0, now);
            state.p2p.ready_mut().unwrap().peers.clear();
        } else {
            add_peer(&mut state, 1, &block);
        }
        fail(&mut state, later);
        assert_eq!(&verifying(&state).unwrap().0, block.header());
    }

    // One that comes after its slot is still late.
    let mut state = state.clone();
    receive(&mut state, &block, later);
    assert!(verifying(&state).is_none());
}

/// A peer that sends many bad copies gets as many turns as one that sends the
/// block.
#[test]
fn many_bad_copies_do_not_keep_the_block_waiting() {
    let (mut state, block, now) = node_and_block();
    let copy = with_another_proof(&block, 0);
    receive(&mut state, &copy, now);
    gossip(&mut state, 1, &copy, 0, now);
    for n in 1..30 {
        gossip(&mut state, 1, &with_another_proof(&block, n), n, now);
    }
    gossip(&mut state, 2, &block, 30, now);

    let taken_first = (0..32).filter(|n| {
        let (mut state, now) = (state.clone(), now + *n);
        fail(&mut state, now);
        &verifying(&state).unwrap().0 == block.header()
    });
    // Half of the time. One in 30, if each copy had a turn.
    assert!((10..=22).contains(&taken_first.count()));
}
