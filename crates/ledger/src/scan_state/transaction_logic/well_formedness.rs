//! The well-formedness rules on commands as they arrive in a block.
//!
//! [`UserCommand::check_well_formedness`] applies the same rules to a decoded
//! command. Decoding hashes every account update of a zkApp, which is too much
//! work for a block whose proof has not been verified yet, so a block's
//! commands are read as they came. A test keeps the two in step.

use itertools::Itertools;
use mina_p2p_messages::v2::{
    MinaBaseAccountUpdateMayUseTokenStableV1 as MayUseToken, MinaBaseAccountUpdateTStableV1,
    MinaBaseAccountUpdateUpdateStableV1Permissions as SetPermissions,
    MinaBaseAccountUpdateUpdateStableV1Timing as SetTiming, MinaBaseControlStableV2 as Control,
    MinaBaseUserCommandStableV2, MinaBaseZkappCommandTStableV1WireStableV1,
    MinaBaseZkappCommandTStableV1WireStableV1AccountUpdatesAACallsA,
};

use super::{UserCommand, WellFormednessError};
use crate::scan_state::{GenesisConstant, GENESIS_CONSTANT};

/// What the size limits of a zkApp count.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(super) struct ZkAppSize {
    pub segments: usize,
    pub event_elements: usize,
    pub action_elements: usize,
}

impl ZkAppSize {
    /// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/mina_base/zkapp_command.ml#L1344-L1423>
    pub fn check(self) -> Result<(), String> {
        let GenesisConstant {
            max_zkapp_segment_per_transaction,
            max_event_elements,
            max_action_elements,
            ..
        } = GENESIS_CONSTANT;

        let errors = [
            (
                self.segments > max_zkapp_segment_per_transaction,
                "zkapp transaction too expensive",
            ),
            (
                self.event_elements > max_event_elements,
                "too many event elements",
            ),
            (
                self.action_elements > max_action_elements,
                "too many action elements",
            ),
        ]
        .into_iter()
        .filter_map(|(exceeded, error)| exceeded.then_some(error))
        .join(";");

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }
}

/// How many proofs it takes to prove a zkApp: the length of the list that
/// `group_by_zkapp_command_rev` makes of that zkApp alone. An account update
/// with a proof is a segment, and so are two neighbours without one. The fee
/// payer comes first, and has none.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/84b8d96954b218f372b93f65a071abf528e6bb61/src/lib/mina_base/zkapp_command.ml#L1337-L1338>
pub(crate) fn count_segments(has_proof: impl IntoIterator<Item = bool>) -> usize {
    let mut segments = 1;
    let mut can_pair = true;
    for has_proof in has_proof {
        if can_pair && !has_proof {
            can_pair = false;
        } else {
            segments += 1;
            can_pair = !has_proof;
        }
    }
    segments
}

/// What the rules read of a zkApp's account updates.
#[derive(Default)]
struct Reading {
    zero_vesting_period: bool,
    timing_update: bool,
    incompatible_version: bool,
    has_proof: Vec<bool>,
    size: ZkAppSize,
}

impl Reading {
    /// Depth first, a parent before its children, as `CallForest::fold`. The
    /// nesting is limited where the command is read from the wire.
    fn tree(
        &mut self,
        update: &MinaBaseAccountUpdateTStableV1,
        calls: &mina_p2p_messages::list::List<
            MinaBaseZkappCommandTStableV1WireStableV1AccountUpdatesAACallsA,
        >,
    ) {
        self.account_update(update);
        for call in calls {
            self.tree(&call.elt.account_update, &call.elt.calls);
        }
    }

