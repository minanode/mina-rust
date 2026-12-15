//! The fast sync from OCaml libp2p peers: the limit on requests per peer, its
//! off position, when the next ledger's accounts are fetched early, and which
//! blocks have their proofs checked early.
use super::{
    webrtc_pipeline_sync_tests::{at, node, pending_rpc_ids, run},
    *,
};
use crate::{
    ledger::LedgerAddress,
    p2p::{
        channels::rpc::{P2pChannelsRpcAction, P2pChannelsRpcState, P2pRpcPipeline, P2pRpcRequest},
        PeerId,
    },
    transition_frontier::{
        candidate::{
            TransitionFrontierCandidateAction as CandidateAction, TransitionFrontierCandidateState,
            TransitionFrontierCandidateStatus,
        },
        sync::ledger::snarked::{
            LedgerAddressQueryPending, PeerRpcState,
            TransitionFrontierSyncLedgerSnarkedAction as SnarkedAction,
            TransitionFrontierSyncLedgerSnarkedService,
        },
        SnarkedLedgerPrefetch, TransitionFrontierAction,
    },
};
use redux::{ActionMeta, EnablingCondition};

fn set_limit(state: &mut crate::State, max: usize) {
    let p2p = state.p2p.ready_mut().unwrap();
    p2p.config.limits = p2p.config.limits.with_sync_requests_per_peer(Some(max));
}

fn pipeline(state: &mut crate::State, peer: PeerId) -> &mut P2pRpcPipeline {
    &mut state
        .p2p
        .ready_mut()
        .unwrap()
        .get_ready_peer_mut(&peer)
        .unwrap()
        .channels
        .rpc_pipeline
}

fn snarked(state: &mut crate::State) -> &mut TransitionFrontierSyncLedgerSnarkedState {
    state
        .transition_frontier
        .sync
        .ledger_mut()
        .unwrap()
        .snarked_mut()
        .unwrap()
}

fn confirm(state: &mut crate::State, peer: PeerId) {
    let TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
        confirmed_peers, ..
    } = snarked(state)
    else {
        panic!("not syncing addresses");
    };
    confirmed_peers.insert(peer);
}

/// An OCaml peer gets as many ledger queries at once as the limit allows.
/// Where the limit is applied is tested in `mina-p2p`'s `recovery.rs`.
#[test]
fn an_ocaml_peer_gets_no_more_requests_than_the_limit() {
    for max in [40, 16, 3, 1] {
        let (mut state, peer) = node(true, 64);
        pipeline(&mut state, peer).set_ocaml_peer();
        pipeline(&mut state, peer).cap_libp2p(crate::p2p::Limit::Some(max));
        confirm(&mut state, peer);
        run(&mut state, SnarkedAction::PeersQuery, at(0));
        assert_eq!(pending_rpc_ids(&state, &peer).len(), max);
        let channels = &state.p2p.get_ready_peer(&peer).unwrap().channels;
        assert_eq!(channels.sync_request_room(), 0);
        assert!(!channels.can_send_sync_request());
    }
}

