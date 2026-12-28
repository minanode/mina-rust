use std::collections::BTreeMap;

use ledger::transaction_pool::diff::BestTipDiff;
use mina_core::{
    block::{AppliedBlock, ArcBlockWithHash},
    bug_condition,
};
use mina_p2p_messages::v2::{
    LedgerHash, MinaStateProtocolStateBodyValueStableV2, MinaStateProtocolStateValueStableV2,
    StateHash, TransactionHash,
};
use serde::{Deserialize, Serialize};

use super::{
    candidate::TransitionFrontierCandidatesState, genesis::TransitionFrontierGenesisState,
    persist::TransitionFrontierPersistState, sync::TransitionFrontierSyncState,
    TransitionFrontierConfig,
};

/// Local proof read failures per fetched block that don't back its peer off.
pub const LOCAL_BLOCK_CHECK_RETRIES: u8 = 3;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TransitionFrontierState {
    #[serde(default)]
    pub bootstrap: crate::bootstrap_status::BootstrapStatus,
    pub config: TransitionFrontierConfig,
    /// Last local ledger fault, retained after recovery for operator diagnosis.
    #[serde(default)]
    pub ledger_recovery: Option<LedgerRecovery>,
    /// Genesis block generation/proving state
    pub genesis: TransitionFrontierGenesisState,
    /// Current best known chain, from root of the transition frontier to best tip
    pub best_chain: Vec<AppliedBlock>,
    #[serde(skip)]
    pub root_history: super::root_history::RootHistory,
    /// Needed protocol states for applying transactions in the root
    /// scan state that we don't have in the `best_chain` list.
    pub needed_protocol_states: BTreeMap<StateHash, MinaStateProtocolStateValueStableV2>,
    pub candidates: TransitionFrontierCandidatesState,
    /// Transition frontier synchronization state
    pub sync: TransitionFrontierSyncState,
    /// Block-fetch failures are peer-wide, across hashes and sync targets.
    #[serde(default)]
    pub block_peer_query_errors: BTreeMap<crate::p2p::PeerId, redux::Timestamp>,
    /// The peers whose staged ledger parts were refused, and when: parts
    /// that failed the hash check or the rebuild, from the peer alone or
    /// put together from its stream and another's (STAGED-SPLIT). Across
    /// sync targets, like [`Self::block_peer_query_errors`]: a root
    /// retarget starts a new fetch of the parts, which takes them from one
    /// peer at a time and asks none of these before the retry delay
    /// ([`super::sync::ledger::staged::TransitionFrontierSyncLedgerStagedState::pending_after_refusals`]).
    /// Cleared once a staged ledger is rebuilt.
    #[serde(default)]
    pub staged_parts_refusals: BTreeMap<crate::p2p::PeerId, redux::Timestamp>,
    /// Local proof read failures while checking a fetched block's body, per
    /// block (BP-SAFE). See [`Self::block_local_check_failed`].
    #[serde(default)]
    pub block_local_check_errors: BTreeMap<StateHash, u8>,

    /// Blocks which had valid proof but failed block application or
    /// other validations after it reached transition frontier.
    pub blacklist: BTreeMap<StateHash, u32>,
    /// The diff of `Self::best_chain` with the previous one
    pub chain_diff: Option<BestTipDiff>,
    /// Archive mode enabled
    pub archive_enabled: bool,
    /// The frontier store (R20), off unless configured.
    pub persist: TransitionFrontierPersistState,
    /// The genesis ledgers, when their load was deferred (I5d2).
    #[serde(default)]
    pub genesis_ledgers: GenesisLedgersState,
    /// Speculative prefetch of root staged ledger parts and catch-up blocks
    /// overlapped with snarked ledger sync.
    #[serde(skip)]
    pub prefetch: TransitionFrontierPrefetchState,
}

#[derive(Debug, Clone)]
pub struct PrefetchedStagedInFlight {
    pub block_hash: StateHash,
    pub peer_id: crate::p2p::PeerId,
    pub rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    pub time: redux::Timestamp,
    pub is_streaming: bool,
}

pub type PrevalidatedStagedPartsCell = std::sync::Arc<
    std::sync::OnceLock<
        Result<
            std::sync::Arc<super::sync::ledger::staged::StagedLedgerAuxAndPendingCoinbasesValid>,
            String,
        >,
    >,
>;

/// Maximum combined encoded+struct bytes of unverified prefetched
/// `ChildAccounts` answers kept in memory per snarked ledger.
pub const MAX_PREFETCH_ACCT_READY_BYTES: usize = 32 * 1024 * 1024;
/// Maximum number of prefetched `ChildAccounts` batches kept per snarked ledger.
pub const MAX_PREFETCH_ACCT_READY_ENTRIES: usize = 1000;
/// Maximum number of prefetched catch-up blocks kept ready for adoption.
pub const MAX_PREFETCH_BLOCKS_READY: usize = 384;
/// The least time between two early requests for staged parts to one peer.
pub const STAGED_PREFETCH_PEER_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);

fn staged_prefetch_due(last: redux::Timestamp, now: redux::Timestamp) -> bool {
    now.checked_sub(last)
        .is_some_and(|elapsed| elapsed >= STAGED_PREFETCH_PEER_INTERVAL)
}

