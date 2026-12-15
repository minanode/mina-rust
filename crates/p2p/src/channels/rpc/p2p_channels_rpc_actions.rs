use mina_core::ActionEvent;
use redux::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{P2pState, PeerId};

use super::{P2pChannelsRpcState, P2pRpcId, P2pRpcRequest, P2pRpcResponse};

pub type P2pChannelsRpcActionWithMetaRef<'a> = redux::ActionWithMeta<&'a P2pChannelsRpcAction>;

/// The most RPC requests a peer may have unanswered with us at once: a
/// libp2p peer, and what we assume a WebRTC peer takes when it advertises no
/// limit of its own. A peer that sends one more is disconnected.
pub const MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS: usize = 5;
/// The most concurrent `LedgerQuery` RPCs we pipeline to a single libp2p peer
/// at once. Stays below [`MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS`] (safe for
/// Mina Rust peers) and far below OCaml's `Answer_sync_ledger_query` rate
/// limit (`655,360` per 5 min per peer). Other libp2p RPCs keep a single slot.
pub const MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS: usize = 4;
/// The most concurrent `LedgerQuery` RPCs we pipeline to a verified OCaml
/// libp2p peer (`Answer_sync_ledger_query` allows `2^17 = 131,072` req/min).
pub const MAX_P2P_RPC_OCAML_PIPELINE_REQUESTS: usize = 40;
/// The same for a WebRTC peer, which we advertise in our offers and answers
/// (`max_rpc_requests`), so that a peer that knows it can pipeline this many
/// sync requests to us. A browser far from its relay needs a deeper
/// pipeline: each request waits a round trip, so five ledger queries of
/// about 33 KB held a browser 170 ms away to about 1 MB/s from each relay.
pub const MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS: usize = 16;
/// The most sync requests we keep unanswered with one libp2p peer unless the
/// node is told otherwise ([`crate::P2pLimits::sync_requests_per_peer`]). With
/// 40, a node on a slow link has about three times the request timeouts and
/// syncs no sooner. With 8, one far from its peers syncs more slowly.
pub const DEFAULT_SYNC_REQUESTS_PER_PEER: usize = 16;

#[derive(Serialize, Deserialize, Debug, Clone, ActionEvent)]
#[action_event(fields(display(peer_id)))]
pub enum P2pChannelsRpcAction {
    Init {
        peer_id: PeerId,
    },
    Pending {
        peer_id: PeerId,
    },
    Ready {
        peer_id: PeerId,
    },
    RequestSend {
        peer_id: PeerId,
        id: P2pRpcId,
        request: Box<P2pRpcRequest>,
        on_init: Option<redux::Callback<(PeerId, P2pRpcId, P2pRpcRequest)>>,
    },
    Timeout {
        peer_id: PeerId,
        id: P2pRpcId,
    },
    ResponseReceived {
        peer_id: PeerId,
        id: P2pRpcId,
        response: Option<Box<P2pRpcResponse>>,
    },
    RequestReceived {
        peer_id: PeerId,
        id: P2pRpcId,
        request: Box<P2pRpcRequest>,
    },
    /// Response for the request sent by peer is pending. Dispatched when
    /// we need data from an async component, like ledger, for constructing
    /// the response.
    ResponsePending {
        peer_id: PeerId,
        id: P2pRpcId,
    },
    ResponseSend {
        peer_id: PeerId,
        id: P2pRpcId,
        response: Option<Box<P2pRpcResponse>>,
    },
    /// The sync rejected an answer from this WebRTC peer: it no longer
    /// ranks as near (`P2pSyncPeerStats::record_rejected`).
    SyncAnswerRejected {
        peer_id: PeerId,
    },
}

impl P2pChannelsRpcAction {
    pub fn peer_id(&self) -> &PeerId {
        match self {
            Self::Init { peer_id }
            | Self::Pending { peer_id }
            | Self::Ready { peer_id }
            | Self::RequestSend { peer_id, .. }
            | Self::Timeout { peer_id, .. }
            | Self::ResponseReceived { peer_id, .. }
            | Self::RequestReceived { peer_id, .. }
            | Self::ResponsePending { peer_id, .. }
            | Self::ResponseSend { peer_id, .. }
            | Self::SyncAnswerRejected { peer_id } => peer_id,
        }
    }
}

