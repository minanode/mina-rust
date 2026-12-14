use serde::{Deserialize, Serialize};

use super::{
    read::{LedgerReadId, LedgerReadResponse},
    write::LedgerWriteResponse,
};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub enum LedgerEvent {
    TransactionPoolAccounts {
        id: u32,
        result: Result<std::collections::BTreeMap<ledger::AccountId, ledger::Account>, String>,
    },
    SyncAccountsSet {
        snarked_ledger_hash: mina_p2p_messages::v2::LedgerHash,
        address: super::LedgerAddress,
        sender: crate::p2p::PeerId,
        count: u64,
        accepted: bool,
    },
    Verification(crate::verification::VerificationUpdate),
    Write(LedgerWriteResponse),
    Read(LedgerReadId, LedgerReadResponse),
}

impl std::fmt::Display for LedgerEvent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Ledger, ")?;

        match self {
            Self::TransactionPoolAccounts { id, result } => {
                write!(f, "TransactionPoolAccounts, {id}, {}", res_kind_str(result))
            }
            Self::SyncAccountsSet {
                address,
                count,
                accepted,
                ..
            } => {
                write!(
                    f,
                    "SyncAccountsSet, {}, {count}, {}",
                    address.to_index().0,
                    if *accepted { "Ok" } else { "Err" }
                )
            }
            Self::Verification(_) => write!(f, "Verification"),
            Self::Write(resp) => {
                write!(f, "Write, {:?}", resp.kind())?;
                match resp {
                    LedgerWriteResponse::StagedLedgerReconstruct {
                        staged_ledger_hash,
                        result,
                    } => {
                        write!(f, ", {staged_ledger_hash}, {}", res_kind_str(result))
                    }
                    LedgerWriteResponse::StagedLedgerDiffCreate {
                        pred_block_hash,
                        global_slot_since_genesis,
                        result,
                    } => {
                        write!(
                            f,
                            ", {pred_block_hash}, {}, {}",
                            global_slot_since_genesis.as_u32(),
                            res_kind_str(result)
                        )
                    }
                    LedgerWriteResponse::BlockApply { block_hash, result } => {
                        write!(f, ", {block_hash}, {}", res_kind_str(result))
                    }
                    LedgerWriteResponse::Commit { best_tip_hash, .. } => {
                        write!(f, ", {best_tip_hash}")
                    }
                    LedgerWriteResponse::PersistCheckpoint { root, result } => {
                        write!(f, ", {root}, {}", res_kind_str(result))
                    }
                }
            }
            Self::Read(id, resp) => {
                write!(f, "Read, {:?}, {id}", resp.kind())
            }
        }
    }
}

fn res_kind_str<T, E>(res: &Result<T, E>) -> &'static str {
    match res {
        Err(_) => "Err",
        Ok(_) => "Ok",
    }
}
