use super::{
    genesis_effectful::TransitionFrontierGenesisEffectfulAction,
    sync::{SyncError, TransitionFrontierSyncState},
    GenesisLedgersState, TransitionFrontierAction, TransitionFrontierActionWithMetaRef,
    TransitionFrontierState,
};
use crate::p2p::channels::rpc::P2pRpcRequest;
use mina_core::block::AppliedBlock;

impl TransitionFrontierState {
    pub fn reducer(
        mut state_context: crate::Substate<Self>,
        action: TransitionFrontierActionWithMetaRef<'_>,
        skip_proof_verification: bool,
    ) {
        let (action, meta) = action.split();
        let staking_accounts =
            staking_accounts_from_webrtc(state_context.unsafe_get_state(), action);
        let Ok(state) = state_context.get_substate_mut() else {
            // TODO: log or propagate
            return;
        };

        // Drop the diff, it's been processed in the effect
        state.chain_diff.take();

        if let Some(accounts) = staking_accounts {
            state
                .prefetch
                .accounts_speed
                .received(accounts, meta.time());
        }

        match action {
            TransitionFrontierAction::VerificationRecorded { .. } => {}
            TransitionFrontierAction::Genesis(a) => {
                super::genesis::TransitionFrontierGenesisState::reducer(
                    mina_core::Substate::from_compatible_substate(state_context),
                    meta.with_action(a),
                    skip_proof_verification,
                )
            }
            TransitionFrontierAction::GenesisEffect(_) => {}
            TransitionFrontierAction::GenesisInject => {
                let Some(genesis) = state.genesis.block_with_real_or_dummy_proof() else {
                    return;
                };
                let genesis = AppliedBlock {
                    block: genesis,
                    just_emitted_a_proof: true,
                };
                state.best_chain = vec![genesis];
                state.sync = TransitionFrontierSyncState::Synced { time: meta.time() };
            }
            TransitionFrontierAction::GenesisProvenInject => {
                let Some(genesis) = state.genesis.proven_block() else {
                    return;
                };
                if let Some(block) = state.best_chain.get_mut(0) {
                    block.block = genesis.clone();
                } else {
                    let genesis = AppliedBlock {
                        block: genesis.clone(),
                        just_emitted_a_proof: true,
                    };
                    state.best_chain = vec![genesis];
                }
                if !state.sync.is_pending() {
                    state.sync = TransitionFrontierSyncState::Synced { time: meta.time() };
                }
            }
            TransitionFrontierAction::Candidate(a) => {
                super::candidate::TransitionFrontierCandidatesState::reducer(
                    mina_core::Substate::from_compatible_substate(state_context),
                    meta.with_action(a),
                );
            }
            TransitionFrontierAction::Sync(a) => {
                use super::sync::{
                    ledger::{
                        staged::TransitionFrontierSyncLedgerStagedAction as Staged,
                        TransitionFrontierSyncLedgerAction as SyncLedger,
                    },
                    PeerBlockFetchError, TransitionFrontierSyncAction as Sync,
                };
                match a {
                    Sync::Init {
                        best_tip,
                        root_block,
                        ..
                    }
                    | Sync::BestTipUpdate {
                        best_tip,
                        root_block,
                        ..
                    } => {
                        let keep = [
                            best_tip.staking_epoch_ledger_hash().clone(),
                            best_tip.next_epoch_ledger_hash().clone(),
                            root_block.snarked_ledger_hash().clone(),
                        ];
                        state.prefetch.retain_snarked_targets(&keep);
                        if state
                            .prefetch
                            .staged_parts_ready
                            .as_ref()
                            .is_some_and(|r| r.block_hash != *root_block.hash())
                        {
                            state.prefetch.staged_parts_ready = None;
                        }
                        state.prefetch.prune_dead_validated_bodies();
                    }
                    Sync::BlocksPeerQueryError {
                        peer_id,
                        rpc_id,
                        error,
                    } => {
                        // A local proof read failure is not the peer's: up
                        // to a bound, it doesn't back the peer off (BP-SAFE).
                        let hash = matches!(error, PeerBlockFetchError::LocalProofUnavailable(_))
                            .then(|| {
                                state
                                    .sync
                                    .blocks_iter()
                                    .find(|b| b.is_fetch_pending_from_peer(peer_id, *rpc_id))
                                    .map(|b| b.block_hash().clone())
                            })
                            .flatten();
                        let spared = hash.is_some_and(|hash| state.block_local_check_failed(&hash));
                        if !spared {
                            state.block_peer_query_failed(*peer_id, meta.time());
                        }
                    }
                    Sync::BlocksPeerQuerySuccess { response, .. } => {
                        state.block_local_check_errors.remove(&response.hash);
                        state.prefetch.mark_body_validated(response);
                    }
                    Sync::Ledger(SyncLedger::Snarked(
                        super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedAction::ChildHashesAccepted {
                            address,
                            hashes,
                            ..
                        },
                    )) => {
                        let levels = hashes.len().trailing_zeros() as usize;
                        let depth = address.length().saturating_add(levels);
                        let accounts_depth = crate::ledger::LEDGER_DEPTH
                            - super::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;
                        if depth == accounts_depth {
                            if let Some(ledger_hash) = state
                                .sync
                                .ledger()
                                .and_then(|l| l.snarked())
                                .map(|s| s.ledger_hash().clone())
                            {
                                let (active_hash, active_leaves) =
                                    &mut state.prefetch.active_snarked_leaf_hashes;
                                if active_hash.as_ref() != Some(&ledger_hash) {
                                    *active_hash = Some(ledger_hash);
                                    active_leaves.clear();
                                }
                                let empty = crate::ledger::ledger_empty_hash_at_depth(depth);
                                for (descendant, hash) in
                                    address.iter_children(depth).zip(hashes.iter())
                                {
                                    if *hash != empty {
                                        active_leaves.insert(descendant, hash.clone());
                                    }
                                }
                            }
                        }
                    }
                    Sync::Ledger(SyncLedger::Staged(staged)) => {
                        // Read before the sync reducer moves on: who sent the
                        // parts it refuses (STAGED-SPLIT).
                        let refused = match staged {
                            Staged::PartsPeerInvalid { sender, .. } => Some(Some(sender)),
                            Staged::ReconstructError { .. } => Some(None),
                            _ => None,
                        };
                        if let Some(sender) = refused {
                            let peers = state
                                .sync
                                .ledger()
                                .and_then(|ledger| ledger.staged())
                                .map(|staged| staged.refused_parts_senders(sender))
                                .unwrap_or_default();
                            state.staged_parts_refused(peers, meta.time());
                        } else if matches!(staged, Staged::Success) {
                            state.staged_parts_refusals.clear();
                        }
                    }
                    _ => {}
                }
                let mut adoption = super::PrefetchedSyncAdoption::default();
                let mut adopt_staged_target = None;
                let best_chain = state.best_chain.clone();
                match a {
                    Sync::BlocksPending => {
                        adoption.blocks_ready = std::mem::take(&mut state.prefetch.blocks_ready);
                        adoption.blocks_in_flight =
                            std::mem::take(&mut state.prefetch.blocks_in_flight);
                        let p2p = &state_context.unsafe_get_state().p2p;
                        adoption
                            .blocks_in_flight
                            .retain(|hash, (peer_id, id, sent)| {
                                let Some(peer) = p2p.get_ready_peer(peer_id) else {
                                    return false;
                                };
                                peer.connected_since <= *sent
                                    && matches!(
                                        peer.channels.unanswered_rpc(*id),
                                        Some(P2pRpcRequest::Block(requested)) if requested == hash
                                    )
                            });
                    }
                    Sync::Ledger(SyncLedger::Staged(Staged::PartsFetchPending)) => {
                        if let Some(target_block_hash) = state
                            .sync
                            .ledger()
                            .and_then(|l| l.snarked())
                            .and_then(|s| s.target().staged.as_ref())
                            .map(|st| st.block_hash.clone())
                        {
                            if state
                                .prefetch
                                .staged_parts_ready
                                .as_ref()
                                .is_some_and(|r| r.block_hash == target_block_hash)
                            {
                                adoption.staged_parts_ready =
                                    state.prefetch.staged_parts_ready.take();
                            } else {
                                adopt_staged_target = Some(target_block_hash);
                            }
                        }
                    }
                    _ => {}
                }
                if let Some(target_block_hash) = adopt_staged_target {
                    let global = state_context.unsafe_get_state();
                    let live_matching: Vec<_> = global
                        .transition_frontier
                        .prefetch
                        .staged_parts_in_flight
                        .iter()
                        .filter(|f| {
                            f.block_hash == target_block_hash
                                && is_staged_prefetch_live(&global.p2p, f)
                        })
                        .cloned()
                        .collect();
                    if let Ok(state) = state_context.get_substate_mut() {
                        state
                            .prefetch
                            .staged_parts_in_flight
                            .retain(|f| f.block_hash != target_block_hash);
                    }
                    adoption.staged_parts_in_flight = live_matching;
                }
                super::sync::TransitionFrontierSyncState::reducer(
                    mina_core::Substate::from_compatible_substate(state_context),
                    meta.with_action(a),
                    &best_chain,
                    adoption,
                );
            }
            TransitionFrontierAction::Persist(a) => {
                let best_chain = state.best_chain.clone();
                let config = state.config.persist.clone();
                super::persist::TransitionFrontierPersistState::reducer(
                    mina_core::Substate::from_compatible_substate(state_context),
                    meta.with_action(a),
                    &best_chain,
                    &config,
                );
            }
            TransitionFrontierAction::PersistEffect(_) => {}
            TransitionFrontierAction::Synced {
                needed_protocol_states: needed_protocol_state_hashes,
            } => {
                let TransitionFrontierSyncState::CommitSuccess {
                    chain,
                    needed_protocol_states,
                    ..
                } = &mut state.sync
                else {
                    return;
                };
                let mut needed_protocol_state_hashes = needed_protocol_state_hashes.clone();
                let new_chain = std::mem::take(chain);
                let needed_protocol_states = std::mem::take(needed_protocol_states);

                state.needed_protocol_states.extend(needed_protocol_states);
                state
                    .needed_protocol_states
                    .retain(|k, _| needed_protocol_state_hashes.remove(k));

                for hash in needed_protocol_state_hashes {
                    let block = state
                        .best_chain
                        .iter()
                        .find(|b| b.hash() == &hash)
                        .or_else(|| new_chain.iter().find(|b| b.hash() == &hash));
                    // TODO(binier): error log instead.
                    let block = block.expect("we lack needed block!");
                    let protocol_state = block.header().protocol_state.clone();
                    state.needed_protocol_states.insert(hash, protocol_state);
                }

                state.blacklist.retain(|_, height| {
                    // prune blocks from black list that can't end up
                    // into transition frontier anymore due to consensus
                    // reasons.
                    let tip = new_chain.last().unwrap();
                    height
                        .checked_add(tip.constants().k.as_u32())
                        .expect("overflow")
                        > tip.height()
                });
                state.chain_diff = state.maybe_make_chain_diff(&new_chain);
                if let Some(root) = new_chain.first() {
                    if let Err(error) = root.cache_proofs() {
                        mina_core::log::inner::warn!("root proof cache: {error}");
                    }
                    state.root_history.advance(&state.best_chain, &root.block);
                }
                state.best_chain = new_chain;
                if let Some(recovery) = state.ledger_recovery.as_mut() {
                    recovery.recovered_at.get_or_insert(meta.time());
                }
                state.sync = TransitionFrontierSyncState::Synced { time: meta.time() };
                state.prefetch.reset();
            }
            TransitionFrontierAction::LedgerRecovery { block_hash, error } => {
                let attempts = state
                    .ledger_recovery
                    .as_ref()
                    .map_or(1, |r| r.attempts.saturating_add(1));
                state.ledger_recovery = Some(super::LedgerRecovery {
                    block_hash: block_hash.clone(),
                    error: error.clone(),
                    attempts,
                    time: meta.time(),
                    recovered_at: None,
                });
                state.best_chain.clear();
                state.root_history = Default::default();
                state.needed_protocol_states.clear();
                state.sync = TransitionFrontierSyncState::Idle;
                state.prefetch.reset();
                let dispatcher = state_context.into_dispatcher();
                dispatcher.push(crate::BlockProducerAction::LedgerRecoveryAbort);
            }
            TransitionFrontierAction::SyncFailed { error, .. } => {
                match error {
                    SyncError::BlockApplyFailed(block, _) | SyncError::BlockInvalid(block, _) => {
                        state.blacklist.insert(block.hash().clone(), block.height());
                        state.candidates.refuse_chain(block);
                    }
                    // Our store's fault, not the block's (R20 D5).
                    SyncError::RestoredBlockApplyFailed(..) => {}
                }
                // Without a frontier, as after a ledger recovery, only a sync
                // from the start can follow.
                state.sync = match state.best_chain.is_empty() {
                    true => TransitionFrontierSyncState::Idle,
                    false => TransitionFrontierSyncState::Synced { time: meta.time() },
                };
                state.prefetch.reset();
            }
            TransitionFrontierAction::GenesisLedgersLoadInit => {
                let Some(config) = state.config.genesis_ledgers_deferred.clone() else {
                    return;
                };
                let expected = state.config.genesis.clone();
                state.genesis_ledgers = GenesisLedgersState::Pending { time: meta.time() };
                let dispatcher = state_context.into_dispatcher();
                dispatcher.push(TransitionFrontierGenesisEffectfulAction::LedgersLoadInit {
                    config,
                    expected,
                });
            }
            TransitionFrontierAction::GenesisLedgersLoadSuccess => {
                state.genesis_ledgers = GenesisLedgersState::Loaded;
            }
            TransitionFrontierAction::GenesisLedgersLoadError { error } => {
                state.genesis_ledgers = GenesisLedgersState::Error {
                    error: error.clone(),
                };
            }
            TransitionFrontierAction::PrefetchPoll => {
                // Prune any stale or dead-peer in-flight prefetch tracking.
                let now = meta.time();
                let global = state_context.unsafe_get_state();
                let Some(p2p) = global.p2p.ready() else {
                    return;
                };
                let stale_rpc =
                    |peer_id: &crate::p2p::PeerId, rpc_id, sent, native_timeout_secs| {
                        let Some(peer) = p2p.get_ready_peer(peer_id) else {
                            return true;
                        };
                        if !peer.channels.is_rpc_unanswered(rpc_id) {
                            return true;
                        }
                        if p2p.is_libp2p_peer(peer_id) {
                            now.checked_sub(sent).is_some_and(|d| {
                                d >= std::time::Duration::from_secs(native_timeout_secs)
                            })
                        } else {
                            // The transport's timeout can be turned off in
                            // the config, so a WebRTC prefetch also expires
                            // at the ceiling of its native timeout, counted
                            // from the send. With default timeouts the
                            // transport gives up first or at the same time.
                            let ceiling = crate::p2p::channels::stretched_timeout(
                                std::time::Duration::from_secs(native_timeout_secs),
                            );
                            peer.connected_since > sent
                                || p2p.is_peer_rpc_timed_out(peer_id, rpc_id, now)
                                || now.checked_sub(sent).is_some_and(|d| d >= ceiling)
                        }
                    };
                let mut stale_staged = Vec::new();
                let mut cancel_staged_streams = Vec::new();
                for f in &global.transition_frontier.prefetch.staged_parts_in_flight {
                    let root_changed = global
                        .transition_frontier
                        .sync
                        .root_block()
                        .is_none_or(|r| r.hash() != &f.block_hash);
                    let peer = global.p2p.get_ready_peer(&f.peer_id);
                    let rpc_dead = !is_staged_prefetch_live(&global.p2p, f);
                    if root_changed || rpc_dead {
                        stale_staged.push((f.peer_id, f.rpc_id));
                        if root_changed
                            && f.is_streaming
                            && !rpc_dead
                            && peer.is_some_and(|p| p.channels.staged_ledger_from_last)
                        {
                            cancel_staged_streams.push((f.peer_id, f.rpc_id));
                        }
                    }
                }
                let stale_blocks: Vec<mina_p2p_messages::v2::StateHash> = global
                    .transition_frontier
                    .prefetch
                    .blocks_in_flight
                    .iter()
                    .filter(|(_, (peer_id, rpc_id, sent))| stale_rpc(peer_id, *rpc_id, *sent, 8))
                    .map(|(h, _)| h.clone())
                    .collect();
                let stale_snarked: Vec<(crate::p2p::PeerId, crate::p2p::channels::rpc::P2pRpcId)> =
                    global
                        .transition_frontier
                        .prefetch
                        .snarked
                        .values()
                        .flat_map(|pf| {
                            let na = pf
                                .num_accounts_in_flight
                                .iter()
                                .map(|(p, (id, sent))| (*p, *id, *sent));
                            let hi = pf
                                .hash_in_flight
                                .values()
                                .map(|(_, p, id, sent)| (*p, *id, *sent));
                            let ai = pf
                                .acct_in_flight
                                .values()
                                .map(|(_, p, id, sent)| (*p, *id, *sent));
                            na.chain(hi).chain(ai)
                        })
                        .filter(|(peer_id, rpc_id, sent)| stale_rpc(peer_id, *rpc_id, *sent, 4))
                        .map(|(p, id, _)| (p, id))
                        .collect();
                if let Ok(state) = state_context.get_substate_mut() {
                    state.prefetch.last_poll_at = Some(now);
                    if !stale_staged.is_empty() {
                        state
                            .prefetch
                            .staged_parts_in_flight
                            .retain(|f| !stale_staged.contains(&(f.peer_id, f.rpc_id)));
                    }
                    for h in stale_blocks {
                        state.prefetch.blocks_in_flight.remove(&h);
                    }
                    for (peer_id, rpc_id) in stale_snarked {
                        fail_snarked_prefetch_rpc(&mut state.prefetch, peer_id, rpc_id, now);
                    }
                    // Evict any snarked prefetch target no longer upcoming (or
                    // awaiting NumAccounts adoption) for the current sync state.
                    let keep_snarked = snarked_prefetch_keep_hashes(&state.sync);
                    state.prefetch.retain_snarked_targets(&keep_snarked);
                    state.prefetch.prune_dead_validated_bodies();
                    // Seed dirty ChildAccounts queue for the immediate upcoming
                    // snarked ledger once its ChildHashes prefetch completes and
                    // we have the active ledger's verified leaf hashes.
                    let seed_target = match &state.sync {
                        TransitionFrontierSyncState::StakingLedgerPending(sub) => {
                            let active = sub.ledger.snarked().map(|s| s.ledger_hash());
                            let next = sub.best_tip.next_epoch_ledger_hash();
                            let root = sub.root_block.snarked_ledger_hash();
                            if active.is_some_and(|a| a != next) {
                                Some((active.unwrap().clone(), next.clone()))
                            } else if active.is_some_and(|a| a != root) {
                                Some((active.unwrap().clone(), root.clone()))
                            } else {
                                None
                            }
                        }
                        TransitionFrontierSyncState::NextEpochLedgerPending(sub) => {
                            let active = sub.ledger.snarked().map(|s| s.ledger_hash());
                            let root = sub.root_block.snarked_ledger_hash();
                            if active.is_some_and(|a| a != root) {
                                Some((active.unwrap().clone(), root.clone()))
                            } else {
                                None
                            }
                        }
                        _ => None,
                    };
                    if let Some((active_hash, next_hash)) = seed_target {
                        let parent_ready = state.prefetch.active_snarked_leaf_hashes.0.as_ref()
                            == Some(&active_hash)
                            && !state.prefetch.active_snarked_leaf_hashes.1.is_empty()
                            // With only some of the active ledger's hashes
                            // in, subtrees the two ledgers share look dirty.
                            && state
                                .sync
                                .ledger()
                                .and_then(|l| l.snarked())
                                .is_some_and(|s| s.account_subtree_hashes_complete());
                        if parent_ready {
                            let need_seed = state
                                .prefetch
                                .snarked
                                .get(&next_hash)
                                .is_some_and(|pf| pf.hashes_complete && !pf.acct_queue_seeded);
                            if need_seed {
                                let parent_leaves = &state.prefetch.active_snarked_leaf_hashes.1;
                                if let Some(pf) = state.prefetch.snarked.get_mut(&next_hash) {
                                    for (addr, expected) in &pf.leaf_hashes {
                                        if parent_leaves.get(addr) != Some(expected) {
                                            pf.acct_queue.insert(addr.clone(), expected.clone());
                                        }
                                    }
                                    pf.acct_queue_seeded = true;
                                }
                            }
                        }
                    }
                }
                if !cancel_staged_streams.is_empty() {
                    let dispatcher = state_context.into_dispatcher();
                    for (peer_id, id) in cancel_staged_streams {
                        dispatcher.push(
                            crate::p2p::channels::streaming_rpc::P2pChannelsStreamingRpcAction::RequestCancel {
                                peer_id,
                                id,
                            },
                        );
                    }
                }
            }
            TransitionFrontierAction::PrefetchStagedPartsPending {
                block_hash,
                peer_id,
                rpc_id,
                is_streaming,
            } => {
                state
                    .prefetch
                    .staged_parts_in_flight
                    .retain(|f| f.peer_id != *peer_id && f.block_hash == *block_hash);
                // OCaml limits how often it answers this. A WebRTC stream
                // has no such limit.
                if !*is_streaming {
                    state
                        .prefetch
                        .staged_asked_early(*peer_id, block_hash.clone(), meta.time());
                }
                state
                    .prefetch
                    .staged_parts_in_flight
                    .push(super::PrefetchedStagedInFlight {
                        block_hash: block_hash.clone(),
                        peer_id: *peer_id,
                        rpc_id: *rpc_id,
                        time: meta.time(),
                        is_streaming: *is_streaming,
                    });
            }
            TransitionFrontierAction::PrefetchStagedPartsSuccess {
                peer_id,
                rpc_id,
                parts,
            } => {
                if let Some(pos) = state
                    .prefetch
                    .staged_parts_in_flight
                    .iter()
                    .position(|f| f.peer_id == *peer_id && f.rpc_id == *rpc_id)
                {
                    let in_flight = state.prefetch.staged_parts_in_flight.remove(pos);
                    let partner_peers = if in_flight.is_streaming {
                        state
                            .prefetch
                            .staged_parts_in_flight
                            .iter()
                            .filter(|f| {
                                f.is_streaming
                                    && f.block_hash == in_flight.block_hash
                                    && f.peer_id != *peer_id
                            })
                            .map(|f| (f.peer_id, f.rpc_id, f.time))
                            .collect()
                    } else {
                        Vec::new()
                    };
                    // STAGED-SPLIT already cancelled the opposite-direction partner
                    // stream on completion; clear tracking for this root.
                    state
                        .prefetch
                        .staged_parts_in_flight
                        .retain(|f| f.block_hash != in_flight.block_hash);
                    let prevalidated = if mina_core::thread::is_rayon_pool_ready() {
                        state
                            .sync
                            .root_block()
                            .filter(|r| r.hash() == &in_flight.block_hash)
                            .map(|r| {
                                let expected_hash = r.staged_ledger_hashes().clone();
                                let cell: super::PrevalidatedStagedPartsCell =
                                    std::sync::Arc::new(std::sync::OnceLock::new());
                                let parts_bg = parts.clone();
                                let expected_bg = expected_hash.clone();
                                let cell_bg = cell.clone();
                                rayon::spawn(move || {
                                    let res = super::sync::ledger::staged::StagedLedgerAuxAndPendingCoinbasesValidated::check(
                                        &parts_bg,
                                        &expected_bg,
                                    )
                                    .map(std::sync::Arc::new);
                                    let _ = cell_bg.set(res);
                                });
                                (expected_hash, cell)
                            })
                    } else {
                        None
                    };
                    state.prefetch.staged_parts_ready = Some(super::PrefetchedStagedPartsReady {
                        block_hash: in_flight.block_hash,
                        peer_id: *peer_id,
                        partner_peers,
                        parts: parts.clone(),
                        prevalidated,
                    });
                }
            }
            TransitionFrontierAction::PrefetchStagedPartsError { peer_id, rpc_id } => {
                if let Some(pos) = state
                    .prefetch
                    .staged_parts_in_flight
                    .iter()
                    .position(|f| f.peer_id == *peer_id && f.rpc_id == *rpc_id)
                {
                    state.prefetch.staged_parts_in_flight.remove(pos);
                    state
                        .prefetch
                        .staged_failed_peers
                        .insert(*peer_id, meta.time());
                }
            }
            TransitionFrontierAction::PrefetchBlockPending {
                block_hash,
                peer_id,
                rpc_id,
            } => {
                state
                    .prefetch
                    .blocks_in_flight
                    .insert(block_hash.clone(), (*peer_id, *rpc_id, meta.time()));
                state
                    .prefetch
                    .block_peer_last_sent
                    .insert(*peer_id, meta.time());
            }
            TransitionFrontierAction::PrefetchBlockSuccess {
                peer_id,
                rpc_id,
                block,
            } => {
                let matched = matches!(
                    state.prefetch.blocks_in_flight.get(&block.hash),
                    Some((p, id, _)) if *p == *peer_id && *id == *rpc_id
                );
                state
                    .prefetch
                    .blocks_in_flight
                    .retain(|_, (p, id, _)| !(*p == *peer_id && *id == *rpc_id));
                if !matched || state.prefetch.blocks_ready.len() >= super::MAX_PREFETCH_BLOCKS_READY
                {
                    return;
                }
                state.prefetch.mark_body_validated(block);
                state
                    .prefetch
                    .blocks_ready
                    .insert(block.hash.clone(), block.clone());
            }
            TransitionFrontierAction::PrefetchBlockError { peer_id, rpc_id } => {
                state
                    .prefetch
                    .blocks_in_flight
                    .retain(|_, (p, id, _)| !(*p == *peer_id && *id == *rpc_id));
                state.block_peer_query_failed(*peer_id, meta.time());
            }
            TransitionFrontierAction::PrefetchSnarkedPending {
                ledger_hash,
                address,
                expected_hash,
                peer_id,
                rpc_id,
            } => {
                if !snarked_prefetch_keep_hashes(&state.sync).contains(ledger_hash) {
                    return;
                }
                let pf = state
                    .prefetch
                    .snarked
                    .entry(ledger_hash.clone())
                    .or_default();
                let accounts_depth = crate::ledger::LEDGER_DEPTH
                    - super::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;
                match address {
                    None => {
                        pf.num_accounts_in_flight
                            .insert(*peer_id, (*rpc_id, meta.time()));
                    }
                    Some(addr) if addr.length() < accounts_depth => {
                        pf.hash_queue.remove(addr);
                        pf.hash_in_flight.insert(
                            addr.clone(),
                            (expected_hash.clone(), *peer_id, *rpc_id, meta.time()),
                        );
                    }
                    Some(addr) => {
                        pf.acct_queue.remove(addr);
                        pf.acct_in_flight.insert(
                            addr.clone(),
                            (expected_hash.clone(), *peer_id, *rpc_id, meta.time()),
                        );
                    }
                }
                state
                    .prefetch
                    .snarked_rpc_index
                    .insert((*peer_id, *rpc_id), (ledger_hash.clone(), address.clone()));
            }
            TransitionFrontierAction::PrefetchSnarkedSuccess {
                peer_id,
                rpc_id,
                response,
            } => {
                let Some((ledger_hash, addr_opt)) = state
                    .prefetch
                    .snarked_rpc_index
                    .remove(&(*peer_id, *rpc_id))
                else {
                    return;
                };
                let Some(pf) = state.prefetch.snarked.get_mut(&ledger_hash) else {
                    return;
                };
                let accounts_depth = crate::ledger::LEDGER_DEPTH
                    - super::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;
                match (addr_opt, response) {
                    (
                        None,
                        super::sync::ledger::snarked::PeerLedgerQueryResponse::NumAccounts(
                            num_accounts,
                            contents_hash,
                        ),
                    ) => {
                        pf.num_accounts_in_flight.remove(peer_id);
                        let valid = crate::ledger::complete_num_accounts_tree_with_empties(
                            contents_hash,
                            *num_accounts,
                        )
                        .is_ok_and(|actual| actual == ledger_hash);
                        if valid {
                            pf.confirmed_peers.insert(*peer_id);
                            if pf.num_accounts.is_none() {
                                pf.num_accounts = Some((*num_accounts, contents_hash.clone()));
                                if *num_accounts == 0 {
                                    pf.hashes_complete = true;
                                } else {
                                    let first_addr = crate::ledger::LedgerAddress::first(
                                        crate::ledger::LEDGER_DEPTH.saturating_sub(
                                            crate::ledger::tree_height_for_num_accounts(
                                                *num_accounts,
                                            ),
                                        ),
                                    );
                                    if super::sync::ledger::snarked::child_hashes_query_depth(
                                        first_addr.length(),
                                    )
                                    .is_some()
                                    {
                                        pf.hash_queue.insert(first_addr, contents_hash.clone());
                                    } else {
                                        pf.leaf_hashes.insert(first_addr, contents_hash.clone());
                                        pf.hashes_complete = true;
                                    }
                                }
                            }
                        } else {
                            pf.failed_peers.insert(*peer_id, meta.time());
                        }
                    }
                    (
                        Some(addr),
                        super::sync::ledger::snarked::PeerLedgerQueryResponse::ChildHashes(hashes),
                    ) => {
                        let Some((expected_hash, _, _, _)) = pf.hash_in_flight.remove(&addr) else {
                            if let Some((expected, _, _, _)) = pf.acct_in_flight.remove(&addr) {
                                pf.acct_queue.insert(addr, expected);
                                pf.failed_peers.insert(*peer_id, meta.time());
                            }
                            return;
                        };
                        let levels = hashes.len().trailing_zeros() as usize;
                        let max_levels =
                            super::sync::ledger::snarked::child_hashes_query_depth(addr.length())
                                .unwrap_or(0);
                        let verified = hashes.len().is_power_of_two()
                            && levels > 0
                            && levels <= max_levels
                            && hashes
                                .iter()
                                .map(|h| h.to_field())
                                .collect::<Result<Vec<_>, _>>()
                                .ok()
                                .zip(expected_hash.to_field().ok())
                                .is_some_and(|(fps, parent_fp)| {
                                    crate::ledger::hash_subtree_at_depth(addr.length(), fps)
                                        == Some(parent_fp)
                                });
                        if verified {
                            pf.confirmed_peers.insert(*peer_id);
                            let depth = addr.length() + levels;
                            let empty = crate::ledger::ledger_empty_hash_at_depth(depth);
                            for (descendant, h) in addr.iter_children(depth).zip(hashes.iter()) {
                                if *h == empty {
                                    continue;
                                }
                                if descendant.length() < accounts_depth {
                                    pf.hash_queue.insert(descendant, h.clone());
                                } else {
                                    pf.leaf_hashes.insert(descendant, h.clone());
                                }
                            }
                            pf.child_hashes_ready.insert(addr, hashes.clone());
                            if pf.num_accounts.is_some()
                                && pf.hash_queue.is_empty()
                                && pf.hash_in_flight.is_empty()
                            {
                                pf.hashes_complete = true;
                            }
                        } else {
                            pf.hash_queue.insert(addr, expected_hash);
                            pf.failed_peers.insert(*peer_id, meta.time());
                        }
                    }
                    (
                        Some(addr),
                        super::sync::ledger::snarked::PeerLedgerQueryResponse::ChildAccounts(
                            accounts,
                        ),
                    ) => {
                        let Some((expected_hash, _, _, _)) = pf.acct_in_flight.remove(&addr) else {
                            if let Some((expected, _, _, _)) = pf.hash_in_flight.remove(&addr) {
                                pf.hash_queue.insert(addr, expected);
                                pf.failed_peers.insert(*peer_id, meta.time());
                            }
                            return;
                        };
                        if let Err(true) = pf.try_insert_acct_ready(
                            addr,
                            expected_hash,
                            *peer_id,
                            accounts.clone(),
                            meta.time(),
                        ) {
                            let dispatcher = state_context.into_dispatcher();
                            dispatcher.push(
                                crate::p2p::channels::rpc::P2pChannelsRpcAction::SyncAnswerRejected {
                                    peer_id: *peer_id,
                                },
                            );
                        }
                    }
                    (addr_opt, _) => {
                        if let Some(addr) = addr_opt {
                            if let Some((expected, _, _, _)) = pf.hash_in_flight.remove(&addr) {
                                pf.hash_queue.insert(addr, expected);
                            } else if let Some((expected, _, _, _)) =
                                pf.acct_in_flight.remove(&addr)
                            {
                                pf.acct_queue.insert(addr, expected);
                            }
                        } else {
                            pf.num_accounts_in_flight.remove(peer_id);
                        }
                        pf.failed_peers.insert(*peer_id, meta.time());
                    }
                }
            }
            TransitionFrontierAction::PrefetchSnarkedError { peer_id, rpc_id } => {
                fail_snarked_prefetch_rpc(&mut state.prefetch, *peer_id, *rpc_id, meta.time());
            }
            TransitionFrontierAction::PrefetchSnarkedAdopt {
                ledger_hash,
                num_accounts,
                contents_hash,
                dirty_leaves,
            } => {
                let Some(mut pf) = state.prefetch.snarked.remove(ledger_hash) else {
                    return;
                };
                // Remove reverse index entries for this ledger (adopted in-flight RPCs
                // now belong to the active snarked sync state).
                state
                    .prefetch
                    .snarked_rpc_index
                    .retain(|_, (h, _)| h != ledger_hash);
                // Record verified leaf hashes of the newly active ledger so the
                // following ledger can compute its exact dirty diff during tail overlap.
                state.prefetch.active_snarked_leaf_hashes =
                    (Some(ledger_hash.clone()), pf.leaf_hashes);

                let global = state_context.unsafe_get_state();
                let live_in_flight: std::collections::BTreeMap<_, _> = pf
                    .acct_in_flight
                    .into_iter()
                    .filter(|(_, (_, peer_id, rpc_id, _))| {
                        global
                            .p2p
                            .get_ready_peer(peer_id)
                            .is_some_and(|p| p.channels.is_rpc_unanswered(*rpc_id))
                    })
                    .collect();

                let Ok(state) = state_context.get_substate_mut() else {
                    return;
                };
                let Some(snarked) = state.sync.ledger_mut().and_then(|l| l.snarked_mut()) else {
                    return;
                };
                let super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::NumAccountsPending {
                    target,
                    ..
                } = snarked
                else {
                    return;
                };
                let target = target.clone();
                let (queue, pending_addresses, ready_accounts) = adopt_prefetched_dirty_leaves(
                    dirty_leaves,
                    &mut pf.acct_ready,
                    &live_in_flight,
                    meta.time(),
                    super::sync::ledger::snarked::MAX_PENDING_SNARKED_ADDRESSES,
                );

                let synced_hashes_count = dirty_leaves.len() as u64;
                let done = queue.is_empty() && pending_addresses.is_empty();
                let _ = contents_hash;
                *snarked = super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
                    time: meta.time(),
                    target,
                    total_accounts_expected: *num_accounts,
                    synced_accounts_count: 0,
                    synced_hashes_count,
                    queue,
                    pending_addresses,
                    unavailable_peers: Default::default(),
                    peer_query_errors: Default::default(),
                    confirmed_peers: pf.confirmed_peers,
                };

                let dispatcher = state_context.into_dispatcher();
                for (address, sender, accounts) in ready_accounts {
                    dispatcher.push(
                        super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedAction::ChildAccountsReceived {
                            address,
                            accounts,
                            sender,
                        },
                    );
                }
                if done {
                    dispatcher.push(
                        super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedAction::MerkleTreeSyncSuccess,
                    );
                } else {
                    dispatcher.push(
                        super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedAction::PeersQuery,
                    );
                }
            }
        }
    }
}

