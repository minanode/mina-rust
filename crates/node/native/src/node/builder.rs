//! Node builder for configuring and constructing native Mina nodes.
//!
//! See [`NodeBuilder`] for the main entry point.

use std::{
    fs::File,
    io::{BufRead, BufReader, Read},
    net::IpAddr,
    path::Path,
    sync::Arc,
    time::Duration,
};

use anyhow::Context;
use ledger::proofs::provers::BlockProver;
use mina_core::{consensus::ConsensusConstants, constants::constraint_constants};
use mina_node::{
    account::{AccountPublicKey, AccountSecretKey},
    daemon_json::Daemon,
    event_source::P2pEvent,
    p2p::{
        channels::ChannelId, connection::outgoing::P2pConnectionOutgoingInitOpts,
        identity::SecretKey as P2pSecretKey, P2pLimits, P2pMeshsubConfig, P2pTimeouts, PeerId,
    },
    service::Recorder,
    snark::{get_srs, BlockVerifier, LazyVerifierSRS, TransactionVerifier},
    transition_frontier::{
        archive::archive_config::ArchiveConfig, genesis::GenesisConfig,
        persist::TransitionFrontierPersistConfig,
    },
    BlockProducerConfig, GlobalConfig, LedgerConfig, P2pConfig, SnarkConfig, SnarkerConfig,
    SnarkerSetting, SnarkerStrategy, TransitionFrontierConfig,
};
use mina_node_common::{archive::config::ArchiveStorageOptions, p2p::TaskSpawner, EventSender};
use mina_p2p_messages::v2::{NonZeroCurvePoint, ProtocolVersionStableV2};
use rand::Rng;

use crate::NodeServiceBuilder;

use super::Node;

/// Builder for constructing a native Mina node with fluent API.
pub struct NodeBuilder {
    /// Seed for RNG, used in `Node::new()` for replay. If `None` in constructor,
    /// a random seed is generated.
    rng_seed: [u8; 32],
    /// If `Some`, overrides system time (for testing). If `None`, uses real time.
    custom_initial_time: Option<redux::Timestamp>,
    /// Genesis block configuration.
    genesis_config: Arc<GenesisConfig>,
    /// P2P networking configuration.
    p2p: P2pConfig,
    /// If `Some`, uses provided key. If `None`, `P2pSecretKey::rand()` in `build()`.
    p2p_sec_key: Option<P2pSecretKey>,
    /// If `true`, node acts as seed (no initial peers needed).
    p2p_is_seed: bool,
    /// If `true`, the initial peers come from a list the operator chose, even
    /// if it has none.
    p2p_has_peer_list: bool,
    /// If `true`, P2P service already spawned via custom task spawner.
    p2p_is_started: bool,
    /// If `Some`, enables block production. If `None`, node is non-producing.
    block_producer: Option<BlockProducerConfig>,
    /// If `Some`, enables archive mode. If `None`, no archiving.
    archive: Option<ArchiveConfig>,
    /// If `Some`, enables SNARK worker. If `None`, no SNARK work.
    snarker: Option<SnarkerSetting>,
    /// How the SNARK worker selects jobs, also one started later (P5.4).
    snarker_strategy: SnarkerStrategy,
    block_first_lead: Option<Duration>,
    /// Service builder for I/O components.
    service: NodeServiceBuilder,
    /// If `Some`, uses provided SRS. If `None`, `get_srs()` in `build()`.
    verifier_srs: Option<LazyVerifierSRS>,
    /// If `Some`, uses provided index. If `None`, `BlockVerifier::make()` in `build()`.
    block_verifier_index: Option<BlockVerifier>,
    /// If `Some`, uses provided. If `None`, `TransactionVerifier::make()` in `build()`.
    work_verifier_index: Option<TransactionVerifier>,
    /// If `Some`, starts HTTP RPC server on port. If `None`, no RPC server.
    http_port: Option<u16>,
    /// Daemon JSON configuration.
    daemon_conf: Daemon,
    /// If `Some`, overrides computed chain ID (for interop testing).
    chain_id_override: Option<mina_core::ChainId>,
    /// If `true`, skips SNARK proof verification (for interop testing).
    skip_proof_verification: bool,
    /// The frontier store (R20), off by default.
    persist: TransitionFrontierPersistConfig,
    /// The full genesis config whose ledgers are loaded only if the node
    /// bootstraps (I5d2).
    genesis_ledgers_deferred: Option<Arc<GenesisConfig>>,
    /// How many retired roots keep their scan state
    /// (`TransitionFrontierConfig::retired_root_scan_states`).
    retired_root_scan_states: Option<usize>,
    /// The operator may start, stop and re-price the SNARK worker while the
    /// node runs (P5.4).
    worker_control: bool,
    /// The included-work log the last run kept (P5.4).
    included_work: Option<mina_node::external_snark_worker::IncludedWorkLog>,
    /// Why the saved worker setting was not used (P5.4).
    worker_setting_warning: Option<String>,
    /// The block production history the last run kept (F-producer).
    block_production: Option<mina_node::stats::block_producer::BlockProductionHistory>,
    /// Opt-in uptime, node status and node error reporters (R43e.2).
    reporting: crate::reporting::ReportingConfig,
}

