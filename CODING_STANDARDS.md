# Coding standards

Rust conventions for this workspace. These exist because deviations
caused real bugs during development.

## Style

- `cargo fmt` is law; do not hand-format.
- No `unsafe` outside `diagnostics.rs` (statvfs) without an ADR and a
  justification comment at the call site.
- No `unwrap()` or `expect()` on file or network operations. Tests may
  unwrap; library code returns `CoreResult` or handles the error.
- No `unwrap_or_default()` that silently swallows a safety-relevant
  failure (a failed hash is not an empty digest).
- Error messages: lowercase start, name the path, say what to do.

## Safety-critical code (quarantine, manifests, restore, cleaner)

- Every move is verify-then-act; verification reads the live file, not
  the session record alone.
- Publish-without-overwrite: hardlink-then-unlink, or a verified temp
  copy published by hardlink. Never `rename` over an existing path.
- Temp files always carry the `safedupes_` prefix and are always cleaned
  up, including on error paths.
- fsync before atomic rename for anything durable (manifests, snapshots,
  sessions).
- The cleaner refuses protected prefixes and live-process files even if
  a user rule names them explicitly.

## Modules

- Deep modules with narrow surfaces: a module owns its invariants; the
  rest of the workspace sees types and functions, not internals.
- No speculative abstraction. Two concrete uses before any generic.
- Config flows down as `&Config`; nothing reads globals mid-function
  except `Config::data_dir()` at construction time.

## Tests

- Unit tests live next to the code, integration tests in `tests/`.
- Every test that touches the filesystem builds its own fixture under
  `std::env::temp_dir()` and never touches `$HOME`.
- Safety tests read like the guarantee: `restore_never_overwrites_...`,
  `quarantine_refuses_changed_file`.
- Benchmarks are scripts (`scripts/benchmark.py`), not assertions.

## Documentation

- Every public item: one sentence of "what", one of "why" when it is not
  obvious.
- Comments explain invariants and history (for example "mirrors v0.1.0"),
  never narrate the obvious.
- No em-dashes or en-dashes anywhere. Hyphens only.
