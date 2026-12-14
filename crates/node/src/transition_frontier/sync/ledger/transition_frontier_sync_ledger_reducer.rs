use crate::Substate;

use super::{
    snarked::{
        TransitionFrontierSyncLedgerSnarkedAction, TransitionFrontierSyncLedgerSnarkedState,
    },
    staged::{TransitionFrontierSyncLedgerStagedAction, TransitionFrontierSyncLedgerStagedState},
    TransitionFrontierSyncLedgerAction, TransitionFrontierSyncLedgerActionWithMetaRef,
    TransitionFrontierSyncLedgerState,
};

impl TransitionFrontierSyncLedgerState {
    pub fn reducer(
        mut state_context: crate::Substate<Self>,
        action: TransitionFrontierSyncLedgerActionWithMetaRef<'_>,
        adoption: crate::transition_frontier::PrefetchedSyncAdoption,
    ) {
        // A new fetch of the staged ledger parts starts from the peers whose
        // parts were refused, whatever the target was then.
        let staged_parts_refusals = matches!(
            *action.action(),
            TransitionFrontierSyncLedgerAction::Staged(
                TransitionFrontierSyncLedgerStagedAction::PartsFetchPending
            )
        )
        .then(|| {
            state_context
                .unsafe_get_state()
                .transition_frontier
                .staged_parts_refusals
                .clone()
        })
        .unwrap_or_default();
        let Ok(state) = state_context.get_substate_mut() else {
            // TODO: log or propagate
            return;
        };
        let (action, meta) = action.split();

        match action {
            TransitionFrontierSyncLedgerAction::Init => {}
            TransitionFrontierSyncLedgerAction::LocalSnarkedSuccess => {
                let target = state.target();
                *state = Self::Snarked(TransitionFrontierSyncLedgerSnarkedState::Success {
                    time: meta.time(),
                    target,
                });
            }
            TransitionFrontierSyncLedgerAction::Snarked(action) => {
                if let TransitionFrontierSyncLedgerSnarkedAction::Pending = action {
                    let Self::Init { target, .. } = state else {
                        return;
                    };
                    let s = TransitionFrontierSyncLedgerSnarkedState::pending(
                        meta.time(),
                        target.clone(),
                    );
                    *state = Self::Snarked(s);
                } else {
                    if state.snarked().is_none() {
                        return;
                    };
                    TransitionFrontierSyncLedgerSnarkedState::reducer(
                        Substate::from_compatible_substate(state_context),
                        meta.with_action(action),
                    );
                }
            }
            TransitionFrontierSyncLedgerAction::Staged(
                TransitionFrontierSyncLedgerStagedAction::PartsFetchPending,
            ) => {
                let Self::Snarked(TransitionFrontierSyncLedgerSnarkedState::Success {
                    target, ..
                }) = state
                else {
                    return;
                };
                let mut s = TransitionFrontierSyncLedgerStagedState::pending_after_refusals(
                    meta.time(),
                    target.clone().with_staged().unwrap(),
                    &staged_parts_refusals,
                );
                let mut ready_dispatch = None;
                let mut prevalidated_sender = None;
                let mut prevalidated_invalid = None;
                if let TransitionFrontierSyncLedgerStagedState::PartsFetchPending {
                    target: staged_target,
                    attempts,
                    ..
                } = &mut s
                {
                    if let Some(ready) = adoption.staged_parts_ready {
                        let peer_id = ready.peer_id;
                        let parts = ready.parts;
                        for (partner_peer, partner_rpc_id, partner_time) in ready.partner_peers {
                            attempts.insert(
                                partner_peer,
                                super::staged::PeerStagedLedgerPartsFetchState::Pending {
                                    time: partner_time,
                                    rpc_id: partner_rpc_id,
                                },
                            );
                        }
                        if let Some((expected_hash, cell)) = ready.prevalidated {
                            if expected_hash == staged_target.staged.hashes {
                                match cell.get() {
                                    Some(Ok(valid)) => {
                                        attempts.insert(
                                            peer_id,
                                            super::staged::PeerStagedLedgerPartsFetchState::Success {
                                                time: meta.time(),
                                                parts: super::staged::StagedLedgerAuxAndPendingCoinbasesValidated::Valid(
                                                    valid.clone(),
                                                ),
                                            },
                                        );
                                        prevalidated_sender = Some(peer_id);
                                    }
                                    Some(Err(reason)) => {
                                        attempts.insert(
                                            peer_id,
                                            super::staged::PeerStagedLedgerPartsFetchState::Success {
                                                time: meta.time(),
                                                parts: super::staged::StagedLedgerAuxAndPendingCoinbasesValidated::Invalid(
                                                    parts.clone(),
                                                ),
                                            },
                                        );
                                        prevalidated_invalid =
                                            Some((peer_id, parts.clone(), reason.clone()));
                                    }
                                    None => {}
                                }
                            }
                        }
                        if prevalidated_sender.is_none() && prevalidated_invalid.is_none() {
                            attempts.insert(
                                peer_id,
                                super::staged::PeerStagedLedgerPartsFetchState::Pending {
                                    time: meta.time(),
                                    rpc_id: 0,
                                },
                            );
                            ready_dispatch = Some((peer_id, parts));
                        }
                    } else if !adoption.staged_parts_in_flight.is_empty() {
                        for in_flight in adoption.staged_parts_in_flight {
                            attempts.insert(
                                in_flight.peer_id,
                                super::staged::PeerStagedLedgerPartsFetchState::Pending {
                                    time: in_flight.time,
                                    rpc_id: in_flight.rpc_id,
                                },
                            );
                        }
                    }
                }
                *state = Self::Staged(s);
                if let Some(sender) = prevalidated_sender {
                    let dispatcher = state_context.into_dispatcher();
                    dispatcher
                        .push(TransitionFrontierSyncLedgerStagedAction::PartsPeerValid { sender });
                } else if let Some((sender, parts, reason)) = prevalidated_invalid {
                    let dispatcher = state_context.into_dispatcher();
                    dispatcher.push(TransitionFrontierSyncLedgerStagedAction::PartsPeerInvalid {
                        sender,
                        parts,
                        reason,
                    });
                } else if let Some((peer_id, parts)) = ready_dispatch {
                    let dispatcher = state_context.into_dispatcher();
                    dispatcher.push(
                        TransitionFrontierSyncLedgerStagedAction::PartsPeerFetchSuccess {
                            peer_id,
                            rpc_id: 0,
                            parts,
                        },
                    );
                }
            }
            TransitionFrontierSyncLedgerAction::Staged(action) => match state {
                Self::Snarked(TransitionFrontierSyncLedgerSnarkedState::Success {
                    target, ..
                }) if matches!(
                    action,
                    TransitionFrontierSyncLedgerStagedAction::ReconstructEmpty
                ) =>
                {
                    let s = TransitionFrontierSyncLedgerStagedState::ReconstructEmpty {
                        time: meta.time(),
                        target: target.clone().with_staged().unwrap(),
                    };
                    *state = Self::Staged(s);
                }
                Self::Staged(_) => TransitionFrontierSyncLedgerStagedState::reducer(
                    Substate::from_compatible_substate(state_context),
                    meta.with_action(action),
                ),
                _ => (),
            },
            TransitionFrontierSyncLedgerAction::Success => {
                match state {
                    Self::Staged(TransitionFrontierSyncLedgerStagedState::Success {
                        target,
                        needed_protocol_states,
                        ..
                    }) => {
                        *state = Self::Success {
                            time: meta.time(),
                            target: target.clone().into(),
                            needed_protocol_states: std::mem::take(needed_protocol_states),
                        };
                    }
                    Self::Snarked(TransitionFrontierSyncLedgerSnarkedState::Success {
                        target,
                        ..
                    }) => {
                        *state = Self::Success {
                            time: meta.time(),
                            target: target.clone(),
                            // No additional protocol states needed for snarked ledger.
                            needed_protocol_states: Default::default(),
                        };
                    }
                    _ => {}
                }
            }
        }
    }
}
