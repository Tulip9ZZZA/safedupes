# Changelog

All notable changes to SafeDupes are documented here.
Format based on Keep a Changelog; versioning follows SemVer.

## [2.0.0] - 2026-12-18

The Python/FastAPI alpha was rebuilt as a Rust workspace. The safety model
carried over unchanged; everything else got faster, smaller or smarter.

### Added
- Perceptual similarity engine: aHash, dHash and pHash (32x32 DCT-II
  implemented in-tree), BK-tree Hamming clustering, adjustable dHash and
  pHash thresholds, SimilarGroup review in CLI and GUI.
- Desktop app (`safedupes-app`): egui/eframe UI with folder picker,
  non-blocking progress, cancel, thumbnails, keeper reasons, one-click
  reversible quarantine and restore (ADR 0001).
- Reclamation suites behind the same preview-then-quarantine seam:
  large files, old files, hygiene sweep (empty files, empty directories,
  broken symlinks), declarative junk cleaner rules with protected-path
  and live-process guardrails, opt-in same-FS hardlink replacement,
  scan snapshots with before/after deltas.
- "Why is my disk still full?" read-only diagnostic view: filesystem
  totals, reserved blocks, swap, page and hibernation files, trash,
  snapshot locations, biggest top-level items.
- `doctor` environment check, `verify` manifest audit, `smoke` end-to-end
  safety self-test in the CLI.
- Quick-signature pre-filter now samples head, middle and tail.
- Inode de-duplication during scans so hardlinked files count once.
- Overlapping-root warnings plus path de-duplication (v0.1.0 warned but
  double-counted).

### Changed
- Grouping digest defaults to BLAKE3; manifests always store SHA-256 and
  stay byte-compatible with v0.1.0 (schema v1).
- Hashing is rayon-parallel with lock-free progress snapshots; the GIL
  and the ThreadPoolExecutor are gone.
- Excluded directories are pruned before descent instead of being skipped
  after walking into them.
- Keeper recommendation gained a location penalty (Downloads, temp dirs)
  while keeping v0.1.0 ordering: errors, depth, mtime, canonical name.

### Removed
- Python runtime requirement, web UI, SQLite layer (session JSON files
  replace it), all cloud surface (there was none, now there cannot be).

### Security
- Pre-move verification re-hashes with the recorded algorithm instead of
  trusting size and mtime alone.
- Restore re-verifies quarantined copies with SHA-256 before publishing,
  and publishes via hardlink-then-unlink or a verified temp copy, so an
  existing destination can never be replaced.

## [0.1.0] - Python alpha

Initial release: chunked SHA-256 hashing with quick signature pre-filter,
explicit-root scanning with exclusions, two-phase grouping, keeper
recommendation, verified quarantine with fsynced manifests and
conflict-safe restore, Flask review UI, 40 passing tests.
