//! SafeDupes v2 headless CLI.
//!
//! Safety model: every mutating command operates on a saved scan session
//! (scan -> JSON) or a manifest, re-verifies content before acting, and
//! routes everything through quarantine. Nothing is ever deleted.

use clap::{Parser, Subcommand, ValueEnum};
use rayon::prelude::*;
use safedupes_core::config::HashAlgorithm;
use safedupes_core::models::{FileRecord, Finding, FindingKind, MoveStatus};
use safedupes_core::{
    cleaner, diagnostics, findings, grouping, hardlink, manifests, quarantine, scanner::scan_roots,
    scanner::Progress, similar, snapshot, Config, DuplicateGroup, SimilarGroup,
};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(ValueEnum, Clone, Copy, Debug)]
enum Algo {
    Blake3,
    Sha256,
}

#[derive(Parser)]
#[command(
    name = "safedupes",
    version,
    about = "Local-first duplicate finder and disk reclamation suite (zero cloud, zero telemetry).",
    long_about = None
)]
struct Cli {
    /// JSON output for every command (machine-readable).
    #[arg(long, global = true)]
    json: bool,

    /// Data directory (default: $SAFEDUPES_HOME or ~/.safedupes).
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    /// Grouping hash algorithm.
    #[arg(long, value_enum, default_value = "blake3", global = true)]
    algo: Algo,

    /// Disable perceptual image fingerprinting.
    #[arg(long, global = true)]
    no_perceptual: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Scan roots and save a session for later commands.
    Scan {
        /// Directories to scan.
        #[arg(required = true)]
        roots: Vec<String>,
        /// Save the session under this label for reuse.
        #[arg(long)]
        save: Option<String>,
        /// Save a snapshot as well (before/after deltas).
        #[arg(long)]
        snapshot: bool,
    },
    /// List exact duplicate groups from a session (or fresh scan).
    Duplicates {
        #[arg(long)]
        session: Option<PathBuf>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = false)]
        roots: Vec<String>,
        /// Include groups of empty files.
        #[arg(long)]
        include_empty: bool,
    },
    /// List perceptually similar image groups (the v2 wedge).
    Similar {
        #[arg(long)]
        session: Option<PathBuf>,
        #[arg(trailing_var_arg = true)]
        roots: Vec<String>,
        /// dHash Hamming threshold (0 to 64).
        #[arg(long, default_value_t = 8)]
        dhash: u32,
        /// pHash Hamming threshold (0 to 64).
        #[arg(long, default_value_t = 10)]
        phash: u32,
    },
    /// Large files finder.
    Large {
        #[arg(required = true)]
        roots: Vec<String>,
        /// Minimum size (bytes or with K/M/G suffix).
        #[arg(long, default_value = "100M")]
        min: String,
    },
    /// Old/untouched files finder.
    Old {
        #[arg(required = true)]
        roots: Vec<String>,
        /// Minimum age in days.
        #[arg(long, default_value_t = 365)]
        days: u64,
    },
    /// Hygiene sweep: empty files, empty dirs, broken symlinks.
    Hygiene {
        #[arg(required = true)]
        roots: Vec<String>,
    },
    /// Junk/cache cleaner preview. Dry-run unless --apply, which
    /// quarantines candidates (never deletes).
    Clean {
        #[arg(long)]
        rules: Option<PathBuf>,
        /// Actually quarantine matched candidates (default is preview only).
        #[arg(long)]
        apply: bool,
    },
    /// Quarantine duplicates from a session, keeping one file per group.
    Quarantine {
        #[arg(long)]
        session: PathBuf,
        /// Only these group ids (default: all groups).
        #[arg(long)]
        groups: Vec<u32>,
        /// Explicit paths to quarantine within their groups.
        #[arg(long)]
        only: Vec<String>,
        /// Preview the moves without touching the filesystem.
        #[arg(long)]
        dry_run: bool,
    },
    /// Restore files from a manifest without ever overwriting.
    Restore {
        #[arg(long)]
        manifest: PathBuf,
        #[arg(long)]
        dry_run: bool,
    },
    /// Verify a manifest: re-check every quarantined file's size + SHA-256.
    Verify { manifest: PathBuf },
    /// Environment and configuration health check.
    Doctor,
    /// Replace duplicates with same-FS hardlinks (power users, opt-in).
    Hardlink {
        #[arg(long)]
        session: PathBuf,
        #[arg(long)]
        groups: Vec<u32>,
    },
    /// Snapshot utilities.
    Snapshot {
        #[command(subcommand)]
        action: SnapshotAction,
    },
    /// Why is my disk still full? Read-only diagnostic report.
    Whyfull {
        /// Optional root for the top-level size breakdown.
        root: Option<String>,
    },
    /// End-to-end safety smoke test on a throwaway fixture.
    Smoke,
}

