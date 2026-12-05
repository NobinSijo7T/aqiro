pub mod chunker;
pub mod onnx_bert;
pub mod tokenizer;

pub use chunker::{DocumentChunk, TextSegmentInput, chunk_segments};
pub use onnx_bert::{BertOnnxModel, SemanticError};
pub use tokenizer::{BertWordPieceTokenizer, TokenizedSequence};

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

pub const SEMANTIC_EMBEDDING_DIM: usize = 384;
pub const SEMANTIC_MODEL_VERSION: &str = "all-minilm-l6-v2-q8-v1";

const EMBEDDED_VOCAB: &[u8] =
    include_bytes!("../../../assets/models/semantic/all-minilm-l6-v2/vocab.txt");
const EMBEDDED_ONNX_Q8: &[u8] =
    include_bytes!("../../../assets/models/semantic/all-minilm-l6-v2/onnx/model_quantized.onnx");
const EMBEDDED_CONFIG_JSON: &[u8] =
    include_bytes!("../../../assets/models/semantic/all-minilm-l6-v2/config.json");
const EMBEDDED_TOKENIZER_CONFIG: &[u8] =
    include_bytes!("../../../assets/models/semantic/all-minilm-l6-v2/tokenizer_config.json");
const EMBEDDED_SPECIAL_TOKENS: &[u8] =
    include_bytes!("../../../assets/models/semantic/all-minilm-l6-v2/special_tokens_map.json");

struct LoadedSemanticState {
    model: Option<LoadedEngine>,
    last_used: Instant,
    query_cache: HashMap<String, Vec<f32>>,
    query_cache_order: VecDeque<String>,
    last_error: Option<String>,
}

struct LoadedEngine {
    tokenizer: BertWordPieceTokenizer,
    bert: BertOnnxModel,
}

static SEMANTIC_STATE: OnceLock<Mutex<LoadedSemanticState>> = OnceLock::new();

fn state_mutex() -> &'static Mutex<LoadedSemanticState> {
    SEMANTIC_STATE.get_or_init(|| {
        Mutex::new(LoadedSemanticState {
            model: None,
            last_used: Instant::now(),
            query_cache: HashMap::new(),
            query_cache_order: VecDeque::new(),
            last_error: None,
        })
    })
}

pub struct SemanticService;

impl SemanticService {
    pub fn locate_model_dir() -> Option<PathBuf> {
        let mut candidates = Vec::new();
        if let Ok(env_dir) = std::env::var("AQIRO_SEMANTIC_DIR") {
            candidates.push(PathBuf::from(env_dir));
        }
        if let Ok(exe) = std::env::current_exe()
            && let Some(dir) = exe.parent()
        {
            candidates.push(dir.join("assets/models/semantic/all-minilm-l6-v2"));
            candidates.push(dir.join("models/semantic/all-minilm-l6-v2"));
            candidates.push(dir.join("../assets/models/semantic/all-minilm-l6-v2"));
            candidates.push(dir.join("../share/aqiro/assets/models/semantic/all-minilm-l6-v2"));
        }
        candidates.push(PathBuf::from("assets/models/semantic/all-minilm-l6-v2"));
        candidates.push(PathBuf::from(
            "/usr/share/aqiro/assets/models/semantic/all-minilm-l6-v2",
        ));
        candidates.push(fallback_cache_dir());
        candidates.push(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../assets/models/semantic/all-minilm-l6-v2"),
        );
        candidates.into_iter().find(|p| is_valid_semantic_dir(p))
    }

    pub fn is_available() -> bool {
        true
    }

    fn locate_or_materialize_model_dir() -> Result<PathBuf, String> {
        if let Some(dir) = Self::locate_model_dir() {
            return Ok(dir);
        }
        materialize_embedded_semantic_model()
    }

    pub fn is_loaded() -> bool {
        state_mutex()
            .lock()
            .map(|g| g.model.is_some())
            .unwrap_or(false)
    }

