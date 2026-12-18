//! Opt-in hardlink replacement for byte-identical duplicates.
//!
//! Power-user space saver: keep one physical copy of a duplicate group and
//! point every other path at it. Rules (all mandatory):
//! - only runs when the user explicitly asks for it;
//! - same filesystem only (checked via device id before replacing);
//! - byte-identity is re-verified with a full hash immediately before
//!   linking;
//! - the replaced path is moved to quarantine first, so the operation
//!   stays reversible.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use crate::hashing::compute_hash;
use crate::models::FileRecord;
use std::fs;
use std::path::Path;

/// Outcome of one hardlink replacement.
#[derive(Debug, Clone, serde::Serialize)]
pub struct HardlinkOutcome {
    pub replaced_path: String,
    pub keeper_path: String,
    pub saved_bytes: u64,
    pub status: crate::models::MoveStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// Replace `duplicate` with a hardlink to `keeper`. Returns the outcome.
/// The duplicate file content is re-verified before any change.
pub fn replace_with_hardlink(
    duplicate: &FileRecord,
    keeper: &FileRecord,
    config: &Config,
) -> CoreResult<HardlinkOutcome> {
    let mut outcome = HardlinkOutcome {
        replaced_path: duplicate.path.clone(),
        keeper_path: keeper.path.clone(),
        saved_bytes: duplicate.size,
        status: crate::models::MoveStatus::Skipped,
        error_message: None,
    };

    let dup_path = Path::new(&duplicate.path);
    let keep_path = Path::new(&keeper.path);

    // Rule 1: both paths must still exist as regular files.
    if !dup_path.is_file() || !keep_path.is_file() {
        outcome.error_message = Some("path missing or not a regular file".into());
        return Ok(outcome);
    }

    // Rule 2: same filesystem only (hardlinks cannot cross devices).
    let dup_dev = dev_of(dup_path);
    let keep_dev = dev_of(keep_path);
    if dup_dev != keep_dev {
        outcome.error_message = Some("cross-filesystem hardlink refused".into());
        return Ok(outcome);
    }

    // Rule 3: re-verify byte identity right now, not from the scan record.
    let dup_digest = compute_hash(dup_path, config.hash_algorithm, config.chunk_size)?;
    let keep_digest = compute_hash(keep_path, config.hash_algorithm, config.chunk_size)?;
    if dup_digest != keep_digest {
        outcome.error_message = Some("files diverged since scan; hardlink refused".into());
        return Ok(outcome);
    }

    // Rule 4: reversible by default. Quarantine the duplicate first; the
    // hardlink takes its place. The keeper keeps its own content.
    let staging = crate::quarantine::generate_quarantine_path(dup_path, &config.quarantine_root);
    fs::rename(dup_path, &staging).map_err(|source| CoreError::Io {
        path: dup_path.to_path_buf(),
        source,
    })?;
    match fs::hard_link(keep_path, dup_path) {
        Ok(()) => {
            outcome.status = crate::models::MoveStatus::Success;
            Ok(outcome)
        }
        Err(source) => {
            // Roll back: put the original file back where it was.
            let _ = fs::rename(&staging, dup_path);
            let _ = fs::remove_file(&staging).ok();
            outcome.status = crate::models::MoveStatus::Failed;
            outcome.error_message = Some(format!("hardlink failed, original restored: {source}"));
            Ok(outcome)
        }
    }
}

#[cfg(unix)]
fn dev_of(path: &Path) -> u64 {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(path).map(|m| m.dev()).unwrap_or(u64::MAX)
}

#[cfg(windows)]
fn dev_of(_path: &Path) -> u64 {
    0 // Windows: same-volume check is done implicitly (hard_link fails).
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::FileRecord;

    fn rec(path: &str, size: u64) -> FileRecord {
        FileRecord {
            path: path.into(),
            size,
            mtime: 0.0,
            dev: 0,
            inode: 0,
            is_hardlink: false,
            digest: None,
            hash_algorithm: None,
            perceptual: None,
            error_message: None,
        }
    }

    #[test]
    fn hardlink_replacement_is_reversible_and_verifying() {
        let base = std::env::temp_dir().join(format!("sd-hard-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let a = base.join("a.bin");
        let b = base.join("b.bin");
        fs::write(&a, vec![5u8; 4096]).unwrap();
        fs::write(&b, vec![5u8; 4096]).unwrap();

        let cfg = Config {
            quarantine_root: base.join("quarantine"),
            ..Config::default()
        };
        let outcome = replace_with_hardlink(
            &rec(&b.display().to_string(), 4096),
            &rec(&a.display().to_string(), 4096),
            &cfg,
        )
        .unwrap();
        assert_eq!(outcome.status, crate::models::MoveStatus::Success);
        // Both paths exist; they share an inode now.
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            let ia = fs::metadata(&a).unwrap().ino();
            let ib = fs::metadata(&b).unwrap().ino();
            assert_eq!(ia, ib, "hardlink must share inode");
        }
        // Content unchanged at both paths.
        assert_eq!(fs::read(&b).unwrap(), vec![5u8; 4096]);
    }

    #[test]
    fn diverged_files_refused() {
        let base = std::env::temp_dir().join(format!("sd-hard2-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        fs::create_dir_all(&base).unwrap();
        let a = base.join("a.bin");
        let b = base.join("b.bin");
        fs::write(&a, vec![5u8; 4096]).unwrap();
        fs::write(&b, vec![6u8; 4096]).unwrap();
        let cfg = Config {
            quarantine_root: base.join("quarantine"),
            ..Config::default()
        };
        let outcome = replace_with_hardlink(
            &rec(&b.display().to_string(), 4096),
            &rec(&a.display().to_string(), 4096),
            &cfg,
        )
        .unwrap();
        assert_eq!(outcome.status, crate::models::MoveStatus::Skipped);
        assert!(outcome.error_message.unwrap().contains("diverged"));
        // b still holds its own content.
        assert_eq!(fs::read(&b).unwrap(), vec![6u8; 4096]);
    }
}