impl NodeBuilder {
    pub fn new(
        custom_rng_seed: Option<[u8; 32]>,
        daemon_conf: Daemon,
        genesis_config: Arc<GenesisConfig>,
    ) -> Self {
        let rng_seed = custom_rng_seed.unwrap_or_else(|| {
            let mut seed = [0; 32];
            getrandom::getrandom(&mut seed).unwrap_or_else(|_| {
                seed = rand::thread_rng().gen();
            });
            seed
        });
        Self {
            rng_seed,
            custom_initial_time: None,
            genesis_config,
            p2p: P2pConfig {
                catchup_rpc: Default::default(),
                libp2p_port: None,
                listen_port: None,
                // Must be replaced with builder api.
                identity_pub_key: P2pSecretKey::deterministic(0).public_key(),
                initial_peers: Vec::new(),
                external_addrs: Vec::new(),
                enabled_channels: ChannelId::without_signaling().collect(),
                peer_discovery: true,
                seed_only: false,
                sharing: Default::default(),
                meshsub: P2pMeshsubConfig {
                    initial_time: Duration::ZERO,
                    ..Default::default()
                },
                timeouts: P2pTimeouts::default(),
                limits: P2pLimits::default().with_max_peers(Some(100)),
            },
            p2p_sec_key: None,
            p2p_is_seed: false,
            p2p_has_peer_list: false,
            p2p_is_started: false,
            block_producer: None,
            archive: None,
            snarker: None,
            snarker_strategy: SnarkerStrategy::default(),
            block_first_lead: Some(Duration::from_secs(420)),
            service: NodeServiceBuilder::new(rng_seed),
            verifier_srs: None,
            block_verifier_index: None,
            work_verifier_index: None,
            http_port: None,
            daemon_conf,
            chain_id_override: None,
            skip_proof_verification: false,
            persist: Default::default(),
            genesis_ledgers_deferred: None,
            retired_root_scan_states: None,
            worker_control: false,
            included_work: None,
            worker_setting_warning: None,
            block_production: None,
            reporting: Default::default(),
        }
    }

    pub fn catchup_rpc(
        &mut self,
        enabled: bool,
        peers: impl IntoIterator<Item = mina_node::p2p::PeerId>,
    ) -> &mut Self {
        self.p2p.catchup_rpc = mina_node::p2p::P2pCatchupRpcConfig {
            enabled,
            peers: peers.into_iter().collect(),
        };
        self
    }

    /// Override chain ID for P2P networking (interop testing).
    pub fn chain_id_override(&mut self, chain_id: mina_core::ChainId) -> &mut Self {
        self.chain_id_override = Some(chain_id);
        self
    }

    /// Skip SNARK proof verification (interop testing).
    pub fn skip_proof_verification(&mut self, skip: bool) -> &mut Self {
        self.skip_proof_verification = skip;
        self
    }

    /// Set custom initial time. Used for testing.
    pub fn custom_initial_time(&mut self, time: redux::Timestamp) -> &mut Self {
        self.custom_initial_time = Some(time);
        self
    }

    /// If not called, random one will be generated and used instead.
    pub fn p2p_sec_key(&mut self, key: P2pSecretKey) -> &mut Self {
        self.p2p.identity_pub_key = key.public_key();
        self.p2p_sec_key = Some(key);
        self
    }

    /// Keep the default identity in the work directory. Call after explicit
    /// key options: they take precedence and do not read or write a key file.
    pub fn p2p_identity(&mut self, work_dir: &Path) -> anyhow::Result<&mut Self> {
        let key = crate::identity::resolve(work_dir, self.p2p_sec_key.clone())?;
        tracing::info!(peer_id = %key.public_key().peer_id().to_libp2p_string(), "P2P identity");
        Ok(self.p2p_sec_key(key))
    }

    pub fn p2p_libp2p_port(&mut self, port: u16) -> &mut Self {
        self.p2p.libp2p_port = Some(port);
        self
    }

    /// Set up node as a seed node.
    pub fn p2p_seed_node(&mut self) -> &mut Self {
        self.p2p_is_seed = true;
        self
    }

    /// Introduce browsers that opted in to sharing to each other, within the
    /// limits of `mina_p2p::sharing`. The signalling channels serve nothing
    /// else: this node neither asks for introductions nor takes offers.
    pub fn p2p_sharing_relay(&mut self) -> &mut Self {
        self.p2p
            .enabled_channels
            .extend([ChannelId::SignalingDiscovery, ChannelId::SignalingExchange]);
        self.p2p.sharing = mina_node::p2p::P2pSharing::relay();
        self
    }

    pub fn p2p_no_discovery(&mut self) -> &mut Self {
        self.p2p.peer_discovery = false;
        self
    }

    /// Extend p2p initial peers from an iterable.
    pub fn initial_peers(
        &mut self,
        peers: impl IntoIterator<Item = P2pConnectionOutgoingInitOpts>,
    ) -> &mut Self {
        self.p2p.initial_peers.extend(peers);
        self
    }

    pub fn external_addrs(&mut self, v: impl Iterator<Item = IpAddr>) -> &mut Self {
        self.p2p.external_addrs.extend(v);
        self
    }

    /// ICE servers, UDP ports and NAT addresses of the node's WebRTC
    /// connections (W1). Call it before `p2p_custom_task_spawner`.
    pub fn p2p_webrtc_config(&mut self, config: mina_node::p2p::webrtc::WebrtcConfig) -> &mut Self {
        assert!(
            !self.p2p_is_started,
            "p2p_webrtc_config must come before the p2p service starts"
        );
        self.service.p2p_webrtc_config(config);
        self
    }

    /// Extend p2p initial peers from file.
    pub fn initial_peers_from_file(&mut self, path: impl AsRef<Path>) -> anyhow::Result<&mut Self> {
        self.p2p_has_peer_list = true;
        peers_from_reader(
            &mut self.p2p.initial_peers,
            File::open(&path).context(anyhow::anyhow!(
                "opening peer list file {:?}",
                path.as_ref()
            ))?,
        )
        .context(anyhow::anyhow!(
            "reading peer list file {:?}",
            path.as_ref()
        ))?;

        Ok(self)
    }