#[derive(Debug, Clone, Default)]
pub struct SnarkedLedgerPrefetch {
    /// Verified NumAccounts answer: (num_accounts, contents_hash).
    pub num_accounts: Option<(u64, mina_p2p_messages::v2::LedgerHash)>,
    /// Peers currently queried for NumAccounts.
    pub num_accounts_in_flight:
        BTreeMap<crate::p2p::PeerId, (crate::p2p::channels::rpc::P2pRpcId, redux::Timestamp)>,
    /// Peers that errored or refused queries for this ledger recently.
    pub failed_peers: BTreeMap<crate::p2p::PeerId, redux::Timestamp>,
    /// Peers confirmed to serve this snarked ledger.
    pub confirmed_peers: std::collections::BTreeSet<crate::p2p::PeerId>,
    /// Pending WhatChildHashes addresses (depth < accounts_depth) -> expected hash.
    pub hash_queue: BTreeMap<crate::ledger::LedgerAddress, mina_p2p_messages::v2::LedgerHash>,
    /// In-flight WhatChildHashes RPCs: addr -> (expected_hash, peer_id, rpc_id, sent_at).
    pub hash_in_flight: BTreeMap<
        crate::ledger::LedgerAddress,
        (
            mina_p2p_messages::v2::LedgerHash,
            crate::p2p::PeerId,
            crate::p2p::channels::rpc::P2pRpcId,
            redux::Timestamp,
        ),
    >,
    /// Verified ChildHashes answers by parent address (depth < accounts_depth).
    pub child_hashes_ready:
        BTreeMap<crate::ledger::LedgerAddress, Vec<mina_p2p_messages::v2::LedgerHash>>,
    /// Verified depth-29 (account subtree) non-empty hashes: addr -> expected_hash.
    pub leaf_hashes: BTreeMap<crate::ledger::LedgerAddress, mina_p2p_messages::v2::LedgerHash>,
    /// True once num_accounts is known AND hash_queue & hash_in_flight are empty.
    pub hashes_complete: bool,
    /// True once acct_queue has been seeded from the parent ledger's leaf_hashes.
    pub acct_queue_seeded: bool,
    /// Pending dirty depth-29 addresses queued for tail-overlap ChildAccounts prefetch.
    pub acct_queue: BTreeMap<crate::ledger::LedgerAddress, mina_p2p_messages::v2::LedgerHash>,
    /// In-flight ChildAccounts prefetch RPCs: addr -> (expected_hash, peer_id, rpc_id, sent_at).
    pub acct_in_flight: BTreeMap<
        crate::ledger::LedgerAddress,
        (
            mina_p2p_messages::v2::LedgerHash,
            crate::p2p::PeerId,
            crate::p2p::channels::rpc::P2pRpcId,
            redux::Timestamp,
        ),
    >,
    /// Prefetched ChildAccounts ready to feed directly into `accounts_set_async`.
    pub acct_ready: BTreeMap<
        crate::ledger::LedgerAddress,
        (
            mina_p2p_messages::v2::LedgerHash,
            crate::p2p::PeerId,
            Vec<mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2>,
        ),
    >,
    /// Running memory estimate (wire + struct bytes) of `acct_ready`.
    pub acct_ready_bytes: usize,
    /// Set once an answer didn't fit in `acct_ready`. Nothing leaves it
    /// before the ledger becomes the active one, so no more are asked for:
    /// they would be downloaded and dropped again and again.
    pub acct_budget_full: bool,
}

impl SnarkedLedgerPrefetch {
    /// How many more account subtrees may be asked for early now.
    pub fn acct_request_budget(&self) -> usize {
        if !self.hashes_complete
            || self.acct_budget_full
            || self.acct_ready_bytes >= MAX_PREFETCH_ACCT_READY_BYTES
        {
            return 0;
        }
        MAX_PREFETCH_ACCT_READY_ENTRIES
            .saturating_sub(
                self.acct_ready
                    .len()
                    .saturating_add(self.acct_in_flight.len()),
            )
            .min(self.acct_queue.len())
    }

    /// Checks subtree account count and byte budget before storing an
    /// unverified prefetched `ChildAccounts` answer.
    ///
    /// Returns:
    /// - `Ok(())` when stored in `acct_ready`
    /// - `Err(true)` when the answer violates the subtree capacity limit
    ///   (peer should be rejected via `SyncAnswerRejected`)
    /// - `Err(false)` when the byte/entry budget is full (re-queued cleanly
    ///   without penalizing the peer, and left to the ledger's own sync)
    pub fn try_insert_acct_ready(
        &mut self,
        addr: crate::ledger::LedgerAddress,
        expected_hash: mina_p2p_messages::v2::LedgerHash,
        peer_id: crate::p2p::PeerId,
        accounts: Vec<mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2>,
        now: redux::Timestamp,
    ) -> Result<(), bool> {
        let Some(height) = crate::ledger::LEDGER_DEPTH.checked_sub(addr.length()) else {
            self.acct_queue.insert(addr, expected_hash);
            self.confirmed_peers.remove(&peer_id);
            self.failed_peers.insert(peer_id, now);
            return Err(true);
        };
        let max_accounts = 1usize
            .checked_shl(height as u32)
            .unwrap_or(usize::MAX)
            .min(1usize << super::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT);
        if accounts.len() > max_accounts {
            self.acct_queue.insert(addr, expected_hash);
            self.confirmed_peers.remove(&peer_id);
            self.failed_peers.insert(peer_id, now);
            return Err(true);
        }
        if self.acct_ready.contains_key(&addr) {
            return Ok(());
        }
        let est_bytes = estimate_prefetched_accounts_bytes(&accounts);
        if self.acct_ready.len() >= MAX_PREFETCH_ACCT_READY_ENTRIES
            || self.acct_ready_bytes.saturating_add(est_bytes) > MAX_PREFETCH_ACCT_READY_BYTES
        {
            self.acct_queue.insert(addr, expected_hash);
            self.acct_budget_full = true;
            return Err(false);
        }
        self.acct_ready_bytes = self.acct_ready_bytes.saturating_add(est_bytes);
        self.confirmed_peers.insert(peer_id);
        self.acct_ready
            .insert(addr, (expected_hash, peer_id, accounts));
        Ok(())
    }
}