#[derive(Subcommand)]
enum SnapshotAction {
    /// List saved snapshots.
    List,
    /// Show the delta between two snapshots.
    Delta { before: String, after: String },
}

/// A persisted scan session: summary plus full records.
#[derive(serde::Serialize, serde::Deserialize)]
struct Session {
    config_meta: serde_json::Value,
    summary: safedupes_core::ScanSummary,
    records: Vec<FileRecord>,
}

fn main() {
    let cli = Cli::parse();
    let mut config = Config::default();
    if let Some(dir) = &cli.data_dir {
        config.quarantine_root = dir.join("quarantine");
        config.manifest_root = dir.join("manifests");
        config.snapshot_root = dir.join("snapshots");
    }
    config.hash_algorithm = match cli.algo {
        Algo::Blake3 => HashAlgorithm::Blake3,
        Algo::Sha256 => HashAlgorithm::Sha256,
    };
    config.perceptual_enabled = !cli.no_perceptual;

    let code = match &cli.command {
        Command::Scan {
            roots,
            save,
            snapshot,
        } => cmd_scan(&config, roots, save.as_deref(), *snapshot, cli.json),
        Command::Duplicates {
            session,
            roots,
            include_empty,
        } => cmd_duplicates(&config, session.as_ref(), roots, *include_empty, cli.json),
        Command::Similar {
            session,
            roots,
            dhash,
            phash,
        } => cmd_similar(&config, session.as_ref(), roots, *dhash, *phash, cli.json),
        Command::Large { roots, min } => cmd_large(&config, roots, min, cli.json),
        Command::Old { roots, days } => cmd_old(&config, roots, *days, cli.json),
        Command::Hygiene { roots } => cmd_hygiene(&config, roots, cli.json),
        Command::Clean { rules, apply } => cmd_clean(&config, rules.as_deref(), *apply, cli.json),
        Command::Quarantine {
            session,
            groups,
            only,
            dry_run,
        } => cmd_quarantine(&config, session, groups, only, *dry_run, cli.json),
        Command::Restore { manifest, dry_run } => {
            cmd_restore(&config, manifest, *dry_run, cli.json)
        }
        Command::Verify { manifest } => cmd_verify(&config, manifest, cli.json),
        Command::Doctor => cmd_doctor(&config, cli.json),
        Command::Hardlink { session, groups } => cmd_hardlink(&config, session, groups, cli.json),
        Command::Snapshot { action } => cmd_snapshot(&config, action, cli.json),
        Command::Whyfull { root } => cmd_whyfull(root.as_deref(), cli.json),
        Command::Smoke => cmd_smoke(cli.json),
    };
    std::process::exit(code);
}

fn print_json<T: serde::Serialize>(value: &T) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_default()
    );
}

fn print_table_groups(groups: &[DuplicateGroup]) {
    let total: u64 = groups.iter().map(|g| g.reclaimable_bytes).sum();
    println!(
        "{:>4}  {:>10}  {:>6}  keeper-reason",
        "id", "reclaim", "files"
    );
    for g in groups {
        println!(
            "{:>4}  {:>10}  {:>6}  {}",
            g.id,
            human_bytes(g.reclaimable_bytes),
            g.files.len(),
            g.keeper_reason
        );
        for (idx, f) in g.files.iter().enumerate() {
            let tag = if idx == g.keeper_index {
                "KEEP"
            } else {
                "    "
            };
            println!("      {tag} {}", f.path);
        }
    }
    println!(
        "{} groups, {} reclaimable",
        groups.len(),
        human_bytes(total)
    );
}

fn print_table_similar(groups: &[SimilarGroup]) {
    for g in groups {
        println!(
            "group {}  similarity {:.0}%  keeper: {}",
            g.id,
            g.similarity * 100.0,
            g.keeper_reason
        );
        for (idx, f) in g.files.iter().enumerate() {
            let tag = if idx == g.keeper_index {
                "KEEP"
            } else {
                "    "
            };
            println!("      {tag} {}", f.path);
        }
    }
    println!("{} similar groups", groups.len());
}

