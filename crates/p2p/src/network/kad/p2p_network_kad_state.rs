use std::{collections::BTreeMap, net::SocketAddr, time::Duration};

use malloc_size_of_derive::MallocSizeOf;
use redux::Timestamp;
use serde::{Deserialize, Serialize};

use super::{
    bootstrap::P2pNetworkKadBootstrapState, request::P2pNetworkKadRequestState,
    stream::P2pNetworkKadStreamState, P2pNetworkKadRoutingTable,
};
use crate::{
    bootstrap::{P2pNetworkKadBootstrapRequestStat, P2pNetworkKadBootstrapStats},
    is_time_passed, ConnectionAddr, P2pTimeouts, PeerId, StreamId, StreamState,
};

/// How often a starting node that is short of peers looks for more.
const FAST_RETRY_INTERVAL: Duration = Duration::from_secs(5);
/// How long after the first lookup starts those fast lookups last. A node
/// still short of peers then goes back to `kademlia_bootstrap`, so a node
/// that never reaches the target doesn't query the network for good.
const FAST_RETRY_WINDOW: Duration = Duration::from_secs(120);

/// Kademlia status.
#[derive(Clone, Debug, Default, Serialize, Deserialize, MallocSizeOf)]
#[serde(tag = "type")]
pub enum P2pNetworkKadStatus {
    /// Initial state.
    #[default]
    Init,
    /// Bootstrap is in progress.
    Bootstrapping(super::bootstrap::P2pNetworkKadBootstrapState),
    /// Kademlia is bootstrapped.
    Bootstrapped {
        /// Timestamp of the bootstrap.
        #[ignore_malloc_size_of = "doesn't allocate"]
        time: Timestamp,
        /// Stats for the latest bootstrap process.
        stats: P2pNetworkKadBootstrapStats,
    },
}

impl P2pNetworkKadStatus {
    fn can_bootstrap(&self, now: Timestamp, timeouts: &P2pTimeouts, fast_retry: bool) -> bool {
        match self {
            P2pNetworkKadStatus::Init => true,
            P2pNetworkKadStatus::Bootstrapping(_) => false,
            P2pNetworkKadStatus::Bootstrapped { time, stats } => {
                let timeout = if fast_retry {
                    Some(FAST_RETRY_INTERVAL)
                } else if stats.requests.iter().any(|req| {
                        matches!(req, P2pNetworkKadBootstrapRequestStat::Successful(req) if !req.closest_peers.is_empty())
                    }) {
                        timeouts.kademlia_bootstrap
                    } else {
                        timeouts.kademlia_initial_bootstrap
                    };
                is_time_passed(now, *time, timeout)
            }
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, MallocSizeOf)]
pub struct P2pNetworkKadState {
    pub routing_table: P2pNetworkKadRoutingTable,
    pub latest_request_peers: P2pNetworkKadLatestRequestPeers,
    #[with_malloc_size_of_func = "measurement::requests_map"]
    pub requests: BTreeMap<PeerId, P2pNetworkKadRequestState>,
    pub streams: StreamState<P2pNetworkKadStreamState>,
    pub status: P2pNetworkKadStatus,
    pub filter_addrs: bool,
    pub has_bootstrapped: bool,
    /// When the first lookup started.
    #[serde(default)]
    #[ignore_malloc_size_of = "doesn't allocate"]
    pub first_lookup_at: Option<Timestamp>,
}

impl Default for P2pNetworkKadState {
    fn default() -> Self {
        Self {
            routing_table: Default::default(),
            latest_request_peers: Default::default(),
            requests: Default::default(),
            streams: Default::default(),
            status: Default::default(),
            filter_addrs: std::env::var("MINA_DISCOVERY_FILTER_ADDR")
                .ok()
                .and_then(|s| s.parse().ok())
                .unwrap_or(true),
            has_bootstrapped: false,
            first_lookup_at: None,
        }
    }
}

impl P2pNetworkKadState {
    /// Whether a lookup may start now. `wants_more_peers`: the node has fewer
    /// ready libp2p peers than its target, which brings lookups closer
    /// together, but only for [`FAST_RETRY_WINDOW`] after the first one.
    pub(crate) fn can_bootstrap(
        &self,
        now: Timestamp,
        timeouts: &P2pTimeouts,
        wants_more_peers: bool,
    ) -> bool {
        let starting = self.first_lookup_at.is_none_or(|first| {
            now.checked_sub(first)
                .is_none_or(|elapsed| elapsed < FAST_RETRY_WINDOW)
        });
        self.status
            .can_bootstrap(now, timeouts, wants_more_peers && starting)
    }

