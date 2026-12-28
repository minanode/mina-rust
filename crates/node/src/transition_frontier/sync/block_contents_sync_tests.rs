//! A block that holds what no block may hold is refused wherever it comes
//! from, before its proof is verified.
use super::{
    best_tip_proof_sync_tests::{body_hash, hashed as numbered, Fork},
    nearest_peer_sync_tests::{add_peer, at_ms, initialized_node, near},
    webrtc_pipeline_sync_tests::{at, run},
    *,
};
use crate::{
    p2p::{
        callbacks::P2pCallbacksAction,
        channels::rpc::{P2pChannelsRpcAction, P2pRpcRequest, P2pRpcResponse},
    },
    snark::block_verify::SnarkBlockVerifyId,
    transition_frontier::{
        block_contents::{validate_block_contents, validate_root_contents},
        candidate::{
            TransitionFrontierCandidateAction, TransitionFrontierCandidateState,
            TransitionFrontierCandidateStatus,
        },
        genesis::TransitionFrontierGenesisState,
        sync::{PeerBlockFetchError, PeerRpcState},
    },
};
use ledger::staged_ledger::validate_block::block_body_hash;
use mina_core::block::prevalidate::BlockPrevalidationError as Error;
use mina_p2p_messages::v2::{
    self, MinaBaseAccountUpdateUpdateStableV1Timing as SetTiming,
    MinaBaseAccountUpdateUpdateTimingInfoStableV1 as Timing,
    MinaBaseUserCommandStableV2 as Command,
};

/// Mainnet blocks with zkApps, one of them with as many as fit.
fn zkapp_blocks() -> Vec<Block> {
    ["563900_zkapp", "590141_heavy"]
        .into_iter()
        .flat_map(|name| {
            let path = format!(
                "{}/../p2p-messages/tests/files/mesa/get_transition_chain_v2_{name}.bin",
                env!("CARGO_MANIFEST_DIR"),
            );
            let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"));
            let payload = ResponsePayload::<Option<List<Block>>>::binprot_read(&mut &bytes[..]);
            let blocks = payload.unwrap().0.unwrap().0.unwrap();
            blocks.into_iter().collect::<Vec<_>>()
        })
        .collect()
}

/// Makes the header that goes with the body, as the block's producer can.
pub(super) fn with_its_body_reference(mut block: Block) -> Block {
    let body_reference = block_body_hash(&block.body.staged_ledger_diff).unwrap();
    let state = &mut block.header.protocol_state.body.blockchain_state;
    state.body_reference = body_reference;
    block
}

/// Has the first zkApp set the timing of an account.
pub(super) fn set_timing(block: &mut Block) {
    let commands = &mut block.body.staged_ledger_diff.diff.0.commands;
    let update = commands
        .iter_mut()
        .find_map(|command| match &mut command.data {
            Command::ZkappCommand(zkapp) => zkapp.account_updates.iter_mut().next(),
            Command::SignedCommand(_) => None,
        })
        .expect("a zkApp with an account update");
    update.elt.account_update.body.update.timing = SetTiming::Set(Box::new(Timing {
        initial_minimum_balance: v2::CurrencyBalanceStableV1(v2::CurrencyAmountStableV1(
            1u64.into(),
        )),
        cliff_time: v2::MinaNumbersGlobalSlotSinceGenesisMStableV1::SinceGenesis(1u32.into()),
        cliff_amount: v2::CurrencyAmountStableV1(1u64.into()),
        vesting_period: v2::MinaNumbersGlobalSlotSpanStableV1::GlobalSlotSpan(1u32.into()),
        vesting_increment: v2::CurrencyAmountStableV1(1u64.into()),
    }));
}

/// Records that the coinbase was not applied.
pub(super) fn fail_coinbase(block: &mut Block) {
    let failed = v2::MinaBaseTransactionStatusStableV2::Failed(
        v2::MinaBaseTransactionStatusFailureCollectionStableV1(
            [
                [v2::MinaBaseTransactionStatusFailureStableV2::UpdateNotPermittedAccess]
                    .into_iter()
                    .collect(),
            ]
            .into_iter()
            .collect(),
        ),
    );
    let statuses = &mut block
        .body
        .staged_ledger_diff
        .diff
        .0
        .internal_command_statuses;
    *statuses.iter_mut().next().expect("a coinbase") = failed;
}

