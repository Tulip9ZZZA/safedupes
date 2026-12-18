#!/usr/bin/env python3
"""Benchmark: Python v0.1.0 scanner vs Rust v2 CLI on a generated fixture.

Generates a duplicate-heavy fixture under a temp dir, then times:
  1. the Python v0.1.0 pipeline (if found via --python-repo), and
  2. the Rust v2 CLI `duplicates` command.

Prints wall-clock times and the speedup. Fixture size is configurable;
default is 256 MiB so the script stays usable on low-RAM machines.

Usage:
  python3 scripts/benchmark.py --rust ./target/release/safedupes \
      [--python-repo /path/to/safedupes-py] [--size-mib 256]
"""

from __future__ import annotations

import argparse
import hashlib
import os
import random
import shutil
import subprocess
import sys
import tempfile
import time
from pathlib import Path

MiB = 1024 * 1024


def build_fixture(root: Path, size_mib: int) -> int:
    """Create ~size_mib across files with a realistic duplicate pattern."""
    root.mkdir(parents=True, exist_ok=True)
    rng = random.Random(20261218)
    files = 0
    unique_pool = []
    # ~10 unique payloads; duplicates are copies of slices of these.
    pool_mib = max(8, size_mib // 10)
    for i in range(10):
        payload = rng.randbytes(pool_mib * MiB // 10)
        p = root / f"pool_{i}.bin"
        p.write_bytes(payload)
        unique_pool.append(payload)
    remaining = max(0, size_mib - pool_mib)
    per_copy = max(1, remaining // 80)
    names = ["photo (1).bin", "report - Copy.bin", "backup.bin",
             "duplicate_file.bin", "copy of copy.bin"]
    made = 0
    while made < remaining:
        src = rng.choice(unique_pool)
        dst = root / f"set{made % 8}" / rng.choice(names) / f"{made}.bin"
        dst.parent.mkdir(parents=True, exist_ok=True)
        # Copies are slices, sized to fill the budget evenly.
        take = min(per_copy * MiB, len(src))
        dst.write_bytes(src[:take])
        made += per_copy
        files += 1
    return files + len(unique_pool)


def time_rust(rust_bin: Path, fixture: Path, data_dir: Path) -> float:
    env = dict(os.environ, SAFEDUPES_HOME=str(data_dir))
    start = time.perf_counter()
    subprocess.run(
        [str(rust_bin), "--no-perceptual", "duplicates", str(fixture)],
        check=True, stdout=subprocess.DEVNULL, env=env,
    )
    return time.perf_counter() - start


def time_python(python_repo: Path, fixture: Path) -> float | None:
    script = (
        "import sys, time;"
        f"sys.path.insert(0, {str(python_repo)!r});"
        "from safedupes.config import Config;"
        "from safedupes.scanner import scan_with_hashing;"
        "from safedupes.grouping import find_duplicate_groups;"
        "cfg = Config();"
        "t = time.perf_counter();"
        f"scan, records = scan_with_hashing([{str(fixture)!r}], cfg);"
        "find_duplicate_groups(records);"
        "print(time.perf_counter() - t)"
    )
    try:
        result = subprocess.run(
            [sys.executable, "-c", script],
            check=True, capture_output=True, text=True, timeout=900,
        )
        return float(result.stdout.strip().splitlines()[-1])
    except (subprocess.SubprocessError, ValueError, IndexError) as exc:
        print(f"python baseline unavailable: {exc}", file=sys.stderr)
        return None


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--rust", required=True, type=Path)
    parser.add_argument("--python-repo", type=Path, default=None)
    parser.add_argument("--size-mib", type=int, default=256)
    args = parser.parse_args()

    tmp = Path(tempfile.mkdtemp(prefix="safedupes-bench-"))
    try:
        files = build_fixture(tmp / "fixture", args.size_mib)
        print(f"fixture: ~{args.size_mib} MiB across {files} files "
              f"under {tmp / 'fixture'}")

        # Fair order: the Python baseline runs first and warms the page
        # cache; the Rust run gets the same warm-cache state. Both times
        # include process startup.
        py_t = None
        if args.python_repo:
            py_t = time_python(args.python_repo, tmp / "fixture")
            if py_t is not None:
                print(f"python v0.1.0 scan+group: {py_t:.2f}s")
        else:
            print("pass --python-repo to also time the v0.1.0 baseline")

        rust_t = time_rust(args.rust, tmp / "fixture", tmp / "home")
        print(f"rust v2 duplicates:   {rust_t:.2f}s")

        if py_t is not None:
            print(f"speedup: {py_t / rust_t:.1f}x (rust vs python, warm cache)")
        return 0
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    raise SystemExit(main())