/// The size of `accounts` as a peer sends them. `None` if they can't be
/// encoded.
fn encoded_accounts_bytes(
    accounts: &[mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2],
) -> Option<usize> {
    use mina_p2p_messages::binprot::BinProtWrite;

    struct CountingWriter(usize);
    impl std::io::Write for CountingWriter {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.0 = self.0.saturating_add(buf.len());
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    let mut counter = CountingWriter(0);
    for account in accounts {
        account.binprot_write(&mut counter).ok()?;
    }
    Some(counter.0)
}

fn estimate_prefetched_accounts_bytes(
    accounts: &[mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2],
) -> usize {
    let Some(encoded) = encoded_accounts_bytes(accounts) else {
        return MAX_PREFETCH_ACCT_READY_BYTES.saturating_add(1);
    };
    encoded.saturating_add(accounts.len().saturating_mul(std::mem::size_of::<
        mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2,
    >()))
}

/// The staged ledger is asked for early over WebRTC only if the staking
/// ledger's accounts come at least this fast, in bytes a second (24 Mbit/s).
/// The ledgers fill a slower link by themselves, so an early start saves
/// nothing there. And a new best tip moves the root and throws away what
/// came of the staged ledger: a slow link could start over with each block.
pub const EARLY_STAGED_MIN_SPEED: u64 = 3_000_000;
/// How long the accounts' speed is measured for at least.
pub const EARLY_STAGED_SPEED_SAMPLE: std::time::Duration = std::time::Duration::from_secs(2);

/// How fast the staking ledger's accounts come from WebRTC peers. It counts
/// bytes, as the number of accounts says little: a ledger's first accounts
/// are much smaller than its later ones.
#[derive(Debug, Clone, Default)]
pub struct AccountsSpeed {
    /// When the first accounts came. They aren't counted: how long they took
    /// is not known.
    since: Option<redux::Timestamp>,
    bytes: u64,
    /// Whether they came at [`EARLY_STAGED_MIN_SPEED`]. Nothing is counted
    /// from then on.
    is_fast: bool,
}

impl AccountsSpeed {
    pub fn is_fast(&self) -> bool {
        self.is_fast
    }

    /// Counts `accounts`, which came at `now`.
    pub fn received(
        &mut self,
        accounts: &[mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2],
        now: redux::Timestamp,
    ) {
        if self.is_fast {
            return;
        }
        let Some(since) = self.since else {
            self.since = Some(now);
            return;
        };
        let bytes = encoded_accounts_bytes(accounts).unwrap_or_default();
        self.bytes = self.bytes.saturating_add(bytes as u64);
        let elapsed = now.checked_sub(since).unwrap_or_default();
        self.is_fast = elapsed >= EARLY_STAGED_SPEED_SAMPLE
            && u128::from(self.bytes).saturating_mul(1000)
                >= u128::from(EARLY_STAGED_MIN_SPEED).saturating_mul(elapsed.as_millis());
    }
}

#[derive(Debug, Clone)]
pub struct PrefetchedStagedPartsReady {
    pub block_hash: StateHash,
    pub peer_id: crate::p2p::PeerId,
    /// Partner peers whose concurrent STAGED-SPLIT streams contributed to this
    /// combined response, preserved through adoption so a combined validation
    /// or reconstruction failure does not falsely penalize either relay.
    pub partner_peers: Vec<(
        crate::p2p::PeerId,
        crate::p2p::channels::rpc::P2pRpcId,
        redux::Timestamp,
    )>,
    pub parts: std::sync::Arc<crate::p2p::channels::rpc::StagedLedgerAuxAndPendingCoinbases>,
    pub prevalidated: Option<(
        mina_p2p_messages::v2::MinaBaseStagedLedgerHashStableV1,
        PrevalidatedStagedPartsCell,
    )>,
}

#[derive(Debug, Clone, Default)]
pub struct TransitionFrontierPrefetchState {
    pub staged_parts_in_flight: Vec<PrefetchedStagedInFlight>,
    pub staged_parts_ready: Option<PrefetchedStagedPartsReady>,
    /// Which root's staged parts each libp2p peer was last asked for early,
    /// and when ([`Self::may_ask_staged_early`]).
    pub staged_asked_peers: BTreeMap<crate::p2p::PeerId, (StateHash, redux::Timestamp)>,
    /// Whether the link is fast enough to ask WebRTC peers for staged parts
    /// early.
    pub accounts_speed: AccountsSpeed,
    /// When a WebRTC peer's early stream of staged parts last failed.
    pub staged_failed_peers: BTreeMap<crate::p2p::PeerId, redux::Timestamp>,
    pub blocks_in_flight: BTreeMap<
        StateHash,
        (
            crate::p2p::PeerId,
            crate::p2p::channels::rpc::P2pRpcId,
            redux::Timestamp,
        ),
    >,
    pub blocks_ready: BTreeMap<StateHash, ArcBlockWithHash>,
    pub block_peer_last_sent: BTreeMap<crate::p2p::PeerId, redux::Timestamp>,
    /// Exact wire blocks whose `validate_block_contents` already succeeded on
    /// P2P receive. Stored as `Weak` pointers so a different block object with
    /// the same protocol-state hash cannot inherit a prior body check.
    pub validated_body_blocks:
        BTreeMap<StateHash, std::sync::Weak<mina_p2p_messages::v2::MinaBlockBlockStableV2>>,
    /// Speculative prefetch state for upcoming snarked ledgers (NextEpoch, Root).
    pub snarked: BTreeMap<mina_p2p_messages::v2::LedgerHash, SnarkedLedgerPrefetch>,
    /// Fast reverse index of in-flight snarked prefetch RPCs:
    /// (peer_id, rpc_id) -> (ledger_hash, None for NumAccounts or Some(addr)).
    pub snarked_rpc_index: BTreeMap<
        (crate::p2p::PeerId, crate::p2p::channels::rpc::P2pRpcId),
        (
            mina_p2p_messages::v2::LedgerHash,
            Option<crate::ledger::LedgerAddress>,
        ),
    >,
    /// Verified depth-29 hashes observed on the currently-syncing ledger,
    /// used to compute the exact dirty diff for the next ledger's tail-overlap.
    pub active_snarked_leaf_hashes: (
        Option<mina_p2p_messages::v2::LedgerHash>,
        BTreeMap<crate::ledger::LedgerAddress, mina_p2p_messages::v2::LedgerHash>,
    ),
    /// Timestamp of the last CheckTimeouts-driven PrefetchPoll.
    pub last_poll_at: Option<redux::Timestamp>,
    /// Timestamp of the last CheckTimeouts-driven snarked PeersQuery.
    pub last_snarked_timeout_poll_at: Option<redux::Timestamp>,
}

impl TransitionFrontierPrefetchState {
    /// Whether `peer` may be asked for the staged parts of `root` ahead of
    /// the staged ledger sync: once for each root, and at most once in
    /// [`STAGED_PREFETCH_PEER_INTERVAL`]. An OCaml peer answers 20 of these in
    /// five minutes, and the staged ledger sync needs them when its turn
    /// comes.
    pub fn may_ask_staged_early(
        &self,
        peer: &crate::p2p::PeerId,
        root: &StateHash,
        now: redux::Timestamp,
    ) -> bool {
        self.staged_asked_peers
            .get(peer)
            .is_none_or(|(asked_root, at)| asked_root != root && staged_prefetch_due(*at, now))
    }

    /// Drops what was fetched early, once a sync has ended. Which peers were
    /// asked for staged parts stays: their limit counts on past the sync.
    pub fn reset(&mut self) {
        *self = Self {
            staged_asked_peers: std::mem::take(&mut self.staged_asked_peers),
            ..Default::default()
        };
    }

    /// Records that `peer` was asked for the staged parts of `root` early.
    /// Forgets the peers that no longer have to wait.
    pub fn staged_asked_early(
        &mut self,
        peer: crate::p2p::PeerId,
        root: StateHash,
        now: redux::Timestamp,
    ) {
        self.staged_asked_peers
            .retain(|_, (asked_root, at)| *asked_root == root || !staged_prefetch_due(*at, now));
        self.staged_asked_peers.insert(peer, (root, now));
    }

    pub fn mark_body_validated(&mut self, block: &ArcBlockWithHash) {
        self.validated_body_blocks
            .insert(block.hash.clone(), std::sync::Arc::downgrade(&block.block));
    }

    pub fn is_body_validated(&self, block: &ArcBlockWithHash) -> bool {
        self.validated_body_blocks
            .get(&block.hash)
            .and_then(std::sync::Weak::upgrade)
            .is_some_and(|validated| std::sync::Arc::ptr_eq(&validated, &block.block))
    }

    pub fn prune_dead_validated_bodies(&mut self) {
        self.validated_body_blocks
            .retain(|_, weak| weak.strong_count() > 0);
    }

    pub fn retain_snarked_targets(&mut self, keep: &[mina_p2p_messages::v2::LedgerHash]) {
        self.snarked.retain(|h, _| keep.contains(h));
        self.snarked_rpc_index.retain(|_, (h, _)| keep.contains(h));
    }

    pub fn has_staged_rpc(
        &self,
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
        is_streaming: bool,
    ) -> bool {
        self.staged_parts_in_flight
            .iter()
            .any(|f| f.is_streaming == is_streaming && f.peer_id == peer_id && f.rpc_id == rpc_id)
    }

    pub fn has_snarked_rpc(
        &self,
        peer_id: crate::p2p::PeerId,
        rpc_id: crate::p2p::channels::rpc::P2pRpcId,
    ) -> bool {
        self.snarked_rpc_index.contains_key(&(peer_id, rpc_id))
    }
}

/// Prefetched data handed off to the sync reducer when entering `Staged` or
/// `BlocksPending`.
#[derive(Default)]
pub struct PrefetchedSyncAdoption {
    pub staged_parts_ready: Option<PrefetchedStagedPartsReady>,
    pub staged_parts_in_flight: Vec<PrefetchedStagedInFlight>,
    pub blocks_ready: BTreeMap<StateHash, ArcBlockWithHash>,
    pub blocks_in_flight: BTreeMap<
        StateHash,
        (
            crate::p2p::PeerId,
            crate::p2p::channels::rpc::P2pRpcId,
            redux::Timestamp,
        ),
    >,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[cfg_attr(feature = "openapi", derive(utoipa::ToSchema))]
pub struct LedgerRecovery {
    pub block_hash: StateHash,
    pub error: String,
    pub attempts: u32,
    pub time: redux::Timestamp,
    pub recovered_at: Option<redux::Timestamp>,
}

/// The genesis ledgers of a node that took its genesis from the genesis
/// cache (I5d2, `TransitionFrontierConfig::genesis_ledgers_deferred`).
#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub enum GenesisLedgersState {
    /// Loaded with the genesis config, or loaded later (the usual case).
    #[default]
    Loaded,
    /// Not loaded: a restore from the frontier store replaces them. If the
    /// node bootstraps instead, they are loaded first, so that the bootstrap
    /// is the one a node started from the full config makes.
    Deferred,
    /// Being loaded, on a thread of the service.
    Pending { time: redux::Timestamp },
    /// The load failed: keep all ledger-dependent work held until shutdown.
    Error { error: String },
}

impl TransitionFrontierState {
    pub fn new(config: TransitionFrontierConfig, archive_enabled: bool) -> Self {
        let genesis_ledgers = if config.genesis_ledgers_deferred.is_some() {
            GenesisLedgersState::Deferred
        } else {
            GenesisLedgersState::Loaded
        };
        Self {
            persist: TransitionFrontierPersistState::new(&config.persist),
            config,
            ledger_recovery: None,
            bootstrap: Default::default(),
            genesis: TransitionFrontierGenesisState::Idle,
            candidates: TransitionFrontierCandidatesState::new(),
            best_chain: Vec::with_capacity(290),
            root_history: Default::default(),
            needed_protocol_states: Default::default(),
            sync: TransitionFrontierSyncState::Idle,
            block_peer_query_errors: Default::default(),
            staged_parts_refusals: Default::default(),
            block_local_check_errors: Default::default(),
            blacklist: Default::default(),
            chain_diff: None,
            archive_enabled,
            genesis_ledgers,
            prefetch: Default::default(),
        }
    }

    /// The root history once the root moves to `new_root`, cut to the
    /// retired roots whose scan states the ledger service keeps
    /// ([`TransitionFrontierConfig::retired_root_scan_states`]).
    pub fn root_history_for_commit(
        &self,
        new_root: &ArcBlockWithHash,
    ) -> super::root_history::RootHistory {
        let mut history = self.root_history.clone();
        history.advance(&self.best_chain, new_root);
        history.keep_newest(self.config.retired_root_scan_states);
        history
    }

    pub fn ledger_recovery_pending(&self) -> bool {
        self.ledger_recovery
            .as_ref()
            .is_some_and(|r| r.recovered_at.is_none())
    }

    /// Bound repeated failures; CheckTimeouts retries candidate selection.
    pub fn ledger_recovery_ready(&self, now: redux::Timestamp) -> bool {
        self.ledger_recovery.as_ref().is_none_or(|r| {
            r.recovered_at.is_some()
                || now
                    .checked_sub(r.time)
                    .is_some_and(|elapsed| elapsed >= std::time::Duration::from_secs(30))
        })
    }

    /// Startup failures are terminal on native and web hosts alike.
    pub fn startup_error(&self) -> Option<&str> {
        if let TransitionFrontierGenesisState::LedgerLoadError { error, .. } = &self.genesis {
            return Some(error);
        }
        if let GenesisLedgersState::Error { error } = &self.genesis_ledgers {
            return Some(error);
        }
        None
    }

    pub fn best_tip(&self) -> Option<&ArcBlockWithHash> {
        self.best_chain.last().map(|b| &b.block)
    }

    pub fn block_peer_query_ready(&self, peer: &crate::p2p::PeerId, now: redux::Timestamp) -> bool {
        self.block_peer_query_errors.get(peer).is_none_or(|last| {
            now.checked_sub(*last).is_some_and(|elapsed| {
                elapsed >= super::sync::ledger::snarked::LEDGER_QUERY_RETRY_DELAY
            })
        })
    }

    pub fn block_peer_query_failed(&mut self, peer: crate::p2p::PeerId, now: redux::Timestamp) {
        let delay = super::sync::ledger::snarked::LEDGER_QUERY_RETRY_DELAY;
        self.block_peer_query_errors
            .retain(|_, last| now.checked_sub(*last).is_none_or(|elapsed| elapsed < delay));
        self.block_peer_query_errors.insert(peer, now);
        // Bound history even if identities churn faster than the retry delay.
        if self.block_peer_query_errors.len() > 1024 {
            if let Some(oldest) = self
                .block_peer_query_errors
                .iter()
                .min_by_key(|(_, last)| **last)
                .map(|(peer, _)| *peer)
            {
                self.block_peer_query_errors.remove(&oldest);
            }
        }
    }

    /// Records that `peers` sent staged ledger parts that were refused.
    pub fn staged_parts_refused(
        &mut self,
        peers: impl IntoIterator<Item = crate::p2p::PeerId>,
        now: redux::Timestamp,
    ) {
        for peer in peers {
            self.staged_parts_refusals.insert(peer, now);
        }
        // Bound the record even if identities churn.
        while self.staged_parts_refusals.len() > 1024 {
            let Some(oldest) = self
                .staged_parts_refusals
                .iter()
                .min_by_key(|(_, at)| **at)
                .map(|(peer, _)| *peer)
            else {
                break;
            };
            self.staged_parts_refusals.remove(&oldest);
        }
    }

    /// Counts a local proof read failure checking a fetched block. The
    /// first [`LOCAL_BLOCK_CHECK_RETRIES`] for a block don't back its peer
    /// off, so a sole peer is asked again at once; after them a failure
    /// counts as the peer's, so the fetch can't loop without a delay.
    /// Returns whether the peer is spared.
    pub fn block_local_check_failed(&mut self, hash: &StateHash) -> bool {
        // Bound the map: blocks that are never fetched again stay in it.
        if self.block_local_check_errors.len() >= 64
            && !self.block_local_check_errors.contains_key(hash)
        {
            self.block_local_check_errors.clear();
        }
        let count = self
            .block_local_check_errors
            .entry(hash.clone())
            .or_default();
        *count = count.saturating_add(1);
        *count <= LOCAL_BLOCK_CHECK_RETRIES
    }

    pub fn root(&self) -> Option<&ArcBlockWithHash> {
        self.best_chain.first().map(|b| &b.block)
    }

    /// Whether the best tip can be served with a proof, as OCaml's
    /// `Best_tip_prover.prove` decides: only if the chain from the root to the
    /// best tip is k + 1 blocks, or the root is the genesis block. OCaml
    /// rejects a shorter proof and bans the sender, so a node that restored a
    /// shorter chain from its frontier store answers nothing until it has k + 1
    /// blocks (R20 D5).
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/8250f62a9bb6450f6c9fdc9a3af72da62c2f5e39/src/lib/best_tip_prover/best_tip_prover.ml#L47-L62>
    pub fn can_prove_best_tip(&self) -> bool {
        let (Some(root), Some(tip)) = (self.root(), self.best_tip()) else {
            return false;
        };
        let k = tip.constants().k.as_u32() as usize;
        root.is_genesis() || self.best_chain.len() == k.saturating_add(1)
    }

    /// Whether the sync must not take a new target: a restore from the
    /// frontier store is still to be decided, or replaying (R20 D5, I5d1).
    /// Whether the sync must not take a new target yet: while a restore
    /// from the frontier store is to be decided or replaying (R20 D5), and,
    /// for a node that deferred its genesis ledgers (I5d2), until they are
    /// loaded if the restore didn't happen.
    pub fn persist_holds_sync(&self) -> bool {
        self.persist.holds_sync(self.config.persist.restore) || self.genesis_ledgers_hold_sync()
    }

    /// Whether the deferred genesis ledgers are to be loaded before the node
    /// bootstraps (I5d2): the restore didn't replace them.
    pub fn genesis_ledgers_needed(&self) -> bool {
        matches!(self.genesis_ledgers, GenesisLedgersState::Deferred)
            && !self.persist.holds_sync(self.config.persist.restore)
            && !self.persist.is_restored()
    }

    /// A cached genesis best tip does not imply its ledger is available.
    /// A successful restore supplies the frontier ledgers instead; otherwise
    /// the full genesis load must succeed before reads or production resume.
    pub fn genesis_ledgers_ready(&self) -> bool {
        matches!(self.genesis_ledgers, GenesisLedgersState::Loaded) || self.persist.is_restored()
    }

    fn genesis_ledgers_hold_sync(&self) -> bool {
        !self.genesis_ledgers_ready()
    }

    /// The snarked ledger to offer first, as the closest to copy, when a best
    /// tip update may change the target of the root ledger sync. While a sync
    /// is in progress, that is the sync target root's snarked ledger: synced
    /// or being synced, and one or a few blocks from the new root. Otherwise
    /// it is the frontier root's, which during a bootstrap is the genesis
    /// block's: absent with a genesis config without ledgers, and the fork's
    /// ledger with one, both far from the target.
    pub fn previous_root_snarked_ledger_hash(&self) -> Option<LedgerHash> {
        self.sync
            .root_block()
            .or_else(|| self.root())
            .map(|block| block.snarked_ledger_hash().clone())
    }

    pub fn best_tip_breadcrumb(&self) -> Option<&AppliedBlock> {
        self.best_chain.last()
    }

    pub fn root_breadcrumb(&self) -> Option<&AppliedBlock> {
        self.best_chain.first()
    }

    /// Whether the node has no usable frontier yet, so must not judge
    /// transactions: OCaml answers "Daemon is bootstrapping" then, re-bootstraps
    /// included, and its pool refuses gossip.
    ///
    /// True when there is no best tip; when the sync is (re)bootstrapping its
    /// ledgers, during which `best_chain` still holds the old, stale chain; or
    /// when the best tip is a genesis block more than `k` slots old.
    /// `GenesisInject` marks the sync `Synced` with the genesis block alone, so
    /// until the first real sync the pool would otherwise work against the
    /// genesis ledger. A fresh private network whose genesis is recent can
    /// take transactions on its genesis block.
    ///
    /// Catch-up (fetching and applying blocks) does not count: it runs for
    /// every new block.
    ///
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/mina_lib/mina_lib.ml#L392-L395>
    pub fn is_bootstrapping(&self, now: redux::Timestamp) -> bool {
        if self.ledger_recovery_pending() || !self.genesis_ledgers_ready() {
            return true;
        }
        let best_tip = self.best_tip().map(|tip| {
            let k = u64::from(tip.constants().k.as_u32());
            let window_ms = k.saturating_mul(
                mina_core::constants::constraint_constants().block_window_duration_ms,
            );
            let window_ns = window_ms.saturating_mul(1_000_000);
            let end = u64::from(tip.timestamp()).saturating_add(window_ns);
            (tip.is_genesis(), redux::Timestamp::new(end))
        });
        bootstrapping(
            best_tip,
            matches!(self.sync.sync_phase(), super::sync::SyncPhase::Bootstrap),
            now,
        )
    }

    /// FIXME
    /// Note(adonagy): This can be expensive, keep a map with all the tx hashis in the best chain
    pub fn contains_transaction(&self, hash: &TransactionHash) -> bool {
        self.best_chain.iter().any(|block| {
            block
                .body()
                .transactions()
                .any(|transaction| transaction.hash().as_ref().ok() == Some(hash))
        })
    }

    /// Looks up state body by state hash.
    pub fn get_state_body(
        &self,
        hash: &StateHash,
    ) -> Option<&MinaStateProtocolStateBodyValueStableV2> {
        self.best_chain
            .iter()
            .find_map(|block| {
                if block.hash() == hash {
                    Some(&block.header().protocol_state.body)
                } else {
                    None
                }
            })
            .or_else(|| {
                self.needed_protocol_states
                    .iter()
                    .find_map(|(block_hash, state)| {
                        if block_hash == hash {
                            Some(&state.body)
                        } else {
                            None
                        }
                    })
            })
    }

    /// Create a diff between the old best chain and the new one
    /// This is used to update the transaction pool
    pub fn maybe_make_chain_diff(&self, new_chain: &[AppliedBlock]) -> Option<BestTipDiff> {
        let old_chain = self.best_chain.as_slice();
        let new_root = new_chain.first();

        if old_chain.last() == new_chain.last() {
            // Both chains are equal
            return None;
        }

        // Look for the new root in the old chain, get its index
        let new_chain_start_at = match new_root {
            None => None,
            Some(new_root) => old_chain
                .iter()
                .enumerate()
                .rev()
                .find(|(_index, block)| *block == new_root),
        };

        let (diff_old_chain, diff_new_chain) = match new_chain_start_at {
            None => {
                // The new chain has a root not present in the old chain,
                // so the diff is the 2 wholes chains
                (old_chain, new_chain)
            }
            Some((new_chain_start_at, _)) => {
                // `new_chain_start_at` is the index of `new_root` in `old_chain`
                let Some(old_chain_advanced) = &old_chain.get(new_chain_start_at..) else {
                    bug_condition!("old_chain[{}] out of bounds", new_chain_start_at);
                    return None;
                };

                // Common length
                let len = old_chain_advanced.len().min(new_chain.len());

                // Find the first different block, search from the end
                let diff_start_at = old_chain_advanced
                    .get(..len)
                    .unwrap() // can't fail because len is the minimum len
                    .iter()
                    .rev()
                    .zip(
                        new_chain
                            .get(..len)
                            .unwrap() // can't fail because len is the minimum len
                            .iter()
                            .rev(),
                    )
                    .position(|(old_block, new_block)| old_block == new_block)
                    .map(|index| len.saturating_sub(index)) // we started from the end
                    .unwrap(); // Never panics because we know there is the common root block

                let Some(diff_old_chain) = old_chain_advanced.get(diff_start_at..) else {
                    bug_condition!("old_chain[{}] out of bounds", diff_start_at);
                    return None;
                };
                let Some(diff_new_chain) = new_chain.get(diff_start_at..) else {
                    bug_condition!("new_chain[{}] out of bounds", diff_start_at);
                    return None;
                };

                (diff_old_chain, diff_new_chain)
            }
        };

        // Collect commands and convert them to type `WithStatus::<UserCommand>`
        let collect = |chain: &[AppliedBlock]| {
            chain
                .iter()
                .flat_map(|breadcrumb| breadcrumb.commands_iter())
                .filter_map(|cmd| {
                    use ledger::scan_state::transaction_logic::{UserCommand, WithStatus};
                    Some(
                        WithStatus::<UserCommand>::try_from(cmd)
                            .ok()?
                            .into_map(UserCommand::to_valid_unsafe),
                    )
                })
                .collect::<Vec<_>>()
        };

        let removed_commands = collect(diff_old_chain);
        let new_commands = collect(diff_new_chain);

        if removed_commands.is_empty() && new_commands.is_empty() {
            return None;
        }

        Some(BestTipDiff {
            new_commands,
            removed_commands,
            reorg_best_tip: false, // TODO: Unused for now
        })
    }

    pub fn resources_usage(&self) -> serde_json::Value {
        serde_json::json!({
            "best_chain_size": self.best_chain.len(),
            "root_history_size": self.root_history.iter().count(),
            "needed_protocol_states_size": self
                .needed_protocol_states
                .len(),
            "blacklist_size": self.blacklist.len(),
            "diff_tx_size": self
                .chain_diff
                .as_ref()
                // `saturating_add` is not needed here as collection size cannot overflow usize
                // but it makes clippy satisfied
                .map(|d| d.new_commands.len().saturating_add(d.removed_commands.len()))
                .unwrap_or_default()
        })
    }
}

/// The rule of [`TransitionFrontierState::is_bootstrapping`]. `best_tip` is
/// whether the best tip is a genesis block, and until when such a genesis
/// counts as fresh; `syncing_ledgers` whether the sync is in its bootstrap
/// (ledger) phase.
fn bootstrapping(
    best_tip: Option<(bool, redux::Timestamp)>,
    syncing_ledgers: bool,
    now: redux::Timestamp,
) -> bool {
    match best_tip {
        None => true,
        Some(_) if syncing_ledgers => true,
        Some((true, fresh_until)) => fresh_until < now,
        Some((false, _)) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::bootstrapping;
    use redux::Timestamp;

    fn at(secs: u64) -> Timestamp {
        Timestamp::new(secs * 1_000_000_000)
    }

    #[test]
    fn no_best_tip_is_bootstrapping() {
        assert!(bootstrapping(None, false, at(10)));
        assert!(bootstrapping(None, true, at(10)));
    }

    /// Mainnet and devnet, before the first sync: the genesis block is the
    /// only block, and months old.
    #[test]
    fn an_old_genesis_tip_is_bootstrapping() {
        assert!(bootstrapping(Some((true, at(100))), false, at(101)));
    }

    /// A fresh private network can take transactions on its genesis block.
    #[test]
    fn a_fresh_genesis_tip_is_not() {
        assert!(!bootstrapping(Some((true, at(100))), false, at(100)));
        assert!(!bootstrapping(Some((true, at(100))), false, at(50)));
    }

    /// A re-bootstrap: `best_chain` still holds the old chain while the sync
    /// fetches ledgers, so the tip is stale.
    #[test]
    fn a_ledger_sync_is_bootstrapping_whatever_the_tip() {
        assert!(bootstrapping(Some((false, at(0))), true, at(10)));
        assert!(bootstrapping(Some((true, at(100))), true, at(10)));
    }

    #[test]
    fn a_synced_tip_is_not() {
        assert!(!bootstrapping(Some((false, at(0))), false, at(10)));
    }

    /// A link is fast once the accounts after the first answer came at
    /// [`EARLY_STAGED_MIN_SPEED`] for [`EARLY_STAGED_SPEED_SAMPLE`].
    #[test]
    fn a_link_is_fast_by_the_bytes_of_the_accounts_it_brings() {
        use super::{encoded_accounts_bytes, AccountsSpeed, EARLY_STAGED_MIN_SPEED};

        let accounts = [
            mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2::from(
                &ledger::Account::empty(),
            ),
        ];
        let size = encoded_accounts_bytes(&accounts).unwrap() as u64;
        assert!(size > 0);

        let mut first = AccountsSpeed::default();
        first.received(&accounts, at(10));
        assert_eq!((first.since, first.bytes), (Some(at(10)), 0));

        let enough = 2 * EARLY_STAGED_MIN_SPEED - size;
        let after = |bytes, now| {
            let mut speed = AccountsSpeed {
                bytes,
                ..first.clone()
            };
            speed.received(&accounts, at(now));
            speed
        };
        assert!(!after(enough, 11).is_fast(), "too short to tell");
        assert!(!after(enough - 1, 12).is_fast());
        assert!(!after(enough, 13).is_fast());
        let mut fast = after(enough, 12);
        assert!(fast.is_fast());

        // It stays fast, and nothing more is counted.
        let bytes = fast.bytes;
        fast.received(&accounts, at(100));
        assert!(fast.is_fast());
        assert_eq!(fast.bytes, bytes);
    }

    #[test]
    fn prefetch_acct_ready_rejects_oversized_account_count() {
        use super::{SnarkedLedgerPrefetch, MAX_PREFETCH_ACCT_READY_BYTES};
        use crate::transition_frontier::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;

        let mut pf = SnarkedLedgerPrefetch::default();
        let peer_id = crate::p2p::PeerId::from_bytes([1u8; 32]);
        pf.confirmed_peers.insert(peer_id);
        let accounts_depth = crate::ledger::LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT;
        let addr =
            crate::ledger::LedgerAddress::from_index(ledger::AccountIndex(0), accounts_depth);
        let expected = mina_p2p_messages::v2::LedgerHash::zero();
        let max_accounts = 1usize << ACCOUNT_SUBTREE_HEIGHT;
        let too_many = vec![
            mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2::from(
                &ledger::Account::empty(),
            );
            max_accounts + 1
        ];

        assert_eq!(
            pf.try_insert_acct_ready(addr.clone(), expected.clone(), peer_id, too_many, at(10)),
            Err(true)
        );
        assert!(pf.acct_ready.is_empty());
        assert_eq!(pf.acct_ready_bytes, 0);
        assert!(!pf.confirmed_peers.contains(&peer_id));
        assert!(pf.failed_peers.contains_key(&peer_id));
        assert_eq!(pf.acct_queue.get(&addr), Some(&expected));
        assert!(MAX_PREFETCH_ACCT_READY_BYTES > 0);
    }

    #[test]
    fn prefetch_acct_ready_enforces_byte_budget() {
        use super::{SnarkedLedgerPrefetch, MAX_PREFETCH_ACCT_READY_BYTES};
        use crate::transition_frontier::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;

        let mut pf = SnarkedLedgerPrefetch::default();
        let peer_id = crate::p2p::PeerId::from_bytes([2u8; 32]);
        let accounts_depth = crate::ledger::LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT;
        let addr =
            crate::ledger::LedgerAddress::from_index(ledger::AccountIndex(1), accounts_depth);
        let expected = mina_p2p_messages::v2::LedgerHash::zero();
        let batch = vec![
            mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2::from(
                &ledger::Account::empty(),
            ),
        ];
        pf.acct_ready_bytes = MAX_PREFETCH_ACCT_READY_BYTES;

        assert_eq!(
            pf.try_insert_acct_ready(addr.clone(), expected.clone(), peer_id, batch, at(10)),
            Err(false)
        );
        assert!(pf.acct_ready.is_empty());
        assert_eq!(pf.acct_ready_bytes, MAX_PREFETCH_ACCT_READY_BYTES);
        assert!(!pf.failed_peers.contains_key(&peer_id));
        assert_eq!(pf.acct_queue.get(&addr), Some(&expected));
    }

    /// An answer that doesn't fit in what is left of the byte budget is
    /// dropped. The budget isn't quite full, so without
    /// `acct_budget_full` the same subtree was asked for again at once, for
    /// as long as the active ledger took to sync.
    #[test]
    fn an_answer_over_the_byte_budget_ends_the_account_prefetch() {
        use super::{SnarkedLedgerPrefetch, MAX_PREFETCH_ACCT_READY_BYTES};
        use crate::transition_frontier::sync::ledger::snarked::ACCOUNT_SUBTREE_HEIGHT;

        let peer_id = crate::p2p::PeerId::from_bytes([2u8; 32]);
        let accounts_depth = crate::ledger::LEDGER_DEPTH - ACCOUNT_SUBTREE_HEIGHT;
        let addr =
            |n| crate::ledger::LedgerAddress::from_index(ledger::AccountIndex(n), accounts_depth);
        let expected = mina_p2p_messages::v2::LedgerHash::zero();
        let batch = vec![
            mina_p2p_messages::v2::MinaBaseAccountBinableArgStableV2::from(
                &ledger::Account::empty(),
            ),
        ];
        let mut pf = SnarkedLedgerPrefetch {
            hashes_complete: true,
            acct_ready_bytes: MAX_PREFETCH_ACCT_READY_BYTES - 1,
            acct_queue: [(addr(2), expected.clone())].into(),
            ..Default::default()
        };
        assert_eq!(pf.acct_request_budget(), 1);

        assert_eq!(
            pf.try_insert_acct_ready(addr(1), expected.clone(), peer_id, batch, at(10)),
            Err(false)
        );
        assert!(pf.acct_ready_bytes < MAX_PREFETCH_ACCT_READY_BYTES);
        assert_eq!(pf.acct_request_budget(), 0);
        // Both subtrees are still known to be missing, and the peer is fine.
        assert_eq!(pf.acct_queue.len(), 2);
        assert!(pf.failed_peers.is_empty());
    }

    /// OCaml peers answer 20 staged parts requests in five minutes. Early
    /// ones take five of them at most, whatever the roots do.
    #[test]
    fn a_peer_is_asked_early_for_staged_parts_once_a_root_and_once_a_minute() {
        use super::TransitionFrontierPrefetchState;
        use mina_p2p_messages::v2::StateHash;

        let root = |n: u64| StateHash::from_fp(mina_curves::pasta::Fp::from(n));
        let peer = |n: u8| crate::p2p::PeerId::from_bytes([n; 32]);
        let mut prefetch = TransitionFrontierPrefetchState::default();

        assert!(prefetch.may_ask_staged_early(&peer(1), &root(1), at(0)));
        prefetch.staged_asked_early(peer(1), root(1), at(0));
        // The same root: never again, however the request ended.
        assert!(!prefetch.may_ask_staged_early(&peer(1), &root(1), at(1)));
        assert!(!prefetch.may_ask_staged_early(&peer(1), &root(1), at(600)));
        // Another peer is asked instead.
        assert!(prefetch.may_ask_staged_early(&peer(2), &root(1), at(1)));
        // Another root: only after a minute.
        assert!(!prefetch.may_ask_staged_early(&peer(1), &root(2), at(59)));
        assert!(prefetch.may_ask_staged_early(&peer(1), &root(2), at(60)));

        // A root that moves every second gets five requests in five minutes.
        let mut prefetch = TransitionFrontierPrefetchState::default();
        let mut asked = 0;
        for s in 0..300 {
            if prefetch.may_ask_staged_early(&peer(1), &root(s), at(s)) {
                prefetch.staged_asked_early(peer(1), root(s), at(s));
                asked += 1;
            }
        }
        assert_eq!(asked, 5);

        // Peers that no longer wait are forgotten.
        prefetch.staged_asked_early(peer(2), root(1000), at(1000));
        assert_eq!(prefetch.staged_asked_peers.len(), 1);
    }

    #[test]
    fn validated_body_blocks_is_bound_to_exact_arc_instance() {
        use std::sync::Arc;

        use super::TransitionFrontierPrefetchState;
        use mina_core::block::BlockWithHash;

        let hash = mina_p2p_messages::v2::StateHash::zero();
        const GOSSIP: &[u8] =
            include_bytes!("../../../web-verifier/tests/fixtures/mainnet-563978.gossipbin");
        let raw_block: mina_p2p_messages::v2::MinaBlockBlockStableV2 =
            mina_p2p_messages::binprot::BinProtRead::binprot_read(&mut &GOSSIP[9..]).unwrap();
        let block_a = BlockWithHash {
            hash: hash.clone(),
            block: Arc::new(raw_block.clone()),
        };
        let block_b = BlockWithHash {
            hash,
            block: Arc::new(raw_block),
        };
        let mut prefetch = TransitionFrontierPrefetchState::default();
        prefetch.mark_body_validated(&block_a);
        assert!(prefetch.is_body_validated(&block_a));
        assert!(
            !prefetch.is_body_validated(&block_b),
            "different Arc instance with same StateHash must not inherit body validation"
        );
        drop(block_a);
        prefetch.prune_dead_validated_bodies();
        assert!(prefetch.validated_body_blocks.is_empty());
    }

    #[test]
    fn retain_snarked_targets_evicts_obsolete_ledgers_and_rpc_index() {
        use super::{SnarkedLedgerPrefetch, TransitionFrontierPrefetchState};
        use mina_p2p_messages::v2::LedgerHash;

        let keep_hash = LedgerHash::from_fp(mina_curves::pasta::Fp::from(1u64));
        let obsolete_hash = LedgerHash::from_fp(mina_curves::pasta::Fp::from(2u64));
        let peer_a = crate::p2p::PeerId::from_bytes([1u8; 32]);
        let peer_b = crate::p2p::PeerId::from_bytes([2u8; 32]);

        let mut prefetch = TransitionFrontierPrefetchState::default();
        prefetch
            .snarked
            .insert(keep_hash.clone(), SnarkedLedgerPrefetch::default());
        prefetch
            .snarked
            .insert(obsolete_hash.clone(), SnarkedLedgerPrefetch::default());
        prefetch
            .snarked_rpc_index
            .insert((peer_a, 1), (keep_hash.clone(), None));
        prefetch
            .snarked_rpc_index
            .insert((peer_b, 2), (obsolete_hash.clone(), None));

        prefetch.retain_snarked_targets(&[keep_hash.clone()]);
        assert!(prefetch.snarked.contains_key(&keep_hash));
        assert!(!prefetch.snarked.contains_key(&obsolete_hash));
        assert!(prefetch.has_snarked_rpc(peer_a, 1));
        assert!(!prefetch.has_snarked_rpc(peer_b, 2));
    }
}