    /// Extend p2p initial peers by opening the url.
    pub fn initial_peers_from_url(
        &mut self,
        url: impl reqwest::IntoUrl,
    ) -> anyhow::Result<&mut Self> {
        self.p2p_has_peer_list = true;
        let url = url.into_url().context("failed to parse peers url")?;
        peers_from_reader(
            &mut self.p2p.initial_peers,
            reqwest::blocking::get(url.clone())
                .context(anyhow::anyhow!("reading peer list url {url}"))?,
        )
        .context(anyhow::anyhow!("reading peer list url {url}"))?;
        Ok(self)
    }

    pub fn p2p_max_peers(&mut self, limit: usize) -> &mut Self {
        self.p2p.limits = self.p2p.limits.with_max_peers(Some(limit));
        self
    }

    /// The most sync requests kept unanswered with one libp2p peer.
    pub fn p2p_sync_requests_per_peer(&mut self, limit: usize) -> &mut Self {
        self.p2p.limits = self.p2p.limits.with_sync_requests_per_peer(Some(limit));
        self
    }

    /// Override default p2p task spawner.
    pub fn p2p_custom_task_spawner(
        &mut self,
        spawner: impl TaskSpawner,
    ) -> anyhow::Result<&mut Self> {
        let sec_key: P2pSecretKey = self.p2p_sec_key.clone().ok_or_else(|| anyhow::anyhow!("before calling `with_p2p_custom_task_spawner` method, p2p secret key needs to be set with `with_p2p_sec_key`."))?;
        self.service
            .p2p_init_with_custom_task_spawner(sec_key, spawner);
        self.p2p_is_started = true;
        Ok(self)
    }

    /// Set up block producer.
    pub fn block_producer(
        &mut self,
        key: AccountSecretKey,
        provers: Option<BlockProver>,
    ) -> &mut Self {
        self.block_producer = Some(BlockProducerConfig::new(key.public_key().into()));
        self.service.block_producer_init(key, provers);
        self
    }

    /// Set up block producer using keys from file.
    pub fn block_producer_from_file(
        &mut self,
        path: impl AsRef<Path>,
        password: &str,
        provers: Option<BlockProver>,
    ) -> anyhow::Result<&mut Self> {
        let key = AccountSecretKey::from_encrypted_file(&path, password).with_context(|| {
            format!(
                "Failed to decrypt secret key file: {}",
                path.as_ref().display()
            )
        })?;
        Ok(self.block_producer(key, provers))
    }

    /// Turns the frontier store on (R20): the node writes each chain's store
    /// to `<base_dir>/<chain id>/frontier`, checkpointing its root every
    /// `checkpoint_interval_secs`. `reset` deletes the store when it is
    /// opened. A restart doesn't load it yet (I5d1 and I5d2).
    pub fn frontier_store(
        &mut self,
        base_dir: std::path::PathBuf,
        reset: bool,
        checkpoint_interval_secs: u64,
        restore: bool,
    ) -> &mut Self {
        self.persist = TransitionFrontierPersistConfig {
            enabled: true,
            checkpoint_interval_secs,
            restore,
            ..Default::default()
        };
        let build = mina_node::BuildEnv::get();
        let node_commit = format!("{} {}", build.version, build.git.commit_hash);
        self.service
            .frontier_store_init(base_dir, reset, node_commit);
        self
    }

    pub fn frontier_store_load_timeout(&mut self, seconds: u64) -> &mut Self {
        self.persist.load_timeout_secs = seconds;
        self
    }

    /// Keeps the genesis of the daemon JSON config in `cache` after its
    /// full load, for the next start (I5d2).
    pub fn genesis_cache(
        &mut self,
        cache: mina_node::transition_frontier::genesis::GenesisCache,
    ) -> &mut Self {
        self.service.genesis_cache_init(cache);
        self
    }

    /// The genesis config was kept by the genesis cache (I5d2): `full` is the
    /// config it was kept of, whose ledgers are loaded only if the node
    /// bootstraps (the restore from the frontier store replaces them).
    pub fn genesis_ledgers_deferred(&mut self, full: Arc<GenesisConfig>) -> &mut Self {
        self.genesis_ledgers_deferred = Some(full);
        self
    }

    /// How many of the newest retired roots keep their scan state, to serve
    /// their staged ledger to peers that bootstrap from them. `None`, the
    /// default, keeps it for all `k + 10`.
    pub fn retired_root_scan_states(&mut self, count: Option<usize>) -> &mut Self {
        self.retired_root_scan_states = count;
        self
    }

    pub fn archive(&mut self, options: ArchiveStorageOptions, work_dir: String) -> &mut Self {
        self.archive = Some(ArchiveConfig::new(work_dir.clone()));
        self.service.archive_init(options, work_dir.clone());
        self
    }

    /// Receive block producer's coinbase reward to another account.
    pub fn custom_coinbase_receiver(
        &mut self,
        addr: NonZeroCurvePoint,
    ) -> anyhow::Result<&mut Self> {
        let bp = self.block_producer.as_mut().ok_or_else(|| {
            anyhow::anyhow!(
                "can't set custom_coinbase_receiver when block producer is not initialized."
            )
        })?;
        bp.custom_coinbase_receiver = Some(addr);
        Ok(self)
    }

    pub fn block_inject_delay_ms(&mut self, delay_ms: u64) -> anyhow::Result<&mut Self> {
        let bp = self.block_producer.as_mut().ok_or_else(|| {
            anyhow::anyhow!(
                "can't set block_inject_delay_ms when block producer is not initialized."
            )
        })?;
        bp.block_inject_delay_ms =
            mina_node::block_producer::effective_block_inject_delay_ms(delay_ms);
        Ok(self)
    }

