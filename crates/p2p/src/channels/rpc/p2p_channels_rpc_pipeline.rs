//! Sync requests pipelined to a WebRTC peer (WEB-RELAY-RTT-THROUGHPUT).
//!
//! The RPC channel has one request slot, [`P2pChannelsRpcState`]'s `local`:
//! each request waits for the answer to the one before. A ledger sync asks
//! tens of thousands of questions of up to 64 accounts each (about 16 KB of
//! answer), so a web node 160 ms from its relay got about one answer a round
//! trip, 0.1 MB/s, and took tens of minutes to bootstrap. The 290 blocks
//! between the root and the best tip came the same way, one a round trip.
//!
//! A WebRTC peer has always taken up to
//! [`MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS`] requests at once (it
//! disconnects at one more), and answers each with its id. So a ledger query
//! or a block request may also go while the slot is taken, as long as the
//! slot and the pipeline together hold no more than that. The peer drops a
//! request from its count when it sends the answer, before we receive it, so
//! it never counts more than we do. libp2p peers, and every other request,
//! keep the single slot.
//!
//! Five a round trip still held a browser 170 ms from its relay to about
//! 1 MB/s from each, so a WebRTC peer now advertises how many it takes in its
//! offer or answer (`max_rpc_requests`, [`advertised_max_rpc_requests`]), and
//! the pipeline fills to that ([`P2pRpcPipeline::peer_limit`]). A peer that
//! advertises nothing predates it and gets five.

use serde::{Deserialize, Serialize};

use super::{
    P2pChannelsRpcState, P2pRpcId, P2pRpcRequest, MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS,
    MAX_P2P_RPC_OCAML_PIPELINE_REQUESTS, MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS,
    MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS,
};

/// What we advertise as the most RPC requests we take at once from a WebRTC
/// peer: [`MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS`].
pub fn advertised_max_rpc_requests() -> u16 {
    MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS as u16
}

