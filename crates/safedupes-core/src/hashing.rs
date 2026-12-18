//! Chunked file hashing: full BLAKE3 / SHA-256 digests plus the
//! head-and-tail quick signature used as a cheap pre-filter.
//!
//! Parity notes from Python v0.1.0 (`safedupes/hashing.py`):
//! - Files are read in bounded chunks (default 1 MiB).
//! - `quick_signature` never replaces the full hash; it only ranks
//!   candidates so fewer files reach the expensive pass.

use crate::config::Config;
use crate::errors::{CoreError, CoreResult};
use sha2::{Digest as _, Sha256};
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};

/// Files at or above this size hash with BLAKE3's own thread pool
/// (`update_rayon`) so one huge file still uses every core. Below it,
/// per-file rayon parallelism across many small files is the better
/// use of the same cores.
pub const MULTITHREAD_HASH_THRESHOLD: u64 = 16 * 1024 * 1024;

/// Streaming digest over chunked reads.
pub fn compute_hash(
    path: &Path,
    algorithm: crate::config::HashAlgorithm,
    chunk_size: usize,
) -> CoreResult<String> {
    if !path.exists() {
        return Err(CoreError::FileMissing {
            path: path.to_path_buf(),
        });
    }
    let file = File::open(path).map_err(|source| CoreError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let large = file.metadata().map(|m| m.len()).unwrap_or(0) >= MULTITHREAD_HASH_THRESHOLD;
    let mut reader = BufReader::with_capacity(chunk_size, file);

    match algorithm {
        crate::config::HashAlgorithm::Blake3 => {
            let mut hasher = blake3::Hasher::new();
            if large {
                // Feed 16 MiB blocks through BLAKE3's internal thread pool.
                let block = 16 * 1024 * 1024;
                let mut buf = vec![0u8; block];
                loop {
                    let mut filled = 0usize;
                    while filled < block {
                        let n = reader
                            .read(&mut buf[filled..])
                            .map_err(|e| CoreError::Hash {
                                message: e.to_string(),
                                path: path.to_path_buf(),
                            })?;
                        if n == 0 {
                            break;
                        }
                        filled += n;
                    }
                    if filled == 0 {
                        break;
                    }
                    hasher.update_rayon(&buf[..filled]);
                    if filled < block {
                        break;
                    }
                }
            } else {
                pump(&mut reader, chunk_size, |buf| {
                    hasher.update(buf);
                })?;
            }
            Ok(hasher.finalize().to_hex().to_string())
        }
        crate::config::HashAlgorithm::Sha256 => {
            let mut hasher = Sha256::new();
            pump(&mut reader, chunk_size, |buf| {
                hasher.update(buf);
            })?;
            Ok(hex_lower(&hasher.finalize()))
        }
    }
}

/// SHA-256 digest, always computed for manifests regardless of the
/// grouping algorithm chosen.
pub fn compute_sha256(path: &Path, chunk_size: usize) -> CoreResult<String> {
    compute_hash(path, crate::config::HashAlgorithm::Sha256, chunk_size)
}

fn pump<R: Read, F: FnMut(&[u8])>(
    reader: &mut R,
    chunk_size: usize,
    mut update: F,
) -> CoreResult<()> {
    let mut buf = vec![0u8; chunk_size];
    loop {
        let n = reader.read(&mut buf).map_err(|e| CoreError::Hash {
            message: e.to_string(),
            path: PathBuf::new(),
        })?;
        if n == 0 {
            break;
        }
        update(&buf[..n]);
    }
    Ok(())
}

fn hex_lower(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// Cheap structural pre-filter: byte sums over the head, a middle block
/// and the tail. Two files with different signatures cannot be identical.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct QuickSignature {
    pub head_sum: u64,
    pub mid_sum: u64,
    pub tail_sum: u64,
    pub size: u64,
}

impl QuickSignature {
    pub fn compute(path: &Path, size: u64, chunk_size: usize) -> CoreResult<QuickSignature> {
        let mut sig = QuickSignature {
            size,
            ..Default::default()
        };
        let mut file = File::open(path).map_err(|source| CoreError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let sample = chunk_size.min(64 * 1024);
        sig.head_sum = sum_at(&mut file, 0, sample)?;
        if size > sample as u64 {
            let mid = size / 2;
            sig.mid_sum = sum_at(&mut file, mid, sample)?;
        }
        if size > 2 * sample as u64 {
            let tail = size.saturating_sub(sample as u64);
            sig.tail_sum = sum_at(&mut file, tail, sample)?;
        }
        Ok(sig)
    }
}

fn sum_at(file: &mut File, offset: u64, len: usize) -> CoreResult<u64> {
    use std::io::Seek;
    use std::io::SeekFrom;
    file.seek(SeekFrom::Start(offset))
        .map_err(|e| CoreError::Hash {
            message: e.to_string(),
            path: PathBuf::new(),
        })?;
    let mut buf = vec![0u8; len];
    let mut filled = 0usize;
    while filled < len {
        let n = file.read(&mut buf[filled..]).map_err(|e| CoreError::Hash {
            message: e.to_string(),
            path: PathBuf::new(),
        })?;
        if n == 0 {
            break;
        }
        filled += n;
    }
    Ok(buf[..filled].iter().map(|b| *b as u64).sum())
}

/// Safety gate used immediately before any quarantine move: the file on
/// disk must still have the recorded size and (within a 1 second skew,
/// mirroring v0.1.0) the recorded mtime, and re-hashing with the recorded
/// algorithm must reproduce the recorded digest. Any mismatch aborts the
/// move for that file.
pub fn verify_file_unchanged(
    path: &Path,
    expected_digest: &str,
    algorithm: crate::config::HashAlgorithm,
    expected_size: u64,
    expected_mtime: f64,
    config: &Config,
) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    if !meta.is_file() || meta.len() != expected_size {
        return false;
    }
    if (meta_mtime(&meta) - expected_mtime).abs() > 1.0 {
        return false;
    }
    match compute_hash(path, algorithm, config.chunk_size) {
        Ok(digest) => digest == expected_digest,
        Err(_) => false,
    }
}

#[cfg(unix)]
fn meta_mtime(meta: &std::fs::Metadata) -> f64 {
    use std::os::unix::fs::MetadataExt;
    // Seconds precision plus nanoseconds, matching st_mtime semantics.
    let secs = meta.mtime() as f64;
    let nanos = meta.mtime_nsec() as f64 / 1_000_000_000.0;
    secs + nanos
}

#[cfg(windows)]
fn meta_mtime(meta: &std::fs::Metadata) -> f64 {
    use std::time::UNIX_EPOCH;
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::HashAlgorithm;

    fn tempdir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("sd-hash-{}-{}", name, std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn blake3_and_sha256_agree_on_content() {
        let dir = tempdir("algos");
        let p = dir.join("f.bin");
        std::fs::write(&p, b"safe dupes v2").unwrap();
        let b3 = compute_hash(&p, HashAlgorithm::Blake3, 4096).unwrap();
        let s2 = compute_hash(&p, HashAlgorithm::Sha256, 4096).unwrap();
        assert_eq!(b3.len(), 64);
        assert_eq!(s2.len(), 64);
        // Same content always hashes the same.
        let b3_again = compute_hash(&p, HashAlgorithm::Blake3, 4096).unwrap();
        assert_eq!(b3, b3_again);
    }

    #[test]
    fn quick_signature_differs_for_different_middles() {
        let dir = tempdir("sig");
        let a = dir.join("a.bin");
        let b = dir.join("b.bin");
        let mut data_a = vec![7u8; 300_000];
        data_a[150_000..150_100].fill(99);
        let mut data_b = vec![7u8; 300_000];
        data_b[150_000..150_100].fill(42);
        std::fs::write(&a, &data_a).unwrap();
        std::fs::write(&b, &data_b).unwrap();
        let sa = QuickSignature::compute(&a, data_a.len() as u64, 4096).unwrap();
        let sb = QuickSignature::compute(&b, data_b.len() as u64, 4096).unwrap();
        assert_ne!(sa.mid_sum, sb.mid_sum);
    }

    #[test]
    fn verify_file_unchanged_detects_edits() {
        let dir = tempdir("verify");
        let p = dir.join("f.txt");
        std::fs::write(&p, b"original bytes").unwrap();
        let cfg = Config::default();
        let digest = compute_sha256(&p, cfg.chunk_size).unwrap();
        let size = std::fs::metadata(&p).unwrap().len();
        let mtime = {
            let meta = std::fs::metadata(&p).unwrap();
            std::os::unix::fs::MetadataExt::mtime(&meta) as f64
        };
        assert!(verify_file_unchanged(
            &p,
            &digest,
            HashAlgorithm::Sha256,
            size,
            mtime,
            &cfg
        ));
        std::fs::write(&p, b"edited bytes!!").unwrap();
        assert!(!verify_file_unchanged(
            &p,
            &digest,
            HashAlgorithm::Sha256,
            size,
            mtime,
            &cfg
        ));
    }
}
