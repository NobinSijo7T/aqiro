use aqiro_core::WebSearchEngine;
use egui::{ColorImage, TextureHandle, TextureOptions};
use image::{ImageFormat, RgbaImage};
use std::collections::{HashMap, VecDeque};
use std::path::Path;

const LOGO_ICO_BYTES: &[u8] = include_bytes!("../../../assets/logo/logo.ico");
const ONBOARDING_BG_BYTES: &[u8] = include_bytes!("../../../assets/onboarding/bg.png");

const GOOGLE_SVG_BYTES: &[u8] = include_bytes!("../../../assets/logo/search_engines/google.svg");
const BRAVE_PNG_BYTES: &[u8] = include_bytes!("../../../assets/logo/search_engines/brave.png");
const DDG_SVG_BYTES: &[u8] = include_bytes!("../../../assets/logo/search_engines/duck_duck_go.svg");
const BING_SVG_BYTES: &[u8] = include_bytes!("../../../assets/logo/search_engines/bing.svg");

#[derive(Default)]
pub struct BrandAssets {
    logo_icon: Option<TextureHandle>,
    logo_load_attempted: bool,
    onboarding_bg: Option<TextureHandle>,
    bg_load_attempted: bool,
    search_engine_icons: HashMap<WebSearchEngine, Option<TextureHandle>>,
}

impl BrandAssets {
    pub fn logo_texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        if !self.logo_load_attempted {
            self.logo_load_attempted = true;
            if let Some((rgba, w, h)) = decode_ico_rgba(256, true) {
                let image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                self.logo_icon =
                    Some(ctx.load_texture("aqiro_brand_icon", image, TextureOptions::LINEAR));
            }
        }
        self.logo_icon.as_ref()
    }

    pub fn bg_texture(&mut self, ctx: &egui::Context) -> Option<&TextureHandle> {
        if !self.bg_load_attempted {
            self.bg_load_attempted = true;
            match image::load_from_memory_with_format(ONBOARDING_BG_BYTES, ImageFormat::Png) {
                Ok(img) => {
                    let rgba = img.to_rgba8();
                    let (w, h) = rgba.dimensions();
                    let color_img =
                        ColorImage::from_rgba_unmultiplied([w as usize, h as usize], rgba.as_raw());
                    self.onboarding_bg = Some(ctx.load_texture(
                        "aqiro_onboarding_bg",
                        color_img,
                        TextureOptions::LINEAR,
                    ));
                }
                Err(err) => {
                    tracing::warn!(?err, "failed to decode onboarding background image");
                }
            }
        }
        self.onboarding_bg.as_ref()
    }

    pub fn release_onboarding_bg(&mut self) {
        self.onboarding_bg = None;
        self.bg_load_attempted = false;
    }

    pub fn search_engine_texture(
        &mut self,
        ctx: &egui::Context,
        engine: WebSearchEngine,
    ) -> Option<&TextureHandle> {
        self.search_engine_icons.entry(engine).or_insert_with(|| {
            decode_search_engine_logo_rgba(engine, 64).map(|(rgba, w, h)| {
                let img = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
                ctx.load_texture(
                    format!("aqiro_search_engine_{}", engine.id()),
                    img,
                    TextureOptions::LINEAR,
                )
            })
        });
        self.search_engine_icons
            .get(&engine)
            .and_then(Option::as_ref)
    }
}

pub fn decode_search_engine_logo_rgba(
    engine: WebSearchEngine,
    target_side: u32,
) -> Option<(Vec<u8>, u32, u32)> {
    let side = target_side.clamp(16, 256);
    match engine {
        WebSearchEngine::Google => rasterize_svg_rgba(GOOGLE_SVG_BYTES, side),
        WebSearchEngine::DuckDuckGo => rasterize_svg_rgba(DDG_SVG_BYTES, side),
        WebSearchEngine::Bing => rasterize_svg_rgba(BING_SVG_BYTES, side),
        WebSearchEngine::Brave => {
            let decoded =
                image::load_from_memory_with_format(BRAVE_PNG_BYTES, ImageFormat::Png).ok()?;
            let resized = decoded.resize(side, side, image::imageops::FilterType::Lanczos3);
            let rgba = resized.to_rgba8();
            let (w, h) = rgba.dimensions();
            Some((rgba.into_raw(), w, h))
        }
    }
}

fn rasterize_svg_rgba(svg_bytes: &[u8], side: u32) -> Option<(Vec<u8>, u32, u32)> {
    let opts = resvg::usvg::Options::default();
    let tree = resvg::usvg::Tree::from_data(svg_bytes, &opts).ok()?;
    let svg_size = tree.size();
    let scale =
        (side as f32 / svg_size.width().max(1.0)).min(side as f32 / svg_size.height().max(1.0));
    let dx = (side as f32 - svg_size.width() * scale) * 0.5;
    let dy = (side as f32 - svg_size.height() * scale) * 0.5;
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale).post_translate(dx, dy);

    let mut pixmap = resvg::tiny_skia::Pixmap::new(side, side)?;
    resvg::render(&tree, transform, &mut pixmap.as_mut());

    // Convert premultiplied RGBA to unmultiplied RGBA for egui::ColorImage
    let mut raw = pixmap.take();
    for px in raw.as_chunks_mut::<4>().0 {
        let a = px[3];
        if a > 0 && a < 255 {
            let af = f32::from(a) / 255.0;
            px[0] = (f32::from(px[0]) / af).min(255.0) as u8;
            px[1] = (f32::from(px[1]) / af).min(255.0) as u8;
            px[2] = (f32::from(px[2]) / af).min(255.0) as u8;
        }
    }
    Some((raw, side, side))
}

