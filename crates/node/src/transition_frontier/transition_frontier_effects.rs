use mina_p2p_messages::gossip::GossipNetMessageV2;
use redux::Timestamp;

use crate::{
    block_producer::BlockProducerAction,
    ledger::LEDGER_DEPTH,
    p2p::{channels::best_tip::P2pChannelsBestTipAction, P2pNetworkPubsubAction},
    snark_pool::{SnarkPoolAction, SnarkWork},
    stats::sync::{SyncRestored, SyncingLedger},
    Store, TransactionPoolAction,
};

use super::{
    candidate::TransitionFrontierCandidateAction,
    genesis::TransitionFrontierGenesisAction,
    persist::{PersistRestoreState, TransitionFrontierPersistAction},
    sync::{
        ledger::{
            snarked::{TransitionFrontierSyncLedgerSnarkedAction, ACCOUNT_SUBTREE_HEIGHT},
            staged::TransitionFrontierSyncLedgerStagedAction,
            transition_frontier_sync_ledger_init_effects,
            transition_frontier_sync_ledger_snarked_success_effects,
            transition_frontier_sync_ledger_staged_success_effects,
            TransitionFrontierSyncLedgerAction,
        },
        TransitionFrontierSyncAction, TransitionFrontierSyncState,
    },
    TransitionFrontierAction, TransitionFrontierActionWithMeta, TransitionFrontierState,
};

// TODO(refactor): all service accesses are for stats, how should that be handled?

