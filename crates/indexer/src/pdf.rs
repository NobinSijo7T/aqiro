use aqiro_ocr::OcrService;
use flate2::read::ZlibDecoder;
use image::{ColorType, DynamicImage};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

const MAX_DECODED_PDF_STREAM_BYTES: u64 = 8 * 1024 * 1024;
const MAX_EMBEDDED_IMAGE_DIMENSION: u32 = 4096;
const MAX_PDF_PAGE_TEXT_BYTES: usize = 512 * 1024;
const MAX_PDF_DOCUMENT_TEXT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct PdfPageText {
    pub page_number: u32,
    pub text: String,
    pub used_ocr: bool,
}

#[derive(Debug, Clone)]
pub struct PdfExtractionResult {
    pub total_pages_seen: usize,
    pub pages: Vec<PdfPageText>,
    pub ocr_pages_run: usize,
}

#[derive(Clone)]
struct PdfObject<'a> {
    dict_bytes: &'a [u8],
    stream_bytes: Option<&'a [u8]>,
}

pub fn extract_pdf_hybrid(
    path: &Path,
    max_pages: usize,
    max_file_bytes: u64,
    max_image_dim: u32,
    resume_from_page: usize,
    mut on_page_progress: impl FnMut(usize),
) -> Result<PdfExtractionResult, String> {
    let meta =
        std::fs::metadata(path).map_err(|e| format!("cannot stat PDF {}: {e}", path.display()))?;
    if meta.len() > max_file_bytes {
        return Err(format!(
            "PDF {} exceeds size limit ({} > {} bytes)",
            path.display(),
            meta.len(),
            max_file_bytes
        ));
    }
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read PDF {}: {e}", path.display()))?;
    if !bytes.windows(5).take(1024).any(|w| w == b"%PDF-") {
        return Err(format!("invalid PDF header in {}", path.display()));
    }

    let objects = parse_indirect_objects(&bytes);
    let ordered_pages = collect_ordered_page_ids(&objects);
    let total_pages_seen = ordered_pages.len();
    let page_cap = max_pages.max(1);
    let mut pages_out = Vec::new();
    let mut ocr_pages_run = 0usize;
    let mut extracted_text_bytes = 0usize;

    // Build per-object ToUnicode maps lazily when needed
    let mut cmap_cache: HashMap<(u32, u16), HashMap<Vec<u8>, String>> = HashMap::new();

    for (idx, page_id) in ordered_pages.into_iter().take(page_cap).enumerate() {
        if extracted_text_bytes >= MAX_PDF_DOCUMENT_TEXT_BYTES {
            break;
        }
        let page_num = (idx + 1) as u32;
        if (idx + 1) <= resume_from_page {
            continue;
        }
        let Some(page_obj) = objects.get(&page_id) else {
            continue;
        };

        let mut page_text = extract_page_text_layer(page_obj, &objects, &mut cmap_cache);
        truncate_utf8(&mut page_text, MAX_PDF_PAGE_TEXT_BYTES);
        let readable_chars = page_text.chars().filter(|c| c.is_alphanumeric()).count();
        let mut used_ocr = false;

        // Mixed/scanned PDF page: run OCR only if selectable text is insufficient.
        if readable_chars < 20 {
            if let Some(ocr_text) = try_ocr_page_embedded_images(page_obj, &objects, max_image_dim)
            {
                if !ocr_text.trim().is_empty() {
                    page_text = ocr_text;
                    used_ocr = true;
                    ocr_pages_run += 1;
                }
            } else if let Some(ocr_text) = try_ocr_page_via_renderer(path, page_num, max_image_dim)
                && !ocr_text.trim().is_empty()
            {
                page_text = ocr_text;
                used_ocr = true;
                ocr_pages_run += 1;
            }
        }

        if !page_text.trim().is_empty() {
            let remaining = MAX_PDF_DOCUMENT_TEXT_BYTES.saturating_sub(extracted_text_bytes);
            truncate_utf8(&mut page_text, remaining);
            extracted_text_bytes = extracted_text_bytes.saturating_add(page_text.len());
            pages_out.push(PdfPageText {
                page_number: page_num,
                text: page_text,
                used_ocr,
            });
        }
        on_page_progress(idx + 1);
    }

    Ok(PdfExtractionResult {
        total_pages_seen,
        pages: pages_out,
        ocr_pages_run,
    })
}

