use crate::{block_verify::VerifiableBlockWithHash, BlockVerifier, LazyVerifierSRS};

use super::SnarkBlockVerifyId;

pub trait SnarkBlockVerifyService: redux::Service {
    fn verify_init(
        &mut self,
        req_id: SnarkBlockVerifyId,
        verifier_index: BlockVerifier,
        verifier_srs: LazyVerifierSRS,
        block: VerifiableBlockWithHash,
    );
}