    fn account_update(&mut self, update: &MinaBaseAccountUpdateTStableV1) {
        let body = &update.body;
        if let SetTiming::Set(timing) = &body.update.timing {
            self.timing_update = true;
            self.zero_vesting_period |= timing.vesting_period.as_u32() == 0;
        }
        if let SetPermissions::Set(permissions) = &body.update.permissions {
            let (_auth, txn_version) = &permissions.set_verification_key;
            self.incompatible_version |=
                txn_version.as_u32() != crate::TXN_VERSION_CURRENT.as_u32();
        }
        let elements = |events: &mina_p2p_messages::v2::MinaBaseAccountUpdateBodyEventsStableV1| {
            events.iter().map(|event| event.len()).sum::<usize>()
        };
        self.size.event_elements += elements(&body.events);
        self.size.action_elements += elements(&body.actions);
        self.has_proof
            .push(matches!(update.authorization, Control::Proof(_)));
    }
}

/// [`UserCommand::check_well_formedness`] on a command as it came, with the
/// same errors in the same order.
pub fn check_well_formedness(
    command: &MinaBaseUserCommandStableV2,
) -> Result<(), Vec<WellFormednessError>> {
    match command {
        MinaBaseUserCommandStableV2::SignedCommand(command) => {
            let fee = command.payload.common.fee.as_u64();
            if fee < GENESIS_CONSTANT.minimum_user_command_fee.as_u64() {
                return Err(vec![WellFormednessError::InsufficientFee]);
            }
            Ok(())
        }
        MinaBaseUserCommandStableV2::ZkappCommand(command) => check_zkapp(command),
    }
}

fn check_zkapp(
    command: &MinaBaseZkappCommandTStableV1WireStableV1,
) -> Result<(), Vec<WellFormednessError>> {
    let mut reading = Reading::default();
    let mut invalid_call_forest = false;
    for root in &command.account_updates {
        // A top-level account update has no parent, so it can't use a
        // parent's token.
        invalid_call_forest |= root.elt.account_update.body.may_use_token != MayUseToken::No;
        reading.tree(&root.elt.account_update, &root.elt.calls);
    }
    let size = ZkAppSize {
        segments: count_segments(reading.has_proof),
        ..reading.size
    };
    let fee = command.fee_payer.body.fee.as_u64();

    let errors: Vec<_> = [
        (
            fee < GENESIS_CONSTANT.minimum_user_command_fee.as_u64(),
            WellFormednessError::InsufficientFee,
        ),
        (
            reading.zero_vesting_period,
            WellFormednessError::ZeroVestingPeriod,
        ),
        (
            reading.incompatible_version,
            WellFormednessError::IncompatibleVersion,
        ),
        (
            invalid_call_forest,
            WellFormednessError::ZkappInvalidCallForest,
        ),
        (
            reading.timing_update,
            WellFormednessError::TimingUpdateDisabled,
        ),
    ]
    .into_iter()
    .filter_map(|(found, error)| found.then_some(error))
    .chain(size.check().err().map(WellFormednessError::ZkappTooBig))
    .collect();

    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

/// [`check_well_formedness`] for a command in a block.
pub fn check_in_block(
    command: &MinaBaseUserCommandStableV2,
) -> Result<(), Vec<WellFormednessError>> {
    without_pool_rules(check_well_formedness(command))
}

/// The minimum fee is a rule of the transaction pool: a block may hold a
/// command that pays less.
fn without_pool_rules(
    result: Result<(), Vec<WellFormednessError>>,
) -> Result<(), Vec<WellFormednessError>> {
    let Err(mut errors) = result else {
        return Ok(());
    };
    errors.retain(|error| !matches!(error, WellFormednessError::InsufficientFee));
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors)
    }
}

impl UserCommand {
    /// [`UserCommand::check_well_formedness`] for a command in a block.
    pub fn check_well_formedness_in_block(&self) -> Result<(), Vec<WellFormednessError>> {
        without_pool_rules(self.check_well_formedness())
    }

    /// Whether the command sets the timing of an account.
    pub(super) fn has_timing_update(&self) -> bool {
        match self {
            UserCommand::SignedCommand(_) => false,
            UserCommand::ZkAppCommand(command) => command.has_timing_update(),
        }
    }
}
