//! Protocol versions written as `transaction.network.patch`, the form of
//! `--proposed-protocol-version`.

use mina_p2p_messages::{number::Number, v2::ProtocolVersionStableV2};

/// Why a protocol version was refused.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolVersionError {
    #[error("expected a version of the form NN.NN.NN, such as 4.0.1")]
    Form,
    #[error("each part of the version must be digits 0 to 9 only")]
    NonDigits,
    #[error(
        "each part of the version must be from 0 to {}",
        binprot::OCAML_MAX_INT
    )]
    TooLarge,
    #[error("the transaction version, the first part, must be at least 1")]
    Invalid,
    #[error(
        "each part of a proposed version must be at most {}, the largest an archive database stores",
        ARCHIVE_MAX_PART
    )]
    ArchiveRange,
}

/// The largest version part an archive database stores: the archive schema
/// keeps the three parts in PostgreSQL `integer` columns. Peers accept parts
/// up to `binprot::OCAML_MAX_INT`, but an archive could not record a block
/// that proposes more.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/app/archive/create_schema.sql#L474-L480>
pub const ARCHIVE_MAX_PART: u64 = i32::MAX as u64;

/// Reads a version as OCaml's `Protocol_version.of_string_exn` does: three
/// parts separated by dots, each a string of ASCII digits that is an OCaml
/// `int`. A part may have leading zeros. An empty part is refused, as OCaml's
/// `Int.of_string ""` fails.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/lib/protocol_version/protocol_version.ml#L27-L42>
pub fn of_string(s: &str) -> Result<ProtocolVersionStableV2, ProtocolVersionError> {
    let parts: Vec<&str> = s.split('.').collect();
    let [transaction, network, patch] = parts[..] else {
        return Err(ProtocolVersionError::Form);
    };
    if !parts
        .iter()
        .all(|part| part.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(ProtocolVersionError::NonDigits);
    }
    let int = |part: &str| -> Result<Number<u64>, ProtocolVersionError> {
        if part.is_empty() {
            return Err(ProtocolVersionError::Form);
        }
        match part.parse::<u64>() {
            Ok(n) if n <= binprot::OCAML_MAX_INT as u64 => Ok(Number(n)),
            _ => Err(ProtocolVersionError::TooLarge),
        }
    };
    Ok(ProtocolVersionStableV2 {
        transaction: int(transaction)?,
        network: int(network)?,
        patch: int(patch)?,
    })
}

/// OCaml's `Protocol_version.is_valid`, the check peers make on the versions
/// in a block header: the transaction version is at least 1, and the network
/// and patch versions are at least 0. The parts are OCaml `int`s on the wire,
/// read as `i64` and kept in a `u64`, so they are compared as `i64`.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/lib/protocol_version/protocol_version.ml#L75-L78>
pub fn is_valid(version: &ProtocolVersionStableV2) -> bool {
    let int = |part: &Number<u64>| part.0 as i64;
    int(&version.transaction) >= 1 && int(&version.network) >= 0 && int(&version.patch) >= 0
}

/// A version to propose in produced blocks, as given to
/// `--proposed-protocol-version`. It must read as in OCaml ([`of_string`])
/// and pass [`check_proposed`]. OCaml's daemon checks only the first at
/// startup, then its peers reject the blocks it produces with an invalid
/// version.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/app/cli/src/init/mina_run.ml#L144-L167>
pub fn parse_proposed(s: &str) -> Result<ProtocolVersionStableV2, ProtocolVersionError> {
    let version = of_string(s)?;
    check_proposed(&version)?;
    Ok(version)
}

/// Whether a producer may propose `version`, however it was set: peers must
/// accept it ([`is_valid`]) and an archive must be able to store it
/// ([`ARCHIVE_MAX_PART`]). The second rule is stricter than OCaml's.
pub fn check_proposed(version: &ProtocolVersionStableV2) -> Result<(), ProtocolVersionError> {
    if !is_valid(version) {
        return Err(ProtocolVersionError::Invalid);
    }
    let parts = [&version.transaction, &version.network, &version.patch];
    if parts.iter().any(|part| part.0 > ARCHIVE_MAX_PART) {
        return Err(ProtocolVersionError::ArchiveRange);
    }
    Ok(())
}