fn parse_indirect_objects(bytes: &[u8]) -> HashMap<(u32, u16), PdfObject<'_>> {
    let mut map = HashMap::new();
    let mut i = 0usize;
    let len = bytes.len();

    while i < len {
        // Seek line start or token looking for `<num> <gen> obj`
        if bytes[i].is_ascii_digit()
            && let Some((obj_id, after_obj)) = try_parse_obj_header(bytes, i)
            && let Some(end_obj) = find_token(bytes, after_obj, b"endobj")
        {
            let body = &bytes[after_obj..end_obj];
            let (dict_bytes, stream_bytes) = split_dict_and_stream(body);
            map.insert(
                obj_id,
                PdfObject {
                    dict_bytes,
                    stream_bytes,
                },
            );
            i = end_obj + 6;
            continue;
        }
        i += 1;
    }
    map
}

fn try_parse_obj_header(bytes: &[u8], start: usize) -> Option<((u32, u16), usize)> {
    if start > 0 && !bytes[start - 1].is_ascii_whitespace() {
        return None;
    }
    let slice = &bytes[start..(start + 40).min(bytes.len())];
    let text = std::str::from_utf8(slice).ok()?;
    let mut parts = text.split_ascii_whitespace();
    let num: u32 = parts.next()?.parse().ok()?;
    let generation: u16 = parts.next()?.parse().ok()?;
    let kw = parts.next()?;
    if kw != "obj" {
        return None;
    }
    let obj_pos = text.find("obj")?;
    Some(((num, generation), start + obj_pos + 3))
}

fn find_token(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    haystack[from..]
        .windows(needle.len())
        .position(|w| w == needle)
        .map(|p| from + p)
}

fn split_dict_and_stream(body: &[u8]) -> (&[u8], Option<&[u8]>) {
    if let Some(st_pos) = find_token(body, 0, b"stream") {
        let mut s_start = st_pos + 6;
        if body.get(s_start) == Some(&b'\r') {
            s_start += 1;
        }
        if body.get(s_start) == Some(&b'\n') {
            s_start += 1;
        }
        if let Some(end_pos) = find_token(body, s_start, b"endstream") {
            let mut s_end = end_pos;
            while s_end > s_start && (body[s_end - 1] == b'\n' || body[s_end - 1] == b'\r') {
                s_end -= 1;
            }
            return (&body[..st_pos], Some(&body[s_start..s_end]));
        }
    }
    (body, None)
}

fn collect_ordered_page_ids(objects: &HashMap<(u32, u16), PdfObject<'_>>) -> Vec<(u32, u16)> {
    // Prefer /Catalog -> /Pages -> /Kids traversal; fallback to /Type /Page scan sorted by obj id.
    let mut root_pages = None;
    for obj in objects.values() {
        let d = String::from_utf8_lossy(obj.dict_bytes);
        if d.contains("/Catalog")
            && let Some(pages_ref) = find_ref_after_key(obj.dict_bytes, b"/Pages")
        {
            root_pages = Some(pages_ref);
            break;
        }
    }

    let mut ordered = Vec::new();
    let mut visited = std::collections::HashSet::new();
    if let Some(pages_id) = root_pages {
        walk_page_tree(pages_id, objects, &mut visited, &mut ordered);
    }
    if !ordered.is_empty() {
        return ordered;
    }

    let mut fallback: Vec<(u32, u16)> = objects
        .iter()
        .filter(|(_, obj)| is_leaf_page_dict(obj.dict_bytes))
        .map(|(&id, _)| id)
        .collect();
    fallback.sort();
    fallback
}