/// Leaves out the status of a coinbase or a fee transfer.
pub(super) fn drop_status(block: &mut Block) {
    let diff = &mut block.body.staged_ledger_diff.diff.0;
    let status = diff.internal_command_statuses.pop_back();
    status.expect("a coinbase");
}

/// Has the coinbase pay a prover more than there is.
pub(super) fn overpay_prover(block: &mut Block) {
    use v2::StagedLedgerDiffDiffPreDiffWithAtMostTwoCoinbaseStableV2Coinbase as Coinbase;

    let receiver_pk = block
        .header
        .protocol_state
        .body
        .consensus_state
        .block_creator
        .clone();
    block.body.staged_ledger_diff.diff.0.coinbase = Coinbase::One(Some(
        v2::StagedLedgerDiffDiffFtStableV1(v2::MinaBaseCoinbaseFeeTransferStableV1 {
            receiver_pk,
            fee: v2::CurrencyFeeStableV1(u64::MAX.into()),
        }),
    ));
}

fn with_timing(mut block: Block) -> Block {
    set_timing(&mut block);
    with_its_body_reference(block)
}

fn with_timestamp(mut block: Block, timestamp: u64) -> Block {
    let state = &mut block.header.protocol_state.body.blockchain_state;
    state.timestamp = v2::BlockTimeTimeStableV1(
        v2::UnsignedExtendedUInt64Int64ForVersionTagsStableV1(timestamp.into()),
    );
    block
}

fn hashed(block: Block) -> ArcBlockWithHash {
    BlockWithHash::try_new(block.into()).unwrap()
}

#[test]
fn blocks_of_the_chain_pass() {
    let blocks = zkapp_blocks();
    let zkapps = |block: &Block| {
        let commands = &block.body.staged_ledger_diff.diff.0.commands;
        let is_zkapp = |c: &&v2::StagedLedgerDiffDiffPreDiffWithAtMostTwoCoinbaseStableV2B| {
            matches!(c.data, Command::ZkappCommand(_))
        };
        commands.iter().filter(is_zkapp).count()
    };
    assert!(blocks.iter().map(zkapps).sum::<usize>() > 1);
    for block in &blocks {
        validate_block_contents(block).unwrap();
    }
}

#[test]
fn a_block_with_an_ill_formed_command_is_refused_for_good() {
    for block in zkapp_blocks() {
        let commands = &block.body.staged_ledger_diff.diff.0.commands;
        let Some(place) = commands
            .iter()
            .position(|c| matches!(c.data, Command::ZkappCommand(_)))
        else {
            continue;
        };
        let error = validate_block_contents(&with_timing(block)).unwrap_err();
        assert!(error.is_forever_invalid());
        let Error::IllFormedCommand { index, errors } = error else {
            panic!("{error:?}");
        };
        assert_eq!(
            (index, errors),
            (place, vec!["Timing updates are disabled".into()])
        );
    }
}

#[test]
fn a_block_with_a_coinbase_that_was_not_applied_is_refused_for_good() {
    for mut block in zkapp_blocks() {
        fail_coinbase(&mut block);
        // Not known to be what the header's producer made.
        let error = validate_block_contents(&block).unwrap_err();
        assert!(matches!(error, Error::InvalidBodyReference { .. }));
        let error = validate_block_contents(&with_its_body_reference(block)).unwrap_err();
        assert!(error.is_forever_invalid());
        assert!(matches!(error, Error::FailedInternalCommand { index: 0 }));
    }
}

/// The root of a chain is never applied, which finds these in other blocks.
#[test]
fn a_root_whose_transactions_cannot_be_listed_is_refused_for_good() {
    let blocks = zkapp_blocks().into_iter().chain([template_block()]);
    for block in blocks {
        validate_root_contents(&block).unwrap();
        for change in [drop_status, overpay_prover] {
            let mut block = block.clone();
            change(&mut block);
            let error = validate_root_contents(&block).unwrap_err();
            assert!(matches!(error, Error::InvalidBodyReference { .. }));
            let error = validate_root_contents(&with_its_body_reference(block)).unwrap_err();
            assert!(error.is_forever_invalid());
            assert!(matches!(error, Error::InvalidTransactions { .. }));
        }
        let error = validate_root_contents(&with_timestamp(block.clone(), 1 << 63)).unwrap_err();
        assert!(matches!(error, Error::TimestampOutOfRange { .. }));

        // OCaml refuses this one only when it applies the block.
        let mut failed = block;
        fail_coinbase(&mut failed);
        validate_root_contents(&with_its_body_reference(failed)).unwrap();
    }
}

