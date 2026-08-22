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

- [ ] Identify the connected GitHub account and whether a SafeDupes repository already exists.
- [ ] Refine the README using the final project evidence and the existing Archive Control Room logo asset.
- [ ] Validate documentation links, placeholders, and the repository working tree.
- [ ] Commit the project with the connected user’s Git identity.
- [ ] Push the final public repository and confirm its URL.