fn walk_page_tree(
    node_id: (u32, u16),
    objects: &HashMap<(u32, u16), PdfObject<'_>>,
    visited: &mut std::collections::HashSet<(u32, u16)>,
    out: &mut Vec<(u32, u16)>,
) {
    if !visited.insert(node_id) {
        return;
    }
    let Some(obj) = objects.get(&node_id) else {
        return;
    };
    if is_leaf_page_dict(obj.dict_bytes) {
        out.push(node_id);
        return;
    }
    for kid in find_refs_array_after_key(obj.dict_bytes, b"/Kids") {
        walk_page_tree(kid, objects, visited, out);
    }
}

fn is_leaf_page_dict(dict: &[u8]) -> bool {
    let s = String::from_utf8_lossy(dict);
    if !s.contains("/Page") {
        return false;
    }
    // Distinguish `/Type /Page` from `/Type /Pages`
    s.match_indices("/Page").any(|(idx, _)| {
        let next = s.as_bytes().get(idx + 5).copied().unwrap_or(b' ');
        next != b's'
    }) && !s.contains("/Kids")
}

fn find_ref_after_key(dict: &[u8], key: &[u8]) -> Option<(u32, u16)> {
    let pos = find_token(dict, 0, key)? + key.len();
    let tail = std::str::from_utf8(&dict[pos..(pos + 64).min(dict.len())]).ok()?;
    let mut parts = tail.split_ascii_whitespace();
    let n: u32 = parts.next()?.parse().ok()?;
    let g: u16 = parts.next()?.parse().ok()?;
    let r = parts.next()?;
    if r.starts_with('R') {
        Some((n, g))
    } else {
        None
    }
}

fn find_refs_array_after_key(dict: &[u8], key: &[u8]) -> Vec<(u32, u16)> {
    let Some(pos) = find_token(dict, 0, key) else {
        return Vec::new();
    };
    let rest = &dict[pos + key.len()..];
    if let Some(open) = rest.iter().position(|&b| b == b'[')
        && let Some(close) = rest[open..].iter().position(|&b| b == b']')
    {
        return parse_refs_from_slice(&rest[open + 1..open + close]);
    }
    if let Some(single) = find_ref_after_key(dict, key) {
        return vec![single];
    }
    Vec::new()
}

fn parse_refs_from_slice(slice: &[u8]) -> Vec<(u32, u16)> {
    let s = String::from_utf8_lossy(slice);
    let toks: Vec<&str> = s.split_ascii_whitespace().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 2 < toks.len() {
        if let (Ok(n), Ok(g)) = (toks[i].parse::<u32>(), toks[i + 1].parse::<u16>())
            && toks[i + 2].starts_with('R')
        {
            out.push((n, g));
            i += 3;
            continue;
        }
        i += 1;
    }
    out
}

fn decode_stream_bytes(obj: &PdfObject<'_>) -> Option<Vec<u8>> {
    let raw = obj.stream_bytes?;
    let dict = String::from_utf8_lossy(obj.dict_bytes);
    if dict.contains("/FlateDecode") {
        let decoder = ZlibDecoder::new(raw);
        let mut out = Vec::new();
        if decoder
            .take(MAX_DECODED_PDF_STREAM_BYTES + 1)
            .read_to_end(&mut out)
            .is_ok()
            && !out.is_empty()
            && out.len() as u64 <= MAX_DECODED_PDF_STREAM_BYTES
        {
            return Some(out);
        }
    }
    Some(raw.to_vec())
}

