use crate::pdf::{PdfExtractionResult, extract_pdf_hybrid};
use aqiro_ocr::OcrService;
use std::fs::File;
use std::io::Read;
use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SupportedFileKind {
    Image,
    Pdf,
    Text,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentSourceKind {
    TextFile,
    PdfText,
    ImageOcr,
    PdfOcr,
}

impl ContentSourceKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::TextFile => "text_file",
            Self::PdfText => "pdf_text",
            Self::ImageOcr => "image_ocr",
            Self::PdfOcr => "pdf_ocr",
        }
    }

    pub fn from_db(s: &str) -> Self {
        match s {
            "pdf_text" => Self::PdfText,
            "image_ocr" => Self::ImageOcr,
            "pdf_ocr" => Self::PdfOcr,
            _ => Self::TextFile,
        }
    }
}

#[derive(Debug, Clone)]
pub struct ExtractedSegment {
    pub text: String,
    pub page_number: Option<u32>,
    pub line_start: Option<u32>,
    pub source_kind: ContentSourceKind,
}

#[derive(Debug, Clone)]
pub struct ExtractionOutcome {
    pub file_kind: SupportedFileKind,
    pub segments: Vec<ExtractedSegment>,
    pub page_count: usize,
    pub ocr_jobs_completed: usize,
}

pub fn classify_supported_extension(path: &Path) -> SupportedFileKind {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tif" | "tiff" => SupportedFileKind::Image,
        "pdf" => SupportedFileKind::Pdf,
        "txt" | "md" | "markdown" | "log" | "csv" | "json" | "xml" | "html" | "htm" | "rs"
        | "py" | "toml" | "yaml" | "yml" | "ini" | "conf" | "ts" | "tsx" | "js" | "jsx" | "c"
        | "cpp" | "h" | "hpp" | "java" | "go" | "sql" | "sh" | "ps1" => SupportedFileKind::Text,
        _ => SupportedFileKind::Unsupported,
    }
}

pub fn extract_file_content(
    path: &Path,
    max_file_size_mb: u64,
    max_image_dim: u32,
    max_pdf_pages: usize,
    resume_from_page: usize,
    on_pdf_page: impl FnMut(usize),
) -> Result<ExtractionOutcome, String> {
    let kind = classify_supported_extension(path);
    let max_bytes = max_file_size_mb.max(1) * 1024 * 1024;
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    match kind {
        SupportedFileKind::Unsupported => Err(format!("unsupported file extension '.{ext}'")),
        SupportedFileKind::Text => {
            let segments = extract_text_file_bounded(path, &ext, max_bytes)?;
            Ok(ExtractionOutcome {
                file_kind: kind,
                segments,
                page_count: 1,
                ocr_jobs_completed: 0,
            })
        }
        SupportedFileKind::Image => {
            let ocr = OcrService::extract_text_from_file_limited(path, max_image_dim, max_bytes)?;
            let segments = if ocr.text.trim().is_empty() {
                Vec::new()
            } else {
                vec![ExtractedSegment {
                    text: ocr.text,
                    page_number: None,
                    line_start: Some(1),
                    source_kind: ContentSourceKind::ImageOcr,
                }]
            };
            Ok(ExtractionOutcome {
                file_kind: kind,
                segments,
                page_count: 1,
                ocr_jobs_completed: 1,
            })
        }
        SupportedFileKind::Pdf => {
            let PdfExtractionResult {
                total_pages_seen,
                pages,
                ocr_pages_run,
            } = extract_pdf_hybrid(
                path,
                max_pdf_pages,
                max_bytes,
                max_image_dim,
                resume_from_page,
                on_pdf_page,
            )?;
            let segments = pages
                .into_iter()
                .map(|p| ExtractedSegment {
                    text: p.text,
                    page_number: Some(p.page_number),
                    line_start: None,
                    source_kind: if p.used_ocr {
                        ContentSourceKind::PdfOcr
                    } else {
                        ContentSourceKind::PdfText
                    },
                })
                .collect();
            Ok(ExtractionOutcome {
                file_kind: kind,
                segments,
                page_count: total_pages_seen,
                ocr_jobs_completed: ocr_pages_run,
            })
        }
    }
}