fn fail_snarked_prefetch_rpc(
    prefetch: &mut super::TransitionFrontierPrefetchState,
    peer_id: crate::p2p::PeerId,
    rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    now: redux::Timestamp,
) {
    let Some((ledger_hash, addr_opt)) = prefetch.snarked_rpc_index.remove(&(peer_id, rpc_id))
    else {
        return;
    };
    let Some(pf) = prefetch.snarked.get_mut(&ledger_hash) else {
        return;
    };
    match addr_opt {
        None => {
            pf.num_accounts_in_flight.remove(&peer_id);
        }
        Some(addr) => {
            if let Some((expected, _, _, _)) = pf.hash_in_flight.remove(&addr) {
                pf.hash_queue.insert(addr, expected);
            } else if let Some((expected, _, _, _)) = pf.acct_in_flight.remove(&addr) {
                pf.acct_queue.insert(addr, expected);
            }
        }
    }
    pf.failed_peers.insert(peer_id, now);
}

/// The staking ledger's accounts that `action` brings from a WebRTC peer.
fn staking_accounts_from_webrtc<'a>(
    state: &crate::State,
    action: &'a TransitionFrontierAction,
) -> Option<&'a [mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2]> {
    use super::sync::{
        ledger::{
            snarked::TransitionFrontierSyncLedgerSnarkedAction, TransitionFrontierSyncLedgerAction,
        },
        TransitionFrontierSyncAction,
    };

    let TransitionFrontierAction::Sync(TransitionFrontierSyncAction::Ledger(
        TransitionFrontierSyncLedgerAction::Snarked(
            TransitionFrontierSyncLedgerSnarkedAction::ChildAccountsReceived {
                accounts,
                sender,
                ..
            },
        ),
    )) = action
    else {
        return None;
    };
    let is_staking = matches!(
        state.transition_frontier.sync,
        TransitionFrontierSyncState::StakingLedgerPending(_)
    );
    let is_webrtc = state
        .p2p
        .ready()
        .is_some_and(|p2p| !p2p.is_libp2p_peer(sender));
    (is_staking && is_webrtc).then_some(accounts.as_slice())
}

