# Contributing to SafeDupes

Thank you for considering contributing to SafeDupes. This project carries
people's files, so contributions are reviewed with the safety model first
in mind.

## Getting started

1. Fork the repository and create a feature branch.
2. Install a stable Rust toolchain (1.80 or newer, `rustup` recommended).
3. Build and test:

```bash
cargo build --workspace
cargo test --workspace
cargo run -p safedupes-cli -- smoke
```

## Development workflow

### Before coding

- Check existing issues and pull requests.
- Discuss major changes in an issue first, especially anything touching
  quarantine, manifests, restore or the cleaner guardrails.
- Read `GLOSSARY.md` and `CODING_STANDARDS.md`; use the pinned vocabulary.

### Coding standards

- `cargo fmt` formatting, zero clippy warnings (`-D warnings`).
- No `unsafe` without an ADR; no `unwrap()` on file operations outside
  tests.
- Deep modules, narrow interfaces: the CLI and GUI consume
  `safedupes-core` only through its public API.
- Safety-relevant failures must be loud. A failed hash is never an empty
  digest, a skipped verification is never a success.

### Tests

- New behavior needs tests that fail without it.
- Safety changes need a regression test named after the guarantee, for
  example `restore_never_overwrites_existing_destination`.
- Filesystem tests build fixtures under `std::env::temp_dir()` and never
  write to `$HOME`.

### Commit and pull request checklist

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p safedupes-cli -- smoke
```

- Describe what changed and why; link the issue.
- Note any ADR you added or updated.
- If you touched the logo or brand assets, regenerate them with
  `python3 scripts/make_logo.py` instead of editing SVGs by hand.

## Reporting security issues

See [SECURITY.md](SECURITY.md). Please do not open public issues for
safety-model violations.

## License

By contributing you agree that your contributions are licensed under the
MIT License.
