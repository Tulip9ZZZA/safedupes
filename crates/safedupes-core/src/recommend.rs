//! Explainable keeper recommendation.
//!
//! Ported from Python v0.1.0 `safedupes/recommendations.py` and extended:
//! 1. Prefer files without errors.
//! 2. Prefer shallower paths (closer to the root you scanned).
//! 3. Prefer the oldest mtime (likely the original).
//! 4. Prefer canonical filenames; penalize "(1)", "copy", "backup",
//!    "duplicate".
//! 5. v2: prefer files outside known noise locations (Downloads, temp dirs).

use crate::models::FileRecord;

/// Filename canonicity score (higher is better).
pub fn score_filename(filename: &str) -> i32 {
    let name = filename.to_lowercase();
    let mut score = 0;
    for marker in ["(1)", "(2)", "(3)"] {
        if name.contains(marker) {
            score -= 10;
            break;
        }
    }
    for marker in ["copy", "backup", "duplicate", "копия"] {
        if name.contains(marker) {
            score -= 5;
        }
    }
    let stem = filename.rsplit_once('.').map_or(filename, |(s, _)| s);
    score += (20 - stem.chars().count() as i32).max(0);
    score
}

/// Shallower paths score higher: 100 minus 5 per path component.
pub fn score_path_depth(path: &str) -> i32 {
    let depth = path.split(['/', '\\']).filter(|s| !s.is_empty()).count();
    (100 - depth as i32 * 5).max(0)
}

/// Files living in common download/temp noise score lower.
pub fn score_location(path: &str) -> i32 {
    let lower = path.to_lowercase();
    let noise = [
        "/downloads/",
        "/temp/",
        "/tmp/",
        "\\downloads\\",
        "\\temp\\",
        "\\tmp\\",
    ];
    if noise.iter().any(|n| lower.contains(n)) {
        -5
    } else {
        0
    }
}

/// Rank and pick the keeper. Returns the index plus a reason string that
/// is shown to the user, so every choice is explainable.
pub fn recommend_keeper(files: &[FileRecord]) -> (usize, String) {
    assert!(
        !files.is_empty(),
        "recommend_keeper needs at least one file"
    );
    let mut best_index = 0usize;
    let mut best_score = i32::MIN;
    let mut best_mtime = f64::MAX;

    for (idx, rec) in files.iter().enumerate() {
        let error_penalty = if rec.error_message.is_some() {
            i32::MAX / 4
        } else {
            0
        };
        let depth = score_path_depth(&rec.path);
        let name = score_filename(rec.filename());
        let location = score_location(&rec.path);
        let score = depth + name + location - error_penalty;

        // Ties break toward the oldest mtime, then the lexicographically
        // first path so output is deterministic.
        let better = score > best_score
            || (score == best_score
                && (rec.mtime < best_mtime
                    || (rec.mtime == best_mtime && rec.path < files[best_index].path)));
        if better {
            best_index = idx;
            best_score = score;
            best_mtime = rec.mtime;
        }
    }

    let rec = &files[best_index];
    let why_name = score_filename(rec.filename());
    let mut reasons: Vec<String> = Vec::new();
    if score_path_depth(&rec.path)
        >= score_path_depth(files.iter().map(|f| f.path.as_str()).min().unwrap_or(""))
    {
        reasons.push("shallowest path".into());
    }
    if files.iter().all(|f| f.mtime >= rec.mtime) {
        reasons.push("oldest mtime (likely original)".into());
    }
    if why_name > 0 {
        reasons.push("canonical filename".into());
    }
    if reasons.is_empty() {
        reasons.push("highest combined keeper score".into());
    }
    (best_index, reasons.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(path: &str, mtime: f64) -> FileRecord {
        FileRecord {
            path: path.to_string(),
            size: 100,
            mtime,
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
    fn copy_names_are_penalized() {
        assert!(score_filename("photo.jpg") > score_filename("photo (1).jpg"));
        assert!(score_filename("report.docx") > score_filename("report - Copy.docx"));
        assert!(score_filename("report.docx") > score_filename("report_backup.docx"));
    }

    #[test]
    fn shallow_and_old_win() {
        let files = vec![
            rec("/root/data/deep/er/photo.jpg", 2000.0),
            rec("/root/data/photo.jpg", 1000.0),
        ];
        let (idx, reason) = recommend_keeper(&files);
        assert_eq!(idx, 1);
        assert!(reason.contains("oldest"));
    }
}
