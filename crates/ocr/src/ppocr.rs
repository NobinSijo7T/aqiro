use crate::pir::{PirError, PirModel, Tensor};
use image::{GenericImageView, RgbImage, imageops::FilterType};
use std::collections::VecDeque;
use std::fs;
use std::path::Path;
use std::time::Instant;

#[derive(Debug, Clone)]
pub struct OcrBox {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub score: f32,
}

#[derive(Debug, Clone)]
pub struct OcrLine {
    pub text: String,
    pub confidence: f32,
    pub bbox: OcrBox,
}

#[derive(Debug, Clone)]
pub struct OcrOutput {
    pub text: String,
    pub lines: Vec<OcrLine>,
    pub elapsed_ms: u64,
}

pub struct PpOcrEngine {
    det: PirModel,
    rec: PirModel,
    char_dict: Vec<String>,
}

impl PpOcrEngine {
    pub fn load(ocr_root: &Path) -> Result<Self, PirError> {
        let det_dir = ocr_root.join("pp-ocrv5/detection/PP-OCRv5_mobile_det_infer");
        let rec_dir = ocr_root.join("pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer");

        let det = PirModel::load(&det_dir)?;
        let rec = PirModel::load(&rec_dir)?;
        let char_dict = parse_rec_char_dict(&rec_dir.join("inference.yml"))?;

        Ok(Self {
            det,
            rec,
            char_dict,
        })
    }

    pub fn recognize_rgba(
        &self,
        rgba: &[u8],
        width: u32,
        height: u32,
    ) -> Result<OcrOutput, PirError> {
        let t0 = Instant::now();
        let Some(pixel_count) = (width as usize).checked_mul(height as usize) else {
            return Err(PirError::Runtime(format!(
                "invalid RGBA buffer for {width}x{height}"
            )));
        };
        let Some(rgba_len) = pixel_count.checked_mul(4) else {
            return Err(PirError::Runtime(format!(
                "invalid RGBA buffer for {width}x{height}"
            )));
        };
        let Some(rgb_len) = pixel_count.checked_mul(3) else {
            return Err(PirError::Runtime(format!(
                "invalid RGBA buffer for {width}x{height}"
            )));
        };
        if rgba.len() != rgba_len {
            return Err(PirError::Runtime(format!(
                "invalid RGBA buffer for {width}x{height}"
            )));
        }
        let mut rgb_data = Vec::with_capacity(rgb_len);
        for &[r, g, b, _] in rgba.as_chunks::<4>().0 {
            rgb_data.extend_from_slice(&[r, g, b]);
        }
        let rgb = RgbImage::from_raw(width, height, rgb_data).ok_or_else(|| {
            PirError::Runtime(format!("invalid RGBA buffer for {width}x{height}"))
        })?;
        self.recognize_rgb(&rgb, t0)
    }

    pub fn recognize_image_path(&self, path: &Path) -> Result<OcrOutput, PirError> {
        let t0 = Instant::now();
        let img = image::open(path).map_err(|e| PirError::Runtime(e.to_string()))?;
        let rgb = img.to_rgb8();
        self.recognize_rgb(&rgb, t0)
    }

    fn recognize_rgb(&self, rgb: &RgbImage, t0: Instant) -> Result<OcrOutput, PirError> {
        let (orig_w, orig_h) = rgb.dimensions();
        if orig_w == 0 || orig_h == 0 {
            return Ok(OcrOutput {
                text: String::new(),
                lines: Vec::new(),
                elapsed_ms: 0,
            });
        }

        let boxes = self.detect_boxes(rgb)?;
        if boxes.is_empty() {
            return Ok(OcrOutput {
                text: String::new(),
                lines: Vec::new(),
                elapsed_ms: t0.elapsed().as_millis() as u64,
            });
        }

        // Recognize each detected text line in parallel across available cores
        let recognized = self.recognize_crops_parallel(rgb, &boxes)?;
        let grouped_text = format_reading_order_text(&recognized);

        Ok(OcrOutput {
            text: grouped_text,
            lines: recognized,
            elapsed_ms: t0.elapsed().as_millis() as u64,
        })
    }