pub fn decode_ico_rgba(preferred_size: u32, key_outer_black: bool) -> Option<(Vec<u8>, u32, u32)> {
    let png_slice = find_ico_png_slice(LOGO_ICO_BYTES, preferred_size)?;
    let decoded = image::load_from_memory_with_format(png_slice, ImageFormat::Png).ok()?;
    let mut rgba = decoded.to_rgba8();
    if key_outer_black {
        rgba = strip_outer_black_and_crop(&rgba);
    }
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

pub fn decode_app_icon_rgba(path: &Path) -> Option<(Vec<u8>, u32, u32)> {
    if let Some(rgba) = aqiro_platform::extract_shell_icon_rgba(path) {
        return Some(rgba);
    }
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let bytes = std::fs::read(path).ok()?;
    let png_bytes = match ext.as_str() {
        "png" => bytes.as_slice(),
        "ico" => find_ico_png_slice(&bytes, 32)?,
        _ => return None,
    };
    let decoded = image::load_from_memory_with_format(png_bytes, ImageFormat::Png).ok()?;
    let resized = if decoded.width() > 64 || decoded.height() > 64 {
        decoded.resize(32, 32, image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = resized.to_rgba8();
    let (w, h) = rgba.dimensions();
    Some((rgba.into_raw(), w, h))
}

fn find_ico_png_slice(ico: &[u8], preferred_size: u32) -> Option<&[u8]> {
    if ico.len() < 6 {
        return None;
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    if reserved != 0 || ico_type != 1 || count == 0 || ico.len() < 6 + count * 16 {
        return None;
    }

    let mut best: Option<(u32, &[u8])> = None;
    for i in 0..count {
        let entry = &ico[6 + i * 16..6 + (i + 1) * 16];
        let w = if entry[0] == 0 {
            256
        } else {
            u32::from(entry[0])
        };
        let size = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let offset = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let Some(slice) = ico.get(offset..offset.saturating_add(size)) else {
            continue;
        };
        if !slice.starts_with(b"\x89PNG") {
            continue;
        }
        if w == preferred_size {
            return Some(slice);
        }
        let dist = w.abs_diff(preferred_size);
        if best.is_none_or(|(best_dist, _)| dist < best_dist) {
            best = Some((dist, slice));
        }
    }
    best.map(|(_, s)| s)
}

/// Removes only the solid black padding reachable from the outer image perimeter
/// so the rounded squircle icon sits cleanly with transparent corners on any canvas.
fn strip_outer_black_and_crop(src: &RgbaImage) -> RgbaImage {
    let (w, h) = src.dimensions();
    if w == 0 || h == 0 {
        return src.clone();
    }
    let mut out = src.clone();
    let mut visited = vec![false; (w * h) as usize];
    let mut queue = VecDeque::new();

    let is_outer_black = |x: u32, y: u32| -> bool {
        let p = src.get_pixel(x, y).0;
        p[0].max(p[1]).max(p[2]) <= 12
    };

    for x in 0..w {
        for y in [0, h - 1] {
            if is_outer_black(x, y) {
                let idx = (y * w + x) as usize;
                if !visited[idx] {
                    visited[idx] = true;
                    queue.push_back((x, y));
                }
            }
        }
    }
    for y in 0..h {
        for x in [0, w - 1] {
            if is_outer_black(x, y) {
                let idx = (y * w + x) as usize;
                if !visited[idx] {
                    visited[idx] = true;
                    queue.push_back((x, y));
                }
            }
        }
    }

    while let Some((x, y)) = queue.pop_front() {
        out.get_pixel_mut(x, y).0[3] = 0;
        for (nx, ny) in [
            (x.wrapping_sub(1), y),
            (x + 1, y),
            (x, y.wrapping_sub(1)),
            (x, y + 1),
        ] {
            if nx < w && ny < h {
                let idx = (ny * w + nx) as usize;
                if !visited[idx] && is_outer_black(nx, ny) {
                    visited[idx] = true;
                    queue.push_back((nx, ny));
                }
            }
        }
    }

    // Tightly crop to non-transparent bounding box
    let mut min_x = w;
    let mut min_y = h;
    let mut max_x = 0_u32;
    let mut max_y = 0_u32;
    for y in 0..h {
        for x in 0..w {
            if out.get_pixel(x, y).0[3] > 0 {
                min_x = min_x.min(x);
                min_y = min_y.min(y);
                max_x = max_x.max(x);
                max_y = max_y.max(y);
            }
        }
    }

    if min_x <= max_x && min_y <= max_y {
        image::imageops::crop_imm(&out, min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
            .to_image()
    } else {
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_ico_and_crops_with_transparent_corners() {
        let (rgba, w, h) = decode_ico_rgba(256, true).expect("decode logo.ico");
        assert!(w > 100 && h > 100);
        assert_eq!(rgba.len(), (w * h * 4) as usize);
        assert_eq!(rgba[3], 0);
        let center_idx = (((h / 2) * w + (w / 2)) * 4) as usize;
        assert_eq!(rgba[center_idx + 3], 255);
    }

    #[test]
    fn decodes_all_search_engine_logos_cleanly() {
        for engine in WebSearchEngine::ALL {
            let (rgba, w, h) =
                decode_search_engine_logo_rgba(engine, 64).expect("decode search engine logo");
            assert!(w >= 32 && h >= 32, "{engine:?} too small: {w}x{h}");
            assert_eq!(rgba.len(), (w * h * 4) as usize);
            assert!(
                rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 200),
                "{engine:?} should contain opaque pixels"
            );
        }
    }
}