pub fn transition_frontier_effects<S: crate::Service>(
    store: &mut Store<S>,
    action: TransitionFrontierActionWithMeta,
) {
    let (action, meta) = action.split();

    match action {
        TransitionFrontierAction::VerificationRecorded { .. } => {}
        TransitionFrontierAction::Genesis(a) => {
            // TODO(refactor): this should be handled by a callback and removed from here
            // whenever any of these is going to happen, genesisinject must happen first
            match &a {
                TransitionFrontierGenesisAction::Produce => {
                    store.dispatch(TransitionFrontierAction::GenesisInject);
                }
                TransitionFrontierGenesisAction::ProveSuccess { .. } => {
                    store.dispatch(TransitionFrontierAction::GenesisProvenInject);
                }
                _ => {}
            }
        }
        TransitionFrontierAction::GenesisEffect(a) => {
            a.effects(&meta, store);
        }
        TransitionFrontierAction::GenesisInject => {
            synced_effects(&meta, store);
        }
        TransitionFrontierAction::GenesisProvenInject => {
            if store.state().transition_frontier.sync.is_synced() {
                synced_effects(&meta, store);
            }
        }
        TransitionFrontierAction::Candidate(_) => {}
        TransitionFrontierAction::Sync(a) => {
            match a {
                TransitionFrontierSyncAction::Init {
                    ref best_tip,
                    ref root_block,
                    ..
                } => {
                    if let Some(stats) = store.service.stats() {
                        stats.new_sync_target(meta.time(), best_tip, root_block);
                        if let TransitionFrontierSyncState::BlocksPending { chain, .. } =
                            &store.state.get().transition_frontier.sync
                        {
                            stats.syncing_blocks_init(chain);
                        }
                    }
                }
                TransitionFrontierSyncAction::BestTipUpdate {
                    ref best_tip,
                    ref root_block,
                    ..
                } => {
                    if let Some(stats) = store.service.stats() {
                        stats.new_sync_target(meta.time(), best_tip, root_block);
                        if let Some(target) =
                            store.state.get().transition_frontier.sync.ledger_target()
                        {
                            stats.syncing_ledger(
                                target.kind,
                                SyncingLedger::Init {
                                    snarked_ledger_hash: target.snarked_ledger_hash.clone(),
                                    staged_ledger_hash: target
                                        .staged
                                        .as_ref()
                                        .map(|v| v.hashes.non_snark.ledger_hash.clone()),
                                },
                            );
                        }
                        if let TransitionFrontierSyncState::BlocksPending { chain, .. } =
                            &store.state.get().transition_frontier.sync
                        {
                            stats.syncing_blocks_init(chain);
                        }
                    }
                    #[cfg(target_family = "wasm")]
                    if matches!(
                        store.state.get().transition_frontier.sync,
                        TransitionFrontierSyncState::BlocksPending { .. }
                    ) {
                        maybe_warm_zkapp_verifier_srs();
                    }
                    preverify_tail_blocks_for_sync(store);
                }
                TransitionFrontierSyncAction::LedgerStakingPending => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(target) =
                            store.state.get().transition_frontier.sync.ledger_target()
                        {
                            stats.syncing_ledger(
                                target.kind,
                                SyncingLedger::Init {
                                    snarked_ledger_hash: target.snarked_ledger_hash.clone(),
                                    staged_ledger_hash: target
                                        .staged
                                        .as_ref()
                                        .map(|v| v.hashes.non_snark.ledger_hash.clone()),
                                },
                            );
                        }
                    }
                }
                TransitionFrontierSyncAction::LedgerStakingSuccess => {}
                TransitionFrontierSyncAction::LedgerNextEpochPending => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(target) =
                            store.state.get().transition_frontier.sync.ledger_target()
                        {
                            stats.syncing_ledger(
                                target.kind,
                                SyncingLedger::Init {
                                    snarked_ledger_hash: target.snarked_ledger_hash.clone(),
                                    staged_ledger_hash: target
                                        .staged
                                        .as_ref()
                                        .map(|v| v.hashes.non_snark.ledger_hash.clone()),
                                },
                            );
                        }
                    }
                }
                TransitionFrontierSyncAction::LedgerNextEpochSuccess => {}
                TransitionFrontierSyncAction::LedgerRootPending => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(target) =
                            store.state.get().transition_frontier.sync.ledger_target()
                        {
                            stats.syncing_ledger(
                                target.kind,
                                SyncingLedger::Init {
                                    snarked_ledger_hash: target.snarked_ledger_hash.clone(),
                                    staged_ledger_hash: target
                                        .staged
                                        .as_ref()
                                        .map(|v| v.hashes.non_snark.ledger_hash.clone()),
                                },
                            );
                        }
                    }
                }
                TransitionFrontierSyncAction::LedgerRootSuccess => {}
                TransitionFrontierSyncAction::LedgerRootRetarget => {}
                TransitionFrontierSyncAction::BlocksPending => {
                    if let Some(stats) = store.service.stats() {
                        if let TransitionFrontierSyncState::BlocksPending { chain, .. } =
                            &store.state.get().transition_frontier.sync
                        {
                            stats.syncing_blocks_init(chain);
                        }
                    }
                    #[cfg(target_family = "wasm")]
                    maybe_warm_zkapp_verifier_srs();
                    preverify_tail_blocks_for_sync(store);
                }
                TransitionFrontierSyncAction::BlocksPeersQuery => {}
                TransitionFrontierSyncAction::BlocksPeerQueryInit { .. } => {}
                TransitionFrontierSyncAction::BlocksPeerQueryRetry { .. } => {}
                TransitionFrontierSyncAction::BlocksPeerQueryPending { ref hash, .. } => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(state) =
                            store.state.get().transition_frontier.sync.block_state(hash)
                        {
                            stats.syncing_block_update(state);
                        }
                    }
                }
                TransitionFrontierSyncAction::BlocksPeerQueryError { .. } => {}
                TransitionFrontierSyncAction::BlocksPeerQuerySuccess { ref response, .. } => {
                    let check_early = store
                        .state()
                        .transition_frontier
                        .sync
                        .may_check_proofs_early(response);
                    let root_staged_hashes = if check_early {
                        match &store.state().transition_frontier.sync {
                            TransitionFrontierSyncState::BlocksPending { chain, .. } => chain
                                .first()
                                .and_then(|b| b.block())
                                .map(|r| r.staged_ledger_hashes().clone()),
                            _ => None,
                        }
                    } else {
                        None
                    };
                    crate::ledger::LedgerService::preconvert_block_diff(
                        &store.service,
                        response.clone(),
                        check_early && root_staged_hashes.is_none(),
                    );
                    if let Some(root_staged_hashes) = root_staged_hashes {
                        crate::ledger::LedgerService::preverify_tail_zkapps(
                            &store.service,
                            root_staged_hashes,
                            vec![response.clone()],
                        );
                    }
                }
                TransitionFrontierSyncAction::BlocksFetchSuccess { ref hash } => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(state) =
                            store.state.get().transition_frontier.sync.block_state(hash)
                        {
                            stats.syncing_block_update(state);
                        }
                    }
                }
                TransitionFrontierSyncAction::BlocksNextApplyInit => {}
                TransitionFrontierSyncAction::BlocksNextApplyPending { ref hash } => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(state) =
                            store.state.get().transition_frontier.sync.block_state(hash)
                        {
                            stats.syncing_block_update(state);
                        }
                    }
                }
                TransitionFrontierSyncAction::BlocksNextApplyError { .. } => {}
                TransitionFrontierSyncAction::BlocksNextApplySuccess {
                    ref hash,
                    just_emitted_a_proof: _,
                } => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(state) =
                            store.state.get().transition_frontier.sync.block_state(hash)
                        {
                            stats.syncing_block_update(state);
                        }
                    }
                }
                TransitionFrontierSyncAction::BlocksSendToArchive { .. } => {}
                TransitionFrontierSyncAction::BlocksSuccess => {
                    store.dispatch(TransitionFrontierSyncAction::CommitInit);
                }
                TransitionFrontierSyncAction::CommitInit => {}
                TransitionFrontierSyncAction::CommitPending => {}
                TransitionFrontierSyncAction::CommitSuccess { result } => {
                    // TODO(refactor): needs to be moved to the reducer in the sync module,
                    // but that will result in extra cloning until the reducers
                    // take the action by value instead of reference
                    let own_peer_id = store.state().p2p.my_id();
                    let transition_frontier = &store.state.get().transition_frontier;
                    let TransitionFrontierSyncState::CommitSuccess { chain, .. } =
                        &transition_frontier.sync
                    else {
                        return;
                    };
                    let Some(best_tip) = chain.last() else {
                        return;
                    };
                    let orphaned_snarks = transition_frontier
                        .best_chain
                        .iter()
                        .rev()
                        .take_while(|b1| {
                            let height_diff =
                                best_tip.height().saturating_sub(b1.height()) as usize;
                            if height_diff == 0 {
                                best_tip.hash() != b1.hash()
                            } else if let Some(index) =
                                chain.len().checked_sub(height_diff.saturating_add(1))
                            {
                                chain.get(index).is_none_or(|b2| b1.hash() != b2.hash())
                            } else {
                                true
                            }
                        })
                        .flat_map(|v| v.completed_works_iter())
                        .map(|v| SnarkWork {
                            work: v.clone().into(),
                            received_t: meta.time(),
                            sender: own_peer_id,
                        })
                        .collect();

                    store.dispatch(TransitionFrontierAction::Synced {
                        needed_protocol_states: result.needed_protocol_states,
                    });
                    store.dispatch(SnarkPoolAction::JobsUpdate {
                        jobs: result.available_jobs,
                        orphaned_snarks,
                    });
                    return;
                }
                TransitionFrontierSyncAction::Ledger(ref a) => {
                    handle_transition_frontier_sync_ledger_action(a.clone(), &meta, store)
                }
                TransitionFrontierSyncAction::RestoreInit { .. } => {
                    if let Some(stats) = store.service.stats() {
                        if let TransitionFrontierSyncState::BlocksPending { chain, .. } =
                            &store.state.get().transition_frontier.sync
                        {
                            stats.syncing_blocks_init(chain);
                        }
                    }
                }
            }
            a.effects(&meta, store);
        }
        TransitionFrontierAction::Synced { .. } => {
            crate::ledger::LedgerService::clear_preconverted_diffs(&store.service);
            // The commit of a restore's replay ends the restore (I5d1),
            // before the chain put, which a restore holds back.
            if store.dispatch(TransitionFrontierPersistAction::ReplayDone) {
                if let Some(stats) = store.service.stats() {
                    stats.restore_done(meta.time());
                }
                #[cfg(target_family = "wasm")]
                maybe_warm_zkapp_verifier_srs();
            }
            synced_effects(&meta, store);
            // A new best chain: hand it to the frontier store (R20 D4).
            store.dispatch(TransitionFrontierPersistAction::ChainPutInit);
            // Our included work, if the block changed it (P5.4).
            let log = store.state.get().external_snark_worker.included_work();
            if !log.is_empty() {
                crate::external_snark_worker_effectful::ExternalSnarkWorkerService::save_included_work(
                    &mut store.service,
                    log,
                );
            }
            // Save producer history on status changes, when confirmed, at depth k.
            crate::block_producer_effectful::BlockProducerService::save_block_production(
                &mut store.service,
            );
        }
        TransitionFrontierAction::Persist(TransitionFrontierPersistAction::LoadSuccess {
            restored,
        }) => {
            // The replay is this run's first sync: record it as a restore
            // (F-dash3), before `RestoreInit` adds its blocks.
            let Some(PersistRestoreState::Replaying { time, info }) =
                store.state.get().transition_frontier.persist.restore()
            else {
                return;
            };
            if &info.tip != restored.tip().hash() {
                return;
            }
            let record = SyncRestored {
                generation: info.generation,
                attempt: info.attempt,
                root: info.root.clone(),
                root_height: info.root_height,
                tip: info.tip.clone(),
                tip_height: info.tip_height,
                blocks: info.blocks,
                ledgers: info.ledgers,
                load_start: info.load_started,
                load_ms: info.timings.total_ms,
                replay_start: *time,
                replay_end: None,
                failed: None,
            };
            if let Some(stats) = store.service.stats() {
                stats.restore_start(&restored.root, restored.tip(), &restored.ledgers, record);
            }
        }
        TransitionFrontierAction::Persist(TransitionFrontierPersistAction::ReplayFailed {
            error,
        }) => {
            // Close the restore's record as failed (F-dash3): the node
            // bootstraps, and the next sync target starts a fresh record.
            if let Some(stats) = store.service.stats() {
                stats.restore_failed(meta.time(), &error);
            }
        }
        TransitionFrontierAction::Persist(_) => {}
        TransitionFrontierAction::PersistEffect(a) => {
            a.effects(&meta, store);
        }
        TransitionFrontierAction::GenesisLedgersLoadInit => {}
        TransitionFrontierAction::GenesisLedgersLoadSuccess => {
            // GenesisInject ran while ledger-dependent work was held.
            if let Some(best_tip) = store.state().transition_frontier.best_tip().cloned() {
                store.dispatch(BlockProducerAction::BestTipUpdate { best_tip });
            }
        }
        // The native/web event loop returns the terminal startup error.
        TransitionFrontierAction::GenesisLedgersLoadError { .. } => {}
        TransitionFrontierAction::LedgerRecovery { block_hash, error } => {
            crate::ledger::LedgerService::clear_preconverted_diffs(&store.service);
            mina_core::error!(meta.time(); kind = "LedgerRecovery",
                summary = "local ledger failure; frontier quarantined, resync scheduled",
                block_hash = block_hash.to_string(), error = error);
            if store.state().transition_frontier.persist.is_replaying() {
                store.dispatch(crate::transition_frontier::persist::TransitionFrontierPersistAction::ReplayFailed { error });
            }
        }
        TransitionFrontierAction::SyncFailed { .. } => {
            crate::ledger::LedgerService::clear_preconverted_diffs(&store.service);
            // TODO(SEC): disconnect/blacklist peers that caused this.
        }
        TransitionFrontierAction::PrefetchPoll => {
            prefetch_poll_effects(&meta, store);
        }
        TransitionFrontierAction::PrefetchBlockSuccess { block, .. } => {
            if store
                .state()
                .transition_frontier
                .prefetch
                .blocks_ready
                .contains_key(block.hash())
            {
                let check_early = store
                    .state()
                    .transition_frontier
                    .sync
                    .may_check_proofs_early(&block);
                crate::ledger::LedgerService::preconvert_block_diff(
                    &store.service,
                    block,
                    check_early,
                );
            }
            let has_webrtc = store.state().p2p.ready().is_some_and(|p2p| {
                p2p.ready_peers_iter()
                    .any(|(pid, _)| !p2p.is_libp2p_peer(pid))
            });
            if has_webrtc {
                store.dispatch(TransitionFrontierAction::PrefetchPoll);
            }
        }
        TransitionFrontierAction::PrefetchStagedPartsPending { .. }
        | TransitionFrontierAction::PrefetchBlockPending { .. }
        | TransitionFrontierAction::PrefetchBlockError { .. } => {}
        TransitionFrontierAction::PrefetchStagedPartsSuccess { .. }
        | TransitionFrontierAction::PrefetchStagedPartsError { .. } => {
            // The peer's RPC slot is now free to help with snarked ledger sync.
            store.dispatch(TransitionFrontierSyncLedgerSnarkedAction::PeersQuery);
        }
        TransitionFrontierAction::PrefetchSnarkedPending { .. }
        | TransitionFrontierAction::PrefetchSnarkedAdopt { .. } => {}
        TransitionFrontierAction::PrefetchSnarkedSuccess { response, .. } => {
            let need_now = !response.is_child_accounts()
                || store
                    .state()
                    .transition_frontier
                    .prefetch
                    .last_poll_at
                    .is_none_or(|t| {
                        meta.time()
                            .checked_sub(t)
                            .is_some_and(|d| d >= std::time::Duration::from_millis(15))
                    });
            if need_now {
                store.dispatch(TransitionFrontierAction::PrefetchPoll);
            }
        }
        TransitionFrontierAction::PrefetchSnarkedError { .. } => {
            let need_now = store
                .state()
                .transition_frontier
                .prefetch
                .last_poll_at
                .is_none_or(|t| {
                    meta.time()
                        .checked_sub(t)
                        .is_some_and(|d| d >= std::time::Duration::from_millis(15))
                });
            if need_now {
                store.dispatch(TransitionFrontierAction::PrefetchPoll);
            }
        }
    }
}

