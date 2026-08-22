# SafeDupes Release Repair Checklist

- [x] Established a clean, user-owned build directory and verified reproducible distribution artifacts.
- [x] Fixed Ruff lint and formatting findings.
- [x] Repaired static type errors across the core package.
- [x] Added local web-route tests for health, dashboard, and invalid scan paths.
- [x] Added integration coverage for changed files, destination conflicts, dry runs, restore conflicts, and safe database decoding.
- [x] Hardened restore so existing destinations are always conflicts and never overwritten.
- [x] Reframed the Python LOC goal honestly as a Python-first architecture rather than an artificial 80% claim.
- [x] Visually verified the Archive Control Room Overview and Scan Archive routes.
- [x] Ran formatting, lint, typing, tests, build, and a temporary-directory end-to-end smoke test.
- [x] Prepared the project for final packaging and delivery.

## Verified release checks

| Check | Result |
|---|---|
| `ruff format --check .` | Passed |
| `ruff check .` | Passed |
| `mypy safedupes` | Passed with no issues |
| `PYTHONPATH=. pytest -q` | Passed: 40 tests |
| `PYTHONPATH=. python -m build --no-isolation` | Passed: sdist and wheel created |
| `PYTHONPATH=. python scripts/release_smoke.py` | Passed |

## GitHub publishing checklist

- [x] Identified the connected GitHub account and confirmed no existing SafeDupes repository.
- [x] Refined the README using final project evidence and the Archive Control Room logo asset.
- [x] Validated documentation placeholders, source formatting, linting, typing, tests, and the repository working tree.
- [x] Committed the project with the connected user’s Git identity: Tulip.
- [x] Pushed the final public repository and confirmed its URL.