/// A producer sets its own minimum fee.
#[test]
fn a_block_may_hold_a_command_that_pays_no_fee() {
    let mut block = template_block();
    for command in block.body.staged_ledger_diff.diff.0.commands.iter_mut() {
        match &mut command.data {
            Command::ZkappCommand(zkapp) => {
                zkapp.fee_payer.body.fee = v2::CurrencyFeeStableV1(0u64.into());
            }
            Command::SignedCommand(command) => {
                command.payload.common.fee = v2::CurrencyFeeStableV1(0u64.into());
            }
        }
    }
    validate_block_contents(&with_its_body_reference(block)).unwrap();
}

/// OCaml's `Block_time.to_time_opt` reads the milliseconds as a signed number.
#[test]
fn a_timestamp_that_ocaml_reads_as_negative_is_refused_for_good() {
    let block = template_block();
    validate_block_contents(&with_timestamp(block.clone(), (1 << 63) - 1)).unwrap();
    for timestamp in [1 << 63, u64::MAX] {
        let error = validate_block_contents(&with_timestamp(block.clone(), timestamp)).unwrap_err();
        assert!(error.is_forever_invalid());
        assert!(matches!(error, Error::TimestampOutOfRange { timestamp: t } if t == timestamp));
    }
}

/// The hash of a block covers its header alone. A peer that sends an honest
/// header with a bad body must not have the honest block refused.
#[test]
fn a_body_that_is_not_the_headers_is_reported_first() {
    let honest = template_block();
    let mut changed = honest.clone();
    set_timing(&mut changed);
    assert_eq!(
        hashed(changed.clone()).hash(),
        hashed(honest.clone()).hash()
    );
    let error = validate_block_contents(&changed).unwrap_err();
    assert!(matches!(error, Error::InvalidBodyReference { .. }));
    assert!(!error.is_forever_invalid());
}

/// Blocks from gossip, and the best tips of peers. This runs before the proof
/// is handed to the verifier.
#[test]
fn a_received_block_fails_prevalidation() {
    let (mut state, _) = initialized_node();
    let block = template_block();
    let genesis = BlockWithHash {
        hash: block.header.protocol_state.body.genesis_state_hash.clone(),
        block: Arc::new(block.clone()),
    };
    state.transition_frontier.genesis = TransitionFrontierGenesisState::ProveSuccess {
        time: Timestamp::ZERO,
        genesis,
    };
    let check = |block: Block| state.prevalidate_block(&hashed(block), true);
    check(block.clone()).unwrap();
    assert!(matches!(
        check(with_timing(block.clone())),
        Err(Error::IllFormedCommand { .. })
    ));
    assert!(matches!(
        check(with_timestamp(block, u64::MAX)),
        Err(Error::TimestampOutOfRange { .. })
    ));
}

/// Blocks fetched one by one to catch up.
#[test]
fn a_fetched_block_is_refused() {
    let is_refused = |block: Block| {
        let block = hashed(block);
        let (mut state, root) = initialized_node();
        let peer = near();
        add_peer(&mut state, peer, false, &root, None);
        let channels = &state.p2p.get_ready_peer(&peer).unwrap().channels;
        let id = channels.next_local_rpc_id();
        let request = P2pChannelsRpcAction::RequestSend {
            peer_id: peer,
            id,
            request: Box::new(P2pRpcRequest::Block(block.hash().clone())),
            on_init: None,
        };
        run(&mut state, request, at_ms(0));
        let response = P2pChannelsRpcAction::ResponseReceived {
            peer_id: peer,
            id,
            response: Some(Box::new(P2pRpcResponse::Block(block.block.clone()))),
        };
        let ran = run(&mut state, response, at_ms(5));
        ran.iter()
            .any(|action| action.contains("SyncAnswerRejected"))
    };
    let block = template_block();
    assert!(!is_refused(block.clone()));
    assert!(is_refused(with_timing(block.clone())));
    assert!(is_refused(with_timestamp(block.clone(), u64::MAX)));
    // The hash asked for doesn't cover the versions.
    let mut other_version = block;
    other_version.header.current_protocol_version.network = 100.into();
    assert!(is_refused(other_version));
}

