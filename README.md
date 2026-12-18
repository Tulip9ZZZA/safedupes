<div align="center">

<img src="assets/safedupes-lockup.svg" alt="SafeDupes" width="420"/>

**Reclaim your disk. Keep your files safe. One binary, zero cloud.**

[![CI](https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml/badge.svg)](https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-3D5A80.svg)](LICENSE)
[![Platform](https://img.shields.io/badge/platform-linux%20%7C%20windows%20%7C%20macos-D95B2B)](README.md#platforms)
[![Safety](https://img.shields.io/badge/deletes%20files-never%2C%20quarantine%20only-142821.svg)](#the-safety-model)

</div>

---

SafeDupes is a local-first duplicate finder and disk reclamation suite,
rewritten in v2 from its Python/FastAPI alpha into a Rust workspace. It
finds byte-identical files and visually similar images, explains exactly
what it recommends keeping and why, and never deletes anything: every
reclaimed file moves into a reversible quarantine with a fsynced, atomic
JSON manifest you can restore from at any time.

<div align="center">
<img src="assets/safedupes-test-sheet.png" alt="SafeDupes mark at 16, 24 and 48 px, one-colour, reversed and icon" width="560"/>
</div>

## Screenshot

<div align="center">
<img src="docs/screenshot.png" alt="SafeDupes v2 desktop app" width="720"/>
</div>

Review-first desktop app: tabs for exact and similar groups, folder
picker, similarity sliders, and the promise printed where your cursor
goes: everything quarantines, nothing deletes.

## Why v2

| | v0.1.0 (Python) | v2 (Rust) |
| --- | --- | --- |
| Runtime | Python 3.12 + venv required | One native binary, no runtime |
| Hashing | ThreadPoolExecutor, GIL-bound | rayon-parallel, lock-free progress |
| Grouping digest | SHA-256 | BLAKE3 (fast), SHA-256 kept for manifests |
| Similar images | Not available | dHash + pHash + BK-tree clustering |
| UI | Flask web app | egui desktop app + headless CLI |
| Cleanup scope | Duplicates only | Duplicates, similar, large, old, hygiene, junk rules, hardlinks, snapshots, disk diagnostics |

Both versions share the same manifest schema (v1), so a manifest written by
one restores with the other.

## The safety model

Nothing here is marketing; it is enforced in code and covered by tests.

1. **Preview first.** Every command shows you what would happen before
   anything moves. The cleaner is preview-only until you pass `--apply`.
2. **Quarantine, never delete.** Files move to
   `~/.safedupes/quarantine/YYYY-MM-DD/<uuid8>_<name>` with a unique path
   that is never overwritten.
3. **Re-verify before every move.** Size, mtime and a full re-hash of the
   live file must still match the scan record. A file changed after the
   scan is refused, not moved.
4. **Atomic, fsynced manifests.** Each batch writes schema-v1 JSON via
   temp file, flush, fsync and atomic rename. Restore re-verifies every
   quarantined copy before touching anything.
5. **Restore never overwrites.** If the original path exists again, that
   is a conflict: reported, left alone, and your file stays quarantined
   for you to resolve.
6. **Symlinks are not followed** by default. Excluded directories are
   pruned before descent. All paths are treated as untrusted input.
7. **Offline.** Zero telemetry, zero API keys, zero network calls.

## Quick start

### Build

```bash
git clone https://github.com/Tulip9ZZZA/safedupes.git
cd safedupes
cargo build --release -p safedupes-cli
./target/release/safedupes --help
```

### Find duplicates

```bash
# Scan and list exact duplicate groups with the keeper and its reason
safedupes duplicates ~/Pictures ~/Downloads

# JSON for scripts
safedupes --json duplicates ~/Pictures

# Perceptually similar images (the v2 wedge)
safedupes similar --dhash 8 --phash 10 ~/Pictures
```

### Reclaim, reversibly

```bash
safedupes scan ~/Pictures --save pics          # persist a session
safedupes quarantine --session ~/.safedupes/sessions/pics.json --dry-run
safedupes quarantine --session ~/.safedupes/sessions/pics.json
safedupes verify ~/.safedupes/manifests/quarantine_*.json
safedupes restore --manifest ~/.safedupes/manifests/quarantine_*.json --dry-run
safedupes restore --manifest ~/.safedupes/manifests/quarantine_*.json
```

### More reclamation tools

```bash
safedupes large --min 500M ~          # big files
safedupes old --days 365 ~            # untouched for a year
safedupes hygiene ~                   # empty files/dirs, broken symlinks
safedupes clean                       # junk rules, PREVIEW ONLY
safedupes clean --apply               # matched junk goes to quarantine
safedupes hardlink --session ...      # opt-in same-FS dedup for power users
safedupes whyfull ~                   # why is my disk still full?
safedupes smoke                       # self-test the whole safety chain
```

### Desktop app

```bash
cargo run --release -p safedupes-app
```

Folder picker, non-blocking progress with cancel, thumbnail previews,
side-by-side similar review, Smart Select reasons, one-click reversible
quarantine and manifest restore. See [ADR 0001](docs/adr/0001-desktop-ui-framework.md)
for the egui decision.

## Benchmarks

Measured head to head against the Python v0.1.0 production pipeline on
identical duplicate-heavy fixtures (see [docs/benchmarks.md](docs/benchmarks.md)):

| Fixture | Python v0.1.0 | Rust v2 | Speedup |
| --- | --- | --- | --- |
| 780 MiB, 51 files | 0.48 s | 0.30 s | 1.6x |
| 2.9 GiB, 92 files | 1.62 s | 0.92 s | 1.8x |

## Platforms

| OS | Status | Notes |
| --- | --- | --- |
| Linux x86_64 | Primary | Tested here; GTK-free portal folder picker |
| Windows x86_64 | Primary | CI cross-build via `x86_64-pc-windows-msvc` |
| macOS | Supported | aarch64 + x86_64, unsigned |

Idle RAM target: under 80 MB for the desktop app; the CLI scales its
buffer pool to your `--threads` choice.

## Workspace layout

```
crates/
  safedupes-core/   scanner, hashing, grouping, perceptual, similar,
                    recommend, quarantine, manifests, findings, cleaner,
                    hardlink, snapshot, diagnostics, config, models, errors
  safedupes-cli/    headless CLI (scan, duplicates, similar, large, old,
                    hygiene, clean, quarantine, restore, verify, doctor,
                    hardlink, snapshot, whyfull, smoke)
  safedupes-app/    egui desktop review UI
```

Deep modules, narrow interfaces: the CLI and GUI touch the core only
through its public API.

## Development

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
safedupes smoke
```

Repo guardrails live in [AGENTS.md](AGENTS.md) and
[CODING_STANDARDS.md](CODING_STANDARDS.md); domain vocabulary is pinned in
[GLOSSARY.md](GLOSSARY.md). Architecture decisions are recorded under
[docs/adr/](docs/adr/).

## Security

Please read [SECURITY.md](SECURITY.md). In short: this tool moves files
only into quarantine and never phones home; report anything that behaves
otherwise.

## License

MIT. See [LICENSE](LICENSE).