    /// The protocol version produced blocks propose, in place of
    /// `PROPOSED_PROTOCOL_VERSION`.
    pub fn proposed_protocol_version(
        &mut self,
        version: ProtocolVersionStableV2,
    ) -> anyhow::Result<&mut Self> {
        let bp = self.block_producer.as_mut().ok_or_else(|| {
            anyhow::anyhow!(
                "can't set proposed_protocol_version when block producer is not initialized."
            )
        })?;
        mina_node::core::protocol_version::check_proposed(&version)
            .map_err(|error| anyhow::anyhow!("invalid proposed protocol version: {error}"))?;
        bp.proposed_protocol_version = Some(version);
        Ok(self)
    }

    pub fn custom_block_producer_config(
        &mut self,
        config: BlockProducerConfig,
    ) -> anyhow::Result<&mut Self> {
        let mut config = config;
        config.block_inject_delay_ms = mina_node::block_producer::effective_block_inject_delay_ms(
            config.block_inject_delay_ms,
        );
        *self.block_producer.as_mut().ok_or_else(|| {
            anyhow::anyhow!("block producer not initialized! Call `block_producer` function first.")
        })? = config;
        Ok(self)
    }

    /// Run the SNARK worker. `public_key` receives the fees, `fee` is in
    /// nanomina. As with OCaml's `--run-snark-worker`, no private key is needed.
    pub fn snarker(&mut self, public_key: AccountPublicKey, fee: u64) -> &mut Self {
        self.snarker = Some(SnarkerSetting { public_key, fee });
        self
    }

    /// How the SNARK worker selects jobs (`--snarker-strategy`): one started
    /// with the node, and one the operator starts later (P5.4). OCaml's
    /// default, random, if not set.
    pub fn snarker_strategy(&mut self, strategy: SnarkerStrategy) -> &mut Self {
        self.snarker_strategy = strategy;
        self
    }

    /// Lead before a known won slot for the native worker. `None` disables it.
    pub fn block_first_lead(&mut self, lead: Option<Duration>) -> &mut Self {
        self.block_first_lead = lead;
        self
    }

    /// Lets the operator start, stop and re-price the SNARK worker while the
    /// node runs (P5.4, `--allow-worker-control`). It changes where fees go:
    /// never with a public HTTP API.
    pub fn worker_control(&mut self, allowed: bool) -> &mut Self {
        self.worker_control = allowed;
        self
    }

    /// The SNARK worker setting saved in the work directory could not be
    /// used: the dashboard shows `warning` (P5.4).
    pub fn snark_worker_setting_warning(&mut self, warning: String) -> &mut Self {
        self.worker_setting_warning = Some(warning);
        self
    }

    /// Keeps the SNARK worker's setting and the log of our included work in
    /// `dir`, the work directory (P5.4), and takes up the log the last run
    /// kept. An unreadable log is started afresh, with a warning.
    pub fn snark_worker_files(&mut self, dir: std::path::PathBuf) -> &mut Self {
        let mut files = mina_node_common::snark_worker_files::SnarkWorkerFiles::new(dir);
        match files.load_included_work() {
            Ok(log) => self.included_work = log,
            Err(error) => mina_core::warn!(
                mina_core::log::system_time();
                kind = "SnarkWorkerIncludedWorkUnreadable",
                summary = "the included-work log could not be read: a new one is started",
                error = error.to_string(),
            ),
        }
        self.service.snark_worker_files_init(files);
        self
    }

    /// Keeps the block producer's history in `dir`, the work directory, and
    /// takes up what the last run kept (F-producer). An unreadable file is
    /// started afresh, with a warning.
    pub fn block_production_history(&mut self, dir: std::path::PathBuf) -> &mut Self {
        let file = mina_node_common::block_production_file::BlockProductionFile::new(dir);
        match file.load() {
            Ok(history) => self.block_production = history,
            Err(error) => mina_core::warn!(
                mina_core::log::system_time();
                kind = "BlockProductionHistoryUnreadable",
                summary = "the block production history could not be read: a new one is started",
                error = error.to_string(),
            ),
        }
        self.service.block_production_file_init(file);
        self
    }

    /// Set verifier srs. If not set, default will be used.
    pub fn verifier_srs(&mut self, srs: impl Into<LazyVerifierSRS>) -> &mut Self {
        self.verifier_srs = Some(srs.into());
        self
    }

    pub fn block_verifier_index(&mut self, index: BlockVerifier) -> &mut Self {
        self.block_verifier_index = Some(index);
        self
    }

    pub fn work_verifier_index(&mut self, index: TransactionVerifier) -> &mut Self {
        self.work_verifier_index = Some(index);
        self
    }

    pub fn gather_stats(&mut self) -> &mut Self {
        self.service.gather_stats();
        self
    }

    pub fn record(&mut self, recorder: Recorder) -> &mut Self {
        self.service.record(recorder);
        self
    }

    /// Starts the HTTP server on an already-bound operator listener.
    /// `tx_submission` allows `POST /send-payment` and the GraphQL mutations
    /// that submit transactions; it should be off on public relays.
    pub fn http_server(
        &mut self,
        listener: std::net::TcpListener,
        metrics_listener: Option<std::net::TcpListener>,
        metrics_store_root: Option<std::path::PathBuf>,
        options: crate::http_server::HttpServerOptions,
    ) -> std::io::Result<&mut Self> {
        self.http_port = Some(listener.local_addr()?.port());
        self.service
            .http_server_init(listener, metrics_listener, metrics_store_root, options)?;
        Ok(self)
    }

    /// Starts a separate signaling-only listener, already bound by the CLI.
    #[cfg(feature = "p2p-webrtc")]
    pub fn webrtc_signal_server(&mut self, listener: std::net::TcpListener) -> &mut Self {
        self.service.webrtc_signal_server_init(listener);
        self
    }

