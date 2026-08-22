<p align="center">
  <img src="assets/safedupes-mark.svg" width="92" alt="SafeDupes offset archival file-tab logo" />
</p>

<h1 align="center">SafeDupes</h1>

<p align="center"><strong>Reclaim storage without losing control of your files.</strong></p>

<p align="center">
  <a href="https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml"><img src="https://github.com/Tulip9ZZZA/safedupes/actions/workflows/ci.yml/badge.svg" alt="Quality workflow status" /></a>
  <a href="https://www.python.org/downloads/"><img src="https://img.shields.io/badge/Python-3.12%2B-3776AB?logo=python&logoColor=white" alt="Python 3.12 or later" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2ea44f" alt="MIT License" /></a>
</p>

**SafeDupes** is a local-first Python application for people whose Downloads folders, project archives, backups, and external drives contain copies they do not trust themselves to remove. It finds **exact** duplicates with SHA-256 verification, explains the evidence, recommends a keeper, and moves only reviewed extra copies into a reversible quarantine.

It runs on your machine. The core product needs **no API key, cloud account, AI service, or internet connection**.

## What it does

| Capability | What it means in practice |
| --- | --- |
| Exact duplicate detection | Identifies matching file contents, not merely similar filenames such as `Gamelofi (1).mp3`. |
| Evidence before action | Shows file paths, byte counts, SHA-256 fingerprints, and a keeper recommendation. |
| Preview-first quarantine | Reports what would move by default; only `--execute` moves reviewed copies. |
| Reversible recovery | Writes a manifest for every executed quarantine so files can be restored later. |
| No-overwrite restore | Existing files at a restore destination are conflicts, never overwritten. |
| Friendly local UI | Includes the Archive Control Room browser interface for people who do not want to use terminal commands. |

## The safety model

SafeDupes does not delete files in the normal workflow. It follows this path:

```text
Select folders → scan and hash → review exact duplicate evidence
→ preview a quarantine → execute only when approved → restore from a manifest if needed
```

Before a file moves, SafeDupes checks that its size, modification time, and SHA-256 digest still match the scan record. A changed, missing, or conflicting file is reported and left alone.

> **Important:** Keep a normal backup for important files. SafeDupes is designed to reduce risk, not replace a backup strategy.

## Quick start

SafeDupes requires **Python 3.12 or later**.

```bash
git clone https://github.com/Tulip9ZZZA/safedupes.git
cd safedupes

python -m venv .venv
source .venv/bin/activate  # Windows: .venv\Scripts\activate
python -m pip install -e ".[dev]"
```

Run a safe configuration check:

```bash
safedupes doctor
```

## Use the command line

Start by scanning only folders you explicitly choose. A scan reads metadata and hashes files; it does not move or delete anything.

```bash
safedupes scan ~/Downloads ~/Documents
safedupes groups
safedupes report --format table
```

When you see a group you have reviewed, preview the quarantine action first:

```bash
safedupes quarantine GROUP_ID --keep /path/to/the-copy-you-want-to-keep
```

Only after reviewing the preview should you execute it:

```bash
safedupes quarantine GROUP_ID --keep /path/to/the-copy-you-want-to-keep --execute
```

Every executed action produces a local manifest. Preview or restore it like this:

```bash
safedupes restore ~/.safedupes/manifests/quarantine_YYYYMMDD_HHMMSS_XXXXXXXX.json
safedupes restore ~/.safedupes/manifests/quarantine_YYYYMMDD_HHMMSS_XXXXXXXX.json --execute
```

Existing restore destinations are skipped and reported as conflicts. SafeDupes never overwrites them.

## Use the friendly interface

If you prefer not to use commands, start the localhost-only interface:

```bash
safedupes web
```

Then open [http://127.0.0.1:8000](http://127.0.0.1:8000). The **Archive Control Room** guides you through five clear stages: Overview, Scan Archive, Duplicate Evidence, Quarantine, and Restore Log. Its deep ink-green rail, archive-blue structure, mineral workspace, and signal-orange recovery cues are intentional visual signals—not a generic dashboard theme.

## How it works

```mermaid
flowchart LR
    A[Selected local folders] --> B[Size grouping]
    B --> C[Chunked SHA-256 hashing]
    C --> D[Exact duplicate groups]
    D --> E[Keeper recommendation]
    E --> F[Preview]
    F --> G[Manifest-backed quarantine]
    G --> H[Conflict-safe restore]
```

The scanner uses bounded parallel hashing and chunked reads to avoid loading large files into memory. Scan records, groups, and audit history stay in a local SQLite database.

## Project map

```text
safedupes/
├── scanner.py          # Local filesystem traversal and bounded hashing work
├── grouping.py         # Size and digest grouping for exact duplicates
├── recommendations.py  # Keeper recommendation rules
├── database.py         # Local SQLite persistence
├── quarantine.py       # Preview and non-overwriting file movement
├── manifests.py        # Durable manifests and conflict-safe restore
├── cli.py              # Typer command-line interface
├── web.py              # FastAPI routes for the local interface
├── templates/          # Server-rendered Archive Control Room pages
└── static/             # Interface styles, logo, and focused browser behavior
```

## Configuration

All settings are optional and local. None are API keys or secrets.

| Variable | Default | Purpose |
| --- | --- | --- |
| `SAFEDUPES_DATABASE_PATH` | `~/.safedupes/safedupes.db` | Local SQLite database path |
| `SAFEDUPES_QUARANTINE_ROOT` | `~/.safedupes/quarantine` | Local quarantine directory |
| `SAFEDUPES_HASH_CHUNK_SIZE` | `1048576` | Bytes read per hashing chunk |
| `SAFEDUPES_MAX_WORKERS` | `4` | Maximum parallel hash workers |
| `SAFEDUPES_WEB_HOST` | `127.0.0.1` | Local interface bind address |
| `SAFEDUPES_WEB_PORT` | `8000` | Local interface port |

## Quality checks

The project includes automated checks for formatting, linting, typing, tests, and package builds.

```bash
ruff format --check .
ruff check .
mypy safedupes
pytest -q
python -m build
PYTHONPATH=. python scripts/release_smoke.py
```

The release smoke test uses only a temporary directory and verifies preview, quarantine, manifest creation, restore-conflict protection, and restore.

## Scope and limitations

SafeDupes is intentionally a local, exact-duplicate tool. It does not yet find visually similar images, semantically similar documents, cloud-drive duplicates, or near-duplicate media. It does not automatically delete files, monitor folders continuously, or provide cross-device synchronization.

## Contributing and security

Contributions are welcome. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the actual development workflow and quality requirements. Read [SECURITY.md](SECURITY.md) before reporting a vulnerability; the maintainer must configure the private contact placeholder before treating this repository as a stable public release.

## License

SafeDupes is distributed under the [MIT License](LICENSE).
