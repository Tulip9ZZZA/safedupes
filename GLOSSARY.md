# GLOSSARY

Canonical domain vocabulary for SafeDupes v2. Every crate, the CLI, the GUI
and the docs use these terms with exactly these meanings.

## Scan and roots

| Term | Meaning |
| --- | --- |
| Root | A user-chosen directory that a scan walks. Roots are canonicalized before use. |
| Scan | One read-only pass over one or more roots that produces a `ScanSummary` and a list of `FileRecord`s. A scan never modifies files. |
| Session | A persisted scan (JSON) that later commands operate on, so grouping and quarantine decisions never rely on stale in-memory state. |
| FileRecord | One regular file observed during a scan: path, size, mtime, device and inode, digests, optional perceptual fingerprint. |
| Exclusion pattern | Glob (fnmatch style) matched against file and directory names; excluded directories are pruned before descending. Defaults: `@*`, `*.tmp`, `*.temp`, `Thumbs.db`, `.DS_Store`. |
| Overlapping roots | Two roots where one contains the other; v2 warns and de-duplicates records so a file is never counted twice. |

## Duplicate detection

| Term | Meaning |
| --- | --- |
| Quick signature | Cheap pre-filter: byte sums of head, middle and tail. Different signatures mean different files; equal signatures mean "hash it fully". Never a substitute for the full digest. |
| ExactGroup | Two or more files with the same size and the same full digest (BLAKE3 by default). Byte-identical. |
| SimilarGroup | Two or more images that are visually alike (dHash and pHash distances inside thresholds) but not byte-identical. |
| Keeper | The one file in a group that Smart Select recommends keeping. Always shown with a human-readable reason. |
| Smart Select | The explainable recommender: error-free first, then shallowest path, then oldest mtime, then canonical filename. |
| Reclaimable bytes | Group size times (member count minus one): what quarantining every non-keeper would free. |

## Perceptual hashing

| Term | Meaning |
| --- | --- |
| aHash | 64-bit average hash from an 8x8 downscale. |
| dHash | 64-bit difference hash from a 9x8 horizontal gradient. |
| pHash | 64-bit DCT hash: 32x32 downscale, 2D DCT-II, top-left 8x8 block, median threshold. |
| Hamming distance | Count of differing bits between two 64-bit hashes. |
| Similarity threshold | Maximum accepted Hamming distance; dHash default 8, pHash default 10, both user adjustable. |
| BK-tree | Metric tree over 64-bit hashes that finds all neighbors within a distance radius without comparing every pair. |

## Safety layer

| Term | Meaning |
| --- | --- |
| Pre-move verification | Immediately before any move: size, mtime (1 s skew) and a full re-hash of the live file must match the scan record. Any mismatch refuses the move. |
| Quarantine | The only place files ever go. A move into `<data dir>/quarantine/YYYY-MM-DD/<uuid8>_<name>`, never an overwrite, fully reversible. |
| Manifest | Versioned JSON audit record (schema v1, compatible with Python v0.1.0) written temp + fsync + atomic rename. Lists every successful action with both digests. |
| Conflict | A restore whose destination path already exists. Conflicts are always reported and never overwritten. |
| Restore | Returning quarantined files to their original paths after re-verifying the quarantined copy. Existing destinations stay untouched. |
| Guardrail | A hard rule the cleaner cannot bypass: protected prefixes, live-process files, quarantine-first routing. |
| Hardlink replacement | Opt-in power-user operation that re-points a duplicate path at the keeper's inode. Same filesystem only, byte-identity re-verified first, original moved to quarantine first. |

## Disk reclamation

| Term | Meaning |
| --- | --- |
| Finding | One item from the reclamation suites (large file, old file, empty file, empty directory, broken symlink) with size, mtime and a plain-language detail. |
| Hygiene sweep | The scan for empty files, empty directories and broken symlinks. |
| Cleaner rule | Declarative TOML entry: directory plus name globs plus optional minimum age, producing candidates for review. |
| Clean candidate | A file matched by an enabled rule that passed every guardrail. Candidates are previews until applied; applying quarantines them. |
| Snapshot | A persisted scan summary plus duplicate digest map, used to diff before and after a reclaim session. |
| Delta | The difference between two snapshots: files and bytes added or removed, duplicate groups newly found or resolved. |
| Why is my disk still full | Read-only diagnostic report: filesystem totals and reserved blocks, swap and page files, hibernation, trash, snapshot locations, largest top-level items. |
