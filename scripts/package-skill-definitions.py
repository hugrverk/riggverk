#!/usr/bin/env python3
"""Wrap a reviewed JSON payload and the detached Tauri signature without re-encoding payload bytes."""

import argparse
import base64
import binascii
import json
from pathlib import Path
import re


def package(payload: bytes, signature: bytes) -> bytes:
    if len(payload) > 96 * 1024 or len(signature) > 4096:
        raise ValueError("File too large")
    text = payload.decode("utf-8")
    fields = json.loads(text)
    if not isinstance(fields, dict) or set(fields) != {"format", "revision", "sha256"}:
        raise ValueError("Unexpected fields")
    if fields["format"] != "riggverk-skill-hashes/v1":
        raise ValueError("Unsupported format")
    revision = fields["revision"]
    if type(revision) is not int or not 1 <= revision <= 0xFFFFFFFF:
        raise ValueError("Expected a positive integer revision")
    hashes = fields["sha256"]
    if not isinstance(hashes, list) or len(hashes) > 1024 or not all(
        isinstance(h, str) and re.fullmatch("[0-9a-f]{64}", h) for h in hashes
    ) or len(set(hashes)) != len(hashes):
        raise ValueError("Expected up to 1024 distinct lowercase SHA-256 values")
    signed = signature.decode("ascii").strip()
    # Packaging sanity check only. The app verifies the actual signature and trusted comment.
    lines = base64.b64decode(signed, validate=True).decode("utf-8").splitlines()
    if len(lines) != 4 or f"version:0.0.{revision}" not in lines[2].split("\t"):
        raise ValueError("Expected the Tauri signature version for this revision")
    envelope = json.dumps({"payload": text, "signature": signed}, separators=(",", ":")).encode()
    if len(envelope) > 96 * 1024:
        raise ValueError("Packaged file exceeds 96 KiB")
    return envelope


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("payload", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    try:
        envelope = package(args.payload.read_bytes(), Path(str(args.payload) + ".sig").read_bytes())
        with args.output.open("xb") as file:
            file.write(envelope)
    except (OSError, ValueError, binascii.Error):
        parser.error("Check the signed input, version, size and output location. Use a new output file.")


if __name__ == "__main__":
    main()
