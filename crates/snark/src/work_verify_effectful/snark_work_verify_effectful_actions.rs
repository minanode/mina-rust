use mina_core::snark::Snark;
use serde::{Deserialize, Serialize};

use crate::{LazyVerifierSRS, TransactionVerifier};

use super::SnarkWorkVerifyId;

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum SnarkWorkVerifyEffectfulAction {
    Init {
        req_id: SnarkWorkVerifyId,
        batch: Vec<Snark>,
        verifier_index: TransactionVerifier,
        verifier_srs: LazyVerifierSRS,
    },
}

impl redux::EnablingCondition<crate::SnarkState> for SnarkWorkVerifyEffectfulAction {
    fn is_enabled(&self, _state: &crate::SnarkState, _time: redux::Timestamp) -> bool {
        true
    }
}