fn is_staged_prefetch_live(p2p: &crate::P2p, f: &super::PrefetchedStagedInFlight) -> bool {
    let Some(peer) = p2p.get_ready_peer(&f.peer_id) else {
        return false;
    };
    if peer.connected_since > f.time {
        return false;
    }
    if f.is_streaming {
        let stream = &peer.channels.streaming_rpc;
        stream.pending_local_rpc_id() == Some(f.rpc_id)
            && stream
                .pending_local_rpc()
                .is_some_and(|r| r.staged_ledger_block_hash() == &f.block_hash)
    } else {
        matches!(
            peer.channels.unanswered_rpc(f.rpc_id),
            Some(P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(hash)) if hash == &f.block_hash
        )
    }
}

fn snarked_prefetch_keep_hashes(
    sync: &TransitionFrontierSyncState,
) -> Vec<mina_p2p_messages::v2::LedgerHash> {
    use super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState;

    let mut keep = Vec::new();
    let push_unique = |list: &mut Vec<mina_p2p_messages::v2::LedgerHash>,
                       hash: &mina_p2p_messages::v2::LedgerHash| {
        if !list.contains(hash) {
            list.push(hash.clone());
        }
    };
    match sync {
        TransitionFrontierSyncState::StakingLedgerPending(sub) => {
            if let Some(snarked) = sub.ledger.snarked() {
                if matches!(
                    snarked,
                    TransitionFrontierSyncLedgerSnarkedState::NumAccountsPending { .. }
                ) {
                    push_unique(&mut keep, snarked.ledger_hash());
                }
            }
            push_unique(&mut keep, sub.best_tip.next_epoch_ledger_hash());
            push_unique(&mut keep, sub.root_block.snarked_ledger_hash());
        }
        TransitionFrontierSyncState::NextEpochLedgerPending(sub) => {
            if let Some(snarked) = sub.ledger.snarked() {
                if matches!(
                    snarked,
                    TransitionFrontierSyncLedgerSnarkedState::NumAccountsPending { .. }
                ) {
                    push_unique(&mut keep, snarked.ledger_hash());
                }
            }
            push_unique(&mut keep, sub.root_block.snarked_ledger_hash());
        }
        TransitionFrontierSyncState::RootLedgerPending(sub) => {
            if let Some(snarked) = sub.ledger.snarked() {
                if matches!(
                    snarked,
                    TransitionFrontierSyncLedgerSnarkedState::NumAccountsPending { .. }
                ) {
                    push_unique(&mut keep, snarked.ledger_hash());
                }
            }
        }
        _ => {}
    }
    keep
}

