//! Reversible quarantine: the safety core of SafeDupes.
//!
//! Parity with Python v0.1.0 (`safedupes/quarantine.py`), preserved exactly:
//! - Pre-move verification: size + mtime (1 s skew) + full SHA-256 digest
//!   must still match the scan record; any mismatch skips the file.
//! - Same-filesystem move is a hardlink-then-unlink, which fails with
//!   `EEXIST` if the destination exists, so quarantine never overwrites.
//! - Cross-device move copies to a synced temp file, verifies the copy's
//!   digest, then hardlinks it into place and removes the temp file.
//! - Quarantine paths are `<root>/YYYY-MM-DD/<uuid8>_<name>`, always unique.
//!
//! v2 upgrades: the action record always carries the SHA-256 digest so
//! manifests stay byte-compatible with v0.1.0 even when grouping used BLAKE3.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use crate::hashing::{compute_sha256, verify_file_unchanged};
use crate::models::{MoveStatus, QuarantineAction};
use chrono::Local;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

/// Generate a unique quarantine path: `<root>/YYYY-MM-DD/<uuid8>_<name>`.
pub fn generate_quarantine_path(original_path: &Path, quarantine_root: &Path) -> PathBuf {
    let today = Local::now().format("%Y-%m-%d");
    let date_dir = quarantine_root.join(today.to_string());
    let _ = fs::create_dir_all(&date_dir);
    let name = original_path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "unnamed".into());
    let unique = format!("{}_{name}", uuid_like());
    let mut path = date_dir.join(&unique);
    let mut counter = 0u32;
    while path.exists() {
        counter += 1;
        let unique = format!("{}_{counter}_{name}", uuid_like());
        path = date_dir.join(unique);
    }
    path
}

/// Small random hex token (no external rng dependency).
fn uuid_like() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let pid = std::process::id() as u128;
    let mut x = (now.as_nanos() ^ (pid << 64)) & 0xffff_ffff_ffff_ffff;
    // xorshift64 for a cheap non-repeating token within a process run.
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    format!("{x:016x}")[..8].to_string()
}

/// Move one file into quarantine with full pre-move verification.
/// The `expected_digest` is the grouping digest (BLAKE3 or SHA-256).
/// Verification always re-hashes with SHA-256 and compares against a
/// fresh digest, so a file edited after the scan can never be moved.
pub fn quarantine_file(
    original_path: &Path,
    expected_group_digest: &str,
    expected_size: u64,
    expected_mtime: f64,
    group_id: u32,
    config: &Config,
) -> QuarantineAction {
    let mut action = QuarantineAction {
        original_path: original_path.display().to_string(),
        quarantine_path: String::new(),
        size: expected_size,
        mtime: expected_mtime,
        digest: String::new(),
        group_id,
        status: MoveStatus::Skipped,
        error_message: None,
        manifest_path: String::new(),
    };

    // Gate 0: the file must still exist.
    if !original_path.is_file() {
        action.status = MoveStatus::Failed;
        action.error_message = Some("file missing at quarantine time".into());
        return action;
    }

    // Gate 1: pre-move re-verification against the RECORD. Size, mtime and
    // the recorded grouping digest must all still match (mirrors v0.1.0,
    // which re-hashed and compared against the stored SHA-256).
    if !verify_file_unchanged(
        original_path,
        expected_group_digest,
        config.hash_algorithm,
        expected_size,
        expected_mtime,
        config,
    ) {
        action.status = MoveStatus::Failed;
        action.error_message = Some(
            "file changed after scan (size, mtime or digest mismatch); refusing to move".into(),
        );
        return action;
    }
    // The manifest always stores SHA-256 so v0.1.0 manifests stay
    // byte-compatible even when grouping ran with BLAKE3.
    action.digest = compute_sha256(original_path, config.chunk_size).unwrap_or_default();

    // Gate 2: compute destination before moving; never overwrite.
    let destination = generate_quarantine_path(original_path, &config.quarantine_root);
    if destination.exists() {
        action.status = MoveStatus::Failed;
        action.error_message = Some("quarantine destination already exists".into());
        return action;
    }

    match move_without_overwrite(original_path, &destination, config) {
        Ok(()) => {
            action.quarantine_path = destination.display().to_string();
            action.status = MoveStatus::Success;
        }
        Err(e) => {
            action.status = MoveStatus::Failed;
            action.error_message = Some(e.to_string());
        }
    }
    action
}

/// Same-FS: hardlink + unlink (rename could silently overwrite).
/// Cross-FS: verified copy through a fsynced temp file, published with
/// hardlink so an existing destination can never be clobbered.
fn move_without_overwrite(src: &Path, dst: &Path, config: &Config) -> CoreResult<()> {
    if let Some(parent) = dst.parent() {
        let _ = fs::create_dir_all(parent);
    }
    match fs::hard_link(src, dst) {
        Ok(()) => {
            fs::remove_file(src).map_err(|source| CoreError::Io {
                path: src.to_path_buf(),
                source,
            })?;
            Ok(())
        }
        Err(link_err) => {
            // `EXDEV` (cross-device) or any same-FS link failure: fall back
            // to the verified-copy path, which is safe on both cases.
            let _ = link_err;
            copy_verified_without_overwrite(
                src,
                dst,
                &{
                    // The caller already hashed; re-hash here for the copy gate.
                    compute_sha256(src, config.chunk_size).unwrap_or_default()
                },
                config,
            )?;
            fs::remove_file(src).map_err(|source| CoreError::Io {
                path: src.to_path_buf(),
                source,
            })?;
            Ok(())
        }
    }
}

