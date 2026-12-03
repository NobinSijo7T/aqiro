pub mod pir;
pub mod ppocr;

pub use pir::PirError;
pub use ppocr::{OcrBox, OcrLine, OcrOutput, PpOcrEngine};

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static OCR_SINGLETON: OnceLock<Result<PpOcrEngine, String>> = OnceLock::new();

pub struct OcrService;

impl OcrService {
    pub fn locate_models_dir() -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(env_dir) = std::env::var("AQIRO_OCR_DIR") {
            candidates.push(PathBuf::from(env_dir));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.join("assets/models/ocr"));
            candidates.push(dir.join("../assets/models/ocr"));
            candidates.push(dir.join("../share/aqiro/assets/models/ocr"));
        }
        candidates.push(PathBuf::from("assets/models/ocr"));
        candidates.push(PathBuf::from("/usr/share/aqiro/assets/models/ocr"));
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/ocr"));

        candidates.into_iter().find(|p| is_valid_ocr_root(p))
    }

    pub fn global() -> Result<&'static PpOcrEngine, String> {
        match OCR_SINGLETON.get_or_init(|| {
            let root = Self::locate_models_dir()
                .ok_or_else(|| "OCR models not found in assets/models/ocr/pp-ocrv5".to_string())?;
            PpOcrEngine::load(&root).map_err(|e| e.to_string())
        }) {
            Ok(engine) => Ok(engine),
            Err(msg) => Err(msg.clone()),
        }
    }

    pub fn extract_text_from_path(path: &Path) -> Result<OcrOutput, String> {
        let engine = Self::global()?;
        engine.recognize_image_path(path).map_err(|e| e.to_string())
    }

    pub fn extract_text_from_rgba(
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrOutput, String> {
        let engine = Self::global()?;
        engine
            .recognize_rgba(rgba, width, height)
            .map_err(|e| e.to_string())
    }
}

fn is_valid_ocr_root(root: &Path) -> bool {
    root.join("pp-ocrv5/detection/PP-OCRv5_mobile_det_infer/inference.json")
        .is_file()
        && root
            .join("pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer/inference.json")
            .is_file()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_pp_ocrv5_models_and_runs_end_to_end_pipeline() {
        let engine = OcrService::global().expect("PP-OCRv5 models should load cleanly");
        // Render a crisp high-contrast banner ("AQIRO 2026") using clean 5x7 glyphs scaled 6x.
        let text = "AQIRO 2026";
        let scale = 6u32;
        let pad_x = 40u32;
        let pad_y = 40u32;
        let glyph_w = 5u32;
        let glyph_gap = 2u32;
        let width = pad_x * 2 + (text.len() as u32) * (glyph_w + glyph_gap) * scale;
        let height = pad_y * 2 + 7 * scale;

        let mut rgba = vec![255u8; (width * height * 4) as usize];
        for (idx, ch) in text.chars().enumerate() {
            let bits = glyph_5x7(ch);
            let gx = pad_x + (idx as u32) * (glyph_w + glyph_gap) * scale;
            for (row, &mask) in bits.iter().enumerate() {
                for col in 0..5u32 {
                    if (mask >> (4 - col)) & 1 == 1 {
                        for sy in 0..scale {
                            for sx in 0..scale {
                                let px = gx + col * scale + sx;
                                let py = pad_y + (row as u32) * scale + sy;
                                let off = ((py * width + px) * 4) as usize;
                                rgba[off] = 18;
                                rgba[off + 1] = 18;
                                rgba[off + 2] = 20;
                                rgba[off + 3] = 255;
                            }
                        }
                    }
                }
            }
        }

        let res = engine
            .recognize_rgba(&rgba, width, height)
            .expect("OCR forward pass should succeed");
        eprintln!("synthetic OCR ({} ms): {:?}", res.elapsed_ms, res.text);
        if let Ok(path) = std::env::var("AQIRO_OCR_BENCH_IMG") {
            let real = engine
                .recognize_image_path(Path::new(&path))
                .expect("real image OCR");
            eprintln!(
                "real screenshot OCR ({} ms, {} lines):\n{}",
                real.elapsed_ms,
                real.lines.len(),
                real.text
            );
        }
        assert!(
            !res.text.is_empty(),
            "OCR should detect and recognize rendered text, got empty result"
        );
        let upper = res.text.to_ascii_uppercase();
        assert!(
            upper.contains("AQIRO") || upper.contains("2026"),
            "expected AQIRO / 2026 in OCR output, got: {:?}",
            res.text
        );
    }

    fn glyph_5x7(ch: char) -> [u8; 7] {
        match ch {
            'A' => [
                0b01110, 0b10001, 0b10001, 0b11111, 0b10001, 0b10001, 0b10001,
            ],
            'Q' => [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10101, 0b10010, 0b01101,
            ],
            'I' => [
                0b11111, 0b00100, 0b00100, 0b00100, 0b00100, 0b00100, 0b11111,
            ],
            'R' => [
                0b11110, 0b10001, 0b10001, 0b11110, 0b10100, 0b10010, 0b10001,
            ],
            'O' => [
                0b01110, 0b10001, 0b10001, 0b10001, 0b10001, 0b10001, 0b01110,
            ],
            '2' => [
                0b01110, 0b10001, 0b00001, 0b00110, 0b01000, 0b10000, 0b11111,
            ],
            '0' => [
                0b01110, 0b10011, 0b10101, 0b10101, 0b11001, 0b10001, 0b01110,
            ],
            '6' => [
                0b01110, 0b10000, 0b10000, 0b11110, 0b10001, 0b10001, 0b01110,
            ],
            _ => [0; 7],
        }
    }
}