    pub fn preload() -> Result<(), String> {
        let mut guard = state_mutex()
            .lock()
            .map_err(|_| "semantic mutex poisoned".to_string())?;
        ensure_loaded_locked(&mut guard)?;
        guard.last_used = Instant::now();
        Ok(())
    }

    pub fn unload_if_idle(max_idle: Duration) -> bool {
        if let Ok(mut guard) = state_mutex().lock()
            && guard.model.is_some()
            && guard.last_used.elapsed() >= max_idle
        {
            guard.model = None;
            return true;
        }
        false
    }

    pub fn unload_now() {
        if let Ok(mut guard) = state_mutex().lock() {
            guard.model = None;
        }
    }

    pub fn load_tokenizer_only() -> Result<BertWordPieceTokenizer, String> {
        if let Some(dir) = Self::locate_model_dir() {
            return BertWordPieceTokenizer::load_vocab_txt(&dir.join("vocab.txt"), 128);
        }
        let raw = std::str::from_utf8(EMBEDDED_VOCAB)
            .map_err(|e| format!("invalid embedded vocab utf-8: {e}"))?;
        BertWordPieceTokenizer::from_vocab_str(raw, 128)
    }

    pub fn embed_query(query: &str) -> Result<Vec<f32>, String> {
        let key = query.trim().to_ascii_lowercase();
        if key.is_empty() {
            return Err("empty query".to_string());
        }
        let mut guard = state_mutex()
            .lock()
            .map_err(|_| "semantic mutex poisoned".to_string())?;
        if let Some(cached) = guard.query_cache.get(&key) {
            return Ok(cached.clone());
        }
        ensure_loaded_locked(&mut guard)?;
        let engine = guard.model.as_ref().expect("just loaded");
        let tok = engine.tokenizer.encode(query);
        let vec = engine
            .bert
            .embed_single(&tok.input_ids, &tok.attention_mask, &tok.token_type_ids)
            .map_err(|e| e.to_string())?;
        guard.last_used = Instant::now();

        if guard.query_cache.len() >= 64
            && let Some(old_k) = guard.query_cache_order.pop_front()
        {
            guard.query_cache.remove(&old_k);
        }
        guard.query_cache.insert(key.clone(), vec.clone());
        guard.query_cache_order.push_back(key);
        Ok(vec)
    }

    pub fn embed_chunk_tokens(content_tokens: &[i64]) -> Result<Vec<f32>, String> {
        let mut guard = state_mutex()
            .lock()
            .map_err(|_| "semantic mutex poisoned".to_string())?;
        ensure_loaded_locked(&mut guard)?;
        let engine = guard.model.as_ref().expect("just loaded");
        let tok = engine.tokenizer.encode_token_slice(content_tokens);
        let vec = engine
            .bert
            .embed_single(&tok.input_ids, &tok.attention_mask, &tok.token_type_ids)
            .map_err(|e| e.to_string())?;
        guard.last_used = Instant::now();
        Ok(vec)
    }

    pub fn embed_text(text: &str) -> Result<Vec<f32>, String> {
        let mut guard = state_mutex()
            .lock()
            .map_err(|_| "semantic mutex poisoned".to_string())?;
        ensure_loaded_locked(&mut guard)?;
        let engine = guard.model.as_ref().expect("just loaded");
        let tok = engine.tokenizer.encode(text);
        let vec = engine
            .bert
            .embed_single(&tok.input_ids, &tok.attention_mask, &tok.token_type_ids)
            .map_err(|e| e.to_string())?;
        guard.last_used = Instant::now();
        Ok(vec)
    }

    pub fn last_error() -> Option<String> {
        state_mutex().lock().ok().and_then(|g| g.last_error.clone())
    }
}

