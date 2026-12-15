use super::{
    nearest_peer_sync_tests::{add_peer, at_ms, near, run},
    staged_split_sync_tests::{local_rpc, other, staged_node},
    *,
};
use crate::{
    p2p::{
        channels::{
            rpc::{P2pChannelsRpcAction, P2pRpcRequest},
            streaming_rpc::{P2pChannelsStreamingRpcAction, P2pStreamingRpcRequest},
        },
        P2pPeerStatusReady,
    },
    transition_frontier::{
        sync::{
            ledger::staged::TransitionFrontierSyncLedgerStagedAction as Staged,
            TransitionFrontierSyncAction as Sync,
        },
        TransitionFrontierAction as Frontier,
    },
};
use mina_p2p_messages::v2::MinaLedgerSyncLedgerQueryStableV1::NumAccounts;
use redux::EnablingCondition;

fn before_staged_adoption() -> (crate::State, ArcBlockWithHash) {
    let mut state = staged_node(2, true);
    let sync = &mut state.transition_frontier.sync;
    let root = sync.root_block().unwrap().clone();
    *sync.ledger_mut().unwrap() = TransitionFrontierSyncLedgerSnarkedState::Success {
        time: at_ms(0),
        target: SyncLedgerTarget::root(&root),
    }
    .into();
    (state, root)
}

fn near_peer(state: &mut crate::State) -> &mut P2pPeerStatusReady {
    state
        .p2p
        .ready_mut()
        .unwrap()
        .get_ready_peer_mut(&near())
        .unwrap()
}

fn send_rpc(state: &mut crate::State, id: u64, request: P2pRpcRequest, ms: u64) {
    run(
        state,
        P2pChannelsRpcAction::RequestSend {
            peer_id: near(),
            id,
            request: Box::new(request),
            on_init: None,
        },
        at_ms(ms),
    );
}

#[test]
fn staged_adoption_requires_the_original_connection_and_target() {
    let (mut base, root) = before_staged_adoption();
    run(
        &mut base,
        Frontier::PrefetchStagedPartsPending {
            block_hash: root.hash().clone(),
            peer_id: near(),
            rpc_id: 0,
            is_streaming: false,
        },
        at_ms(100),
    );

    let requested = P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(root.hash().clone());
    let wrong_root = block(&template_block(), 101, None, 7);
    for (connected_at, request, adopt) in [
        (0, requested.clone(), true),
        (200, requested, false),
        (
            0,
            P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(wrong_root.hash().clone()),
            false,
        ),
        (
            200,
            P2pRpcRequest::LedgerQuery(root.snarked_ledger_hash().clone(), NumAccounts),
            false,
        ),
    ] {
        let mut state = base.clone();
        add_peer(&mut state, near(), true, &root, None);
        near_peer(&mut state).connected_since = at_ms(connected_at);
        send_rpc(&mut state, 0, request, connected_at.max(100));
        run(&mut state, Staged::PartsFetchPending, at_ms(300));
        let staged = state
            .transition_frontier
            .sync
            .ledger()
            .unwrap()
            .staged()
            .unwrap();
        assert_eq!(staged.parts_fetch_rpc_id(&near()), adopt.then_some(0));
    }
}

/// A node prefetching a block (RPC 0) and a snarked-ledger query (RPC 1) from
/// a WebRTC relay, both sent at 100 ms.
fn webrtc_block_and_ledger_prefetch() -> (crate::State, ArcBlockWithHash) {
    let (mut state, root) = before_staged_adoption();
    let ledger = root.snarked_ledger_hash().clone();
    let TransitionFrontierSyncState::RootLedgerPending(mut sub) = state.transition_frontier.sync
    else {
        unreachable!()
    };
    sub.ledger = TransitionFrontierSyncLedgerSnarkedState::pending(
        at_ms(0),
        SyncLedgerTarget::staking_epoch(&root),
    )
    .into();
    state.transition_frontier.sync = TransitionFrontierSyncState::StakingLedgerPending(sub);
    send_rpc(
        &mut state,
        0,
        P2pRpcRequest::Block(root.hash().clone()),
        100,
    );
    send_rpc(
        &mut state,
        1,
        P2pRpcRequest::LedgerQuery(ledger.clone(), NumAccounts),
        100,
    );
    run(
        &mut state,
        Frontier::PrefetchBlockPending {
            block_hash: root.hash().clone(),
            peer_id: near(),
            rpc_id: 0,
        },
        at_ms(100),
    );
    run(
        &mut state,
        Frontier::PrefetchSnarkedPending {
            ledger_hash: ledger.clone(),
            expected_hash: ledger,
            address: None,
            peer_id: near(),
            rpc_id: 1,
        },
        at_ms(100),
    );
    (state, root)
}

