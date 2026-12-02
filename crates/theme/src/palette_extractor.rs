use crate::tokens::{RgbaColor, ThemeError};
use aqiro_core::ExtractedSwatch;
use image::imageops::FilterType;
use std::path::Path;

const MAX_EXTRACT_DIM: u32 = 96;
const MAX_WALLPAPER_FILE_BYTES: u64 = 64 * 1024 * 1024;
const K_CLUSTERS: usize = 6;
const KMEANS_ITERS: usize = 10;

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedCluster {
    pub color: RgbaColor,
    pub weight: f32,
    pub saturation: f32,
    pub luminance: f32,
    pub chroma: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ExtractedWallpaperPalette {
    pub clusters: Vec<ExtractedCluster>,
    pub dominant: RgbaColor,
    pub secondary: RgbaColor,
    pub accent: RgbaColor,
    pub mean_brightness: f32,
    pub mean_saturation: f32,
    pub contrast_range: f32,
}

impl ExtractedWallpaperPalette {
    pub fn to_swatches(&self) -> Vec<ExtractedSwatch> {
        self.clusters
            .iter()
            .map(|c| ExtractedSwatch {
                hex: c.color.to_hex(),
                weight: c.weight,
                saturation: c.saturation,
                luminance: c.luminance,
            })
            .collect()
    }
}

#[derive(Clone, Copy)]
struct OklabSample {
    l: f32,
    a: f32,
    b: f32,
}

impl OklabSample {
    fn from_srgb(r: u8, g: u8, b: u8) -> Self {
        let to_lin = |c: u8| -> f32 {
            let s = f32::from(c) / 255.0;
            if s <= 0.04045 {
                s / 12.92
            } else {
                ((s + 0.055) / 1.055).powf(2.4)
            }
        };
        let lr = to_lin(r);
        let lg = to_lin(g);
        let lb = to_lin(b);

        let l_ = (0.412_221_46 * lr + 0.536_332_55 * lg + 0.051_445_995 * lb).cbrt();
        let m_ = (0.211_903_5 * lr + 0.680_699_5 * lg + 0.107_396_96 * lb).cbrt();
        let s_ = (0.088_302_46 * lr + 0.281_718_85 * lg + 0.629_978_7 * lb).cbrt();

        Self {
            l: 0.210_454_26 * l_ + 0.793_617_8 * m_ - 0.004_072_047 * s_,
            a: 1.977_998_5 * l_ - 2.428_592_2 * m_ + 0.450_593_7 * s_,
            b: 0.025_904_037 * l_ + 0.782_771_77 * m_ - 0.808_675_77 * s_,
        }
    }

    fn to_srgb(self) -> RgbaColor {
        let l_ = self.l + 0.396_337_78 * self.a + 0.215_803_76 * self.b;
        let m_ = self.l - 0.105_561_346 * self.a - 0.063_854_17 * self.b;
        let s_ = self.l - 0.089_484_18 * self.a - 1.291_485_5 * self.b;

        let l = l_ * l_ * l_;
        let m = m_ * m_ * m_;
        let s = s_ * s_ * s_;

        let lr = 4.076_741_7 * l - 3.307_711_6 * m + 0.230_969_94 * s;
        let lg = -1.268_438 * l + 2.609_757_4 * m - 0.341_319_38 * s;
        let lb = -0.004_196_086_3 * l - 0.703_418_6 * m + 1.707_614_7 * s;

        let to_u8 = |lin: f32| -> u8 {
            let lin = lin.clamp(0.0, 1.0);
            let srgb = if lin <= 0.003_130_8 {
                12.92 * lin
            } else {
                1.055 * lin.powf(1.0 / 2.4) - 0.055
            };
            (srgb * 255.0).round().clamp(0.0, 255.0) as u8
        };

        RgbaColor::rgb(to_u8(lr), to_u8(lg), to_u8(lb))
    }

    fn dist_sq(self, other: Self) -> f32 {
        let dl = self.l - other.l;
        let da = self.a - other.a;
        let db = self.b - other.b;
        dl * dl + da * da + db * db
    }
}

pub fn extract_palette_from_image_path(
    path: &Path,
) -> Result<ExtractedWallpaperPalette, ThemeError> {
    let meta = std::fs::metadata(path)
        .map_err(|e| ThemeError::WallpaperIo(format!("{}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(ThemeError::WallpaperIo(format!(
            "{} is not a file",
            path.display()
        )));
    }
    if meta.len() > MAX_WALLPAPER_FILE_BYTES {
        return Err(ThemeError::WallpaperIo(format!(
            "{} exceeds 64 MB safety limit",
            path.display()
        )));
    }

    let reader = image::ImageReader::open(path)
        .map_err(|e| ThemeError::WallpaperIo(format!("{}: {e}", path.display())))?
        .with_guessed_format()
        .map_err(|e| ThemeError::ImageDecode(e.to_string()))?;
    let decoded = reader
        .decode()
        .map_err(|e| ThemeError::ImageDecode(e.to_string()))?;

    let resized = if decoded.width() > MAX_EXTRACT_DIM || decoded.height() > MAX_EXTRACT_DIM {
        decoded.resize(MAX_EXTRACT_DIM, MAX_EXTRACT_DIM, FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    extract_palette_from_rgba(rgba.as_raw(), w, h)
}

pub fn extract_palette_from_rgba(
    rgba: &[u8],
    width: u32,
    height: u32,
) -> Result<ExtractedWallpaperPalette, ThemeError> {
    if width == 0 || height == 0 || rgba.len() < (width as usize * height as usize * 4) {
        return Err(ThemeError::ImageDecode(
            "empty or malformed pixel buffer".to_string(),
        ));
    }

    // Subsample evenly if caller passed raw buffer larger than 96x96
    let step_x = (width / MAX_EXTRACT_DIM).max(1) as usize;
    let step_y = (height / MAX_EXTRACT_DIM).max(1) as usize;

    let mut samples = Vec::with_capacity((width as usize / step_x) * (height as usize / step_y));
    let mut sum_l = 0.0f64;
    let mut sum_sat = 0.0f64;
    let mut min_l = 1.0f32;
    let mut max_l = 0.0f32;

    for y in (0..height as usize).step_by(step_y) {
        let row_off = y * (width as usize) * 4;
        for x in (0..width as usize).step_by(step_x) {
            let idx = row_off + x * 4;
            let [r, g, b, a] = [rgba[idx], rgba[idx + 1], rgba[idx + 2], rgba[idx + 3]];
            if a < 32 {
                continue;
            }
            let sample = OklabSample::from_srgb(r, g, b);
            let (_, sat, lum) = RgbaColor::rgb(r, g, b).to_hsl();
            sum_l += f64::from(lum);
            sum_sat += f64::from(sat);
            min_l = min_l.min(lum);
            max_l = max_l.max(lum);
            samples.push(sample);
        }
    }

    if samples.is_empty() {
        return Err(ThemeError::ImageDecode(
            "wallpaper contains no opaque pixels".to_string(),
        ));
    }

    let n = samples.len() as f64;
    let mean_brightness = (sum_l / n) as f32;
    let mean_saturation = (sum_sat / n) as f32;
    let contrast_range = (max_l - min_l).clamp(0.0, 1.0);

    // Deterministic farthest-point k-means++ initialization in OKLab space
    let k = K_CLUSTERS.min(samples.len());
    let mut centroids = Vec::with_capacity(k);
    centroids.push(samples[samples.len() / 2]);
    while centroids.len() < k {
        let mut best_idx = 0;
        let mut best_dist = -1.0f32;
        for (i, s) in samples.iter().enumerate() {
            let d = centroids
                .iter()
                .map(|c| s.dist_sq(*c))
                .fold(f32::INFINITY, f32::min);
            if d > best_dist {
                best_dist = d;
                best_idx = i;
            }
        }
        if best_dist <= 1e-6 {
            break;
        }
        centroids.push(samples[best_idx]);
    }

    let actual_k = centroids.len();
    let mut assignments = vec![0usize; samples.len()];

    for _ in 0..KMEANS_ITERS {
        let mut sums = vec![(0.0f32, 0.0f32, 0.0f32, 0usize); actual_k];
        for (s_idx, s) in samples.iter().enumerate() {
            let mut best_c = 0;
            let mut best_d = f32::INFINITY;
            for (c_idx, c) in centroids.iter().enumerate() {
                let d = s.dist_sq(*c);
                if d < best_d {
                    best_d = d;
                    best_c = c_idx;
                }
            }
            assignments[s_idx] = best_c;
            sums[best_c].0 += s.l;
            sums[best_c].1 += s.a;
            sums[best_c].2 += s.b;
            sums[best_c].3 += 1;
        }
        for (c_idx, sum) in sums.into_iter().enumerate() {
            if sum.3 > 0 {
                let cnt = sum.3 as f32;
                centroids[c_idx] = OklabSample {
                    l: sum.0 / cnt,
                    a: sum.1 / cnt,
                    b: sum.2 / cnt,
                };
            }
        }
    }

    let mut counts = vec![0usize; actual_k];
    for c_idx in assignments {
        counts[c_idx] += 1;
    }

    let total_f = samples.len() as f32;
    let mut clusters: Vec<ExtractedCluster> = centroids
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(lab, count)| {
            let color = lab.to_srgb();
            let (_, sat, _) = color.to_hsl();
            let chroma = (lab.a * lab.a + lab.b * lab.b).sqrt();
            ExtractedCluster {
                color,
                weight: count as f32 / total_f,
                saturation: sat,
                luminance: color.relative_luminance() as f32,
                chroma,
            }
        })
        .collect();

    clusters.sort_by(|a, b| {
        b.weight
            .partial_cmp(&a.weight)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let dominant = clusters[0].color;
    let secondary = clusters
        .iter()
        .skip(1)
        .max_by(|a, b| {
            let score = |c: &ExtractedCluster| {
                let dist = color_distance_rgb(c.color, dominant);
                c.weight * dist
            };
            score(a)
                .partial_cmp(&score(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.color)
        .unwrap_or(dominant);

    // Accent candidate balances chroma with visibility so tiny noise specs don't dominate,
    // and overly neon saturation gets softly moderated during adaptive generation.
    let accent = clusters
        .iter()
        .max_by(|a, b| {
            let score = |c: &ExtractedCluster| {
                let chrom_boost = c.chroma.min(0.24);
                let mid_lum_bonus = 1.0 - (c.luminance - 0.38).abs().min(0.6);
                (chrom_boost * 2.2 + 0.04) * c.weight.sqrt() * mid_lum_bonus
            };
            score(a)
                .partial_cmp(&score(b))
                .unwrap_or(std::cmp::Ordering::Equal)
        })
        .map(|c| c.color)
        .unwrap_or(dominant);

    Ok(ExtractedWallpaperPalette {
        clusters,
        dominant,
        secondary,
        accent,
        mean_brightness,
        mean_saturation,
        contrast_range,
    })
}

fn color_distance_rgb(a: RgbaColor, b: RgbaColor) -> f32 {
    let dr = f32::from(a.r) - f32::from(b.r);
    let dg = f32::from(a.g) - f32::from(b.g);
    let db = f32::from(a.b) - f32::from(b.b);
    (dr * dr + dg * dg + db * db).sqrt() / 441.67
}