    fn detect_boxes(&self, rgb: &RgbImage) -> Result<Vec<OcrBox>, PirError> {
        let (orig_w, orig_h) = rgb.dimensions();
        let limit_side = 960.0f32;
        let max_side = orig_w.max(orig_h) as f32;
        let ratio = if max_side > limit_side {
            limit_side / max_side
        } else {
            1.0
        };

        let target_w = (((orig_w as f32 * ratio) / 32.0).round().max(1.0) as u32) * 32;
        let target_h = (((orig_h as f32 * ratio) / 32.0).round().max(1.0) as u32) * 32;

        let resized = if target_w == orig_w && target_h == orig_h {
            rgb.clone()
        } else {
            image::imageops::resize(rgb, target_w, target_h, FilterType::Triangle)
        };

        let hw = (target_w * target_h) as usize;
        let mut tensor_data = vec![0.0f32; 3 * hw];
        let raw = resized.as_raw();
        // PP-OCRv5 det uses BGR + ImageNet mean/std normalization
        for i in 0..hw {
            let r = raw[i * 3] as f32 / 255.0;
            let g = raw[i * 3 + 1] as f32 / 255.0;
            let b = raw[i * 3 + 2] as f32 / 255.0;
            tensor_data[i] = (b - 0.485) / 0.229;
            tensor_data[hw + i] = (g - 0.456) / 0.224;
            tensor_data[2 * hw + i] = (r - 0.406) / 0.225;
        }

        let input = Tensor::from_f32(
            vec![1, 3, target_h as usize, target_w as usize],
            tensor_data,
        );
        let prob_tensor = self.det.forward(input)?;
        let prob_map = prob_tensor.as_f32()?;
        let (map_h, map_w) = if prob_tensor.dims.len() == 4 {
            (prob_tensor.dims[2], prob_tensor.dims[3])
        } else {
            (target_h as usize, target_w as usize)
        };

        Ok(db_postprocess(
            prob_map, map_w, map_h, orig_w, orig_h, 0.30, 0.50, 1.5,
        ))
    }

    fn recognize_crops_parallel(
        &self,
        rgb: &RgbImage,
        boxes: &[OcrBox],
    ) -> Result<Vec<OcrLine>, PirError> {
        let mut indexed_results: Vec<Option<OcrLine>> = vec![None; boxes.len()];
        let threads = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(2)
            .min(2)
            .min(boxes.len().max(1));

        if threads <= 1 || boxes.len() <= 2 {
            for (idx, b) in boxes.iter().enumerate() {
                indexed_results[idx] = self.recognize_single_box(rgb, b)?;
            }
        } else {
            let err_slot = std::sync::Mutex::new(None::<PirError>);
            let chunk_size = boxes.len().div_ceil(threads);
            std::thread::scope(|s| {
                for (chunk_idx, out_chunk) in indexed_results.chunks_mut(chunk_size).enumerate() {
                    let start = chunk_idx * chunk_size;
                    let slice = &boxes[start..(start + out_chunk.len())];
                    let err_ref = &err_slot;
                    s.spawn(move || {
                        for (local_i, b) in slice.iter().enumerate() {
                            match self.recognize_single_box(rgb, b) {
                                Ok(res) => out_chunk[local_i] = res,
                                Err(e) => {
                                    if let Ok(mut g) = err_ref.lock()
                                        && g.is_none()
                                    {
                                        *g = Some(e);
                                    }
                                    return;
                                }
                            }
                        }
                    });
                }
            });
            if let Some(err) = err_slot.into_inner().ok().flatten() {
                return Err(err);
            }
        }

        Ok(indexed_results.into_iter().flatten().collect())
    }

