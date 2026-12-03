mod pb {
    include!(concat!(env!("OUT_DIR"), "/identify.rs"));
}

pub mod stream;
pub mod stream_effectful;

pub use self::stream::P2pNetworkIdentifyStreamAction;

mod p2p_network_identify_protocol;
pub use self::p2p_network_identify_protocol::*;

mod p2p_network_identify_actions;
pub use self::p2p_network_identify_actions::*;

mod p2p_network_identify_state;
pub use self::p2p_network_identify_state::*;

#[cfg(feature = "p2p-libp2p")]
mod p2p_network_identify_reducer;

#[cfg(feature = "p2p-libp2p")]
mod p2p_network_identify_effects;

mod keys_proto;
pub use self::keys_proto::*;

/// The agent version this node sends in identify messages: `mina-rust/`
/// and the version of the build, for example `mina-rust/0.23.1`. OCaml's
/// libp2p helper sends
/// `github.com/codaprotocol/coda/tree/master/src/app/libp2p_helper`. This
/// node keeps the agent version a peer sends in its peer state, and neither
/// node uses it to decide whether a peer is compatible. It shows which client
/// the peer runs.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/app/libp2p_helper/src/codanet.go#L817>
pub const AGENT_VERSION: &str = concat!("mina-rust/", env!("CARGO_PKG_VERSION"));