/// A peer answers the request for the block between the root and the tip.
fn fetch_middle(fork: &mut Fork, block: &ArcBlockWithHash) {
    run(
        &mut fork.state,
        P2pCallbacksAction::P2pChannelsRpcResponseReceived {
            peer_id: fork.peer,
            id: 0,
            response: Some(Box::new(P2pRpcResponse::Block(block.block.clone()))),
        },
        at(2),
    );
}

/// The sync to a chain with this block between its root and its tip.
fn syncing(change: impl FnOnce(Block) -> Block) -> Fork {
    let mut fork = Fork::with(|root| root, change);
    let root = fork.chain[0].clone();
    let hashes = vec![body_hash(&fork.middle), body_hash(&fork.candidate)];
    fork.send_proof(&root, hashes);
    let sync = &fork.state.transition_frontier.sync;
    assert!(matches!(
        sync,
        TransitionFrontierSyncState::BlocksPending { .. }
    ));
    fork
}

/// No peer has a valid block of this hash. Asking each in turn would keep the
/// node on the chain for as long as it's the best.
#[test]
fn the_sync_to_a_chain_with_an_invalid_block_is_given_up() {
    let fail = |mut block| {
        fail_coinbase(&mut block);
        with_its_body_reference(block)
    };
    for change in [with_timing, fail, |block| with_timestamp(block, u64::MAX)] {
        let mut fork = syncing(change);
        let (middle, tip) = (fork.middle.clone(), fork.candidate.clone());
        fetch_middle(&mut fork, &middle);

        let frontier = &fork.state.transition_frontier;
        assert!(frontier.sync.is_synced());
        assert!(frontier.blacklist.contains_key(middle.hash()));
        assert_eq!(frontier.best_tip().unwrap().hash(), fork.chain[2].hash());
        assert!(frontier.candidates.best_verified_block().is_none());
        // Nor is the tip taken for a sync target when it is sent again.
        assert!(frontier.candidates.contains(tip.hash()));
    }
}

/// After a ledger recovery the node has no frontier, and starts over with the
/// next best candidate.
#[test]
fn a_node_without_a_frontier_starts_over_after_an_invalid_block() {
    let mut fork = syncing(with_timing);
    fork.state.transition_frontier.best_chain.clear();
    let middle = fork.middle.clone();
    fetch_middle(&mut fork, &middle);
    let frontier = &mut fork.state.transition_frontier;
    assert!(matches!(frontier.sync, TransitionFrontierSyncState::Idle));

    let root = fork.chain[0].clone();
    let parent = numbered(501, Some(&root), 1);
    let valid = numbered(502, Some(&parent), 2);
    let valid_candidate = TransitionFrontierCandidateState {
        chain_proof: Some((vec![parent.hash().clone()], root)),
        ..verified(&valid)
    };
    set_candidates(&mut fork.state, vec![valid_candidate]);
    // The refusal is kept.
    let candidates = &fork.state.transition_frontier.candidates;
    assert!(candidates.contains(middle.hash()));
    run(
        &mut fork.state,
        TransitionFrontierCandidateAction::TransitionFrontierSyncTargetUpdate,
        at(3),
    );
    let sync = &fork.state.transition_frontier.sync;
    assert_eq!(sync.best_tip().unwrap().hash(), valid.hash());
}

