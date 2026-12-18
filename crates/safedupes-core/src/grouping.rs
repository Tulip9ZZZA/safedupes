//! Exact duplicate grouping: size buckets already resolved during the
//! scan pipeline; here we turn full digests into groups with keepers.

use crate::models::{DuplicateGroup, FileRecord};
use crate::recommend::recommend_keeper;
use std::collections::HashMap;

/// Group records by full digest. Only digests shared by two or more
/// hashed files produce groups. Empty files are grouped together only
/// when `include_empty` is set (two empty files are trivially identical).
pub fn find_exact_groups(records: &[FileRecord], include_empty: bool) -> Vec<DuplicateGroup> {
    let mut by_digest: HashMap<&str, Vec<&FileRecord>> = HashMap::new();
    for rec in records {
        if let Some(digest) = rec.digest.as_deref() {
            if rec.size == 0 && !include_empty {
                continue;
            }
            by_digest.entry(digest).or_default().push(rec);
        }
    }

    let mut groups: Vec<DuplicateGroup> = by_digest
        .into_values()
        .filter(|files| files.len() > 1)
        .map(|files| {
            let files: Vec<FileRecord> = files.into_iter().cloned().collect();
            let (keeper_index, keeper_reason) = recommend_keeper(&files);
            let size = files[0].size;
            DuplicateGroup {
                id: 0,
                digest: files[0].digest.clone().unwrap_or_default(),
                algorithm: files[0]
                    .hash_algorithm
                    .clone()
                    .unwrap_or_else(|| "unknown".into()),
                size,
                reclaimable_bytes: size * (files.len() as u64 - 1),
                files,
                keeper_index,
                keeper_reason,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        b.reclaimable_bytes
            .cmp(&a.reclaimable_bytes)
            .then_with(|| a.digest.cmp(&b.digest))
    });
    for (id, group) in groups.iter_mut().enumerate() {
        group.id = (id + 1) as u32;
    }
    groups
}

/// Total bytes reclaimable if every non-keeper copy is quarantined.
pub fn total_reclaimable(groups: &[DuplicateGroup]) -> u64 {
    groups.iter().map(|g| g.reclaimable_bytes).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rec(path: &str, digest: &str, size: u64, mtime: f64) -> FileRecord {
        FileRecord {
            path: path.into(),
            size,
            mtime,
            dev: 0,
            inode: 0,
            is_hardlink: false,
            digest: Some(digest.into()),
            hash_algorithm: Some("blake3".into()),
            perceptual: None,
            error_message: None,
        }
    }

    #[test]
    fn groups_form_with_keeper() {
        let records = vec![
            rec("/r/a/deep/photo.jpg", "d1", 500, 3000.0),
            rec("/r/b/photo.jpg", "d1", 500, 1000.0),
            rec("/r/c/photo (1).jpg", "d1", 500, 2000.0),
            rec("/r/unique.bin", "d2", 100, 0.0),
        ];
        let groups = find_exact_groups(&records, false);
        assert_eq!(groups.len(), 1);
        let g = &groups[0];
        assert_eq!(g.files.len(), 3);
        assert_eq!(g.keeper_index, 1, "oldest canonical shallow file wins");
        assert_eq!(g.reclaimable_bytes, 1000);
        assert_eq!(total_reclaimable(&groups), 1000);
    }

    #[test]
    fn empty_files_grouped_only_when_asked() {
        let records = vec![rec("/r/x", "e", 0, 0.0), rec("/r/y", "e", 0, 0.0)];
        assert!(find_exact_groups(&records, false).is_empty());
        assert_eq!(find_exact_groups(&records, true).len(), 1);
    }
}
