//! Requires an isolated network namespace with loopback enabled.
//! Two producers share a key, so they build the same blocks. One sends first.
//! Uses real ledger workers, VRF evaluation and peer transfers, but dummy
//! SNARK proofs.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use mina_node::{
    block_producer::{BlockProducerCurrentState, BlockProducerEvent},
    event_source::Event,
    p2p::P2pTimeouts,
    stats::block_producer::{BlockProducerStats, BlockProductionStatus as Status},
    transition_frontier::genesis::{GenesisConfig, NonStakers},
    ActionKind, BlockProducerConfig,
};
use mina_node_testing::{
    cluster::{
        runner::{ClusterRunner, RunCfg, RunCfgAdvanceTime, RunDecision},
        Cluster, ClusterConfig, ClusterNodeId,
    },
    node::{RustNodeBlockProducerTestingConfig, RustNodeTestingConfig},
};
use mina_p2p_messages::v2;

const HEIGHTS: u32 = 10;

async fn wait_synced(runner: &mut ClusterRunner<'_>, node: ClusterNodeId) {
    let ready = |state: &mina_node::State| {
        state.transition_frontier.sync.is_synced() && state.transition_frontier.best_tip().is_some()
    };
    if ready(runner.node(node).unwrap().state()) {
        return;
    }
    runner
        .run(
            RunCfg::default()
                .timeout(Duration::from_secs(180))
                .action_handler(move |id, state, _, _| id == node && ready(state)),
        )
        .await
        .expect("local node must initialize its genesis frontier");
}

/// What a node's statistics say of its attempts.
#[derive(Debug, Default, PartialEq)]
struct Outcomes {
    sent: Vec<v2::StateHash>,
    /// Dropped for a block with their hash: before the proof, during it and
    /// after it.
    matching: [u64; 3],
    lost: u64,
}

fn outcomes(name: &str, stats: &BlockProducerStats) -> Outcomes {
    let mut outcomes = Outcomes::default();
    for attempt in stats.collect_attempts() {
        eprintln!(
            "{name} slot={} hash={:?} {:?}",
            attempt.won_slot.global_slot,
            attempt.block.as_ref().map(|b| b.hash.to_string()),
            attempt.status
        );
        let sent = match attempt.status {
            Status::Committed | Status::Canonical { .. } | Status::Orphaned { .. } => {
                outcomes.sent.push(attempt.block.unwrap().hash);
                true
            }
            Status::Discarded {
                matching_block_confirmations: Some(_),
                ..
            } => {
                let times = &attempt.times;
                let stage = if times.proof_create_end.is_some() {
                    2
                } else if times.proof_create_start.is_some() {
                    1
                } else {
                    0
                };
                outcomes.matching[stage] += 1;
                false
            }
            Status::Discarded { .. } => {
                outcomes.lost += 1;
                false
            }
            _ => continue,
        };
        assert_eq!(attempt.times.block_apply_start.is_some(), sent);
        assert_eq!(attempt.times.committed.is_some(), sent);
    }
    eprintln!(
        "{name} sent={} matching={:?} lost={} produced={} failed={}",
        outcomes.sent.len(),
        outcomes.matching,
        outcomes.lost,
        stats.blocks_produced,
        stats.blocks_failed
    );
    assert_eq!(stats.blocks_produced, outcomes.sent.len() as u64);
    assert_eq!(stats.blocks_failed, outcomes.lost);
    outcomes
}