    fn recognize_single_box(
        &self,
        rgb: &RgbImage,
        bbox: &OcrBox,
    ) -> Result<Option<OcrLine>, PirError> {
        if bbox.width < 2 || bbox.height < 2 {
            return Ok(None);
        }
        let crop = rgb.view(bbox.x, bbox.y, bbox.width, bbox.height).to_image();
        let img_h = 48u32;
        let scaled_w = ((img_h as f32 * (bbox.width as f32 / bbox.height as f32)).ceil() as u32)
            .clamp(16, 1280);
        // Align width up to multiple of 8 for SVTR downsampling cleanly.
        let rec_w = scaled_w.div_ceil(8) * 8;
        let resized = image::imageops::resize(&crop, rec_w, img_h, FilterType::Triangle);

        let hw = (rec_w * img_h) as usize;
        let mut data = vec![0.0f32; 3 * hw];
        let raw = resized.as_raw();
        for i in 0..hw {
            let r = raw[i * 3] as f32 / 127.5 - 1.0;
            let g = raw[i * 3 + 1] as f32 / 127.5 - 1.0;
            let b = raw[i * 3 + 2] as f32 / 127.5 - 1.0;
            data[i] = b;
            data[hw + i] = g;
            data[2 * hw + i] = r;
        }

        let input = Tensor::from_f32(vec![1, 3, img_h as usize, rec_w as usize], data);
        let probs = self.rec.forward_single_thread(input)?;
        let (text, conf) = decode_ctc(&probs, &self.char_dict)?;
        let trimmed = text.trim().to_string();
        if trimmed.is_empty() {
            return Ok(None);
        }
        Ok(Some(OcrLine {
            text: trimmed,
            confidence: conf,
            bbox: bbox.clone(),
        }))
    }
}

fn parse_rec_char_dict(yml_path: &Path) -> Result<Vec<String>, PirError> {
    let raw = fs::read_to_string(yml_path).map_err(|source| PirError::Io {
        path: yml_path.display().to_string(),
        source,
    })?;

    let mut dict = Vec::with_capacity(440);
    let mut in_dict = false;
    for line in raw.lines() {
        if line.trim() == "character_dict:" {
            in_dict = true;
            continue;
        }
        if in_dict {
            if let Some(rest) = line.strip_prefix("  - ") {
                let item = if rest.len() >= 2 && rest.starts_with('\'') && rest.ends_with('\'') {
                    rest[1..rest.len() - 1].replace("''", "'")
                } else {
                    rest.to_string()
                };
                dict.push(item);
            } else if !line.trim().is_empty() {
                break;
            }
        }
    }
    if dict.is_empty() {
        return Err(PirError::Params(
            "failed to parse character_dict from inference.yml".into(),
        ));
    }
    Ok(dict)
}

fn decode_ctc(probs: &Tensor, char_dict: &[String]) -> Result<(String, f32), PirError> {
    let data = probs.as_f32()?;
    let (steps, classes) = match probs.dims.as_slice() {
        [_n, t, c] => (*t, *c),
        [t, c] => (*t, *c),
        other => {
            return Err(PirError::Runtime(format!(
                "unexpected rec output shape {other:?}"
            )));
        }
    };

    let mut out = String::new();
    let mut prev_idx = 0usize;
    let mut conf_sum = 0.0f32;
    let mut conf_count = 0usize;

    for t in 0..steps {
        let row = &data[t * classes..(t + 1) * classes];
        let mut best_idx = 0usize;
        let mut best_prob = f32::NEG_INFINITY;
        for (c, &p) in row.iter().enumerate() {
            if p > best_prob {
                best_prob = p;
                best_idx = c;
            }
        }
        if best_idx != 0 && best_idx != prev_idx {
            if let Some(ch) = char_dict.get(best_idx - 1) {
                out.push_str(ch);
            } else if best_idx == char_dict.len() + 1 {
                out.push(' ');
            }
            conf_sum += best_prob;
            conf_count += 1;
        }
        prev_idx = best_idx;
    }

    let mean_conf = if conf_count > 0 {
        conf_sum / conf_count as f32
    } else {
        0.0
    };
    Ok((out, mean_conf))
}

