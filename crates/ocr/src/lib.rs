pub mod pir;
pub mod ppocr;

pub use pir::PirError;
pub use ppocr::{OcrBox, OcrLine, OcrOutput, PpOcrEngine};

use image::ImageReader;
use image::imageops::FilterType;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const EMBEDDED_DET_JSON: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/detection/PP-OCRv5_mobile_det_infer/inference.json"
);
const EMBEDDED_DET_PARAMS: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/detection/PP-OCRv5_mobile_det_infer/inference.pdiparams"
);
const EMBEDDED_DET_YML: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/detection/PP-OCRv5_mobile_det_infer/inference.yml"
);
const EMBEDDED_REC_JSON: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer/inference.json"
);
const EMBEDDED_REC_PARAMS: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer/inference.pdiparams"
);
const EMBEDDED_REC_YML: &[u8] = include_bytes!(
    "../../../assets/models/ocr/pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer/inference.yml"
);

struct OcrLifecycleState {
    engine: Option<PpOcrEngine>,
    last_used: Instant,
    last_error: Option<String>,
}

static OCR_STATE: OnceLock<Mutex<OcrLifecycleState>> = OnceLock::new();

fn state_lock() -> &'static Mutex<OcrLifecycleState> {
    OCR_STATE.get_or_init(|| {
        Mutex::new(OcrLifecycleState {
            engine: None,
            last_used: Instant::now(),
            last_error: None,
        })
    })
}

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
            candidates.push(dir.join("models/ocr"));
            candidates.push(dir.join("../assets/models/ocr"));
            candidates.push(dir.join("../share/aqiro/assets/models/ocr"));
        }
        candidates.push(PathBuf::from("assets/models/ocr"));
        candidates.push(PathBuf::from("/usr/share/aqiro/assets/models/ocr"));
        candidates.push(fallback_cache_root());
        candidates.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../assets/models/ocr"));

        candidates.into_iter().find(|p| is_valid_ocr_root(p))
    }

    pub fn is_available() -> bool {
        true
    }

    fn locate_or_materialize_models_dir() -> Result<PathBuf, String> {
        if let Some(dir) = Self::locate_models_dir() {
            return Ok(dir);
        }
        materialize_embedded_ocr_models()
    }

    pub fn is_loaded() -> bool {
        state_lock()
            .lock()
            .map(|g| g.engine.is_some())
            .unwrap_or(false)
    }

    pub fn preload() -> Result<(), String> {
        Self::with_engine(|_| Ok(()))
    }

    pub fn unload_if_idle(max_idle: Duration) -> bool {
        if let Ok(mut guard) = state_lock().lock()
            && guard.engine.is_some()
            && guard.last_used.elapsed() >= max_idle
        {
            guard.engine = None;
            return true;
        }
        false
    }

    pub fn unload_now() {
        if let Ok(mut guard) = state_lock().lock() {
            guard.engine = None;
        }
    }

    pub fn last_error() -> Option<String> {
        state_lock().lock().ok().and_then(|g| g.last_error.clone())
    }

    fn with_engine<R>(f: impl FnOnce(&PpOcrEngine) -> Result<R, String>) -> Result<R, String> {
        let mut guard = state_lock()
            .lock()
            .map_err(|_| "OCR service mutex poisoned".to_string())?;
        if guard.engine.is_none() {
            let root = Self::locate_or_materialize_models_dir().inspect_err(|msg| {
                guard.last_error = Some(msg.clone());
            })?;
            match PpOcrEngine::load(&root) {
                Ok(engine) => {
                    guard.last_error = None;
                    guard.engine = Some(engine);
                }
                Err(err) => {
                    let msg = err.to_string();
                    guard.last_error = Some(msg.clone());
                    return Err(msg);
                }
            }
        }
        let engine = guard.engine.as_ref().expect("engine loaded");
        let res = f(engine);
        guard.last_used = Instant::now();
        res
    }

    pub fn extract_text_from_path(path: &Path) -> Result<OcrOutput, String> {
        Self::extract_text_from_file_limited(path, 2560, 32 * 1024 * 1024)
    }

    pub fn extract_text_from_file_limited(
        path: &Path,
        max_dimension: u32,
        max_file_size_bytes: u64,
    ) -> Result<OcrOutput, String> {
        let meta = std::fs::metadata(path)
            .map_err(|e| format!("cannot stat image {}: {e}", path.display()))?;
        if meta.len() > max_file_size_bytes {
            return Err(format!(
                "image {} exceeds max file size ({} > {} bytes)",
                path.display(),
                meta.len(),
                max_file_size_bytes
            ));
        }

        let reader = ImageReader::open(path)
            .map_err(|e| format!("cannot open image {}: {e}", path.display()))?
            .with_guessed_format()
            .map_err(|e| format!("unsupported image format {}: {e}", path.display()))?;
        let (orig_w, orig_h) = reader
            .into_dimensions()
            .map_err(|e| format!("corrupted or unreadable image {}: {e}", path.display()))?;
        if orig_w == 0 || orig_h == 0 {
            return Err(format!("empty image dimensions {}x{}", orig_w, orig_h));
        }

        // Guard against decompression bombs before decoding full raster into memory.
        if u64::from(orig_w) * u64::from(orig_h) > 16_000_000 {
            return Err(format!(
                "image {} dimensions ({}x{}) exceed safety limit",
                path.display(),
                orig_w,
                orig_h
            ));
        }

        let decoded = ImageReader::open(path)
            .map_err(|e| format!("cannot re-open image {}: {e}", path.display()))?
            .with_guessed_format()
            .map_err(|e| format!("unsupported image format {}: {e}", path.display()))?
            .decode()
            .map_err(|e| format!("corrupted image decode {}: {e}", path.display()))?;

        let cap = max_dimension.max(256);
        let resized = if orig_w > cap || orig_h > cap {
            decoded.resize(cap, cap, FilterType::Triangle)
        } else {
            decoded
        };
        let rgba = resized.to_rgba8();
        let (w, h) = rgba.dimensions();
        let raw = rgba.into_raw();
        let result = Self::extract_text_from_rgba(&raw, w, h);
        drop(raw);
        result
    }

    pub fn extract_text_from_rgba(
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrOutput, String> {
        Self::with_engine(|engine| {
            engine
                .recognize_rgba(rgba, width, height)
                .map_err(|e| e.to_string())
        })
    }
}

