//! Embedded Aikira AI Roleplay backend persisted to `aikira_db.json` with atomic saves
//! (zero PostgreSQL/FastAPI required): Characters, Personas, Proxies w/ latency check,
//! Conversations, Messages, `{{char}}`/`{{user}}` templating, OpenAI SSE streaming, and reroll history.

use crate::util::{
    USER_AGENT, ensure_http_ok, http_agent, load_json_or_default, save_json_atomic,
    send_json_post, streaming_http_agent, unix_timestamp_millis, unix_timestamp_secs,
};
use crate::{ServiceError, ServiceResult};
use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Instant;

const AIKIRA_DB_VERSION: u32 = 1;
static NEXT_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn new_id(prefix: &str) -> String {
    let ts = unix_timestamp_millis();
    let seq = NEXT_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}_{ts}_{seq}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraCharacter {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub tagline: String,
    pub description: String,
    pub personality: String,
    pub scenario: String,
    pub first_message: String,
    pub example_dialogue: String,
    pub system_prompt: String,
    pub tags: Vec<String>,
    pub created_at: u64,
    pub updated_at: u64,
}

impl Default for AikiraCharacter {
    fn default() -> Self {
        let now = unix_timestamp_secs();
        Self {
            id: new_id("char"),
            name: "Aikira".into(),
            avatar: String::new(),
            tagline: String::new(),
            description: String::new(),
            personality: String::new(),
            scenario: String::new(),
            first_message: String::new(),
            example_dialogue: String::new(),
            system_prompt: String::new(),
            tags: Vec::new(),
            created_at: now,
            updated_at: now,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraPersona {
    pub id: String,
    pub name: String,
    pub avatar: String,
    pub description: String,
    pub is_default: bool,
    pub created_at: u64,
}

impl Default for AikiraPersona {
    fn default() -> Self {
        Self {
            id: new_id("persona"),
            name: "User".into(),
            avatar: String::new(),
            description: String::new(),
            is_default: false,
            created_at: unix_timestamp_secs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraProxy {
    pub id: String,
    pub name: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub max_tokens: u32,
    pub temperature: f32,
    pub top_p: f32,
    pub is_default: bool,
    pub last_latency_ms: Option<u64>,
    pub created_at: u64,
}

impl Default for AikiraProxy {
    fn default() -> Self {
        Self {
            id: new_id("proxy"),
            name: "Local OpenAI / Ollama".into(),
            base_url: "http://127.0.0.1:11434/v1".into(),
            api_key: String::new(),
            model: "llama3.2".into(),
            max_tokens: 1024,
            temperature: 0.85,
            top_p: 0.95,
            is_default: false,
            last_latency_ms: None,
            created_at: unix_timestamp_secs(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraMessage {
    pub id: String,
    pub role: String, // "system" | "user" | "assistant"
    pub content: String,
    pub created_at: u64,
    pub alternatives: Vec<String>,
    pub active_alternative: usize,
}

impl Default for AikiraMessage {
    fn default() -> Self {
        Self {
            id: new_id("msg"),
            role: "assistant".into(),
            content: String::new(),
            created_at: unix_timestamp_secs(),
            alternatives: Vec::new(),
            active_alternative: 0,
        }
    }
}

impl AikiraMessage {
    pub fn new(role: impl Into<String>, content: impl Into<String>) -> Self {
        let text = content.into();
        Self {
            id: new_id("msg"),
            role: role.into(),
            content: text.clone(),
            created_at: unix_timestamp_secs(),
            alternatives: vec![text],
            active_alternative: 0,
        }
    }

    /// Appends a new rerolled response alternative and switches active selection to it.
    pub fn push_alternative(&mut self, text: impl Into<String>) {
        let t = text.into();
        if self.alternatives.is_empty() && !self.content.is_empty() {
            self.alternatives.push(self.content.clone());
        }
        self.alternatives.push(t.clone());
        self.active_alternative = self.alternatives.len().saturating_sub(1);
        self.content = t;
    }

    /// Switches to alternative at `index` (clamped) and updates `content`.
    pub fn select_alternative(&mut self, index: usize) -> bool {
        if self.alternatives.is_empty() {
            return false;
        }
        let clamped = index.min(self.alternatives.len() - 1);
        self.active_alternative = clamped;
        self.content = self.alternatives[clamped].clone();
        true
    }

    /// Cycles active alternative by `delta` (`-1` or `+1`) wrapping cleanly.
    pub fn cycle_alternative(&mut self, delta: isize) -> bool {
        if self.alternatives.len() <= 1 {
            return false;
        }
        let len = self.alternatives.len() as isize;
        let next = (self.active_alternative as isize + delta).rem_euclid(len) as usize;
        self.select_alternative(next)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraConversation {
    pub id: String,
    pub title: String,
    pub character_id: String,
    pub persona_id: Option<String>,
    pub proxy_id: Option<String>,
    pub created_at: u64,
    pub updated_at: u64,
    pub messages: Vec<AikiraMessage>,
}

impl Default for AikiraConversation {
    fn default() -> Self {
        let now = unix_timestamp_secs();
        Self {
            id: new_id("conv"),
            title: "New Chat".into(),
            character_id: String::new(),
            persona_id: None,
            proxy_id: None,
            created_at: now,
            updated_at: now,
            messages: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AikiraDb {
    pub version: u32,
    pub characters: Vec<AikiraCharacter>,
    pub personas: Vec<AikiraPersona>,
    pub proxies: Vec<AikiraProxy>,
    pub conversations: Vec<AikiraConversation>,
}

impl Default for AikiraDb {
    fn default() -> Self {
        Self {
            version: AIKIRA_DB_VERSION,
            characters: Vec::new(),
            personas: vec![AikiraPersona {
                id: "persona_default".into(),
                name: "User".into(),
                avatar: String::new(),
                description: String::new(),
                is_default: true,
                created_at: unix_timestamp_secs(),
            }],
            proxies: Vec::new(),
            conversations: Vec::new(),
        }
    }
}

/// Replaces `{{char}}` and `{{user}}` (case-insensitively) in a single pass.
pub fn apply_templates(text: &str, char_name: &str, user_name: &str) -> String {
    if !text.contains("{{") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    let bytes = text.as_bytes();
    while i < bytes.len() {
        if bytes[i] == b'{' && i + 8 <= bytes.len() {
            if text[i..i + 8].eq_ignore_ascii_case("{{char}}") {
                out.push_str(char_name);
                i += 8;
                continue;
            }
            if text[i..i + 8].eq_ignore_ascii_case("{{user}}") {
                out.push_str(user_name);
                i += 8;
                continue;
            }
        }
        let ch = text[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct OpenAiMessage {
    pub role: String,
    pub content: String,
}

/// Builds the full OpenAI `/chat/completions` message list from character card, persona, and conversation.
pub fn build_chat_messages(
    character: &AikiraCharacter,
    persona: Option<&AikiraPersona>,
    conversation: &AikiraConversation,
) -> Vec<OpenAiMessage> {
    let user_name = persona
        .map(|p| p.name.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("User");
    let char_name = if character.name.trim().is_empty() {
        "Assistant"
    } else {
        character.name.as_str()
    };

    let mut sys_sections = Vec::new();
    if !character.system_prompt.trim().is_empty() {
        sys_sections.push(apply_templates(
            character.system_prompt.trim(),
            char_name,
            user_name,
        ));
    } else {
        sys_sections.push(format!(
            "Write {char_name}'s next reply in a fictional roleplay chat with {user_name}."
        ));
    }
    if !character.description.trim().is_empty() {
        sys_sections.push(format!(
            "Character Description:\n{}",
            apply_templates(character.description.trim(), char_name, user_name)
        ));
    }
    if !character.personality.trim().is_empty() {
        sys_sections.push(format!(
            "Personality:\n{}",
            apply_templates(character.personality.trim(), char_name, user_name)
        ));
    }
    if !character.scenario.trim().is_empty() {
        sys_sections.push(format!(
            "Scenario:\n{}",
            apply_templates(character.scenario.trim(), char_name, user_name)
        ));
    }
    if let Some(p) = persona {
        if !p.description.trim().is_empty() {
            sys_sections.push(format!(
                "{user_name}'s Persona:\n{}",
                apply_templates(p.description.trim(), char_name, user_name)
            ));
        }
    }
    if !character.example_dialogue.trim().is_empty() {
        sys_sections.push(format!(
            "Example Dialogue:\n{}",
            apply_templates(character.example_dialogue.trim(), char_name, user_name)
        ));
    }

    let mut messages = vec![OpenAiMessage {
        role: "system".into(),
        content: sys_sections.join("\n\n"),
    }];
    for msg in &conversation.messages {
        messages.push(OpenAiMessage {
            role: msg.role.clone(),
            content: apply_templates(&msg.content, char_name, user_name),
        });
    }
    messages
}

pub fn normalize_openai_base(base_url: &str) -> String {
    let mut b = base_url.trim().trim_end_matches('/').to_string();
    if let Some(stripped) = b.strip_suffix("/chat/completions") {
        b = stripped.trim_end_matches('/').to_string();
    } else if let Some(stripped) = b.strip_suffix("/models") {
        b = stripped.trim_end_matches('/').to_string();
    }
    b
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProxyTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub status_code: Option<u16>,
    pub models: Vec<String>,
    pub error: Option<String>,
}

/// Tests connectivity and round-trip latency against an OpenAI-compatible proxy (`/models`).
pub fn test_proxy_connectivity(proxy: &AikiraProxy) -> ProxyTestResult {
    let base = normalize_openai_base(&proxy.base_url);
    if base.is_empty() {
        return ProxyTestResult {
            ok: false,
            error: Some("Proxy base URL is empty".into()),
            ..Default::default()
        };
    }
    let agent = http_agent(10);
    let url = format!("{base}/models");
    let start = Instant::now();
    let mut req = agent.get(&url).header("User-Agent", USER_AGENT);
    if !proxy.api_key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", proxy.api_key.trim()));
    }
    match req.call() {
        Ok(mut resp) => {
            let latency_ms = start.elapsed().as_millis() as u64;
            let status = resp.status().as_u16();
            let body = resp.body_mut().read_to_string().unwrap_or_default();
            let models = serde_json::from_str::<serde_json::Value>(&body)
                .ok()
                .and_then(|v| {
                    v.get("data")
                        .and_then(|d| d.as_array())
                        .map(|arr| {
                            arr.iter()
                                .filter_map(|m| m.get("id").and_then(|id| id.as_str()).map(String::from))
                                .collect::<Vec<_>>()
                        })
                })
                .unwrap_or_default();
            let ok = status < 400;
            ProxyTestResult {
                ok,
                latency_ms,
                status_code: Some(status),
                models,
                error: if ok {
                    None
                } else {
                    Some(format!("HTTP {status}: {}", body.trim()))
                },
            }
        }
        Err(e) => ProxyTestResult {
            ok: false,
            latency_ms: start.elapsed().as_millis() as u64,
            status_code: None,
            models: Vec::new(),
            error: Some(e.to_string()),
        },
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SseDelta {
    pub content: String,
    pub reasoning: String,
    pub finish_reason: Option<String>,
    pub done: bool,
}

/// Parses a single line from an OpenAI-compatible Server-Sent Events stream.
pub fn parse_sse_line(line: &str) -> ServiceResult<Option<SseDelta>> {
    let trimmed = line.trim();
    if trimmed.is_empty() || trimmed.starts_with(':') {
        return Ok(None);
    }
    let Some(raw_data) = trimmed.strip_prefix("data:") else {
        return Ok(None);
    };
    let data = raw_data.trim();
    if data.is_empty() {
        return Ok(None);
    }
    if data == "[DONE]" {
        return Ok(Some(SseDelta {
            done: true,
            ..Default::default()
        }));
    }
    let v: serde_json::Value =
        serde_json::from_str(data).map_err(|e| ServiceError::Parse(format!("SSE JSON: {e}")))?;
    if let Some(err_msg) = v.pointer("/error/message").and_then(|m| m.as_str()) {
        return Err(ServiceError::Parse(format!("Proxy error: {err_msg}")));
    }
    let choice = v.pointer("/choices/0");
    let content = choice
        .and_then(|c| c.pointer("/delta/content").or_else(|| c.pointer("/message/content")))
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let reasoning = choice
        .and_then(|c| {
            c.pointer("/delta/reasoning_content")
                .or_else(|| c.pointer("/delta/reasoning"))
        })
        .and_then(|s| s.as_str())
        .unwrap_or("")
        .to_string();
    let finish_reason = choice
        .and_then(|c| c.get("finish_reason"))
        .and_then(|s| s.as_str())
        .map(String::from);
    let done = finish_reason.is_some();

    Ok(Some(SseDelta {
        content,
        reasoning,
        finish_reason,
        done,
    }))
}

/// Streams an OpenAI-compatible `/chat/completions` request via SSE with cancellation support.
pub fn stream_chat_completion<F>(
    proxy: &AikiraProxy,
    messages: &[OpenAiMessage],
    cancel: &AtomicBool,
    mut on_delta: F,
) -> ServiceResult<String>
where
    F: FnMut(&SseDelta),
{
    if cancel.load(Ordering::Acquire) {
        return Err(ServiceError::Cancelled);
    }
    let base = normalize_openai_base(&proxy.base_url);
    if base.is_empty() {
        return Err(ServiceError::InvalidArg("Proxy base URL is empty".into()));
    }
    let url = format!("{base}/chat/completions");
    let body = serde_json::json!({
        "model": proxy.model,
        "messages": messages,
        "temperature": proxy.temperature,
        "top_p": proxy.top_p,
        "max_tokens": proxy.max_tokens,
        "stream": true
    });

    let agent = streaming_http_agent(15);
    let mut req = agent
        .post(&url)
        .header("User-Agent", USER_AGENT)
        .header("Content-Type", "application/json");
    if !proxy.api_key.trim().is_empty() {
        req = req.header("Authorization", &format!("Bearer {}", proxy.api_key.trim()));
    }

    let mut resp = send_json_post(req, &body, "Aikira SSE POST")?;
    ensure_http_ok(&mut resp, "Aikira /chat/completions")?;

    let mut reader = BufReader::new(resp.body_mut().as_reader());
    let mut line = String::new();
    let mut full = String::new();

    loop {
        if cancel.load(Ordering::Acquire) {
            return Err(ServiceError::Cancelled);
        }
        line.clear();
        let n = reader
            .read_line(&mut line)
            .map_err(|e| ServiceError::Network(format!("Aikira SSE read: {e}")))?;
        if n == 0 {
            break;
        }
        if cancel.load(Ordering::Acquire) {
            return Err(ServiceError::Cancelled);
        }
        let Some(delta) = parse_sse_line(&line)? else {
            continue;
        };
        if !delta.content.is_empty() {
            full.push_str(&delta.content);
        }
        let is_done = delta.done && delta.content.is_empty() && delta.finish_reason.is_none();
        on_delta(&delta);
        if is_done {
            break;
        }
    }

    Ok(full)
}

/// Thread-safe embedded Aikira backend with atomic `aikira_db.json` persistence and reroll history.
pub struct AikiraBackend {
    db_path: PathBuf,
    db: Mutex<AikiraDb>,
}

impl AikiraBackend {
    pub fn open(db_path: PathBuf) -> Self {
        let mut db: AikiraDb = load_json_or_default(&db_path);
        if db.version == 0 {
            db.version = AIKIRA_DB_VERSION;
        }
        if db.personas.is_empty() {
            db.personas = AikiraDb::default().personas;
        }
        Self {
            db_path,
            db: Mutex::new(db),
        }
    }

    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    fn save_locked(path: &Path, db: &AikiraDb) -> ServiceResult<()> {
        save_json_atomic(path, db)
    }

    pub fn snapshot(&self) -> ServiceResult<AikiraDb> {
        self.db
            .lock()
            .map(|g| g.clone())
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))
    }

    // ---- Characters ----
    pub fn list_characters(&self) -> ServiceResult<Vec<AikiraCharacter>> {
        Ok(self.snapshot()?.characters)
    }

    pub fn upsert_character(&self, mut ch: AikiraCharacter) -> ServiceResult<AikiraCharacter> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let now = unix_timestamp_secs();
        if ch.id.trim().is_empty() {
            ch.id = new_id("char");
            ch.created_at = now;
        }
        ch.updated_at = now;
        if let Some(existing) = db.characters.iter_mut().find(|c| c.id == ch.id) {
            *existing = ch.clone();
        } else {
            db.characters.push(ch.clone());
        }
        Self::save_locked(&self.db_path, &db)?;
        Ok(ch)
    }

    pub fn delete_character(&self, char_id: &str) -> ServiceResult<bool> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let before = db.characters.len();
        db.characters.retain(|c| c.id != char_id);
        let removed = db.characters.len() != before;
        if removed {
            Self::save_locked(&self.db_path, &db)?;
        }
        Ok(removed)
    }

    // ---- Personas ----
    pub fn list_personas(&self) -> ServiceResult<Vec<AikiraPersona>> {
        Ok(self.snapshot()?.personas)
    }

    pub fn upsert_persona(&self, mut persona: AikiraPersona) -> ServiceResult<AikiraPersona> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        if persona.id.trim().is_empty() {
            persona.id = new_id("persona");
            persona.created_at = unix_timestamp_secs();
        }
        if persona.is_default {
            for p in &mut db.personas {
                p.is_default = false;
            }
        }
        if let Some(existing) = db.personas.iter_mut().find(|p| p.id == persona.id) {
            *existing = persona.clone();
        } else {
            db.personas.push(persona.clone());
        }
        Self::save_locked(&self.db_path, &db)?;
        Ok(persona)
    }

    pub fn delete_persona(&self, persona_id: &str) -> ServiceResult<bool> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let before = db.personas.len();
        db.personas.retain(|p| p.id != persona_id);
        let removed = db.personas.len() != before;
        if removed {
            Self::save_locked(&self.db_path, &db)?;
        }
        Ok(removed)
    }

    // ---- Proxies ----
    pub fn list_proxies(&self) -> ServiceResult<Vec<AikiraProxy>> {
        Ok(self.snapshot()?.proxies)
    }

    pub fn upsert_proxy(&self, mut proxy: AikiraProxy) -> ServiceResult<AikiraProxy> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        if proxy.id.trim().is_empty() {
            proxy.id = new_id("proxy");
            proxy.created_at = unix_timestamp_secs();
        }
        if proxy.is_default || db.proxies.is_empty() {
            for p in &mut db.proxies {
                p.is_default = false;
            }
            proxy.is_default = true;
        }
        if let Some(existing) = db.proxies.iter_mut().find(|p| p.id == proxy.id) {
            *existing = proxy.clone();
        } else {
            db.proxies.push(proxy.clone());
        }
        Self::save_locked(&self.db_path, &db)?;
        Ok(proxy)
    }

    pub fn delete_proxy(&self, proxy_id: &str) -> ServiceResult<bool> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let before = db.proxies.len();
        db.proxies.retain(|p| p.id != proxy_id);
        let removed = db.proxies.len() != before;
        if removed {
            Self::save_locked(&self.db_path, &db)?;
        }
        Ok(removed)
    }

    pub fn test_proxy(&self, proxy_id: &str) -> ServiceResult<ProxyTestResult> {
        let proxy = {
            let db = self
                .db
                .lock()
                .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
            db.proxies
                .iter()
                .find(|p| p.id == proxy_id)
                .cloned()
                .ok_or_else(|| ServiceError::NotFound(format!("Proxy {proxy_id} not found")))?
        };
        let res = test_proxy_connectivity(&proxy);
        if res.ok {
            if let Ok(mut db) = self.db.lock() {
                if let Some(p) = db.proxies.iter_mut().find(|p| p.id == proxy_id) {
                    p.last_latency_ms = Some(res.latency_ms);
                    let _ = Self::save_locked(&self.db_path, &db);
                }
            }
        }
        Ok(res)
    }

    // ---- Conversations & Messages + Reroll History ----
    pub fn create_conversation(
        &self,
        character_id: &str,
        persona_id: Option<&str>,
        proxy_id: Option<&str>,
        title: Option<&str>,
    ) -> ServiceResult<AikiraConversation> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let ch = db
            .characters
            .iter()
            .find(|c| c.id == character_id)
            .cloned()
            .ok_or_else(|| ServiceError::NotFound(format!("Character {character_id} not found")))?;

        let resolved_persona = persona_id
            .and_then(|pid| db.personas.iter().find(|p| p.id == pid))
            .or_else(|| db.personas.iter().find(|p| p.is_default))
            .or_else(|| db.personas.first())
            .cloned();
        let user_name = resolved_persona
            .as_ref()
            .map(|p| p.name.as_str())
            .unwrap_or("User");

        let mut messages = Vec::new();
        if !ch.first_message.trim().is_empty() {
            let greeting = apply_templates(&ch.first_message, &ch.name, user_name);
            messages.push(AikiraMessage::new("assistant", greeting));
        }
        let now = unix_timestamp_secs();
        let conv = AikiraConversation {
            id: new_id("conv"),
            title: title
                .filter(|s| !s.trim().is_empty())
                .map(String::from)
                .unwrap_or_else(|| format!("Chat with {}", ch.name)),
            character_id: ch.id,
            persona_id: resolved_persona.map(|p| p.id),
            proxy_id: proxy_id.map(String::from),
            created_at: now,
            updated_at: now,
            messages,
        };
        db.conversations.push(conv.clone());
        Self::save_locked(&self.db_path, &db)?;
        Ok(conv)
    }

    pub fn get_conversation(&self, conv_id: &str) -> ServiceResult<AikiraConversation> {
        let db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        db.conversations
            .iter()
            .find(|c| c.id == conv_id)
            .cloned()
            .ok_or_else(|| ServiceError::NotFound(format!("Conversation {conv_id} not found")))
    }

    pub fn delete_conversation(&self, conv_id: &str) -> ServiceResult<bool> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let before = db.conversations.len();
        db.conversations.retain(|c| c.id != conv_id);
        let removed = db.conversations.len() != before;
        if removed {
            Self::save_locked(&self.db_path, &db)?;
        }
        Ok(removed)
    }

    pub fn append_message(
        &self,
        conv_id: &str,
        role: &str,
        content: &str,
    ) -> ServiceResult<AikiraMessage> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let conv = db
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
            .ok_or_else(|| ServiceError::NotFound(format!("Conversation {conv_id} not found")))?;
        let msg = AikiraMessage::new(role, content);
        conv.messages.push(msg.clone());
        conv.updated_at = unix_timestamp_secs();
        Self::save_locked(&self.db_path, &db)?;
        Ok(msg)
    }

    pub fn add_alternative_to_message(
        &self,
        conv_id: &str,
        msg_id: &str,
        new_content: &str,
    ) -> ServiceResult<AikiraMessage> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let conv = db
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
            .ok_or_else(|| ServiceError::NotFound(format!("Conversation {conv_id} not found")))?;
        let msg = conv
            .messages
            .iter_mut()
            .find(|m| m.id == msg_id)
            .ok_or_else(|| ServiceError::NotFound(format!("Message {msg_id} not found")))?;
        msg.push_alternative(new_content);
        let out = msg.clone();
        conv.updated_at = unix_timestamp_secs();
        Self::save_locked(&self.db_path, &db)?;
        Ok(out)
    }

    pub fn cycle_message_alternative(
        &self,
        conv_id: &str,
        msg_id: &str,
        delta: isize,
    ) -> ServiceResult<AikiraMessage> {
        let mut db = self
            .db
            .lock()
            .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
        let conv = db
            .conversations
            .iter_mut()
            .find(|c| c.id == conv_id)
            .ok_or_else(|| ServiceError::NotFound(format!("Conversation {conv_id} not found")))?;
        let msg = conv
            .messages
            .iter_mut()
            .find(|m| m.id == msg_id)
            .ok_or_else(|| ServiceError::NotFound(format!("Message {msg_id} not found")))?;
        msg.cycle_alternative(delta);
        let out = msg.clone();
        conv.updated_at = unix_timestamp_secs();
        Self::save_locked(&self.db_path, &db)?;
        Ok(out)
    }

    /// Streams an assistant reply for `conv_id`, appending a new assistant message (or rerolling the last assistant message if `reroll_last == true`).
    pub fn generate_reply_stream<F>(
        &self,
        conv_id: &str,
        reroll_last: bool,
        cancel: &AtomicBool,
        on_delta: F,
    ) -> ServiceResult<AikiraMessage>
    where
        F: FnMut(&SseDelta),
    {
        let (proxy, openai_messages, target_msg_id) = {
            let db = self
                .db
                .lock()
                .map_err(|_| ServiceError::Io("Aikira mutex poisoned".into()))?;
            let mut conv = db
                .conversations
                .iter()
                .find(|c| c.id == conv_id)
                .cloned()
                .ok_or_else(|| ServiceError::NotFound(format!("Conversation {conv_id} not found")))?;
            let ch = db
                .characters
                .iter()
                .find(|c| c.id == conv.character_id)
                .cloned()
                .ok_or_else(|| ServiceError::NotFound("Conversation character not found".into()))?;
            let persona = conv
                .persona_id
                .as_deref()
                .and_then(|pid| db.personas.iter().find(|p| p.id == pid))
                .or_else(|| db.personas.iter().find(|p| p.is_default))
                .cloned();
            let proxy = conv
                .proxy_id
                .as_deref()
                .and_then(|pid| db.proxies.iter().find(|p| p.id == pid))
                .or_else(|| db.proxies.iter().find(|p| p.is_default))
                .or_else(|| db.proxies.first())
                .cloned()
                .ok_or_else(|| ServiceError::NotFound("No Aikira proxy configured".into()))?;

            let mut target_msg_id = None;
            if reroll_last {
                if let Some(last) = conv.messages.last() {
                    if last.role == "assistant" {
                        target_msg_id = Some(last.id.clone());
                        conv.messages.pop();
                    }
                }
            }
            let prompt_msgs = build_chat_messages(&ch, persona.as_ref(), &conv);
            (proxy, prompt_msgs, target_msg_id)
        };

        let reply_text = stream_chat_completion(&proxy, &openai_messages, cancel, on_delta)?;
        match target_msg_id {
            Some(msg_id) => self.add_alternative_to_message(conv_id, &msg_id, &reply_text),
            None => self.append_message(conv_id, "assistant", &reply_text),
        }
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
    fn template_replacement_is_case_insensitive_and_single_pass() {
        let out = apply_templates(
            "{{char}} greets {{USER}}! ({{Char}} likes {{user}})",
            "Aria",
            "{{char}}",
        );
        // `user_name` literally being `{{char}}` must NOT be expanded recursively.
        assert_eq!(out, "Aria greets {{char}}! (Aria likes {{char}})");
    }

    #[test]
    fn sse_line_parser_handles_comments_deltas_and_done() {
        assert!(parse_sse_line("").unwrap().is_none());
        assert!(parse_sse_line(": ping").unwrap().is_none());

        let d1 = parse_sse_line(r#"data: {"choices":[{"delta":{"content":"Hello "}}]}"#)
            .unwrap()
            .unwrap();
        assert_eq!(d1.content, "Hello ");
        assert!(!d1.done);

        let d2 = parse_sse_line("data: [DONE]").unwrap().unwrap();
        assert!(d2.done);
    }

    #[test]
    fn aikira_crud_reroll_history_and_mock_sse_roundtrip() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();

        let srv = std::thread::spawn(move || {
            for turn in 0..2 {
                let (mut stream, _) = listener.accept().unwrap();
                let req = read_http_request(&mut stream);
                if req.starts_with("GET /v1/models") {
                    let body = r#"{"data":[{"id":"gpt-local"}]}"#;
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                        body.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                } else {
                    let word = if turn == 1 { "First reply!" } else { "Rerolled reply!" };
                    let sse = format!(
                        "data: {{\"choices\":[{{\"delta\":{{\"content\":\"{word}\"}}}}]}}\n\ndata: [DONE]\n\n"
                    );
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{sse}",
                        sse.len()
                    );
                    stream.write_all(resp.as_bytes()).unwrap();
                }
                let _ = stream.flush();
                let _ = stream.shutdown(Shutdown::Both);
            }
        });

        let tmp = std::env::temp_dir().join(format!("qs_aikira_{}.json", std::process::id()));
        let _ = std::fs::remove_file(&tmp);
        let backend = AikiraBackend::open(tmp.clone());

        let ch = backend
            .upsert_character(AikiraCharacter {
                name: "Lyra".into(),
                first_message: "Welcome, {{user}}! I am {{char}}.".into(),
                ..Default::default()
            })
            .unwrap();
        let persona = backend
            .upsert_persona(AikiraPersona {
                name: "Kael".into(),
                is_default: true,
                ..Default::default()
            })
            .unwrap();
        let proxy = backend
            .upsert_proxy(AikiraProxy {
                name: "MockProxy".into(),
                base_url: format!("http://{addr}/v1"),
                model: "gpt-local".into(),
                is_default: true,
                ..Default::default()
            })
            .unwrap();

        let test_res = backend.test_proxy(&proxy.id).unwrap();
        assert!(test_res.ok);
        assert_eq!(test_res.models, vec!["gpt-local"]);

        let conv = backend
            .create_conversation(&ch.id, Some(&persona.id), Some(&proxy.id), None)
            .unwrap();
        assert_eq!(conv.messages[0].content, "Welcome, Kael! I am Lyra.");

        backend.append_message(&conv.id, "user", "Tell me a secret.").unwrap();
        let cancel = AtomicBool::new(false);
        let msg = backend
            .generate_reply_stream(&conv.id, false, &cancel, |_| {})
            .unwrap();
        assert_eq!(msg.content, "First reply!");

        // Reroll in-memory & persisted alternatives
        let rerolled = backend
            .add_alternative_to_message(&conv.id, &msg.id, "Rerolled reply!")
            .unwrap();
        assert_eq!(rerolled.alternatives.len(), 2);
        assert_eq!(rerolled.active_alternative, 1);
        assert_eq!(rerolled.content, "Rerolled reply!");

        let prev = backend
            .cycle_message_alternative(&conv.id, &msg.id, -1)
            .unwrap();
        assert_eq!(prev.active_alternative, 0);
        assert_eq!(prev.content, "First reply!");

        // Reload from disk verifies atomic persistence
        let reopened = AikiraBackend::open(tmp.clone());
        let saved_conv = reopened.get_conversation(&conv.id).unwrap();
        assert_eq!(saved_conv.messages.len(), 3);
        assert_eq!(saved_conv.messages[2].alternatives.len(), 2);

        let _ = srv.join();
        let _ = std::fs::remove_file(&tmp);
    }
}