    /// Starts the configured reporters with the node; each runs only with
    /// its URL.
    pub fn reporting(&mut self, config: crate::reporting::ReportingConfig) -> &mut Self {
        self.reporting = config;
        self
    }

    /// The initial peers but the node itself: those with an address, and those
    /// whose name doesn't resolve yet. A node given none dials the network's
    /// seeds: those of its online list, as the OCaml node does, and the
    /// built-in ones, in case the list is of no use. One given a list of its
    /// own dials the built-in ones only if they resolve and no name of that
    /// list does.
    fn peers_to_dial(
        &mut self,
        own_id: &PeerId,
        built_in: Vec<P2pConnectionOutgoingInitOpts>,
        timeout: Duration,
    ) -> ResolvedAndNot {
        let others = |(mut resolved, mut unresolved): ResolvedAndNot| {
            for peers in [&mut resolved, &mut unresolved] {
                peers.retain(|opts| opts.peer_id() != own_id);
            }
            (resolved, unresolved)
        };
        let mut peers = std::mem::take(&mut self.p2p.initial_peers);
        if !peers.is_empty() && self.p2p_has_peer_list && !self.p2p_is_seed {
            let (mut peers, unresolved) = resolve_hosts(peers);
            if peers.is_empty() {
                (peers, _) = resolve_hosts(built_in);
            }
            return others((peers, unresolved));
        }
        if peers.is_empty() && !self.p2p_is_seed {
            if !self.p2p_has_peer_list {
                peers = self.listed_seeds(timeout);
            }
            for seed in built_in {
                if !peers.iter().any(|peer| peer.peer_id() == seed.peer_id()) {
                    peers.push(seed);
                }
            }
        }
        others(resolve_hosts(peers))
    }

    /// The seeds of the list that the genesis config names, or else of the
    /// network's official one. None if it can't be downloaded.
    fn listed_seeds(&self, timeout: Duration) -> Vec<P2pConnectionOutgoingInitOpts> {
        let official = || mina_core::NetworkConfig::global().peer_list_url.to_owned();
        let url = self.daemon_conf.peer_list_url().unwrap_or_else(official);
        let server = url_origin(&url);
        download_peers(url, timeout).unwrap_or_else(|error| {
            mina_core::warn!(
                mina_core::log::system_time();
                kind = "SeedListUnavailable",
                summary = format!("no seed list from {server}, using the built-in seeds: {error:#}"),
            );
            Vec::new()
        })
    }

    pub fn build(mut self) -> anyhow::Result<Node> {
        // Whichever setter put it there, a produced block must propose only a
        // version that peers accept and an archive stores.
        if let Some(bp) = &self.block_producer {
            bp.check_proposed_protocol_version()
                .map_err(|error| anyhow::anyhow!("invalid proposed protocol version: {error}"))?;
        }
        self.genesis_config.initialize_runtime()?;
        if let Some(daemon) = self.genesis_config.runtime_config()?.daemon {
            self.daemon_conf = daemon;
        }
        let p2p_sec_key = self.p2p_sec_key.clone().unwrap_or_else(P2pSecretKey::rand);
        self.p2p_sec_key(p2p_sec_key.clone());
        let (peers, unresolved) = self.peers_to_dial(
            &p2p_sec_key.public_key().peer_id(),
            default_peers(),
            PEER_LIST_TIMEOUT,
        );
        self.p2p.initial_peers = peers;
        let events = self.service.event_sender().clone();
        resolve_later(unresolved, RESOLVE_WAIT, resolve_hosts, events)
            .context("starting the lookup of the peers' names")?;

        let srs = self
            .verifier_srs
            .unwrap_or_else(|| LazyVerifierSRS::ready(get_srs()));
        let block_verifier_index = self
            .block_verifier_index
            .unwrap_or_else(BlockVerifier::make);
        let work_verifier_index = self
            .work_verifier_index
            .unwrap_or_else(TransactionVerifier::make);

        let initial_time = self
            .custom_initial_time
            .unwrap_or_else(redux::Timestamp::global_now);
        self.p2p.meshsub.initial_time = initial_time
            .checked_sub(redux::Timestamp::ZERO)
            .unwrap_or_default();

        let protocol_constants = self.genesis_config.protocol_constants()?;
        let consensus_consts =
            ConsensusConstants::create(constraint_constants(), &protocol_constants);

        // build config
        let node_config = mina_node::Config {
            global: GlobalConfig {
                snark_work_fee: self
                    .reporting
                    .uptime
                    .as_ref()
                    .map(|config| config.snark_work_fee.clone()),
                build: mina_node::BuildEnv::get().into(),
                snarker: self.snarker.map(|setting| {
                    let mut config =
                        SnarkerConfig::with_setting(&setting, None, self.snarker_strategy);
                    config.block_first_lead =
                        self.block_producer.as_ref().and(self.block_first_lead);
                    config
                }),
                consensus_constants: consensus_consts.clone(),
                testing_run: false,
                client_port: self.http_port,
                chain_id_override: self.chain_id_override,
                skip_proof_verification: self.skip_proof_verification,
                worker_control: self.worker_control,
                snarker_strategy: self.snarker_strategy,
                block_first_lead: self.block_producer.as_ref().and(self.block_first_lead),
            },
            p2p: self.p2p,
            ledger: LedgerConfig {},
            snark: SnarkConfig {
                block_verifier_index,
                block_verifier_srs: srs.clone(),
                work_verifier_index,
                work_verifier_srs: srs,
            },
            transition_frontier: TransitionFrontierConfig {
                persist: self.persist,
                genesis_ledgers_deferred: self.genesis_ledgers_deferred,
                retired_root_scan_states: self.retired_root_scan_states,
                ..TransitionFrontierConfig::new(self.genesis_config)
            },
            block_producer: self.block_producer,
            archive: self.archive,
            tx_pool: ledger::transaction_pool::Config {
                trust_system: (),
                pool_max_size: self.daemon_conf.tx_pool_max_size(),
                slot_tx_end: self.daemon_conf.slot_tx_end(),
            },
        };

        crate::reporting::start(
            self.service.rpc_sender(),
            std::mem::take(&mut self.reporting),
            crate::reporting::ReportingContext::new(
                consensus_consts.slot_duration_ms,
                crate::reporting::uptime::profile_network_id(),
                mina_node::BuildEnv::get().git.commit_hash,
            ),
        )
        .context("starting the reporters")?;

        // build service
        let mut service = self.service;
        service.ledger_init();
        service.skip_proof_verification(self.skip_proof_verification);

        if !self.p2p_is_started {
            service.p2p_init(p2p_sec_key);
        }

        let mut service = service.build()?;
        if let (Some(history), Some(stats)) = (self.block_production, service.stats()) {
            stats.block_producer().restore(history);
            stats
                .block_producer()
                .resolve_restored_schedules(initial_time);
        }
        let mut state = mina_node::State::new(node_config, &consensus_consts, initial_time);
        if let Some(log) = self.included_work {
            state.external_snark_worker.restore_included_work(log);
        }
        if let Some(warning) = self.worker_setting_warning {
            state.external_snark_worker.set_setting_warning(warning);
        }

        Ok(Node::new(self.rng_seed, state, service, None))
    }
}