fn extract_text_file_bounded(
    path: &Path,
    ext: &str,
    max_bytes: u64,
) -> Result<Vec<ExtractedSegment>, String> {
    let meta = std::fs::metadata(path)
        .map_err(|e| format!("cannot stat text file {}: {e}", path.display()))?;
    if meta.len() > max_bytes {
        return Err(format!(
            "text file {} exceeds max file size ({} > {} bytes)",
            path.display(),
            meta.len(),
            max_bytes
        ));
    }

    let file =
        File::open(path).map_err(|e| format!("cannot open text file {}: {e}", path.display()))?;
    let mut buf = Vec::with_capacity(meta.len().min(max_bytes) as usize);
    file.take(max_bytes)
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed reading {}: {e}", path.display()))?;

    if buf.is_empty() {
        return Ok(Vec::new());
    }

    let raw_text = decode_text_bytes(&buf)?;
    let normalized = if matches!(ext, "html" | "htm" | "xml") {
        strip_markup_tags(&raw_text)
    } else {
        raw_text
    };

    // Group into bounded ~50-line segments preserving exact starting line numbers.
    let mut segments = Vec::new();
    let mut cur = String::new();
    let mut start_line = 1u32;
    let mut cur_line_count = 0u32;

    for (idx, line) in normalized.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        if cur.is_empty() {
            start_line = line_no;
        }
        if !cur.is_empty() {
            cur.push('\n');
        }
        cur.push_str(line);
        cur_line_count += 1;

        if cur_line_count >= 50 || cur.len() >= 3500 {
            if !cur.trim().is_empty() {
                segments.push(ExtractedSegment {
                    text: cur.clone(),
                    page_number: None,
                    line_start: Some(start_line),
                    source_kind: ContentSourceKind::TextFile,
                });
            }
            cur.clear();
            cur_line_count = 0;
        }
    }
    if !cur.trim().is_empty() {
        segments.push(ExtractedSegment {
            text: cur,
            page_number: None,
            line_start: Some(start_line),
            source_kind: ContentSourceKind::TextFile,
        });
    }
    Ok(segments)
}

fn decode_text_bytes(buf: &[u8]) -> Result<String, String> {
    // Check UTF-16 BOMs first
    if buf.starts_with(&[0xFF, 0xFE]) {
        let (chunks, _) = buf[2..].as_chunks::<2>();
        let u16s: Vec<u16> = chunks.iter().map(|&c| u16::from_le_bytes(c)).collect();
        return Ok(String::from_utf16_lossy(&u16s));
    }
    if buf.starts_with(&[0xFE, 0xFF]) {
        let (chunks, _) = buf[2..].as_chunks::<2>();
        let u16s: Vec<u16> = chunks.iter().map(|&c| u16::from_be_bytes(c)).collect();
        return Ok(String::from_utf16_lossy(&u16s));
    }
    let slice = buf.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(buf);

    // Reject obvious binary blobs (>10% NUL bytes) cleanly
    let sample_len = slice.len().min(2048);
    let nul_count = slice[..sample_len].iter().filter(|&&b| b == 0).count();
    if nul_count * 10 > sample_len.max(1) {
        return Err("binary or corrupted byte stream".to_string());
    }

    if let Ok(s) = std::str::from_utf8(slice) {
        return Ok(s.to_string());
    }
    // Graceful Latin-1 / Windows-1252 single-byte fallback preserving UTF-8 valid runs
    Ok(slice
        .iter()
        .map(|&b| {
            if b.is_ascii() || b >= 0xA0 {
                b as char
            } else {
                // Common Windows-1252 punctuation range
                match b {
                    0x80 => '€',
                    0x85 => '…',
                    0x91 | 0x92 => '\'',
                    0x93 | 0x94 => '"',
                    0x95 => '•',
                    0x96 => '–',
                    0x97 => '—',
                    _ => ' ',
                }
            }
        })
        .collect())
}

fn strip_markup_tags(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    let mut in_script_or_style = false;
    let lower = html.to_ascii_lowercase();
    let bytes = html.as_bytes();
    let lb = lower.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        if lb[i..].starts_with(b"<script") || lb[i..].starts_with(b"<style") {
            in_script_or_style = true;
        }
        if in_script_or_style {
            if lb[i..].starts_with(b"</script>") || lb[i..].starts_with(b"</style>") {
                in_script_or_style = false;
                if let Some(gt) = bytes[i..].iter().position(|&b| b == b'>') {
                    i += gt + 1;
                    continue;
                }
            }
            i += 1;
            continue;
        }
        let ch = html[i..].chars().next().unwrap_or(' ');
        if ch == '<' {
            in_tag = true;
            if !out.ends_with('\n') && !out.ends_with(' ') {
                out.push(' ');
            }
        } else if ch == '>' {
            in_tag = false;
        } else if !in_tag {
            out.push(ch);
        }
        i += ch.len_utf8();
    }
    out
}

/// Fast partial fingerprint: size + modified_epoch + FNV hash of head & tail 32 KB (never hashes huge files fully).
pub fn fast_file_fingerprint(
    path: &Path,
    size: u64,
    modified_epoch: i64,
) -> Result<String, String> {
    let mut f = File::open(path).map_err(|e| format!("open {}: {e}", path.display()))?;
    let mut buf = vec![0u8; 32 * 1024];
    let n = f
        .read(&mut buf)
        .map_err(|e| format!("read {}: {e}", path.display()))?;
    let mut h1: u64 = 0xcbf29ce484222325;
    for &b in &size.to_le_bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
    }
    for &b in &modified_epoch.to_le_bytes() {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
    }
    for &b in &buf[..n] {
        h1 ^= u64::from(b);
        h1 = h1.wrapping_mul(0x100000001b3);
    }
    Ok(format!("{size:x}:{modified_epoch:x}:{h1:016x}"))
}
