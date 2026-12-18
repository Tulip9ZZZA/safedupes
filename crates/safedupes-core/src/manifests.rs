//! Versioned, fsynced, atomically published quarantine manifests plus
//! the conflict-safe restore flow.
//!
//! Schema v1 (byte-compatible with Python v0.1.0 `safedupes/manifests.py`):
//! `{"version": 1, "created_at": ISO, "actions": [{original_path,
//! quarantine_path, size, mtime, digest, group_id}], "summary": {...}}`
//!
//! Restore invariants (carried over exactly):
//! - An existing destination is ALWAYS a conflict and is never overwritten.
//! - The quarantined file is re-verified (size + SHA-256) before restore.
//! - Same-FS restore is hardlink + unlink; cross-device restore goes
//!   through a synced temp copy whose digest is checked before publish.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use crate::hashing::compute_sha256;
use crate::models::{MoveStatus, RestoreAction};
use chrono::{Local, Utc};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};

/// One manifest row.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub original_path: String,
    pub quarantine_path: String,
    pub size: u64,
    pub mtime: f64,
    pub digest: String,
    pub group_id: u32,
}

/// Write a manifest from successful quarantine actions. Returns the path.
/// Temp file + flush + fsync + atomic rename, exactly like v0.1.0.
pub fn create_manifest(
    actions: &[crate::models::QuarantineAction],
    manifest_dir: Option<&Path>,
) -> CoreResult<PathBuf> {
    let dir = manifest_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| Config::default().manifest_root);
    fs::create_dir_all(&dir).map_err(|source| CoreError::Io {
        path: dir.clone(),
        source,
    })?;

    let successful: Vec<&crate::models::QuarantineAction> = actions
        .iter()
        .filter(|a| a.status == MoveStatus::Success && !a.quarantine_path.is_empty())
        .collect();

    let data = Value::Object({
        use serde_json::Map;
        let mut map = Map::new();
        map.insert("version".into(), Value::from(1));
        map.insert("created_at".into(), Value::from(Utc::now().to_rfc3339()));
        map.insert(
            "actions".into(),
            serde_json::to_value(
                successful
                    .iter()
                    .map(|a| ManifestEntry {
                        original_path: a.original_path.clone(),
                        quarantine_path: a.quarantine_path.clone(),
                        size: a.size,
                        mtime: a.mtime,
                        digest: a.digest.clone(),
                        group_id: a.group_id,
                    })
                    .collect::<Vec<_>>(),
            )
            .unwrap_or(Value::Array(vec![])),
        );
        map.insert(
            "summary".into(),
            serde_json::json!({
                "total_files": actions.len(),
                "successful": successful.len(),
                "failed": actions.iter().filter(|a| a.status == MoveStatus::Failed).count(),
            }),
        );
        map
    });

    let timestamp = Local::now().format("%Y%m%d_%H%M%S");
    let token: u128 = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let manifest_path = dir.join(format!("quarantine_{timestamp}_{:08x}.json", token as u32));

    let tmp = dir.join(format!(
        ".safedupes_manifest_{}_{:08x}.tmp",
        timestamp, token as u32
    ));
    {
        let mut file = File::create(&tmp).map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.write_all(
            serde_json::to_string_pretty(&data)
                .unwrap_or_default()
                .as_bytes(),
        )
        .map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.flush().ok();
        file.sync_all().map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
    }
    // Atomic publish; the temp file is always cleaned up.
    fs::rename(&tmp, &manifest_path).map_err(|source| {
        let _ = fs::remove_file(&tmp);
        CoreError::Io {
            path: manifest_path.clone(),
            source,
        }
    })?;
    Ok(manifest_path)
}

/// Load and structurally validate a manifest (v1 JSON, tolerant of
/// unknown extra fields written by other versions).
pub fn load_manifest(path: &Path) -> CoreResult<Value> {
    if !path.is_file() {
        return Err(CoreError::Manifest {
            message: format!("manifest not found: {}", path.display()),
        });
    }
    let text = fs::read_to_string(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let data: Value = serde_json::from_str(&text).map_err(|e| CoreError::Manifest {
        message: format!("invalid manifest JSON: {e}"),
    })?;
    if !data.is_object() || data.get("actions").and_then(Value::as_array).is_none() {
        return Err(CoreError::Manifest {
            message: "manifest has an invalid structure (missing actions array)".into(),
        });
    }
    Ok(data)
}

fn entry_field(entry: &Value, key: &str) -> Option<String> {
    entry.get(key).map(|v| match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        other => other.to_string(),
    })
}

