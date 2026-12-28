use super::*;

fn linear(zk: bool) {
    let mut h = Harness::new();
    let cmds = independent(zk);
    h.add(&cmds, false);
    // As in OCaml, signed payments can invalidate queued zkApps by nonce.
    let payments = independent(false);
    h.commit(&payments[..1]);
    h.assert_txs(&cmds[1..]);
    h.commit(&payments[1..3]);
    h.assert_txs(&cmds[3..]);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2395-L2412>
#[test]
fn transactions_are_removed_in_linear_case_user_cmds() {
    linear(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2414-L2418>
#[test]
fn transactions_are_removed_in_linear_case_zkapps() {
    linear(true);
}

fn fork_changes(zk: bool) {
    let mut h = Harness::new();
    let cmds = independent(zk);
    let initial = h.accounts.clone();
    h.add(&[cmds[..1].to_vec(), cmds[2..].to_vec()].concat(), false);
    apply_to_accounts(&mut h.accounts, &cmds[..1]);
    h.diff(&cmds[..1], &cmds[1..2]);
    h.assert_txs(&cmds[1..]);
    // Also exercise multiple same-sender commands, which must backtrack in
    // reverse order. Independent commands alone cannot detect E1.
    h = Harness::new();
    let seq: Vec<_> = (0..4)
        .map(|n| {
            if zk {
                zkapp(0, 15, n, FEE, false, false)
            } else {
                payment(0, n, MINA, FEE)
            }
        })
        .collect();
    h.add(&seq, true);
    h.commit(&seq[..3]);
    h.accounts = initial;
    h.diff(&[], &seq[..3]);
    h.assert_txs(&seq);
    h.assert_rebroadcastable(&seq);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2420-L2433>
#[test]
fn transactions_are_removed_and_added_back_in_fork_changes_user_cmds() {
    fork_changes(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2435-L2440>
#[test]
fn transactions_are_removed_and_added_back_in_fork_changes_zkapps() {
    fork_changes(true);
}

/// Backtracking evicts local nonces 2, 1, 0 while higher-fee remote commands
/// occupy all slots. Once those commands commit, OCaml retries locals 0, 1, 2.
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L636-L639>
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L733-L796>
#[test]
fn locally_evicted_backtrack_retries_follow_ocaml_nonce_order() {
    let mut h = Harness::new();
    h.pool.config.pool_max_size = 3;
    let initial = h.accounts.clone();
    let local: Vec<_> = (0..3).map(|n| payment(0, n, MINA, FEE)).collect();
    h.add(&local, true);
    h.commit(&local);
    h.assert_txs(&[]);
    h.assert_rebroadcastable(&[]);

    let remote: Vec<_> = (1..4).map(|i| payment(i, 0, MINA, 2 * FEE)).collect();
    h.add(&remote, false);
    h.assert_txs(&remote);

    // Restore the common ancestor, then model the winning chain's ledger.
    h.accounts = initial;
    apply_to_accounts(&mut h.accounts, &remote);
    h.diff(&remote, &local);

    assert_eq!(h.pool.list_includable_transactions(10), local);
    h.assert_txs(&local);
    h.assert_rebroadcastable(&local);
}

fn invalid(zk: bool) {
    let mut h = Harness::new();
    let cmds = independent(zk);
    h.commit(&cmds[..2]);
    let (accepted, rejected) = h.submit(&cmds, false);
    assert_eq!(hashes(&accepted), hashes(&cmds[2..]));
    assert_eq!(rejected.len(), 2);
    assert!(rejected
        .iter()
        .all(|(_, e)| matches!(e, diff::Error::InvalidNonce)));
    h.assert_txs(&cmds[2..]);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2442-L2454>
#[test]
fn invalid_transactions_are_not_accepted_user_cmds() {
    invalid(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2456-L2461>
#[test]
fn invalid_transactions_are_not_accepted_zkapps() {
    invalid(true);
}

fn now_invalid(zk: bool) {
    let mut h = Harness::new();
    let cmd = if zk {
        zkapp(0, 15, 0, FEE, false, false)
    } else {
        payment(0, 0, 99_999_999_999, FEE)
    };
    h.add(&[cmd], true);
    // Same fee payer/nonce, different winning command.
    let winning = payment(0, 0, 999_000_000_000, FEE);
    apply_to_accounts(&mut h.accounts, std::slice::from_ref(&winning));
    h.diff(&[winning], &[]);
    h.assert_txs(&[]);
    h.assert_rebroadcastable(&[]);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2470-L2491>
#[test]
fn now_invalid_transactions_removed_on_fork_changes_user_cmds() {
    now_invalid(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2493-L2501>
#[test]
fn now_invalid_transactions_removed_on_fork_changes_zkapps() {
    now_invalid(true);
}

fn expired_not_accepted(zk: bool) {
    let mut h = Harness::new();
    let cmds = independent(zk);
    h.slot = 11;
    let valid = payment_until(1, 1, MINA, FEE, 20);
    let expired = payment_until(0, 1, MINA, FEE, 10);
    let dependent = payment(0, 2, MINA, FEE);
    let mut valid_cmds = cmds;
    valid_cmds.push(valid);
    let all = [valid_cmds.clone(), vec![expired, dependent]].concat();
    let (accepted, rejected) = h.submit(&all, false);
    assert_eq!(hashes(&accepted), hashes(&valid_cmds));
    assert!(matches!(rejected[0].1, diff::Error::Expired));
    assert!(matches!(rejected[1].1, diff::Error::InvalidNonce));
    h.assert_txs(&valid_cmds);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2503-L2539>
#[test]
fn expired_transactions_are_not_accepted_user_cmds() {
    expired_not_accepted(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2541-L2545>
#[test]
fn expired_transactions_are_not_accepted_zkapps() {
    expired_not_accepted(true);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2547-L2623>
#[test]
fn expired_transactions_removed_on_best_tip_changes_user_commands() {
    let mut h = Harness::new();
    let few = independent(false)[..3].to_vec();
    let first = payment_until(0, 1, 10 * MINA, FEE, 3);
    let second = payment_until(0, 2, 10 * MINA, FEE, 7);
    h.add(
        &[few.clone(), vec![first.clone(), second.clone()]].concat(),
        false,
    );
    let initial = h.accounts.clone();
    h.commit(&[few[0].clone(), first.clone()]);
    h.assert_txs(&[few[1..].to_vec(), vec![second.clone()]].concat());
    let expired = payment_until(9, 0, MINA, FEE, 0);
    let unexpired = payment_until(8, 0, MINA, FEE, 7);
    h.slot = 3;
    h.accounts = initial;
    apply_to_accounts(&mut h.accounts, &few[..1]);
    h.diff(
        &few[..1],
        &[few[0].clone(), first.clone(), expired, unexpired.clone()],
    );
    h.assert_txs(&[few[1..].to_vec(), vec![first, second, unexpired]].concat());
    h.slot = 8;
    h.diff(&[], &[]);
    h.assert_txs(&few[1..]);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2625-L2669>
#[test]
fn expired_transactions_removed_on_best_tip_changes_zkapps() {
    let mut h = Harness::new();
    let few = independent(false)[..3].to_vec();
    let expiring = |sender, until| {
        alter_zkapp(&zkapp(sender, 15, 1, FEE, false, false), sender, |c| {
            c.fee_payer.body.valid_until = Some(Slot::from_u32(until));
            c.account_updates = c.account_updates.map_to(|u| {
                let mut u = u.clone();
                u.body.preconditions.valid_while = zk::Numeric::Check(zk::ClosedInterval {
                    lower: Slot::zero(),
                    upper: Slot::from_u32(until),
                });
                u
            });
        })
    };
    let a = expiring(0, 3);
    let b = expiring(2, 7);
    h.add(&[few.clone(), vec![a, b.clone()]].concat(), false);
    h.slot = 4;
    h.diff(&[], &[]);
    h.assert_txs(&[few.clone(), vec![b]].concat());
    h.slot = 9;
    h.diff(&[], &[]);
    h.assert_txs(&few);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2671-L2693>
#[test]
fn now_invalid_transactions_removed_when_frontier_recreated() {
    let mut h = Harness::new();
    let cmds = independent(false);
    h.add(&cmds, true);
    h.accounts.get_mut(&id(0)).unwrap().nonce = Nonce::from_u32(5);
    h.accounts.get_mut(&id(1)).unwrap().balance = Balance::zero();
    let a = h.accounts.get_mut(&id(2)).unwrap();
    a.balance = Balance::zero();
    a.nonce = Nonce::from_u32(1);
    let dropped = h.pool.on_new_best_tip(Slot::zero(), &h.accounts).unwrap();
    assert_eq!(hashes(&dropped), hashes(&cmds[..3]));
    h.assert_txs(&cmds[3..]);
    h.assert_rebroadcastable(&cmds[3..]);
}

fn with_vk(sender: usize, nonce: u32) -> ValidCommandWithHash {
    alter_zkapp(&zkapp(sender, 15, nonce, FEE, false, false), sender, |c| {
        c.account_updates = c.account_updates.map_to(|u| {
            let mut u = u.clone();
            if u.body.public_key == KEYS[sender].public.into_compressed() {
                u.body.update.verification_key = zk::SetOrKeep::Set(VerificationKeyWire::dummy());
            }
            u
        });
    })
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2695-L2728>
#[test]
fn vk_refcounts_decremented_when_frontier_recreated() {
    let mut h = Harness::new();
    let cmds: Vec<_> = (0..7).map(|i| with_vk(i, 0)).collect();
    h.add(&cmds, false);
    assert_eq!(h.pool.verification_key_table.verification_keys.len(), 1);
    // Dropping one reference must preserve the other six account mappings.
    h.accounts.get_mut(&id(0)).unwrap().nonce = Nonce::from_u32(5);
    h.pool.on_new_best_tip(Slot::zero(), &h.accounts).unwrap();
    let table = &h.pool.verification_key_table;
    let vk_hash = VerificationKeyWire::dummy().hash();
    assert_eq!(table.verification_keys[&vk_hash].0, 6);
    assert_eq!(table.vk_to_account_ids[&vk_hash].len(), 6);
    assert_eq!(table.account_id_to_vks.len(), 6);
    h.assert_txs(&cmds[1..]);
    for i in 1..7 {
        h.accounts.get_mut(&id(i)).unwrap().nonce = Nonce::from_u32(5);
    }
    h.pool.on_new_best_tip(Slot::zero(), &h.accounts).unwrap();
    h.assert_txs(&[]);
    assert!(h.pool.verification_key_table.verification_keys.is_empty());
    assert!(h.pool.verification_key_table.account_id_to_vks.is_empty());
    assert!(h.pool.verification_key_table.vk_to_account_ids.is_empty());
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2730-L2812>
#[test]
fn transaction_replacement_works() {
    let mut h = Harness::new();
    let cmds: Vec<_> = (0..4)
        .flat_map(|i| {
            [20, 12, 500]
                .into_iter()
                .enumerate()
                .map(move |(n, amount)| payment(i, n as u32, amount * MINA, FEE))
        })
        .collect();
    h.add(&cmds, false);
    let replacements = [
        payment(0, 0, 440 * MINA, FEE + 1),
        payment(1, 0, 788 * MINA, FEE),
        payment(2, 1, 721 * MINA, FEE + 1),
        payment(3, 1, 927 * MINA, BALANCE - 927 * MINA),
    ];
    let (accepted, rejected) = h.submit(&replacements, false);
    assert_eq!(
        hashes(&accepted),
        hashes([&replacements[0], &replacements[2]])
    );
    assert_eq!(rejected.len(), 2);
    assert!(matches!(rejected[0].1, diff::Error::InsufficientReplaceFee));
    assert!(matches!(rejected[1].1, diff::Error::InsufficientFunds));
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2814-L2837>
#[test]
fn drops_queued_transactions_when_committed_one_leaves_insufficient_funds() {
    let mut h = Harness::new();
    let cmds: Vec<_> = [20, 77, 891]
        .into_iter()
        .enumerate()
        .map(|(n, a)| payment(0, n as u32, a * MINA, FEE))
        .collect();
    h.add(&cmds, true);
    let a = h.accounts.get_mut(&id(0)).unwrap();
    a.balance = Balance::from_u64(970 * MINA);
    a.nonce = Nonce::from_u32(1);
    h.diff(&[payment(0, 0, 25 * MINA, FEE)], &[]);
    h.assert_txs(&cmds[1..2]);
    h.assert_rebroadcastable(&cmds[1..2]);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2839-L2873>
#[test]
fn max_size_is_maintained() {
    for seed in 0..64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut h = Harness::new();
        let mut next = [0; 7];
        let cmds: Vec<_> = (0..50)
            .map(|_| {
                let i = rng.gen_range(0..7);
                let n = next[i];
                next[i] += 1;
                payment(i, n, MINA, FEE + rng.gen_range(0..1_000_000))
            })
            .collect();
        h.add(&cmds[..25], false);
        assert_eq!(h.pool.size(), 25);
        h.submit(&cmds[25..], false);
        assert!(h.pool.size() <= 25);
    }
}

fn rebroadcastable(zk: bool) {
    let mut h = Harness::new();
    let cmds = independent(zk);
    let initial = h.accounts.clone();
    h.assert_rebroadcastable(&[]);
    h.add(&cmds[..2], true);
    h.add(&cmds[2..5], false);
    h.assert_rebroadcastable(&cmds[..2]);
    h.add(&cmds[5..], true);
    h.commit(&cmds[..1]);
    let checkpoint = h.accounts.clone();
    h.commit(&cmds[1..5]);
    h.assert_txs(&cmds[5..]);
    h.assert_rebroadcastable(&cmds[5..]);
    h.accounts = checkpoint;
    h.diff(&cmds[..1], &cmds[..5]);
    h.assert_txs(&cmds[1..]);
    h.assert_rebroadcastable(&[cmds[1..2].to_vec(), cmds[5..].to_vec()].concat());
    h.commit(&cmds[1..5]);
    h.assert_rebroadcastable(&cmds[5..]);
    h.accounts = initial;
    h.diff(&[], &cmds[..5]);
    h.assert_txs(&cmds);
    h.assert_rebroadcastable(&[cmds[..2].to_vec(), cmds[5..].to_vec()].concat());
    assert!(h.pool.get_rebroadcastable(|_| true).is_empty());
    h.assert_rebroadcastable(&[]);
    h.assert_txs(&cmds);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2875-L2940>
#[test]
fn rebroadcastable_transaction_behavior_user_cmds() {
    rebroadcastable(false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2942-L2946>
#[test]
fn rebroadcastable_transaction_behavior_zkapps() {
    rebroadcastable(true);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2948-L2967>
#[test]
fn apply_user_cmds_and_zkapps() {
    let mut h = Harness::new();
    let cmds = [
        independent(true)[..3].to_vec(),
        independent(false)[3..].to_vec(),
    ]
    .concat();
    h.add(&cmds, false);
    h.assert_txs(&cmds);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3032-L3050>
#[test]
fn zkapp_same_nonce_replaces_previously_submitted_zkapp() {
    let mut h = Harness::new();
    let old = zkapp(0, 15, 0, 10 * MINA, false, false);
    let new = alter_zkapp(&old, 0, |c| {
        c.fee_payer.body.fee = Fee::from_u64(20 * MINA);
        c.account_updates = CallForest::empty();
    });
    let (accepted, rejected) = h.submit(&[old, new.clone()], false);
    assert_eq!(accepted, vec![new.clone()]);
    assert!(rejected.is_empty());
    h.assert_txs(&[new]);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3052-L3176>
#[test]
fn commands_rejected_if_fee_payer_permissions_not_handled() {
    for zk in [false, true] {
        for field in 0..3 {
            for (permission, allowed) in [
                (AuthRequired::Signature, true),
                (AuthRequired::Either, true),
                (AuthRequired::None, true),
                (AuthRequired::Impossible, false),
                (AuthRequired::Proof, false),
            ] {
                let mut h = Harness::new();
                let a = h.accounts.get_mut(&id(0)).unwrap();
                match field {
                    0 => a.permissions.send = permission,
                    1 => a.permissions.increment_nonce = permission,
                    _ => a.permissions.access = permission,
                }
                let cmd = if zk {
                    zkapp(0, 15, 0, FEE, false, false)
                } else {
                    payment(0, 0, MINA, FEE)
                };
                let (accepted, rejected) = h.submit(&[cmd.clone()], false);
                if allowed {
                    assert_eq!(accepted, vec![cmd]);
                    assert!(rejected.is_empty());
                } else {
                    assert!(accepted.is_empty());
                    assert!(matches!(
                        rejected[0].1,
                        diff::Error::FeePayerNotPermittedToSend
                    ));
                }
            }
        }
    }
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3178-L3211>
#[test]
#[ignore = "P6d2 harness gap: needs a proof-authorized zkApp fixture signed for another network id"]
fn account_update_with_different_network_id_using_proof_is_rejected() {
    panic!("Requires an OCaml proof fixture; a signature-only negative case does not test proof network separation");
}

fn slot_tx_end(slot: u32, accepted: bool) {
    let mut h = Harness::new();
    h.pool = TransactionPool::new(
        Config {
            trust_system: (),
            pool_max_size: 25,
            slot_tx_end: Some(Slot::from_u32(10)),
        },
        &constants(),
    );
    h.slot = slot;
    let cmds = independent(false);
    let (actual, rejected) = h.submit(&cmds, false);
    if accepted {
        assert_eq!(hashes(&actual), hashes(&cmds));
        assert!(rejected.is_empty());
    } else {
        assert!(actual.is_empty());
        assert_eq!(rejected.len(), cmds.len());
        assert!(rejected
            .iter()
            .all(|(_, e)| matches!(e, diff::Error::AfterSlotTxEnd)));
    }
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3213-L3225>
#[test]
fn transactions_added_before_slot_tx_end_are_accepted() {
    slot_tx_end(9, true);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3227-L3236>
#[test]
fn transactions_added_at_slot_tx_end_are_rejected() {
    slot_tx_end(10, false);
}
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3238-L3253>
#[test]
fn transactions_added_after_slot_tx_end_are_rejected() {
    slot_tx_end(11, false);
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L3816-L4012>
#[test]
fn handle_transition_frontier_diff_permission_send_tx_updated() {
    for seed in 0..64 {
        let mut rng = StdRng::seed_from_u64(seed);
        let mut h = Harness::new();
        let prefix: Vec<_> = (0..4).map(|i| payment(i, 0, MINA, FEE)).collect();
        let minor: Vec<_> = (0..4)
            .flat_map(|i| (1..4).map(move |n| payment(i, n, 10 * MINA, FEE)))
            .collect();
        let permission = alter_zkapp(&zkapp(0, 15, 1, FEE, false, false), 0, |c| {
            c.account_updates = c.account_updates.map_to(|u| {
                let mut u = u.clone();
                if u.body.public_key == KEYS[0].public.into_compressed() {
                    let mut p = crate::account::Permissions::user_default();
                    if seed % 2 == 0 {
                        p.send = AuthRequired::Impossible;
                    } else {
                        p.increment_nonce = AuthRequired::Impossible;
                    }
                    u.body.update.permissions = zk::SetOrKeep::Set(p);
                }
                u
            });
        });
        let major = vec![
            permission,
            payment(1, 1, MINA, FEE),
            payment(2, 1, 970 * MINA, FEE),
        ];
        apply_to_accounts(&mut h.accounts, &prefix);
        apply_to_accounts(&mut h.accounts, &major);
        // Vary available capacity to retain zero, one, or two tail commands.
        let keep = rng.gen_range(0..=2usize);
        h.accounts.get_mut(&id(2)).unwrap().balance =
            Balance::from_u64(keep as u64 * (10 * MINA + FEE));
        h.diff(
            &[prefix.clone(), major].concat(),
            &[prefix, minor.clone()].concat(),
        );
        let expected: Vec<_> = minor
            .into_iter()
            .filter(|c| {
                let who = c.data.fee_payer();
                let n = c.data.forget_check().applicable_at_nonce().as_u32();
                who == id(1) && n >= 2
                    || who == id(2) && n >= 2 && n < 2 + keep as u32
                    || who == id(3)
            })
            .collect();
        h.assert_txs(&expected);
    }
}

/// Extension of OCaml's rebroadcast and max-size cases: dropped locals must
/// leave the rebroadcast table, both for replacement and capacity eviction.
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L1428-L1433>
#[test]
fn locally_generated_evictions_are_not_rebroadcastable() {
    let mut h = Harness::new();
    h.pool.config.pool_max_size = 1;
    let first = payment(0, 0, MINA, FEE);
    let replacement = payment(0, 0, MINA, FEE + 1);
    h.add(&[first], true);
    h.add(&[replacement.clone()], true);
    h.assert_rebroadcastable(&[replacement]);
    let higher = payment(1, 0, MINA, FEE + 2);
    h.add(&[higher.clone()], false);
    h.assert_txs(&[higher]);
    h.assert_rebroadcastable(&[]);
}

/// Verify the generated mainnet authorizations independently of pool admission.
/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/network_pool/transaction_pool.ml#L2006-L2037>
#[test]
fn generated_commands_have_valid_mainnet_signatures() {
    // NetworkConfig is a process-global OnceCell. Isolate its mainnet setting
    // from the existing unit tests, which sign for devnet.
    const CHILD: &str = "P6D_MAINNET_SIGNATURE_CHECK";
    if std::env::var_os(CHILD).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "transaction_pool::ocaml_tests::resource::generated_commands_have_valid_mainnet_signatures", "--nocapture"])
            .env(CHILD, "1")
            .output().unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        return;
    }
    mina_core::NetworkConfig::init("mainnet").unwrap();
    for cmd in [payment(0, 0, MINA, FEE), zkapp(0, 15, 0, FEE, false, false)] {
        // Recompute all hashes from the wire, so cached fixture digests cannot
        // make this check pass with stale account-update commitments.
        let wire = v2::MinaBaseUserCommandStableV2::from(&cmd.data.forget_check());
        let decoded = UserCommand::try_from(&wire).unwrap();
        let verifiable = decoded
            .to_verifiable(&Applied, |_, _| Err("fixture does not use proofs".into()))
            .unwrap();
        let result = crate::verifier::common::check(WithStatus {
            data: verifiable,
            status: Applied,
        });
        assert!(
            matches!(result, crate::verifier::common::CheckResult::Valid(_)),
            "{result:?}"
        );
    }
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/c9e2eac5344da621828c1e96c074b8bdce665b51/src/lib/graphql/mina_graphql/types.ml#L857-L892>
#[test]
fn status_404_pool_minimum_tracks_eviction() {
    let mut h = Harness::new();
    h.pool.config.pool_max_size = 2;
    assert_eq!(h.pool.minimum_fee_per_weight_unit(), None);
    h.add(
        &[payment(0, 0, MINA, FEE), payment(1, 0, MINA, 2 * FEE)],
        false,
    );
    assert_eq!(h.pool.size(), 2);
    assert_eq!(
        h.pool.minimum_fee_per_weight_unit().as_deref(),
        Some("2000000000")
    );
    h.add(&[payment(2, 0, MINA, 3 * FEE)], false);
    assert_eq!(h.pool.size(), 2);
    assert_eq!(
        h.pool.minimum_fee_per_weight_unit().as_deref(),
        Some("4000000000")
    );
}

/// A top-level account update that asks to use a token is refused; the same
/// request from a child account update is fine.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/mina_base/user_command.ml#L443-L453>
#[test]
fn zkapp_with_invalid_call_forest_is_not_accepted() {
    let pool = Harness::new().pool;
    let prevalidate = |cmd: &ValidCommandWithHash| {
        pool.prevalidate(diff::Diff {
            list: vec![cmd.data.forget_check()],
        })
    };
    let valid = zkapp(0, 1, 0, FEE, false, false);
    prevalidate(&valid).unwrap();

    for may_use_token in [
        zk::MayUseToken::ParentsOwnToken,
        zk::MayUseToken::InheritFromParent,
    ] {
        for root in 0..2 {
            let at_the_top = alter_zkapp(&valid, 0, |cmd| {
                cmd.account_updates.0[root]
                    .elt
                    .account_update
                    .body
                    .may_use_token = may_use_token.clone();
            });
            let Err(TransactionPoolErrors::BatchedErrors(errors)) = prevalidate(&at_the_top) else {
                panic!("accepted a root account update that uses a token");
            };
            assert!(matches!(
                errors.as_slice(),
                [TransactionError::WellFormedness(
                    WellFormednessError::ZkappInvalidCallForest
                )]
            ));
        }

        let in_a_call = alter_zkapp(&valid, 0, |cmd| {
            let mut child = cmd.account_updates.0.pop().unwrap();
            child.elt.account_update.body.may_use_token = may_use_token.clone();
            cmd.account_updates.0[0].elt.calls = CallForest(vec![child]);
        });
        prevalidate(&in_a_call).unwrap();
    }
}

/// The pool refuses a zkApp that sets the timing of an account, at any depth.
#[test]
fn zkapp_with_a_timing_update_is_not_accepted() {
    let pool = Harness::new().pool;
    let valid = zkapp(0, 1, 0, FEE, false, false);
    for (parent, _) in [(None, ()), (Some(0), ())] {
        let cmd = alter_zkapp(&valid, 0, |cmd| {
            cmd.account_updates.0[1]
                .elt
                .account_update
                .body
                .update
                .timing = zk::SetOrKeep::Set(timing(1));
            if let Some(parent) = parent {
                let child = cmd.account_updates.0.pop().unwrap();
                let parent: &mut zk::Tree<_> = &mut cmd.account_updates.0[parent].elt;
                parent.calls = CallForest(vec![child]);
            }
        });
        let result = pool.prevalidate(diff::Diff {
            list: vec![cmd.data.forget_check()],
        });
        let Err(TransactionPoolErrors::BatchedErrors(errors)) = result else {
            panic!("accepted a timing update");
        };
        assert!(matches!(
            errors.as_slice(),
            [TransactionError::WellFormedness(
                WellFormednessError::TimingUpdateDisabled
            )]
        ));
        assert_eq!(errors[0].to_string(), "Timing updates are disabled");
    }
}

fn timing(vesting_period: u32) -> zk::Timing {
    zk::Timing {
        initial_minimum_balance: crate::scan_state::currency::Balance::from_u64(1),
        cliff_time: Slot::from_u32(1),
        cliff_amount: Amount::from_u64(0),
        vesting_period: crate::scan_state::currency::SlotSpan::from_u32(vesting_period),
        vesting_increment: Amount::from_u64(0),
    }
}

/// A block's commands are read as they came, and the pool's once decoded. Both
/// must find the same errors in the same order.
#[test]
fn a_command_breaks_the_same_rules_in_a_block_and_in_the_pool() {
    use crate::scan_state::transaction_logic::well_formedness;
    use WellFormednessError::*;

    let base = zkapp(0, 1, 0, FEE, false, false);
    let too_big = |reason: &str| ZkappTooBig(reason.into());
    let events = |n: usize| {
        let mut events = vec![zk::Event(vec![Fp::from(1); 1000]); n / 1000];
        events.push(zk::Event(vec![Fp::from(1); n % 1000]));
        events
    };
    let old_version = || {
        let mut permissions = crate::Permissions::user_default();
        permissions.set_verification_key.txn_version =
            crate::scan_state::currency::TxnVersion::from_u32(
                crate::TXN_VERSION_CURRENT.as_u32() - 1,
            );
        permissions
    };
    fn body(cmd: &mut zk::ZkAppCommand, root: usize) -> &mut zk::Body {
        &mut cmd.account_updates.0[root].elt.account_update.body
    }
    /// The second account update becomes a call of a call of the first.
    fn nest(cmd: &mut zk::ZkAppCommand) {
        let mut middle = cmd.account_updates.0[0].clone();
        let body = &mut middle.elt.account_update.body;
        body.update = zk::Update::noop();
        body.events = zk::Events::empty();
        body.actions = zk::Actions::empty();
        middle.elt.calls = CallForest(vec![cmd.account_updates.0.pop().unwrap()]);
        cmd.account_updates.0[0].elt.calls = CallForest(vec![middle]);
    }
    type Change<'a> = Box<dyn Fn(&mut zk::ZkAppCommand) + 'a>;
    let repeat = |cmd: &mut zk::ZkAppCommand, n: usize| {
        let node = cmd.account_updates.0[0].clone();
        cmd.account_updates.0 = vec![node; n];
    };
    let cases: Vec<(&str, Change<'_>, Vec<WellFormednessError>)> = vec![
        ("as it is", Box::new(|_| ()), vec![]),
        (
            "a fee below the minimum",
            Box::new(|c| c.fee_payer.body.fee = Fee::from_u64(999_999)),
            vec![InsufficientFee],
        ),
        (
            "the minimum fee",
            Box::new(|c| c.fee_payer.body.fee = Fee::from_u64(1_000_000)),
            vec![],
        ),
        (
            "a timing",
            Box::new(|c| body(c, 1).update.timing = zk::SetOrKeep::Set(timing(1))),
            vec![TimingUpdateDisabled],
        ),
        (
            "a timing that never vests",
            Box::new(|c| body(c, 0).update.timing = zk::SetOrKeep::Set(timing(0))),
            vec![ZeroVestingPeriod, TimingUpdateDisabled],
        ),
        (
            "a nested timing",
            Box::new(|c| {
                body(c, 1).update.timing = zk::SetOrKeep::Set(timing(0));
                nest(c);
            }),
            vec![ZeroVestingPeriod, TimingUpdateDisabled],
        ),
        (
            "the permissions of another version",
            Box::new(move |c| {
                body(c, 1).update.permissions = zk::SetOrKeep::Set(old_version());
                nest(c);
            }),
            vec![IncompatibleVersion],
        ),
        (
            "permissions of this version",
            Box::new(|c| {
                body(c, 1).update.permissions =
                    zk::SetOrKeep::Set(crate::Permissions::user_default());
            }),
            vec![],
        ),
        (
            "a token at the top",
            Box::new(|c| body(c, 1).may_use_token = zk::MayUseToken::InheritFromParent),
            vec![ZkappInvalidCallForest],
        ),
        (
            "a token in a call",
            Box::new(|c| {
                body(c, 1).may_use_token = zk::MayUseToken::ParentsOwnToken;
                nest(c);
            }),
            vec![],
        ),
        (
            "the most events and actions",
            Box::new(|c| {
                body(c, 0).events = zk::Events(events(24));
                body(c, 1).events = zk::Events(events(1000));
                body(c, 0).actions = zk::Actions(events(1024));
                nest(c);
            }),
            vec![],
        ),
        (
            "an event too many",
            Box::new(|c| {
                body(c, 0).events = zk::Events(events(24));
                body(c, 1).events = zk::Events(events(1001));
                nest(c);
            }),
            vec![too_big("too many event elements")],
        ),
        (
            "an action too many",
            Box::new(|c| body(c, 1).actions = zk::Actions(events(1025))),
            vec![too_big("too many action elements")],
        ),
        // The fee payer and an odd number of account updates pair up.
        ("16 segments", Box::new(|c| repeat(c, 31)), vec![]),
        (
            "17 segments",
            Box::new(|c| repeat(c, 32)),
            vec![too_big("zkapp transaction too expensive")],
        ),
        (
            "everything",
            Box::new(|c| {
                repeat(c, 32);
                c.fee_payer.body.fee = Fee::zero();
                body(c, 0).update.timing = zk::SetOrKeep::Set(timing(0));
                body(c, 1).update.permissions = zk::SetOrKeep::Set(old_version());
                body(c, 2).may_use_token = zk::MayUseToken::ParentsOwnToken;
                body(c, 3).events = zk::Events(events(1025));
                body(c, 3).actions = zk::Actions(events(1025));
            }),
            vec![
                InsufficientFee,
                ZeroVestingPeriod,
                IncompatibleVersion,
                ZkappInvalidCallForest,
                TimingUpdateDisabled,
                too_big(
                    "zkapp transaction too expensive;too many event elements;\
                     too many action elements",
                ),
            ],
        ),
    ];
    let result = |errors: &[WellFormednessError]| {
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors.to_vec())
        }
    };
    let check = |name: &str, command: UserCommand, errors: &[WellFormednessError]| {
        let wire = v2::MinaBaseUserCommandStableV2::from(&command);
        assert_eq!(command.check_well_formedness(), result(errors), "{name}");
        assert_eq!(
            well_formedness::check_well_formedness(&wire),
            result(errors),
            "{name}"
        );
        // A block may hold a command that pays less than the pool asks for.
        let in_block: Vec<_> = errors
            .iter()
            .filter(|e| **e != InsufficientFee)
            .cloned()
            .collect();
        assert_eq!(
            command.check_well_formedness_in_block(),
            result(&in_block),
            "{name}"
        );
        assert_eq!(
            well_formedness::check_in_block(&wire),
            result(&in_block),
            "{name}"
        );
    };
    for (name, change, errors) in cases {
        let UserCommand::ZkAppCommand(mut command) = base.data.forget_check() else {
            unreachable!()
        };
        change(&mut command);
        check(name, UserCommand::ZkAppCommand(command), &errors);
    }
    let payment = |fee| payment(0, 0, MINA, fee).data.forget_check();
    check("a payment", payment(1_000_000), &[]);
    check("a cheap payment", payment(999_999), &[InsufficientFee]);
}

/// The size rule counts the segments that the proofs of a zkApp are made from.
#[test]
fn a_zkapps_segments_are_the_ones_it_is_proved_in() {
    use crate::{
        proofs::zkapp::group::group_by_zkapp_command_rev,
        scan_state::transaction_logic::well_formedness::count_segments,
    };

    let UserCommand::ZkAppCommand(mut command) =
        zkapp(0, 1, 0, FEE, false, false).data.forget_check()
    else {
        unreachable!()
    };
    let node = command.account_updates.0[0].clone();
    let proof = zk::Control::Proof(crate::dummy::sideloaded_proof().into());
    for len in 0..=8 {
        for proofs in 0..1u32 << len {
            let has_proof = |i: usize| proofs & (1 << i) != 0;
            command.account_updates.0 = (0..len)
                .map(|i| {
                    let mut node = node.clone();
                    if has_proof(i) {
                        node.elt.account_update.authorization = proof.clone();
                    }
                    node
                })
                .collect();
            let groups = group_by_zkapp_command_rev::<_, (), (), ()>(
                [&*command],
                vec![vec![((), (), ())], vec![((), (), ()); len + 2]],
            );
            assert_eq!(
                count_segments((0..len).map(has_proof)),
                groups.len(),
                "{len} account updates, proofs {proofs:b}"
            );
        }
    }
}