fn preverify_tail_blocks_for_sync<S: crate::Service>(
    store: &redux::Store<crate::State, S, crate::Action>,
) {
    let sync = &store.state().transition_frontier.sync;
    let TransitionFrontierSyncState::BlocksPending { chain, .. } = sync else {
        return;
    };
    // Only pre-verify during multi-block catch-up so synced nodes and block
    // producers do not duplicate proof work on live gossip or own blocks.
    if sync.pending_count() <= 1 {
        return;
    }
    let Some(root_staged_hashes) = chain
        .first()
        .and_then(|b| b.block())
        .map(|r| r.staged_ledger_hashes().clone())
    else {
        return;
    };
    let tail_blocks: Vec<_> = chain
        .iter()
        .filter_map(|b| match b {
            super::sync::TransitionFrontierSyncBlockState::FetchSuccess { block, .. } => {
                sync.may_check_proofs_early(block).then(|| block.clone())
            }
            _ => None,
        })
        .collect();
    if !tail_blocks.is_empty() {
        crate::ledger::LedgerService::preverify_tail_zkapps(
            &store.service,
            root_staged_hashes,
            tail_blocks,
        );
    }
}

/// On wasm, warm the wrap-curve (`Fq`) SRS and zkApp verifier index templates
/// once on the Rayon pool after the initial best-tip block proof has been
/// checked: once staking hashes finish, on entering `BlocksPending`, or when a
/// restore from the frontier store is done. Not at the start of the restore:
/// the warm-up would take the Rayon pool from the blocks it applies, and only
/// the last few of them have zkApp proofs to check, if any.
#[cfg(target_family = "wasm")]
fn maybe_warm_zkapp_verifier_srs() {
    if !crate::ledger::ledger_manager::can_check_proofs_early() {
        return;
    }
    static ZKAPP_SRS_WARM_SPAWNED: std::sync::Once = std::sync::Once::new();
    ZKAPP_SRS_WARM_SPAWNED.call_once(|| {
        rayon::spawn(|| {
            ledger::proofs::verifiers::warm_zkapp_verifier_srs_parallel();
        });
    });
}

