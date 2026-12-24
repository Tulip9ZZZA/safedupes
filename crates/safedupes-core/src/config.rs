//! Runtime configuration for scans, hashing, quarantine and safety rails.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Hash algorithm used for grouping and manifests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HashAlgorithm {
    /// Fast modern hash, default for grouping.
    Blake3,
    /// Compatibility digest, always written to manifests.
    Sha256,
}

impl HashAlgorithm {
    pub fn as_str(self) -> &'static str {
        match self {
            HashAlgorithm::Blake3 => "blake3",
            HashAlgorithm::Sha256 => "sha256",
        }
    }
}

/// Chunk size used by every streaming read (1 MiB, mirroring v0.1.0).
pub const DEFAULT_CHUNK_SIZE: usize = 1024 * 1024;

/// Default exclusion patterns carried over from Python v0.1.0.
pub const DEFAULT_EXCLUDES: &[&str] = &["@*", "*.tmp", "*.temp", "Thumbs.db", ".DS_Store"];

/// Paths the cleaner must never touch even if a rule matches.
pub const PROTECTED_PATHS: &[&str] = &[
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/lib",
    "/lib64",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/sys",
    "/usr",
    "/var/lib",
    "/boot/efi",
    "C:\\Windows",
    "C:\\Program Files",
    "C:\\Program Files (x86)",
    "C:\\ProgramData",
];

/// Whole-process configuration, constructed explicitly by the caller
/// (CLI defaults or GUI settings) and passed down through the engine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    /// Quarantine root. Default: `<data_dir>/quarantine`.
    pub quarantine_root: PathBuf,
    /// Manifest root. Default: `<data_dir>/manifests`.
    pub manifest_root: PathBuf,
    /// Snapshot root. Default: `<data_dir>/snapshots`.
    pub snapshot_root: PathBuf,
    /// Grouping algorithm for duplicate detection.
    pub hash_algorithm: HashAlgorithm,
    /// Streaming read size.
    pub chunk_size: usize,
    /// Glob patterns excluded on both file and directory names.
    pub exclude_patterns: Vec<String>,
    /// Follow symlinks while walking (kept `false` by default for safety).
    pub follow_symlinks: bool,
    /// Parallel hashing workers (0 = number of logical CPUs).
    pub max_workers: usize,
    /// Skip zero-byte files from exact grouping (they always match).
    pub skip_empty_files: bool,
    /// Decode images and compute perceptual fingerprints during scan.
    pub perceptual_enabled: bool,
    /// Only fingerprint files below this size (bytes) to bound RAM/time.
    pub perceptual_max_bytes: u64,
    /// dHash Hamming distance threshold for "similar" (0 to 64).
    pub dhash_threshold: u32,
    /// pHash Hamming distance threshold for "similar" (0 to 64).
    pub phash_threshold: u32,
}

impl Default for Config {
    fn default() -> Self {
        let data_dir = Config::data_dir();
        Config {
            quarantine_root: data_dir.join("quarantine"),
            manifest_root: data_dir.join("manifests"),
            snapshot_root: data_dir.join("snapshots"),
            hash_algorithm: HashAlgorithm::Blake3,
            chunk_size: DEFAULT_CHUNK_SIZE,
            exclude_patterns: DEFAULT_EXCLUDES.iter().map(|s| s.to_string()).collect(),
            follow_symlinks: false,
            max_workers: 0,
            skip_empty_files: false,
            perceptual_enabled: true,
            perceptual_max_bytes: 32 * 1024 * 1024,
            dhash_threshold: 8,
            phash_threshold: 10,
        }
    }
}

impl Config {
    /// Data directory: `$SAFEDUPES_HOME`, `$HOME/.safedupes`, or `%USERPROFILE%\.safedupes`.
    pub fn data_dir() -> PathBuf {
        if let Ok(home) = std::env::var("SAFEDUPES_HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home);
            }
        }
        if let Ok(home) = std::env::var("HOME") {
            if !home.trim().is_empty() {
                return PathBuf::from(home).join(".safedupes");
            }
        }
        if let Ok(profile) = std::env::var("USERPROFILE") {
            if !profile.trim().is_empty() {
                return PathBuf::from(profile).join(".safedupes");
            }
        }
        PathBuf::from(".safedupes")
    }

    /// Default config rooted at the standard data dir.
    pub fn with_default_paths() -> Self {
        Config::default()
    }

    /// True when a name matches any exclusion glob (fnmatch semantics).
    pub fn excludes(&self, name: &str) -> bool {
        crate::scanner::glob_match_any(&self.exclude_patterns, name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_excludes_match_baseline() {
        let cfg = Config::default();
        assert!(cfg.excludes("Thumbs.db"));
        assert!(cfg.excludes(".DS_Store"));
        assert!(cfg.excludes("@eaDir"));
        assert!(cfg.excludes("notes.tmp"));
        assert!(!cfg.excludes("photo.jpg"));
    }

    #[test]
    fn safedupes_home_env_overrides() {
        let dir = std::env::temp_dir().join(format!("sdhometest-{}", std::process::id()));
        // SAFEDUPES_HOME is only read here; restore immediately.
        let original = std::env::var("SAFEDUPES_HOME").ok();
        std::env::set_var("SAFEDUPES_HOME", &dir);
        let cfg = Config::with_default_paths();
        assert_eq!(cfg.quarantine_root, dir.join("quarantine"));
        if let Some(v) = original {
            std::env::set_var("SAFEDUPES_HOME", v);
        } else {
            std::env::remove_var("SAFEDUPES_HOME");
        }
    }
}
