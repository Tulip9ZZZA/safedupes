# Changelog

All notable SafeDupes changes are documented here. The project follows the spirit of [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and uses semantic versioning once it reaches a stable public release.

## Unreleased

### Added

- Web-route coverage for the local health endpoint, dashboard, and invalid scan-path response.
- Integration coverage for changed-file refusal, destination-conflict protection, and safe database root decoding.
- A GitHub Actions quality workflow covering formatting, linting, static typing, tests, and packaging.

### Changed

- Quarantine manifests now use the configured local manifest root and are written through a synced temporary file before atomic publication.
- Restore no longer exposes an overwrite option. Existing destination files are always reported as conflicts and left untouched.
- Persisted scan roots use JSON rather than executable Python representations.

### Fixed

- The CLI now uses `--execute` correctly; without it, quarantine and restore remain previews.
- The web interface now uses supported FastAPI dependency and template response patterns.