fn prefetch_poll_effects<S: crate::Service>(
    meta: &redux::ActionMeta,
    store: &mut redux::Store<crate::State, S, crate::Action>,
) {
    use crate::p2p::{
        channels::{
            rpc::{P2pChannelsRpcAction, P2pRpcId, P2pRpcRequest},
            streaming_rpc::{P2pChannelsStreamingRpcAction, P2pStreamingRpcRequest},
        },
        PeerId,
    };

    let now = meta.time();
    let account_depth = LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT;
    let (
        target_best_tip,
        root_block,
        blocks_inbetween,
        in_staged,
        active_snarked_queue_empty,
        staking_past_hashes,
    ) = {
        let sync = &store.state().transition_frontier.sync;
        let (TransitionFrontierSyncState::StakingLedgerPending(sub)
        | TransitionFrontierSyncState::NextEpochLedgerPending(sub)
        | TransitionFrontierSyncState::RootLedgerPending(sub)) = sync
        else {
            return;
        };
        let active_queue_empty = sub.ledger.snarked().is_some_and(|snarked| {
            matches!(
                snarked,
                super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
                    queue, ..
                } if queue.is_empty()
            )
        });
        let staking_past_hashes = match sync {
            TransitionFrontierSyncState::StakingLedgerPending(sub) => {
                sub.ledger.snarked().is_some_and(|snarked| match snarked {
                    super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
                        queue,
                        pending_addresses,
                        ..
                    } => {
                        !queue.keys().any(|a| a.length() < account_depth)
                            && !pending_addresses.keys().any(|a| a.length() < account_depth)
                    }
                    super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncSuccess { .. }
                    | super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::Success { .. } => true,
                    _ => false,
                })
            }
            _ => true,
        };
        (
            sub.best_tip.clone(),
            sub.root_block.clone(),
            sub.blocks_inbetween.clone(),
            sub.ledger.staged().is_some(),
            active_queue_empty,
            staking_past_hashes,
        )
    };

    let has_libp2p = store.state().p2p.ready().is_some_and(|p2p| {
        p2p.ready_peers_iter()
            .any(|(pid, _)| p2p.is_libp2p_peer(pid))
    });

    #[cfg(target_family = "wasm")]
    if staking_past_hashes {
        maybe_warm_zkapp_verifier_srs();
    }

    let staking_ledger_is_fast = {
        let tf = &store.state().transition_frontier;
        matches!(
            tf.sync,
            TransitionFrontierSyncState::StakingLedgerPending(_)
        ) && tf.prefetch.accounts_speed.is_fast()
    };

    // 1. Speculatively fetch RootStagedParts:
    //    - On libp2p: 1 idle libp2p peer once >= 2 peers are ready.
    //    - On WebRTC: STAGED-SPLIT (forward + reverse streams on the separate
    //      `StreamingRpc` DataChannel) across up to `staged_ledger_streams`
    //      ready WebRTC relays so the ~45 MB staged-ledger download runs in
    //      parallel with snarked ledger sync.
    if !in_staged {
        let root_hash = root_block.hash().clone();
        let (has_ready, in_flight_for_root) = {
            let pf = &store.state().transition_frontier.prefetch;
            let ready = pf
                .staged_parts_ready
                .as_ref()
                .is_some_and(|r| r.block_hash == root_hash);
            let in_flight: Vec<_> = pf
                .staged_parts_in_flight
                .iter()
                .filter(|f| f.block_hash == root_hash)
                .cloned()
                .collect();
            (ready, in_flight)
        };
        if !has_ready {
            if has_libp2p {
                if in_flight_for_root.is_empty() {
                    let staged_candidate = store.state().p2p.ready().and_then(|p2p| {
                        if p2p.ready_peers_iter().count() < 2 {
                            return None;
                        }
                        let tf = &store.state().transition_frontier;
                        let probe_req = P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(
                            root_hash.clone(),
                        );
                        let mut candidates = Vec::new();
                        for (peer_id, peer) in p2p.ready_peers_iter() {
                            if !p2p.is_libp2p_peer(peer_id)
                                || !peer.channels.can_send_rpc(&probe_req)
                            {
                                continue;
                            }
                            if tf.staged_parts_refusals.contains_key(peer_id)
                                || !tf.prefetch.may_ask_staged_early(peer_id, &root_hash, now)
                            {
                                continue;
                            }
                            let has_tip = peer.best_tip.as_ref().is_some_and(|tip| {
                                tip.hash() == target_best_tip.hash()
                                    || tip.pred_hash() == target_best_tip.hash()
                                    || tip.hash() == target_best_tip.pred_hash()
                            });
                            if has_tip {
                                candidates.push((*peer_id, peer.channels.next_local_rpc_id()));
                            }
                        }
                        p2p.plan_sync_peers(
                            candidates
                                .into_iter()
                                .map(|(peer_id, rpc_id)| (peer_id, (peer_id, rpc_id), 1)),
                            now,
                        )
                        .into_ordered()
                        .map(|(item, _)| item)
                        .next()
                    });

                    if let Some((peer_id, rpc_id)) = staged_candidate {
                        store.dispatch(P2pChannelsRpcAction::RequestSend {
                            peer_id,
                            id: rpc_id,
                            request: Box::new(
                                P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(root_hash),
                            ),
                            on_init: Some(redux::callback!(
                                on_prefetch_staged_parts_rpc_request(
                                    (peer_id: PeerId, rpc_id: P2pRpcId, request: P2pRpcRequest)
                                ) -> crate::Action {
                                    let P2pRpcRequest::StagedLedgerAuxAndPendingCoinbasesAtBlock(
                                        block_hash,
                                    ) = request
                                    else {
                                        unreachable!()
                                    };
                                    TransitionFrontierAction::PrefetchStagedPartsPending {
                                        block_hash,
                                        peer_id,
                                        rpc_id,
                                        is_streaming: false,
                                    }
                                }
                            )),
                        });
                    }
                }
            } else if staking_ledger_is_fast {
                let max_streams = store.state().p2p.ready().map_or(1, |p2p| {
                    if p2p.config.limits.staged_ledger_streams() > 1 {
                        2
                    } else {
                        1
                    }
                });
                if in_flight_for_root.len() < max_streams {
                    // WebRTC STAGED-SPLIT speculative prefetch on `StreamingRpc`.
                    // Wait until StakingEpoch finishes its tiny ChildHashes tree
                    // walk (~1.3s) so 1.5 MB streaming chunks do not starve the
                    // sequential hash walk or initial relay RTT measurements on
                    // the shared SCTP connection.
                    let (webrtc_candidates, live_forward, live_reverse): (
                        Vec<(PeerId, P2pRpcId, bool)>,
                        Option<PeerId>,
                        Option<PeerId>,
                    ) = store
                        .state()
                        .p2p
                        .ready()
                        .map(|p2p| {
                            let tf = &store.state().transition_frontier;
                            let mut live_fwd = None;
                            let mut live_rev = None;
                            for f in &in_flight_for_root {
                                let is_from_last = p2p
                                    .get_ready_peer(&f.peer_id)
                                    .and_then(|p| p.channels.streaming_rpc.pending_local_rpc())
                                    .is_some_and(|r| r.is_from_last());
                                if is_from_last {
                                    live_rev = Some(f.peer_id);
                                } else {
                                    live_fwd = Some(f.peer_id);
                                }
                            }
                            let mut candidates = Vec::new();
                            for (peer_id, peer) in p2p.ready_peers_iter() {
                                let takes_from_last =
                                    super::sync::ledger::staged::takes_staged_ledger_from_last(
                                        p2p, peer_id,
                                    );
                                // Restrict speculative streaming prefetches to
                                // peers that advertise `staged_ledger_from_last`
                                // (and therefore support `RequestCancel`), so a
                                // root change never leaves a legacy relay busy
                                // streaming an obsolete root.
                                if p2p.is_libp2p_peer(peer_id)
                                    || !takes_from_last
                                    || !peer.channels.streaming_rpc.can_send_request()
                                    || in_flight_for_root.iter().any(|f| f.peer_id == *peer_id)
                                {
                                    continue;
                                }
                                if tf.staged_parts_refusals.contains_key(peer_id)
                                    || tf.prefetch.staged_failed_peers.get(peer_id).is_some_and(
                                        |t| {
                                            now.checked_sub(*t).is_some_and(|d| {
                                                d < std::time::Duration::from_secs(10)
                                            })
                                        },
                                    )
                                {
                                    continue;
                                }
                                candidates.push((
                                    *peer_id,
                                    peer.channels.next_local_rpc_id(),
                                    takes_from_last,
                                ));
                            }
                            let ordered = p2p
                                .plan_sync_peers(candidates.into_iter().map(|c| (c.0, c, 1)), now)
                                .into_ordered()
                                .map(|(item, _)| item)
                                .collect();
                            (ordered, live_fwd, live_rev)
                        })
                        .unwrap_or_default();

                    let mut live_forward = live_forward;
                    let mut live_reverse = live_reverse;
                    let mut active_count = in_flight_for_root.len();
                    for (peer_id, rpc_id, takes_from_last) in webrtc_candidates {
                        if active_count >= max_streams {
                            break;
                        }
                        let (request, is_rev) = match (live_forward, live_reverse) {
                            (None, None) => (
                                P2pStreamingRpcRequest::StagedLedgerParts(root_hash.clone()),
                                false,
                            ),
                            (Some(other), None)
                                if takes_from_last
                                    && store.state().p2p.ready().is_some_and(|p2p| {
                                        super::sync::ledger::staged::takes_staged_ledger_from_last(
                                            p2p, &other,
                                        )
                                    }) =>
                            {
                                (
                                    P2pStreamingRpcRequest::StagedLedgerPartsFromLast(
                                        root_hash.clone(),
                                    ),
                                    true,
                                )
                            }
                            (None, Some(other))
                                if takes_from_last
                                    && store.state().p2p.ready().is_some_and(|p2p| {
                                        super::sync::ledger::staged::takes_staged_ledger_from_last(
                                            p2p, &other,
                                        )
                                    }) =>
                            {
                                (
                                    P2pStreamingRpcRequest::StagedLedgerParts(root_hash.clone()),
                                    false,
                                )
                            }
                            _ => continue,
                        };
                        if store.dispatch(P2pChannelsStreamingRpcAction::RequestSend {
                            peer_id,
                            id: rpc_id,
                            request: Box::new(request),
                            on_init: Some(redux::callback!(
                                on_prefetch_staged_parts_streaming_request(
                                    (peer_id: PeerId, rpc_id: P2pRpcId, request: P2pStreamingRpcRequest)
                                ) -> crate::Action {
                                    let (P2pStreamingRpcRequest::StagedLedgerParts(block_hash)
                                    | P2pStreamingRpcRequest::StagedLedgerPartsFromLast(block_hash)) =
                                        request;
                                    TransitionFrontierAction::PrefetchStagedPartsPending {
                                        block_hash,
                                        peer_id,
                                        rpc_id,
                                        is_streaming: true,
                                    }
                                }
                            )),
                        }) {
                            if is_rev {
                                live_reverse = Some(peer_id);
                            } else {
                                live_forward = Some(peer_id);
                            }
                            active_count += 1;
                        }
                    }
                }
            }
        }
    }

    // 2. Speculatively prefetch NumAccounts + ChildHashes (~150 KB) for
    //    upcoming snarked ledgers (NextEpoch, RootSnarked), and fill idle peer
    //    slots during active-ledger tails with dirty ChildAccounts batches.
    //    Run before block prefetch so critical-path snarked ledgers claim free
    //    WebRTC RPC slots ahead of non-urgent historical blocks.
    snarked_prefetch_poll_effects(meta, store, staking_past_hashes);

    // 3. Speculatively fetch `blocks_inbetween`:
    //    - On OCaml libp2p peers: 1 concurrent Block RPC per peer, paced at
    //      >= 1050 ms/peer.
    //    - On WebRTC peers: once StakingEpoch finishes ChildHashes, fetch the
    //      last `CATCHUP_BLOCK_VERIFY_TAIL_LENGTH` tail blocks immediately (so
    //      their completed-work SNARK proofs pre-verify on Rayon behind snarked
    //      ledger sync), and fill remaining idle RPC slots with blocks once
    //      the active snarked queue drains or during staged ledger sync.
    let (needed_blocks, needed_tail_blocks): (
        Vec<mina_p2p_messages::v2::StateHash>,
        Vec<mina_p2p_messages::v2::StateHash>,
    ) = {
        let tf = &store.state().transition_frontier;
        let room = super::MAX_PREFETCH_BLOCKS_READY
            .saturating_sub(tf.prefetch.blocks_ready.len() + tf.prefetch.blocks_in_flight.len());
        let tail_start = blocks_inbetween
            .len()
            .saturating_sub(super::sync::CATCHUP_BLOCK_VERIFY_TAIL_LENGTH);
        let tail: Vec<_> = blocks_inbetween[tail_start..]
            .iter()
            .filter(|h| {
                !tf.prefetch.blocks_ready.contains_key(*h)
                    && !tf.prefetch.blocks_in_flight.contains_key(*h)
                    && !tf.best_chain.iter().any(|b| b.hash() == *h)
            })
            .take(room)
            .cloned()
            .collect();
        let all: Vec<_> = blocks_inbetween
            .iter()
            .filter(|h| {
                !tf.prefetch.blocks_ready.contains_key(*h)
                    && !tf.prefetch.blocks_in_flight.contains_key(*h)
                    && !tf.best_chain.iter().any(|b| b.hash() == *h)
            })
            .take(room)
            .cloned()
            .collect();
        (all, tail)
    };
    if !needed_blocks.is_empty() {
        let libp2p_block_peers: Vec<(PeerId, P2pRpcId)> = store
            .state()
            .p2p
            .ready()
            .map(|p2p| {
                let tf = &store.state().transition_frontier;
                let mut peers = Vec::new();
                for (peer_id, peer) in p2p.ready_peers_iter() {
                    if !peer.channels.rpc_pipeline.is_ocaml_pipeline()
                        || !peer.channels.can_send_block_request()
                        || !tf.block_peer_query_ready(peer_id, now)
                    {
                        continue;
                    }
                    let paced_ok = tf
                        .prefetch
                        .block_peer_last_sent
                        .get(peer_id)
                        .is_none_or(|t| {
                            now.checked_sub(*t)
                                .is_some_and(|d| d >= std::time::Duration::from_millis(1050))
                        });
                    if paced_ok {
                        peers.push((*peer_id, peer.channels.next_local_rpc_id()));
                    }
                }
                p2p.plan_sync_peers(
                    peers
                        .into_iter()
                        .map(|(peer_id, rpc_id)| (peer_id, (peer_id, rpc_id), 1)),
                    now,
                )
                .into_ordered()
                .map(|(item, _)| item)
                .collect()
            })
            .unwrap_or_default();

        for ((peer_id, rpc_id), block_hash) in libp2p_block_peers
            .into_iter()
            .zip(needed_blocks.iter().cloned())
        {
            store.dispatch(P2pChannelsRpcAction::RequestSend {
                peer_id,
                id: rpc_id,
                request: Box::new(P2pRpcRequest::Block(block_hash)),
                on_init: Some(redux::callback!(
                    on_prefetch_block_rpc_request(
                        (peer_id: PeerId, rpc_id: P2pRpcId, request: P2pRpcRequest)
                    ) -> crate::Action {
                        let P2pRpcRequest::Block(block_hash) = request else {
                            unreachable!()
                        };
                        TransitionFrontierAction::PrefetchBlockPending {
                            block_hash,
                            peer_id,
                            rpc_id,
                        }
                    }
                )),
            });
        }

        // WebRTC block prefetch: always grab the tail blocks immediately so
        // their proofs pre-verify early, and grab remaining blocks whenever
        // active snarked queue is drained or we are in staged sync.
        let webrtc_targets = if in_staged || active_snarked_queue_empty {
            // Tail blocks first so proof verification starts earliest.
            let mut ordered = needed_tail_blocks;
            for h in needed_blocks {
                if !ordered.contains(&h) {
                    ordered.push(h);
                }
            }
            ordered
        } else {
            needed_tail_blocks
        };
        if !has_libp2p && staking_past_hashes && !webrtc_targets.is_empty() {
            let webrtc_peers: Vec<(PeerId, usize)> = store
                .state()
                .p2p
                .ready()
                .map(|p2p| {
                    let tf = &store.state().transition_frontier;
                    let mut peers = Vec::new();
                    for (peer_id, peer) in p2p.ready_peers_iter() {
                        if p2p.is_libp2p_peer(peer_id) || !tf.block_peer_query_ready(peer_id, now) {
                            continue;
                        }
                        let room = peer.channels.block_request_room();
                        let cap = if in_staged || active_snarked_queue_empty {
                            room
                        } else {
                            // Keep snarked sync saturated; use at most 3 slots
                            // per relay for the initial 5 tail blocks.
                            room.min(3)
                        };
                        if cap > 0 {
                            peers.push((*peer_id, cap));
                        }
                    }
                    p2p.plan_sync_peers(peers.into_iter().map(|(pid, cap)| (pid, pid, cap)), now)
                        .into_ordered()
                        .collect()
                })
                .unwrap_or_default();

            let mut target_iter = webrtc_targets.into_iter();
            'outer_webrtc_blocks: for (peer_id, cap) in webrtc_peers {
                for _ in 0..cap {
                    let Some(block_hash) = target_iter.next() else {
                        break 'outer_webrtc_blocks;
                    };
                    let Some(rpc_id) = store
                        .state()
                        .p2p
                        .get_ready_peer(&peer_id)
                        .filter(|p| p.channels.can_send_block_request())
                        .map(|p| p.channels.next_local_rpc_id())
                    else {
                        break;
                    };
                    store.dispatch(P2pChannelsRpcAction::RequestSend {
                        peer_id,
                        id: rpc_id,
                        request: Box::new(P2pRpcRequest::Block(block_hash)),
                        on_init: Some(redux::callback!(
                            on_prefetch_webrtc_block_rpc_request(
                                (peer_id: PeerId, rpc_id: P2pRpcId, request: P2pRpcRequest)
                            ) -> crate::Action {
                                let P2pRpcRequest::Block(block_hash) = request else {
                                    unreachable!()
                                };
                                TransitionFrontierAction::PrefetchBlockPending {
                                    block_hash,
                                    peer_id,
                                    rpc_id,
                                }
                            }
                        )),
                    });
                }
            }
        }
    }
}

