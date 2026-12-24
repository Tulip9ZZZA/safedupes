# Changelog

All notable changes to SafeDupes are documented here.
Format based on Keep a Changelog; versioning follows SemVer.

## [2.1.2] - 2026-12-24

### Fixed
- Center the empty-state Goal Gradient rail and live scanning card cleanly at wide and maximized viewports.
- Replace the default thick `SidePanel` separator gap with a crisp 1px hairline border in both Warm Paper Light and Forest Ink Dark themes.
- Updated `docs/screenshot.png` with a privacy-redacted live duplicate review capture.

## [2.1.1] - 2026-12-24

### Fixed
- Pin Linux release builds in CI to `ubuntu-22.04` (GLIBC 2.35) instead of `ubuntu-latest` (GLIBC 2.43), so the `.deb` and `.AppImage` run cleanly on Linux Mint 21/22, Ubuntu 22.04/24.04 LTS, Debian 12+, and other Linux distributions without `GLIBC_2.43 not found`.

## [2.1.0] - 2026-12-24

Major desktop UI/UX craft upgrade and cross-platform release fixes.

### Added
- Built-in **Quarantine history** tab in `safedupes-app` to inspect and restore any past manifest batch with one click.
- Inline **Undo (Restore)** confirmation banner after quarantining files (Peak-End reversible action feedback).
- Per-group include/skip selection checkboxes and proportional reclaim meters on every duplicate and similar group.
- Side-by-side image preview lightbox (`Preview` / click thumbnail) with keeper override directly in the inspector.
- Group sorting (`Largest savings`, `Most copies`, `Name A-Z`), match counters, inline search clear, and an explicit empty-filter recovery state.
- Background asynchronous thumbnail decoding so large image libraries never stall the UI thread.
- Quick-add chips for common OS folders (Pictures, Downloads, Documents), `~` expansion and quote-stripping on manual folder input, reveal-in-folder action per file, and keyboard shortcuts (`Ctrl+O`, `Ctrl+Enter`/`F5`, `Ctrl+F`, `Ctrl+Z`, `Esc`).
- Custom vector icon painter in `safedupes-app` replacing ASCII chevrons and close markers.

### Changed
- Aligned Light mode to the brand Warm Paper (`#F7F5F0`) palette and Dark mode to Forest Ink (`#0D1613`), enforcing Signal Orange scarcity for the single active primary CTA.
- Tucked similarity thresholds behind a collapsible **Scan options** disclosure so first-run onboarding stays calm and clear.
- Updated `README.md` Quick Start with exact release asset filenames and per-OS CLI `PATH` notes.

### Fixed
- Linux CI AppImage packaging failure caused by `cargo-packager` caching `AppRun-x86_64` with mode `0744` instead of `0755`, which previously blocked both `.deb` and `.AppImage` release uploads.
- `Config::data_dir()` on Windows now falls back to `%USERPROFILE%\.safedupes` when `$HOME` is unset, preventing writes to read-only install directories.
- Non-blocking quarantine progress state (`quarantining`) preventing accidental duplicate clicks while files move.

## [2.0.1] - 2026-12-19

### Added
- Native installers via `cargo-packager` (`Packager.toml`), embedded Windows `.ico` resource via `build.rs`, and `windows_subsystem = "windows"` to suppress the console window on Windows release builds.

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
