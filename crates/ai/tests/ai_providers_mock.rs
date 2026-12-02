use aqiro_ai::{
    AiError, AiOrchestrator, AiProvider, AiRequest, AiStreamEvent, CancellationToken, ChatMessage,
    ChatRole, GroqProvider, OllamaProvider, SerpApiClient, is_chat_completion_model,
    validate_ollama_url,
};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

async fn spawn_mock_http_server<F, Fut>(handler: F) -> String
where
    F: Fn(String) -> Fut + Send + Sync + 'static,
    Fut: std::future::Future<Output = (u16, &'static str, String)> + Send + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind loopback mock server");
    let addr = listener.local_addr().expect("local addr");
    let handler = Arc::new(handler);

    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let h = handler.clone();
            tokio::spawn(async move {
                let mut buf = vec![0_u8; 16384];
                let n = socket.read(&mut buf).await.unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]).to_string();
                let (status, content_type, body) = h(req).await;
                let reason = match status {
                    200 => "OK",
                    401 => "Unauthorized",
                    404 => "Not Found",
                    429 => "Too Many Requests",
                    _ => "Error",
                };
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
            });
        }
    });

    format!("http://{addr}")
}

#[test]
fn groq_model_filter_excludes_non_chat_models() {
    assert!(is_chat_completion_model(
        "llama-3.3-70b-versatile",
        Some(true)
    ));
    assert!(is_chat_completion_model("openai/gpt-oss-120b", None));
    assert!(!is_chat_completion_model("whisper-large-v3", Some(true)));
    assert!(!is_chat_completion_model("playai-tts", Some(true)));
    assert!(!is_chat_completion_model(
        "meta-llama/llama-guard-4-12b",
        Some(true)
    ));
    assert!(!is_chat_completion_model(
        "llama-3.1-8b-instant",
        Some(false)
    ));
}

#[tokio::test]
async fn groq_discovers_models_streams_chat_and_handles_errors() {
    let base = spawn_mock_http_server(|req| async move {
        if req.starts_with("GET /models ") {
            if !req
                .to_ascii_lowercase()
                .contains("authorization: bearer gsk_valid")
            {
                return (
                    401,
                    "application/json",
                    r#"{"error":{"message":"Invalid API Key"}}"#.to_string(),
                );
            }
            return (
                200,
                "application/json",
                r#"{
                    "object":"list",
                    "data":[
                        {"id":"llama-3.3-70b-versatile","owned_by":"Meta","active":true,"context_window":131072},
                        {"id":"whisper-large-v3","owned_by":"OpenAI","active":true,"context_window":448},
                        {"id":"playai-tts","owned_by":"PlayAI","active":true},
                        {"id":"openai/gpt-oss-20b","owned_by":"OpenAI","active":true,"context_window":131072}
                    ]
                }"#
                .to_string(),
            );
        }
        if req.starts_with("POST /chat/completions ") {
            if req.contains("\"rate_limit_model\"") {
                return (
                    429,
                    "application/json",
                    r#"{"error":{"message":"Rate limit reached"}}"#.to_string(),
                );
            }
            let sse = concat!(
                "data: {\"choices\":[{\"delta\":{\"content\":\"Hello \"}}]}\n\n",
                "data: {\"choices\":[{\"delta\":{\"content\":\"AQIRO!\"}}]}\n\n",
                "data: [DONE]\n\n"
            )
            .to_string();
            return (200, "text/event-stream", sse);
        }
        (404, "application/json", "{}".to_string())
    })
    .await;

    let client = reqwest::Client::new();
    let cancel = CancellationToken::new();

    // Missing key
    let missing = GroqProvider::with_client(client.clone(), None, Some(base.clone()));
    assert!(matches!(
        missing.list_models(&cancel).await,
        Err(AiError::MissingProviderKey(_))
    ));

    // Invalid key never leaks secret
    let invalid = GroqProvider::with_client(
        client.clone(),
        Some("gsk_secret_invalid_xyz".to_string()),
        Some(base.clone()),
    );
    let err = invalid.test_connection(&cancel).await.expect_err("401");
    assert!(matches!(err, AiError::InvalidApiKey(_)));
    assert!(!err.to_string().contains("gsk_secret_invalid_xyz"));

    // Valid key model discovery filters out whisper/tts
    let valid = GroqProvider::with_client(
        client.clone(),
        Some("gsk_valid".to_string()),
        Some(base.clone()),
    );
    let models = valid.list_models(&cancel).await.expect("list models");
    let ids: Vec<&str> = models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, vec!["llama-3.3-70b-versatile", "openai/gpt-oss-20b"]);

    // Streaming chat
    let (tx, mut rx) = mpsc::unbounded_channel();
    valid
        .generate_chat(
            AiRequest {
                model: "llama-3.3-70b-versatile".to_string(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: "Hi".to_string(),
                }],
                stream: true,
                max_tokens: 256,
                timeout_secs: 15,
                web_search: false,
            },
            tx,
            cancel.clone(),
        )
        .await;

    let mut combined = String::new();
    let mut completed = None;
    while let Some(ev) = rx.recv().await {
        match ev {
            AiStreamEvent::Delta(d) => combined.push_str(&d),
            AiStreamEvent::Completed { full_text } => {
                completed = Some(full_text);
                break;
            }
            AiStreamEvent::Error(e) => panic!("unexpected error: {e}"),
            _ => {}
        }
    }
    assert_eq!(combined, "Hello AQIRO!");
    assert_eq!(completed.as_deref(), Some("Hello AQIRO!"));
}