fn snarked_prefetch_poll_effects<S: crate::Service>(
    meta: &redux::ActionMeta,
    store: &mut redux::Store<crate::State, S, crate::Action>,
    staking_past_hashes: bool,
) {
    use crate::{
        p2p::{
            channels::rpc::{P2pChannelsRpcAction, P2pRpcId, P2pRpcRequest},
            PeerId,
        },
        transition_frontier::sync::ledger::snarked::{
            child_hashes_query_depth, TransitionFrontierSyncLedgerSnarkedState,
        },
    };
    use mina_p2p_messages::v2::{LedgerHash, MinaLedgerSyncLedgerQueryStableV1};

    let now = meta.time();
    let (active_queue_len, upcoming_hashes): (usize, Vec<LedgerHash>) = {
        let sync = &store.state().transition_frontier.sync;
        let (sub, is_staking) = match sync {
            TransitionFrontierSyncState::StakingLedgerPending(sub) => (sub, true),
            TransitionFrontierSyncState::NextEpochLedgerPending(sub) => (sub, false),
            _ => return,
        };
        let Some(snarked) = sub.ledger.snarked() else {
            return;
        };
        let active_hash = snarked.ledger_hash().clone();
        let active_queue_len = match snarked {
            TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending { queue, .. } => {
                queue.len()
            }
            _ => usize::MAX,
        };
        let mut upcoming = Vec::new();
        let next_hash = sub.best_tip.next_epoch_ledger_hash().clone();
        let root_hash = sub.root_block.snarked_ledger_hash().clone();
        if is_staking && next_hash != active_hash {
            upcoming.push(next_hash.clone());
        }
        if root_hash != active_hash && !upcoming.contains(&root_hash) {
            upcoming.push(root_hash);
        }
        (active_queue_len, upcoming)
    };
    if upcoming_hashes.is_empty() {
        return;
    }

    // Need at least 4 ready peers on libp2p (or >= 2 WebRTC relays on browser)
    // before spending slots on upcoming ledger hashes.
    let (ready_count, webrtc_only) = store.state().p2p.ready().map_or((0, false), |p2p| {
        let count = p2p.ready_peers_iter().count();
        let all_webrtc = count > 0
            && p2p
                .ready_peers_iter()
                .all(|(id, _)| !p2p.is_libp2p_peer(id));
        (count, all_webrtc)
    });
    if ready_count < if webrtc_only { 2 } else { 4 } {
        return;
    }
    if webrtc_only && !staking_past_hashes {
        return;
    }

    // Phase A: Prefetch NumAccounts + WhatChildHashes for each upcoming ledger.
    for target_hash in &upcoming_hashes {
        let (need_num_accounts, num_in_flight_len, hash_items, failed_peers, confirmed_peers) = {
            let pf_opt = store
                .state()
                .transition_frontier
                .prefetch
                .snarked
                .get(target_hash);
            match pf_opt {
                None => (
                    true,
                    0,
                    Vec::new(),
                    std::collections::BTreeMap::new(),
                    std::collections::BTreeSet::new(),
                ),
                Some(pf) if pf.hashes_complete => continue,
                Some(pf) => (
                    pf.num_accounts.is_none(),
                    pf.num_accounts_in_flight.len(),
                    pf.hash_queue
                        .iter()
                        .take(32)
                        .map(|(a, h)| (a.clone(), h.clone()))
                        .collect(),
                    pf.failed_peers.clone(),
                    pf.confirmed_peers.clone(),
                ),
            }
        };

        let peer_ok = |peer_id: &PeerId| {
            failed_peers.get(peer_id).is_none_or(|t| {
                now.checked_sub(*t)
                    .is_some_and(|d| d >= std::time::Duration::from_secs(5))
            })
        };

        if need_num_accounts && num_in_flight_len < 3 {
            let candidates: Vec<(PeerId, P2pRpcId)> = store
                .state()
                .p2p
                .ready()
                .map(|p2p| {
                    let already = store
                        .state()
                        .transition_frontier
                        .prefetch
                        .snarked
                        .get(target_hash);
                    let mut peers = Vec::new();
                    for (peer_id, peer) in p2p.ready_peers_iter() {
                        if (!webrtc_only && !p2p.is_libp2p_peer(peer_id))
                            || !peer.channels.can_send_sync_request()
                            || !peer_ok(peer_id)
                            || already
                                .is_some_and(|pf| pf.num_accounts_in_flight.contains_key(peer_id))
                        {
                            continue;
                        }
                        peers.push((*peer_id, peer.channels.next_local_rpc_id()));
                    }
                    p2p.plan_sync_peers(peers.into_iter().map(|(pid, id)| (pid, (pid, id), 1)), now)
                        .into_ordered()
                        .map(|(item, _)| item)
                        .take(3usize.saturating_sub(num_in_flight_len))
                        .collect()
                })
                .unwrap_or_default();

            for (peer_id, rpc_id) in candidates {
                let lh = target_hash.clone();
                store.dispatch(P2pChannelsRpcAction::RequestSend {
                    peer_id,
                    id: rpc_id,
                    request: Box::new(P2pRpcRequest::LedgerQuery(
                        lh,
                        MinaLedgerSyncLedgerQueryStableV1::NumAccounts,
                    )),
                    on_init: Some(redux::callback!(
                        on_prefetch_snarked_num_accounts(
                            (peer_id: PeerId, rpc_id: P2pRpcId, request: P2pRpcRequest)
                        ) -> crate::Action {
                            let P2pRpcRequest::LedgerQuery(ledger_hash, _) = request else {
                                unreachable!()
                            };
                            let expected_hash = ledger_hash.clone();
                            TransitionFrontierAction::PrefetchSnarkedPending {
                                ledger_hash,
                                address: None,
                                expected_hash,
                                peer_id,
                                rpc_id,
                            }
                        }
                    )),
                });
            }
        } else if !hash_items.is_empty() {
            let peers_with_room: Vec<(PeerId, usize)> = store
                .state()
                .p2p
                .ready()
                .map(|p2p| {
                    let mut peers = Vec::new();
                    for (peer_id, peer) in p2p.ready_peers_iter() {
                        if (!webrtc_only && !p2p.is_libp2p_peer(peer_id)) || !peer_ok(peer_id) {
                            continue;
                        }
                        let room = peer.channels.sync_request_room();
                        if room == 0 {
                            continue;
                        }
                        let cap = if confirmed_peers.contains(peer_id) {
                            room.min(4)
                        } else {
                            1
                        };
                        peers.push((*peer_id, cap));
                    }
                    p2p.plan_sync_peers(peers.into_iter().map(|(pid, cap)| (pid, pid, cap)), now)
                        .into_ordered()
                        .collect()
                })
                .unwrap_or_default();

            let mut item_iter = hash_items.into_iter();
            'outer_hashes: for (peer_id, cap) in peers_with_room {
                for _ in 0..cap {
                    let Some((addr, expected_hash)) = item_iter.next() else {
                        break 'outer_hashes;
                    };
                    let Some(rpc_id) = store
                        .state()
                        .p2p
                        .get_ready_peer(&peer_id)
                        .filter(|p| p.channels.can_send_sync_request())
                        .map(|p| p.channels.next_local_rpc_id())
                    else {
                        break;
                    };
                    let Some(depth) = child_hashes_query_depth(addr.length()) else {
                        continue;
                    };
                    let query = MinaLedgerSyncLedgerQueryStableV1::WhatChildHashes(
                        addr.clone().into(),
                        (depth as u64).into(),
                    );
                    let ledger_hash = target_hash.clone();
                    if store.dispatch(P2pChannelsRpcAction::RequestSend {
                        peer_id,
                        id: rpc_id,
                        request: Box::new(P2pRpcRequest::LedgerQuery(ledger_hash.clone(), query)),
                        on_init: None,
                    }) {
                        store.dispatch(TransitionFrontierAction::PrefetchSnarkedPending {
                            ledger_hash,
                            address: Some(addr),
                            expected_hash,
                            peer_id,
                            rpc_id,
                        });
                    }
                }
            }
        }
    }

    // Phase B: Tail-overlap ChildAccounts prefetch for the immediate next
    // ledger once the active ledger's queue is completely empty and peers
    // have spare pipeline slots sitting idle. Always reserve 8 slots per peer
    // so active-ledger tail hedges never wait behind prefetches.
    if active_queue_len > 0 {
        return;
    }
    let next_target = &upcoming_hashes[0];
    let (acct_items, failed_peers, confirmed_peers) = {
        let Some(pf) = store
            .state()
            .transition_frontier
            .prefetch
            .snarked
            .get(next_target)
        else {
            return;
        };
        let budget = pf.acct_request_budget();
        if budget == 0 {
            return;
        }
        (
            pf.acct_queue
                .iter()
                .take(budget.min(256))
                .map(|(a, h)| (a.clone(), h.clone()))
                .collect::<Vec<_>>(),
            pf.failed_peers.clone(),
            pf.confirmed_peers.clone(),
        )
    };
    if acct_items.is_empty() {
        return;
    }

    let peers_with_room: Vec<(PeerId, usize)> = store
        .state()
        .p2p
        .ready()
        .map(|p2p| {
            let mut peers = Vec::new();
            for (peer_id, peer) in p2p.ready_peers_iter() {
                if !webrtc_only && !p2p.is_libp2p_peer(peer_id) {
                    continue;
                }
                if failed_peers.get(peer_id).is_some_and(|t| {
                    now.checked_sub(*t)
                        .is_some_and(|d| d < std::time::Duration::from_secs(5))
                }) {
                    continue;
                }
                let reserve = if webrtc_only { 2 } else { 8 };
                let room = peer.channels.sync_request_room().saturating_sub(reserve);
                if room > 0 {
                    let cap = if confirmed_peers.contains(peer_id) {
                        room
                    } else {
                        1
                    };
                    peers.push((*peer_id, cap));
                }
            }
            p2p.plan_sync_peers(peers.into_iter().map(|(pid, room)| (pid, pid, room)), now)
                .into_ordered()
                .collect()
        })
        .unwrap_or_default();

    let mut item_iter = acct_items.into_iter();
    'outer_accts: for (peer_id, room) in peers_with_room {
        for _ in 0..room {
            let Some((addr, expected_hash)) = item_iter.next() else {
                break 'outer_accts;
            };
            let Some(rpc_id) = store
                .state()
                .p2p
                .get_ready_peer(&peer_id)
                .filter(|p| p.channels.can_send_sync_request())
                .map(|p| p.channels.next_local_rpc_id())
            else {
                break;
            };
            let query = MinaLedgerSyncLedgerQueryStableV1::WhatContents(addr.clone().into());
            let ledger_hash = next_target.clone();
            if store.dispatch(P2pChannelsRpcAction::RequestSend {
                peer_id,
                id: rpc_id,
                request: Box::new(P2pRpcRequest::LedgerQuery(ledger_hash.clone(), query)),
                on_init: None,
            }) {
                store.dispatch(TransitionFrontierAction::PrefetchSnarkedPending {
                    ledger_hash,
                    address: Some(addr),
                    expected_hash,
                    peer_id,
                    rpc_id,
                });
            }
        }
    }
}

