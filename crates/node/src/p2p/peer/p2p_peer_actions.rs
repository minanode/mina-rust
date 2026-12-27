use super::*;

impl redux::EnablingCondition<crate::State> for P2pPeerAction {
    fn is_enabled(&self, state: &crate::State, time: redux::Timestamp) -> bool {
        match (self, &state.p2p) {
            // Its name can resolve while the genesis ledger is loaded.
            (Self::InitialPeerResolved { opts }, crate::P2p::Pending(config)) => {
                config.takes_initial_peer(opts)
            }
            _ => state.p2p.is_enabled(self, time),
        }
    }
}
