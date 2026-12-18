//! Domain models shared across the SafeDupes crates.
//!
//! Serialization here is also the JSON contract used by the CLI in
//! `--json` mode, so field names are part of the public interface.

use serde::{Deserialize, Serialize};

/// One file observed during a scan.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileRecord {
    /// Absolute, symlink-resolved path recorded during the scan.
    pub path: String,
    /// Size in bytes at scan time.
    pub size: u64,
    /// Modification time in seconds (fractional) at scan time.
    pub mtime: f64,
    /// Device + inode pair as seen by `lstat` (unfollowed).
    #[serde(default)]
    pub dev: u64,
    #[serde(default)]
    pub inode: u64,
    /// Hardlink count above 1.
    #[serde(default)]
    pub is_hardlink: bool,
    /// Full digest (hex), if hashing succeeded.
    #[serde(default)]
    pub digest: Option<String>,
    /// Algorithm used for `digest` ("blake3" or "sha256").
    #[serde(default)]
    pub hash_algorithm: Option<String>,
    /// Perceptual fingerprint when the file is a decodable image.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub perceptual: Option<PerceptualFingerprint>,
    /// Non-fatal error recorded while walking or hashing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

impl FileRecord {
    /// Leaf name, computed from the stored path.
    pub fn filename(&self) -> &str {
        self.path.rsplit(['/', '\\']).next().unwrap_or(&self.path)
    }
}

/// Perceptual fingerprint of a decodable image (all three 64-bit hashes).
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
pub struct PerceptualFingerprint {
    /// Average hash: 8x8 mean threshold.
    pub ahash: u64,
    /// Difference hash: 9x8 horizontal gradient.
    pub dhash: u64,
    /// Perceptual hash: 32x32 DCT, 8x8 low-frequency median threshold.
    pub phash: u64,
}

/// Status of a single quarantine (or restore) move.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum MoveStatus {
    Success,
    Failed,
    Skipped,
}

/// A group of byte-identical files (same size, same full digest).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DuplicateGroup {
    pub id: u32,
    pub digest: String,
    pub algorithm: String,
    pub size: u64,
    pub files: Vec<FileRecord>,
    /// Index into `files` of the recommended keeper.
    pub keeper_index: usize,
    /// Human-readable explanation of the keeper choice.
    pub keeper_reason: String,
    /// Bytes reclaimable by quarantining every non-keeper copy.
    pub reclaimable_bytes: u64,
}

/// A cluster of visually similar (not byte-identical) images.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SimilarGroup {
    pub id: u32,
    /// Mean pairwise similarity score in [0, 1].
    pub similarity: f64,
    pub files: Vec<FileRecord>,
    pub keeper_index: usize,
    pub keeper_reason: String,
}

/// Metadata about a completed scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanSummary {
    pub roots: Vec<String>,
    pub files_scanned: u64,
    pub total_bytes: u64,
    pub errors: Vec<String>,
    pub started_at: String,
    pub finished_at: String,
    /// Wall-clock scan+hash duration in milliseconds.
    pub duration_ms: u128,
}

/// Result of one quarantined file.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct QuarantineAction {
    pub original_path: String,
    pub quarantine_path: String,
    pub size: u64,
    pub mtime: f64,
    pub digest: String,
    pub group_id: u32,
    pub status: MoveStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    #[serde(default)]
    pub manifest_path: String,
}

/// Result of a manifest restore pass.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RestoreAction {
    pub manifest_path: String,
    pub files_restored: u32,
    pub conflicts_detected: u32,
    pub files_failed: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
}

/// A single file-level finding for the reclamation suites
/// (large files, old files, hygiene).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub kind: FindingKind,
    pub path: String,
    pub size: u64,
    pub mtime: f64,
    /// Human explanation (for example "empty file", "broken symlink target").
    pub detail: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FindingKind {
    LargeFile,
    OldFile,
    EmptyFile,
    EmptyDir,
    BrokenSymlink,
}

/// One candidate produced by the junk/cache cleaner rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanCandidate {
    pub rule_id: String,
    pub path: String,
    pub size: u64,
    pub mtime: f64,
}