/// True when the quarantined file still matches its recorded fingerprint.
pub fn verify_quarantined_file(
    quarantine_path: &Path,
    expected_digest: &str,
    expected_size: u64,
    config: &Config,
) -> bool {
    let Ok(meta) = fs::metadata(quarantine_path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != expected_size {
        return false;
    }
    compute_sha256(quarantine_path, config.chunk_size)
        .map(|d| d == expected_digest)
        .unwrap_or(false)
}

/// Restore every successful entry of a manifest without ever overwriting.
pub fn restore_from_manifest(
    manifest_path: &Path,
    dry_run: bool,
    config: &Config,
) -> CoreResult<RestoreAction> {
    let manifest = load_manifest(manifest_path)?;
    let mut action = RestoreAction {
        manifest_path: manifest_path.display().to_string(),
        ..Default::default()
    };

    for entry in manifest["actions"].as_array().cloned().unwrap_or_default() {
        let Some(original_path) = entry_field(&entry, "original_path") else {
            action.files_failed += 1;
            continue;
        };
        let Some(quarantine_path) = entry_field(&entry, "quarantine_path") else {
            action.files_failed += 1;
            continue;
        };
        let Ok(size) = entry_field(&entry, "size")
            .unwrap_or_default()
            .parse::<u64>()
        else {
            action.files_failed += 1;
            continue;
        };
        let Some(digest) = entry_field(&entry, "digest") else {
            action.files_failed += 1;
            continue;
        };

        let destination = PathBuf::from(&original_path);
        let source = PathBuf::from(&quarantine_path);

        // Invariant 1: never overwrite. Existing destination = conflict.
        if destination.exists() {
            action.conflicts_detected += 1;
            continue;
        }
        // Invariant 2: verify the quarantined copy before touching anything.
        if !verify_quarantined_file(&source, &digest, size, config) {
            action.files_failed += 1;
            continue;
        }
        if dry_run {
            action.files_restored += 1;
            continue;
        }

        // Invariant 3: publish without overwrite (hardlink fails on EEXIST),
        // with a verified temp copy for cross-device restores.
        if let Some(parent) = destination.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let published = match fs::hard_link(&source, &destination) {
            Ok(()) => Ok(()),
            Err(_) => copy_verified_without_overwrite(&source, &destination, &digest, size, config),
        };
        match published {
            Ok(()) => match fs::remove_file(&source) {
                Ok(()) => action.files_restored += 1,
                Err(_) => {
                    // The copy exists at the destination; source cleanup
                    // failure must not lose data, so report failure but
                    // keep both files for manual inspection.
                    action.files_failed += 1;
                }
            },
            Err(e) => {
                action.files_failed += 1;
                action.error_message = Some(e.to_string());
            }
        }
    }
    Ok(action)
}

fn copy_verified_without_overwrite(
    src: &Path,
    dst: &Path,
    expected_digest: &str,
    expected_size: u64,
    config: &Config,
) -> CoreResult<()> {
    use std::io::{BufReader, BufWriter, Read};
    let tmp = dst.with_extension("safedupes_restore_tmp");
    let result = (|| -> CoreResult<()> {
        let mut reader = BufReader::with_capacity(
            config.chunk_size,
            File::open(src).map_err(|source| CoreError::Io {
                path: src.to_path_buf(),
                source,
            })?,
        );
        let mut writer = BufWriter::with_capacity(
            config.chunk_size,
            File::create(&tmp).map_err(|source| CoreError::Io {
                path: tmp.clone(),
                source,
            })?,
        );
        let mut buf = vec![0u8; config.chunk_size];
        loop {
            let n = reader.read(&mut buf).map_err(|source| CoreError::Io {
                path: src.to_path_buf(),
                source,
            })?;
            if n == 0 {
                break;
            }
            writer
                .write_all(&buf[..n])
                .map_err(|source| CoreError::Io {
                    path: tmp.clone(),
                    source,
                })?;
        }
        writer.flush().ok();
        let file = writer.into_inner().map_err(|e| CoreError::Restore {
            message: format!("temp restore copy flush failed: {e}"),
            path: tmp.clone(),
        })?;
        file.sync_all().map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
        if !verify_quarantined_file(&tmp, expected_digest, expected_size, config) {
            return Err(CoreError::Restore {
                message: "temporary restored copy failed verification".into(),
                path: dst.to_path_buf(),
            });
        }
        fs::hard_link(&tmp, dst).map_err(|source| CoreError::Conflict {
            message: format!("destination appeared during restore: {source}"),
            path: dst.to_path_buf(),
        })?;
        Ok(())
    })();
    let _ = fs::remove_file(&tmp);
    result
}

/// Read-only preview of a restore: candidates, conflicts and missing files.
pub fn get_restore_preview(manifest_path: &Path) -> Value {
    let manifest = match load_manifest(manifest_path) {
        Ok(m) => m,
        Err(e) => return serde_json::json!({ "error": e.to_string() }),
    };
    let mut files = Vec::new();
    let mut conflicts = Vec::new();
    for entry in manifest["actions"].as_array().cloned().unwrap_or_default() {
        let Some(original_path) = entry_field(&entry, "original_path") else {
            continue;
        };
        let quarantine_path = entry_field(&entry, "quarantine_path").unwrap_or_default();
        let item = serde_json::json!({
            "original_path": original_path,
            "quarantine_path": quarantine_path,
            "size": entry.get("size").cloned().unwrap_or(Value::from(0)),
            "missing": !Path::new(&quarantine_path).is_file(),
        });
        if Path::new(&original_path).exists() {
            conflicts.push(item);
        } else {
            files.push(item);
        }
    }
    serde_json::json!({
        "created_at": manifest.get("created_at"),
        "total_files": files.len() + conflicts.len(),
        "files": files,
        "conflicts": conflicts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::QuarantineAction;

    fn workdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sd-man-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn sample_action(base: &Path, name: &str, status: MoveStatus) -> QuarantineAction {
        let src = base.join(name);
        fs::write(&src, format!("content of {name}")).unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let digest = compute_sha256(&src, 4096).unwrap();
        let qpath = base.join("quar").join(name);
        fs::create_dir_all(qpath.parent().unwrap()).unwrap();
        fs::rename(&src, &qpath).unwrap();
        QuarantineAction {
            original_path: src.display().to_string(),
            quarantine_path: qpath.display().to_string(),
            size,
            mtime: 1000.0,
            digest,
            group_id: 1,
            status,
            error_message: None,
            manifest_path: String::new(),
        }
    }

    #[test]
    fn manifest_roundtrip_and_restore() {
        let base = workdir("roundtrip");
        let actions = vec![sample_action(&base, "a.txt", MoveStatus::Success)];
        let manifest = create_manifest(&actions, Some(&base.join("manifests"))).unwrap();
        assert!(manifest.is_file());

        // Schema parity: version 1, actions array with the v0.1.0 fields.
        let raw = fs::read_to_string(&manifest).unwrap();
        let v: Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(v["version"], 1);
        for field in [
            "original_path",
            "quarantine_path",
            "size",
            "mtime",
            "digest",
            "group_id",
        ] {
            assert!(v["actions"][0].get(field).is_some(), "missing {field}");
        }
        assert!(v["summary"]["successful"].as_u64().unwrap() >= 1);

        // Restore: file comes back, quarantine copy is consumed.
        let result = restore_from_manifest(&manifest, false, &Config::default()).unwrap();
        assert_eq!(result.files_restored, 1);
        assert!(base.join("a.txt").is_file());
        assert!(!base.join("quar").join("a.txt").exists());
    }

    #[test]
    fn restore_never_overwrites_existing_destination() {
        let base = workdir("conflict");
        let actions = vec![sample_action(&base, "b.txt", MoveStatus::Success)];
        let manifest = create_manifest(&actions, Some(&base.join("manifests"))).unwrap();
        // Create an unexpected file at the restore destination.
        fs::write(base.join("b.txt"), b"someone else now").unwrap();
        let result = restore_from_manifest(&manifest, false, &Config::default()).unwrap();
        assert_eq!(result.conflicts_detected, 1);
        assert_eq!(result.files_restored, 0);
        assert_eq!(fs::read(base.join("b.txt")).unwrap(), b"someone else now");
        // The quarantined copy is untouched for manual resolution.
        assert!(base.join("quar").join("b.txt").exists());
    }

    #[test]
    fn restore_rejects_tampered_quarantine_file() {
        let base = workdir("tamper");
        let actions = vec![sample_action(&base, "c.txt", MoveStatus::Success)];
        let manifest = create_manifest(&actions, Some(&base.join("manifests"))).unwrap();
        fs::write(base.join("quar").join("c.txt"), b"tampered!!").unwrap();
        let result = restore_from_manifest(&manifest, false, &Config::default()).unwrap();
        assert_eq!(result.files_failed, 1);
        assert_eq!(result.files_restored, 0);
    }

    #[test]
    fn reads_v010_style_manifest() {
        let base = workdir("v010");
        // A manifest exactly as the Python version wrote it.
        let src = base.join("old.txt");
        fs::write(&src, b"old version file").unwrap();
        let digest = compute_sha256(&src, 4096).unwrap();
        let q = base.join("2026-01-01_abcd1234_old.txt");
        fs::create_dir_all(q.parent().unwrap()).unwrap();
        fs::rename(&src, &q).unwrap();
        let v = serde_json::json!({
            "version": 1,
            "created_at": "2026-01-01T00:00:00",
            "actions": [{
                "original_path": src.display().to_string(),
                "quarantine_path": q.display().to_string(),
                "size": q.metadata().unwrap().len(),
                "mtime": 1000.0,
                "digest": digest,
                "group_id": 1,
            }],
            "summary": {"total_files": 1, "successful": 1, "failed": 0},
        });
        let manifest = base.join("old_manifest.json");
        fs::write(&manifest, serde_json::to_string_pretty(&v).unwrap()).unwrap();
        let result = restore_from_manifest(&manifest, false, &Config::default()).unwrap();
        assert_eq!(result.files_restored, 1);
        assert!(src.is_file());
    }
}