impl redux::EnablingCondition<P2pState> for P2pChannelsRpcAction {
    fn is_enabled(&self, state: &P2pState, time: Timestamp) -> bool {
        match self {
            P2pChannelsRpcAction::Init { peer_id } => state
                .get_ready_peer(peer_id)
                .is_some_and(|p| matches!(p.channels.rpc, P2pChannelsRpcState::Enabled)),
            P2pChannelsRpcAction::Pending { peer_id } => state
                .get_ready_peer(peer_id)
                .is_some_and(|p| matches!(p.channels.rpc, P2pChannelsRpcState::Init { .. })),
            P2pChannelsRpcAction::Ready { peer_id } => state
                .get_ready_peer(peer_id)
                .is_some_and(|p| matches!(p.channels.rpc, P2pChannelsRpcState::Pending { .. })),
            P2pChannelsRpcAction::RequestSend {
                peer_id,
                id,
                request,
                on_init: _,
            } => {
                !matches!(request.as_ref(), P2pRpcRequest::Catchup(_))
                    && state
                        .peers
                        .get(peer_id)
                        .filter(|p| !p.is_libp2p() || request.kind().supported_by_libp2p())
                        .and_then(|p| p.status.as_ready())
                        .is_some_and(|p| {
                            p.channels.can_send_rpc(request)
                                && p.channels.next_local_rpc_id() == *id
                        })
                    && (!matches!(request.as_ref(), P2pRpcRequest::BestTipWithProof)
                        || state.is_best_tip_request_within_budget(peer_id, time))
                    && (!matches!(request.as_ref(), P2pRpcRequest::CompletedSnarks)
                        || state.is_completed_snarks_request_within_budget(peer_id, time))
            }
            P2pChannelsRpcAction::Timeout { peer_id, id } => {
                state
                    .get_ready_peer(peer_id)
                    .is_some_and(|p| p.channels.is_rpc_unanswered(*id))
                    && state.is_peer_rpc_timed_out(peer_id, *id, time)
            }
            P2pChannelsRpcAction::ResponseReceived { peer_id, id, .. } => {
                // TODO(binier): use consensus to enforce that peer doesn't send
                // us inferior block than it has in the past.
                // TODO(binier): validate that response corresponds to request.
                // A request that timed out once may still be answered.
                state
                    .get_ready_peer(peer_id)
                    .is_some_and(|p| p.channels.is_rpc_unanswered(*id))
            }
            P2pChannelsRpcAction::RequestReceived {
                peer_id,
                id,
                request,
            } => {
                (!matches!(request.as_ref(), P2pRpcRequest::Catchup(_))
                    || (state.is_libp2p_peer(peer_id) && state.config.catchup_rpc.allows(peer_id)))
                    && state
                        .get_ready_peer(peer_id)
                        .is_some_and(|p| match &p.channels.rpc {
                            P2pChannelsRpcState::Ready { remote, .. } => {
                                remote.pending_requests.len()
                                    < if state.is_libp2p_peer(peer_id)
                                        && state.config.catchup_rpc.allows(peer_id)
                                    {
                                        super::MAX_CATCHUP_RPC_REQUESTS
                                    } else if state.is_libp2p_peer(peer_id) {
                                        MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS
                                    } else {
                                        MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS
                                    }
                                    && remote.pending_requests.iter().all(|v| v.id != *id)
                            }
                            _ => false,
                        })
            }
            P2pChannelsRpcAction::ResponsePending { peer_id, id } => state
                .get_ready_peer(peer_id)
                .is_some_and(|p| match &p.channels.rpc {
                    P2pChannelsRpcState::Ready { remote, .. } => remote
                        .pending_requests
                        .iter()
                        .any(|v| v.id == *id && !v.is_pending),
                    _ => false,
                }),
            P2pChannelsRpcAction::ResponseSend {
                peer_id,
                id,
                response: _,
            } => {
                #[cfg(feature = "p2p-libp2p")]
                if state.is_libp2p_peer(peer_id) {
                    return state
                        .network
                        .scheduler
                        .rpc_incoming_streams
                        .get(peer_id)
                        .is_some_and(|streams| {
                            streams
                                .values()
                                .any(|stream| stream.pending_incoming.contains_key(id))
                        })
                        && state
                            .get_ready_peer(peer_id)
                            .is_some_and(|p| match &p.channels.rpc {
                                P2pChannelsRpcState::Ready { remote, .. } => {
                                    remote.pending_requests.iter().any(|r| r.id == *id)
                                }
                                _ => false,
                            });
                }

                state.get_ready_peer(peer_id).is_some_and(|p| {
                    match &p.channels.rpc {
                        P2pChannelsRpcState::Ready { remote, .. } => {
                            // TODO(binier): validate that response corresponds to request.
                            remote.pending_requests.iter().any(|v| v.id == *id)
                        }
                        _ => false,
                    }
                })
            }
            P2pChannelsRpcAction::SyncAnswerRejected { peer_id } => state
                .get_ready_peer(peer_id)
                .is_some_and(|p| p.channels.rpc_pipeline.enabled),
        }
    }
}

use crate::channels::P2pChannelsAction;

impl From<P2pChannelsRpcAction> for crate::P2pAction {
    fn from(a: P2pChannelsRpcAction) -> Self {
        Self::Channels(P2pChannelsAction::Rpc(a))
    }
}
