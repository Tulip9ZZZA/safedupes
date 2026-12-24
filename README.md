<a id="readme-top"></a>

<div align="center">

<a href="https://github.com/Tulip9ZZZA/safedupes">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/safedupes-lockup-dark.svg"/>
    <source media="(prefers-color-scheme: light)" srcset="assets/safedupes-lockup.svg"/>
    <img src="assets/safedupes-lockup.svg" alt="SafeDupes logo" width="420"/>
  </picture>
</a>

<h3>Local-first duplicate finder and disk cleaner in Rust</h3>

<p>
  Find byte-identical files and visually similar photos, see why each keeper is recommended,
  and reclaim disk space through a reversible quarantine. One native binary, zero cloud, zero permanent deletes.
</p>

<p>
  <a href="https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml"><img src="https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml/badge.svg" alt="CI status"/></a>
  <a href="https://github.com/Tulip9ZZZA/safedupes/releases/latest"><img src="https://img.shields.io/github/v/release/Tulip9ZZZA/safedupes?color=D95B2B&label=Release" alt="Latest release"/></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-3D5A80.svg" alt="MIT License"/></a>
  <a href="#platforms"><img src="https://img.shields.io/badge/Platform-Linux%20%7C%20Windows%20%7C%20macOS-D95B2B.svg" alt="Platforms"/></a>
  <a href="#the-safety-model"><img src="https://img.shields.io/badge/Deletes%20Files-Never%20(Quarantine%20Only)-142821.svg" alt="Quarantine Only"/></a>
  <img src="https://img.shields.io/badge/Rust-1.80%2B-142821.svg" alt="Rust 1.80+"/>
</p>

<p>
  <a href="https://github.com/Tulip9ZZZA/safedupes/releases"><strong>Download Release</strong></a>
  &middot;
  <a href="#quick-start">Quick Start</a>
  &middot;
  <a href="https://github.com/Tulip9ZZZA/safedupes/issues/new">Report Bug</a>
  &middot;
  <a href="https://github.com/Tulip9ZZZA/safedupes/issues/new">Request Feature</a>
</p>

</div>

<details>
  <summary>Table of Contents</summary>
  <ol>
    <li><a href="#about-safedupes">About SafeDupes</a></li>
    <li><a href="#desktop-app">Desktop App</a></li>
    <li><a href="#the-safety-model">The Safety Model</a></li>
    <li><a href="#quick-start">Quick Start</a></li>
    <li><a href="#usage">Usage</a></li>
    <li><a href="#benchmarks">Benchmarks</a></li>
    <li><a href="#platforms">Platforms</a></li>
    <li><a href="#architecture">Architecture</a></li>
    <li><a href="#contributing">Contributing</a></li>
    <li><a href="#license">License</a></li>
  </ol>
</details>

## About SafeDupes

SafeDupes v2 is a ground-up Rust rewrite of the original Python v0.1.0 alpha. It targets people who want their storage organized without risking family photos or project archives, including anyone running older hardware where Electron apps chew through RAM.

Every scan runs offline. Exact duplicates are matched by size and BLAKE3 digest; visually similar photos are clustered with perceptual hashes (dHash + pHash over a BK-tree). Before anything moves, SafeDupes explains which copy it recommends keeping and why, then moves non-keepers into a dated quarantine folder backed by an atomic JSON manifest.

### v0.1.0 (Python) vs v2 (Rust)

| Area | v0.1.0 (Python) | v2 (Rust) |
| --- | --- | --- |
| Distribution | Python 3.12 + virtual environment | Native installers (`.deb`, `.AppImage`, `.exe`, `.msi`, `.dmg`) + CLI |
| Parallel hashing | `ThreadPoolExecutor` (GIL-bound) | `rayon` work-stealing pool with lock-free progress |
| Grouping hash | SHA-256 | BLAKE3 for grouping, SHA-256 preserved for manifests |
| Similar images | None | dHash + pHash + BK-tree clustering |
| Interface | Local web server | Native `egui` desktop app + scriptable CLI (`--json`) |
| Extra tools | Exact duplicates only | Large files, old files, hygiene, junk rules, hardlinks, snapshots, `whyfull` |

Both versions share the schema-v1 manifest format, so a quarantine batch created by v0.1.0 restores cleanly under v2 and vice versa.

### Built With

