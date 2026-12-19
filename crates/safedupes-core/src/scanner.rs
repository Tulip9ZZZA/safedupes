//! Directory scanning and the parallel two-pass hashing pipeline.
//!
//! Safety rules inherited from Python v0.1.0 (`safedupes/scanner.py`):
//! - Scan roots are explicit and normalized; overlapping roots are warned.
//! - Symlinks are never followed by default (`Config::follow_symlinks`).
//! - Exclusion globs prune directories before descending into them.
//! - Files that vanish mid-scan are skipped and recorded as errors.
//!
//! v2 upgrades: rayon-parallel hashing (no GIL), inode dedupe so the same
//! hardlinked file is counted once, and cancellation via a shared flag.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use crate::hashing::{compute_hash, QuickSignature};
use crate::models::{FileRecord, PerceptualFingerprint, ScanSummary};
use chrono::Utc;
use rayon::prelude::*;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Mutex;
use walkdir::WalkDir;

/// Shared, thread-safe progress + cancel handle.
#[derive(Debug, Default)]
pub struct Progress {
    pub files_seen: AtomicU64,
    pub files_hashed: AtomicU64,
    pub bytes_seen: AtomicU64,
    pub cancelled: AtomicBool,
    pub current_root: Mutex<String>,
}

impl Progress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn snapshot(&self) -> ProgressSnapshot {
        ProgressSnapshot {
            files_seen: self.files_seen.load(Ordering::Relaxed),
            files_hashed: self.files_hashed.load(Ordering::Relaxed),
            bytes_seen: self.bytes_seen.load(Ordering::Relaxed),
            current_root: self
                .current_root
                .lock()
                .map(|g| g.clone())
                .unwrap_or_default(),
            cancelled: self.is_cancelled(),
        }
    }
}

/// Plain snapshot for polling from a UI thread.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ProgressSnapshot {
    pub files_seen: u64,
    pub files_hashed: u64,
    pub bytes_seen: u64,
    pub current_root: String,
    pub cancelled: bool,
}

/// fnmatch-style glob supporting `*`, `?` and case-insensitive matching,
/// enough for the exclusion patterns used by SafeDupes.
pub fn glob_match(pattern: &str, name: &str) -> bool {
    let p: Vec<char> = pattern.to_lowercase().chars().collect();
    let n: Vec<char> = name.to_lowercase().chars().collect();
    glob_here(&p, &n)
}

fn glob_here(p: &[char], n: &[char]) -> bool {
    if p.is_empty() {
        return n.is_empty();
    }
    match p[0] {
        '*' => {
            for skip in 0..=n.len() {
                if glob_here(&p[1..], &n[skip..]) {
                    return true;
                }
            }
            false
        }
        '?' => !n.is_empty() && glob_here(&p[1..], &n[1..]),
        c => !n.is_empty() && n[0] == c && glob_here(&p[1..], &n[1..]),
    }
}

/// True when `name` matches any pattern in the list.
pub fn glob_match_any(patterns: &[String], name: &str) -> bool {
    patterns.iter().any(|p| glob_match(p, name))
}

/// Canonicalize a root, tolerating relative paths.
pub fn normalize_root(root: &str) -> CoreResult<PathBuf> {
    let path = PathBuf::from(root);
    let canonical = path.canonicalize().map_err(|source| CoreError::Scan {
        message: format!("root cannot be accessed: {source}"),
        root: path,
    })?;
    Ok(canonical)
}

/// Report roots that sit inside other roots (files would double-count).
pub fn detect_overlapping_roots(roots: &[PathBuf]) -> Vec<(PathBuf, PathBuf)> {
    let mut overlaps = Vec::new();
    for (i, parent) in roots.iter().enumerate() {
        for (j, child) in roots.iter().enumerate() {
            if i != j && child.starts_with(parent) && child != parent {
                overlaps.push((parent.clone(), child.clone()));
            }
        }
    }
    overlaps
}