/// `transaction.network.patch`, as OCaml's `Protocol_version.to_string`.
///
/// OCaml: <https://github.com/MinaProtocol/mina/blob/bbb1ad8c1ceeab20f30d048edfa084e3a3270544/src/lib/protocol_version/protocol_version.ml#L46>
pub fn to_string(version: &ProtocolVersionStableV2) -> String {
    format!(
        "{}.{}.{}",
        version.transaction.0, version.network.0, version.patch.0
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(transaction: u64, network: u64, patch: u64) -> ProtocolVersionStableV2 {
        ProtocolVersionStableV2 {
            transaction: Number(transaction),
            network: Number(network),
            patch: Number(patch),
        }
    }

    /// What `of_string_exn` returns: `String.split ~on:'.'` must give three
    /// parts, `Char.is_digit` (ASCII 0-9) must hold for all their characters,
    /// and `Int.of_string` reads each one, failing on "" and above
    /// `max_int` (2^62 - 1 on 64-bit OCaml).
    #[test]
    fn of_string_reads_as_ocaml() {
        for (text, expected) in [
            ("4.0.1", version(4, 0, 1)),
            ("4.0.0", version(4, 0, 0)),
            ("0.0.0", version(0, 0, 0)),
            ("1.2.3", version(1, 2, 3)),
            ("004.000.001", version(4, 0, 1)),
            ("10.20.30", version(10, 20, 30)),
            (
                "4611686018427387903.0.0",
                version(4611686018427387903, 0, 0),
            ),
        ] {
            assert_eq!(of_string(text), Ok(expected), "{text}");
        }

        use ProtocolVersionError::*;
        for (text, error) in [
            ("", Form),
            ("4", Form),
            ("4.0", Form),
            ("4.0.1.0", Form),
            ("4..1", Form),
            (".0.1", Form),
            ("4.0.", Form),
            ("4.0.x", NonDigits),
            ("v4.0.1", NonDigits),
            ("-4.0.1", NonDigits),
            ("+4.0.1", NonDigits),
            (" 4.0.1", NonDigits),
            ("4.0.1 ", NonDigits),
            ("4.0.1\n", NonDigits),
            ("4_0.0.1", NonDigits),
            ("0x4.0.1", NonDigits),
            ("4.0.\u{0661}", NonDigits),
            ("4611686018427387904.0.0", TooLarge),
            ("4.0.18446744073709551616", TooLarge),
        ] {
            assert_eq!(of_string(text), Err(error), "{text:?}");
        }
    }

    /// `is_valid` wants `transaction >= 1 && network >= 0 && patch >= 0` on
    /// OCaml ints, which OCaml's comment notes may be negative in a
    /// deserialized block. 0.x.y reads, but peers refuse a block that
    /// proposes it, so the node refuses it at startup.
    #[test]
    fn parse_proposed_refuses_what_peers_reject() {
        let minus_one = -1i64 as u64;
        assert!(!is_valid(&version(0, 0, 0)));
        assert!(!is_valid(&version(0, 1, 0)));
        assert!(!is_valid(&version(minus_one, 0, 0)));
        assert!(!is_valid(&version(4, minus_one, 0)));
        assert!(!is_valid(&version(4, 0, minus_one)));
        assert!(is_valid(&version(1, 0, 0)));
        assert!(is_valid(&version(4, 0, 1)));
        assert!(is_valid(&version(binprot::OCAML_MAX_INT as u64, 0, 0)));

        assert_eq!(parse_proposed("4.0.2"), Ok(version(4, 0, 2)));
        assert_eq!(parse_proposed("1.0.0"), Ok(version(1, 0, 0)));
        assert_eq!(parse_proposed("0.0.0"), Err(ProtocolVersionError::Invalid));
        assert_eq!(parse_proposed("0.4.1"), Err(ProtocolVersionError::Invalid));
        assert_eq!(parse_proposed("4.0"), Err(ProtocolVersionError::Form));
    }

    /// A proposal must fit the archive's 32-bit columns, however it is set.
    #[test]
    fn check_proposed_keeps_proposals_archivable() {
        use ProtocolVersionError::*;
        let max = ARCHIVE_MAX_PART;
        assert_eq!(check_proposed(&version(4, 0, 1)), Ok(()));
        assert_eq!(check_proposed(&version(max, max, max)), Ok(()));
        assert_eq!(check_proposed(&version(4, 0, max + 1)), Err(ArchiveRange));
        assert_eq!(check_proposed(&version(max + 1, 0, 0)), Err(ArchiveRange));
        assert_eq!(check_proposed(&version(0, 0, 1)), Err(Invalid));
        assert_eq!(check_proposed(&version(4, -1i64 as u64, 0)), Err(Invalid));
        assert_eq!(parse_proposed("4.0.2147483647"), Ok(version(4, 0, max)));
        assert_eq!(parse_proposed("4.0.2147483648"), Err(ArchiveRange));
        assert_eq!(parse_proposed("4611686018427387903.0.0"), Err(ArchiveRange));
    }

    /// OCaml prints with `%u.%u.%u`.
    #[test]
    fn to_string_as_ocaml() {
        assert_eq!(to_string(&version(4, 0, 1)), "4.0.1");
        assert_eq!(to_string(&of_string("004.000.010").unwrap()), "4.0.10");
    }
}