fn human_bytes(bytes: u64) -> String {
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

fn parse_size(text: &str) -> u64 {
    let lower = text.to_lowercase();
    let (num, mult) = if let Some(n) = lower.strip_suffix('g') {
        (n, 1u64 << 30)
    } else if let Some(n) = lower.strip_suffix('m') {
        (n, 1 << 20)
    } else if let Some(n) = lower.strip_suffix('k') {
        (n, 1 << 10)
    } else {
        (lower.as_str(), 1)
    };
    num.trim().parse::<u64>().unwrap_or(0).saturating_mul(mult)
}

fn mtime_of(meta: &std::fs::Metadata) -> f64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        meta.mtime() as f64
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
}

fn failed_action(
    path: &str,
    size: u64,
    mtime: f64,
    why: String,
) -> safedupes_core::QuarantineAction {
    safedupes_core::QuarantineAction {
        original_path: path.to_string(),
        quarantine_path: String::new(),
        size,
        mtime,
        digest: String::new(),
        group_id: 0,
        status: MoveStatus::Failed,
        error_message: Some(why),
        manifest_path: String::new(),
    }
}

fn run_scan(config: &Config, roots: &[String]) -> Session {
    let progress = Arc::new(Progress::new());
    let ticker = {
        let progress = Arc::clone(&progress);
        std::thread::spawn(move || {
            let stderr = std::io::stderr();
            let mut last_seen = 0u64;
            loop {
                let snap = progress.snapshot();
                if snap.files_seen != last_seen {
                    last_seen = snap.files_seen;
                    let mut err = stderr.lock();
                    let _ = write!(
                        err,
                        "\rscanned {} files, {} hashed{}",
                        snap.files_seen,
                        snap.files_hashed,
                        " ".repeat(6)
                    );
                    let _ = err.flush();
                }
                if Arc::strong_count(&progress) == 1 {
                    break;
                }
                if snap.cancelled {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        })
    };
    let (summary, records) = scan_roots(roots, config, &progress);
    progress
        .cancelled
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let _ = ticker.join();
    eprintln!(
        "\rscan complete: {} files, {} in {} ms{}",
        summary.files_scanned,
        human_bytes(summary.total_bytes),
        summary.duration_ms,
        " ".repeat(10)
    );
    for err in &summary.errors {
        eprintln!("note: {err}");
    }
    Session {
        config_meta: serde_json::json!({
            "algorithm": config.hash_algorithm.as_str(),
            "perceptual": config.perceptual_enabled,
        }),
        summary,
        records,
    }
}

fn load_session(path: &Path) -> Result<Session, i32> {
    let text = std::fs::read_to_string(path).map_err(|e| {
        eprintln!("cannot read session {path:?}: {e}");
        1
    })?;
    serde_json::from_str(&text).map_err(|e| {
        eprintln!("invalid session file {path:?}: {e}");
        2
    })
}

fn save_session(session: &Session, label: &str) -> PathBuf {
    let dir = Config::data_dir().join("sessions");
    let _ = std::fs::create_dir_all(&dir);
    let safe: String = label
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let path = dir.join(format!("{safe}.json"));
    let tmp = dir.join(format!(".safedupes_session_{safe}.tmp"));
    if let Ok(mut f) = std::fs::File::create(&tmp) {
        if f.write_all(
            serde_json::to_string_pretty(session)
                .unwrap_or_default()
                .as_bytes(),
        )
        .is_ok()
        {
            let _ = f.sync_all();
            let _ = std::fs::rename(&tmp, &path);
        }
    }
    path
}

fn cmd_scan(
    config: &Config,
    roots: &[String],
    save: Option<&str>,
    do_snapshot: bool,
    json: bool,
) -> i32 {
    let session = run_scan(config, roots);
    let mut out = serde_json::json!({
        "summary": session.summary,
        "files": session.records.len(),
    });
    if let Some(label) = save {
        let path = save_session(&session, label);
        out["session_path"] = serde_json::json!(path.display().to_string());
    }
    if do_snapshot {
        let snap = snapshot::from_scan("scan", &session.summary, &session.records);
        match snapshot::save_snapshot(&snap, &config.snapshot_root) {
            Ok(p) => out["snapshot_path"] = serde_json::json!(p.display().to_string()),
            Err(e) => out["snapshot_error"] = serde_json::json!(e.to_string()),
        }
    }
    if json {
        print_json(&out);
    } else {
        println!(
            "scanned {} files ({}) across {} roots",
            session.summary.files_scanned,
            human_bytes(session.summary.total_bytes),
            session.summary.roots.len()
        );
        if let Some(p) = out.get("session_path") {
            println!("session saved: {p}");
        }
    }
    0
}

fn session_or_fresh(
    config: &Config,
    session: Option<&PathBuf>,
    roots: &[String],
) -> Result<Session, i32> {
    if let Some(path) = session {
        load_session(path)
    } else if roots.is_empty() {
        eprintln!("provide --session <file> or scan roots");
        Err(2)
    } else {
        Ok(run_scan(config, roots))
    }
}

fn cmd_duplicates(
    config: &Config,
    session: Option<&PathBuf>,
    roots: &[String],
    include_empty: bool,
    json: bool,
) -> i32 {
    let session = match session_or_fresh(config, session, roots) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let groups = grouping::find_exact_groups(&session.records, include_empty);
    if json {
        print_json(&serde_json::json!({
            "groups": groups,
            "total_reclaimable": grouping::total_reclaimable(&groups),
        }));
    } else {
        print_table_groups(&groups);
    }
    0
}

fn cmd_similar(
    config: &Config,
    session: Option<&PathBuf>,
    roots: &[String],
    dhash: u32,
    phash: u32,
    json: bool,
) -> i32 {
    let mut cfg = config.clone();
    cfg.dhash_threshold = dhash;
    cfg.phash_threshold = phash;
    let session = match session_or_fresh(&cfg, session, roots) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let groups = similar::find_similar_groups(&session.records, &cfg);
    if json {
        print_json(&serde_json::json!({ "groups": groups }));
    } else {
        print_table_similar(&groups);
    }
    0
}

fn cmd_large(config: &Config, roots: &[String], min: &str, json: bool) -> i32 {
    let found: Vec<Finding> = findings::large_files(roots, parse_size(min), config);
    if json {
        print_json(&found);
    } else {
        for f in &found {
            println!("{:>10}  {}", human_bytes(f.size), f.path);
        }
        println!("{} large files", found.len());
    }
    0
}

fn cmd_old(config: &Config, roots: &[String], days: u64, json: bool) -> i32 {
    let found = findings::old_files(roots, days, config);
    if json {
        print_json(&found);
    } else {
        for f in &found {
            println!("{:>10}  {}", fmt_date(f.mtime), f.path);
        }
        println!("{} old files", found.len());
    }
    0
}

fn cmd_hygiene(config: &Config, roots: &[String], json: bool) -> i32 {
    let found = findings::hygiene(roots, config);
    let by_kind = |k: FindingKind| found.iter().filter(|f| f.kind == k).count();
    if json {
        print_json(&found);
    } else {
        for f in &found {
            println!("{:>14}  {}", format!("{:?}", f.kind), f.path);
        }
        println!(
            "{} empty files, {} empty dirs, {} broken symlinks",
            by_kind(FindingKind::EmptyFile),
            by_kind(FindingKind::EmptyDir),
            by_kind(FindingKind::BrokenSymlink)
        );
    }
    0
}

fn fmt_date(mtime: f64) -> String {
    use chrono::TimeZone;
    chrono::Local
        .timestamp_opt(mtime as i64, 0)
        .single()
        .map(|t| t.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "?".into())
}

fn cmd_clean(config: &Config, rules: Option<&Path>, apply: bool, json: bool) -> i32 {
    let rule_pack = cleaner::load_rules(rules);
    let candidates = cleaner::collect_candidates(&rule_pack, config);
    let total: u64 = candidates.iter().map(|c| c.size).sum();
    if !apply {
        if json {
            print_json(
                &serde_json::json!({ "candidates": candidates, "dry_run": true, "total_bytes": total }),
            );
        } else {
            for c in &candidates {
                println!("{:>10}  [{}] {}", human_bytes(c.size), c.rule_id, c.path);
            }
            println!(
                "PREVIEW ONLY: {} candidates, {}. Re-run with --apply to quarantine them.",
                candidates.len(),
                human_bytes(total)
            );
        }
        return 0;
    }
    // Apply: every candidate goes to quarantine (reversible), not deletion.
    let actions: Vec<safedupes_core::QuarantineAction> = candidates
        .par_iter()
        .map(|c| {
            let path = Path::new(&c.path);
            let Ok(meta) = std::fs::metadata(path) else {
                return failed_action(&c.path, c.size, c.mtime, "candidate vanished".into());
            };
            let digest = match safedupes_core::hashing::compute_hash(
                path,
                config.hash_algorithm,
                config.chunk_size,
            ) {
                Ok(d) => d,
                Err(e) => {
                    return failed_action(&c.path, c.size, c.mtime, format!("hash failed: {e}"))
                }
            };
            quarantine::quarantine_file(path, &digest, meta.len(), mtime_of(&meta), 0, config)
        })
        .collect();
    let manifest = manifests::create_manifest(&actions, Some(&config.manifest_root));
    let moved = actions
        .iter()
        .filter(|a| a.status == MoveStatus::Success)
        .count();
    if json {
        print_json(&serde_json::json!({
            "quarantined": moved,
            "actions": actions,
            "manifest": manifest.ok().map(|p| p.display().to_string()),
        }));
    } else {
        println!(
            "quarantined {} of {} candidates; manifest: {:?}",
            moved,
            actions.len(),
            manifest.map(|p| p.display().to_string())
        );
    }
    0
}

fn cmd_quarantine(
    config: &Config,
    session_path: &Path,
    groups: &[u32],
    only: &[String],
    dry_run: bool,
    json: bool,
) -> i32 {
    let session = match load_session(session_path) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let all_groups = grouping::find_exact_groups(&session.records, true);
    let selected: Vec<&DuplicateGroup> = all_groups
        .iter()
        .filter(|g| groups.is_empty() || groups.contains(&g.id))
        .collect();

    let mut moves: Vec<(PathBuf, String, u64, f64, u32)> = Vec::new();
    for group in selected {
        let keeper_path = &group.files[group.keeper_index].path;
        for f in &group.files {
            if f.path == *keeper_path {
                continue;
            }
            if !only.is_empty() && !only.contains(&f.path) {
                continue;
            }
            let digest = f.digest.clone().unwrap_or_default();
            moves.push((PathBuf::from(&f.path), digest, f.size, f.mtime, group.id));
        }
    }

    if dry_run {
        let bytes: u64 = moves.iter().map(|(_, _, s, _, _)| *s).sum();
        if json {
            print_json(
                &serde_json::json!({ "dry_run": true, "would_move": moves.len(), "bytes": bytes }),
            );
        } else {
            for (path, _, size, _, gid) in &moves {
                println!(
                    "would quarantine [group {gid}] {} ({})",
                    path.display(),
                    human_bytes(*size)
                );
            }
            println!("dry run: {} files, {}", moves.len(), human_bytes(bytes));
        }
        return 0;
    }

    let actions: Vec<safedupes_core::QuarantineAction> = moves
        .par_iter()
        .map(|(path, digest, size, mtime, gid)| {
            quarantine::quarantine_file(path, digest, *size, *mtime, *gid, config)
        })
        .collect();
    let manifest = manifests::create_manifest(&actions, Some(&config.manifest_root));
    let moved = actions
        .iter()
        .filter(|a| a.status == MoveStatus::Success)
        .count();
    let refused = actions
        .iter()
        .filter(|a| a.status == MoveStatus::Failed)
        .count();
    if json {
        print_json(&serde_json::json!({
            "quarantined": moved,
            "refused": refused,
            "manifest": manifest.ok().map(|p| p.display().to_string()),
            "actions": actions,
        }));
    } else {
        println!("quarantined {moved}, refused {refused} (changed after scan)");
        if let Ok(p) = &manifest {
            println!("manifest: {}", p.display());
        }
    }
    0
}

fn cmd_restore(config: &Config, manifest_path: &Path, dry_run: bool, json: bool) -> i32 {
    match manifests::restore_from_manifest(manifest_path, dry_run, config) {
        Ok(action) => {
            if json {
                print_json(&action);
            } else {
                println!(
                    "restored {}, {} conflicts left untouched, {} failed{}",
                    action.files_restored,
                    action.conflicts_detected,
                    action.files_failed,
                    if dry_run { " (dry run)" } else { "" }
                );
            }
            0
        }
        Err(e) => {
            eprintln!("restore failed: {e}");
            1
        }
    }
}

fn cmd_verify(config: &Config, manifest_path: &Path, json: bool) -> i32 {
    let manifest = match manifests::load_manifest(manifest_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("verify failed: {e}");
            return 1;
        }
    };
    let mut checked = 0u32;
    let mut ok = 0u32;
    let mut problems = Vec::new();
    for entry in manifest["actions"].as_array().cloned().unwrap_or_default() {
        let Some(qp) = entry.get("quarantine_path").and_then(|v| v.as_str()) else {
            continue;
        };
        let size = entry.get("size").and_then(|v| v.as_u64()).unwrap_or(0);
        let digest = entry
            .get("digest")
            .and_then(|v| v.as_str())
            .unwrap_or_default();
        checked += 1;
        let path = PathBuf::from(qp);
        if !path.is_file() {
            problems.push(serde_json::json!({ "path": qp, "issue": "missing" }));
            continue;
        }
        if manifests::verify_quarantined_file(&path, digest, size, config) {
            ok += 1;
        } else {
            problems.push(serde_json::json!({ "path": qp, "issue": "size or digest mismatch" }));
        }
    }
    if json {
        print_json(&serde_json::json!({
            "manifest": manifest_path.display().to_string(),
            "checked": checked,
            "ok": ok,
            "problems": problems,
        }));
    } else {
        println!("{ok}/{checked} quarantined files verified");
        for p in &problems {
            println!(
                "PROBLEM: {} ({})",
                p["path"].as_str().unwrap_or("?"),
                p["issue"].as_str().unwrap_or("?")
            );
        }
    }
    if problems.is_empty() {
        0
    } else {
        1
    }
}

fn cmd_doctor(config: &Config, json: bool) -> i32 {
    let data_dir = Config::data_dir();
    let checks = vec![
        (
            "data dir",
            data_dir.display().to_string(),
            data_dir.is_dir(),
        ),
        (
            "quarantine root",
            config.quarantine_root.display().to_string(),
            config.quarantine_root.is_dir(),
        ),
        (
            "manifest root",
            config.manifest_root.display().to_string(),
            config.manifest_root.is_dir(),
        ),
        (
            "grouping algorithm",
            config.hash_algorithm.as_str().to_string(),
            true,
        ),
        (
            "perceptual engine",
            if config.perceptual_enabled {
                "enabled".into()
            } else {
                "disabled".into()
            },
            true,
        ),
        (
            "rayon threads",
            format!("{}", rayon::current_num_threads()),
            true,
        ),
    ];
    if json {
        print_json(&serde_json::json!({
            "checks": checks.iter().map(|(k, v, ok)| serde_json::json!({
                "check": k, "value": v, "ok": ok
            })).collect::<Vec<_>>(),
        }));
    } else {
        println!("SafeDupes doctor");
        for (k, v, ok) in &checks {
            println!(
                "  [{}] {k}: {v}",
                if *ok {
                    "ok"
                } else {
                    "missing (created on first use)"
                }
            );
        }
    }
    0
}

fn cmd_hardlink(config: &Config, session_path: &Path, groups: &[u32], json: bool) -> i32 {
    let session = match load_session(session_path) {
        Ok(s) => s,
        Err(c) => return c,
    };
    let all_groups = grouping::find_exact_groups(&session.records, false);
    let selected: Vec<&DuplicateGroup> = all_groups
        .iter()
        .filter(|g| groups.is_empty() || groups.contains(&g.id))
        .collect();

    let mut outcomes = Vec::new();
    for group in selected {
        let keeper = &group.files[group.keeper_index];
        for f in &group.files {
            if f.path == keeper.path {
                continue;
            }
            match hardlink::replace_with_hardlink(f, keeper, config) {
                Ok(o) => outcomes.push(o),
                Err(e) => outcomes.push(hardlink::HardlinkOutcome {
                    replaced_path: f.path.clone(),
                    keeper_path: keeper.path.clone(),
                    saved_bytes: 0,
                    status: MoveStatus::Failed,
                    error_message: Some(e.to_string()),
                }),
            }
        }
    }
    let saved: u64 = outcomes
        .iter()
        .filter(|o| o.status == MoveStatus::Success)
        .map(|o| o.saved_bytes)
        .sum();
    if json {
        print_json(&serde_json::json!({ "outcomes": outcomes, "saved_bytes": saved }));
    } else {
        for o in &outcomes {
            println!("[{:?}] {} -> {}", o.status, o.replaced_path, o.keeper_path);
        }
        println!("hardlinked; logical bytes saved: {}", human_bytes(saved));
    }
    0
}

fn cmd_snapshot(config: &Config, action: &SnapshotAction, json: bool) -> i32 {
    match action {
        SnapshotAction::List => {
            let mut names: Vec<String> = std::fs::read_dir(&config.snapshot_root)
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| {
                    let name = e.file_name().to_string_lossy().to_string();
                    name.strip_suffix(".json").map(|s| s.to_string())
                })
                .collect();
            names.sort();
            if json {
                print_json(&names);
            } else {
                for n in &names {
                    println!("{n}");
                }
                println!("{} snapshots", names.len());
            }
            0
        }
        SnapshotAction::Delta { before, after } => {
            let (Ok(b), Ok(a)) = (
                snapshot::load_snapshot(before, &config.snapshot_root),
                snapshot::load_snapshot(after, &config.snapshot_root),
            ) else {
                eprintln!("snapshot not found");
                return 1;
            };
            let d = snapshot::delta(&b, &a);
            if json {
                print_json(&d);
            } else {
                println!(
                    "files: +{} -{}; bytes: +{} -{}",
                    d.added_files,
                    d.removed_files,
                    human_bytes(d.added_bytes.max(0) as u64),
                    human_bytes(d.removed_bytes.max(0) as u64)
                );
                println!("new duplicate groups: {}", d.new_duplicate_groups.len());
                println!(
                    "resolved duplicate groups: {}",
                    d.resolved_duplicate_groups.len()
                );
            }
            0
        }
    }
}