/// A better tip on a parent we lack needs a chain proof, and the only peer
/// still owes us ledger answers. It is asked as soon as its slot is free,
/// beside the pipelined queries, and only counts as asked once the request
/// went out: no peer is asked twice for one block.
#[test]
fn a_chain_proof_is_asked_for_beside_pipelined_ledger_queries() {
    for ocaml in [false, true] {
        let (mut state, peer) = node(true, 64);
        if ocaml {
            pipeline(&mut state, peer).set_ocaml_peer();
            confirm(&mut state, peer);
        }
        let now = at(1_000);
        run(&mut state, SnarkedAction::PeersQuery, now);
        let limit = pipeline(&mut state, peer).peer_limit;
        assert_eq!(pending_rpc_ids(&state, &peer).len(), limit);

        let mut template = template_block();
        let consensus = &mut template.header.protocol_state.body.consensus_state;
        consensus.blockchain_length = consensus
            .blockchain_length
            .as_u32()
            .saturating_add(2)
            .into();
        let missing = block(&template, 101, None, 7);
        let better = block(&template, 102, Some(&missing), 7);
        let mut candidates = serde_json::to_value(&state.transition_frontier.candidates).unwrap();
        candidates["ordered"] = serde_json::json!([TransitionFrontierCandidateState {
            block: better,
            status: TransitionFrontierCandidateStatus::SnarkVerifySuccess { time: at(0) },
            chain_proof: None,
            chain_proof_asked: Default::default(),
        }]);
        state.transition_frontier.candidates = serde_json::from_value(candidates).unwrap();

        let asked = |state: &crate::State| {
            let candidates = &state.transition_frontier.candidates;
            !candidates
                .best_verified()
                .unwrap()
                .chain_proof_asked
                .is_empty()
        };
        let slot_has_best_tip_request = |state: &crate::State| {
            let channels = &state.p2p.get_ready_peer(&peer).unwrap().channels;
            let request = channels.rpc.pending_local_rpc();
            matches!(request, Some(P2pRpcRequest::BestTipWithProof))
        };

        // Nothing to ask with while the slot is taken.
        run(&mut state, CandidateAction::ChainProofPeersQuery, now);
        assert!(!asked(&state) && !slot_has_best_tip_request(&state));

        // The slot's query is answered first, the others still wait.
        let first = P2pChannelsRpcAction::ResponseReceived {
            peer_id: peer,
            id: 0,
            response: None,
        };
        run(&mut state, first, now);
        assert_eq!(pipeline(&mut state, peer).requests.len(), limit - 1);
        assert!(slot_has_best_tip_request(&state), "ocaml: {ocaml}");
        assert!(asked(&state));
        // No more ledger queries until the best tip is in.
        let channels = &state.p2p.get_ready_peer(&peer).unwrap().channels;
        assert_eq!(channels.unanswered_rpc_ids().count(), limit);
        assert!(!channels.can_send_sync_request());
    }
}

/// The limit is for libp2p peers. A WebRTC relay gets as many as it
/// advertised.
#[test]
fn the_limit_leaves_webrtc_peers_alone() {
    let (mut state, peer) = node(false, 0);
    set_limit(&mut state, 1);
    state
        .p2p
        .ready_mut()
        .unwrap()
        .get_ready_peer_mut(&peer)
        .unwrap()
        .channels
        .rpc = P2pChannelsRpcState::Pending { time: at(0) };
    run(
        &mut state,
        P2pChannelsRpcAction::Ready { peer_id: peer },
        at(1),
    );
    assert!(pipeline(&mut state, peer).enabled);
    assert_eq!(pipeline(&mut state, peer).peer_limit, 5);
}

/// A ledger recovery starts the sync again, often for the same root. The
/// peers asked early before it are not asked early again.
#[test]
fn a_ledger_recovery_keeps_which_peers_were_asked_early() {
    let (mut state, peer) = node(true, 0);
    let root = state
        .transition_frontier
        .sync
        .root_block()
        .unwrap()
        .hash()
        .clone();
    let early = TransitionFrontierAction::PrefetchStagedPartsPending {
        block_hash: root.clone(),
        peer_id: peer,
        rpc_id: 1,
        is_streaming: false,
    };
    run(&mut state, early, at(0));
    let recovery = TransitionFrontierAction::LedgerRecovery {
        block_hash: root.clone(),
        error: "test".to_owned(),
    };
    run(&mut state, recovery, at(20));
    let prefetch = &state.transition_frontier.prefetch;
    assert!(prefetch.staged_parts_in_flight.is_empty());
    assert!(!prefetch.may_ask_staged_early(&peer, &root, at(50)));
}

