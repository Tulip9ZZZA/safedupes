# SafeDupes Release Report

## Delivery status

SafeDupes is delivered as a **Python-first, local-only alpha release**. It is ready to be demonstrated, reviewed, and published as an early open-source project after the maintainer configures their own GitHub remote and private security contact.

## What was repaired

The release removes unsafe `eval()` use from persisted scan roots and stores roots as JSON. Quarantine manifests are now written via a synced temporary file before atomic publication. The CLI correctly treats `--execute` as the explicit transition from preview to action. Restore no longer offers an overwrite mode; an existing original path is always recorded as a conflict and left untouched.

The FastAPI layer now uses supported dependency and template patterns, validates scan roots before scanning, uses the configured manifest directory, and requires the exact group ID when a web quarantine action leaves preview mode. The Archive Control Room overview and scan workspace were visually reviewed in a live localhost session.

## Verification evidence

| Gate | Result |
|---|---|
| Formatting | `ruff format --check .` passed |
| Linting | `ruff check .` passed |
| Static typing | `mypy safedupes` passed with no issues |
| Automated tests | 40 tests passed |
| Distribution | Source distribution and universal wheel built successfully |
| End-to-end safety smoke test | Passed with preview, quarantine, manifest, conflict protection, and restore |

## Scope and limits

SafeDupes detects **exact** duplicates using size grouping and SHA-256 verification. It does not use vector search, cloud services, API keys, automatic deletion, or a public web server by default. The current source is approximately 67% Python because the remainder is the accessible server-rendered interface and its styling; the documentation reports this transparently instead of using artificial source lines to hit an arbitrary target.

## Required owner actions before public release

Replace the GitHub clone example with the actual repository URL, replace the package author email, and configure a genuine private security-reporting contact. Test the interface on a physical narrow mobile device before calling the project a stable 1.0 release. Keep the initial public tag at `0.1.0` or another alpha/pre-release label until real users have validated the filesystem behavior on their operating systems.