#[allow(clippy::type_complexity)]
fn adopt_prefetched_dirty_leaves(
    dirty_leaves: &[(
        crate::ledger::LedgerAddress,
        mina_p2p_messages::v2::LedgerHash,
    )],
    acct_ready: &mut std::collections::BTreeMap<
        crate::ledger::LedgerAddress,
        (
            mina_p2p_messages::v2::LedgerHash,
            crate::p2p::PeerId,
            Vec<mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2>,
        ),
    >,
    live_in_flight: &std::collections::BTreeMap<
        crate::ledger::LedgerAddress,
        (
            mina_p2p_messages::v2::LedgerHash,
            crate::p2p::PeerId,
            crate::p2p::channels::rpc::P2pRpcId,
            redux::Timestamp,
        ),
    >,
    now: redux::Timestamp,
    max_pending: usize,
) -> (
    std::collections::BTreeMap<crate::ledger::LedgerAddress, mina_p2p_messages::v2::LedgerHash>,
    std::collections::BTreeMap<
        crate::ledger::LedgerAddress,
        super::sync::ledger::snarked::LedgerAddressQueryPending,
    >,
    Vec<(
        crate::ledger::LedgerAddress,
        crate::p2p::PeerId,
        Vec<mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2>,
    )>,
) {
    let mut queue = std::collections::BTreeMap::new();
    let mut pending_addresses = std::collections::BTreeMap::new();
    let mut ready_accounts = Vec::new();
    let mut deferred_ready = Vec::new();

    // First keep already-live wire RPCs up to `max_pending`, then fill
    // remaining capacity with cached ready batches so adoption never exceeds
    // the scheduler's pending-address cap. Any excess goes to `queue` and
    // drains as completions arrive.
    for (addr, expected_hash) in dirty_leaves {
        if pending_addresses.len() < max_pending {
            if let Some((h, peer_id, rpc_id, sent_time)) = live_in_flight.get(addr) {
                if h == expected_hash {
                    let mut attempts = std::collections::BTreeMap::new();
                    attempts.insert(
                        *peer_id,
                        super::sync::ledger::snarked::PeerRpcState::Pending {
                            time: *sent_time,
                            rpc_id: *rpc_id,
                        },
                    );
                    pending_addresses.insert(
                        addr.clone(),
                        super::sync::ledger::snarked::LedgerAddressQueryPending {
                            time: *sent_time,
                            expected_hash: expected_hash.clone(),
                            attempts,
                        },
                    );
                    continue;
                }
            }
        }
        if let Some((h, sender, accounts)) = acct_ready.remove(addr) {
            if &h == expected_hash {
                deferred_ready.push((addr.clone(), expected_hash.clone(), sender, accounts));
                continue;
            }
        }
        queue.insert(addr.clone(), expected_hash.clone());
    }

    for (addr, expected_hash, sender, accounts) in deferred_ready {
        if pending_addresses.len() < max_pending {
            let mut attempts = std::collections::BTreeMap::new();
            attempts.insert(
                sender,
                super::sync::ledger::snarked::PeerRpcState::Success {
                    time: now,
                    rpc_id: 0,
                },
            );
            pending_addresses.insert(
                addr.clone(),
                super::sync::ledger::snarked::LedgerAddressQueryPending {
                    time: now,
                    expected_hash,
                    attempts,
                },
            );
            ready_accounts.push((addr, sender, accounts));
        } else {
            queue.insert(addr, expected_hash);
        }
    }

    (queue, pending_addresses, ready_accounts)
}