/// At 1 nothing is fetched early, and a slow answer isn't asked for a second
/// time before it is overdue.
#[test]
fn one_request_per_peer_turns_the_fast_sync_off() {
    for (max, fast) in [(40, true), (16, true), (2, true), (1, false)] {
        let (mut state, slow) = node(true, 1);
        set_limit(&mut state, max);
        let action = crate::Action::from(TransitionFrontierAction::PrefetchPoll);
        assert_eq!(action.is_enabled(&state, at(0)), fast);

        // One peer has the last address, and another one is idle.
        run(&mut state, SnarkedAction::PeersQuery, at(0));
        assert_eq!(pending_rpc_ids(&state, &slow).len(), 1);
        let idle = PeerId::from_bytes([95; 32]);
        let peers = &mut state.p2p.ready_mut().unwrap().peers;
        let (_, other) = node(true, 0)
            .0
            .p2p
            .ready_mut()
            .unwrap()
            .peers
            .pop_first()
            .unwrap();
        peers.insert(idle, other);
        confirm(&mut state, idle);
        run(&mut state, SnarkedAction::PeersQuery, at(1));
        assert_eq!(pending_rpc_ids(&state, &idle).len(), usize::from(fast));
    }
}

/// At 1 accounts are set before the next action, as before the fast sync.
#[test]
fn one_request_per_peer_sets_accounts_in_turn() {
    #[derive(Default)]
    struct Service {
        in_turn: std::cell::Cell<usize>,
        off_thread: std::cell::Cell<usize>,
    }
    impl redux::Service for Service {}
    impl redux::TimeService for Service {
        fn monotonic_time(&mut self) -> redux::Instant {
            redux::Instant::now()
        }
    }
    type Accounts = Vec<mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2>;
    impl TransitionFrontierSyncLedgerSnarkedService for Service {
        fn contains_snarked_ledger(&self, _: &LedgerHash) -> bool {
            unreachable!()
        }
        fn copy_snarked_ledger_contents_for_sync(
            &self,
            _: Vec<LedgerHash>,
            _: LedgerHash,
            _: bool,
        ) -> Result<bool, String> {
            unreachable!()
        }
        fn compute_snarked_ledger_hashes(&self, _: &LedgerHash) -> Result<(), String> {
            unreachable!()
        }
        fn child_hashes_get(
            &self,
            _: LedgerHash,
            _: &LedgerAddress,
            _: usize,
        ) -> Result<Vec<LedgerHash>, String> {
            unreachable!()
        }
        fn accounts_set(
            &self,
            _: LedgerHash,
            _: &LedgerAddress,
            _: &LedgerHash,
            _: Accounts,
        ) -> Result<LedgerHash, String> {
            self.in_turn.set(self.in_turn.get() + 1);
            Err("refused".to_owned())
        }
        fn accounts_set_async(
            &self,
            _: LedgerHash,
            _: &LedgerAddress,
            _: &LedgerHash,
            _: Accounts,
            _: PeerId,
        ) -> Option<Result<LedgerHash, String>> {
            self.off_thread.set(self.off_thread.get() + 1);
            None
        }
    }

    for (max, in_turn, off_thread) in [(40, 0, 1), (1, 1, 0)] {
        let (mut state, sender) = node(true, 1);
        set_limit(&mut state, max);
        run(&mut state, SnarkedAction::PeersQuery, at(0));
        let mut store = redux::Store::new(
            crate::reducer,
            |_, _| {},
            Service::default(),
            redux::SystemTime::UNIX_EPOCH,
            state,
        );
        SnarkedAction::ChildAccountsReceived {
            address: LedgerAddress::first(29),
            accounts: vec![],
            sender,
        }
        .effects(&ActionMeta::zero_custom(at(1)), &mut store);
        assert_eq!(store.service.in_turn.get(), in_turn);
        assert_eq!(store.service.off_thread.get(), off_thread);
    }
}