fn is_valid_ocr_root(root: &Path) -> bool {
    let det = root.join("pp-ocrv5/detection/PP-OCRv5_mobile_det_infer");
    let rec = root.join("pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer");
    det.join("inference.json").is_file()
        && det.join("inference.pdiparams").is_file()
        && det.join("inference.yml").is_file()
        && rec.join("inference.json").is_file()
        && rec.join("inference.pdiparams").is_file()
        && rec.join("inference.yml").is_file()
}

fn fallback_cache_root() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("AQIRO/models/ocr");
    }
    #[cfg(not(target_os = "windows"))]
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(base).join("aqiro/models/ocr");
    } else if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/aqiro/models/ocr");
    }
    std::env::temp_dir().join("aqiro-models/ocr")
}

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    if target.is_file()
        && let Ok(meta) = std::fs::metadata(target)
        && meta.len() == bytes.len() as u64
    {
        return Ok(());
    }
    if let Some(parent) = target.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("create dir {parent:?}: {e}"))?;
    }
    let tmp = target.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("write {tmp:?}: {e}"))?;
    if target.exists() {
        let _ = std::fs::remove_file(target);
    }
    std::fs::rename(&tmp, target).map_err(|e| format!("rename {target:?}: {e}"))
}

fn materialize_embedded_ocr_models() -> Result<PathBuf, String> {
    let root = fallback_cache_root();
    let det = root.join("pp-ocrv5/detection/PP-OCRv5_mobile_det_infer");
    let rec = root.join("pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer");
    write_file_atomic(&det.join("inference.json"), EMBEDDED_DET_JSON)?;
    write_file_atomic(&det.join("inference.pdiparams"), EMBEDDED_DET_PARAMS)?;
    write_file_atomic(&det.join("inference.yml"), EMBEDDED_DET_YML)?;
    write_file_atomic(&rec.join("inference.json"), EMBEDDED_REC_JSON)?;
    write_file_atomic(&rec.join("inference.pdiparams"), EMBEDDED_REC_PARAMS)?;
    write_file_atomic(&rec.join("inference.yml"), EMBEDDED_REC_YML)?;
    Ok(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_pp_ocrv5_models_and_runs_end_to_end_pipeline() {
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

        let res = OcrService::extract_text_from_rgba(&rgba, width, height)
            .expect("OCR forward pass should succeed");
        assert!(OcrService::is_loaded());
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

        let corrupted_path =
            std::env::temp_dir().join(format!("aqiro-corrupt-{}.png", std::process::id()));
        std::fs::write(&corrupted_path, b"not-a-valid-png").expect("write corrupt test file");
        assert!(
            OcrService::extract_text_from_file_limited(&corrupted_path, 2048, 1024 * 1024).is_err()
        );
        let _ = std::fs::remove_file(&corrupted_path);

        assert!(OcrService::unload_if_idle(Duration::ZERO));
        assert!(!OcrService::is_loaded());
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