/// How long a start waits for the network's seed list.
const PEER_LIST_TIMEOUT: Duration = Duration::from_secs(5);
/// A list of seeds is about a kilobyte.
const PEER_LIST_MAX_BYTES: u64 = 1 << 14;

/// The URL without what may be secret, for the log.
fn url_origin(url: &str) -> String {
    reqwest::Url::parse(url).map_or_else(
        |_| "a malformed URL".to_owned(),
        |url| url.origin().ascii_serialization(),
    )
}

/// The peers listed at the URL, if it gives them within the timeout.
fn download_peers(
    url: String,
    timeout: Duration,
) -> anyhow::Result<Vec<P2pConnectionOutgoingInitOpts>> {
    let download = move || -> anyhow::Result<Vec<_>> {
        let client = reqwest::blocking::Client::builder().timeout(timeout);
        // The tests' servers are local.
        #[cfg(test)]
        let client = client.no_proxy();
        let response = client
            .build()
            .and_then(|client| client.get(url).send()?.error_for_status())
            .map_err(reqwest::Error::without_url)?;
        let mut list = Vec::new();
        response
            .take(PEER_LIST_MAX_BYTES + 1)
            .read_to_end(&mut list)?;
        anyhow::ensure!(
            list.len() as u64 <= PEER_LIST_MAX_BYTES,
            "the list is too long"
        );
        parse_peers(&*list)
    };
    // On a thread that is left behind when time is up: the client's own timeout
    // starts again with each read. The client also panics on a thread of an
    // async runtime, where a caller may build its node.
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("seed-list".to_owned())
        .spawn(move || sender.send(download()))?;
    receiver
        .recv_timeout(timeout)
        .context("the download didn't end in time")?
}

fn default_peers() -> Vec<P2pConnectionOutgoingInitOpts> {
    mina_core::NetworkConfig::global()
        .default_peers
        .iter()
        .map(|s| s.parse().unwrap())
        .collect()
}

fn peers_from_reader(
    peers: &mut Vec<P2pConnectionOutgoingInitOpts>,
    read: impl Read,
) -> anyhow::Result<()> {
    peers.extend(parse_peers(read)?);
    Ok(())
}

/// The addresses in a list of one a line.
fn parse_peers(read: impl Read) -> anyhow::Result<Vec<P2pConnectionOutgoingInitOpts>> {
    let reader = BufReader::new(read);
    let mut parsed = Vec::new();
    for line in reader.lines() {
        let line = line.context("reading line")?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.parse::<P2pConnectionOutgoingInitOpts>() {
            Ok(opts) => parsed.push(opts),
            Err(e) => mina_core::warn!("Peer address parse error: {:?}", e),
        }
    }
    Ok(parsed)
}

/// The wait before names that didn't resolve are looked up again. It doubles
/// each time, up to `RESOLVE_WAIT_MAX`.
const RESOLVE_WAIT: Duration = Duration::from_secs(5);
const RESOLVE_WAIT_MAX: Duration = Duration::from_secs(60);

/// The peers with their names resolved, and those whose name doesn't resolve.
type ResolvedAndNot = (
    Vec<P2pConnectionOutgoingInitOpts>,
    Vec<P2pConnectionOutgoingInitOpts>,
);

fn resolve_hosts(peers: Vec<P2pConnectionOutgoingInitOpts>) -> ResolvedAndNot {
    let mut resolved = Vec::new();
    let mut unresolved = Vec::new();
    for (peer, with_address) in
        resolve_parallel(peers, |peer| (peer.clone(), peer.with_host_resolved()))
    {
        match with_address {
            Some(peer) => resolved.push(peer),
            None => unresolved.push(peer),
        }
    }
    (resolved, unresolved)
}