fn truncate_utf8(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

fn extract_page_text_layer(
    page_obj: &PdfObject<'_>,
    objects: &HashMap<(u32, u16), PdfObject<'_>>,
    cmap_cache: &mut HashMap<(u32, u16), HashMap<Vec<u8>, String>>,
) -> String {
    // Load any ToUnicode CMaps referenced in /Resources /Font (or inline)
    let mut combined_cmap: HashMap<Vec<u8>, String> = HashMap::new();
    for res_id in find_refs_in_dict(page_obj.dict_bytes) {
        if let Some(res_obj) = objects.get(&res_id) {
            let rd = String::from_utf8_lossy(res_obj.dict_bytes);
            if rd.contains("begincmap") || res_obj.stream_bytes.is_some() {
                if let Some(cmap) = load_cmap(res_id, res_obj, cmap_cache) {
                    combined_cmap.extend(cmap);
                }
            } else {
                for sub_id in find_refs_in_dict(res_obj.dict_bytes) {
                    if let Some(sub_obj) = objects.get(&sub_id)
                        && let Some(cmap) = load_cmap(sub_id, sub_obj, cmap_cache)
                    {
                        combined_cmap.extend(cmap);
                    }
                }
            }
        }
    }

    let content_refs = find_refs_array_after_key(page_obj.dict_bytes, b"/Contents");
    let mut combined = String::new();
    for cid in content_refs {
        if let Some(cobj) = objects.get(&cid)
            && let Some(stream) = decode_stream_bytes(cobj)
        {
            let chunk = extract_text_from_content_stream(&stream, &combined_cmap);
            if !chunk.is_empty() {
                if !combined.is_empty() {
                    combined.push('\n');
                }
                combined.push_str(&chunk);
            }
        }
    }
    combined
}

fn load_cmap(
    id: (u32, u16),
    obj: &PdfObject<'_>,
    cache: &mut HashMap<(u32, u16), HashMap<Vec<u8>, String>>,
) -> Option<HashMap<Vec<u8>, String>> {
    if let Some(existing) = cache.get(&id) {
        return Some(existing.clone());
    }
    let decoded = decode_stream_bytes(obj)?;
    if !decoded
        .windows(9)
        .any(|w| w == b"begincmap" || w == b"beginbfch")
    {
        return None;
    }
    let s = String::from_utf8_lossy(&decoded);
    let mut map = HashMap::new();

    // Parse beginbfchar ... endbfchar pairs: <src> <dst>
    let mut rest = s.as_ref();
    while let Some(pos) = rest.find("beginbfchar") {
        rest = &rest[pos + 11..];
        let end = rest.find("endbfchar").unwrap_or(rest.len());
        let block = &rest[..end];
        let hexes = collect_hex_tokens(block);
        for [src_hex, dst_hex] in hexes.as_chunks::<2>().0 {
            if let (Some(src), Some(dst)) = (decode_hex(src_hex), decode_utf16_hex(dst_hex)) {
                map.insert(src, dst);
            }
        }
    }

    // Parse beginbfrange ... endbfrange triples: <start> <end> <dst_start>
    let mut rest2 = s.as_ref();
    while let Some(pos) = rest2.find("beginbfrange") {
        rest2 = &rest2[pos + 12..];
        let end = rest2.find("endbfrange").unwrap_or(rest2.len());
        let block = &rest2[..end];
        let hexes = collect_hex_tokens(block);
        for [st_hex, en_hex, dst_hex] in hexes.as_chunks::<3>().0 {
            if let (Some(st), Some(en), Some(dst0)) = (
                decode_hex(st_hex),
                decode_hex(en_hex),
                decode_utf16_hex(dst_hex),
            ) && st.len() == en.len()
                && !st.is_empty()
                && st.len() <= 2
            {
                let start_num = bytes_to_u32(&st);
                let end_num = bytes_to_u32(&en).min(start_num + 512);
                if let Some(first_ch) = dst0.chars().next() {
                    let base_cp = first_ch as u32;
                    for offset in 0..=(end_num - start_num) {
                        if let Some(ch) = char::from_u32(base_cp + offset) {
                            let code = start_num + offset;
                            let key = if st.len() == 1 {
                                vec![code as u8]
                            } else {
                                vec![(code >> 8) as u8, code as u8]
                            };
                            map.insert(key, ch.to_string());
                        }
                    }
                }
            }
        }
    }

    cache.insert(id, map.clone());
    Some(map)
}

fn collect_hex_tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur: Option<String> = None;
    for ch in s.chars() {
        if ch == '<' {
            cur = Some(String::new());
        } else if ch == '>' {
            if let Some(c) = cur.take() {
                out.push(c);
            }
        } else if let Some(buf) = cur.as_mut() {
            buf.push(ch);
        }
    }
    out
}

