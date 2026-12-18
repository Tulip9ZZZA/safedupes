# AGENTS.md

Working agreements for humans and AI agents touching this repository.

## Prime directives

1. Never weaken a safety check to make a test or build pass. The safety
   invariants (pre-move verification, no-overwrite quarantine, conflict
   safe restore, fsynced manifests) are load-bearing.
2. Read `GLOSSARY.md` before naming anything. One concept, one term.
3. Zero em-dashes and en-dashes in docs, ADRs, comments and UI copy.
4. Every safety behavior change ships with a regression test that fails
   without it.

## Workflow

1. Reproduce or specify first: a bug report needs a red test, a feature
   needs a spec line in the ticket.
2. Vertical slices: scanner, hashing, grouping, quarantine, manifest and
   UI for one user-visible capability at a time.
3. Consume `safedupes-core` only through its public API. If the CLI or
   GUI reaches into private internals, fix the interface instead.
4. Any hard-to-reverse decision (dependency, schema, format) gets an ADR
   under `docs/adr/` before the code lands.

## Verification before every push

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p safedupes-cli -- smoke
```

All four must pass. No exceptions, no "it works on my machine".

## Review checklist

- Are new file operations going through quarantine? Direct deletes or
  unverified moves are rejected in review.
- Are new paths treated as untrusted input (no shell-outs, no
  string-concatenated commands)?
- Do new UI strings avoid blaming the user and explain the "why"?
- Are new concepts in `GLOSSARY.md`?
- Does the benchmark still hold up if `scripts/benchmark.py` runs?