fn ensure_loaded_locked(guard: &mut LoadedSemanticState) -> Result<(), String> {
    if guard.model.is_some() {
        return Ok(());
    }
    let dir = SemanticService::locate_or_materialize_model_dir().inspect_err(|err| {
        guard.last_error = Some(err.clone());
    })?;
    let tokenizer = BertWordPieceTokenizer::load_vocab_txt(&dir.join("vocab.txt"), 128)
        .inspect_err(|e| {
            guard.last_error = Some(e.clone());
        })?;
    let bert = BertOnnxModel::load(&dir.join("onnx/model_quantized.onnx")).map_err(|e| {
        let msg = e.to_string();
        guard.last_error = Some(msg.clone());
        msg
    })?;
    guard.last_error = None;
    guard.last_used = Instant::now();
    guard.model = Some(LoadedEngine { tokenizer, bert });
    Ok(())
}

fn is_valid_semantic_dir(dir: &Path) -> bool {
    dir.join("vocab.txt").is_file() && dir.join("onnx/model_quantized.onnx").is_file()
}

fn fallback_cache_dir() -> PathBuf {
    #[cfg(target_os = "windows")]
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("AQIRO/models/semantic/all-minilm-l6-v2");
    }
    #[cfg(not(target_os = "windows"))]
    if let Some(base) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(base).join("aqiro/models/semantic/all-minilm-l6-v2");
    } else if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join(".local/share/aqiro/models/semantic/all-minilm-l6-v2");
    }
    std::env::temp_dir().join("aqiro-models/semantic/all-minilm-l6-v2")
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

fn materialize_embedded_semantic_model() -> Result<PathBuf, String> {
    let root = fallback_cache_dir();
    write_file_atomic(&root.join("vocab.txt"), EMBEDDED_VOCAB)?;
    write_file_atomic(&root.join("onnx/model_quantized.onnx"), EMBEDDED_ONNX_Q8)?;
    write_file_atomic(&root.join("config.json"), EMBEDDED_CONFIG_JSON)?;
    write_file_atomic(
        &root.join("tokenizer_config.json"),
        EMBEDDED_TOKENIZER_CONFIG,
    )?;
    write_file_atomic(
        &root.join("special_tokens_map.json"),
        EMBEDDED_SPECIAL_TOKENS,
    )?;
    Ok(root)
}

pub fn cosine_similarity(a: &[f32], b: &[f32]) -> f32 {
    if a.len() != b.len() || a.is_empty() {
        return 0.0;
    }
    a.iter().zip(b.iter()).map(|(&x, &y)| x * y).sum()
}

/// Compact IEEE-754 half-precision f16 encoder/decoder (2 bytes per dim -> 768 bytes per 384-d vec).
pub fn encode_f16_le(vec: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(vec.len() * 2);
    for &v in vec {
        out.extend_from_slice(&f32_to_f16_bits(v).to_le_bytes());
    }
    out
}

pub fn decode_f16_le_dot(query_norm: &[f32], blob: &[u8]) -> f32 {
    if blob.len() != query_norm.len() * 2 {
        return 0.0;
    }
    let (chunks, _) = blob.as_chunks::<2>();
    let mut acc = 0.0f32;
    for (&q, &c) in query_norm.iter().zip(chunks.iter()) {
        acc += q * f16_bits_to_f32(u16::from_le_bytes(c));
    }
    acc
}

fn f32_to_f16_bits(val: f32) -> u16 {
    let bits = val.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xff) as i32;
    let frac = bits & 0x007f_ffff;
    if exp == 255 {
        return sign | 0x7c00 | if frac != 0 { 0x0200 } else { 0 };
    }
    let new_exp = exp - 127 + 15;
    if new_exp >= 31 {
        return sign | 0x7c00;
    }
    if new_exp <= 0 {
        if new_exp < -10 {
            return sign;
        }
        let mant = (frac | 0x0080_0000) >> (1 - new_exp + 13);
        return sign | (mant as u16);
    }
    sign | ((new_exp as u16) << 10) | ((frac >> 13) as u16)
}

