# Security Policy

SafeDupes is a filesystem tool that moves files. That is a serious
responsibility, so the safety promises are part of the security surface.

## Supported versions

| Version | Supported |
| --- | --- |
| 2.x (Rust workspace) | Yes |
| 0.1.0 (Python alpha, `legacy-python/` archive) | Best effort only |

## Safety guarantees to watch

The codebase must always uphold:

1. Files are moved only into the quarantine tree, never deleted.
2. Quarantine and restore paths are unique and never overwrite.
3. Pre-move verification (size, mtime, full digest) cannot be skipped by
   any flag.
4. Restore reports conflicts instead of replacing existing files.
5. Manifests are written atomically (temp + fsync + rename) and schema v1
   stays backward compatible.
6. No network access, no telemetry, no auto-updaters.

If you find any behavior that breaks one of these guarantees, that is a
security bug.

## Reporting a vulnerability

The GitHub Security Advisories feature ("Report a vulnerability" on the
Security tab) is the preferred channel; it is private and reaches the
maintainer directly.

Note to repository owner: the v0.1.0 SECURITY.md contained a placeholder
contact address (`security-contact-to-be-configured@example.invalid`) that
was never filled in. Replace this section's reporting paragraph with a real
contact address of your choice when you publish v2. No address is invented
here on your behalf.

## Scope

- In scope: the Rust workspace (`crates/`), manifest schema compatibility,
  quarantine and restore behavior, cleaner guardrails, CLI argument
  handling with untrusted paths.
- Out of scope: vulnerabilities in the archived Python alpha, denial of
  service by scanning deliberately hostile filesystems (still fix it, but
  as a robustness bug).