fn synced_effects<S: crate::Service>(
    meta: &redux::ActionMeta,
    store: &mut redux::Store<crate::State, S, crate::Action>,
) {
    let TransitionFrontierState {
        best_chain,
        root_history,
        chain_diff,
        ..
    } = &store.state.get().transition_frontier;

    let Some(best_tip) = best_chain.last() else {
        return;
    };
    if let Some(stats) = store.service.stats() {
        stats.new_best_chain(meta.time(), best_chain, root_history.newest(None));
    }

    let chain_diff = chain_diff.clone();

    // publish new best tip.
    let best_tip = best_tip.clone();
    for peer_id in store.state().p2p.ready_peers() {
        store.dispatch(P2pChannelsBestTipAction::ResponseSend {
            peer_id,
            best_tip: best_tip.block.clone(),
        });
    }
    // TODO this should be handled by a callback
    // If this get dispatched, we received block from libp2p.
    let message_id = store.state().p2p.ready().and_then(|p2p| {
        let mcache = &p2p.network.scheduler.broadcast_state.mcache;
        mcache.block_message_id(best_tip.hash(), best_tip.header())
    });
    if !message_id.is_some_and(|message_id| {
        store.dispatch(P2pNetworkPubsubAction::BroadcastValidatedMessage {
            message_id: crate::p2p::BroadcastMessageId::MessageId { message_id },
        })
    }) {
        // Otherwise, if the block came from a WebRTC peer and from no libp2p
        // peer, inject it in libp2p. Its enabling condition checks that, so a
        // block a libp2p peer gave us by RPC, which that peer has already, is
        // not gossiped in our own encoding.
        let reencoded = store.dispatch(P2pNetworkPubsubAction::WebRtcRebroadcast {
            message: GossipNetMessageV2::NewState(best_tip.block().clone()),
        });
        // One line per best tip that didn't come as libp2p gossip, so a log
        // shows which blocks we put on libp2p in our own encoding, and where
        // the others came from.
        let source = store.state().p2p.ready().and_then(|p2p| {
            p2p.network
                .scheduler
                .broadcast_state
                .block_sources
                .get(best_tip.hash())
        });
        mina_core::log::debug!(
            meta.time();
            kind = "TransitionFrontierSyncedBestTipGossip",
            summary = if reencoded {
                "best tip gossiped to libp2p peers in our own encoding"
            } else {
                "best tip not gossiped in our own encoding"
            },
            reencoded,
            state_hash = best_tip.hash().to_string(),
            height = best_tip.height(),
            from_libp2p = source.map(|s| s.libp2p),
            from_webrtc = source.map(|s| s.webrtc),
        );
    }

    let best_tip_hash = best_tip.merkle_root_hash().clone();
    store.dispatch(TransitionFrontierCandidateAction::Prune {
        best_tip: best_tip.block.clone(),
    });
    store.dispatch(TransactionPoolAction::BestTipChanged {
        best_tip_hash,
        diff: chain_diff,
    });
    store.dispatch(BlockProducerAction::BestTipUpdate {
        best_tip: best_tip.block.clone(),
    });
}