fn f16_bits_to_f32(h: u16) -> f32 {
    let sign = u32::from(h & 0x8000) << 16;
    let exp = u32::from((h >> 10) & 0x1f);
    let frac = u32::from(h & 0x03ff);
    let bits = if exp == 0 {
        if frac == 0 {
            sign
        } else {
            let mut m = frac;
            let mut e = 127 - 14;
            while (m & 0x0400) == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03ff;
            sign | ((e as u32) << 23) | (m << 13)
        }
    } else if exp == 31 {
        sign | 0x7f80_0000 | (frac << 13)
    } else {
        sign | ((exp + 112) << 23) | (frac << 13)
    };
    f32::from_bits(bits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semantic_embeddings_retrieve_paraphrased_queries_and_f16_roundtrips() {
        let t0 = Instant::now();
        let v_rust_doc = SemanticService::embed_text(
            "Rust supports ownership and borrowing to manage memory without a garbage collector.",
        )
        .expect("embed rust sentence");
        let load_and_first_ms = t0.elapsed().as_millis();
        assert_eq!(v_rust_doc.len(), SEMANTIC_EMBEDDING_DIM);

        let t1 = Instant::now();
        let v_rust_q =
            SemanticService::embed_query("how Rust manages memory without garbage collection")
                .expect("embed rust query");
        let query_ms = t1.elapsed().as_millis();

        let v_embed_doc =
            SemanticService::embed_text("All-MiniLM-L6-v2 Sentence Transformer").expect("embed 2");
        let v_embed_q =
            SemanticService::embed_query("Which embedding model was I using?").expect("q2");

        let v_hazard_doc =
            SemanticService::embed_text("Workplace Hazard Identification").expect("embed 3");
        let v_hazard_q = SemanticService::embed_query("risk identification methods").expect("q3");

        let v_cooking =
            SemanticService::embed_text("Boil salted water and cook pasta for ten minutes.")
                .expect("embed unrelated");

        let sim_rust = cosine_similarity(&v_rust_doc, &v_rust_q);
        let sim_model = cosine_similarity(&v_embed_doc, &v_embed_q);
        let sim_model_unrel = cosine_similarity(&v_cooking, &v_embed_q);
        let sim_hazard = cosine_similarity(&v_hazard_doc, &v_hazard_q);
        let sim_hazard_unrel = cosine_similarity(&v_cooking, &v_hazard_q);
        let sim_unrelated = cosine_similarity(&v_cooking, &v_rust_q);

        eprintln!(
            "MiniLM load+1st={}ms, warm_query={}ms, sim_rust={:.3} (unrel={:.3}), sim_model={:.3} (unrel={:.3}), sim_hazard={:.3} (unrel={:.3})",
            load_and_first_ms,
            query_ms,
            sim_rust,
            sim_unrelated,
            sim_model,
            sim_model_unrel,
            sim_hazard,
            sim_hazard_unrel
        );

        assert!(
            sim_rust > sim_unrelated + 0.25,
            "paraphrased Rust query ({sim_rust:.3}) should beat unrelated ({sim_unrelated:.3})"
        );
        assert!(
            sim_model > sim_model_unrel + 0.15,
            "embedding model query ({sim_model:.3}) should beat unrelated ({sim_model_unrel:.3})"
        );
        assert!(
            sim_hazard > sim_hazard_unrel + 0.20,
            "hazard query ({sim_hazard:.3}) should beat unrelated ({sim_hazard_unrel:.3})"
        );

        let f16_blob = encode_f16_le(&v_rust_doc);
        assert_eq!(f16_blob.len(), SEMANTIC_EMBEDDING_DIM * 2);
        let dot_f16 = decode_f16_le_dot(&v_rust_q, &f16_blob);
        assert!((dot_f16 - sim_rust).abs() < 0.005);

        let tok = SemanticService::load_tokenizer_only().expect("tokenizer");
        let chunks = chunk_segments(
            &[TextSegmentInput {
                text: "First paragraph about ownership.\n\nSecond paragraph about hazard identification and risk assessment in workplaces.".to_string(),
                page_number: Some(3),
                line_start: Some(10),
                source_kind: "pdf_text".to_string(),
            }],
            &tok,
            110,
            20,
            100,
        );
        assert!(!chunks.is_empty());
        assert_eq!(chunks[0].page_number, Some(3));
        assert!(chunks.iter().all(|c| c.token_ids.len() <= 110));
    }
}
