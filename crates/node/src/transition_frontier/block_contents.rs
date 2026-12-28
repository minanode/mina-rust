//! The checks of a block that its proof doesn't make: that the body is the
//! header's, and that what the block holds is in range and well formed. They
//! need neither the parent nor a ledger, so a block is checked wherever it
//! comes from, before anything is spent on its proofs.

use ledger::{scan_state::transaction_logic::well_formedness, staged_ledger::diff::Diff};
use mina_core::{
    block::{prevalidate::BlockPrevalidationError, Block},
    constants::constraint_constants,
};
use mina_p2p_messages::v2::MinaBaseTransactionStatusStableV2 as Status;

use super::body_reference::validate_body_reference;

/// Checks the body reference first. The errors after it reject the block's
/// hash for good, which a peer must not cause by sending another body with an
/// honest header.
pub fn validate_block_contents(block: &Block) -> Result<(), BlockPrevalidationError> {
    validate_body_reference(block)?;
    validate_timestamp(block)?;
    validate_internal_commands(block)?;
    validate_commands(block)
}

/// The same for the root of a chain, which is never applied. What applying a
/// block finds is therefore checked here: that its coinbase, fees and statuses
/// make a list of transactions. As in OCaml, a coinbase or a fee transfer of
/// the root may have failed, which only applying a block refuses.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/a58f371aed8dd8a2471a5b544751885e1a7b0360/src/lib/mina_block/validation.ml#L654-L670>
pub fn validate_root_contents(block: &Block) -> Result<(), BlockPrevalidationError> {
    validate_body_reference(block)?;
    validate_timestamp(block)?;
    // The limits on commands first: listing the transactions converts them all.
    validate_commands(block)?;
    validate_transactions(block)
}

fn validate_transactions(block: &Block) -> Result<(), BlockPrevalidationError> {
    let invalid = |error: String| BlockPrevalidationError::InvalidTransactions { error };
    let consensus_state = &block.header.protocol_state.body.consensus_state;
    let receiver = (&consensus_state.coinbase_receiver)
        .try_into()
        .map_err(|error| invalid(format!("{error:?}")))?;
    Diff::try_from(&block.body.staged_ledger_diff)
        .map_err(|error| invalid(format!("{error:?}")))?
        .get_transactions(
            constraint_constants(),
            receiver,
            consensus_state.supercharge_coinbase,
        )
        .map_err(|error| invalid(format!("{error:?}")))?;
    Ok(())
}

/// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/block_time/block_time.ml#L170-L175>
fn validate_timestamp(block: &Block) -> Result<(), BlockPrevalidationError> {
    let timestamp = block
        .header
        .protocol_state
        .body
        .blockchain_state
        .timestamp
        .as_u64();
    if i64::try_from(timestamp).is_err() {
        return Err(BlockPrevalidationError::TimestampOutOfRange { timestamp });
    }
    Ok(())
}

/// Applying a block refuses these too, but a block fetched to catch up is
/// better refused before it is.
fn validate_internal_commands(block: &Block) -> Result<(), BlockPrevalidationError> {
    let (first, second) = {
        let diff = &block.body.staged_ledger_diff.diff;
        (&diff.0, &diff.1)
    };
    let second = second.iter().flat_map(|d| &d.internal_command_statuses);
    let mut statuses = first.internal_command_statuses.iter().chain(second);
    match statuses.position(|status| !matches!(status, Status::Applied)) {
        Some(index) => Err(BlockPrevalidationError::FailedInternalCommand { index }),
        None => Ok(()),
    }
}

fn validate_commands(block: &Block) -> Result<(), BlockPrevalidationError> {
    let (first, second) = {
        let diff = &block.body.staged_ledger_diff.diff;
        (&diff.0, &diff.1)
    };
    let commands = first
        .commands
        .iter()
        .chain(second.iter().flat_map(|diff| diff.commands.iter()));
    for (index, command) in commands.enumerate() {
        well_formedness::check_in_block(&command.data).map_err(|errors| {
            BlockPrevalidationError::IllFormedCommand {
                index,
                errors: errors.iter().map(ToString::to_string).collect(),
            }
        })?;
    }
    Ok(())
}
