use mina_core::snark::Snark;

use crate::{LazyVerifierSRS, TransactionVerifier};

use super::SnarkWorkVerifyId;

pub trait SnarkWorkVerifyService: redux::Service {
    fn verify_init(
        &mut self,
        req_id: SnarkWorkVerifyId,
        verifier_index: TransactionVerifier,
        verifier_srs: LazyVerifierSRS,
        work: Vec<Snark>,
    );
}