    pub fn can_reserve_partial_frame(&self, peer: &PeerId, extra: usize) -> bool {
        self.partial_frame_bytes(None).saturating_add(extra) <= 64 * 1024 * 1024
            && self.partial_frame_bytes(Some(peer)).saturating_add(extra) <= 8 * 1024 * 1024
    }

    /// Only incomplete frames count: completed messages release their input buffer.
    pub fn partial_frame_bytes(&self, peer: Option<&PeerId>) -> usize {
        self.streams
            .iter()
            .filter(|(id, _)| peer.is_none_or(|p| p == *id))
            .flat_map(|(_, streams)| streams.values())
            .map(|stream| match stream {
                P2pNetworkKadStreamState::Incoming(
                    super::stream::P2pNetworkKadIncomingStreamState::PartialRequestReceived {
                        data,
                        ..
                    },
                ) => data.capacity(),
                P2pNetworkKadStreamState::Outgoing(
                    super::stream::P2pNetworkKadOutgoingStreamState::PartialReplyReceived {
                        data,
                        ..
                    },
                ) => data.capacity(),
                _ => 0,
            })
            .sum()
    }

    pub fn expired_partial_frames(
        &self,
        now: Timestamp,
    ) -> Vec<(ConnectionAddr, PeerId, StreamId)> {
        self.streams.iter().flat_map(|(peer_id, streams)| {
            streams.iter().filter_map(move |(stream_id, stream)| {
                let (since, addr) = match stream {
                    P2pNetworkKadStreamState::Incoming(
                        super::stream::P2pNetworkKadIncomingStreamState::PartialRequestReceived { since, addr, .. },
                    ) => (since, addr),
                    P2pNetworkKadStreamState::Outgoing(
                        super::stream::P2pNetworkKadOutgoingStreamState::PartialReplyReceived { since, addr, .. },
                    ) => (since, addr),
                    _ => return None,
                };
                is_time_passed(now, *since, Some(Duration::from_secs(30)))
                    .then_some((*addr, *peer_id, *stream_id))
            })
        }).collect()
    }
    pub fn is_bootstrapped(&self) -> bool {
        matches!(&self.status, P2pNetworkKadStatus::Bootstrapped { .. })
    }

    pub fn bootstrap_state(&self) -> Option<&super::bootstrap::P2pNetworkKadBootstrapState> {
        if let P2pNetworkKadStatus::Bootstrapping(state) = &self.status {
            Some(state)
        } else {
            None
        }
    }

    pub fn bootstrap_state_mut(&mut self) -> Option<&mut P2pNetworkKadBootstrapState> {
        if let P2pNetworkKadStatus::Bootstrapping(state) = &mut self.status {
            Some(state)
        } else {
            None
        }
    }

    pub fn bootstrap_stats(&self) -> Option<&P2pNetworkKadBootstrapStats> {
        match &self.status {
            P2pNetworkKadStatus::Init => None,
            P2pNetworkKadStatus::Bootstrapping(state) => Some(&state.stats),
            P2pNetworkKadStatus::Bootstrapped { stats, .. } => Some(stats),
        }
    }

    pub fn request(&self, peer_id: &PeerId) -> Option<&P2pNetworkKadRequestState> {
        self.requests.get(peer_id)
    }