/// The accounts that differ between the active ledger and the next one are
/// fetched early. Which those are is only known once all the active
/// ledger's hashes are in: before that, subtrees they share look different
/// too, and would be downloaded for nothing.
#[test]
fn the_next_ledgers_accounts_wait_for_all_the_active_ledgers_hashes() {
    let (mut state, peer) = node(true, 0);
    let active = snarked(&mut state).ledger_hash().clone();
    let next = {
        let sync = &state.transition_frontier.sync;
        let next_epoch = sync.best_tip().unwrap().next_epoch_ledger_hash();
        let root = sync.root_block().unwrap().snarked_ledger_hash();
        if *next_epoch != active {
            next_epoch.clone()
        } else {
            root.clone()
        }
    };
    assert_ne!(active, next);

    let same = LedgerAddress::first(29);
    let changed = same.next().unwrap();
    let (a, b, c) = (ledger_hash(1), ledger_hash(2), ledger_hash(3));
    state.transition_frontier.prefetch.snarked.insert(
        next.clone(),
        SnarkedLedgerPrefetch {
            hashes_complete: true,
            leaf_hashes: [(same.clone(), a.clone()), (changed.clone(), c.clone())].into(),
            ..Default::default()
        },
    );

    // The hash of `changed` is in; the query that covers `same` isn't
    // answered yet.
    state
        .transition_frontier
        .prefetch
        .active_snarked_leaf_hashes = (Some(active.clone()), [(changed.clone(), b.clone())].into());
    let hash_query = LedgerAddress::first(20);
    let TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
        pending_addresses, ..
    } = snarked(&mut state)
    else {
        panic!("not syncing addresses");
    };
    pending_addresses.insert(
        hash_query.clone(),
        LedgerAddressQueryPending {
            time: at(0),
            expected_hash: ledger_hash(9),
            attempts: [(
                peer,
                PeerRpcState::Pending {
                    time: at(0),
                    rpc_id: 1,
                },
            )]
            .into(),
        },
    );
    run(&mut state, TransitionFrontierAction::PrefetchPoll, at(1));
    let prefetch = &state.transition_frontier.prefetch.snarked[&next];
    assert!(!prefetch.acct_queue_seeded);
    assert!(prefetch.acct_queue.is_empty());

    // Answered: only the subtree that differs is asked for.
    let TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
        pending_addresses, ..
    } = snarked(&mut state)
    else {
        panic!("not syncing addresses");
    };
    pending_addresses.remove(&hash_query);
    state
        .transition_frontier
        .prefetch
        .active_snarked_leaf_hashes
        .1
        .insert(same, a);
    run(&mut state, TransitionFrontierAction::PrefetchPoll, at(2));
    let prefetch = &state.transition_frontier.prefetch.snarked[&next];
    assert!(prefetch.acct_queue_seeded);
    assert_eq!(prefetch.acct_queue, [(changed, c)].into());
}

/// The proofs of the last five blocks are checked early, as the sync checks
/// no others. Not those of the block next to apply: the apply checks them.
#[test]
fn proofs_are_checked_early_for_the_last_blocks_but_not_the_next() {
    use crate::transition_frontier::sync::TransitionFrontierSyncBlockState as BlockState;

    let mut blocks = vec![];
    for height in 100..=107 {
        let mut template = template_block();
        let consensus = &mut template.header.protocol_state.body.consensus_state;
        consensus.blockchain_length = height.into();
        blocks.push(block(&template, height.into(), blocks.last(), 7));
    }
    let sync = |applied: usize| TransitionFrontierSyncState::BlocksPending {
        time: at(0),
        chain: blocks
            .iter()
            .enumerate()
            .map(|(i, block)| {
                if i < applied {
                    BlockState::ApplySuccess {
                        time: at(0),
                        block: AppliedBlock {
                            block: block.clone(),
                            just_emitted_a_proof: false,
                        },
                    }
                } else {
                    BlockState::FetchSuccess {
                        time: at(0),
                        block: block.clone(),
                    }
                }
            })
            .collect(),
        root_snarked_ledger_updates: Default::default(),
        needed_protocol_states: Default::default(),
    };
    let early = |applied| -> Vec<u32> {
        let sync = sync(applied);
        blocks[applied..]
            .iter()
            .filter(|b| sync.may_check_proofs_early(b))
            .map(|b| b.height())
            .collect()
    };
    assert_eq!(early(1), [103, 104, 105, 106, 107]);
    assert_eq!(early(3), [104, 105, 106, 107]);
    assert!(early(7).is_empty());
}
