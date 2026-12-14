use std::collections::{BTreeMap, BTreeSet};

use mina_p2p_messages::v2::LedgerHash;
use redux::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{
    ledger::{tree_height_for_num_accounts, LedgerAddress},
    p2p::{channels::rpc::P2pRpcId, PeerId},
    rpc::LedgerSyncProgress,
    transition_frontier::sync::ledger::SyncLedgerTarget,
};

use super::{PeerLedgerQueryError, ACCOUNT_SUBTREE_HEIGHT};

static SYNC_PENDING_EMPTY: BTreeMap<LedgerAddress, LedgerAddressQueryPending> = BTreeMap::new();
static SYNC_QUERY_EMPTY: BTreeMap<LedgerAddress, LedgerHash> = BTreeMap::new();

#[serde_with::serde_as]
#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum TransitionFrontierSyncLedgerSnarkedState {
    NumAccountsPending {
        time: Timestamp,
        target: SyncLedgerTarget,
        pending_num_accounts: LedgerNumAccountsQueryPending,
    },
    NumAccountsSuccess {
        time: Timestamp,
        target: SyncLedgerTarget,
        /// NumAccounts value accepted from peer
        num_accounts: u64,
        /// Hash of the subtree containing all accounts
        contents_hash: LedgerHash,
        #[serde(default)]
        unavailable_peers: BTreeSet<PeerId>,
        #[serde(default)]
        peer_query_errors: BTreeMap<PeerId, Timestamp>,
        #[serde(default)]
        confirmed_peers: BTreeSet<PeerId>,
    },
    /// Doing BFS to sync snarked ledger tree.
    MerkleTreeSyncPending {
        time: Timestamp,
        target: SyncLedgerTarget,
        /// Number of accounts in this ledger (as claimed by the Num_accounts query result)
        total_accounts_expected: u64,
        /// Number of accounts received and accepted so far
        synced_accounts_count: u64,
        /// Number of hashes received and accepted so far
        synced_hashes_count: u64,
        /// Pending addresses to query and the expected contents hash
        #[serde_as(as = "Vec<(_, _)>")]
        queue: BTreeMap<LedgerAddress, LedgerHash>,
        /// Pending ongoing address queries and their attempts
        #[serde_as(as = "Vec<(_, _)>")]
        pending_addresses: BTreeMap<LedgerAddress, LedgerAddressQueryPending>,
        #[serde(default)]
        unavailable_peers: BTreeSet<PeerId>,
        /// Last refusal or invalid answer, shared across all address queries.
        #[serde(default)]
        peer_query_errors: BTreeMap<PeerId, Timestamp>,
        /// Peers confirmed to serve this ledger hash; high-pipeline OCaml peers
        /// probe with 1 in-flight request until confirmed.
        #[serde(default)]
        confirmed_peers: BTreeSet<PeerId>,
    },
    MerkleTreeSyncSuccess {
        time: Timestamp,
        target: SyncLedgerTarget,
    },
    Success {
        time: Timestamp,
        target: SyncLedgerTarget,
    },
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct LedgerAddressQueryPending {
    pub time: Timestamp,
    pub expected_hash: LedgerHash,
    pub attempts: BTreeMap<PeerId, PeerRpcState>,
}

#[derive(Serialize, Deserialize, Default, Debug, Clone)]
pub struct LedgerNumAccountsQueryPending {
    pub attempts: BTreeMap<PeerId, PeerRpcState>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum PeerRpcState {
    Init {
        time: Timestamp,
    },
    Pending {
        time: Timestamp,
        rpc_id: P2pRpcId,
    },
    Error {
        time: Timestamp,
        rpc_id: P2pRpcId,
        error: PeerLedgerQueryError,
    },
    Success {
        time: Timestamp,
        rpc_id: P2pRpcId,
    },
}

impl PeerRpcState {
    pub fn pending_rpc_id(&self) -> Option<P2pRpcId> {
        match self {
            Self::Pending { rpc_id, .. } => Some(*rpc_id),
            _ => None,
        }
    }

