//! Similar-image clustering over Hamming space.
//!
//! Strategy: a BK-tree over dHash finds candidate pairs within the
//! dHash threshold cheaply (subquadratic); each candidate is confirmed
//! with the pHash distance. Confirmed pairs are merged with union-find.
//! Pairs that are byte-identical (same full digest) are left to the
//! exact-duplicate detector and do not start a similar group.

use crate::config::Config;
use crate::models::{FileRecord, SimilarGroup};
use crate::perceptual::{hamming, pair_similarity};
use crate::recommend::recommend_keeper;
use std::collections::HashMap;

struct BkNode {
    hash: u64,
    index: usize,
    children: HashMap<u32, Box<BkNode>>,
}

impl BkNode {
    fn new(hash: u64, index: usize) -> Self {
        BkNode {
            hash,
            index,
            children: HashMap::new(),
        }
    }
}

/// BK-tree over 64-bit hashes with Hamming distance metric.
struct BkTree {
    root: Option<BkNode>,
}

impl BkTree {
    fn new() -> Self {
        BkTree { root: None }
    }

    fn insert(&mut self, hash: u64, index: usize) {
        let node = BkNode::new(hash, index);
        match self.root.take() {
            None => self.root = Some(node),
            Some(mut root) => {
                Self::insert_under(&mut root, node);
                self.root = Some(root);
            }
        }
    }

    fn insert_under(node: &mut BkNode, new_node: BkNode) {
        let dist = hamming(node.hash, new_node.hash);
        match node.children.get_mut(&dist) {
            Some(child) => Self::insert_under(child, new_node),
            None => {
                node.children.insert(dist, Box::new(new_node));
            }
        }
    }

    /// Collect indices within `radius` of `hash`.
    fn query(&self, hash: u64, radius: u32) -> Vec<usize> {
        let mut out = Vec::new();
        if let Some(root) = &self.root {
            Self::query_under(root, hash, radius, &mut out);
        }
        out
    }

    fn query_under(node: &BkNode, hash: u64, radius: u32, out: &mut Vec<usize>) {
        let dist = hamming(node.hash, hash);
        if dist <= radius {
            out.push(node.index);
        }
        for (edge, child) in &node.children {
            // BK-tree pruning: only branches within [dist-radius, dist+radius].
            if dist <= radius + edge && dist + radius >= *edge {
                Self::query_under(child, hash, radius, out);
            }
        }
    }
}

struct Uf {
    parent: Vec<usize>,
}

impl Uf {
    fn new(n: usize) -> Self {
        Uf {
            parent: (0..n).collect(),
        }
    }

    fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }

    fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra != rb {
            self.parent[ra] = rb;
        }
    }
}

