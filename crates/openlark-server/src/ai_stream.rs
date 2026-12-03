//! AI SSE Token Streaming (`POST /api/ai/workspace-ask/stream`, `POST /api/ai/doc/stream`)
//! and Pluggable OCR (`POST /api/ocr` supporting OpenAI Vision API, local `tesseract` CLI,
//! and a deterministic metadata/text fallback extractor).

use std::convert::Infallible;
use std::time::{Duration, Instant};

use axum::extract::{Path as AxumPath, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::Json;
use base64::engine::general_purpose::STANDARD as B64_STD;
use base64::Engine;
use futures_util::stream;
use openlark_core::rag::ask_workspace_local;
use regex::Regex;
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::io::AsyncWriteExt;
use tokio::process::Command;
use tokio::sync::mpsc;

use crate::routes::require_auth_public;
use crate::security::{sha256_hex, unseal_secret};
use crate::state::AppState;

// ===========================================================================
// 1. AI SSE Token Streaming
// ===========================================================================

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkspaceAskStreamReq {
    pub question: String,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub force_local: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocAskStreamReq {
    #[serde(default)]
    pub doc_id: Option<u64>,
    #[serde(default)]
    pub question: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub action: Option<String>,
    #[serde(default)]
    pub model: Option<String>,
    #[serde(default)]
    pub force_local: bool,
}

struct UpstreamAiConfig {
    api_key: String,
    base_url: String,
    model: String,
}

fn resolve_upstream_ai_config(
    state: &AppState,
    user_id: u64,
    override_model: Option<&str>,
) -> Option<UpstreamAiConfig> {
    if let Ok(cfg) = state.db.get_user_extra(user_id, "ai_settings_json") {
        if let Some(enc_key) = cfg.get("apiKeyEnc").and_then(Value::as_str) {
            if let Ok(raw_key) = unseal_secret(&state.db.server_key, enc_key) {
                let api_key = String::from_utf8_lossy(&raw_key).trim().to_string();
                if !api_key.is_empty() {
                    let base_url = cfg
                        .get("baseUrl")
                        .and_then(Value::as_str)
                        .unwrap_or("https://api.openai.com/v1")
                        .trim_end_matches('/')
                        .to_string();
                    let model = override_model
                        .map(str::to_string)
                        .or_else(|| cfg.get("model").and_then(Value::as_str).map(str::to_string))
                        .unwrap_or_else(|| "gpt-4o-mini".to_string());
                    return Some(UpstreamAiConfig {
                        api_key,
                        base_url,
                        model,
                    });
                }
            }
        }
    }
    if let Ok(api_key) = std::env::var("OPENAI_API_KEY") {
        let trimmed = api_key.trim().to_string();
        if !trimmed.is_empty() {
            let base_url = std::env::var("OPENAI_BASE_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "https://api.openai.com/v1".to_string())
                .trim_end_matches('/')
                .to_string();
            let model = override_model
                .map(str::to_string)
                .or_else(|| std::env::var("OPENAI_MODEL").ok().filter(|s| !s.trim().is_empty()))
                .unwrap_or_else(|| "gpt-4o-mini".to_string());
            return Some(UpstreamAiConfig {
                api_key: trimmed,
                base_url,
                model,
            });
        }
    }
    None
}

/// Splits text into natural token-like chunks (UTF-8 safe) for smooth SSE streaming.
pub fn chunk_text_into_tokens(text: &str) -> Vec<String> {
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut char_count = 0usize;
    for ch in text.chars() {
        current.push(ch);
        char_count += 1;
        let boundary = ch.is_whitespace()
            || matches!(ch, '，' | '。' | '；' | ',' | '.' | ';' | '\n' | ':' | '：');
        if (boundary && char_count >= 2) || char_count >= 6 {
            chunks.push(std::mem::take(&mut current));
            char_count = 0;
        }
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn spawn_sse_pipeline(
    http_client: reqwest::Client,
    upstream: Option<UpstreamAiConfig>,
    system_prompt: String,
    user_prompt: String,
    fallback_answer: String,
    citations: Value,
) -> Response {
    let (tx, rx) = mpsc::channel::<Result<Event, Infallible>>(64);

    tokio::spawn(async move {
        let mut streamed_upstream = false;
        let mut total_tokens = 0usize;
        let mut full_answer = String::new();
        let mut engine = "local-rag".to_string();

        if let Some(cfg) = upstream {
            let url = format!("{}/chat/completions", cfg.base_url);
            let req_body = json!({
                "model": cfg.model,
                "stream": true,
                "messages": [
                    { "role": "system", "content": system_prompt },
                    { "role": "user", "content": user_prompt }
                ]
            });

            if let Ok(mut resp) = http_client
                .post(&url)
                .bearer_auth(&cfg.api_key)
                .json(&req_body)
                .send()
                .await
            {
                if resp.status().is_success() {
                    engine = format!("upstream:{}", cfg.model);
                    let mut buf = String::new();
                    while let Ok(Some(chunk)) = resp.chunk().await {
                        buf.push_str(&String::from_utf8_lossy(&chunk));
                        while let Some(pos) = buf.find('\n') {
                            let line = buf[..pos].trim().to_string();
                            buf = buf[pos + 1..].to_string();
                            if let Some(data) = line.strip_prefix("data:") {
                                let payload = data.trim();
                                if payload == "[DONE]" {
                                    streamed_upstream = true;
                                    break;
                                }
                                if let Ok(val) = serde_json::from_str::<Value>(payload) {
                                    if let Some(delta) = val
                                        .pointer("/choices/0/delta/content")
                                        .and_then(Value::as_str)
                                    {
                                        if !delta.is_empty() {
                                            streamed_upstream = true;
                                            full_answer.push_str(delta);
                                            let ev_data = json!({
                                                "type": "token",
                                                "delta": delta,
                                                "index": total_tokens,
                                            })
                                            .to_string();
                                            total_tokens += 1;
                                            if tx.send(Ok(Event::default().data(ev_data))).await.is_err() {
                                                return;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !streamed_upstream {
            engine = "local-rag".to_string();
            let chunks = chunk_text_into_tokens(&fallback_answer);
            for (idx, delta) in chunks.into_iter().enumerate() {
                full_answer.push_str(&delta);
                total_tokens = idx + 1;
                let ev_data = json!({
                    "type": "token",
                    "delta": delta,
                    "index": idx,
                })
                .to_string();
                if tx.send(Ok(Event::default().data(ev_data))).await.is_err() {
                    return;
                }
            }
        }

        // Emit citations event
        let cit_ev = json!({
            "type": "citations",
            "citations": citations,
        })
        .to_string();
        let _ = tx.send(Ok(Event::default().data(cit_ev))).await;

        // Emit terminal done event
        let done_ev = json!({
            "type": "done",
            "engine": engine,
            "totalTokens": total_tokens,
            "answer": full_answer,
            "citations": citations,
        })
        .to_string();
        let _ = tx.send(Ok(Event::default().data(done_ev))).await;
    });

    let stream = stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|item| (item, rx))
    });

    Sse::new(stream)
        .keep_alive(KeepAlive::new().interval(Duration::from_secs(15)))
        .into_response()
}

pub async fn workspace_ask_stream(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<WorkspaceAskStreamReq>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    if req.question.trim().is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "question is required" })),
        )
            .into_response();
    }

    let local_res = {
        let guard = state.inner.read().await;
        ask_workspace_local(&guard.snapshot, &req.question)
    };
    let citations = serde_json::to_value(&local_res.citations).unwrap_or_else(|_| json!([]));
    let upstream = if req.force_local {
        None
    } else {
        resolve_upstream_ai_config(&state, ctx.user.id, req.model.as_deref())
    };

    let system_prompt =
        "You are OpenLark Workspace AI. Answer concisely grounded in the workspace context."
            .to_string();
    let user_prompt = format!(
        "Workspace context:\n{}\n\nQuestion: {}",
        local_res.answer, req.question
    );

    spawn_sse_pipeline(
        state.http_client.clone(),
        upstream,
        system_prompt,
        user_prompt,
        local_res.answer,
        citations,
    )
}

async fn doc_ai_stream_inner(
    state: AppState,
    headers: HeaderMap,
    doc_id: u64,
    req: DocAskStreamReq,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let prompt = req
        .question
        .or(req.prompt)
        .or(req.action)
        .unwrap_or_else(|| "总结当前文档要点".to_string());

    let (doc_title, doc_md, rag_res) = {
        let guard = state.inner.read().await;
        let title = guard
            .snapshot
            .docs
            .iter()
            .find(|d| d.id == doc_id)
            .map(|d| d.title.clone())
            .unwrap_or_else(|| format!("Document #{doc_id}"));
        let md = guard
            .snapshot
            .doc_contents
            .iter()
            .find(|c| c.doc_id == doc_id)
            .map(|c| c.markdown.clone())
            .unwrap_or_default();
        let rag = ask_workspace_local(&guard.snapshot, &format!("{title} {prompt}"));
        (title, md, rag)
    };

    let fallback_answer = if !doc_md.trim().is_empty() {
        let preview: String = doc_md
            .lines()
            .filter(|l| !l.trim().is_empty())
            .take(6)
            .collect::<Vec<_>>()
            .join("\n");
        format!(
            "针对文档《{doc_title}》的回答（任务：{prompt}）：\n\n{preview}\n\n综合分析：{}",
            rag_res.answer
        )
    } else {
        rag_res.answer.clone()
    };

    let citations = json!([{
        "docId": doc_id,
        "title": doc_title,
        "kind": "doc",
        "snippet": doc_md.chars().take(160).collect::<String>(),
    }]);

    let upstream = if req.force_local {
        None
    } else {
        resolve_upstream_ai_config(&state, ctx.user.id, req.model.as_deref())
    };

    let system_prompt =
        "You are OpenLark Document AI. Answer based strictly on the provided document markdown."
            .to_string();
    let user_prompt = format!(
        "Document title: {doc_title}\nDocument content:\n{doc_md}\n\nInstruction: {prompt}"
    );

    spawn_sse_pipeline(
        state.http_client.clone(),
        upstream,
        system_prompt,
        user_prompt,
        fallback_answer,
        citations,
    )
}

pub async fn doc_ask_stream_body(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<DocAskStreamReq>,
) -> Response {
    let doc_id = req.doc_id.unwrap_or(10);
    doc_ai_stream_inner(state, headers, doc_id, req).await
}

pub async fn doc_ask_stream_path(
    State(state): State<AppState>,
    headers: HeaderMap,
    AxumPath(doc_id): AxumPath<u64>,
    Json(req): Json<DocAskStreamReq>,
) -> Response {
    doc_ai_stream_inner(state, headers, doc_id, req).await
}

// ===========================================================================
// 2. Pluggable OCR (`POST /api/ocr`)
// ===========================================================================

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrRequest {
    #[serde(default)]
    pub attachment_id: Option<u64>,
    #[serde(default)]
    pub blob_key: Option<String>,
    #[serde(default)]
    pub image_base64: Option<String>,
    #[serde(default)]
    pub mime: Option<String>,
    #[serde(default)]
    pub language: Option<String>,
    #[serde(default)]
    pub provider: Option<String>,
}

fn detect_image_format(bytes: &[u8], hint_mime: Option<&str>) -> (&'static str, Value) {
    if bytes.len() >= 24 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return ("image/png", json!({ "format": "png", "width": w, "height": h }));
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return ("image/jpeg", json!({ "format": "jpeg" }));
    }
    if bytes.len() >= 10 && (&bytes[..6] == b"GIF89a" || &bytes[..6] == b"GIF87a") {
        let w = u16::from_le_bytes([bytes[6], bytes[7]]);
        let h = u16::from_le_bytes([bytes[8], bytes[9]]);
        return ("image/gif", json!({ "format": "gif", "width": w, "height": h }));
    }
    if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return ("image/webp", json!({ "format": "webp" }));
    }
    if let Ok(s) = std::str::from_utf8(bytes) {
        if s.contains("<svg") {
            return ("image/svg+xml", json!({ "format": "svg" }));
        }
    }
    let mime = match hint_mime {
        Some(m) if m.contains("png") => "image/png",
        Some(m) if m.contains("jpeg") || m.contains("jpg") => "image/jpeg",
        Some(m) if m.contains("webp") => "image/webp",
        Some(m) if m.contains("svg") => "image/svg+xml",
        _ => "application/octet-stream",
    };
    (mime, json!({ "format": "binary" }))
}

/// Extracts embedded text from PNG `tEXt`/`iTXt` chunks, SVG `<text>` elements, or readable UTF-8 strings.
fn deterministic_extract_text(bytes: &[u8], mime: &str) -> (String, f32) {
    // 1. PNG tEXt / iTXt metadata chunks
    if bytes.len() > 8 && &bytes[..8] == b"\x89PNG\r\n\x1a\n" {
        let mut pos = 8usize;
        let mut found = Vec::new();
        while pos + 12 <= bytes.len() {
            let len = u32::from_be_bytes([bytes[pos], bytes[pos + 1], bytes[pos + 2], bytes[pos + 3]])
                as usize;
            let chunk_type = &bytes[pos + 4..pos + 8];
            let data_start = pos + 8;
            let data_end = data_start.saturating_add(len);
            if data_end + 4 > bytes.len() {
                break;
            }
            if chunk_type == b"tEXt" || chunk_type == b"iTXt" {
                let chunk_data = &bytes[data_start..data_end];
                if let Some(nul) = chunk_data.iter().position(|&b| b == 0) {
                    let val = String::from_utf8_lossy(&chunk_data[nul + 1..])
                        .trim_matches('\0')
                        .trim()
                        .to_string();
                    if !val.is_empty() {
                        found.push(val);
                    }
                }
            }
            pos = data_end + 4;
        }
        if !found.is_empty() {
            return (found.join("\n"), 0.88);
        }
    }

    // 2. SVG `<text>` tags
    if mime == "image/svg+xml" || std::str::from_utf8(bytes).is_ok_and(|s| s.contains("<svg")) {
        let s = String::from_utf8_lossy(bytes);
        if let Ok(re) = Regex::new(r"(?is)<text\b[^>]*>(.*?)</text>") {
            let parts: Vec<String> = re
                .captures_iter(&s)
                .map(|c| c[1].trim().to_string())
                .filter(|t| !t.is_empty())
                .collect();
            if !parts.is_empty() {
                return (parts.join("\n"), 0.95);
            }
        }
    }

    // 3. Printable UTF-8 / ASCII runs for mock or text-bearing images
    if let Ok(s) = std::str::from_utf8(bytes) {
        let cleaned = s.trim();
        if !cleaned.is_empty() && cleaned.chars().all(|c| !c.is_control() || c.is_whitespace()) {
            return (cleaned.to_string(), 0.85);
        }
    }

    let mut runs = Vec::new();
    let mut cur = String::new();
    for &b in bytes {
        if (0x20..=0x7E).contains(&b) {
            cur.push(b as char);
        } else {
            if cur.trim().len() >= 4 {
                runs.push(cur.trim().to_string());
            }
            cur.clear();
        }
    }
    if cur.trim().len() >= 4 {
        runs.push(cur.trim().to_string());
    }
    if !runs.is_empty() {
        return (runs.join(" "), 0.60);
    }

    (
        format!("[OCR fallback: {} ({} bytes, no embedded text detected)]", mime, bytes.len()),
        0.25,
    )
}

async fn run_tesseract_ocr(bytes: &[u8], lang: &str) -> Result<String, String> {
    let mut child = Command::new("tesseract")
        .arg("stdin")
        .arg("stdout")
        .arg("-l")
        .arg(lang)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("tesseract unavailable: {e}"))?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin
            .write_all(bytes)
            .await
            .map_err(|e| format!("tesseract stdin write failed: {e}"))?;
        drop(stdin);
    }

    let output = tokio::time::timeout(Duration::from_secs(15), child.wait_with_output())
        .await
        .map_err(|_| "tesseract timed out".to_string())?
        .map_err(|e| format!("tesseract wait failed: {e}"))?;

    if !output.status.success() {
        return Err(format!(
            "tesseract exited with {}: {}",
            output.status,
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_string())
}

async fn run_openai_vision_ocr(
    client: &reqwest::Client,
    cfg: &UpstreamAiConfig,
    bytes: &[u8],
    mime: &str,
) -> Result<String, String> {
    let data_url = format!("data:{mime};base64,{}", B64_STD.encode(bytes));
    let url = format!("{}/chat/completions", cfg.base_url);
    let resp = client
        .post(&url)
        .bearer_auth(&cfg.api_key)
        .json(&json!({
            "model": cfg.model,
            "messages": [{
                "role": "user",
                "content": [
                    { "type": "text", "text": "Extract all visible text from this image verbatim without commentary." },
                    { "type": "image_url", "image_url": { "url": data_url } }
                ]
            }]
        }))
        .send()
        .await
        .map_err(|e| format!("openai vision request failed: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("openai vision returned {}", resp.status()));
    }
    let val: Value = resp
        .json()
        .await
        .map_err(|e| format!("openai vision json error: {e}"))?;
    val.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .ok_or_else(|| "openai vision response missing text".to_string())
}

pub async fn ocr_extract(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<OcrRequest>,
) -> Response {
    let ctx = match require_auth_public(&state, &headers, "POST").await {
        Ok(c) => c,
        Err(r) => return r,
    };
    let started = Instant::now();

    let (bytes, hint_mime, source_kind) = if let Some(att_id) = req.attachment_id {
        let Some(att) = state.db.get_attachment(att_id).ok().flatten() else {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({ "error": "attachment not found" })),
            )
                .into_response();
        };
        match state.blob_store.get_blob(&att.blob_key).await {
            Ok(Some(b)) => (b, Some(att.meta.mime), format!("attachment:{att_id}")),
            _ => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "attachment blob missing" })),
                )
                    .into_response()
            }
        }
    } else if let Some(ref blob_key) = req.blob_key {
        match state.blob_store.get_blob(blob_key).await {
            Ok(Some(b)) => (b, req.mime.clone(), format!("blob:{blob_key}")),
            _ => {
                return (
                    StatusCode::NOT_FOUND,
                    Json(json!({ "error": "blob not found" })),
                )
                    .into_response()
            }
        }
    } else if let Some(ref b64_raw) = req.image_base64 {
        let (detected_mime, payload) = if let Some(rest) = b64_raw.strip_prefix("data:") {
            if let Some((meta, data)) = rest.split_once(",") {
                let m = meta.split(';').next().map(str::to_string);
                (m, data)
            } else {
                (req.mime.clone(), b64_raw.as_str())
            }
        } else {
            (req.mime.clone(), b64_raw.as_str())
        };
        let clean: String = payload.chars().filter(|c| !c.is_whitespace()).collect();
        match B64_STD.decode(&clean) {
            Ok(b) if !b.is_empty() => (b, detected_mime, "base64".to_string()),
            _ => {
                return (
                    StatusCode::BAD_REQUEST,
                    Json(json!({ "error": "invalid imageBase64 payload" })),
                )
                    .into_response()
            }
        }
    } else {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({ "error": "provide attachmentId, blobKey, or imageBase64" })),
        )
            .into_response();
    };

    let (mime, image_meta) = detect_image_format(&bytes, hint_mime.as_deref());
    let lang = req.language.as_deref().unwrap_or("eng");
    let preferred = req.provider.as_deref().unwrap_or("auto");
    let sha = sha256_hex(&bytes);

    let mut provider_used = "deterministic_fallback";
    let mut extracted_text = String::new();
    let mut confidence = 0.0f32;
    let mut provider_notes: Vec<String> = Vec::new();

    // 1. OpenAI Vision API
    if preferred == "auto" || preferred == "openai" || preferred == "openai_vision" {
        if let Some(cfg) = resolve_upstream_ai_config(&state, ctx.user.id, None) {
            match run_openai_vision_ocr(&state.http_client, &cfg, &bytes, mime).await {
                Ok(txt) if !txt.is_empty() => {
                    provider_used = "openai_vision";
                    extracted_text = txt;
                    confidence = 0.96;
                }
                Ok(_) => provider_notes.push("openai_vision returned empty text".into()),
                Err(e) => provider_notes.push(e),
            }
        }
    }

    // 2. Local tesseract CLI (when installed & real raster image)
    if extracted_text.is_empty()
        && (preferred == "auto" || preferred == "tesseract")
        && matches!(mime, "image/png" | "image/jpeg" | "image/gif" | "image/webp")
    {
        match run_tesseract_ocr(&bytes, lang).await {
            Ok(txt) if !txt.is_empty() => {
                provider_used = "tesseract";
                extracted_text = txt;
                confidence = 0.90;
            }
            Ok(_) => provider_notes.push("tesseract returned empty text".into()),
            Err(e) => provider_notes.push(e),
        }
    }

    // 3. Deterministic fallback extractor
    if extracted_text.is_empty() {
        let (txt, conf) = deterministic_extract_text(&bytes, mime);
        provider_used = "deterministic_fallback";
        extracted_text = txt;
        confidence = conf;
    }

    Json(json!({
        "ok": true,
        "provider": provider_used,
        "text": extracted_text,
        "confidence": confidence,
        "language": lang,
        "mime": mime,
        "sizeBytes": bytes.len(),
        "sha256": sha,
        "source": source_kind,
        "metadata": image_meta,
        "notes": provider_notes,
        "elapsedMs": started.elapsed().as_millis() as u64,
    }))
    .into_response()
}