/// Another peer may have the block intact.
#[test]
fn the_sync_goes_on_after_a_changed_copy_of_a_block() {
    let changes: [fn(&mut Block); 4] = [
        set_timing,
        fail_coinbase,
        |block| block.header.delta_block_chain_proof.0 = StateHash::from_fp(Fp::from(1)),
        |block| block.header.current_protocol_version.network = 100.into(),
    ];
    for change in changes {
        let mut fork = syncing(|block| block);
        let (peer, honest) = (fork.peer, fork.middle.clone());
        let ask = |fork: &mut Fork| {
            let sync = &mut fork.state.transition_frontier.sync;
            let block = sync.block_state_mut(honest.hash()).unwrap();
            let attempts = block.fetch_pending_attempts_mut().unwrap();
            let pending = PeerRpcState::Pending {
                time: at(1),
                rpc_id: 0,
            };
            attempts.insert(peer, pending);
        };
        ask(&mut fork);
        let mut copy = (*honest.block).clone();
        change(&mut copy);
        let copy = hashed(copy);
        assert_eq!(copy.hash(), honest.hash());
        fetch_middle(&mut fork, &copy);

        let frontier = &mut fork.state.transition_frontier;
        assert!(frontier.blacklist.is_empty());
        let best = frontier.candidates.best_verified_block().unwrap();
        assert_eq!(best.hash(), fork.candidate.hash());
        let block = frontier.sync.block_state_mut(honest.hash()).unwrap();
        let attempt = &block.fetch_pending_attempts_mut().unwrap()[&peer];
        assert!(matches!(
            attempt,
            PeerRpcState::Error {
                error: PeerBlockFetchError::Invalid(_),
                ..
            }
        ));

        ask(&mut fork);
        fetch_middle(&mut fork, &honest);
        let sync = &fork.state.transition_frontier.sync;
        let block = sync.block_state(honest.hash()).unwrap();
        assert!(block.fetch_pending_fetched_block().is_some());
    }
}

fn verified(block: &ArcBlockWithHash) -> TransitionFrontierCandidateState {
    TransitionFrontierCandidateState {
        block: block.clone(),
        status: TransitionFrontierCandidateStatus::SnarkVerifySuccess { time: at(0) },
        chain_proof: None,
        chain_proof_asked: Default::default(),
    }
}

/// Inserts the candidates one by one, as they arrive.
fn set_candidates(state: &mut crate::State, candidates: Vec<TransitionFrontierCandidateState>) {
    let mut json = serde_json::to_value(&state.transition_frontier.candidates).unwrap();
    json["ordered"] = serde_json::to_value(candidates).unwrap();
    state.transition_frontier.candidates = serde_json::from_str(&json.to_string()).unwrap();
}

fn synced_with(candidates: Vec<TransitionFrontierCandidateState>) -> crate::State {
    let (mut state, _) = initialized_node();
    state.transition_frontier.sync = TransitionFrontierSyncState::Synced { time: at(0) };
    set_candidates(&mut state, candidates);
    state
}

fn best(state: &crate::State) -> Option<StateHash> {
    let candidates = &state.transition_frontier.candidates;
    candidates.best_verified_block().map(|b| b.hash().clone())
}

/// Candidates on a chain that failed to sync, and one on another chain that is
/// worse than they are. `k` is 2 in these blocks.
#[test]
fn a_refused_chain_does_not_hide_the_best_valid_one() {
    let root = numbered(100, None, 0);
    let valid = numbered(200, Some(&root), 1);
    let failed = numbered(301, Some(&root), 1);
    let child = numbered(302, Some(&failed), 2);
    let grandchild = numbered(303, Some(&child), 3);
    // Its root is the block after the one that failed.
    let later = numbered(304, Some(&grandchild), 4);
    let elsewhere = numbered(400, None, 3);

    // Known by their parents, in turn.
    let mut state = synced_with([&valid, &child, &grandchild].map(verified).into());
    assert_eq!(best(&state).as_ref(), Some(grandchild.hash()));
    state.transition_frontier.candidates.refuse_chain(&failed);
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    // The node may bootstrap to a chain whose root is past the failed block.
    let known = [&valid, &child, &grandchild, &later].map(verified);
    let mut state = synced_with(known.to_vec());
    state.transition_frontier.candidates.refuse_chain(&failed);
    assert_eq!(best(&state).as_ref(), Some(later.hash()));
    // But not to one whose root is the block that failed.
    let mut state = synced_with(known.to_vec());
    state.transition_frontier.candidates.refuse_chain(&child);
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    // Known once a peer sends the chain.
    let mut state = synced_with([&valid, &elsewhere].map(verified).into());
    state.transition_frontier.candidates.refuse_chain(&failed);
    assert_eq!(best(&state).as_ref(), Some(elsewhere.hash()));
    let action = TransitionFrontierCandidateAction::BlockChainProofUpdate {
        hash: elsewhere.hash().clone(),
        chain_proof: (vec![failed.hash().clone()], root.clone()),
    };
    run(&mut state, action, at(1));
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    // Known when a new block's proof is verified.
    let mut state = synced_with(vec![verified(&valid)]);
    state.transition_frontier.candidates.refuse_chain(&failed);
    let pending = TransitionFrontierCandidateState {
        status: TransitionFrontierCandidateStatus::SnarkVerifyPending {
            time: at(0),
            req_id: SnarkBlockVerifyId::new_unchecked(0, 0),
        },
        ..verified(&child)
    };
    set_candidates(&mut state, vec![verified(&valid), pending]);
    let action = TransitionFrontierCandidateAction::BlockSnarkVerifySuccess {
        hash: child.hash().clone(),
        req_id: SnarkBlockVerifyId::new_unchecked(0, 0),
    };
    run(&mut state, action, at(1));
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));
}

