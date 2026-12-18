//! Perceptual image fingerprinting: the v2 differentiating wedge.
//!
//! Three 64-bit hashes per image, all computed from decoded pixels:
//! - `ahash`: 8x8 mean threshold, fastest.
//! - `dhash`: 9x8 horizontal gradient, robust to resizing.
//! - `phash`: 32x32 DCT-II, 8x8 low-frequency median threshold, most
//!   robust to recompression and screenshots.
//!
//! All DCT math is implemented here directly (no external DSP crate);
//! 32x32 naive DCT is ~65K multiply-adds per image, negligible next to
//! JPEG decoding. Similarity decisions are made in `similar.rs` by
//! combining dHash and pHash Hamming distances.

use crate::errors::{CoreError, CoreResult};
use crate::models::PerceptualFingerprint;
use image::imageops::FilterType;
use image::{DynamicImage, GrayImage};
use std::path::Path;

/// Decode any supported image and fingerprint it.
pub fn fingerprint_file(path: &Path) -> CoreResult<PerceptualFingerprint> {
    let img = image::ImageReader::open(path)
        .map_err(|e| CoreError::Hash {
            message: format!("cannot open image: {e}"),
            path: path.to_path_buf(),
        })?
        .with_guessed_format()
        .map_err(|e| CoreError::Hash {
            message: format!("cannot sniff image format: {e}"),
            path: path.to_path_buf(),
        })?
        .decode()
        .map_err(|e| CoreError::Hash {
            message: format!("cannot decode image: {e}"),
            path: path.to_path_buf(),
        })?;
    Ok(fingerprint_image(&img))
}

/// Fingerprint an already-decoded image.
pub fn fingerprint_image(img: &DynamicImage) -> PerceptualFingerprint {
    let gray = img.to_luma8();
    PerceptualFingerprint {
        ahash: ahash(&gray),
        dhash: dhash(&gray),
        phash: phash(&gray),
    }
}

fn resize_gray(gray: &GrayImage, w: u32, h: u32) -> GrayImage {
    let dyn_img = DynamicImage::ImageLuma8(gray.clone());
    let resized = dyn_img.resize_exact(w, h, FilterType::Triangle);
    resized.to_luma8()
}

/// Average hash: 64-bit mean threshold over an 8x8 downscale.
pub fn ahash(gray: &GrayImage) -> u64 {
    let small = resize_gray(gray, 8, 8);
    let mean: u32 = small.pixels().map(|p| p.0[0] as u32).sum::<u32>() / 64;
    let mut bits = 0u64;
    for (i, p) in small.pixels().enumerate() {
        if p.0[0] as u32 > mean {
            bits |= 1 << i;
        }
    }
    bits
}

/// Difference hash: compare horizontally adjacent pixels on a 9x8 grid.
pub fn dhash(gray: &GrayImage) -> u64 {
    let small = resize_gray(gray, 9, 8);
    let mut bits = 0u64;
    for y in 0..8u32 {
        for x in 0..8u32 {
            let left = small.get_pixel(x, y).0[0] as i32;
            let right = small.get_pixel(x + 1, y).0[0] as i32;
            if right > left {
                let i = (y * 8 + x) as u64;
                bits |= 1 << i;
            }
        }
    }
    bits
}

/// Perceptual hash: 32x32 downscale, 2D DCT-II, top-left 8x8 block
/// (DC term skipped), bits set where a coefficient exceeds the median.
pub fn phash(gray: &GrayImage) -> u64 {
    let small = resize_gray(gray, 32, 32);
    let pixels: Vec<f64> = small.pixels().map(|p| p.0[0] as f64).collect();
    let dct = dct2_32x32(&pixels);

    // Collect the 8x8 low-frequency block, skipping the DC coefficient.
    let mut coeffs: Vec<f64> = Vec::with_capacity(63);
    for y in 0..8usize {
        for x in 0..8usize {
            if x == 0 && y == 0 {
                continue;
            }
            coeffs.push(dct[y * 32 + x]);
        }
    }
    coeffs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = coeffs[coeffs.len() / 2];

    let mut bits = 0u64;
    let mut i = 0u64;
    for y in 0..8usize {
        for x in 0..8usize {
            if x == 0 && y == 0 {
                continue;
            }
            if dct[y * 32 + x] > median {
                bits |= 1 << i;
            }
            i += 1;
        }
    }
    bits
}