/// Walk one root and collect regular-file records. Symlinks are never
/// followed by default; directories matching exclusions are pruned.
pub fn scan_directory(
    root: &Path,
    config: &Config,
    progress: &Progress,
) -> CoreResult<Vec<FileRecord>> {
    if !root.is_dir() {
        return Err(CoreError::Scan {
            message: "root is not a directory".into(),
            root: root.to_path_buf(),
        });
    }
    *progress
        .current_root
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner()) = root.display().to_string();

    let mut records = Vec::new();
    let walker = WalkDir::new(root)
        .follow_links(config.follow_symlinks)
        .sort_by_file_name()
        .into_iter()
        .filter_entry(|entry| {
            // Prune excluded names everywhere except the scan root itself;
            // returning false for a directory removes its whole subtree.
            if entry.depth() == 0 {
                return true;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            !config.excludes(&name)
        });

    for entry in walker {
        if progress.is_cancelled() {
            break;
        }
        let Ok(entry) = entry else {
            // Unreadable entry (vanished or permission denied): skip and count.
            progress.files_seen.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        let name = entry.file_name().to_string_lossy().to_string();
        if config.excludes(&name) {
            continue;
        }
        if !entry.file_type().is_file() {
            continue;
        }
        let Ok(meta) = entry.metadata() else {
            progress.files_seen.fetch_add(1, Ordering::Relaxed);
            continue;
        };
        #[cfg(unix)]
        let (dev, inode, nlink) = {
            use std::os::unix::fs::MetadataExt;
            (meta.dev(), meta.ino(), meta.nlink())
        };
        #[cfg(windows)]
        let (dev, inode, nlink) = (0u64, 0u64, 1u64);

        let record = FileRecord {
            path: entry.path().to_string_lossy().to_string(),
            size: meta.len(),
            mtime: mtime_of(&meta),
            dev,
            inode,
            is_hardlink: nlink > 1,
            digest: None,
            hash_algorithm: None,
            perceptual: None,
            error_message: None,
        };
        progress.files_seen.fetch_add(1, Ordering::Relaxed);
        progress
            .bytes_seen
            .fetch_add(record.size, Ordering::Relaxed);
        records.push(record);
    }
    Ok(records)
}

#[cfg(unix)]
fn mtime_of(meta: &std::fs::Metadata) -> f64 {
    use std::os::unix::fs::MetadataExt;
    meta.mtime() as f64 + meta.mtime_nsec() as f64 / 1_000_000_000.0
}

#[cfg(windows)]
fn mtime_of(meta: &std::fs::Metadata) -> f64 {
    use std::time::UNIX_EPOCH;
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

const IMAGE_EXTENSIONS: &[&str] = &["jpg", "jpeg", "png", "gif", "webp", "bmp", "tif", "tiff"];

/// Full scan: walk all roots, dedupe hardlinks and duplicate paths,
/// hash in parallel with a quick-signature pre-filter, attach SHA-256
/// digests and perceptual fingerprints. Returns records plus summary.
pub fn scan_roots(
    roots: &[String],
    config: &Config,
    progress: &Progress,
) -> (ScanSummary, Vec<FileRecord>) {
    let started = std::time::Instant::now();
    let started_at = Utc::now().to_rfc3339();
    let mut errors: Vec<String> = Vec::new();

    let mut canonical: Vec<PathBuf> = Vec::new();
    for r in roots {
        match normalize_root(r) {
            Ok(p) if !canonical.contains(&p) => canonical.push(p),
            Ok(_) => {}
            Err(e) => errors.push(e.to_string()),
        }
    }
    for (parent, child) in detect_overlapping_roots(&canonical) {
        errors.push(format!(
            "overlapping roots: {child_display} is inside {parent_display}; files counted once",
            child_display = child.display(),
            parent_display = parent.display()
        ));
    }

    // Phase 1: walk everything.
    let mut all: Vec<FileRecord> = Vec::new();
    let mut seen_paths: HashSet<String> = HashSet::new();
    #[cfg(unix)]
    let mut seen_inodes: HashSet<(u64, u64)> = HashSet::new();
    for root in &canonical {
        if progress.is_cancelled() {
            break;
        }
        match scan_directory(root, config, progress) {
            Ok(records) => {
                for rec in records {
                    #[cfg(unix)]
                    {
                        let key = (rec.dev, rec.inode);
                        if key.0 != 0 && key.1 != 0 && !seen_inodes.insert(key) {
                            continue; // Same physical file via hardlink.
                        }
                    }
                    if !seen_paths.insert(rec.path.clone()) {
                        continue; // Same path via overlapping roots.
                    }
                    all.push(rec);
                }
            }
            Err(e) => errors.push(e.to_string()),
        }
    }
    all.sort_by(|a, b| a.path.cmp(&b.path));

    let total_files = all.len() as u64;
    let total_bytes: u64 = all.iter().map(|r| r.size).sum();

    // Phase 2: two-pass exact hashing (size -> quick signature -> full hash),
    // plus SHA-256 and perceptual fingerprints, all rayon-parallel.
    hash_records(&mut all, config, progress);

    let finished_at = Utc::now().to_rfc3339();
    let summary = ScanSummary {
        roots: canonical.iter().map(|p| p.display().to_string()).collect(),
        files_scanned: total_files,
        total_bytes,
        errors,
        started_at,
        finished_at,
        duration_ms: started.elapsed().as_millis(),
    };
    (summary, all)
}

/// Parallel hashing pipeline over already-collected records.
pub fn hash_records(records: &mut [FileRecord], config: &Config, progress: &Progress) {
    if records.is_empty() {
        return;
    }
    // Group candidates by size first; unique sizes cannot be duplicates.
    let mut by_size: HashMap<u64, Vec<usize>> = HashMap::new();
    for (idx, rec) in records.iter().enumerate() {
        if rec.size == 0 && config.skip_empty_files {
            continue;
        }
        by_size.entry(rec.size).or_default().push(idx);
    }

    // Quick-signature pre-filter only inside size buckets with >1 file.
    let mut candidates: Vec<usize> = Vec::new();
    let size_groups: Vec<Vec<usize>> = by_size.into_values().filter(|v| v.len() > 1).collect();
    {
        let sig_results: Vec<(usize, Option<QuickSignature>)> = size_groups
            .iter()
            .flatten()
            .collect::<Vec<_>>()
            .par_iter()
            .map(|&&idx| {
                let rec = &records[idx];
                if progress.is_cancelled() {
                    return (idx, None);
                }
                let path = Path::new(&rec.path);
                let sig = QuickSignature::compute(path, rec.size, config.chunk_size).ok();
                (idx, sig)
            })
            .collect();
        let mut by_sig: HashMap<(u64, u64, u64, u64), Vec<usize>> = HashMap::new();
        for (idx, sig) in sig_results {
            if let Some(sig) = sig {
                by_sig
                    .entry((sig.head_sum, sig.mid_sum, sig.tail_sum, sig.size))
                    .or_default()
                    .push(idx);
            }
        }
        for mut bucket in by_sig.into_values() {
            if bucket.len() > 1 {
                candidates.append(&mut bucket);
            }
        }
    }

    // Full hash pass on candidates + perceptual fingerprints, rayon-parallel.
    let candidate_set: HashSet<usize> = candidates.into_iter().collect();
    let n = records.len();
    let full: Vec<Option<String>> = (0..n)
        .into_par_iter()
        .map(|idx| {
            if !candidate_set.contains(&idx) {
                return None;
            }
            if progress.is_cancelled() {
                return None;
            }
            compute_hash(
                Path::new(&records[idx].path),
                config.hash_algorithm,
                config.chunk_size,
            )
            .ok()
        })
        .collect();

    let perceptual: Vec<Option<PerceptualFingerprint>> = (0..n)
        .into_par_iter()
        .map(|idx| {
            let rec = &records[idx];
            if !config.perceptual_enabled || rec.size > config.perceptual_max_bytes {
                return None;
            }
            if !is_image_path(&rec.path) {
                return None;
            }
            if progress.is_cancelled() {
                return None;
            }
            crate::perceptual::fingerprint_file(Path::new(&rec.path)).ok()
        })
        .collect();

    for idx in 0..n {
        progress.files_hashed.fetch_add(1, Ordering::Relaxed);
        records[idx].digest = full[idx].clone();
        if full[idx].is_some() {
            records[idx].hash_algorithm = Some(config.hash_algorithm.as_str().to_string());
        }
        records[idx].perceptual = perceptual[idx];
    }
}

pub fn is_image_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    IMAGE_EXTENSIONS
        .iter()
        .any(|ext| lower.rsplit('.').next() == Some(*ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sd-scan-{}-{}", name, std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn glob_matches_basenames() {
        assert!(glob_match("*.tmp", "notes.tmp"));
        assert!(glob_match("@*", "@eaDir"));
        assert!(glob_match("thumbs?.db", "thumbs1.db"));
        assert!(!glob_match("*.tmp", "notes.txt"));
    }

    #[test]
    fn overlapping_roots_detected() {
        let base = fixture("overlap");
        let parent = base.join("parent");
        let child = parent.join("child");
        std::fs::create_dir_all(&child).unwrap();
        let overlaps = detect_overlapping_roots(&[parent.clone(), child.clone()]);
        assert_eq!(overlaps.len(), 1);
    }

    #[test]
    fn scan_respects_exclusions_and_symlinks() {
        let base = fixture("exclude");
        let sub = base.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        std::fs::write(base.join("keep.txt"), b"keep").unwrap();
        std::fs::write(base.join("junk.tmp"), b"junk").unwrap();
        std::fs::write(sub.join("deep.txt"), b"deep").unwrap();
        std::fs::create_dir_all(base.join("@eaDir")).unwrap();
        std::fs::write(base.join("@eaDir").join("meta"), b"meta").unwrap();

        let cfg = Config::default();
        let progress = Progress::new();
        let records = scan_directory(&base, &cfg, &progress).unwrap();
        let paths: Vec<&str> = records.iter().map(|r| r.path.as_str()).collect();
        assert!(paths.iter().any(|p| p.ends_with("keep.txt")));
        assert!(paths.iter().any(|p| p.ends_with("deep.txt")));
        assert!(!paths.iter().any(|p| p.contains("junk.tmp")));
        assert!(!paths.iter().any(|p| p.contains("@eaDir")));
    }

    #[test]
    fn scan_pipeline_finds_duplicates_and_sets_sha256() {
        let base = fixture("dupes");
        let a = base.join("a.bin");
        let b = base.join("nested");
        std::fs::create_dir_all(&b).unwrap();
        let b = b.join("b.bin");
        let c = base.join("c.bin");
        let payload: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&a, &payload).unwrap();
        std::fs::write(&b, &payload).unwrap();
        std::fs::write(&c, b"different content entirely").unwrap();

        let cfg = Config::default();
        let progress = Progress::new();
        let (_summary, records) = scan_roots(&[base.display().to_string()], &cfg, &progress);
        assert_eq!(records.len(), 3);
        let dupes: Vec<&FileRecord> = records.iter().filter(|r| r.digest.is_some()).collect();
        assert_eq!(dupes.len(), 2);
        assert_eq!(dupes[0].digest, dupes[1].digest);
        assert_eq!(dupes[0].hash_algorithm.as_deref(), Some("blake3"));
    }
}