/// Cluster image records into `SimilarGroup`s using the configured
/// thresholds. Records without a perceptual fingerprint are ignored.
pub fn find_similar_groups(records: &[FileRecord], config: &Config) -> Vec<SimilarGroup> {
    let indexed: Vec<(usize, &FileRecord)> = records
        .iter()
        .enumerate()
        .filter(|(_, r)| r.perceptual.is_some())
        .collect();

    if indexed.len() < 2 {
        return Vec::new();
    }

    // Map original index -> compact position.
    let mut pos_of: HashMap<usize, usize> = HashMap::new();
    for (pos, (orig, _)) in indexed.iter().enumerate() {
        pos_of.insert(*orig, pos);
    }

    let mut tree = BkTree::new();
    for (pos, (_, rec)) in indexed.iter().enumerate() {
        tree.insert(rec.perceptual.unwrap().dhash, pos);
    }

    let mut uf = Uf::new(indexed.len());
    for (pos, (_, rec)) in indexed.iter().enumerate() {
        let fp = rec.perceptual.unwrap();
        for cand in tree.query(fp.dhash, config.dhash_threshold) {
            if cand <= pos {
                continue;
            }
            let other_fp = indexed[cand].1.perceptual.unwrap();
            // Byte-identical pairs belong to the exact detector.
            if let (Some(a), Some(b)) = (&rec.digest, &indexed[cand].1.digest) {
                if a == b {
                    continue;
                }
            }
            if hamming(fp.phash, other_fp.phash) <= config.phash_threshold {
                uf.union(pos, cand);
            }
        }
    }

    // Assemble clusters.
    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for pos in 0..indexed.len() {
        clusters.entry(uf.find(pos)).or_default().push(pos);
    }

    let mut groups: Vec<SimilarGroup> = clusters
        .into_values()
        .filter(|members| members.len() > 1)
        .map(|members| {
            let files: Vec<FileRecord> =
                members.iter().map(|pos| indexed[*pos].1.clone()).collect();
            let (keeper_index, keeper_reason) = recommend_keeper(&files);
            let mut sim_sum = 0.0f64;
            let mut pairs = 0usize;
            for i in 0..files.len() {
                for j in (i + 1)..files.len() {
                    let a = files[i].perceptual.unwrap();
                    let b = files[j].perceptual.unwrap();
                    sim_sum +=
                        pair_similarity(hamming(a.dhash, b.dhash), hamming(a.phash, b.phash));
                    pairs += 1;
                }
            }
            let similarity = if pairs == 0 {
                0.0
            } else {
                sim_sum / pairs as f64
            };
            SimilarGroup {
                id: 0,
                similarity,
                files,
                keeper_index,
                keeper_reason,
            }
        })
        .collect();

    groups.sort_by(|a, b| {
        a.similarity
            .partial_cmp(&b.similarity)
            .unwrap_or(std::cmp::Ordering::Equal)
            .reverse()
    });
    for (id, group) in groups.iter_mut().enumerate() {
        group.id = (id + 1) as u32;
    }
    groups
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::PerceptualFingerprint;
    use image::imageops::FilterType;
    use image::{DynamicImage, ImageBuffer, Rgb};

    fn rec(
        path: &str,
        mtime: f64,
        fp: PerceptualFingerprint,
        digest: Option<String>,
    ) -> FileRecord {
        FileRecord {
            path: path.into(),
            size: 1000,
            mtime,
            dev: 0,
            inode: 0,
            is_hardlink: false,
            digest,
            hash_algorithm: Some("blake3".into()),
            perceptual: Some(fp),
            error_message: None,
        }
    }

    fn gradient(w: u32, h: u32) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
        // Structured content: gradient with a dark circle (same reasoning
        // as the perceptual tests: real media is not a pure ramp).
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let r = (w.min(h) as f64) / 4.0;
        ImageBuffer::from_fn(w, h, |x, y| {
            let inside = ((x as f64 - cx).powi(2) + (y as f64 - cy).powi(2)).sqrt() < r;
            if inside {
                Rgb([20, 30, 40])
            } else {
                Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 120])
            }
        })
    }

    #[test]
    fn resized_variant_clusters_with_original() {
        let original = DynamicImage::ImageRgb8(gradient(640, 480));
        let resized = original.resize(300, 225, FilterType::Triangle);
        let fp1 = crate::perceptual::fingerprint_image(&original);
        let fp2 = crate::perceptual::fingerprint_image(&resized);
        let records = vec![
            rec("/r/shot-a.png", 1000.0, fp1, Some("aa".into())),
            rec("/r/shot-b.png", 2000.0, fp2, Some("bb".into())),
        ];
        let cfg = Config::default();
        let groups = find_similar_groups(&records, &cfg);
        assert_eq!(groups.len(), 1, "resized variant must cluster");
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].keeper_index, 0, "oldest (original) wins");
    }

    #[test]
    fn unrelated_images_stay_apart() {
        let stripes = ImageBuffer::from_fn(256, 256, |x, _| {
            if x % 16 < 8 {
                Rgb([255, 0, 0])
            } else {
                Rgb([0, 0, 255])
            }
        });
        let checker = ImageBuffer::from_fn(256, 256, |x, y| {
            if (x / 8 + y / 8) % 2 == 0 {
                Rgb([0, 255, 0])
            } else {
                Rgb([10, 10, 10])
            }
        });
        let fp1 = crate::perceptual::fingerprint_image(&DynamicImage::ImageRgb8(stripes));
        let fp2 = crate::perceptual::fingerprint_image(&DynamicImage::ImageRgb8(checker));
        let records = vec![
            rec("/r/stripes.png", 1000.0, fp1, Some("cc".into())),
            rec("/r/checker.png", 2000.0, fp2, Some("dd".into())),
        ];
        let cfg = Config::default();
        assert!(find_similar_groups(&records, &cfg).is_empty());
    }

    #[test]
    fn byte_identical_pairs_do_not_start_similar_groups() {
        let img = DynamicImage::ImageRgb8(gradient(300, 300));
        let fp = crate::perceptual::fingerprint_image(&img);
        let records = vec![
            rec("/r/a.png", 1000.0, fp, Some("same".into())),
            rec("/r/b.png", 2000.0, fp, Some("same".into())),
        ];
        let cfg = Config::default();
        assert!(find_similar_groups(&records, &cfg).is_empty());
    }
}
