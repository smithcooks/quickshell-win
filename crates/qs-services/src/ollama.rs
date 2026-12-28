//! Ollama local LLM client (`http://127.0.0.1:11434`): `/api/tags` model discovery and
//! streaming NDJSON `/api/chat` with `AtomicBool` cancellation and token callbacks.

use crate::util::{
    USER_AGENT, http_agent, read_json_response, send_json_post, streaming_http_agent,
};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::sync::atomic::{AtomicBool, Ordering};

pub const DEFAULT_OLLAMA_URL: &str = "http://127.0.0.1:11434";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OllamaModelDetails {
    pub format: String,
    pub family: String,
    pub parameter_size: String,
    pub quantization_level: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OllamaModel {
    pub name: String,
    pub model: String,
    pub modified_at: String,
    pub size: u64,
    pub digest: String,
    pub details: OllamaModelDetails,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OllamaTagsResponse {
    models: Vec<OllamaModel>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OllamaMessage {
    pub role: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thinking: Option<String>,
}

impl OllamaMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: "system".into(),
            content: content.into(),
            images: Vec::new(),
            thinking: None,
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: "user".into(),
            content: content.into(),
            images: Vec::new(),
            thinking: None,
        }
    }

    pub fn assistant(content: impl Into<String>) -> Self {
        Self {
            role: "assistant".into(),
            content: content.into(),
            images: Vec::new(),
            thinking: None,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OllamaOptions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub top_p: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_ctx: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub num_predict: Option<i32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OllamaChatRequest {
    pub model: String,
    pub messages: Vec<OllamaMessage>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub options: Option<OllamaOptions>,
    #[serde(default = "default_true")]
    pub stream: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct OllamaStreamChunk {
    pub model: String,
    pub created_at: String,
    pub message: Option<OllamaMessage>,
    pub done: bool,
    pub done_reason: Option<String>,
    pub total_duration: Option<u64>,
    pub eval_count: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct OllamaStreamDelta {
    pub token: String,
    pub thinking: String,
    pub done: bool,
    pub eval_count: Option<u64>,
    pub total_duration: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct OllamaChatResponse {
    pub model: String,
    pub content: String,
    pub thinking: String,
    pub eval_count: Option<u64>,
    pub total_duration: Option<u64>,
}

/// Parses a single NDJSON line from `/api/chat`.
pub fn parse_ndjson_line(line: &str) -> ServiceResult<Option<OllamaStreamChunk>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let chunk: OllamaStreamChunk = serde_json::from_str(trimmed)
        .map_err(|e| ServiceError::Parse(format!("Ollama NDJSON: {e}")))?;
    if let Some(err) = chunk.error.as_deref().filter(|s| !s.is_empty()) {
        return Err(ServiceError::Parse(format!("Ollama error: {err}")));
    }
    Ok(Some(chunk))
}

#[derive(Debug, Clone)]
pub struct OllamaClient {
    base_url: String,
    meta_agent: ureq::Agent,
    stream_agent: ureq::Agent,
}

impl Default for OllamaClient {
    fn default() -> Self {
        Self::new()
    }
}

impl OllamaClient {
    pub fn new() -> Self {
        Self::with_base_url(DEFAULT_OLLAMA_URL)
    }

    pub fn with_base_url(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            meta_agent: http_agent(10),
            stream_agent: streaming_http_agent(10),
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// Queries `GET /api/tags` and returns all locally installed Ollama models.
    pub fn fetch_models(&self) -> ServiceResult<Vec<OllamaModel>> {
        let url = format!("{}/api/tags", self.base_url);
        let resp = self
            .meta_agent
            .get(&url)
            .header("User-Agent", USER_AGENT)
            .call()
            .map_err(|e| ServiceError::Network(format!("Ollama /api/tags: {e}")))?;
        let parsed: OllamaTagsResponse = read_json_response(resp, "Ollama /api/tags")?;
        Ok(parsed.models)
    }

    /// Streams `/api/chat` NDJSON tokens to `on_delta`, aborting cleanly if `cancel` becomes `true`.
    pub fn chat_stream<F>(
        &self,
        req: &OllamaChatRequest,
        cancel: &AtomicBool,
        mut on_delta: F,
    ) -> ServiceResult<OllamaChatResponse>
    where
        F: FnMut(&OllamaStreamDelta),
    {
        if cancel.load(Ordering::Acquire) {
            return Err(ServiceError::Cancelled);
        }
        let mut payload = req.clone();
        payload.stream = true;

        let url = format!("{}/api/chat", self.base_url);
        let req_builder = self
            .stream_agent
            .post(&url)
            .header("User-Agent", USER_AGENT);
        let mut resp = send_json_post(req_builder, &payload, "Ollama /api/chat")?;

        crate::util::ensure_http_ok(&mut resp, "Ollama /api/chat")?;

        let mut reader = BufReader::new(resp.body_mut().as_reader());
        let mut line = String::new();
        let mut full_content = String::new();
        let mut full_thinking = String::new();
        let mut model = req.model.clone();
        let mut eval_count = None;
        let mut total_duration = None;

        loop {
            if cancel.load(Ordering::Acquire) {
                return Err(ServiceError::Cancelled);
            }
            line.clear();
            let n = reader
                .read_line(&mut line)
                .map_err(|e| ServiceError::Network(format!("Ollama stream read: {e}")))?;
            if n == 0 {
                break;
            }
            if cancel.load(Ordering::Acquire) {
                return Err(ServiceError::Cancelled);
            }
            let Some(chunk) = parse_ndjson_line(&line)? else {
                continue;
            };
            if !chunk.model.is_empty() {
                model = chunk.model.clone();
            }
            let (token, thinking) = match chunk.message {
                Some(m) => (m.content, m.thinking.unwrap_or_default()),
                None => (String::new(), String::new()),
            };
            if !token.is_empty() {
                full_content.push_str(&token);
            }
            if !thinking.is_empty() {
                full_thinking.push_str(&thinking);
            }
            if chunk.eval_count.is_some() {
                eval_count = chunk.eval_count;
            }
            if chunk.total_duration.is_some() {
                total_duration = chunk.total_duration;
            }
            let delta = OllamaStreamDelta {
                token,
                thinking,
                done: chunk.done,
                eval_count,
                total_duration,
            };
            on_delta(&delta);
            if chunk.done {
                break;
            }
        }

        Ok(OllamaChatResponse {
            model,
            content: full_content,
            thinking: full_thinking,
            eval_count,
            total_duration,
        })
    }

    pub fn chat(&self, req: &OllamaChatRequest) -> ServiceResult<OllamaChatResponse> {
        let cancel = AtomicBool::new(false);
        self.chat_stream(req, &cancel, |_| {})
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{Shutdown, TcpListener, TcpStream};

    fn read_http_request(stream: &mut TcpStream) -> String {
        let mut raw = Vec::new();
        let mut chunk = [0u8; 4096];
        let mut header_end = None;
        let mut content_len = 0usize;
        loop {
            let n = stream.read(&mut chunk).unwrap_or(0);
            if n == 0 {
                break;
            }
            raw.extend_from_slice(&chunk[..n]);
            if header_end.is_none() {
                if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
                    header_end = Some(pos + 4);
                    let hdrs = String::from_utf8_lossy(&raw[..pos]);
                    for line in hdrs.lines() {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("content-length") {
                                content_len = v.trim().parse::<usize>().unwrap_or(0);
                            }
                        }
                    }
                }
            }
            if let Some(he) = header_end {
                if raw.len() >= he + content_len {
                    break;
                }
            }
        }
        String::from_utf8_lossy(&raw).into_owned()
    }

    #[test]
    fn parses_ndjson_chunks_and_errors() {
        assert!(parse_ndjson_line("   \n").unwrap().is_none());
        let c1 = parse_ndjson_line(
            r#"{"model":"llama3","message":{"role":"assistant","content":"Hello"},"done":false}"#,
        )
        .unwrap()
        .unwrap();
        assert_eq!(c1.message.unwrap().content, "Hello");
        assert!(!c1.done);

        let err = parse_ndjson_line(r#"{"error":"model not found"}"#);
        assert!(err.is_err());
    }

    #[test]
    fn loopback_mock_ollama_models_and_streaming() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = std::thread::spawn(move || {
            for _ in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let req_str = read_http_request(&mut stream);
                if req_str.starts_with("GET /api/tags") {
                    let body = r#"{"models":[{"name":"qwen2.5:7b","model":"qwen2.5:7b","size":4000000}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    let ndjson = concat!(
                        "{\"model\":\"qwen2.5:7b\",\"message\":{\"role\":\"assistant\",\"content\":\"Hi \"},\"done\":false}\n",
                        "{\"model\":\"qwen2.5:7b\",\"message\":{\"role\":\"assistant\",\"content\":\"there!\"},\"done\":true,\"eval_count\":2}\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/x-ndjson\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{ndjson}",
                        ndjson.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            }
        });

        let client = OllamaClient::with_base_url(format!("http://{addr}"));
        let models = client.fetch_models().unwrap();
        assert_eq!(models.len(), 1);
        assert_eq!(models[0].name, "qwen2.5:7b");

        let mut tokens = Vec::new();
        let cancel = AtomicBool::new(false);
        let reply = client
            .chat_stream(
                &OllamaChatRequest {
                    model: "qwen2.5:7b".into(),
                    messages: vec![OllamaMessage::user("hi")],
                    options: None,
                    stream: true,
                },
                &cancel,
                |d| {
                    if !d.token.is_empty() {
                        tokens.push(d.token.clone());
                    }
                },
            )
            .unwrap();
        assert_eq!(tokens, vec!["Hi ", "there!"]);
        assert_eq!(reply.content, "Hi there!");
        assert_eq!(reply.eval_count, Some(2));

        // Pre-cancelled stream aborts cleanly without network call
        let cancelled = AtomicBool::new(true);
        let res = client.chat_stream(
            &OllamaChatRequest {
                model: "qwen2.5:7b".into(),
                messages: vec![OllamaMessage::user("abort")],
                options: None,
                stream: true,
            },
            &cancelled,
            |_| {},
        );
        assert!(matches!(res, Err(ServiceError::Cancelled)));

        let _ = srv.join();
    }
}