    pub fn rpc_id(&self) -> Option<P2pRpcId> {
        match self {
            Self::Init { .. } => None,
            Self::Pending { rpc_id, .. } => Some(*rpc_id),
            Self::Error { rpc_id, .. } => Some(*rpc_id),
            Self::Success { rpc_id, .. } => Some(*rpc_id),
        }
    }

    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending { .. })
    }

    pub fn is_error(&self) -> bool {
        matches!(self, Self::Error { .. })
    }

    pub fn is_success(&self) -> bool {
        matches!(self, Self::Success { .. })
    }

    /// Failed, or without an outcome for [`super::LEDGER_QUERY_STALE_AFTER`].
    pub fn is_failed_or_stale(&self, now: Timestamp) -> bool {
        match self {
            Self::Error { .. } => true,
            Self::Init { time } | Self::Pending { time, .. } | Self::Success { time, .. } => now
                .checked_sub(*time)
                .is_some_and(|elapsed| elapsed >= super::LEDGER_QUERY_STALE_AFTER),
        }
    }

    pub fn retry_ready(&self, now: Timestamp) -> bool {
        match self {
            Self::Error { time, error, .. } => {
                matches!(
                    error,
                    PeerLedgerQueryError::Timeout | PeerLedgerQueryError::Disconnected
                ) || now
                    .checked_sub(*time)
                    .is_some_and(|elapsed| elapsed >= super::LEDGER_QUERY_RETRY_DELAY)
            }
            _ => self.is_failed_or_stale(now),
        }
    }
}

impl TransitionFrontierSyncLedgerSnarkedState {
    pub fn pending(time: Timestamp, target: SyncLedgerTarget) -> Self {
        Self::NumAccountsPending {
            time,
            target,
            pending_num_accounts: Default::default(),
        }
    }

    pub fn is_pending(&self) -> bool {
        match self {
            Self::NumAccountsPending { .. }
            | Self::MerkleTreeSyncPending { .. }
            | Self::NumAccountsSuccess { .. }
            | Self::MerkleTreeSyncSuccess { .. } => true,
            Self::Success { .. } => false,
        }
    }

    pub fn target(&self) -> &SyncLedgerTarget {
        match self {
            Self::NumAccountsPending { target, .. }
            | Self::MerkleTreeSyncPending { target, .. }
            | Self::NumAccountsSuccess { target, .. }
            | Self::MerkleTreeSyncSuccess { target, .. }
            | Self::Success { target, .. } => target,
        }
    }

    pub fn ledger_hash(&self) -> &LedgerHash {
        &self.target().snarked_ledger_hash
    }

    pub fn peer_unavailable(&self, peer_id: &PeerId) -> bool {
        matches!(
            self,
            Self::NumAccountsSuccess { unavailable_peers, .. }
                | Self::MerkleTreeSyncPending { unavailable_peers, .. }
                if unavailable_peers.contains(peer_id)
        )
    }

    pub fn peer_confirmed(&self, peer_id: &PeerId) -> bool {
        matches!(
            self,
            Self::NumAccountsSuccess { confirmed_peers, .. }
                | Self::MerkleTreeSyncPending { confirmed_peers, .. }
                if confirmed_peers.contains(peer_id)
        )
    }

    pub fn peer_query_retry_ready(&self, peer_id: &PeerId, now: Timestamp) -> bool {
        let errors = match self {
            Self::NumAccountsSuccess {
                peer_query_errors, ..
            }
            | Self::MerkleTreeSyncPending {
                peer_query_errors, ..
            } => peer_query_errors,
            _ => return true,
        };
        errors.get(peer_id).is_none_or(|time| {
            now.checked_sub(*time)
                .is_some_and(|elapsed| elapsed >= super::LEDGER_QUERY_RETRY_DELAY)
        })
    }

    /// A rejected RPC still needs an answer. Keep its expected hash and make
    /// the address retryable, rather than leaving the transport's Success.
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/syncable_ledger/syncable_ledger.ml#L711-L832>
    pub fn reject_address_answer(
        &mut self,
        address: &LedgerAddress,
        sender: &PeerId,
        now: Timestamp,
    ) {
        let Self::MerkleTreeSyncPending {
            pending_addresses,
            peer_query_errors,
            confirmed_peers,
            ..
        } = self
        else {
            return;
        };
        let Some(attempt) = pending_addresses
            .get_mut(address)
            .and_then(|query| query.attempts.get_mut(sender))
        else {
            return;
        };
        let Some(rpc_id) = attempt.rpc_id() else {
            return;
        };
        *attempt = PeerRpcState::Error {
            time: now,
            rpc_id,
            error: PeerLedgerQueryError::InvalidResponse,
        };
        peer_query_errors.insert(*sender, now);
        confirmed_peers.remove(sender);
    }

    pub fn is_num_accounts_query_next(&self) -> bool {
        matches!(self, Self::NumAccountsPending { .. })
    }

    pub fn num_accounts_pending(&self) -> Option<&LedgerNumAccountsQueryPending> {
        match self {
            Self::NumAccountsPending {
                pending_num_accounts,
                ..
            } => Some(pending_num_accounts),
            _ => None,
        }
    }