/// Looks up the peers' names until each has resolved, and hands the peers to
/// the node. None resolve when the node starts before the network is up, and
/// without this the node would have no peer to dial until it is restarted.
fn resolve_later(
    mut peers: Vec<P2pConnectionOutgoingInitOpts>,
    mut wait: Duration,
    mut resolve: impl FnMut(Vec<P2pConnectionOutgoingInitOpts>) -> ResolvedAndNot + Send + 'static,
    events: EventSender,
) -> std::io::Result<()> {
    if peers.is_empty() {
        return Ok(());
    }
    let names: Vec<_> = peers.iter().map(ToString::to_string).collect();
    mina_core::warn!(
        mina_core::log::system_time();
        kind = "PeerNamesUnresolved",
        summary = format!("trying again to look up {} peers' names: {}", names.len(), names.join(", ")),
    );
    std::thread::Builder::new()
        .name("peer-names".to_owned())
        .spawn(move || {
            while !peers.is_empty() {
                std::thread::sleep(wait);
                if events.is_closed() {
                    return;
                }
                wait = (wait * 2).min(RESOLVE_WAIT_MAX);
                let (resolved, unresolved) = resolve(peers);
                for peer in resolved {
                    let _ = events.send(P2pEvent::InitialPeerResolved(peer).into());
                }
                peers = unresolved;
            }
        })?;
    Ok(())
}

const MAX_PEER_RESOLVE_THREADS: usize = 16;

fn resolve_parallel<T: Send, R: Send, F: Fn(T) -> R + Sync>(items: Vec<T>, f: F) -> Vec<R> {
    if items.len() <= 1 {
        return items.into_iter().map(f).collect();
    }
    let slots: Vec<std::sync::Mutex<Option<T>>> = items
        .into_iter()
        .map(|item| std::sync::Mutex::new(Some(item)))
        .collect();
    let results: Vec<std::sync::Mutex<Option<R>>> = (0..slots.len())
        .map(|_| std::sync::Mutex::new(None))
        .collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let workers = slots.len().min(MAX_PEER_RESOLVE_THREADS);
    let run_worker = || loop {
        let idx = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let Some(slot) = slots.get(idx) else {
            break;
        };
        if let Some(item) = slot.lock().ok().and_then(|mut g| g.take()) {
            let res = f(item);
            if let Ok(mut out) = results[idx].lock() {
                *out = Some(res);
            }
        }
    };
    std::thread::scope(|s| {
        let mut spawned = 0usize;
        for _ in 0..workers {
            if std::thread::Builder::new()
                .name("peer-dns-resolve".into())
                .spawn_scoped(s, &run_worker)
                .is_ok()
            {
                spawned += 1;
            } else {
                break;
            }
        }
        if spawned == 0 {
            run_worker();
        }
    });
    results
        .into_iter()
        .filter_map(|m| m.into_inner().ok().flatten())
        .collect()
}

#[cfg(test)]
mod tests {
    use std::{
        io::Write,
        net::TcpListener,
        sync::mpsc::{RecvTimeoutError, TryRecvError},
        time::Instant,
    };

    use mina_node::{config::DEVNET_CONFIG, event_source::Event};

    use super::*;

    const SEED: &str =
        "/ip4/127.0.0.1/tcp/10003/p2p/12D3KooWJPpzTxxYaWThidUPkGqyrD1E1kjx48pbqdnUbpQZFczy";
    const BUILT_IN: &str =
        "/ip4/127.0.0.1/tcp/10004/p2p/12D3KooWG3xHqa1J4spNkkDk4yS3VmUiCA2pxM4xHyEeKccNcGfK";

    fn seed() -> P2pConnectionOutgoingInitOpts {
        SEED.parse().unwrap()
    }

    fn built_in() -> P2pConnectionOutgoingInitOpts {
        BUILT_IN.parse().unwrap()
    }