// Handling of the actions related to the synchronization of a target ledger
// in either one of the epoch ledgers or the root of the transition frontier
// happens here. These are part of the bootstrap process and should not happen
// again unless the node needs to re-bootstrap (either because of a reorg or
// a long desync).
fn handle_transition_frontier_sync_ledger_action<S: crate::Service>(
    action: TransitionFrontierSyncLedgerAction,
    meta: &redux::ActionMeta,
    store: &mut redux::Store<crate::State, S, crate::Action>,
) {
    match action {
        TransitionFrontierSyncLedgerAction::Init => {
            transition_frontier_sync_ledger_init_effects(meta, store);
        }
        TransitionFrontierSyncLedgerAction::LocalSnarkedSuccess => {
            transition_frontier_sync_ledger_snarked_success_effects(meta, store);
        }
        TransitionFrontierSyncLedgerAction::Snarked(a) => {
            match a {
                TransitionFrontierSyncLedgerSnarkedAction::PeerQueryAddressInit {
                    ref address,
                    ..
                } => {
                    if let Some(stats) = store.service.stats() {
                        let (start, end) = (meta.time(), meta.time());
                        if let Some(kind) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger_target_kind()
                        {
                            if address.length() < LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT {
                                stats.syncing_ledger(
                                    kind,
                                    SyncingLedger::FetchHashes { start, end },
                                );
                            } else {
                                stats.syncing_ledger(
                                    kind,
                                    SyncingLedger::FetchAccounts { start, end },
                                );
                            }
                        }
                    }
                }
                TransitionFrontierSyncLedgerSnarkedAction::PeerQueryAddressSuccess {
                    peer_id,
                    rpc_id,
                    ref response,
                } => {
                    if let Some(stats) = store.service.stats() {
                        if let Some((kind, start, end)) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger()
                            .and_then(|s| s.snarked())
                            .and_then(|s| {
                                Some((s.target().kind, s.peer_address_query_get(&peer_id, rpc_id)?))
                            })
                            .map(|(kind, (_, s))| (kind, s.time, meta.time()))
                        {
                            if response.is_child_hashes() {
                                stats.syncing_ledger(
                                    kind,
                                    SyncingLedger::FetchHashes { start, end },
                                );
                            } else if response.is_child_accounts() {
                                stats.syncing_ledger(
                                    kind,
                                    SyncingLedger::FetchAccounts { start, end },
                                );
                            }
                        }
                    }
                }
                TransitionFrontierSyncLedgerSnarkedAction::ChildHashesAccepted { .. } => {
                    let staking_hashes_just_finished = matches!(
                        &store.state().transition_frontier.sync,
                        TransitionFrontierSyncState::StakingLedgerPending(sub)
                            if sub.ledger.snarked().is_some_and(|s| matches!(
                                s,
                                super::sync::ledger::snarked::TransitionFrontierSyncLedgerSnarkedState::MerkleTreeSyncPending {
                                    queue,
                                    pending_addresses,
                                    ..
                                } if !queue
                                    .keys()
                                    .any(|a| a.length() < LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT)
                                    && !pending_addresses
                                        .keys()
                                        .any(|a| a.length() < LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT)
                            ))
                    );
                    if staking_hashes_just_finished {
                        store.dispatch(TransitionFrontierAction::PrefetchPoll);
                    }
                }
                TransitionFrontierSyncLedgerSnarkedAction::Success => {
                    transition_frontier_sync_ledger_snarked_success_effects(meta, store);
                }
                _ => {}
            }
            a.effects(meta, store);
        }
        TransitionFrontierSyncLedgerAction::Staged(a) => {
            // TODO(refactor): these should be handled with callbacks or something
            match a {
                TransitionFrontierSyncLedgerStagedAction::PartsFetchPending => {
                    if let Some(stats) = store.service.stats() {
                        if let Some(kind) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger_target_kind()
                        {
                            let (start, end) = (meta.time(), None);
                            stats.syncing_ledger(kind, SyncingLedger::FetchParts { start, end });
                        }
                    }
                }
                TransitionFrontierSyncLedgerStagedAction::PartsFetchSuccess { .. } => {
                    if let Some(stats) = store.service.stats() {
                        let (start, end) = (Timestamp::ZERO, Some(meta.time()));
                        if let Some(kind) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger_target_kind()
                        {
                            stats.syncing_ledger(kind, SyncingLedger::FetchParts { start, end });
                        }
                    }
                }
                TransitionFrontierSyncLedgerStagedAction::PartsPeerFetchError {
                    ref error, ..
                } => {
                    if let Some(stats) = store.service.stats() {
                        stats.staging_ledger_fetch_failure(error, meta.time());
                    }
                }
                TransitionFrontierSyncLedgerStagedAction::ReconstructInit => {
                    if let Some(stats) = store.service.stats() {
                        let (start, end) = (meta.time(), None);
                        if let Some(kind) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger_target_kind()
                        {
                            stats.syncing_ledger(kind, SyncingLedger::ApplyParts { start, end });
                        }
                    }
                }
                TransitionFrontierSyncLedgerStagedAction::ReconstructSuccess { .. } => {
                    if let Some(stats) = store.service.stats() {
                        let (start, end) = (Timestamp::ZERO, Some(meta.time()));
                        if let Some(kind) = store
                            .state
                            .get()
                            .transition_frontier
                            .sync
                            .ledger_target_kind()
                        {
                            stats.syncing_ledger(kind, SyncingLedger::ApplyParts { start, end });
                        }
                    }
                }
                TransitionFrontierSyncLedgerStagedAction::Success => {
                    // TODO(refactor): this one in particular must be a callback, others
                    // are just stats updates
                    transition_frontier_sync_ledger_staged_success_effects(meta, store);
                }
                _ => {}
            }
        }
        TransitionFrontierSyncLedgerAction::Success => {
            match &store.state().transition_frontier.sync {
                TransitionFrontierSyncState::StakingLedgerPending { .. } => {
                    store.dispatch(TransitionFrontierSyncAction::LedgerStakingSuccess);
                }
                TransitionFrontierSyncState::NextEpochLedgerPending { .. } => {
                    store.dispatch(TransitionFrontierSyncAction::LedgerNextEpochSuccess);
                }
                TransitionFrontierSyncState::RootLedgerPending { .. } => {
                    store.dispatch(TransitionFrontierSyncAction::LedgerRootSuccess);
                }
                _ => {}
            }
        }
    }
}
