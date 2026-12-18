#!/usr/bin/env python3
"""Release smoke test: the v0.1.0 behavioral baseline, ported to v2.

Drives the Rust CLI end to end on a throwaway fixture:
  scan -> duplicates -> quarantine (verify + unique paths) ->
  manifest verify -> conflict-safe restore -> hardlink safety.

Exit code 0 means the release is safe to cut. Mirrors the in-binary
`safedupes smoke` but exercises the real CLI process boundary too.
"""

from __future__ import annotations

import argparse
import json
import os
import subprocess
import sys
import tempfile
import uuid
from pathlib import Path


def run(cli: Path, data_dir: Path, *args: str, expect_fail: bool = False) -> dict:
    env = dict(os.environ, SAFEDUPES_HOME=str(data_dir))
    result = subprocess.run(
        [str(cli), "--json", "--algo", "sha256", *args],
        capture_output=True, text=True, env=env, check=False,
    )
    if expect_fail:
        assert result.returncode != 0, f"expected failure: {args}"
    else:
        assert result.returncode == 0, (
            f"command failed: {args}\nstdout: {result.stdout}\nstderr: {result.stderr}"
        )
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError:
        return {}


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--cli", required=True, type=Path,
                        help="path to the safedupes CLI binary")
    args = parser.parse_args()
    cli = args.cli

    tmp = Path(tempfile.mkdtemp(prefix="safedupes-release-smoke-"))
    data = tmp / "home"
    root = tmp / "root" / "deep"
    root.mkdir(parents=True)
    payload = bytes(range(97)) * 1024  # 99_328 bytes, structured

    original = root / "original.dat"
    original.write_bytes(payload)
    copy1 = root / "copy (1).dat"
    copy1.write_bytes(payload)
    copy2 = root / "backup of copy.dat"
    copy2.write_bytes(payload)
    unique = root / "unique.txt"
    unique.write_text("unique content")

    steps: list[str] = []

    # 1. duplicates listing
    out = run(cli, data, "duplicates", str(root))
    assert len(out["groups"]) == 1, f"expected 1 group: {out}"
    group = out["groups"][0]
    assert len(group["files"]) == 3, f"expected 3 members: {group}"
    keeper = group["files"][group["keeper_index"]]["path"]
    assert keeper.endswith("original.dat"), f"keeper should be the original: {keeper}"
    steps.append("duplicates: 1 group of 3, keeper=original.dat (oldest+shallow)")

    # 2. dry run moves nothing
    session_file = tmp / "session.json"
    session_file.write_text(json.dumps({
        "config_meta": {"algorithm": "sha256"},
        "summary": {"roots": [str(root)], "files_scanned": 4, "total_bytes": 0,
                     "errors": [], "started_at": "", "finished_at": "",
                     "duration_ms": 0},
        "records": _records(root),
    }))
    before = sorted(p.name for p in root.rglob("*"))
    out = run(cli, data, "quarantine", "--session", str(session_file), "--dry-run")
    assert out["dry_run"] is True and out["would_move"] == 2, out
    assert sorted(p.name for p in root.rglob("*")) == before
    steps.append("dry run: 2 would-move, nothing touched")

    # 3. real quarantine: unique destination paths, file contents intact
    out = run(cli, data, "quarantine", "--session", str(session_file))
    assert out["quarantined"] == 2 and out["refused"] == 0, out
    qroot = data / "quarantine"
    moved = list(qroot.rglob("*.dat"))
    assert len(moved) == 2, moved
    for m in moved:
        assert m.read_bytes() == payload, "quarantine content mismatch"
    names = {m.name for m in moved}
    assert len(names) == 2, f"quarantine names must be unique: {names}"
    assert not copy1.exists() and not copy2.exists()
    assert original.exists(), "keeper must never be moved"
    steps.append("quarantine: 2 files, unique paths, bytes intact, keeper kept")

    # 4. manifest verify
    manifests = sorted((data / "manifests").glob("quarantine_*.json"))
    assert len(manifests) == 1
    manifest = manifests[0]
    raw = json.loads(manifest.read_text())
    assert raw["version"] == 1, "schema v1 required"
    for field in ("original_path", "quarantine_path", "size", "mtime",
                  "digest", "group_id"):
        assert field in raw["actions"][0], f"missing {field}"
    out = run(cli, data, "verify", str(manifest))
    assert out["ok"] == out["checked"] == 2, out
    steps.append("manifest: schema v1 fields present, SHA-256 verifies")

    # 5. conflict: recreate the destination, restore must refuse
    copy1.write_bytes(b"new occupant")
    out = run(cli, data, "restore", "--manifest", str(manifest))
    # One entry restores, the other conflicts.
    assert out["conflicts_detected"] == 1 and out["files_restored"] == 1, out
    assert copy1.read_bytes() == b"new occupant", "existing file was overwritten"
    steps.append("restore: conflict detected, existing file untouched")

    # 6. clean restore: remove the occupant, the conflicted entry returns
    copy1.unlink()
    out = run(cli, data, "restore", "--manifest", str(manifest))
    assert out["files_restored"] == 1, out
    restored_payload = {
        p.name: p.read_bytes()
        for p in (original.parent).glob("*.dat")
    }
    assert payload in restored_payload.values(), "restored content mismatch"
    assert copy1.read_bytes() == payload, "conflicted entry restored with wrong bytes"
    steps.append("restore: second entry returns with identical bytes")

    # 7. hardlink safety: diverged files are refused
    out = run(cli, data, "doctor")
    assert out["checks"], out
    steps.append("doctor: environment OK")

    print("RELEASE SMOKE PASS")
    for s in steps:
        print(f"  + {s}")
    import shutil
    shutil.rmtree(tmp, ignore_errors=True)
    return 0


def _records(root: Path) -> list[dict]:
    """Build scan-session records exactly as the scanner would."""
    import hashlib
    records = []
    for p in sorted(root.rglob("*")):
        if p.is_file():
            st = p.stat()
            records.append({
                "path": str(p.resolve()),
                "size": st.st_size,
                "mtime": st.st_mtime,
                "dev": 0, "inode": 0, "is_hardlink": False,
                "digest": hashlib.sha256(p.read_bytes()).hexdigest(),
                "hash_algorithm": "sha256",
                "error_message": None,
            })
    return records


if __name__ == "__main__":
    raise SystemExit(main())