    /// The URL of a server that gives its first caller to this function.
    fn serve(answer: impl FnOnce(std::net::TcpStream) + Send + 'static) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/seeds.txt", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            answer(stream)
        });
        url
    }

    fn list(status: &'static str, body: impl Into<String>) -> String {
        let body = body.into();
        serve(move |mut stream| {
            let head = format!(
                "HTTP/1.1 {status}\r\ncontent-length: {}\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all((head + &body).as_bytes());
        })
    }

    /// A node whose genesis config names this list.
    fn node(url: &str) -> NodeBuilder {
        let daemon = serde_json::json!({ "peer_list_url": url });
        let daemon = serde_json::from_value(daemon).unwrap();
        NodeBuilder::new(None, daemon, DEVNET_CONFIG.clone())
    }

    fn dialled(mut node: NodeBuilder) -> Vec<P2pConnectionOutgoingInitOpts> {
        let own_id = P2pSecretKey::deterministic(1).public_key().peer_id();
        let (peers, unresolved) =
            node.peers_to_dial(&own_id, vec![built_in()], Duration::from_secs(2));
        assert_eq!(unresolved, []);
        peers
    }

    fn named(host: &str) -> P2pConnectionOutgoingInitOpts {
        let peer = SEED.replace("/ip4/127.0.0.1", &format!("/dns4/{host}"));
        peer.parse().unwrap()
    }

    #[test]
    fn a_node_given_no_peers_dials_the_listed_seeds() {
        let url = list("200 OK", format!("{SEED}\n\nnot a peer\n"));
        assert_eq!(dialled(node(&url)), [seed(), built_in()]);
        // Each once.
        let url = list("200 OK", format!("{BUILT_IN}\n{SEED}"));
        assert_eq!(dialled(node(&url)), [built_in(), seed()]);
        // On a thread where the blocking client can't run.
        let url = list("200 OK", SEED);
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let peers = runtime.block_on(async { dialled(node(&url)) });
        assert_eq!(peers, [seed(), built_in()]);
    }

    #[test]
    fn a_node_given_peers_or_a_list_downloads_nothing() {
        let untouched = |set: &dyn Fn(&mut NodeBuilder)| {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let mut node = node(&format!("http://{}/", listener.local_addr().unwrap()));
            set(&mut node);
            let peers = dialled(node);
            assert!(listener.accept().is_err());
            peers
        };
        let given = untouched(&|node| {
            node.initial_peers([seed()]);
        });
        assert_eq!(given, [seed()]);
        let as_seed = untouched(&|node| {
            node.p2p_seed_node();
        });
        assert_eq!(as_seed, []);
        let empty_list = untouched(&|node| {
            let empty = tempfile::NamedTempFile::new().unwrap();
            node.initial_peers_from_file(empty.path()).unwrap();
        });
        assert_eq!(empty_list, [built_in()]);
    }

    #[test]
    fn a_list_of_no_use_leaves_the_built_in_seeds() {
        let too_long = format!("{SEED}\n").repeat(1000);
        for url in [
            list("404 Not Found", SEED),
            list("200 OK", "<html></html>"),
            list("200 OK", ""),
            list("200 OK", too_long),
            serve(drop),
            "not a url".to_owned(),
        ] {
            assert_eq!(dialled(node(&url)), [built_in()], "{url}");
        }

        // The node itself is never dialled.
        let url = list("200 OK", SEED);
        let (peers, _) = node(&url).peers_to_dial(
            seed().peer_id(),
            vec![seed(), built_in()],
            Duration::from_secs(2),
        );
        assert_eq!(peers, [built_in()]);
    }

    #[test]
    fn a_peer_whose_name_does_not_resolve_is_kept_for_later() {
        let own_id = P2pSecretKey::deterministic(1).public_key().peer_id();
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{}\n{}", named("seed.invalid"), named("localhost")).unwrap();
        let mut node = node("not a url");
        node.initial_peers_from_file(file.path()).unwrap();
        let peers = node.peers_to_dial(&own_id, vec![built_in()], Duration::from_secs(2));
        assert_eq!(peers, (vec![seed()], vec![named("seed.invalid")]));
    }

    #[test]
    fn a_list_without_a_name_that_resolves_leaves_the_built_in_seeds_that_do() {
        let own_id = P2pSecretKey::deterministic(1).public_key().peer_id();
        let peers = |built_in| {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            writeln!(file, "{}", named("seed.invalid")).unwrap();
            let mut node = node("not a url");
            node.initial_peers_from_file(file.path()).unwrap();
            node.peers_to_dial(&own_id, vec![built_in], Duration::from_secs(2))
        };
        // The list may be out of date.
        let kept = vec![named("seed.invalid")];
        assert_eq!(peers(built_in()), (vec![built_in()], kept.clone()));
        // No name resolves, as without a network: the node waits for its list.
        assert_eq!(peers(named("other.invalid")), (vec![], kept));
    }

    #[test]
    fn a_list_of_the_node_itself_alone_dials_nobody() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{SEED}").unwrap();
        let mut node = node("not a url");
        node.initial_peers_from_file(file.path()).unwrap();
        let own_id = *seed().peer_id();
        let peers = node.peers_to_dial(&own_id, vec![built_in()], Duration::from_secs(2));
        assert_eq!(peers, (vec![], vec![]));
    }

    #[test]
    fn names_are_looked_up_until_they_resolve() {
        let (events, mut received) = mina_core::channels::mpsc::unbounded_channel();
        // No network at first, and then one name that never resolves.
        let mut rounds = 0;
        let (running, ended) = std::sync::mpsc::channel::<()>();
        let resolve = move |peers| {
            let _ = &running;
            rounds += 1;
            match rounds {
                ..=3 => (vec![], peers),
                _ => resolve_hosts(peers),
            }
        };
        let peers = vec![named("seed.invalid"), named("localhost")];
        resolve_later(peers, Duration::from_millis(1), resolve, events).unwrap();
        let Some(Event::P2p(P2pEvent::InitialPeerResolved(peer))) = received.blocking_recv() else {
            panic!("not a resolved peer");
        };
        assert_eq!(peer, seed());
        std::thread::sleep(Duration::from_millis(100));
        assert!(received.is_empty());
        assert_eq!(ended.try_recv(), Err(TryRecvError::Empty));

        // It ends with the node.
        drop(received);
        let end = ended.recv_timeout(Duration::from_secs(20));
        assert_eq!(end, Err(RecvTimeoutError::Disconnected));
    }

    #[test]
    fn a_secret_in_the_url_is_not_logged() {
        let with_secret = |url: String| url.replace("seeds.txt", "secret?key=secret");
        for url in [list("404 Not Found", ""), serve(drop)].map(with_secret) {
            assert!(url.contains("secret"));
            let error = download_peers(url.clone(), Duration::from_secs(2)).unwrap_err();
            let logged = format!("{} {error:?} {error:#}", url_origin(&url));
            assert!(!logged.contains("secret"), "{logged}");
        }
        assert_eq!(
            url_origin("https://user:secret@example.com/secret"),
            "https://example.com"
        );
    }

    #[test]
    fn a_slow_list_is_given_up_in_time() {
        let silent = serve(|stream| {
            std::thread::sleep(Duration::from_secs(20));
            drop(stream);
        });
        // Each byte comes well within the client's timeout.
        let trickle = serve(|mut stream| {
            let head = "HTTP/1.1 200 OK\r\ncontent-length: 1000\r\n\r\n";
            let _ = stream.write_all(head.as_bytes());
            while stream.write_all(b"\n").is_ok() {
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        for url in [silent, trickle] {
            let start = Instant::now();
            assert!(download_peers(url, Duration::from_millis(500)).is_err());
            assert!(start.elapsed() < Duration::from_secs(5));
        }
    }

    #[test]
    fn every_built_in_seed_is_a_peer_address() {
        for peer in [
            mina_core::network::mainnet::default_peers(),
            mina_core::network::devnet::default_peers(),
        ]
        .concat()
        {
            assert!(peer.parse::<P2pConnectionOutgoingInitOpts>().is_ok());
        }
    }
}