    pub fn create_request(
        &mut self,
        addr: SocketAddr,
        peer_id: PeerId,
        key: PeerId,
    ) -> Result<&mut P2pNetworkKadRequestState, &P2pNetworkKadRequestState> {
        match self.requests.entry(peer_id) {
            std::collections::btree_map::Entry::Vacant(v) => {
                Ok(v.insert(P2pNetworkKadRequestState {
                    peer_id,
                    key,
                    addr,
                    status: crate::request::P2pNetworkKadRequestStatus::Default,
                }))
            }
            std::collections::btree_map::Entry::Occupied(o) => Err(o.into_mut()),
        }
    }

    pub fn find_kad_stream_state(
        &self,
        peer_id: &PeerId,
        stream_id: &StreamId,
    ) -> Option<&P2pNetworkKadStreamState> {
        self.streams.get(peer_id)?.get(stream_id)
    }

    pub fn create_kad_stream_state(
        &mut self,
        incoming: bool,
        peer_id: &PeerId,
        stream_id: &StreamId,
    ) -> Result<&mut P2pNetworkKadStreamState, &P2pNetworkKadStreamState> {
        match self.streams.entry(*peer_id).or_default().entry(*stream_id) {
            std::collections::btree_map::Entry::Vacant(e) => {
                Ok(e.insert(P2pNetworkKadStreamState::new(incoming)))
            }
            std::collections::btree_map::Entry::Occupied(e) => Err(e.into_mut()),
        }
    }

    pub fn find_kad_stream_state_mut(
        &mut self,
        peer_id: &PeerId,
        stream_id: &StreamId,
    ) -> Option<&mut P2pNetworkKadStreamState> {
        self.streams.get_mut(peer_id)?.get_mut(stream_id)
    }

    pub fn incoming_streams_count(&self, peer_id: &PeerId) -> usize {
        self.streams.get(peer_id).map_or(0, |streams| {
            streams
                .values()
                .filter(|stream| matches!(stream, P2pNetworkKadStreamState::Incoming(_)))
                .count()
        })
    }

    pub fn remove_kad_stream_state(&mut self, peer_id: &PeerId, stream_id: &StreamId) -> bool {
        self.streams
            .get_mut(peer_id)
            .is_some_and(|m| m.remove(stream_id).is_some())
    }
}

#[derive(
    Clone,
    Debug,
    Default,
    Serialize,
    Deserialize,
    derive_more::Deref,
    derive_more::From,
    MallocSizeOf,
)]
pub struct P2pNetworkKadLatestRequestPeers(Vec<(PeerId, P2pNetworkKadLatestRequestPeerKind)>);

impl P2pNetworkKadLatestRequestPeers {
    pub fn get_new_peers(&self) -> impl Iterator<Item = &'_ PeerId> {
        self.get_peers_of_kind(P2pNetworkKadLatestRequestPeerKind::New)
    }

    pub fn get_existing_peers(&self) -> impl Iterator<Item = &'_ PeerId> {
        self.get_peers_of_kind(P2pNetworkKadLatestRequestPeerKind::Existing)
    }

    pub fn get_discarded_peers(&self) -> impl Iterator<Item = &'_ PeerId> {
        self.get_peers_of_kind(P2pNetworkKadLatestRequestPeerKind::Discarded)
    }

    fn get_peers_of_kind(
        &self,
        kind: P2pNetworkKadLatestRequestPeerKind,
    ) -> impl Iterator<Item = &'_ PeerId> {
        self.iter()
            .filter_map(move |(peer_id, k)| (kind == *k).then_some(peer_id))
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq, MallocSizeOf)]
pub enum P2pNetworkKadLatestRequestPeerKind {
    New,
    Existing,
    Discarded,
}
mod measurement {
    use std::{collections::BTreeMap, mem};

    use malloc_size_of::{MallocSizeOf, MallocSizeOfOps};

    use super::P2pNetworkKadRequestState;
    use crate::PeerId;

    pub fn requests_map(
        val: &BTreeMap<PeerId, P2pNetworkKadRequestState>,
        ops: &mut MallocSizeOfOps,
    ) -> usize {
        val.iter()
            .map(|(k, v)| mem::size_of_val(k) + mem::size_of_val(v) + v.size_of(ops))
            .sum()
    }
}