fn cmd_whyfull(root: Option<&str>, json: bool) -> i32 {
    let root = root
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    let sections = diagnostics::inspect(&root);
    let tops = diagnostics::top_level_sizes(&root);
    if json {
        print_json(&serde_json::json!({ "sections": sections, "top_level": tops }));
    } else {
        println!("Why is my disk still full? (read-only report)");
        for section in &sections {
            println!("\n== {} ==", section.title);
            for e in &section.entries {
                println!(
                    "  {}: {} {}",
                    e.name,
                    human_bytes(e.size_bytes),
                    if e.path.is_empty() {
                        String::new()
                    } else {
                        format!("({})", e.path)
                    }
                );
                println!("    {}", e.explanation);
            }
        }
        println!("\n== Biggest items under {} ==", root.display());
        for t in &tops {
            println!("  {:>10}  {}", human_bytes(t.size_bytes), t.path);
        }
    }
    0
}

/// End-to-end safety smoke: fixture -> scan -> duplicates -> quarantine ->
/// manifest verify -> conflict restore test -> restore. Mirrors
/// scripts/release_smoke.py from v0.1.0.
fn cmd_smoke(json: bool) -> i32 {
    let base = std::env::temp_dir().join(format!("safedupes-smoke-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&base);
    let _ = std::fs::create_dir_all(base.join("root/deep"));
    let payload: Vec<u8> = (0..100_000u32).map(|i| (i % 97) as u8).collect();
    let _ = std::fs::write(base.join("root/original.dat"), &payload);
    let _ = std::fs::write(base.join("root/deep/copy.dat"), &payload);
    let _ = std::fs::write(base.join("root/unique.txt"), b"unique content");
    let cfg = Config {
        quarantine_root: base.join("quarantine"),
        manifest_root: base.join("manifests"),
        snapshot_root: base.join("snapshots"),
        perceptual_enabled: false,
        ..Config::default()
    };

    let mut log: Vec<serde_json::Value> = Vec::new();

    // 1. scan
    let (summary, records) = scan_roots(
        &[base.join("root").display().to_string()],
        &cfg,
        &Progress::new(),
    );
    log.push(serde_json::json!({"step": "scan", "files": summary.files_scanned}));
    if summary.files_scanned != 3 {
        return smoke_fail(
            "scan",
            format!("expected 3 files, got {}", summary.files_scanned),
        );
    }

    // 2. duplicates: exactly one group of two
    let groups = grouping::find_exact_groups(&records, false);
    if groups.len() != 1 || groups[0].files.len() != 2 {
        return smoke_fail("duplicates", "expected 1 group of 2".to_string());
    }
    let group_id = groups[0].id;
    log.push(serde_json::json!({"step": "duplicates", "groups": groups.len()}));

    // 3. quarantine via session
    let session = Session {
        config_meta: serde_json::json!({"algorithm": cfg.hash_algorithm.as_str()}),
        summary: summary.clone(),
        records,
    };
    let session_path = base.join("session.json");
    std::fs::write(
        &session_path,
        serde_json::to_string_pretty(&session).unwrap(),
    )
    .map_err(|e| eprintln!("session write failed: {e}"))
    .ok();
    let groups_for_q = grouping::find_exact_groups(&session.records, true);
    let Some(group) = groups_for_q.iter().find(|g| g.id == group_id) else {
        return smoke_fail("quarantine", "group vanished".into());
    };
    let keeper = &group.files[group.keeper_index];
    let moves: Vec<(PathBuf, String, u64, f64, u32)> = group
        .files
        .iter()
        .filter(|f| f.path != keeper.path)
        .map(|f| {
            (
                PathBuf::from(&f.path),
                f.digest.clone().unwrap_or_default(),
                f.size,
                f.mtime,
                group.id,
            )
        })
        .collect();
    let actions: Vec<safedupes_core::QuarantineAction> = moves
        .par_iter()
        .map(|(path, digest, size, mtime, gid)| {
            quarantine::quarantine_file(path, digest, *size, *mtime, *gid, &cfg)
        })
        .collect();
    let success_count = actions
        .iter()
        .filter(|a| a.status == MoveStatus::Success)
        .count();
    if success_count != 1 {
        return smoke_fail(
            "quarantine",
            format!("expected 1 move, got {success_count}"),
        );
    }
    let manifest = match manifests::create_manifest(&actions, Some(&cfg.manifest_root)) {
        Ok(m) => m,
        Err(e) => return smoke_fail("manifest", e.to_string()),
    };
    log.push(serde_json::json!({"step": "quarantine+manifest", "manifest": manifest.display().to_string()}));

    // 4. manifest verify: schema + content
    match manifests::load_manifest(&manifest) {
        Ok(m) => {
            let count = m["actions"].as_array().map(|a| a.len()).unwrap_or(0);
            if count != 1 {
                return smoke_fail("verify", format!("manifest actions = {count}"));
            }
            if m["version"].as_u64() != Some(1) {
                return smoke_fail("verify", "manifest version must be 1".into());
            }
        }
        Err(e) => return smoke_fail("verify", e.to_string()),
    }
    let verify_ok = manifests::verify_quarantined_file(
        Path::new(&actions[0].quarantine_path),
        &actions[0].digest,
        actions[0].size,
        &cfg,
    );
    if !verify_ok {
        return smoke_fail("verify", "quarantined file does not verify".into());
    }

    // 5. conflict test: recreate the original path with different content.
    let original = PathBuf::from(&actions[0].original_path);
    std::fs::write(&original, b"new occupant").unwrap();
    match manifests::restore_from_manifest(&manifest, false, &cfg) {
        Ok(action) if action.conflicts_detected == 1 && action.files_restored == 0 => {
            log.push(serde_json::json!({"step": "conflict-restore", "conflicts": 1}));
        }
        Ok(action) => return smoke_fail("conflict-restore", format!("{action:?}")),
        Err(e) => return smoke_fail("conflict-restore", e.to_string()),
    }
    if std::fs::read(&original).unwrap() != b"new occupant" {
        return smoke_fail("conflict-restore", "existing file was overwritten".into());
    }

    // 6. clean restore must now succeed with identical content.
    std::fs::remove_file(&original).unwrap();
    match manifests::restore_from_manifest(&manifest, false, &cfg) {
        Ok(action) if action.files_restored == 1 => {
            log.push(serde_json::json!({"step": "restore", "restored": 1}));
        }
        other => return smoke_fail("restore", format!("{other:?}")),
    }
    if std::fs::read(&original).unwrap() != payload {
        return smoke_fail("restore", "restored content mismatch".into());
    }

    let _ = std::fs::remove_dir_all(&base);
    if json {
        print_json(&serde_json::json!({ "smoke": "PASS", "steps": log }));
    } else {
        println!("SMOKE PASS: scan -> duplicates -> quarantine -> manifest -> conflict -> restore");
        for l in &log {
            println!("  {l}");
        }
    }
    0
}

fn smoke_fail(step: &str, detail: String) -> i32 {
    eprintln!("SMOKE FAIL at {step}: {detail}");
    1
}