/// The node has the tip's chain, and a candidate in that chain whose parent it
/// never received. No peer sends the chain of a block that isn't its best tip.
#[test]
fn a_refused_chain_is_refused_block_by_block() {
    let root = numbered(100, None, 0);
    let valid = numbered(200, Some(&root), 1);
    let failed = numbered(301, Some(&root), 1);
    let missing = numbered(302, Some(&failed), 1);
    let inner = numbered(303, Some(&missing), 2);
    let tip = numbered(304, Some(&inner), 3);
    let hashes = [&failed, &missing, &inner].map(|b| b.hash().clone());

    let with_proof = TransitionFrontierCandidateState {
        chain_proof: Some((hashes.to_vec(), root.clone())),
        ..verified(&tip)
    };
    let mut state = synced_with(vec![verified(&valid), verified(&inner), with_proof]);
    state.transition_frontier.candidates.refuse_chain(&failed);
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    // The same if the block that breaks a rule is the root.
    let mut state = synced_with([&valid, &inner, &tip].map(verified).into());
    let action = TransitionFrontierCandidateAction::BlockChainRootInvalid {
        hash: tip.hash().clone(),
        chain_proof: (hashes[1..].to_vec(), failed.clone()),
    };
    run(&mut state, action.clone(), at(1));
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    // Unless the tip's own proof isn't verified: anyone can make up a chain.
    let unverified = TransitionFrontierCandidateState {
        status: TransitionFrontierCandidateStatus::Prevalidated,
        ..verified(&tip)
    };
    let state = synced_with(vec![verified(&valid), verified(&inner), unverified]);
    assert!(!redux::EnablingCondition::is_enabled(
        &action,
        &state,
        at(1)
    ));
}

/// Anyone can make up a tip on a refused block, and the blocks between. They
/// would be kept for as long as the refused block, however many there are.
#[test]
fn made_up_blocks_on_a_refused_one_are_not_kept() {
    let root = numbered(100, None, 0);
    let valid = numbered(200, Some(&root), 1);
    let failed = numbered(301, Some(&root), 1);
    let between = numbered(302, Some(&failed), 2);
    let tip = numbered(303, Some(&between), 3);
    let child = numbered(304, Some(&failed), 2);
    let unverified = |block| TransitionFrontierCandidateState {
        status: TransitionFrontierCandidateStatus::Prevalidated,
        ..verified(block)
    };
    let candidates = vec![verified(&valid), unverified(&tip), unverified(&child)];
    let mut state = synced_with(candidates);
    state.transition_frontier.candidates.refuse_chain(&failed);
    let action = TransitionFrontierCandidateAction::BlockChainProofUpdate {
        hash: tip.hash().clone(),
        chain_proof: (vec![between.hash().clone()], failed.clone()),
    };
    run(&mut state, action, at(1));

    let candidates = serde_json::to_value(&state.transition_frontier.candidates).unwrap();
    let refused = candidates["refused"].as_object().unwrap();
    assert_eq!(refused.len(), 1);
}

