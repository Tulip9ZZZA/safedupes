# SafeDupes Implementation Plan

## Project Overview

SafeDupes is a local-first Python application that helps users reclaim storage by finding exact duplicate files, explaining the evidence, recommending one keeper, and moving approved extra copies into a reversible quarantine area.

**Product Promise:** Reclaim storage without losing control of your files.

## Architecture

### Technology Stack
- **Python 3.12+** (80%+ LOC requirement)
- **Backend/Domain Logic:** FastAPI + Typer + SQLite
- **UI:** Jinja2 templates with HTMX for progressive enhancement
- **Styling:** CSS tokens with accessible HTML
- **No external APIs required** - works completely offline

### Repository Structure
```
safedupes/
  __init__.py          # Package metadata
  __main__.py          # Entry point
  cli.py               # Typer CLI commands
  config.py            # Configuration management
  models.py            # Domain models and dataclasses
  errors.py            # Custom exceptions
  scanner.py           # Filesystem scanning logic
  hashing.py           # Hash computation (chunked)
  grouping.py          # Duplicate detection and grouping
  recommendations.py   # Keeper recommendation logic
  database.py          # SQLite persistence layer
  quarantine.py        # Safe file quarantine operations
  manifests.py         # Manifest creation and restore
  reports.py           # Report generation (table/JSON)
  web.py               # FastAPI web server
  templates/           # Jinja2 HTML templates
  static/              # CSS, JS, images
scripts/
  loc_report.py        # LOC measurement script
  benchmark_scan.py    # Performance benchmarking
tests/
  unit/                # Unit tests
  integration/         # Integration tests
  web/                 # Web UI tests
fixtures/              # Test fixtures
pyproject.toml         # Project configuration
README.md              # Documentation
CONTRIBUTING.md        # Contribution guidelines
SECURITY.md            # Security policy
LICENSE                # Open source license
.env.example           # Environment variable template
.gitignore             # Git ignore rules
```

## Domain Model

### Core Entities

1. **Scan** - A scan operation
   - id: UUID
   - created_at: datetime
   - roots: List[Path]
   - status: pending | running | completed | failed | cancelled
   - files_scanned: int
   - total_bytes: int

2. **FileRecord** - Metadata about a scanned file
   - id: UUID
   - scan_id: UUID (FK)
   - path: str (absolute, normalized)
   - size: int
   - mtime: float
   - digest: str (SHA-256 hex)
   - hash_algorithm: str
   - file_type: str (optional, from magic bytes)
   - is_symlink: bool
   - is_hardlink: bool
   - inode: int

3. **DuplicateGroup** - A set of exact duplicate files
   - id: UUID
   - scan_id: UUID (FK)
   - digest: str
   - size: int
   - count: int
   - recoverable_bytes: int (size * (count - 1))
   - keeper_recommendation: str (path of recommended keeper)
   - recommendation_reason: str

4. **QuarantineAction** - Record of quarantined files
   - id: UUID
   - group_id: UUID (FK)
   - original_path: str
   - quarantine_path: str
   - size: int
   - mtime: float
   - digest: str
   - action_time: datetime
   - manifest_path: str
   - status: success | failed
   - error_message: str (optional)

5. **RestoreAction** - Record of restore operations
   - id: UUID
   - manifest_path: str
   - action_time: datetime
   - files_restored: int
   - files_failed: int
   - conflicts_detected: int

## Safety Invariants

1. **Never permanently delete** during normal MVP operations
2. **Always verify before move** - re-check size, mtime, and digest immediately before quarantine
3. **Refuse changed files** - if file changed after scan, refuse to move
4. **Never overwrite** - refuse to overwrite existing destination files
5. **Atomic operations** - prefer atomic rename; for cross-device, use copy-to-temp, sync, rename, verify, then remove original
6. **Manifest-backed** - every quarantine action writes a manifest for audit and restore
7. **Report-only default** - dry-run mode is the default for destructive actions
8. **Path validation** - treat every path as untrusted; normalize and validate; prevent traversal
9. **Localhost-only** - web server binds to 127.0.0.1 by default
10. **No secrets in code** - environment variables only; .env.example provided; .env in .gitignore

## UI States

### Navigation (Chain-of-Custody Rail)
1. Overview - Dashboard with scan status and summary
2. Scan Archive - Initiate and monitor scans
3. Duplicate Evidence - Review duplicate groups with evidence
4. Quarantine - Move extra copies to quarantine
5. Restore Log - View history and restore from manifests

### Scan Flow States
1. **Before Scan** - Explain what will be inspected, what will not happen
2. **Scanning** - Show progress, current root, files seen, cancel action
3. **Complete** - Show verified groups and recovery amount
4. **Error** - Name affected path, explain continuation, provide recovery suggestion
5. **Empty** - Clearly state no duplicates found, offer new scan

### Evidence Display
- Group ID
- Filename and all paths
- File size
- Modification timestamps
- File type (where available)
- Exact verification status
- Hash algorithm and digest
- Recommended keeper and why
- Visual evidence ribbon connecting keeper, copies, and byte-verification proof

### Quarantine Flow
1. Select group(s) to quarantine
2. Choose which copy to keep
3. Dry-run preview showing what will happen
4. Confirmation with explicit action
5. Result showing success/failure per file

### Restore Flow
1. Select manifest to restore from
2. Preview of files to restore
3. Conflict detection and explanation
4. Execute restore
5. Result summary

## Test Strategy