#[tokio::test]
async fn serpapi_grounding_citations_and_no_ungrounded_fallback() {
    let ai_calls = Arc::new(AtomicUsize::new(0));
    let ai_calls_srv = ai_calls.clone();

    let base = spawn_mock_http_server(move |req| {
        let ai_calls_inner = ai_calls_srv.clone();
        async move {
            if req.starts_with("GET /account.json") {
                return (
                    200,
                    "application/json",
                    r#"{"plan_name":"Free","total_searches_left":99}"#.to_string(),
                );
            }
            if req.starts_with("GET /search.json") {
                if req.contains("q=quota_fail") {
                    return (
                        200,
                        "application/json",
                        r#"{"error":"Your account has run out of searches."}"#.to_string(),
                    );
                }
                return (
                    200,
                    "application/json",
                    r#"{
                        "organic_results":[
                            {
                                "title":"egui — Rust GUI",
                                "link":"https://www.egui.rs/",
                                "snippet":"Immediate mode GUI library in pure Rust."
                            },
                            {
                                "title":"Bad scheme",
                                "link":"javascript:alert(1)",
                                "snippet":"Ignored unsafe link"
                            },
                            {
                                "title":"Iced GUI",
                                "link":"https://iced.rs/",
                                "snippet":"Cross-platform Elm-inspired GUI library for Rust."
                            }
                        ]
                    }"#
                    .to_string(),
                );
            }
            if req.starts_with("POST /chat/completions") {
                ai_calls_inner.fetch_add(1, Ordering::SeqCst);
                let has_source = req.contains("https://www.egui.rs/");
                let content = if has_source {
                    "egui and Iced are popular Rust GUI frameworks [1][2]."
                } else {
                    "Missing grounding"
                };
                let body =
                    format!("{{\"choices\":[{{\"message\":{{\"content\":\"{content}\"}}}}]}}");
                return (200, "application/json", body);
            }
            (404, "application/json", "{}".to_string())
        }
    })
    .await;

    let client = reqwest::Client::new();
    let cancel = CancellationToken::new();
    let groq: Arc<dyn AiProvider> = Arc::new(GroqProvider::with_client(
        client.clone(),
        Some("gsk_test".to_string()),
        Some(base.clone()),
    ));

    // 1. Web search enabled with NO SerpAPI client -> must fail loudly and NEVER call AI
    let (tx, mut rx) = mpsc::unbounded_channel();
    AiOrchestrator::run_chat(
        groq.clone(),
        None,
        AiRequest {
            model: "llama-3.3-70b-versatile".to_string(),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "Latest Rust GUI".to_string(),
            }],
            stream: false,
            max_tokens: 256,
            timeout_secs: 15,
            web_search: true,
        },
        5,
        4000,
        tx,
        cancel.clone(),
    )
    .await;
    let mut saw_missing_key = false;
    while let Some(ev) = rx.recv().await {
        if let AiStreamEvent::Error(AiError::MissingSerpApiKey) = ev {
            saw_missing_key = true;
            break;
        }
    }
    assert!(saw_missing_key);
    assert_eq!(ai_calls.load(Ordering::SeqCst), 0);

    // 2. SerpAPI quota error -> must fail loudly and NEVER fall back to ungrounded AI
    let serp = SerpApiClient::with_urls(
        client.clone(),
        Some("serp_secret_123".to_string()),
        Some(format!("{base}/search.json")),
        Some(format!("{base}/account.json")),
    );
    assert!(
        serp.test_connection(&cancel)
            .await
            .expect("acct")
            .contains("99 searches left")
    );

    let (tx2, mut rx2) = mpsc::unbounded_channel();
    AiOrchestrator::run_chat(
        groq.clone(),
        Some(serp.clone()),
        AiRequest {
            model: "llama-3.3-70b-versatile".to_string(),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "quota_fail".to_string(),
            }],
            stream: false,
            max_tokens: 256,
            timeout_secs: 15,
            web_search: true,
        },
        5,
        4000,
        tx2,
        cancel.clone(),
    )
    .await;
    let mut saw_quota_err = false;
    while let Some(ev) = rx2.recv().await {
        if let AiStreamEvent::Error(AiError::QuotaExhausted(_)) = ev {
            saw_quota_err = true;
            break;
        }
    }
    assert!(saw_quota_err);
    assert_eq!(ai_calls.load(Ordering::SeqCst), 0);

    // 3. Valid SerpAPI search emits sanitized citations and grounded AI output
    let (tx3, mut rx3) = mpsc::unbounded_channel();
    AiOrchestrator::run_chat(
        groq,
        Some(serp),
        AiRequest {
            model: "llama-3.3-70b-versatile".to_string(),
            messages: vec![ChatMessage {
                role: ChatRole::User,
                content: "Rust GUI frameworks".to_string(),
            }],
            stream: false,
            max_tokens: 256,
            timeout_secs: 15,
            web_search: true,
        },
        5,
        4000,
        tx3,
        cancel,
    )
    .await;

    let mut citations = Vec::new();
    let mut final_text = String::new();
    while let Some(ev) = rx3.recv().await {
        match ev {
            AiStreamEvent::Citations(c) => citations = c,
            AiStreamEvent::Completed { full_text } => {
                final_text = full_text;
                break;
            }
            AiStreamEvent::Error(e) => panic!("unexpected error: {e}"),
            _ => {}
        }
    }
    assert_eq!(citations.len(), 2);
    assert_eq!(citations[0].url, "https://www.egui.rs/");
    assert_eq!(citations[1].url, "https://iced.rs/");
    assert!(final_text.contains("[1][2]"));
    assert_eq!(ai_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn ollama_discovers_models_streams_and_supports_grounding() {
    assert!(validate_ollama_url("ftp://localhost:11434").is_err());
    assert_eq!(
        validate_ollama_url("http://localhost:11434/").expect("valid"),
        "http://localhost:11434"
    );

    let base = spawn_mock_http_server(|req| async move {
        if req.starts_with("GET /api/tags ") {
            return (
                200,
                "application/json",
                r#"{"models":[{"name":"llama3.2:latest","details":{"parameter_size":"3.2B","quantization_level":"Q4_K_M"}}]}"#.to_string(),
            );
        }
        if req.starts_with("POST /api/chat ") {
            if req.contains("\"missing_model\"") {
                return (
                    404,
                    "application/json",
                    r#"{"error":"model 'missing_model' not found"}"#.to_string(),
                );
            }
            let ndjson = concat!(
                "{\"message\":{\"content\":\"Ownership \"},\"done\":false}\n",
                "{\"message\":{\"content\":\"rules!\"},\"done\":false}\n",
                "{\"message\":{\"content\":\"\"},\"done\":true}\n"
            )
            .to_string();
            return (200, "application/x-ndjson", ndjson);
        }
        (404, "application/json", "{}".to_string())
    })
    .await;

    let client = reqwest::Client::new();
    let cancel = CancellationToken::new();
    let ollama = OllamaProvider::with_client(client, &base).expect("ollama");

    let models = ollama.list_models(&cancel).await.expect("tags");
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].id, "llama3.2:latest");
    assert!(models[0].display_name.contains("3.2B"));

    // Streaming NDJSON
    let (tx, mut rx) = mpsc::unbounded_channel();
    ollama
        .generate_chat(
            AiRequest {
                model: "llama3.2:latest".to_string(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: "Explain Rust ownership".to_string(),
                }],
                stream: true,
                max_tokens: 256,
                timeout_secs: 15,
                web_search: false,
            },
            tx,
            cancel.clone(),
        )
        .await;
    let mut out = String::new();
    while let Some(ev) = rx.recv().await {
        match ev {
            AiStreamEvent::Delta(d) => out.push_str(&d),
            AiStreamEvent::Completed { .. } => break,
            AiStreamEvent::Error(e) => panic!("unexpected error: {e}"),
            _ => {}
        }
    }
    assert_eq!(out, "Ownership rules!");

    // Missing model 404
    let (tx2, mut rx2) = mpsc::unbounded_channel();
    ollama
        .generate_chat(
            AiRequest {
                model: "missing_model".to_string(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: "hi".to_string(),
                }],
                stream: true,
                max_tokens: 256,
                timeout_secs: 15,
                web_search: false,
            },
            tx2,
            cancel,
        )
        .await;
    let mut saw_not_found = false;
    while let Some(ev) = rx2.recv().await {
        if let AiStreamEvent::Error(AiError::ModelNotFound { .. }) = ev {
            saw_not_found = true;
            break;
        }
    }
    assert!(saw_not_found);

    // Pre-cancelled token emits Cancelled immediately
    let pre_cancelled = CancellationToken::new();
    pre_cancelled.cancel();
    let (tx3, mut rx3) = mpsc::unbounded_channel();
    ollama
        .generate_chat(
            AiRequest {
                model: "llama3.2:latest".to_string(),
                messages: vec![ChatMessage {
                    role: ChatRole::User,
                    content: "hi".to_string(),
                }],
                stream: true,
                max_tokens: 256,
                timeout_secs: 15,
                web_search: false,
            },
            tx3,
            pre_cancelled,
        )
        .await;
    assert!(matches!(rx3.recv().await, Some(AiStreamEvent::Cancelled)));
}