#[test]
fn active_webrtc_prefetch_survives_a_slow_reply_but_expires_on_silence() {
    let (mut state, root) = webrtc_block_and_ledger_prefetch();
    near_peer(&mut state).channels.last_received = at_ms(9_000);
    run(&mut state, Frontier::PrefetchPoll, at_ms(10_000));
    let prefetch = &state.transition_frontier.prefetch;
    assert!(prefetch.blocks_in_flight.contains_key(root.hash()));
    assert!(prefetch.snarked_rpc_index.contains_key(&(near(), 1)));

    // Activity on a replacement connection cannot extend the old requests.
    let mut reconnected = state.clone();
    add_peer(&mut reconnected, near(), false, &root, None);
    near_peer(&mut reconnected).connected_since = at_ms(10_001);
    for id in 0..2 {
        send_rpc(
            &mut reconnected,
            id,
            P2pRpcRequest::Block(root.hash().clone()),
            10_001,
        );
    }
    run(&mut reconnected, Frontier::PrefetchPoll, at_ms(10_002));
    let prefetch = &reconnected.transition_frontier.prefetch;
    assert!(prefetch.blocks_in_flight.is_empty());
    assert!(prefetch.snarked_rpc_index.is_empty());

    let mut answered = state.clone();
    run(
        &mut answered,
        Frontier::PrefetchBlockSuccess {
            block: root.clone(),
            peer_id: near(),
            rpc_id: 0,
        },
        at_ms(10_001),
    );
    assert!(answered
        .transition_frontier
        .prefetch
        .blocks_ready
        .contains_key(root.hash()));

    run(&mut state, Frontier::PrefetchPoll, at_ms(13_000));
    let prefetch = &state.transition_frontier.prefetch;
    assert!(prefetch.snarked_rpc_index.is_empty());
    assert!(prefetch.blocks_in_flight.contains_key(root.hash()));
    run(&mut state, Frontier::PrefetchPoll, at_ms(17_000));
    assert!(state
        .transition_frontier
        .prefetch
        .blocks_in_flight
        .is_empty());
}

/// With the transport's timeouts turned off, a relay that keeps sending but
/// never answers still releases the prefetch at the ceiling counted from the
/// send: 60 s for a ledger query, 80 s for a block.
#[test]
fn webrtc_prefetch_expires_at_the_ceiling_with_transport_timeouts_off() {
    let (mut state, root) = webrtc_block_and_ledger_prefetch();
    let timeouts = &mut state.p2p.ready_mut().unwrap().config.timeouts;
    timeouts.block = None;
    timeouts.ledger_query = None;
    let poll = |state: &mut crate::State, ms| {
        near_peer(state).channels.last_received = at_ms(ms - 1);
        run(state, Frontier::PrefetchPoll, at_ms(ms));
    };

    poll(&mut state, 60_000);
    let prefetch = &state.transition_frontier.prefetch;
    assert!(prefetch.blocks_in_flight.contains_key(root.hash()));
    assert!(prefetch.snarked_rpc_index.contains_key(&(near(), 1)));

    poll(&mut state, 60_100);
    let prefetch = &state.transition_frontier.prefetch;
    assert!(prefetch.snarked_rpc_index.is_empty());
    assert!(prefetch.blocks_in_flight.contains_key(root.hash()));

    poll(&mut state, 80_099);
    assert!(state
        .transition_frontier
        .prefetch
        .blocks_in_flight
        .contains_key(root.hash()));
    poll(&mut state, 80_100);
    assert!(state
        .transition_frontier
        .prefetch
        .blocks_in_flight
        .is_empty());
}