#[allow(clippy::too_many_arguments)]
fn db_postprocess(
    prob_map: &[f32],
    map_w: usize,
    map_h: usize,
    orig_w: u32,
    orig_h: u32,
    thresh: f32,
    box_thresh: f32,
    unclip_ratio: f32,
) -> Vec<OcrBox> {
    let total = map_w * map_h;
    if prob_map.len() < total || map_w == 0 || map_h == 0 {
        return Vec::new();
    }

    let mut visited = vec![false; total];
    let mut queue = VecDeque::new();
    let mut boxes = Vec::new();
    let scale_x = orig_w as f32 / map_w as f32;
    let scale_y = orig_h as f32 / map_h as f32;

    for start in 0..total {
        if visited[start] || prob_map[start] < thresh {
            continue;
        }
        visited[start] = true;
        queue.push_back(start);

        let mut min_x = start % map_w;
        let mut max_x = min_x;
        let mut min_y = start / map_w;
        let mut max_y = min_y;
        let mut count = 0usize;
        let mut prob_sum = 0.0f32;

        while let Some(idx) = queue.pop_front() {
            let x = idx % map_w;
            let y = idx / map_w;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            count += 1;
            prob_sum += prob_map[idx];

            for dy in -1isize..=1 {
                let ny = y as isize + dy;
                if ny < 0 || ny >= map_h as isize {
                    continue;
                }
                for dx in -1isize..=1 {
                    if dx == 0 && dy == 0 {
                        continue;
                    }
                    let nx = x as isize + dx;
                    if nx < 0 || nx >= map_w as isize {
                        continue;
                    }
                    let nidx = ny as usize * map_w + nx as usize;
                    if !visited[nidx] && prob_map[nidx] >= thresh {
                        visited[nidx] = true;
                        queue.push_back(nidx);
                    }
                }
            }
        }

        let bw = (max_x - min_x + 1) as f32;
        let bh = (max_y - min_y + 1) as f32;
        if bw < 3.0 || bh < 2.0 || count < 6 {
            continue;
        }
        let mean_prob = prob_sum / count as f32;
        if mean_prob < box_thresh {
            continue;
        }

        // Clipper-equivalent box expansion: d = area * unclip_ratio / perimeter
        let perimeter = 2.0 * (bw + bh);
        let d = ((bw * bh) * unclip_ratio / perimeter).max(1.5);
        let pad_x = d * 1.15;
        let pad_y = d * 1.05;

        let x0 = (((min_x as f32 - pad_x).max(0.0)) * scale_x).floor() as u32;
        let y0 = (((min_y as f32 - pad_y).max(0.0)) * scale_y).floor() as u32;
        let x1 = ((((max_x + 1) as f32 + pad_x) * scale_x).ceil() as u32).min(orig_w);
        let y1 = ((((max_y + 1) as f32 + pad_y) * scale_y).ceil() as u32).min(orig_h);

        let w = x1.saturating_sub(x0);
        let h = y1.saturating_sub(y0);
        if w >= 4 && h >= 4 {
            boxes.push(OcrBox {
                x: x0,
                y: y0,
                width: w,
                height: h,
                score: mean_prob,
            });
        }
    }

    // Sort top-to-bottom, left-to-right cleanly
    boxes.sort_by(|a, b| {
        let ay = a.y + a.height / 2;
        let by = b.y + b.height / 2;
        let tol = (a.height.min(b.height) / 2).max(6);
        if ay.abs_diff(by) <= tol {
            a.x.cmp(&b.x)
        } else {
            a.y.cmp(&b.y)
        }
    });
    boxes
}

fn format_reading_order_text(lines: &[OcrLine]) -> String {
    if lines.is_empty() {
        return String::new();
    }
    let mut rows: Vec<Vec<&OcrLine>> = Vec::new();
    for line in lines {
        let cy = line.bbox.y as f32 + line.bbox.height as f32 * 0.5;
        if let Some(last_row) = rows.last_mut() {
            let ref_line = last_row[0];
            let ref_cy = ref_line.bbox.y as f32 + ref_line.bbox.height as f32 * 0.5;
            let tol = (ref_line.bbox.height.min(line.bbox.height) as f32 * 0.6).max(8.0);
            if (cy - ref_cy).abs() <= tol {
                last_row.push(line);
                continue;
            }
        }
        rows.push(vec![line]);
    }

    let mut out = Vec::with_capacity(rows.len());
    for mut row in rows {
        row.sort_by_key(|l| l.bbox.x);
        let joined = row
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        out.push(joined);
    }
    out.join("\n")
}