/// A tip on two refused blocks is refused for as long as the later of them.
#[test]
fn a_tip_is_refused_for_as_long_as_the_last_block_it_builds_on() {
    let root = numbered(100, None, 0);
    let valid = numbered(200, Some(&root), 1);
    let first = numbered(301, Some(&root), 1);
    let second = numbered(302, Some(&first), 2);
    let tip = numbered(303, Some(&second), 3);
    let mut state = synced_with(vec![verified(&valid)]);
    for failed in [&first, &second] {
        state.transition_frontier.candidates.refuse_chain(failed);
    }
    set_candidates(&mut state, [&valid, &tip].map(verified).into());
    let action = TransitionFrontierCandidateAction::BlockChainProofUpdate {
        hash: tip.hash().clone(),
        chain_proof: ([&first, &second].map(|b| b.hash().clone()).into(), root),
    };
    run(&mut state, action, at(1));
    assert_eq!(best(&state).as_ref(), Some(valid.hash()));

    let best_tip = numbered(500, None, 4);
    let action = TransitionFrontierCandidateAction::Prune { best_tip };
    run(&mut state, action, at(2));
    let candidates = &state.transition_frontier.candidates;
    assert!(!candidates.contains(first.hash()));
    assert!(candidates.contains(second.hash()));
    assert!(candidates.contains(tip.hash()));
}

/// While a chain is being committed, two better ones can be verified. If the
/// best of them is refused, the other is next.
#[test]
fn the_second_best_candidate_is_kept_until_it_is_our_best_tip() {
    let root = numbered(100, None, 0);
    let worse = numbered(150, None, 0);
    let tip = numbered(200, Some(&root), 1);
    let second = numbered(300, Some(&tip), 2);
    let failed = numbered(401, Some(&tip), 2);
    let first = numbered(402, Some(&failed), 3);

    let candidates = [&worse, &tip, &second, &first].map(verified);
    let mut state = synced_with(candidates.into());
    let prune = |state: &mut crate::State, best_tip: &ArcBlockWithHash| {
        let best_tip = best_tip.clone();
        let action = TransitionFrontierCandidateAction::Prune { best_tip };
        run(state, action, at(1));
    };
    prune(&mut state, &tip);
    let candidates = &state.transition_frontier.candidates;
    assert!(!candidates.contains(worse.hash()));
    assert_eq!(best(&state).as_ref(), Some(first.hash()));
    state.transition_frontier.candidates.refuse_chain(&failed);
    assert_eq!(best(&state).as_ref(), Some(second.hash()));

    // The failed block matters until our best tip is more than k blocks on.
    let is_refused = |state: &crate::State| {
        let candidates = &state.transition_frontier.candidates;
        candidates.contains(failed.hash())
    };
    for (height, want) in [(2, true), (4, true), (5, false)] {
        let best_tip = numbered(500, None, height);
        prune(&mut state, &best_tip);
        assert_eq!(is_refused(&state), want, "{height}");
    }
}

/// Consensus prefers the taller of two blocks with the same checkpoint, and the
/// denser of two without. So three blocks can each be better than another.
#[test]
fn a_candidate_is_found_whatever_the_order() {
    let with = |id: u64, height: u32, density: u32, checkpoint: u64| {
        let mut block = (*numbered(id, None, height).block).clone();
        let consensus = &mut block.header.protocol_state.body.consensus_state;
        consensus.min_window_density = density.into();
        consensus.staking_epoch_data.lock_checkpoint = StateHash::from_fp(Fp::from(checkpoint));
        hashed(block)
    };
    let a = with(1, 1, 20, 7);
    let b = with(2, 1, 30, 8);
    let c = with(3, 2, 10, 8);
    let is_better = |than: &ArcBlockWithHash, block: &ArcBlockWithHash| {
        let (old, new) = (than.consensus_state(), block.consensus_state());
        mina_core::consensus::consensus_take(old, new, than.hash(), block.hash())
    };
    assert!(is_better(&a, &b) && is_better(&b, &c) && is_better(&c, &a));

    for order in [[&b, &c, &a], [&a, &b, &c], [&c, &a, &b]] {
        for failed in order {
            let mut state = synced_with(order.map(verified).into());
            state.transition_frontier.candidates.refuse_chain(failed);
            let candidates = &state.transition_frontier.candidates;
            assert_eq!(candidates.memory_debug_len(), 2);
            let left = candidates.best_verified_block().unwrap();
            assert_ne!(left.hash(), failed.hash());
        }
        // Nor does an update leave a second copy.
        let mut state = synced_with(order.map(verified).into());
        for block in order {
            let action = TransitionFrontierCandidateAction::BlockChainProofUpdate {
                hash: block.hash().clone(),
                chain_proof: (vec![], a.clone()),
            };
            run(&mut state, action, at(1));
        }
        assert_eq!(state.transition_frontier.candidates.memory_debug_len(), 3);
    }
}