#[test]
fn block_handoff_adopts_only_live_requests_for_the_block() {
    let (mut base, root) = before_staged_adoption();
    let missing = block(&template_block(), 101, Some(&root), 7);
    let hash = missing.hash();
    let tip = block(&template_block(), 102, Some(&missing), 7);
    base.transition_frontier.sync = TransitionFrontierSyncState::RootLedgerSuccess {
        time: at_ms(100),
        best_tip: tip,
        root_block: root.clone(),
        root_block_updates: vec![],
        blocks_inbetween: vec![hash.clone()],
        needed_protocol_states: Default::default(),
    };
    // The block is pipelined behind a ledger query.
    base.transition_frontier
        .prefetch
        .blocks_in_flight
        .insert(hash.clone(), (near(), 1, at_ms(100)));
    for (connected_at, requested) in [
        (0, None),
        (200, Some(hash)),
        (0, Some(root.hash())),
        (0, Some(hash)),
    ] {
        let mut state = base.clone();
        if let Some(requested) = requested {
            near_peer(&mut state).connected_since = at_ms(connected_at);
            send_rpc(
                &mut state,
                0,
                P2pRpcRequest::LedgerQuery(root.snarked_ledger_hash().clone(), NumAccounts),
                connected_at.max(100),
            );
            send_rpc(
                &mut state,
                1,
                P2pRpcRequest::Block(requested.clone()),
                connected_at.max(100),
            );
        } else {
            state.p2p.ready_mut().unwrap().peers.remove(&near());
        }
        run(&mut state, Sync::BlocksPending, at_ms(300));
        let adopted = connected_at == 0 && requested == Some(hash);
        assert_eq!(
            state
                .transition_frontier
                .sync
                .block_state(hash)
                .unwrap()
                .is_fetch_pending_from_peer(&near(), 1),
            adopted
        );
        assert_eq!(
            Sync::BlocksPeerQueryInit {
                hash: hash.clone(),
                peer_id: other()
            }
            .is_enabled(&state, at_ms(301)),
            !adopted
        );
    }
}

#[test]
fn retarget_cancels_adopted_streams_only_when_the_staged_target_is_discarded() {
    let (mut state, root) = before_staged_adoption();
    for (peer_id, request) in [
        (
            near(),
            P2pStreamingRpcRequest::StagedLedgerParts(root.hash().clone()),
        ),
        (
            other(),
            P2pStreamingRpcRequest::StagedLedgerPartsFromLast(root.hash().clone()),
        ),
    ] {
        run(
            &mut state,
            P2pChannelsStreamingRpcAction::RequestSend {
                peer_id,
                id: 0,
                request: Box::new(request),
                on_init: None,
            },
            at_ms(100),
        );
        run(
            &mut state,
            Frontier::PrefetchStagedPartsPending {
                peer_id,
                rpc_id: 0,
                block_hash: root.hash().clone(),
                is_streaming: true,
            },
            at_ms(100),
        );
    }
    run(&mut state, Staged::PartsFetchPending, at_ms(200));
    let staged = state
        .transition_frontier
        .sync
        .ledger()
        .unwrap()
        .staged()
        .unwrap();
    assert_eq!(staged.fetch_attempts().unwrap().len(), 2);
    assert!(state
        .transition_frontier
        .prefetch
        .staged_parts_in_flight
        .is_empty());

    let template = template_block();
    let extension = block(&template, 101, Some(&root), 7);
    let fork = block(&template, 102, Some(&root), 7);
    for (new_root, ms, retained) in [(extension, 300, true), (fork, 400, false)] {
        let tip = block(&template, ms, Some(&new_root), 7);
        run(
            &mut state,
            Sync::BestTipUpdate {
                previous_root_snarked_ledger_hash: None,
                best_tip: tip,
                root_block: new_root.clone(),
                blocks_inbetween: vec![],
                on_success: None,
            },
            at_ms(ms),
        );
        for peer in [near(), other()] {
            assert_eq!(local_rpc(&state, &peer), retained.then_some(0));
        }
        if !retained {
            // Each cancelled stream can still have its first reply on the wire.
            for peer_id in [near(), other()] {
                run(
                    &mut state,
                    P2pChannelsStreamingRpcAction::ResponseReceived {
                        peer_id,
                        id: 0,
                        response: None,
                    },
                    at_ms(ms + 1),
                );
            }
            run(&mut state, Staged::PartsFetchPending, at_ms(ms + 1));
            run(&mut state, Staged::PartsPeerFetchInit, at_ms(ms + 2));
            for peer in [near(), other()] {
                let stream = &state
                    .p2p
                    .get_ready_peer(&peer)
                    .unwrap()
                    .channels
                    .streaming_rpc;
                assert_eq!(
                    stream
                        .pending_local_rpc()
                        .unwrap()
                        .staged_ledger_block_hash(),
                    new_root.hash()
                );
            }
        }
    }
}
