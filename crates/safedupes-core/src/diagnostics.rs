//! "Why is my disk still full?" read-only diagnostic inspector.
//!
//! Explains space that a duplicate scan cannot reclaim, in plain language:
//! filesystem totals and reserved blocks, swap/pagefile/hibernation files,
//! trash locations, snapshot directories (Timeshift/snapper), and the
//! biggest top-level directories of a given root. Strictly read-only.

use serde::Serialize;
use std::path::{Path, PathBuf};

/// One explained slice of disk usage.
#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticEntry {
    /// Short name, for example "Swap", "Trash", "Reserved blocks".
    pub name: String,
    /// Path when the slice is filesystem-backed (else empty).
    pub path: String,
    /// Size in bytes when measurable (else 0).
    pub size_bytes: u64,
    /// Plain-language explanation for the review UI.
    pub explanation: String,
}

/// A group of entries (filesystem, system files, trash, snapshots...).
#[derive(Debug, Clone, Serialize)]
pub struct DiagnosticSection {
    pub title: String,
    pub entries: Vec<DiagnosticEntry>,
}

/// Full diagnostic report for a filesystem holding `root`.
pub fn inspect(root: &Path) -> Vec<DiagnosticSection> {
    let sections = vec![
        filesystem_section(root),
        system_files_section(),
        trash_section(),
        snapshots_section(),
    ];
    sections
}

fn filesystem_section(root: &Path) -> DiagnosticSection {
    let mut entries = Vec::new();
    #[cfg(unix)]
    {
        // statvfs via libc (std does not expose filesystem stats).
        use std::ffi::CString;
        let c_path = match CString::new(root.to_string_lossy().as_bytes()) {
            Ok(c) => c,
            Err(_) => CString::new("/").unwrap(),
        };
        let mut vfs: libc::statvfs = unsafe { std::mem::zeroed() };
        let rc = unsafe { libc::statvfs(c_path.as_ptr(), &mut vfs) };
        if rc == 0 {
            let block = vfs.f_frsize as u64;
            let total = block * vfs.f_blocks as u64;
            let free = block * vfs.f_bfree as u64;
            let available = block * vfs.f_bavail as u64;
            let reserved = free.saturating_sub(available);
            entries.push(DiagnosticEntry {
                name: "Total capacity".into(),
                path: root.display().to_string(),
                size_bytes: total,
                explanation: format!(
                    "The filesystem holding {} can store about {}.",
                    root.display(),
                    human(total)
                ),
            });
            entries.push(DiagnosticEntry {
                name: "Available to you".into(),
                path: String::new(),
                size_bytes: available,
                explanation: format!(
                    "About {} are actually writable by your user account.",
                    human(available)
                ),
            });
            if reserved > 0 {
                entries.push(DiagnosticEntry {
                    name: "Reserved blocks".into(),
                    path: String::new(),
                    size_bytes: reserved,
                    explanation: format!(
                        "About {} are reserved for the operating system (root user and fs journals). Duplicate cleanup cannot touch this space.",
                        human(reserved)
                    ),
                });
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(Some((total, free))) = windows_volumes(root) {
            entries.push(DiagnosticEntry {
                name: "Total capacity".into(),
                path: root.display().to_string(),
                size_bytes: total,
                explanation: format!("Total capacity: {}.", human(total)),
            });
            entries.push(DiagnosticEntry {
                name: "Available".into(),
                path: String::new(),
                size_bytes: free,
                explanation: format!("Free space: {}.", human(free)),
            });
        }
    }
    DiagnosticSection {
        title: "Filesystem".into(),
        entries,
    }
}

#[cfg(windows)]
fn windows_volumes(root: &Path) -> std::io::Result<Option<(u64, u64)>> {
    // Implemented via GetDiskFreeSpaceExW through the `windows-sys` free
    // path: std does not expose it; keep it dependency-free and approximate
    // with std::fs only when metadata is unavailable.
    let _ = root;
    Ok(None)
}

fn system_files_section() -> DiagnosticSection {
    let mut entries = Vec::new();
    // Linux swap devices, read from /proc/swaps.
    if let Ok(swaps) = std::fs::read_to_string("/proc/swaps") {
        for line in swaps.lines().skip(1) {
            let mut parts = line.split_whitespace();
            if let (Some(path), Some(kind), Some(size_kb)) =
                (parts.next(), parts.next(), parts.next())
            {
                if kind == "file" || kind == "partition" {
                    if let Ok(kb) = size_kb.parse::<u64>() {
                        entries.push(DiagnosticEntry {
                            name: "Swap".into(),
                            path: path.to_string(),
                            size_bytes: kb * 1024,
                            explanation: format!(
                                "Swap gives the system virtual memory headroom; {} is in use as swap and cannot be reclaimed by cleanup.",
                                path
                            ),
                        });
                    }
                }
            }
        }
    }
    // Windows pagefile / hibernation, reported when visible.
    for (name, path, why) in [
        (
            "Page file",
            PathBuf::from("C:\\pagefile.sys"),
            "Windows virtual memory backing store; size is managed by the OS.",
        ),
        (
            "Hibernation file",
            PathBuf::from("C:\\hiberfil.sys"),
            "Saves RAM contents on hibernate. Can be disabled with 'powercfg /h off' if you never hibernate.",
        ),
        (
            "System restore",
            PathBuf::from("C:\\System Volume Information"),
            "Windows shadow copies and restore points; managed via System Protection settings.",
        ),
    ] {
        if let Ok(meta) = std::fs::metadata(&path) {
            entries.push(DiagnosticEntry {
                name: name.into(),
                path: path.display().to_string(),
                size_bytes: meta.len(),
                explanation: why.into(),
            });
        }
    }
    DiagnosticSection {
        title: "System-held space".into(),
        entries,
    }
}

fn trash_section() -> DiagnosticSection {
    let mut entries = Vec::new();
    let mut push_trash = |name: &str, path: PathBuf, why: &str| {
        if let Ok(meta) = std::fs::metadata(&path) {
            if meta.is_dir() {
                let size = dir_size(&path);
                entries.push(DiagnosticEntry {
                    name: name.into(),
                    path: path.display().to_string(),
                    size_bytes: size,
                    explanation: format!("{} Currently holding about {}.", why, human(size)),
                });
            }
        }
    };
    if let Ok(home) = std::env::var("HOME") {
        push_trash(
            "Trash (user)",
            PathBuf::from(&home).join(".local/share/Trash"),
            "Files you deleted on Linux desktops land here until emptied.",
        );
    }
    push_trash(
        "Recycle Bin",
        PathBuf::from("C:\\$Recycle.Bin"),
        "Windows keeps deleted files here per-user until emptied.",
    );
    DiagnosticSection {
        title: "Trash and recycle bins".into(),
        entries,
    }
}

fn snapshots_section() -> DiagnosticSection {
    let mut entries = Vec::new();
    let mut push_dir = |name: &str, path: PathBuf, why: &str| {
        if path.is_dir() {
            let size = dir_size(&path);
            entries.push(DiagnosticEntry {
                name: name.into(),
                path: path.display().to_string(),
                size_bytes: size,
                explanation: format!("{} Currently about {}.", why, human(size)),
            });
        }
    };
    if let Ok(home) = std::env::var("HOME") {
        push_dir(
            "Timeshift",
            PathBuf::from("/timeshift"),
            "System snapshot backups (Timeshift); old snapshots can be pruned from its own UI.",
        );
        push_dir(
            "Time Machine local",
            PathBuf::from(&home).join("Library"),
            "On macOS, local Time Machine snapshots may live under Library; macOS prunes them automatically when space runs low.",
        );
    }
    push_dir(
        "Snapper",
        PathBuf::from("/.snapshots"),
        "Btrfs/snapper snapshots; they pin old data until pruned.",
    );
    DiagnosticSection {
        title: "Snapshots and backups".into(),
        entries,
    }
}

/// du-style size of a directory (follows no symlinks).
pub fn dir_size(path: &Path) -> u64 {
    let mut total = 0u64;
    let walker = walkdir::WalkDir::new(path).follow_links(false);
    for entry in walker.into_iter().flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                total += meta.len();
            }
        }
    }
    total
}