### Unit Tests
- Hashing module (chunked reads, large files, empty files)
- Grouping logic (same size different content, same content different names)
- Recommendation logic (keeper selection criteria)
- Path normalization and validation
- Manifest serialization/deserialization

### Integration Tests
- Full scan cycle with temporary directories
- Quarantine and restore round-trip
- Database persistence across sessions
- CLI command outputs

### Adversarial Tests
- Files with identical names but different content
- Files with identical content but different names
- Same-size files with different content
- Empty files
- Large files (chunked reading verification)
- Files that change during scan
- Files that disappear during scan
- Symlinks and symlink loops
- Overlapping scan roots
- Permission errors
- Cross-device moves (if testable)
- Destination conflicts

### Web Tests
- HTTP endpoint responses
- Template rendering
- Form submissions
- Error states

## Performance Considerations

1. **os.scandir()** for efficient directory traversal
2. **Bounded ThreadPoolExecutor** for parallel hashing (not unbounded threads)
3. **Chunked reads** for large files (default 1MB chunks)
4. **Two-phase detection**: group by size first, then hash only candidates
5. **Database indexes** on scan_id, size, digest, group_id, path
6. **WAL mode** for SQLite concurrent reads
7. **Serialized writes** to prevent corruption

## Design System: Archive Control Room

### Colors (CSS Variables)
```css
:root {
  --ink-green: #1a2e2a;       /* Deep command rail */
  --archive-blue: #3d5a80;    /* Trusted structure */
  --signal-orange: #D95B2B;   /* Reclaimable storage, attention */
  --mineral-surface: #f5f5f0; /* Workspace background */
  --text-primary: #1a1a1a;
  --text-secondary: #4a4a4a;
  --border-subtle: #d4d4d0;
  --success: #2d6a4f;
  --error: #b91c1c;
}
```

### Typography
- **Fraunces** - Large editorial numbers, decision statements
- **Fira Sans** - Interface and body copy
- **Fira Code** - Paths, hashes, timestamps, file sizes, tabular data

### Logo Mark
Three offset archival file tabs forming a contained loop:
- Deep ink green base
- Archive blue middle tab
- Signal Orange accent tab
- No text, pure SVG/CSS mark

### Layout Principles
- Persistent chain-of-custody navigation rail (desktop)
- Collapsible menu for mobile (< 768px)
- Calm operational density
- Evidence ribbons visually connecting related items
- No decorative charts without decision support
- No purple gradients, neon, glassmorphism, or emoji icons

## Phased Implementation

### Phase A: Foundation (Days 1-3)
- [x] Project structure and pyproject.toml
- [ ] Core domain models
- [ ] Configuration management
- [ ] Database schema and migrations

### Phase B: Scanner & Hasher (Days 4-7)
- [ ] Safe filesystem scanner with os.scandir()
- [ ] Chunked hashing implementation
- [ ] Two-phase duplicate detection (size → hash)
- [ ] Symlink and hardlink handling
- [ ] Overlapping root detection

### Phase C: Persistence & CLI (Days 8-10)
- [ ] SQLite repository layer
- [ ] Scan persistence
- [ ] CLI commands (scan, report, groups)
- [ ] Table and JSON output formats

### Phase D: Quarantine & Restore (Days 11-14)
- [ ] Safe quarantine with pre-move verification
- [ ] Atomic rename and cross-device handling
- [ ] Manifest creation
- [ ] Restore from manifest
- [ ] Verify command

### Phase E: Web UI (Days 15-18)
- [ ] FastAPI server setup
- [ ] Jinja2 templates
- [ ] Dashboard view
- [ ] Scan progress view
- [ ] Evidence view with ribbons
- [ ] Quarantine flow
- [ ] Restore log

### Phase F: Polish & Testing (Days 19-21)
- [ ] Responsive styling
- [ ] Accessibility audit
- [ ] Comprehensive test suite
- [ ] Documentation
- [ ] LOC verification
- [ ] Release preparation

## Definition of Done Checklist

- [ ] Project runs from clean venv with documented commands
- [ ] Python ≥80% of non-empty application LOC
- [ ] CLI can scan directories and produce table/JSON reports
- [ ] Exact duplicate groups based on verified content (not filenames)
- [ ] Large files processed in chunks
- [ ] Scan results persist in SQLite
- [ ] Rescans reuse cached metadata for unchanged files
- [ ] Quarantine is explicit, reversible, manifest-backed
- [ ] Quarantine refuses changed files or destination conflicts
- [ ] Restore and verify commands work
- [ ] Web UI uses same Python services as CLI
- [ ] Archive Control Room visual system implemented
- [ ] UI is responsive and keyboard-accessible
- [ ] Unit, integration, and web-layer tests pass
- [ ] No API key required for core functionality
- [ ] No secrets committed
- [ ] README complete with problem statement, architecture, examples
- [ ] SECURITY.md, CONTRIBUTING.md, .env.example, .gitignore present
- [ ] Open-source license included

## Known Limitations (MVP)

1. Single-machine only (no network share scanning)
2. No content-based similarity (only exact duplicates)
3. No automatic deletion (quarantine only)
4. Manual review required before any file movement
5. No real-time monitoring (on-demand scans only)

## Future Extensions (Post-MVP)

1. **Optional vector similarity** - Human-review-only feature for near-duplicates using local embeddings (disabled by default, requires opt-in)
2. **Scheduled scans** - Cron-like scheduling with notifications
3. **Plugin system** - Extensible hasher and reporter plugins
4. **Multi-language UI** - i18n support
5. **Portable mode** - Single executable distribution