fn bytes_to_u32(b: &[u8]) -> u32 {
    b.iter().fold(0u32, |acc, &x| (acc << 8) | u32::from(x))
}

fn decode_hex(hex: &str) -> Option<Vec<u8>> {
    let clean: String = hex.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if clean.is_empty() {
        return None;
    }
    let padded = if clean.len() % 2 == 1 {
        format!("{clean}0")
    } else {
        clean
    };
    let mut out = Vec::with_capacity(padded.len() / 2);
    for i in (0..padded.len()).step_by(2) {
        out.push(u8::from_str_radix(&padded[i..i + 2], 16).ok()?);
    }
    Some(out)
}

fn decode_utf16_hex(hex: &str) -> Option<String> {
    let bytes = decode_hex(hex)?;
    if bytes.len() == 1 {
        return Some((bytes[0] as char).to_string());
    }
    let (chunks, _) = bytes.as_chunks::<2>();
    let u16s: Vec<u16> = chunks.iter().map(|&c| u16::from_be_bytes(c)).collect();
    Some(String::from_utf16_lossy(&u16s))
}

fn extract_text_from_content_stream(stream: &[u8], cmap: &HashMap<Vec<u8>, String>) -> String {
    let mut out = String::new();
    let mut i = 0usize;
    let len = stream.len();
    let mut pending_str = String::new();
    let mut in_bt = false;

    while i < len {
        match stream[i] {
            b'%' => {
                while i < len && stream[i] != b'\n' && stream[i] != b'\r' {
                    i += 1;
                }
            }
            b'(' if in_bt => {
                let (decoded, next_i) = parse_pdf_literal_string(stream, i);
                pending_str.push_str(&decoded);
                i = next_i;
            }
            b'<' if in_bt && stream.get(i + 1) != Some(&b'<') => {
                let (decoded, next_i) = parse_pdf_hex_string(stream, i, cmap);
                pending_str.push_str(&decoded);
                i = next_i;
            }
            b'[' if in_bt => {
                let (arr_str, next_i) = parse_pdf_tj_array(stream, i, cmap);
                pending_str.push_str(&arr_str);
                i = next_i;
            }
            b'B' if stream.get(i..i + 2) == Some(b"BT")
                && is_pdf_delim(stream.get(i + 2).copied()) =>
            {
                in_bt = true;
                i += 2;
            }
            b'E' if stream.get(i..i + 2) == Some(b"ET")
                && is_pdf_delim(stream.get(i + 2).copied()) =>
            {
                flush_pending(&mut out, &mut pending_str, true);
                in_bt = false;
                i += 2;
            }
            b'T' if in_bt => {
                let next = stream.get(i + 1).copied().unwrap_or(0);
                if matches!(next, b'j' | b'J') {
                    flush_pending(&mut out, &mut pending_str, false);
                    i += 2;
                } else if matches!(next, b'd' | b'D' | b'*' | b'm') {
                    flush_pending(&mut out, &mut pending_str, true);
                    i += 2;
                } else {
                    i += 1;
                }
            }
            b'\'' | b'"' if in_bt => {
                flush_pending(&mut out, &mut pending_str, true);
                i += 1;
            }
            _ => i += 1,
        }
    }
    flush_pending(&mut out, &mut pending_str, false);
    out.trim().to_string()
}

fn is_pdf_delim(b: Option<u8>) -> bool {
    b.is_none_or(|c| {
        c.is_ascii_whitespace() || matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']')
    })
}

fn flush_pending(out: &mut String, pending: &mut String, newline: bool) {
    let trimmed = pending.trim();
    if !trimmed.is_empty() {
        if !out.is_empty() {
            out.push(if newline { '\n' } else { ' ' });
        }
        out.push_str(trimmed);
    }
    pending.clear();
}