/// The most requests to keep unanswered with a peer that advertised
/// `advertised`: at most what we take ourselves, so a peer cannot make us
/// queue more than that, and five for a peer that advertised nothing.
pub fn peer_rpc_limit(advertised: Option<u16>) -> usize {
    advertised.map_or(MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS, |n| {
        usize::from(n).clamp(1, MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS)
    })
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct P2pRpcPipeline {
    /// Whether the peer takes pipelined requests (WebRTC: ledger queries and
    /// blocks; libp2p: ledger queries only).
    pub enabled: bool,
    /// Whether this peer speaks libp2p rather than WebRTC.
    #[serde(default)]
    pub is_libp2p: bool,
    /// The most requests the peer takes at once, the slot's included:
    /// [`peer_rpc_limit`] of what it advertised when it connected, capped at
    /// [`MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS`] for libp2p peers.
    #[serde(default = "default_peer_limit")]
    pub peer_limit: usize,
    /// Unanswered, oldest first.
    pub requests: Vec<P2pRpcPipelined>,
    /// The last one answered, for the answer's callback to find what was
    /// asked, as the slot's `Responded` state does.
    pub responded: Option<(P2pRpcId, Box<P2pRpcRequest>)>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct P2pRpcPipelined {
    /// When it was sent. The deadline that drops the peer counts from here
    /// ([`crate::channels::timed_out_request_expired`]).
    pub sent: redux::Timestamp,
    pub id: P2pRpcId,
    pub request: Box<P2pRpcRequest>,
    /// When it timed out once, and whoever asked was told. As in the slot,
    /// it may still be answered, and a second timeout disconnects the peer.
    pub timed_out: Option<redux::Timestamp>,
}

fn default_peer_limit() -> usize {
    MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS
}

impl Default for P2pRpcPipeline {
    fn default() -> Self {
        Self {
            enabled: false,
            is_libp2p: false,
            peer_limit: default_peer_limit(),
            requests: Vec::new(),
            responded: None,
        }
    }
}

impl P2pRpcPipeline {
    /// `peer_limit`: [`peer_rpc_limit`] of what the peer advertised.
    /// libp2p peers pipeline `LedgerQuery` RPCs up to
    /// [`MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS`].
    pub fn for_peer(is_libp2p: bool, peer_limit: usize) -> Self {
        let peer_limit = if is_libp2p {
            peer_limit.min(MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS)
        } else {
            peer_limit
        };
        Self {
            enabled: true,
            is_libp2p,
            peer_limit,
            ..Default::default()
        }
    }

    /// Identifies OCaml peers by their libp2p Identify agent string. Peer-supplied
    /// agent strings are untrusted, but this only raises outbound `LedgerQuery`
    /// pipeline depth and never relaxes validation or inbound limits.
    pub fn is_ocaml_agent(agent_version: Option<&str>) -> bool {
        agent_version.is_some_and(|agent| agent.contains("codaprotocol/coda"))
    }

    pub fn set_ocaml_peer(&mut self) {
        if self.is_libp2p {
            self.peer_limit = MAX_P2P_RPC_OCAML_PIPELINE_REQUESTS;
        }
    }

    /// Lowers a libp2p peer's limit to our own
    /// ([`crate::P2pLimits::sync_requests_per_peer`]). At 1 only the slot is
    /// left, one request at a time.
    pub fn cap_libp2p(&mut self, max: crate::Limit<usize>) {
        if let (true, crate::Limit::Some(max)) = (self.is_libp2p, max) {
            self.peer_limit = self.peer_limit.min(max.max(1));
        }
    }

    pub fn is_ocaml_pipeline(&self) -> bool {
        self.is_libp2p && self.peer_limit > MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS
    }

    /// The requests that may be pipelined on WebRTC (and timed for sync peer
    /// ranking): the sync's ledger queries and blocks, which it tracks per
    /// request id.
    pub fn takes(request: &P2pRpcRequest) -> bool {
        matches!(
            request,
            P2pRpcRequest::LedgerQuery(..) | P2pRpcRequest::Block(..)
        )
    }

    /// Whether `request` may be pipelined on this peer. Verified OCaml libp2p
    /// peers multiplex `LedgerQuery` and `Block` RPCs over the same stream;
    /// other libp2p peers pipeline `LedgerQuery` only.
    pub fn takes_request(&self, request: &P2pRpcRequest) -> bool {
        if self.is_libp2p {
            matches!(request, P2pRpcRequest::LedgerQuery(..))
                || (self.is_ocaml_pipeline() && matches!(request, P2pRpcRequest::Block(..)))
        } else {
            Self::takes(request)
        }
    }

    /// Whether one more request may go to the pipeline now, beside the
    /// slot's state `slot`. A free slot takes the request itself.
    pub fn has_room(&self, slot: &P2pChannelsRpcState) -> bool {
        let Some((_, slot_req)) = slot.unanswered_local_rpc() else {
            return false;
        };
        self.enabled
            && (!self.is_libp2p
                || matches!(slot_req, P2pRpcRequest::LedgerQuery(..))
                || (self.is_ocaml_pipeline() && matches!(slot_req, P2pRpcRequest::Block(..))))
            && self.requests.len() + 1 < self.peer_limit
    }

    pub fn get(&self, id: P2pRpcId) -> Option<&P2pRpcPipelined> {
        self.requests.iter().find(|r| r.id == id)
    }

    pub fn get_mut(&mut self, id: P2pRpcId) -> Option<&mut P2pRpcPipelined> {
        self.requests.iter_mut().find(|r| r.id == id)
    }

    /// Takes the request `id` out, answered, and keeps it as `responded`.
    pub fn answer(&mut self, id: P2pRpcId) -> bool {
        let Some(pos) = self.requests.iter().position(|r| r.id == id) else {
            return false;
        };
        let answered = self.requests.remove(pos);
        self.responded = Some((answered.id, answered.request));
        true
    }

    pub fn responded_request(&self, id: P2pRpcId) -> Option<&P2pRpcRequest> {
        self.responded
            .as_ref()
            .filter(|(rpc_id, _)| *rpc_id == id)
            .map(|(_, request)| request.as_ref())
    }
}

#[cfg(test)]
mod tests {
    use mina_p2p_messages::v2::{LedgerHash, MinaLedgerSyncLedgerQueryStableV1};

    use super::*;
    use crate::channels::rpc::{P2pRpcLocalState, P2pRpcRemoteState};

    fn at(secs: u64) -> redux::Timestamp {
        redux::Timestamp::new(1_000_000_000_000 + secs * 1_000_000_000)
    }

    fn query() -> P2pRpcRequest {
        P2pRpcRequest::LedgerQuery(
            LedgerHash::zero(),
            MinaLedgerSyncLedgerQueryStableV1::NumAccounts,
        )
    }

    fn slot(local: P2pRpcLocalState) -> P2pChannelsRpcState {
        P2pChannelsRpcState::Ready {
            time: at(0),
            local,
            remote: P2pRpcRemoteState {
                pending_requests: Default::default(),
                last_responded: redux::Timestamp::ZERO,
            },
        }
    }

    fn pipelined(id: P2pRpcId) -> P2pRpcPipelined {
        P2pRpcPipelined {
            sent: at(1),
            id,
            request: Box::new(query()),
            timed_out: None,
        }
    }

    /// With the slot taken, a WebRTC peer takes ledger queries until five
    /// are unanswered in all, the most it accepts. Only ledger queries and
    /// blocks are pipelined.
    #[test]
    fn the_pipeline_fills_to_the_peers_limit() {
        let taken = slot(P2pRpcLocalState::Requested {
            time: at(1),
            id: 0,
            request: Box::new(query()),
        });
        let mut pipeline = P2pRpcPipeline::for_peer(false, 5);
        for id in 1..MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS as u64 {
            assert!(pipeline.has_room(&taken));
            pipeline.requests.push(pipelined(id));
        }
        assert_eq!(pipeline.requests.len() + 1, 5);
        assert!(!pipeline.has_room(&taken));

        // A timed-out request still counts: the peer may still be on it.
        pipeline.requests[0].timed_out = Some(at(5));
        assert!(!pipeline.has_room(&taken));

        assert!(P2pRpcPipeline::takes(&query()));
        assert!(P2pRpcPipeline::takes(&P2pRpcRequest::Block(
            mina_p2p_messages::v2::StateHash::zero()
        )));
        assert!(!P2pRpcPipeline::takes(&P2pRpcRequest::BestTipWithProof));
    }

    /// A free slot takes the request itself; libp2p peers pipeline
    /// `LedgerQuery` up to `MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS`, and never
    /// pipeline behind a non-`LedgerQuery` request or for `Block`.
    #[test]
    fn the_pipeline_is_only_behind_a_taken_slot_of_a_webrtc_peer() {
        let free = slot(P2pRpcLocalState::WaitingForRequest { time: at(0) });
        assert!(!P2pRpcPipeline::for_peer(false, 5).has_room(&free));
        assert!(!P2pRpcPipeline::for_peer(true, 5).has_room(&free));
        let taken = slot(P2pRpcLocalState::TimedOut {
            time: at(5),
            sent: at(1),
            id: 0,
            request: Box::new(query()),
        });
        assert!(P2pRpcPipeline::for_peer(false, 5).has_room(&taken));
        let libp2p = P2pRpcPipeline::for_peer(true, 5);
        assert_eq!(libp2p.peer_limit, MAX_P2P_RPC_LIBP2P_PIPELINE_REQUESTS);
        assert!(libp2p.has_room(&taken));
        assert!(libp2p.takes_request(&query()));
        assert!(!libp2p.takes_request(&P2pRpcRequest::Block(
            mina_p2p_messages::v2::StateHash::zero()
        )));
        let taken_block = slot(P2pRpcLocalState::Requested {
            time: at(1),
            id: 0,
            request: Box::new(P2pRpcRequest::Block(
                mina_p2p_messages::v2::StateHash::zero(),
            )),
        });
        assert!(!libp2p.has_room(&taken_block));
    }

    /// A peer that advertised a deeper limit gets that many, up to what we
    /// take ourselves; one that advertised nothing gets five.
    #[test]
    fn the_pipeline_fills_to_what_the_peer_advertised() {
        assert_eq!(peer_rpc_limit(None), MAX_P2P_RPC_REMOTE_CONCURRENT_REQUESTS);
        assert_eq!(peer_rpc_limit(Some(0)), 1);
        assert_eq!(peer_rpc_limit(Some(8)), 8);
        assert_eq!(
            peer_rpc_limit(Some(u16::MAX)),
            MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS
        );
        assert_eq!(
            peer_rpc_limit(Some(advertised_max_rpc_requests())),
            MAX_P2P_RPC_WEBRTC_CONCURRENT_REQUESTS
        );

        let taken = slot(P2pRpcLocalState::Requested {
            time: at(1),
            id: 0,
            request: Box::new(query()),
        });
        let limit = peer_rpc_limit(Some(advertised_max_rpc_requests()));
        let mut pipeline = P2pRpcPipeline::for_peer(false, limit);
        for id in 1..limit as u64 {
            assert!(pipeline.has_room(&taken));
            pipeline.requests.push(pipelined(id));
        }
        assert_eq!(pipeline.requests.len() + 1, limit);
        assert!(!pipeline.has_room(&taken));
        assert_eq!(P2pRpcPipeline::default().peer_limit, 5);
    }

    #[test]
    fn an_answer_leaves_its_request_for_the_callback() {
        let mut pipeline = P2pRpcPipeline::for_peer(false, 5);
        pipeline.requests.extend([pipelined(3), pipelined(4)]);
        assert!(!pipeline.answer(5));
        assert!(pipeline.answer(4));
        assert_eq!(pipeline.requests.len(), 1);
        assert!(pipeline.responded_request(4).is_some());
        assert!(pipeline.responded_request(3).is_none());
        assert!(pipeline.get(3).is_some());
    }
}
