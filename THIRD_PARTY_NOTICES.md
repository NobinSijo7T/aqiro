# Third-Party Notices and Model Licenses

AQIRO bundles and executes the following local AI models for **Intelli Search** and screenshot text extraction entirely on-device without network calls:

## 1. PaddleOCR PP-OCRv5 Mobile Models

- **Location**: `assets/models/ocr/pp-ocrv5/`
  - Detection model: `assets/models/ocr/pp-ocrv5/detection/PP-OCRv5_mobile_det_infer/` (`inference.json`, `inference.pdiparams`, `inference.yml`)
  - English recognition model: `assets/models/ocr/pp-ocrv5/recognition/en_PP-OCRv5_mobile_rec_infer/` (`inference.json`, `inference.pdiparams`, `inference.yml`)
- **Upstream Project**: PaddleOCR (PaddlePaddle)
- **License**: Apache License, Version 2.0 (`Apache-2.0`)
- **Inference Runtime**: Pure-Rust Paddle PIR & parameter reader (`crates/ocr`) executing detection and recognition locally with explicit resource limits and idle unloading.

## 2. All-MiniLM-L6-v2 (Quantized ONNX)

- **Location**: `assets/models/semantic/all-minilm-l6-v2/`
  - Quantized ONNX weights: `assets/models/semantic/all-minilm-l6-v2/onnx/model_quantized.onnx` (22,972,370 bytes)
  - Tokenizer & vocabulary: `tokenizer.json`, `tokenizer_config.json`, `vocab.txt`, `special_tokens_map.json`, `config.json`
- **Upstream Project**: `sentence-transformers/all-minilm-l6-v2` (384-dimensional embeddings, max sequence length 128)
- **License**: Apache License, Version 2.0 (`assets/models/semantic/all-minilm-l6-v2/LICENSE`)
- **Inference Runtime**: Pure-Rust WordPiece tokenizer + quantized ONNX INT8 executor (`crates/semantic`) running locally on CPU with idle unloading and bounded batching.

---

For full Apache-2.0 license terms, see `assets/models/semantic/all-minilm-l6-v2/LICENSE` or https://www.apache.org/licenses/LICENSE-2.0.