fn parse_pdf_literal_string(stream: &[u8], start: usize) -> (String, usize) {
    let mut i = start + 1;
    let mut depth = 1usize;
    let mut raw = Vec::new();
    while i < stream.len() && depth > 0 {
        let b = stream[i];
        i += 1;
        match b {
            b'\\' if i < stream.len() => {
                let esc = stream[i];
                i += 1;
                match esc {
                    b'n' => raw.push(b'\n'),
                    b'r' => raw.push(b'\r'),
                    b't' => raw.push(b'\t'),
                    b'(' | b')' | b'\\' => raw.push(esc),
                    b'0'..=b'7' => {
                        let mut val = esc - b'0';
                        for _ in 0..2 {
                            if let Some(&d) = stream.get(i)
                                && (b'0'..=b'7').contains(&d)
                            {
                                val = val * 8 + (d - b'0');
                                i += 1;
                            } else {
                                break;
                            }
                        }
                        raw.push(val);
                    }
                    other => raw.push(other),
                }
            }
            b'(' => {
                depth += 1;
                raw.push(b'(');
            }
            b')' => {
                depth -= 1;
                if depth > 0 {
                    raw.push(b')');
                }
            }
            other => raw.push(other),
        }
    }
    if raw.starts_with(&[0xFE, 0xFF]) {
        let (chunks, _) = raw[2..].as_chunks::<2>();
        let u16s: Vec<u16> = chunks.iter().map(|&c| u16::from_be_bytes(c)).collect();
        return (String::from_utf16_lossy(&u16s), i);
    }
    (decode_pdf_single_byte(&raw), i)
}

fn parse_pdf_hex_string(
    stream: &[u8],
    start: usize,
    cmap: &HashMap<Vec<u8>, String>,
) -> (String, usize) {
    let mut i = start + 1;
    let mut hex = String::new();
    while i < stream.len() && stream[i] != b'>' {
        if (stream[i] as char).is_ascii_hexdigit() {
            hex.push(stream[i] as char);
        }
        i += 1;
    }
    if i < stream.len() {
        i += 1;
    }
    let Some(bytes) = decode_hex(&hex) else {
        return (String::new(), i);
    };
    if bytes.starts_with(&[0xFE, 0xFF]) {
        let (chunks, _) = bytes[2..].as_chunks::<2>();
        let u16s: Vec<u16> = chunks.iter().map(|&c| u16::from_be_bytes(c)).collect();
        return (String::from_utf16_lossy(&u16s), i);
    }
    if !cmap.is_empty() {
        let mut decoded = String::new();
        let mut idx = 0usize;
        while idx < bytes.len() {
            if idx + 1 < bytes.len()
                && let Some(s) = cmap.get(&bytes[idx..idx + 2])
            {
                decoded.push_str(s);
                idx += 2;
                continue;
            }
            if let Some(s) = cmap.get(&bytes[idx..idx + 1]) {
                decoded.push_str(s);
                idx += 1;
                continue;
            }
            decoded.push(bytes[idx] as char);
            idx += 1;
        }
        return (decoded, i);
    }
    (decode_pdf_single_byte(&bytes), i)
}

fn parse_pdf_tj_array(
    stream: &[u8],
    start: usize,
    cmap: &HashMap<Vec<u8>, String>,
) -> (String, usize) {
    let mut i = start + 1;
    let mut s = String::new();
    let mut num_buf = String::new();
    while i < stream.len() && stream[i] != b']' {
        match stream[i] {
            b'(' => {
                let (part, ni) = parse_pdf_literal_string(stream, i);
                s.push_str(&part);
                i = ni;
            }
            b'<' if stream.get(i + 1) != Some(&b'<') => {
                let (part, ni) = parse_pdf_hex_string(stream, i, cmap);
                s.push_str(&part);
                i = ni;
            }
            b'-' | b'0'..=b'9' | b'.' => {
                num_buf.clear();
                while i < stream.len()
                    && (stream[i].is_ascii_digit() || stream[i] == b'-' || stream[i] == b'.')
                {
                    num_buf.push(stream[i] as char);
                    i += 1;
                }
                if let Ok(kern) = num_buf.parse::<f32>()
                    && kern <= -180.0
                    && !s.ends_with(' ')
                {
                    s.push(' ');
                }
            }
            _ => i += 1,
        }
    }
    if i < stream.len() {
        i += 1;
    }
    (s, i)
}

