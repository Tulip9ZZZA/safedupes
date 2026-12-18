//! Scan snapshots: a durable record of a scan, plus a before/after delta
//! so users can see exactly what a reclaim session changed.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use crate::models::{FileRecord, ScanSummary};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

/// Persisted snapshot of one scan (JSON, atomic write like manifests).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub label: String,
    pub summary: ScanSummary,
    /// Stored as digest -> [paths] for compactness.
    pub duplicates: std::collections::BTreeMap<String, Vec<String>>,
    pub total_files: u64,
    pub total_bytes: u64,
    pub created_at: String,
}

/// Save a snapshot atomically (temp + fsync + rename).
pub fn save_snapshot(snapshot: &Snapshot, snapshot_root: &Path) -> CoreResult<PathBuf> {
    fs::create_dir_all(snapshot_root).map_err(|source| CoreError::Io {
        path: snapshot_root.to_path_buf(),
        source,
    })?;
    let safe_label: String = snapshot
        .label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let target = snapshot_root.join(format!("{safe_label}.json"));
    let tmp = snapshot_root.join(format!(".safedupes_snapshot_{}.tmp", safe_label));
    {
        use std::io::Write;
        let mut file = fs::File::create(&tmp).map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.write_all(
            serde_json::to_string_pretty(snapshot)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.sync_all().map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
    }
    fs::rename(&tmp, &target).map_err(|source| CoreError::Io {
        path: target.clone(),
        source,
    })?;
    Ok(target)
}

/// Load a snapshot by label.
pub fn load_snapshot(label: &str, snapshot_root: &Path) -> CoreResult<Snapshot> {
    let path = snapshot_root.join(format!("{label}.json"));
    let text = fs::read_to_string(&path).map_err(|source| CoreError::Io { path, source })?;
    serde_json::from_str(&text).map_err(|e| CoreError::Manifest {
        message: format!("invalid snapshot: {e}"),
    })
}

/// Build a snapshot from scan output.
pub fn from_scan(label: &str, summary: &ScanSummary, records: &[FileRecord]) -> Snapshot {
    let mut duplicates: std::collections::BTreeMap<String, Vec<String>> =
        std::collections::BTreeMap::new();
    for rec in records {
        if let Some(digest) = &rec.digest {
            duplicates
                .entry(digest.clone())
                .or_default()
                .push(rec.path.clone());
        }
    }
    duplicates.retain(|_, paths| paths.len() > 1);
    Snapshot {
        label: label.to_string(),
        summary: summary.clone(),
        duplicates,
        total_files: summary.files_scanned,
        total_bytes: summary.total_bytes,
        created_at: summary.finished_at.clone(),
    }
}

/// Human-readable delta between two snapshots.
#[derive(Debug, Clone, Default, Serialize)]
pub struct Delta {
    pub added_files: u64,
    pub removed_files: u64,
    pub added_bytes: i64,
    pub removed_bytes: i64,
    pub new_duplicate_groups: Vec<String>,
    pub resolved_duplicate_groups: Vec<String>,
}

/// Compare a "before" and "after" snapshot.
pub fn delta(before: &Snapshot, after: &Snapshot) -> Delta {
    Delta {
        added_files: after.total_files.saturating_sub(before.total_files),
        removed_files: before.total_files.saturating_sub(after.total_files),
        added_bytes: after.total_bytes as i64 - before.total_bytes as i64,
        removed_bytes: before.total_bytes as i64 - after.total_bytes as i64,
        new_duplicate_groups: after
            .duplicates
            .keys()
            .filter(|k| !before.duplicates.contains_key(*k))
            .cloned()
            .collect(),
        resolved_duplicate_groups: before
            .duplicates
            .keys()
            .filter(|k| !after.duplicates.contains_key(*k))
            .cloned()
            .collect(),
    }
}

/// Default snapshot root from config.
pub fn default_root(config: &Config) -> PathBuf {
    config.snapshot_root.clone()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_roundtrip_and_delta() {
        let root = std::env::temp_dir().join(format!("sd-snap-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let summary = ScanSummary {
            roots: vec!["/tmp/x".into()],
            files_scanned: 10,
            total_bytes: 4096,
            errors: vec![],
            started_at: "t0".into(),
            finished_at: "t1".into(),
            duration_ms: 5,
        };
        let mut dup = std::collections::BTreeMap::new();
        dup.insert("aaa".to_string(), vec!["/a".into(), "/b".into()]);
        let before = Snapshot {
            label: "before".into(),
            summary: summary.clone(),
            duplicates: dup,
            total_files: 10,
            total_bytes: 4096,
            created_at: "t1".into(),
        };
        let path = save_snapshot(&before, &root).unwrap();
        assert!(path.is_file());
        let loaded = load_snapshot("before", &root).unwrap();
        assert_eq!(loaded.total_files, 10);

        let mut after = before.clone();
        after.label = "after".into();
        after.total_files = 7;
        after.total_bytes = 2048;
        after.duplicates.clear();
        let d = delta(&before, &after);
        assert_eq!(d.removed_files, 3);
        assert_eq!(d.removed_bytes, 2048);
        assert_eq!(d.resolved_duplicate_groups, vec!["aaa".to_string()]);
    }
}
