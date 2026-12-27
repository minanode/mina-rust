//! Initial peers whose names resolve after the start.
use crate::{
    p2p::{
        connection::outgoing::P2pConnectionOutgoingInitOpts, identity::SecretKey,
        peer::P2pPeerAction,
    },
    transaction_pool::submission_tests::{fresh_state, run},
};

#[test]
fn a_name_that_resolves_before_p2p_is_initialized_is_not_lost() {
    let mut state = fresh_state();
    let seed = |n: u8| {
        let peer_id = SecretKey::from_bytes([n; 32]).public_key().peer_id();
        let addr = std::net::SocketAddr::from(([10, 0, 0, n], 8302));
        P2pConnectionOutgoingInitOpts::LibP2P((peer_id, addr).into())
    };
    let resolved = |n: u8| P2pPeerAction::InitialPeerResolved { opts: seed(n) };

    // The genesis ledger is still loading.
    assert!(state.p2p.ready().is_none());
    assert_eq!(run(&mut state, resolved(1)).len(), 1);
    assert!(run(&mut state, resolved(1)).is_empty());

    state.p2p.initialize(&mina_core::MAINNET_CHAIN_ID).unwrap();
    assert!(!run(&mut state, resolved(2)).is_empty());
    assert!(run(&mut state, resolved(1)).is_empty());
    let p2p = state.p2p.ready().unwrap();
    assert_eq!(p2p.config.initial_peers, [seed(1), seed(2)]);
}