#[cfg(test)]
mod prefetch_adopt_tests {
    use super::*;
    use crate::transition_frontier::sync::ledger::snarked::{
        ACCOUNT_SUBTREE_HEIGHT, MAX_PENDING_SNARKED_ADDRESSES,
    };

    #[test]
    fn prefetch_adoption_caps_pending_addresses_and_queues_excess() {
        let depth = crate::ledger::LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT;
        let peer_a = crate::p2p::PeerId::from_bytes([1u8; 32]);
        let peer_b = crate::p2p::PeerId::from_bytes([2u8; 32]);
        let expected = mina_p2p_messages::v2::LedgerHash::zero();
        let now = redux::Timestamp::ZERO + std::time::Duration::from_secs(10);

        let mut dirty_leaves = Vec::new();
        let mut acct_ready = std::collections::BTreeMap::new();
        let mut live_in_flight = std::collections::BTreeMap::new();

        for i in 0..400u64 {
            let addr = crate::ledger::LedgerAddress::from_index(ledger::AccountIndex(i), depth);
            dirty_leaves.push((addr.clone(), expected.clone()));
            if i < 50 {
                live_in_flight.insert(addr, (expected.clone(), peer_a, i + 1, now));
            } else if i < 350 {
                acct_ready.insert(addr, (expected.clone(), peer_b, Vec::new()));
            }
        }

        let (queue, pending, ready) = adopt_prefetched_dirty_leaves(
            &dirty_leaves,
            &mut acct_ready,
            &live_in_flight,
            now,
            MAX_PENDING_SNARKED_ADDRESSES,
        );

        assert_eq!(pending.len(), MAX_PENDING_SNARKED_ADDRESSES);
        assert_eq!(ready.len(), MAX_PENDING_SNARKED_ADDRESSES - 50);
        assert_eq!(queue.len(), 400 - MAX_PENDING_SNARKED_ADDRESSES);
        // Every address in `dirty_leaves` is accounted for in either `pending` or `queue`.
        for (addr, _) in &dirty_leaves {
            assert!(pending.contains_key(addr) ^ queue.contains_key(addr));
        }
    }
}