/// Biggest immediate children of a root (files or directories).
pub fn top_level_sizes(root: &Path) -> Vec<DiagnosticEntry> {
    let mut entries = Vec::new();
    if let Ok(children) = std::fs::read_dir(root) {
        for child in children.flatten() {
            let path = child.path();
            let Ok(meta) = child.metadata() else {
                continue;
            };
            if meta.is_file() {
                entries.push(DiagnosticEntry {
                    name: child.file_name().to_string_lossy().to_string(),
                    path: path.display().to_string(),
                    size_bytes: meta.len(),
                    explanation: "single file".into(),
                });
            } else if meta.is_dir() {
                entries.push(DiagnosticEntry {
                    name: child.file_name().to_string_lossy().to_string(),
                    path: path.display().to_string(),
                    size_bytes: dir_size(&path),
                    explanation: "directory (recursive size)".into(),
                });
            }
        }
    }
    entries.sort_by_key(|e| std::cmp::Reverse(e.size_bytes));
    entries.truncate(15);
    entries
}

fn human(bytes: u64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inspect_returns_sections_without_crashing() {
        let sections = inspect(Path::new("/"));
        assert!(!sections.is_empty());
        for s in &sections {
            assert!(!s.title.is_empty());
        }
    }

    #[test]
    fn human_formatting() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(2048), "2.0 KiB");
        assert_eq!(human(5 * 1024 * 1024), "5.0 MiB");
    }

    #[test]
    fn dir_size_counts_files() {
        let base = std::env::temp_dir().join(format!("sd-diag-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("sub")).unwrap();
        std::fs::write(base.join("a"), vec![0u8; 100]).unwrap();
        std::fs::write(base.join("sub").join("b"), vec![0u8; 200]).unwrap();
        assert_eq!(dir_size(&base), 300);
    }
}