![Rust](https://img.shields.io/badge/Rust-000000?style=flat&logo=rust&logoColor=white)
![egui](https://img.shields.io/badge/egui%20%2F%20eframe-3D5A80?style=flat)
![BLAKE3](https://img.shields.io/badge/BLAKE3-142821?style=flat)
![Rayon](https://img.shields.io/badge/Rayon-D95B2B?style=flat)
![cargo-packager](https://img.shields.io/badge/cargo--packager-3D5A80?style=flat)

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Desktop App

<div align="center">
  <img src="docs/screenshot.png" alt="SafeDupes desktop interface reviewing duplicate groups with Smart Select keepers and proportional reclaim bars" width="860"/>
</div>

The desktop app (`safedupes-app`) gives you a review-first workflow without needing the terminal:

- **Drag-and-drop or one-click folders**: drop folders from your file manager, use the native folder picker (`Ctrl+O`), paste paths with `~` expansion, or click quick-add chips for Pictures, Downloads, and Documents.
- **Warm Paper Light and Forest Ink Dark themes** built from the SafeDupes brand palette, switchable in one click with AA+ contrast in both modes.
- **Smart Select with per-group control**: inspect proportional space-savings bars, relative folder paths, plain-English keeper reasons, per-group include/skip checkboxes, and instant `Set as keeper` overrides.
- **Fast search, sorting, and image preview**: filter live (`Ctrl+F`), sort by largest savings, copy count, or filename, and open side-by-side image previews without blocking the UI thread.
- **Quarantine history and instant undo**: every quarantine shows an inline `Undo (Restore)` banner, and the built-in Quarantine history tab lets you inspect and restore any past batch with one click.
- **Native OS integration**: installs with app icons in Linux app menus, Windows Start Menu (with no console window), and macOS Applications.

See [ADR 0001](docs/adr/0001-desktop-ui-framework.md) for why `egui` was chosen over Electron and Tauri.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## The Safety Model

Every guarantee below is enforced in `safedupes-core` and covered by automated tests:

1. **Preview before action.** Scanning and cleaning default to read-only. `safedupes clean` prints matches without touching disk until you pass `--apply`.
2. **Quarantine only.** Files move to `~/.safedupes/quarantine/YYYY-MM-DD/<uuid8>_<name>` with a unique destination name so nothing is overwritten or permanently deleted.
3. **Pre-move verification.** Right before moving a file, SafeDupes re-checks its size, modification time, and content hash against the scan record. If the file changed after scanning, the move is refused.
4. **Atomic, fsynced manifests.** Every quarantine batch writes a schema-v1 JSON manifest via temporary file, flush, `fsync`, and atomic rename.
5. **Conflict-safe restore.** Restoring re-verifies each quarantined file first. If another file now occupies the original path, SafeDupes reports the conflict and leaves both files untouched.
6. **Safe traversal.** Symlinks are not followed by default, and excluded folders are pruned before descent.
7. **100% offline.** No telemetry, no accounts, no network calls.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Quick Start

### Option 1: Download the Installer (Recommended for most users)

Download the native installer for your OS from [GitHub Releases](https://github.com/Tulip9ZZZA/safedupes/releases) - no Rust toolchain required. Each installer bundles both `SafeDupes` (desktop app with icon) and the `safedupes` CLI.

- **Linux (Ubuntu / Debian / Mint):** Download `safedupes-app_*_amd64.deb` -> double-click to install (or run `sudo apt install ./safedupes-app_*_amd64.deb`). Both **SafeDupes** (in your app menu with its icon) and the `safedupes` CLI (`/usr/bin/safedupes`, ready on `PATH`) are installed automatically.
- **Linux (Fedora / Arch / other distros):** Download `safedupes-app_*_x86_64.AppImage`, make it executable, and run it:
  ```bash
  chmod +x safedupes-app_*_x86_64.AppImage
  ./safedupes-app_*_x86_64.AppImage
  ```
  *(Note: the AppImage runs the desktop GUI directly without adding `safedupes` to `PATH`. For CLI access on non-Debian distros, use Option 2 below.)*
- **Windows (`x86_64`):** Download `safedupes-app_*_x64-setup.exe` (recommended) or `safedupes-app_*_x64_en-US.msi` -> double-click to install into the Start Menu with the app icon and no console window. Because the installer is unsigned, Windows SmartScreen may show a one-time warning; click **More info -> Run anyway**.
  *(The bundled `safedupes.exe` CLI lives inside the install folder - `%LOCALAPPDATA%\SafeDupes\` for the `.exe` installer or `C:\Program Files\SafeDupes\` for the `.msi` - add that folder to your Windows `PATH` if you want to run `safedupes` from any terminal.)*
- **macOS (Apple Silicon `aarch64`):** Download `SafeDupes_*_aarch64.dmg` -> drag **SafeDupes** into **Applications**. Because the app is unsigned, clear the Gatekeeper quarantine flag once before first launch:
  ```bash
  xattr -dr com.apple.quarantine /Applications/SafeDupes.app
  ```
  To also use the bundled `safedupes` CLI from Terminal, link it into `/usr/local/bin` once:
  ```bash
  sudo ln -sf /Applications/SafeDupes.app/Contents/MacOS/safedupes /usr/local/bin/safedupes
  ```
  *(Intel Mac `x86_64` users can install from source with Option 2 below.)*

### Option 2: Install with Cargo (Rust users)

Install both binaries directly into `~/.cargo/bin` (already on your `PATH`):

```bash
cargo install --git https://github.com/Tulip9ZZZA/safedupes safedupes-cli safedupes-app
```

### Option 3: Build from Source (Contributors)

**Prerequisites:** Rust `1.80+` ([rustup.rs](https://rustup.rs)) and a C linker (`sudo apt install build-essential` on Ubuntu/Debian, Xcode Command Line Tools on macOS, or Visual Studio C++ Build Tools on Windows). The first `--release` build takes ~1-3 minutes due to LTO; use `cargo run` for faster iteration during development.

```bash
git clone https://github.com/Tulip9ZZZA/safedupes.git
cd safedupes
cargo build --release
```

To place both binaries on your `PATH`:

```bash
cargo install --path crates/safedupes-cli
cargo install --path crates/safedupes-app
```

### Verify your install (10 seconds)

- **Desktop app:** Open **SafeDupes** from your app menu / Start Menu / Applications, pick or drop a folder, and click **Scan**.
- **CLI (once `safedupes` is on your `PATH`):**
  ```bash
  safedupes smoke
  ```
  Seeing `SMOKE PASS` confirms the binary is on your `PATH` and the scan -> quarantine -> verify -> restore chain is healthy.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Usage

### Find exact duplicates and similar photos

```bash
# List exact duplicate groups with the recommended keeper and reason
safedupes duplicates ~/Pictures ~/Downloads

# Machine-readable JSON output for scripts
safedupes --json duplicates ~/Pictures

# Cluster visually similar photos by perceptual hash distance
safedupes similar --dhash 8 --phash 10 ~/Pictures
```

### Quarantine and restore

```bash
# 1. Save a scan session
safedupes scan ~/Pictures --save pics

# 2. Preview what would move, then quarantine non-keepers
safedupes quarantine --session ~/.safedupes/sessions/pics.json --dry-run
safedupes quarantine --session ~/.safedupes/sessions/pics.json

# 3. Verify the manifest on disk
safedupes verify ~/.safedupes/manifests/quarantine_*.json

# 4. Restore everything cleanly if you change your mind
safedupes restore --manifest ~/.safedupes/manifests/quarantine_*.json --dry-run
safedupes restore --manifest ~/.safedupes/manifests/quarantine_*.json
```

### Disk reclamation utilities

```bash
safedupes large --min 500M ~          # Find large files
safedupes old --days 365 ~            # Find files untouched for a year
safedupes hygiene ~                   # Empty files, empty folders, broken symlinks
safedupes clean                       # Preview junk-rule matches (read-only)
safedupes clean --apply               # Quarantine matched junk
safedupes hardlink --session ...      # Opt-in same-filesystem deduplication
safedupes whyfull ~                   # Breakdown of what is filling your disk
safedupes smoke                       # End-to-end safety chain self-test
```

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Benchmarks

Measured head-to-head against Python v0.1.0 on identical duplicate-heavy fixtures (full methodology in [docs/benchmarks.md](docs/benchmarks.md)):

| Fixture | Python v0.1.0 | Rust v2 | Speedup |
| --- | --- | --- | --- |
| 780 MiB, 51 files | 0.48 s | 0.30 s | 1.6x |
| 2.9 GiB, 92 files | 1.62 s | 0.92 s | 1.8x |

Target memory footprint for `safedupes-app` at idle is under 80 MB. The CLI scales worker threads via `--threads`.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Platforms

| OS | Status | Notes |
| --- | --- | --- |
| Linux `x86_64` | Primary | `.deb` (menu icon) and `.AppImage`; native XDG portal folder picker (no GTK dependency) |
| Windows `x86_64` | Primary | `.exe` (NSIS) and `.msi` (WiX) installers with embedded icon and no console window |
| macOS `aarch64` | Supported | `.dmg` drag-to-Applications bundle with `.icns` icon (unsigned) |

Linux folder picking uses `xdg-desktop-portal` (included by default on GNOME, KDE, and Ubuntu). On minimal window managers without a portal daemon, drag and drop folders directly into the window instead.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Architecture

```text
crates/
  safedupes-core/   scanner, hashing, grouping, perceptual, similar,
                    recommend, quarantine, manifests, findings, cleaner,
                    hardlink, snapshot, diagnostics, config, models, errors
  safedupes-cli/    headless CLI (15 subcommands + --json mode)
  safedupes-app/    native egui desktop UI, Dark/Light theme, Windows icon build.rs
assets/             app icons (.png, .svg, .ico, .icns) and dark/light README lockups
Packager.toml       cargo-packager config (.deb, .AppImage, .exe, .msi, .dmg)
```

The CLI and desktop app talk to `safedupes-core` strictly through its public API. See [GLOSSARY.md](GLOSSARY.md), [CODING_STANDARDS.md](CODING_STANDARDS.md), and [docs/adr/](docs/adr/) for design conventions.

<p align="right">(<a href="#readme-top">back to top</a>)</p>

## Contributing

Pull requests are welcome. Before opening a PR, run the full check suite:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p safedupes-cli -- smoke
```

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [SECURITY.md](SECURITY.md) for guidelines and security reporting.

## License

Distributed under the MIT License. See [LICENSE](LICENSE) for details.

<p align="right">(<a href="#readme-top">back to top</a>)</p>