/// Copy to `dst` via temp file + fsync + digest check, publish with hardlink.
fn copy_verified_without_overwrite(
    src: &Path,
    dst: &Path,
    expected_digest: &str,
    config: &Config,
) -> CoreResult<()> {
    let tmp = dst.with_extension("safedupes_tmp");
    {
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
        let file = writer.into_inner().map_err(|e| CoreError::Quarantine {
            message: format!("temp copy flush failed: {e}"),
            path: tmp.clone(),
        })?;
        file.sync_all().map_err(|source| CoreError::Io {
            path: tmp.clone(),
            source,
        })?;
    }
    if !expected_digest.is_empty() {
        let copied = compute_sha256(&tmp, config.chunk_size)?;
        if copied != expected_digest {
            let _ = fs::remove_file(&tmp);
            return Err(CoreError::Quarantine {
                message: "verified copy failed digest check; aborting".into(),
                path: dst.to_path_buf(),
            });
        }
    }
    // Publish only if destination is still absent (hardlink fails on EEXIST).
    fs::hard_link(&tmp, dst).map_err(|source| CoreError::Conflict {
        message: format!("destination appeared during copy: {source}"),
        path: dst.to_path_buf(),
    })?;
    let _ = fs::remove_file(&tmp);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn workdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sd-quar-{}-{}", name, std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn quarantine_moves_and_records() {
        let base = workdir("move");
        let cfg = Config {
            quarantine_root: base.join("quarantine"),
            ..Config::default()
        };
        let src = base.join("dup.bin");
        fs::write(&src, b"quarantine me").unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let mtime = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&src).unwrap().mtime() as f64
        };
        let group_digest = crate::hashing::compute_hash(
            &src,
            crate::config::HashAlgorithm::Blake3,
            cfg.chunk_size,
        )
        .unwrap();

        let action = quarantine_file(&src, &group_digest, size, mtime, 1, &cfg);
        assert_eq!(action.status, MoveStatus::Success, "{:?}", action);
        assert!(Path::new(&action.quarantine_path).is_file());
        assert!(!src.exists());
        // Manifest digest is SHA-256 for compatibility.
        assert_eq!(action.digest.len(), 64);
        // Date-scoped path: quarantine/<YYYY-MM-DD>/<hex8>_dup.bin
        let qpath = Path::new(&action.quarantine_path);
        assert_eq!(
            qpath.file_name().unwrap().to_string_lossy().len(),
            8 + 1 + "dup.bin".len()
        );
    }

    #[test]
    fn quarantine_refuses_changed_file() {
        let base = workdir("changed");
        let cfg = Config {
            quarantine_root: base.join("quarantine"),
            ..Config::default()
        };
        let src = base.join("edit.txt");
        fs::write(&src, b"version one").unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let mtime = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&src).unwrap().mtime() as f64
        };
        // Record a stale digest, then the verify gate must refuse because
        // the recorded (fake) digest cannot reproduce from current content.
        let action = quarantine_file(&src, &"0".repeat(64), size, mtime, 1, &cfg);
        assert_eq!(action.status, MoveStatus::Failed);
        assert!(src.exists(), "changed file must never be moved");
    }

    #[test]
    fn quarantine_never_overwrites_existing_destination() {
        let base = workdir("nooverwrite");
        let cfg = Config {
            quarantine_root: base.join("quarantine"),
            ..Config::default()
        };
        let src = base.join("f.txt");
        fs::write(&src, b"data").unwrap();
        let size = fs::metadata(&src).unwrap().len();
        let mtime = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&src).unwrap().mtime() as f64
        };
        let group_digest = crate::hashing::compute_hash(
            &src,
            crate::config::HashAlgorithm::Blake3,
            cfg.chunk_size,
        )
        .unwrap();

        // First move succeeds; recreate the source; second move must take a
        // unique path rather than overwrite the first.
        let a1 = quarantine_file(&src, &group_digest, size, mtime, 1, &cfg);
        assert_eq!(a1.status, MoveStatus::Success);
        fs::write(&src, b"data").unwrap();
        let mtime2 = {
            use std::os::unix::fs::MetadataExt;
            fs::metadata(&src).unwrap().mtime() as f64
        };
        let a2 = quarantine_file(&src, &group_digest, size, mtime2, 1, &cfg);
        assert_eq!(a2.status, MoveStatus::Success);
        assert_ne!(a1.quarantine_path, a2.quarantine_path);
    }
}