    pub fn fetch_pending(&self) -> Option<&BTreeMap<LedgerAddress, LedgerAddressQueryPending>> {
        match self {
            Self::MerkleTreeSyncPending {
                pending_addresses, ..
            } => Some(pending_addresses),
            _ => None,
        }
    }

    /// Addresses that were being queried already and need to be retried: every
    /// attempt failed or is stale ([`PeerRpcState::is_failed_or_stale`]).
    pub fn sync_address_retry_iter(
        &self,
        now: Timestamp,
    ) -> impl '_ + Iterator<Item = LedgerAddress> {
        let pending = match self {
            Self::MerkleTreeSyncPending {
                pending_addresses, ..
            } => pending_addresses,
            _ => &SYNC_PENDING_EMPTY,
        };
        pending
            .iter()
            .filter(move |(_, s)| s.attempts.values().all(|s| s.is_failed_or_stale(now)))
            .map(|(addr, _)| addr.clone())
    }

    /// Tail stragglers eligible for hedged duplicate queries to other confirmed
    /// peers once the queue is drained.
    pub fn sync_address_hedge_iter(
        &self,
        now: Timestamp,
    ) -> impl '_ + Iterator<Item = LedgerAddress> {
        let pending = match self {
            Self::MerkleTreeSyncPending {
                queue,
                pending_addresses,
                ..
            } if queue.is_empty() && pending_addresses.len() <= 96 => pending_addresses,
            _ => &SYNC_PENDING_EMPTY,
        };
        pending
            .iter()
            .filter(move |(_, s)| {
                let n = s.attempts.len();
                let threshold = match n {
                    1 => std::time::Duration::from_millis(180),
                    2 => std::time::Duration::from_millis(400),
                    _ => return false,
                };
                s.attempts.values().all(|attempt| {
                    matches!(attempt, PeerRpcState::Pending { time, .. }
                        if now
                            .checked_sub(*time)
                            .is_some_and(|d| d >= threshold))
                })
            })
            .map(|(addr, _)| addr.clone())
    }

    /// Addresses that need to be queried but are still not in process
    pub fn sync_address_query_iter(
        &self,
    ) -> impl '_ + Iterator<Item = (LedgerAddress, LedgerHash)> {
        let query = match self {
            Self::MerkleTreeSyncPending { queue, .. } => queue,
            _ => &SYNC_QUERY_EMPTY,
        };

        query
            .iter()
            .map(|(address, expected_hash)| (address.clone(), expected_hash.clone()))
    }

    /// Takes up to `limit` queued addresses to dispatch next, preferring
    /// shallower `WhatChildHashes` queries before leaf `WhatContents` batches
    /// so upper Merkle levels finish first and unlock full peer concurrency
    /// without cloning the entire queue on every `PeersQuery`.
    pub fn sync_address_query_take(&self, limit: usize) -> Vec<(LedgerAddress, LedgerHash)> {
        let Self::MerkleTreeSyncPending { queue, .. } = self else {
            return Vec::new();
        };
        if limit == 0 || queue.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::with_capacity(limit.min(queue.len()));
        for (address, expected_hash) in queue {
            if super::child_hashes_query_depth(address.length()).is_some() {
                out.push((address.clone(), expected_hash.clone()));
                if out.len() >= limit {
                    return out;
                }
            }
        }
        for (address, expected_hash) in queue {
            if super::child_hashes_query_depth(address.length()).is_none() {
                out.push((address.clone(), expected_hash.clone()));
                if out.len() >= limit {
                    break;
                }
            }
        }
        out
    }

    /// Whether the hash of every account subtree is known, so that only
    /// accounts are left to fetch.
    pub fn account_subtree_hashes_complete(&self) -> bool {
        match self {
            Self::NumAccountsPending { .. } | Self::NumAccountsSuccess { .. } => false,
            Self::MerkleTreeSyncPending {
                queue,
                pending_addresses,
                ..
            } => queue
                .keys()
                .chain(pending_addresses.keys())
                .all(|addr| super::child_hashes_query_depth(addr.length()).is_none()),
            Self::MerkleTreeSyncSuccess { .. } | Self::Success { .. } => true,
        }
    }

    pub fn contains_pending_address_queries(&self) -> bool {
        match self {
            Self::MerkleTreeSyncPending {
                queue,
                pending_addresses,
                ..
            } => !queue.is_empty() || !pending_addresses.is_empty(),
            _ => false,
        }
    }

    pub fn estimation(&self) -> Option<LedgerSyncProgress> {
        match self {
            Self::NumAccountsPending { .. } | Self::NumAccountsSuccess { .. } => None,
            Self::MerkleTreeSyncPending {
                total_accounts_expected,
                synced_accounts_count,
                synced_hashes_count,
                ..
            } => {
                // TODO(tizoc): this approximation is very rough, could be improved.
                // Also we count elements to be fetched and not request to be made which
                // would be more accurate (accounts are fetched in groups of 64, hashes of 2).
                let tree_height = tree_height_for_num_accounts(*total_accounts_expected);
                let fill_ratio = (*total_accounts_expected as f64) / 2f64.powf(tree_height as f64);
                let num_hashes_estimate = 2u64
                    .saturating_pow((tree_height.saturating_sub(ACCOUNT_SUBTREE_HEIGHT)) as u32);
                let num_hashes_estimate = (num_hashes_estimate as f64 * fill_ratio).ceil() as u64;
                let fetched = synced_accounts_count.saturating_add(*synced_hashes_count);
                let estimation =
                    fetched.max(total_accounts_expected.saturating_add(num_hashes_estimate));

                Some(LedgerSyncProgress {
                    fetched,
                    estimation,
                })
            }
            Self::MerkleTreeSyncSuccess { .. } | Self::Success { .. } => Some(LedgerSyncProgress {
                fetched: 1,
                estimation: 1,
            }),
        }
    }

    pub fn peer_num_account_query_get(
        &self,
        peer_id: &PeerId,
        rpc_id: P2pRpcId,
    ) -> Option<&LedgerNumAccountsQueryPending> {
        match self {
            Self::NumAccountsPending {
                pending_num_accounts,
                ..
            } => {
                let expected_rpc_id = rpc_id;
                pending_num_accounts.attempts.get(peer_id).and_then(|s| {
                    if s.rpc_id()? == expected_rpc_id {
                        Some(pending_num_accounts)
                    } else {
                        None
                    }
                })
            }
            _ => None,
        }
    }

    pub fn peer_num_account_query_state_get_mut(
        &mut self,
        peer_id: &PeerId,
        rpc_id: P2pRpcId,
    ) -> Option<&mut PeerRpcState> {
        match self {
            Self::NumAccountsPending {
                pending_num_accounts,
                ..
            } => {
                let expected_rpc_id = rpc_id;
                pending_num_accounts
                    .attempts
                    .get_mut(peer_id)
                    .filter(|s| match s {
                        PeerRpcState::Pending { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        PeerRpcState::Error { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        PeerRpcState::Success { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        _ => false,
                    })
            }
            _ => None,
        }
    }

    pub fn peer_address_query_get(
        &self,
        peer_id: &PeerId,
        rpc_id: P2pRpcId,
    ) -> Option<(&LedgerAddress, &LedgerAddressQueryPending)> {
        match self {
            Self::MerkleTreeSyncPending {
                pending_addresses, ..
            } => {
                let expected_rpc_id = rpc_id;
                pending_addresses.iter().find(|(_, s)| {
                    s.attempts
                        .get(peer_id)
                        .is_some_and(|s| s.rpc_id() == Some(expected_rpc_id))
                })
            }
            _ => None,
        }
    }

    pub fn peer_address_query_state_get_mut(
        &mut self,
        peer_id: &PeerId,
        rpc_id: P2pRpcId,
    ) -> Option<&mut PeerRpcState> {
        match self {
            Self::MerkleTreeSyncPending {
                pending_addresses: pending,
                ..
            } => {
                let expected_rpc_id = rpc_id;
                pending.iter_mut().find_map(|(_, s)| {
                    s.attempts.get_mut(peer_id).filter(|s| match s {
                        PeerRpcState::Pending { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        PeerRpcState::Error { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        PeerRpcState::Success { rpc_id, .. } => *rpc_id == expected_rpc_id,
                        _ => false,
                    })
                })
            }
            _ => None,
        }
    }

    pub fn peer_address_query_pending_rpc_ids<'a>(
        &'a self,
        peer_id: &'a PeerId,
    ) -> impl 'a + Iterator<Item = P2pRpcId> {
        let pending = match self {
            Self::MerkleTreeSyncPending {
                pending_addresses, ..
            } => pending_addresses,
            _ => &SYNC_PENDING_EMPTY,
        };
        pending.values().filter_map(move |s| {
            s.attempts
                .iter()
                .find(|(id, _)| *id == peer_id)
                .and_then(|(_, s)| s.pending_rpc_id())
        })
    }

    pub fn peer_num_accounts_rpc_id(&self, peer_id: &PeerId) -> Option<P2pRpcId> {
        let pending = match self {
            Self::NumAccountsPending {
                pending_num_accounts,
                ..
            } => Some(pending_num_accounts),
            _ => None,
        };

        pending?
            .attempts
            .iter()
            .find(|(id, _)| *id == peer_id)
            .and_then(|(_, s)| s.pending_rpc_id())
    }
}