#[tokio::test]
#[ignore = "isolated network, dedicated ports and local producer fixture"]
async fn a_second_producer_on_one_key_records_matching_blocks() {
    assert_eq!(
        std::env::var("MINA_TEST_ISOLATED_NETWORK").as_deref(),
        Ok("1")
    );
    let work_dir = temp_dir::TempDir::new().unwrap();
    mina_core::set_work_dir(work_dir.path().to_owned());
    mina_core::network::NetworkConfig::init("devnet").unwrap();
    rayon::ThreadPoolBuilder::new()
        .num_threads(8)
        .build_global()
        .unwrap();
    mina_node_native::tracing::initialize(mina_node_native::tracing::Level::INFO);
    let initial_time = redux::Timestamp::global_now();
    let mut constants = v2::PROTOCOL_CONSTANTS.clone();
    constants.k = 1.into();
    constants.genesis_state_timestamp =
        v2::BlockTimeTimeStableV1((u64::from(initial_time) / 1_000_000).into());
    let genesis = GenesisConfig::Counts {
        whales: 1,
        fish: 0,
        non_stakers: NonStakers::None,
        constants,
    };
    let config: ClusterConfig = serde_json::from_value(serde_json::json!({
        "port_range": [4310, 4319],
        "all_rust_to_rust_use_webrtc": false,
        "proof_kind": "Dummy"
    }))
    .unwrap();
    let mut cluster = Cluster::new(config);
    let mut runner = ClusterRunner::new(&mut cluster, |_| {});
    // The clock is ours but the sockets are real, so a long step can run past
    // a handshake that takes no time.
    let timeouts = P2pTimeouts {
        select: None,
        select_incoming_stream: None,
        pnet: None,
        ..P2pTimeouts::without_rpc()
    };
    let base = RustNodeTestingConfig {
        genesis: genesis.into(),
        initial_time,
        peer_discovery: false,
        max_peers: 3,
        libp2p_target_peers: Some(2),
        timeouts,
        ..RustNodeTestingConfig::devnet_default()
    };
    let seed = runner.add_rust_node(base.clone().with_libp2p_port(9430));
    wait_synced(&mut runner, seed).await;
    let (sec_key, _) = runner.block_producer_sec_keys(seed).remove(0);
    // The second node holds its finished blocks longer than the first.
    let [first, second] = [(9431, 1_000), (9432, 30_000)].map(|(port, delay)| {
        let mut config = BlockProducerConfig::new(sec_key.public_key().into());
        config.block_inject_delay_ms = delay;
        runner.add_rust_node(RustNodeTestingConfig {
            initial_peers: vec![seed.into()],
            libp2p_port: Some(port),
            block_producer: Some(RustNodeBlockProducerTestingConfig {
                config,
                sec_key: sec_key.clone(),
            }),
            ..base.clone()
        })
    });
    wait_synced(&mut runner, first).await;
    wait_synced(&mut runner, second).await;

    let mut connected = [first, second].map(|id| (id, false));
    runner
        .run(
            RunCfg::default()
                .timeout(Duration::from_secs(60))
                .advance_time(RunCfgAdvanceTime::Rand(1..=50))
                .action_handler(move |id, state, _, _| {
                    for (node, ready) in &mut connected {
                        *ready |= *node == id && !state.p2p.ready_peers().is_empty();
                    }
                    connected.iter().all(|(_, ready)| *ready)
                }),
        )
        .await
        .expect("both producers must connect to the seed");

    let start = runner
        .node(seed)
        .unwrap()
        .state()
        .transition_frontier
        .best_tip()
        .unwrap()
        .height();
    // The blocks each node really sent, whatever its statistics say.
    let injected = Arc::new(Mutex::new(Vec::new()));
    let record = injected.clone();
    runner
        .run(
            RunCfg::default()
                .timeout(Duration::from_secs(600))
                .advance_time(RunCfgAdvanceTime::Rand(200..=1_000))
                .event_handler(move |id, state, event| {
                    // In even slots the second node's proof outlasts the
                    // slot's block: it arrives once the attempt is gone.
                    let held = id == second
                        && matches!(
                            event,
                            Event::BlockProducerEvent(BlockProducerEvent::BlockProve(..))
                        )
                        && matches!(
                            state.block_producer.as_ref().map(|bp| &bp.current),
                            Some(BlockProducerCurrentState::BlockProvePending { won_slot, .. })
                                if won_slot.global_slot() % 2 == 0
                        );
                    if held {
                        RunDecision::Skip
                    } else {
                        RunDecision::ContinueExec
                    }
                })
                .action_handler(move |id, state, _, action| {
                    if action.action().kind() == ActionKind::BlockProducerBlockInjected {
                        let producer = state.block_producer.as_ref().unwrap();
                        let block = producer.current.injected_block().unwrap();
                        record.lock().unwrap().push((id, block.hash().clone()));
                    }
                    id == second
                        && state
                            .transition_frontier
                            .best_tip()
                            .is_some_and(|tip| tip.height() >= start + HEIGHTS)
                }),
        )
        .await
        .expect("the producers must extend the chain");
    drop(runner);

    let injected = injected.lock().unwrap().clone();
    let [first, second] = [("first", first), ("second", second)].map(|(name, id)| {
        let stats = cluster.node_mut(id).unwrap().stats().unwrap();
        let outcomes = outcomes(name, stats.block_producer());
        let injected: Vec<_> = injected
            .iter()
            .filter(|(node, _)| *node == id)
            .map(|(_, hash)| hash.clone())
            .collect();
        assert_eq!(outcomes.sent, injected, "{name}");
        outcomes
    });
    assert!(!first.sent.is_empty());
    assert_eq!(first.matching, [0, 0, 0]);
    let [_, during_proof, after_proof] = second.matching;
    assert!(during_proof > 0 && after_proof > 0);
}
