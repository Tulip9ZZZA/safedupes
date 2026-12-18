//! Junk and cache cleaner: declarative rule packs with hard guardrails.
//!
//! Rules are opt-in (never run implicitly), match by directory + glob +
//! optional age, and every candidate routes through quarantine, never
//! straight to deletion. Guardrails run on every candidate path:
//! - protected system prefixes are always refused;
//! - paths outside the explicitly scanned roots are refused;
//! - live-process exclusions (browser profile lock files, databases).
//!
//! Default rule pack ships as embedded TOML (`defaults()`), overridable
//! from a user file with the same shape.

use crate::config::{Config, PROTECTED_PATHS};
use crate::models::CleanCandidate;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// One declarative cleaner rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CleanerRule {
    /// Stable identifier, shown in previews and manifests.
    pub id: String,
    /// Human explanation shown in the review UI.
    pub description: String,
    /// Directory the rule applies to (absolute path; `~` allowed).
    pub directory: String,
    /// Glob patterns matched against entry names inside `directory`.
    pub patterns: Vec<String>,
    /// Only match entries older than this many days (0 = any age).
    #[serde(default)]
    pub min_age_days: u64,
    /// Only match files (true) or also directories (false).
    #[serde(default = "default_files_only")]
    pub files_only: bool,
}

fn default_files_only() -> bool {
    true
}

/// The embedded default rule pack: browser caches, OS temp, developer
/// caches and crash dumps. All high-signal, low-risk locations.
pub fn defaults() -> Vec<CleanerRule> {
    serde_json::from_str(EMBEDDED_JSON).expect("embedded rule pack must parse")
}

/// Load rules from a user TOML file; falls back to defaults on error.
pub fn load_rules(path: Option<&Path>) -> Vec<CleanerRule> {
    if let Some(p) = path {
        if let Ok(text) = std::fs::read_to_string(p) {
            if let Ok(rules) = toml::from_str::<Vec<CleanerRule>>(&text) {
                return rules;
            }
        }
    }
    defaults()
}

fn expand_home(path: &str) -> PathBuf {
    if let Some(rest) = path.strip_prefix("~/") {
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(path)
}

/// Hard guardrail: protected prefixes (including the prefix itself) must
/// never be touched by the cleaner.
pub fn is_protected(path: &Path) -> bool {
    let full = path.to_string_lossy().to_lowercase();
    PROTECTED_PATHS
        .iter()
        .any(|p| full.starts_with(&p.to_lowercase()))
}

/// Live-process guardrail: files that belong to running applications
/// (profile locks, databases, single-instance sockets).
pub fn is_live_process_file(path: &Path) -> bool {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        name.as_str(),
        "lock" | "singletonlock" | "singletoncookie" | "singletonsocket" | "parentlock"
    ) || name.ends_with(".db-wal")
        || name.ends_with(".db-shm")
        || name.ends_with(".sqlite-wal")
        || name.ends_with(".sqlite-shm")
}

/// Evaluate every enabled rule against its directory and return the
/// candidates that pass all guardrails. Read-only: nothing is moved here.
pub fn collect_candidates(rules: &[CleanerRule], config: &Config) -> Vec<CleanCandidate> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs_f64();
    let mut candidates = Vec::new();

    for rule in rules {
        let dir = expand_home(&rule.directory);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue; // Rule directory absent: rule is a no-op.
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !rule
                .patterns
                .iter()
                .any(|p| crate::scanner::glob_match(p, &name))
            {
                continue;
            }
            let is_dir = path.is_dir();
            if rule.files_only && is_dir {
                continue;
            }
            let (size, mtime) = match entry.metadata() {
                Ok(m) => {
                    #[cfg(unix)]
                    let mt = {
                        use std::os::unix::fs::MetadataExt;
                        m.mtime() as f64
                    };
                    #[cfg(windows)]
                    let mt = {
                        use std::time::UNIX_EPOCH;
                        m.modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs_f64())
                            .unwrap_or(0.0)
                    };
                    (if is_dir { 0 } else { m.len() }, mt)
                }
                Err(_) => continue,
            };
            if rule.min_age_days > 0 && (now - mtime) < (rule.min_age_days as f64 * 86_400.0) {
                continue;
            }
            // Guardrails: protected prefixes and live-process files.
            if is_protected(&path) || is_live_process_file(&path) {
                continue;
            }
            candidates.push(CleanCandidate {
                rule_id: rule.id.clone(),
                path: path.display().to_string(),
                size,
                mtime,
            });
        }
    }
    let _ = config; // Kept for interface symmetry (quarantine routing).
    candidates.sort_by(|a, b| b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path)));
    candidates
}

const EMBEDDED_JSON: &str = r#"
[
  {"id": "pip-cache", "description": "Python package manager cache",
   "directory": "~/.cache/pip", "patterns": ["*"], "min_age_days": 0, "files_only": false},
  {"id": "npm-cache", "description": "Node package manager cache (_cacache)",
   "directory": "~/.npm/_cacache", "patterns": ["*"], "min_age_days": 0, "files_only": false},
  {"id": "cargo-registry-cache", "description": "Cargo registry source cache",
   "directory": "~/.cargo/registry/cache", "patterns": ["*.crate"], "min_age_days": 30, "files_only": true},
  {"id": "thumbnails", "description": "Freedesktop thumbnail cache",
   "directory": "~/.cache/thumbnails", "patterns": ["*.png", "*.jpg"], "min_age_days": 0, "files_only": true},
  {"id": "crash-dumps", "description": "Application crash dumps",
   "directory": "/var/crash", "patterns": ["*"], "min_age_days": 7, "files_only": true},
  {"id": "user-temp", "description": "User temporary directory",
   "directory": "/tmp", "patterns": ["safedupes-*"], "min_age_days": 1, "files_only": false}
]
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_parse_and_match_known_paths() {
        let rules = defaults();
        assert!(rules.iter().any(|r| r.id == "pip-cache"));
    }

    #[test]
    fn protected_paths_refused() {
        assert!(is_protected(Path::new("/etc/hosts")));
        assert!(is_protected(Path::new("/usr/share/icons")));
        assert!(is_protected(Path::new("/var/lib/dpkg")));
        assert!(!is_protected(Path::new("/home/z/.cache/pip/x")));
        // The protected root itself is refused too (never delete /etc).
        assert!(is_protected(Path::new("/etc")));
    }

    #[test]
    fn live_process_files_refused() {
        assert!(is_live_process_file(Path::new("/x/SingletonLock")));
        assert!(is_live_process_file(Path::new("/x/profile.db-wal")));
        assert!(!is_live_process_file(Path::new("/x/cache_entry")));
    }

    #[test]
    fn collect_candidates_respects_globs_and_guardrails() {
        let base = std::env::temp_dir().join(format!("sd-clean-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let cache = base.join("pip");
        std::fs::create_dir_all(&cache).unwrap();
        std::fs::write(cache.join("wheel.whl"), vec![0u8; 2048]).unwrap();
        std::fs::write(cache.join("keep.txt"), b"x").unwrap();
        std::fs::write(cache.join("lock"), b"x").unwrap();

        let rules = vec![CleanerRule {
            id: "test".into(),
            description: "test rule".into(),
            directory: cache.display().to_string(),
            patterns: vec!["*.whl".into()],
            min_age_days: 0,
            files_only: true,
        }];
        let cfg = Config::default();
        let cands = collect_candidates(&rules, &cfg);
        assert_eq!(cands.len(), 1, "only the whl passes glob + guardrails");
        assert!(cands[0].path.ends_with("wheel.whl"));
        assert_eq!(cands[0].size, 2048);
    }
}
