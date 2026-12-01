#!/usr/bin/env python3
"""Check saved reports with OCaml's full delegation verifier.

No uptime requests are sent. --check-http-signatures additionally uses OCaml's
legacy Schnorr verifier: delegation_verify itself checks the blockchain proof,
work proof and fee/submitter SOK, not the outer signature.
The reference may fetch public verification keys and genesis data at startup.
Use a private TMPDIR and MINA_PROFILE matching --network.
"""

import argparse
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time

from verify_full_proof import RESULT_FIELDS


SOK_REJECTION = "proof's sok message digest does not match the sok message"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--reports", type=Path, required=True)
    parser.add_argument("--inspect", type=Path, required=True)
    parser.add_argument("--verifier", type=Path, required=True)
    parser.add_argument("--config", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--network", choices=("mainnet", "devnet"), default="devnet")
    parser.add_argument("--expect-sok-rejection", action="store_true")
    parser.add_argument("--check-http-signatures", action="store_true")
    args = parser.parse_args()
    assert os.environ.get("MINA_PROFILE") == args.network, "MINA_PROFILE/network mismatch"
    signature_kind = "mainnet" if args.network == "mainnet" else "testnet"
    assert os.environ.get("TMPDIR") and Path(os.environ["TMPDIR"]).is_dir()
    args.output.mkdir(parents=True, exist_ok=False)
    inputs, decoded, expected_blocks = [], [], {}
    for path in sorted(args.reports.glob("*.json")):
        raw = path.read_bytes()
        request = json.loads(raw)
        assert request["version"] == 1
        inspect_command = [str(args.inspect.resolve()), str(path.resolve())]
        # Preserve the original decoder interface for existing devnet tools.
        # Mainnet requires the decoder with explicit signature-kind support.
        if args.network == "mainnet":
            inspect_command.extend(("--signature-kind", signature_kind))
        inspection = json.loads(subprocess.check_output(inspect_command, timeout=120))
        assert inspection["block_roundtrip_exact"]
        if args.check_http_signatures:
            assert inspection["http_signature_valid"]
        work = inspection["snark_work"]
        if work is not None:
            assert work["roundtrip_exact"]
            if not args.expect_sok_rejection:
                assert work["target_matches_block"]
                assert work["sok_matches"]
        decoded.append({"case": path.name, "request_sha256": hashlib.sha256(raw).hexdigest(),
                        **inspection})
        inputs.append({"case": path.name, "submitted_at": request["data"]["created_at"],
                       "block_hash": inspection["state_hash"],
                       "raw_block": request["data"]["block"],
                       "snark_work": request["data"].get("snark_work"),
                       "submitter": request["submitter"],
                       **{field: "NOT_VALIDATED" for field in RESULT_FIELDS}})
        expected_blocks[path.name] = (inspection["state_hash"], inspection["height"])
    assert inputs, "no reports"
    (args.output / "decoded.json").write_text(json.dumps(decoded, indent=2) + "\n")
    payload = (json.dumps(inputs) + "\n").encode()
    (args.output / "input.json").write_bytes(payload)
    started = time.time()
    with (args.output / "stdout.jsonl").open("wb") as stdout, (args.output / "stderr.log").open("wb") as stderr:
        process = subprocess.run([str(args.verifier.resolve()), "stdin", "--signature-kind", signature_kind,
                                  "--config-file", str(args.config.resolve())], input=payload,
                                 stdout=stdout, stderr=stderr, timeout=1800, check=False)
    results = []
    for line in (args.output / "stdout.jsonl").read_text().splitlines():
        try:
            result = json.loads(line)
        except json.JSONDecodeError:
            continue
        if "case" in result:
            results.append({key: value for key, value in result.items()
                            if key not in ("raw_block", "snark_work")})
    evidence = {"validation_enabled": True, "network": args.network, "signature_kind": signature_kind,
                "http_signatures_checked": args.check_http_signatures, "exit_code": process.returncode,
                "started_at_unix": started, "elapsed_seconds": time.time() - started,
                "verifier_sha256": hashlib.sha256(args.verifier.read_bytes()).hexdigest(),
                "config_sha256": hashlib.sha256(args.config.read_bytes()).hexdigest(),
                "input_sha256": hashlib.sha256(payload).hexdigest(), "results": results}
    (args.output / "results.json").write_text(json.dumps(evidence, indent=2) + "\n")
    assert process.returncode == 0
    assert sorted(r["case"] for r in results) == sorted(r["case"] for r in inputs)
    for result in results:
        assert all(result[key] != "NOT_VALIDATED" for key in RESULT_FIELDS)
        if args.expect_sok_rejection:
            assert result["validation_error"] == SOK_REJECTION
            assert result["state_hash"] is None
        else:
            assert result["validation_error"] is None
            assert result["verified"] is True
            expected_hash, expected_height = expected_blocks[result["case"]]
            assert result["state_hash"] == result["block_hash"] == expected_hash
            assert result["height"] == expected_height
            assert isinstance(result["height"], int) and result["height"] > 0
        print(result["case"], result["validation_error"] or "ACCEPTED")


if __name__ == "__main__":
    main()
