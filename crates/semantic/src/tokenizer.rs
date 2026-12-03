use std::collections::HashMap;
use std::fs;
use std::path::Path;

pub const CLS_TOKEN_ID: i64 = 101;
pub const SEP_TOKEN_ID: i64 = 102;
pub const UNK_TOKEN_ID: i64 = 100;
pub const PAD_TOKEN_ID: i64 = 0;

#[derive(Debug, Clone)]
pub struct TokenizedSequence {
    pub input_ids: Vec<i64>,
    pub attention_mask: Vec<i64>,
    pub token_type_ids: Vec<i64>,
}

pub struct BertWordPieceTokenizer {
    vocab: HashMap<String, i64>,
    max_length: usize,
}

impl BertWordPieceTokenizer {
    pub fn load_vocab_txt(vocab_path: &Path, max_length: usize) -> Result<Self, String> {
        let raw = fs::read_to_string(vocab_path)
            .map_err(|e| format!("failed reading vocab {}: {e}", vocab_path.display()))?;
        Self::from_vocab_str(&raw, max_length)
            .map_err(|e| format!("{e} at {}", vocab_path.display()))
    }

    pub fn from_vocab_str(raw: &str, max_length: usize) -> Result<Self, String> {
        let mut vocab = HashMap::with_capacity(32_000);
        for (idx, line) in raw.lines().enumerate() {
            let token = line.trim_end_matches(&['\r', '\n'][..]);
            if !token.is_empty() {
                vocab.insert(token.to_string(), idx as i64);
            }
        }
        if vocab.len() < 100 {
            return Err("invalid BERT vocab".to_string());
        }
        Ok(Self {
            vocab,
            max_length: max_length.clamp(16, 512),
        })
    }

    pub fn max_length(&self) -> usize {
        self.max_length
    }

    pub fn tokenize_content_ids(&self, text: &str) -> Vec<i64> {
        let words = basic_tokenize(text);
        let mut ids = Vec::with_capacity(words.len() * 2);
        for word in words {
            if word.chars().count() > 100 {
                ids.push(UNK_TOKEN_ID);
                continue;
            }
            let mut sub_tokens = Vec::new();
            let char_indices: Vec<(usize, char)> = word.char_indices().collect();
            let mut start_ci = 0usize;
            let mut is_bad = false;
            let mut buf = String::new();

            while start_ci < char_indices.len() {
                let start_byte = char_indices[start_ci].0;
                let mut end_ci = char_indices.len();
                let mut matched = None;
                while end_ci > start_ci {
                    let end_byte = if end_ci == char_indices.len() {
                        word.len()
                    } else {
                        char_indices[end_ci].0
                    };
                    buf.clear();
                    if start_ci > 0 {
                        buf.push_str("##");
                    }
                    buf.push_str(&word[start_byte..end_byte]);
                    if let Some(&id) = self.vocab.get(buf.as_str()) {
                        matched = Some((id, end_ci));
                        break;
                    }
                    end_ci -= 1;
                }
                if let Some((id, next_ci)) = matched {
                    sub_tokens.push(id);
                    start_ci = next_ci;
                } else {
                    is_bad = true;
                    break;
                }
            }
            if is_bad {
                ids.push(UNK_TOKEN_ID);
            } else {
                ids.extend_from_slice(&sub_tokens);
            }
        }
        ids
    }

    pub fn encode(&self, text: &str) -> TokenizedSequence {
        let content_cap = self.max_length.saturating_sub(2);
        let mut content = self.tokenize_content_ids(text);
        if content.len() > content_cap {
            content.truncate(content_cap);
        }

        let seq_len = content.len() + 2;
        let mut input_ids = Vec::with_capacity(seq_len);
        input_ids.push(CLS_TOKEN_ID);
        input_ids.extend_from_slice(&content);
        input_ids.push(SEP_TOKEN_ID);

        TokenizedSequence {
            input_ids,
            attention_mask: vec![1; seq_len],
            token_type_ids: vec![0; seq_len],
        }
    }

    pub fn encode_token_slice(&self, content_tokens: &[i64]) -> TokenizedSequence {
        let cap = self.max_length.saturating_sub(2);
        let slice = if content_tokens.len() > cap {
            &content_tokens[..cap]
        } else {
            content_tokens
        };
        let seq_len = slice.len() + 2;
        let mut input_ids = Vec::with_capacity(seq_len);
        input_ids.push(CLS_TOKEN_ID);
        input_ids.extend_from_slice(slice);
        input_ids.push(SEP_TOKEN_ID);

        TokenizedSequence {
            input_ids,
            attention_mask: vec![1; seq_len],
            token_type_ids: vec![0; seq_len],
        }
    }
}

fn basic_tokenize(text: &str) -> Vec<String> {
    // 1. Clean control chars + pad CJK + split whitespace/punctuation + lowercase
    let mut spaced = String::with_capacity(text.len() + 16);
    for ch in text.chars() {
        let cp = ch as u32;
        if cp == 0 || cp == 0xFFFD || is_control(ch) {
            if is_whitespace(ch) {
                spaced.push(' ');
            }
            continue;
        }
        if is_whitespace(ch) {
            spaced.push(' ');
        } else if is_chinese_char(cp) || is_punctuation(ch) {
            spaced.push(' ');
            for lc in ch.to_lowercase() {
                spaced.push(lc);
            }
            spaced.push(' ');
        } else {
            for lc in ch.to_lowercase() {
                spaced.push(lc);
            }
        }
    }
    spaced.split_whitespace().map(str::to_string).collect()
}

fn is_whitespace(ch: char) -> bool {
    ch == ' ' || ch == '\t' || ch == '\n' || ch == '\r' || ch.is_whitespace()
}

fn is_control(ch: char) -> bool {
    if ch == '\t' || ch == '\n' || ch == '\r' {
        return false;
    }
    ch.is_control()
}

fn is_punctuation(ch: char) -> bool {
    let cp = ch as u32;
    (33..=47).contains(&cp)
        || (58..=64).contains(&cp)
        || (91..=96).contains(&cp)
        || (123..=126).contains(&cp)
        || (!ch.is_alphanumeric() && !is_whitespace(ch))
}

fn is_chinese_char(cp: u32) -> bool {
    (0x4E00..=0x9FFF).contains(&cp)
        || (0x3400..=0x4DBF).contains(&cp)
        || (0x20000..=0x2A6DF).contains(&cp)
        || (0x2A700..=0x2B73F).contains(&cp)
        || (0x2B740..=0x2B81F).contains(&cp)
        || (0x2B820..=0x2CEAF).contains(&cp)
        || (0xF900..=0xFAFF).contains(&cp)
        || (0x2F800..=0x2FA1F).contains(&cp)
}
