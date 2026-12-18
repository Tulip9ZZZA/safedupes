//! Reclamation finders: large files, old files and the hygiene sweep.
//! All finders are read-only; they emit `Finding`s that flow through the
//! same preview -> quarantine seam as duplicates.

use crate::config::Config;
use crate::models::{Finding, FindingKind};
use std::fs;
use walkdir::WalkDir;

/// One walked entry: a regular file, or a hygiene anomaly.
#[derive(Debug, Clone)]
struct WalkEntry {
    path: String,
    size: u64,
    mtime: f64,
    kind: FindingKind,
    detail: String,
}

fn walk_files(roots: &[String], config: &Config) -> Vec<WalkEntry> {
    let mut found = Vec::new();
    for root in roots {
        let Ok(canonical) = crate::scanner::normalize_root(root) else {
            continue;
        };
        let walker = WalkDir::new(&canonical)
            .follow_links(config.follow_symlinks)
            .sort_by_file_name()
            .into_iter()
            .filter_entry(|entry| {
                if entry.depth() == 0 {
                    return true;
                }
                let name = entry.file_name().to_string_lossy().to_string();
                !config.excludes(&name)
            });
        for entry in walker.flatten() {
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let mtime = {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    meta.mtime() as f64 + meta.mtime_nsec() as f64 / 1_000_000_000.0
                }
                #[cfg(windows)]
                {
                    use std::time::UNIX_EPOCH;
                    meta.modified()
                        .ok()
                        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                        .map(|d| d.as_secs_f64())
                        .unwrap_or(0.0)
                }
            };
            let path = entry.path().to_path_buf();
            if entry.file_type().is_symlink() {
                if !path.exists() {
                    found.push(WalkEntry {
                        path: path.display().to_string(),
                        size: 0,
                        mtime,
                        kind: FindingKind::BrokenSymlink,
                        detail: "symlink target missing".into(),
                    });
                }
                continue;
            }
            if entry.file_type().is_dir() {
                let mut children = fs::read_dir(&path).into_iter().flatten();
                if children.next().is_none() {
                    found.push(WalkEntry {
                        path: path.display().to_string(),
                        size: 0,
                        mtime,
                        kind: FindingKind::EmptyDir,
                        detail: "empty directory".into(),
                    });
                }
                continue;
            }
            if !entry.file_type().is_file() {
                continue;
            }
            let kind = if meta.len() == 0 {
                FindingKind::EmptyFile
            } else {
                FindingKind::LargeFile // Neutral kind; callers re-tag.
            };
            found.push(WalkEntry {
                path: path.display().to_string(),
                size: meta.len(),
                mtime,
                kind,
                detail: "file".into(),
            });
        }
    }
    found
}

impl From<&WalkEntry> for Finding {
    fn from(e: &WalkEntry) -> Self {
        Finding {
            kind: e.kind,
            path: e.path.clone(),
            size: e.size,
            mtime: e.mtime,
            detail: e.detail.clone(),
        }
    }
}

/// Large files above `min_bytes`, sorted by size descending.
pub fn large_files(roots: &[String], min_bytes: u64, config: &Config) -> Vec<Finding> {
    let mut found: Vec<Finding> = walk_files(roots, config)
        .iter()
        .filter(|e| e.kind == FindingKind::LargeFile && e.size >= min_bytes)
        .map(Finding::from)
        .collect();
    found.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    found
}

/// Files untouched for at least `days`, sorted oldest first.
pub fn old_files(roots: &[String], days: u64, config: &Config) -> Vec<Finding> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let cutoff = now - (days as f64 * 86_400.0);
    let mut found: Vec<Finding> = walk_files(roots, config)
        .iter()
        .filter(|e| e.kind == FindingKind::LargeFile && e.mtime <= cutoff)
        .map(Finding::from)
        .collect();
    for f in &mut found {
        f.kind = FindingKind::OldFile;
        f.detail = format!("untouched for at least {days} days");
    }
    found.sort_by(|a, b| {
        a.mtime
            .partial_cmp(&b.mtime)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.path.cmp(&b.path))
    });
    found
}

/// Hygiene sweep: empty files, empty directories and broken symlinks.
pub fn hygiene(roots: &[String], config: &Config) -> Vec<Finding> {
    let mut found: Vec<Finding> = walk_files(roots, config)
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                FindingKind::EmptyFile | FindingKind::EmptyDir | FindingKind::BrokenSymlink
            )
        })
        .map(Finding::from)
        .collect();
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sd-find-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn large_files_sorted_by_size() {
        let base = fixture("large");
        fs::write(base.join("small.bin"), vec![0u8; 10]).unwrap();
        fs::write(base.join("big.bin"), vec![0u8; 5000]).unwrap();
        fs::write(base.join("mid.bin"), vec![0u8; 1000]).unwrap();
        let cfg = Config::default();
        let found = large_files(&[base.display().to_string()], 500, &cfg);
        assert_eq!(found.len(), 2);
        assert!(found[0].path.ends_with("big.bin"));
        assert!(found[1].path.ends_with("mid.bin"));
    }

    #[test]
    fn old_files_filtered_by_age() {
        let base = fixture("old");
        let ancient = base.join("ancient.txt");
        fs::write(&ancient, b"old").unwrap();
        let newish = base.join("new.txt");
        fs::write(&newish, b"new").unwrap();
        // Set mtime to 400 days ago via std (unix only, stable enough here).
        let old_time = std::time::SystemTime::now() - std::time::Duration::from_secs(400 * 86_400);
        let f = fs::File::options().append(true).open(&ancient).unwrap();
        f.set_times(
            std::fs::FileTimes::new()
                .set_accessed(old_time)
                .set_modified(old_time),
        )
        .unwrap();
        let cfg = Config::default();
        let found = old_files(&[base.display().to_string()], 365, &cfg);
        assert_eq!(found.len(), 1);
        assert!(found[0].path.ends_with("ancient.txt"));
    }

    #[test]
    fn hygiene_finds_empty_and_broken() {
        let base = fixture("hygiene");
        fs::write(base.join("empty.txt"), b"").unwrap();
        fs::create_dir_all(base.join("emptydir")).unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(base.join("nowhere"), base.join("dangling.lnk")).unwrap();
        fs::write(base.join("full.txt"), b"content").unwrap();
        let cfg = Config::default();
        let found = hygiene(&[base.display().to_string()], &cfg);
        let kinds: Vec<FindingKind> = found.iter().map(|f| f.kind).collect();
        assert!(kinds.contains(&FindingKind::EmptyFile));
        assert!(kinds.contains(&FindingKind::EmptyDir));
        #[cfg(unix)]
        assert!(kinds.contains(&FindingKind::BrokenSymlink));
    }
}
