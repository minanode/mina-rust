use mina_core::{action_debug, action_trace, ActionEvent};
use mina_p2p_messages::rpc_kernel::{QueryHeader, QueryID, ResponseHeader};
use serde::{Deserialize, Serialize};

use super::{super::*, *};
use crate::{P2pState, PeerId};

#[derive(Serialize, Deserialize, Debug, Clone, ActionEvent)]
#[action_event(fields(display(addr), display(peer_id), incoming, stream_id, debug(data), fin))]
pub enum P2pNetworkRpcAction {
    Init {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
        incoming: bool,
    },
    #[action_event(level = trace)]
    IncomingData {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
        data: Data,
    },
    #[action_event(expr(log_message(context, message, addr, peer_id, stream_id)))]
    IncomingMessage {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
        message: RpcMessage,
    },
    PrunePending {
        peer_id: PeerId,
        stream_id: StreamId,
        #[serde(default)]
        id: Option<crate::channels::rpc::P2pRpcId>,
    },
    #[action_event(level = trace)]
    Refusal {
        peer_id: PeerId,
        stream_id: StreamId,
        serving: bool,
        block: bool,
    },
    Timeout {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
    },
    HeartbeatSend {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
    },
    OutgoingQuery {
        peer_id: PeerId,
        query: QueryHeader,
        data: Data,
    },
    OutgoingResponse {
        peer_id: PeerId,
        response: ResponseHeader,
        data: Data,
    },
    /// Answers a libp2p `get_staged_ledger_aux_and_pending_coinbases_at_hash`
    /// query with `parts`, which this action encodes: the answer is measured
    /// against its limit and the send budgets first, and encoded only if it
    /// fits.
    OutgoingStagedLedgerResponse {
        peer_id: PeerId,
        response: ResponseHeader,
        parts: std::sync::Arc<crate::channels::rpc::StagedLedgerAuxAndPendingCoinbases>,
    },
    OutgoingData {
        addr: ConnectionAddr,
        peer_id: PeerId,
        stream_id: StreamId,
        data: Data,
        fin: bool,
    },
}

pub enum RpcStreamId {
    Exact(StreamId),
    WithQuery(QueryID),
    AnyIncoming,
    AnyOutgoing,
}

impl P2pNetworkRpcAction {
    pub fn stream_id(&self) -> RpcStreamId {
        match self {
            Self::Init { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::IncomingData { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::IncomingMessage { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::PrunePending { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::Refusal { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::Timeout { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::HeartbeatSend { stream_id, .. } => RpcStreamId::Exact(*stream_id),
            Self::OutgoingQuery { .. } => RpcStreamId::AnyOutgoing,
            Self::OutgoingResponse {
                response: ResponseHeader { id },
                ..
            }
            | Self::OutgoingStagedLedgerResponse {
                response: ResponseHeader { id },
                ..
            } => RpcStreamId::WithQuery(*id),
            Self::OutgoingData { stream_id, .. } => RpcStreamId::Exact(*stream_id),
        }
    }

    pub fn peer_id(&self) -> &PeerId {
        match self {
            Self::Init { peer_id, .. } => peer_id,
            Self::IncomingData { peer_id, .. } => peer_id,
            Self::IncomingMessage { peer_id, .. } => peer_id,
            Self::PrunePending { peer_id, .. } => peer_id,
            Self::Refusal { peer_id, .. } => peer_id,
            Self::Timeout { peer_id, .. } => peer_id,
            Self::HeartbeatSend { peer_id, .. } => peer_id,
            Self::OutgoingQuery { peer_id, .. } => peer_id,
            Self::OutgoingResponse { peer_id, .. } => peer_id,
            Self::OutgoingStagedLedgerResponse { peer_id, .. } => peer_id,
            Self::OutgoingData { peer_id, .. } => peer_id,
        }
    }
}
impl From<P2pNetworkRpcAction> for crate::P2pAction {
    fn from(a: P2pNetworkRpcAction) -> Self {
        Self::Network(a.into())
    }
}

impl redux::EnablingCondition<P2pState> for P2pNetworkRpcAction {
    fn is_enabled(&self, state: &P2pState, time: redux::Timestamp) -> bool {
        let Some(rpc_state) = state.network.find_rpc_state(self) else {
            return false;
        };

        // Malformed RPC streams must eventually release their resources too.
        if matches!(self, Self::Timeout { .. }) {
            return rpc_state.is_timed_out(time);
        }
        if rpc_state.error.is_some() {
            return false;
        }

        #[allow(unused_variables)]
        match self {
            P2pNetworkRpcAction::Init {
                addr,
                peer_id,
                stream_id,
                incoming,
            } => true,
            P2pNetworkRpcAction::IncomingData {
                addr,
                peer_id,
                stream_id,
                data,
            } => true,
            P2pNetworkRpcAction::IncomingMessage {
                addr,
                peer_id,
                stream_id,
                message,
            } => true,
            P2pNetworkRpcAction::PrunePending { .. } => true,
            P2pNetworkRpcAction::Refusal { .. } => true,
            P2pNetworkRpcAction::Timeout { .. } => rpc_state.is_timed_out(time),
            P2pNetworkRpcAction::HeartbeatSend {
                addr,
                peer_id,
                stream_id,
            } => {
                // TODO: if we have an incoming rpc, for which response
                // isn't yet fully flushed to the stream, we will end up
                // adding these heartbeats to the queue. Not necessarily
                // an issue but not a completely correct behavior either.
                rpc_state.should_send_heartbeat(time)
            }
            P2pNetworkRpcAction::OutgoingQuery {
                peer_id,
                query,
                data,
            } => true,
            P2pNetworkRpcAction::OutgoingResponse {
                peer_id,
                response,
                data,
            } => true,
            P2pNetworkRpcAction::OutgoingStagedLedgerResponse { .. } => true,
            P2pNetworkRpcAction::OutgoingData {
                addr,
                peer_id,
                stream_id,
                data,
                fin,
            } => true,
        }
    }
}

fn log_message<T>(
    context: &T,
    message: &RpcMessage,
    addr: &ConnectionAddr,
    peer_id: &PeerId,
    stream_id: &u32,
) where
    T: mina_core::log::EventContext,
{
    match message {
        RpcMessage::Handshake => action_trace!(
            context,
            kind = "P2pNetworkRpcIncomingMessage",
            addr = display(addr),
            peer_id = display(peer_id),
            stream_id,
            message_kind = "handshake"
        ),
        RpcMessage::Heartbeat => action_trace!(
            context,
            kind = "P2pNetworkRpcIncomingMessage",
            addr = display(addr),
            peer_id = display(peer_id),
            stream_id,
            message_kind = "heartbeat"
        ),
        RpcMessage::Query { header, .. } => action_debug!(
            context,
            kind = "P2pNetworkRpcIncomingMessage",
            addr = display(addr),
            peer_id = display(peer_id),
            stream_id,
            message_kind = "query",
            message_header = debug(header)
        ),
        RpcMessage::Response { header, .. } => action_debug!(
            context,
            kind = "P2pNetworkRpcIncomingMessage",
            addr = display(addr),
            peer_id = display(peer_id),
            stream_id,
            message_kind = "response",
            message_header = debug(header)
        ),
    }
}