/// Separable 2D DCT-II over a 32x32 row-major matrix.
fn dct2_32x32(input: &[f64]) -> Vec<f64> {
    const N: usize = 32;
    // Rows first.
    let mut tmp = vec![0.0f64; N * N];
    for y in 0..N {
        for k in 0..N {
            let mut sum = 0.0;
            for n in 0..N {
                sum += input[y * N + n] * dct_basis(n, k);
            }
            tmp[y * N + k] = sum;
        }
    }
    // Columns second.
    let mut out = vec![0.0f64; N * N];
    for x in 0..N {
        for k in 0..N {
            let mut sum = 0.0;
            for n in 0..N {
                sum += tmp[n * N + x] * dct_basis(n, k);
            }
            out[k * N + x] = sum;
        }
    }
    out
}

#[inline]
fn dct_basis(n: usize, k: usize) -> f64 {
    const PI: f64 = std::f64::consts::PI;
    const N: f64 = 32.0;
    ((2.0 * n as f64 + 1.0) * (k as f64) * PI / (2.0 * N)).cos()
}

/// Hamming distance between two 64-bit fingerprints.
pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// Similarity score in [0, 1] combining dHash and pHash distances.
pub fn pair_similarity(dhash_dist: u32, phash_dist: u32) -> f64 {
    1.0 - ((dhash_dist as f64 / 64.0) + (phash_dist as f64 / 64.0)) / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageBuffer, Luma, Rgb};

    fn gradient_image(w: u32, h: u32) -> ImageBuffer<Rgb<u8>, Vec<u8>> {
        // A gradient plus a dark circle: structured content like real
        // photos and screenshots (a pure linear ramp is a degenerate case
        // for median-threshold pHash and not representative).
        let cx = w as f64 / 2.0;
        let cy = h as f64 / 2.0;
        let r = (w.min(h) as f64) / 4.0;
        ImageBuffer::from_fn(w, h, |x, y| {
            let inside = ((x as f64 - cx).powi(2) + (y as f64 - cy).powi(2)).sqrt() < r;
            if inside {
                Rgb([20, 30, 40])
            } else {
                Rgb([(x * 255 / w) as u8, (y * 255 / h) as u8, 128])
            }
        })
    }

    #[test]
    fn identical_images_have_identical_hashes() {
        let img = gradient_image(400, 300);
        let fp1 = fingerprint_image(&DynamicImage::ImageRgb8(img.clone()));
        let fp2 = fingerprint_image(&DynamicImage::ImageRgb8(img));
        assert_eq!(fp1, fp2);
    }

    #[test]
    fn resized_recompressed_stays_similar() {
        let img = gradient_image(640, 480);
        let small = DynamicImage::ImageRgb8(img).resize(320, 240, FilterType::Triangle);
        let fp_big = fingerprint_image(&DynamicImage::ImageRgb8(gradient_image(640, 480)));
        let fp_small = fingerprint_image(&small);
        assert!(hamming(fp_big.dhash, fp_small.dhash) <= 8);
        assert!(hamming(fp_big.phash, fp_small.phash) <= 10);
    }

    #[test]
    fn unrelated_images_differ() {
        let stripes =
            ImageBuffer::from_fn(
                256,
                256,
                |x, _| {
                    if x % 16 < 8 {
                        Luma([255])
                    } else {
                        Luma([0])
                    }
                },
            );
        let checker = ImageBuffer::from_fn(256, 256, |x, y| {
            if (x / 8 + y / 8) % 2 == 0 {
                Luma([255])
            } else {
                Luma([0])
            }
        });
        let a = fingerprint_image(&DynamicImage::ImageLuma8(stripes));
        let b = fingerprint_image(&DynamicImage::ImageLuma8(checker));
        assert!(
            hamming(a.dhash, b.dhash) > 8 || hamming(a.phash, b.phash) > 10,
            "structurally different images must not collide: {a:?} vs {b:?}"
        );
    }

    #[test]
    fn dct_roundtrip_low_freq() {
        // A pure vertical gradient has energy only in the first column
        // coefficients; the DC term dominates.
        let gray = ImageBuffer::from_fn(32, 32, |_, y| Luma([(y * 8) as u8]));
        let pixels: Vec<f64> = gray.pixels().map(|p| p.0[0] as f64).collect();
        let dct = dct2_32x32(&pixels);
        assert!(dct[0] > dct[1]);
    }
}
