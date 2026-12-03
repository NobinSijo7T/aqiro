use crate::tokenizer::BertWordPieceTokenizer;

#[derive(Debug, Clone)]
pub struct TextSegmentInput {
    pub text: String,
    pub page_number: Option<u32>,
    pub line_start: Option<u32>,
    pub source_kind: String,
}

#[derive(Debug, Clone)]
pub struct DocumentChunk {
    pub chunk_index: usize,
    pub text: String,
    pub token_ids: Vec<i64>,
    pub page_number: Option<u32>,
    pub line_start: Option<u32>,
    pub source_kind: String,
}

/// Divides extracted document segments into paragraph- and sentence-aware chunks bounded strictly
/// within `target_tokens` (<= 124 WordPiece tokens for all-MiniLM-L6-v2's 128-token context
/// including [CLS]/[SEP]) with configurable token overlap so nothing is silently truncated.
pub fn chunk_segments(
    segments: &[TextSegmentInput],
    tokenizer: &BertWordPieceTokenizer,
    target_tokens: usize,
    overlap_tokens: usize,
    max_chunks_per_doc: usize,
) -> Vec<DocumentChunk> {
    let max_content = tokenizer.max_length().saturating_sub(2);
    let target = target_tokens.clamp(40, max_content);
    let overlap = overlap_tokens.min(target / 2);

    let mut chunks = Vec::new();
    let mut chunk_idx = 0usize;

    for seg in segments {
        if chunks.len() >= max_chunks_per_doc {
            break;
        }
        let normalized = normalize_whitespace(&seg.text);
        if normalized.is_empty() {
            continue;
        }

        // Split cleanly into paragraphs, tracking approximate line numbers if provided.
        let mut approx_line = seg.line_start.unwrap_or(1);
        for para in split_paragraphs(&normalized) {
            if chunks.len() >= max_chunks_per_doc {
                break;
            }
            let para_lines = para.lines().count().max(1) as u32;
            let units = split_sentences_or_clauses(&para);
            let mut cur_texts: Vec<String> = Vec::new();
            let mut cur_tokens: Vec<i64> = Vec::new();
            let mut cur_line = seg.line_start.map(|_| approx_line);

            for unit in units {
                if chunks.len() >= max_chunks_per_doc {
                    break;
                }
                let unit_ids = tokenizer.tokenize_content_ids(&unit);
                if unit_ids.is_empty() {
                    continue;
                }

                // If a single long unit exceeds target, emit clean overlapping token windows.
                if unit_ids.len() > target {
                    if !cur_tokens.is_empty() {
                        chunks.push(DocumentChunk {
                            chunk_index: chunk_idx,
                            text: cur_texts.join(" "),
                            token_ids: cur_tokens,
                            page_number: seg.page_number,
                            line_start: cur_line,
                            source_kind: seg.source_kind.clone(),
                        });
                        chunk_idx += 1;
                        cur_texts = Vec::new();
                        cur_tokens = Vec::new();
                    }

                    let step = target.saturating_sub(overlap).max(16);
                    let words: Vec<&str> = unit.split_whitespace().collect();
                    let mut wi = 0usize;
                    while wi < words.len() && chunks.len() < max_chunks_per_doc {
                        let mut win_words = Vec::new();
                        let mut win_tokens = Vec::new();
                        let mut wj = wi;
                        while wj < words.len() {
                            let wid = tokenizer.tokenize_content_ids(words[wj]);
                            if !win_tokens.is_empty() && win_tokens.len() + wid.len() > target {
                                break;
                            }
                            win_words.push(words[wj]);
                            win_tokens.extend_from_slice(&wid);
                            if win_tokens.len() >= target {
                                wj += 1;
                                break;
                            }
                            wj += 1;
                        }
                        if win_tokens.is_empty() {
                            break;
                        }
                        chunks.push(DocumentChunk {
                            chunk_index: chunk_idx,
                            text: win_words.join(" "),
                            token_ids: win_tokens,
                            page_number: seg.page_number,
                            line_start: cur_line,
                            source_kind: seg.source_kind.clone(),
                        });
                        chunk_idx += 1;
                        if wj >= words.len() {
                            break;
                        }
                        let advance = ((wj - wi) * step / target.max(1)).max(4);
                        wi += advance.min(wj - wi).max(1);
                    }
                    continue;
                }

                if !cur_tokens.is_empty() && cur_tokens.len() + unit_ids.len() > target {
                    let emitted_text = cur_texts.join(" ");
                    let emitted_tokens = cur_tokens;
                    chunks.push(DocumentChunk {
                        chunk_index: chunk_idx,
                        text: emitted_text,
                        token_ids: emitted_tokens.clone(),
                        page_number: seg.page_number,
                        line_start: cur_line,
                        source_kind: seg.source_kind.clone(),
                    });
                    chunk_idx += 1;

                    // Carry tail sentence(s) matching overlap budget cleanly.
                    let mut carry_texts = Vec::new();
                    let mut carry_tokens = Vec::new();
                    if overlap > 0 {
                        let mut total_carry = 0usize;
                        for prev_u in cur_texts.into_iter().rev() {
                            let pids = tokenizer.tokenize_content_ids(&prev_u);
                            if total_carry + pids.len() > overlap {
                                break;
                            }
                            total_carry += pids.len();
                            carry_texts.push(prev_u);
                        }
                        carry_texts.reverse();
                        for ct in &carry_texts {
                            carry_tokens.extend(tokenizer.tokenize_content_ids(ct));
                        }
                    }
                    cur_texts = carry_texts;
                    cur_tokens = carry_tokens;
                    cur_line = seg.line_start.map(|_| approx_line);
                }

                cur_texts.push(unit);
                cur_tokens.extend_from_slice(&unit_ids);
            }

            if !cur_tokens.is_empty() && chunks.len() < max_chunks_per_doc {
                chunks.push(DocumentChunk {
                    chunk_index: chunk_idx,
                    text: cur_texts.join(" "),
                    token_ids: cur_tokens,
                    page_number: seg.page_number,
                    line_start: cur_line,
                    source_kind: seg.source_kind.clone(),
                });
                chunk_idx += 1;
            }
            approx_line = approx_line.saturating_add(para_lines);
        }
    }

    chunks
}

fn normalize_whitespace(raw: &str) -> String {
    raw.replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim()
        .to_string()
}

fn split_paragraphs(text: &str) -> Vec<String> {
    let mut paras = Vec::new();
    let mut cur = String::new();
    for line in text.lines() {
        if line.trim().is_empty() {
            if !cur.trim().is_empty() {
                paras.push(cur.trim().to_string());
                cur.clear();
            }
        } else {
            if !cur.is_empty() {
                cur.push('\n');
            }
            cur.push_str(line.trim());
        }
    }
    if !cur.trim().is_empty() {
        paras.push(cur.trim().to_string());
    }
    paras
}

fn split_sentences_or_clauses(para: &str) -> Vec<String> {
    let mut units = Vec::new();
    let mut cur = String::new();
    let chars: Vec<char> = para.chars().collect();
    for (idx, &ch) in chars.iter().enumerate() {
        cur.push(ch);
        let next_ws = chars.get(idx + 1).is_none_or(|c| c.is_whitespace());
        if (ch == '.' || ch == '!' || ch == '?' || ch == '\n') && next_ws && cur.trim().len() >= 12
        {
            units.push(cur.split_whitespace().collect::<Vec<_>>().join(" "));
            cur.clear();
        }
    }
    let tail = cur.split_whitespace().collect::<Vec<_>>().join(" ");
    if !tail.is_empty() {
        units.push(tail);
    }
    units
}