fn decode_pdf_single_byte(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if (32..=126).contains(&b) || b == b'\n' || b == b'\t' {
                b as char
            } else if b >= 160 {
                char::from(b)
            } else {
                ' '
            }
        })
        .collect()
}

fn find_refs_in_dict(dict: &[u8]) -> Vec<(u32, u16)> {
    parse_refs_from_slice(dict)
}

fn try_ocr_page_embedded_images(
    page_obj: &PdfObject<'_>,
    objects: &HashMap<(u32, u16), PdfObject<'_>>,
    max_image_dim: u32,
) -> Option<String> {
    let mut xobj_candidates = Vec::new();
    for id in find_refs_in_dict(page_obj.dict_bytes) {
        if let Some(obj) = objects.get(&id) {
            if obj.stream_bytes.is_some()
                && String::from_utf8_lossy(obj.dict_bytes).contains("/Image")
            {
                xobj_candidates.push(id);
            }
            for sub in find_refs_in_dict(obj.dict_bytes) {
                if let Some(so) = objects.get(&sub)
                    && so.stream_bytes.is_some()
                    && String::from_utf8_lossy(so.dict_bytes).contains("/Image")
                {
                    xobj_candidates.push(sub);
                }
            }
        }
    }

    let mut page_texts = Vec::new();
    for img_id in xobj_candidates {
        let Some(img_obj) = objects.get(&img_id) else {
            continue;
        };
        let Some(raw) = img_obj.stream_bytes else {
            continue;
        };
        let dict = String::from_utf8_lossy(img_obj.dict_bytes);
        let dyn_img = if dict.contains("/DCTDecode") {
            image::load_from_memory_with_format(raw, image::ImageFormat::Jpeg).ok()
        } else if dict.contains("/FlateDecode") {
            let w = extract_dict_uint(&dict, "/Width").unwrap_or(0) as u32;
            let h = extract_dict_uint(&dict, "/Height").unwrap_or(0) as u32;
            if w > 0
                && h > 0
                && w <= MAX_EMBEDDED_IMAGE_DIMENSION
                && h <= MAX_EMBEDDED_IMAGE_DIMENSION
                && u64::from(w) * u64::from(h) <= 16_000_000
            {
                let rgb_len = w as usize * h as usize * 3;
                let gray_len = w as usize * h as usize;
                let decoder = ZlibDecoder::new(raw);
                let mut pixels = Vec::new();
                if decoder
                    .take(rgb_len.max(gray_len) as u64 + 1)
                    .read_to_end(&mut pixels)
                    .is_ok()
                {
                    if dict.contains("/DeviceRGB") && pixels.len() == rgb_len {
                        image::RgbImage::from_raw(w, h, pixels).map(DynamicImage::ImageRgb8)
                    } else if dict.contains("/DeviceGray") && pixels.len() == gray_len {
                        image::GrayImage::from_raw(w, h, pixels).map(DynamicImage::ImageLuma8)
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        if let Some(img) = dyn_img {
            let resized = if img.width() > max_image_dim || img.height() > max_image_dim {
                img.resize(
                    max_image_dim,
                    max_image_dim,
                    image::imageops::FilterType::Triangle,
                )
            } else {
                img
            };
            let _ = ColorType::Rgba8;
            let rgba = resized.to_rgba8();
            let (w, h) = rgba.dimensions();
            let buf = rgba.into_raw();
            let res = OcrService::extract_text_from_rgba(&buf, w, h);
            drop(buf);
            if let Ok(ocr) = res
                && !ocr.text.trim().is_empty()
            {
                page_texts.push(ocr.text);
            }
        }
    }

    if page_texts.is_empty() {
        None
    } else {
        Some(page_texts.join("\n"))
    }
}

fn extract_dict_uint(dict: &str, key: &str) -> Option<usize> {
    let pos = dict.find(key)? + key.len();
    dict[pos..]
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())?
        .parse()
        .ok()
}

fn find_binary_on_path(bin_name: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin_name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let exe = dir.join(format!("{bin_name}.exe"));
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

fn cached_pdf_renderer() -> Option<(&'static str, &'static PathBuf)> {
    static RENDERER: OnceLock<Option<(&'static str, PathBuf)>> = OnceLock::new();
    let found = RENDERER.get_or_init(|| {
        if let Some(p) = find_binary_on_path("pdftoppm") {
            Some(("pdftoppm", p))
        } else {
            find_binary_on_path("gs").map(|p| ("gs", p))
        }
    });
    found.as_ref().map(|(kind, path)| (*kind, path))
}

fn configure_hidden_stdio(cmd: &mut Command) {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
}

fn try_ocr_page_via_renderer(path: &Path, page_num: u32, max_image_dim: u32) -> Option<String> {
    let (kind, bin_path) = cached_pdf_renderer()?;
    let tmp_base =
        std::env::temp_dir().join(format!("aqiro-pdf-p{}-{}", page_num, std::process::id()));
    let png_path = tmp_base.with_extension("png");
    let _ = std::fs::remove_file(&png_path);

    let p_str = page_num.to_string();
    let mut cmd = Command::new(bin_path);
    configure_hidden_stdio(&mut cmd);
    match kind {
        "pdftoppm" => {
            cmd.args([
                "-png",
                "-r",
                "150",
                "-f",
                &p_str,
                "-l",
                &p_str,
                "-singlefile",
            ])
            .arg(path)
            .arg(&tmp_base);
        }
        _ => {
            cmd.args([
                "-q",
                "-dNOPAUSE",
                "-dBATCH",
                "-sDEVICE=png16m",
                "-r150",
                &format!("-dFirstPage={page_num}"),
                &format!("-dLastPage={page_num}"),
                &format!("-sOutputFile={}", png_path.display()),
            ])
            .arg(path);
        }
    }

    let rendered = cmd.status().is_ok_and(|s| s.success() && png_path.exists());

    if !rendered {
        let _ = std::fs::remove_file(&png_path);
        return None;
    }

    let ocr_text =
        OcrService::extract_text_from_file_limited(&png_path, max_image_dim, 32 * 1024 * 1024)
            .ok()
            .map(|o| o.text);
    let _ = std::fs::remove_file(&png_path);
    ocr_text
}

/// Utility used in unit tests to construct minimal valid uncompressed PDF files cleanly.
pub fn build_minimal_text_pdf_for_test(pages: &[&str]) -> Vec<u8> {
    let mut pdf = Vec::new();
    pdf.extend_from_slice(b"%PDF-1.4\n");
    let page_count = pages.len();
    let kids: Vec<String> = (0..page_count)
        .map(|i| format!("{} 0 R", 3 + i * 2))
        .collect();

    pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
    pdf.extend_from_slice(
        format!(
            "2 0 obj\n<< /Type /Pages /Kids [{}] /Count {} >>\nendobj\n",
            kids.join(" "),
            page_count
        )
        .as_bytes(),
    );

    for (i, text) in pages.iter().enumerate() {
        let p_obj = 3 + i * 2;
        let c_obj = 4 + i * 2;
        pdf.extend_from_slice(
            format!(
                "{p_obj} 0 obj\n<< /Type /Page /Parent 2 0 R /Contents {c_obj} 0 R >>\nendobj\n"
            )
            .as_bytes(),
        );
        let escaped = text
            .replace('\\', "\\\\")
            .replace('(', "\\(")
            .replace(')', "\\)");
        let stream = format!("BT /F1 12 Tf 72 720 Td ({escaped}) Tj ET");
        pdf.extend_from_slice(
            format!(
                "{c_obj} 0 obj\n<< /Length {} >>\nstream\n{stream}\nendstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
    }
    pdf.extend_from_slice(b"%%EOF\n");
    pdf
}
