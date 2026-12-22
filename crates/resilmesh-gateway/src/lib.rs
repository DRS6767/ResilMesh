//! API 网关（设计文档第 7 章）：OpenAI 兼容的 HTTP/SSE 接口 + 鉴权、配额、限流、过载保护、审计。
//!
//! 路由：
//! - `POST /v1/chat/completions`（`stream: true|false`）
//! - `GET  /v1/models`
//! - `POST /v1/embeddings`、`POST /v1/rerank` → 501（v1 预留）
//! - `GET  /healthz`
//!
//! 本 crate 只依赖标准库与 `serde_json`；HTTP 服务器是一个最小实现（单请求短连接），
//! 用于联调、演示与契约测试。生产版应换成带 QUIC / TLS 的网关层（iroh `resilmesh-api/1`），
//! 但鉴权 / 配额 / 错误体 / 审计逻辑可直接复用 `GatewayState`。

use resilmesh_core::error::{Code, RmError, RmResult};
use resilmesh_crypto::api_key::{new_record, parse_api_key, verify_api_key, ApiKeyRecord, Scope};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub const GATEWAY_MODELS: [&str; 3] = ["resilmesh-qwen3-4b-q4km", "resilmesh-qwen2.5-1.5b-q4km", "resilmesh-mock"];

// ============================== 配置与状态 ==============================

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GatewayConfig {
    /// 最大并发推理请求数（单主控默认 2：1 路交互 + 1 路批量 / 预留）。
    pub max_concurrent: u32,
    /// 单次请求最大 prompt_tokens（超出 400）。
    pub max_prompt_tokens: u32,
    /// 单次请求最大 max_tokens。
    pub max_completion_tokens: u32,
    /// 请求体最大字节数。
    pub max_body_bytes: usize,
}

impl Default for GatewayConfig {
    fn default() -> Self {
        GatewayConfig { max_concurrent: 2, max_prompt_tokens: 12_000, max_completion_tokens: 4096, max_body_bytes: 2 * 1024 * 1024 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyUsage {
    pub window_start_ms: u64,
    pub requests_in_window: u32,
    pub day_start_ms: u64,
    pub tokens_used_today: u64,
    pub total_requests: u64,
    pub total_tokens: u64,
}

impl KeyUsage {
    fn new(now_ms: u64) -> Self {
        KeyUsage { window_start_ms: now_ms, requests_in_window: 0, day_start_ms: now_ms, tokens_used_today: 0, total_requests: 0, total_tokens: 0 }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub ts_ms: u64,
    pub key_id_masked: String,
    pub request_id: String,
    pub endpoint: String,
    pub model: String,
    pub status_code: u16,
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub priority: u8,
    pub latency_ms: u64,
    pub remote: String,
    pub note: String,
}

/// 网关核心状态：API Key 表、用量 / 限流窗口、并发计数、审计日志。
pub struct GatewayState {
    pub config: GatewayConfig,
    keys: BTreeMap<String, ApiKeyRecord>,
    usage: BTreeMap<String, KeyUsage>,
    pub in_flight: u32,
    pub audit: Vec<AuditRecord>,
    request_seq: u64,
    pub offline: bool,
}

impl GatewayState {
    pub fn new(config: GatewayConfig) -> Self {
        GatewayState { config, keys: BTreeMap::new(), usage: BTreeMap::new(), in_flight: 0, audit: Vec::new(), request_seq: 0, offline: false }
    }

    /// 创建新 Key（演示用；生产版由管理面调用并只返回一次明文）。
    pub fn add_key(
        &mut self,
        key_id: &str,
        secret: &str,
        scopes: BTreeSet<Scope>,
        rpm_limit: u32,
        daily_token_limit: u64,
        now_ms: u64,
        label: &str,
    ) -> ApiKeyRecord {
        let rec = new_record(key_id, secret, scopes, rpm_limit, daily_token_limit, now_ms, label);
        self.usage.entry(key_id.to_string()).or_insert_with(|| KeyUsage::new(now_ms));
        self.keys.insert(key_id.to_string(), rec.clone());
        rec
    }

    pub fn insert_record(&mut self, rec: ApiKeyRecord, now_ms: u64) {
        self.usage.entry(rec.key_id.clone()).or_insert_with(|| KeyUsage::new(now_ms));
        self.keys.insert(rec.key_id.clone(), rec);
    }

    pub fn revoke_key(&mut self, key_id: &str) -> bool {
        if let Some(k) = self.keys.get_mut(key_id) {
            k.revoked = true;
            true
        } else {
            false
        }
    }

    pub fn key(&self, key_id: &str) -> Option<&ApiKeyRecord> {
        self.keys.get(key_id)
    }

    /// 校验 `Authorization: Bearer rm_live_...` 并检查 scope。
    pub fn authenticate(&self, auth_header: Option<&str>, required: Scope) -> RmResult<ApiKeyRecord> {
        if self.offline {
            // 离线模式下网关仍可服务局域网（离线模式不是关闭 API，而是禁止外网出口）。
        }
        let header = auth_header.ok_or_else(|| RmError::new(Code::ApiUnauthenticated, "missing Authorization header"))?;
        let token = header.strip_prefix("Bearer ").or_else(|| header.strip_prefix("bearer ")).unwrap_or("").trim();
        if token.is_empty() {
            return Err(RmError::new(Code::ApiUnauthenticated, "missing bearer token"));
        }
        let parsed = parse_api_key(token).ok_or_else(|| RmError::new(Code::ApiUnauthenticated, "malformed API key"))?;
        let rec = self.keys.get(&parsed.key_id).ok_or_else(|| RmError::new(Code::ApiUnauthenticated, "unknown API key"))?;
        if !verify_api_key(&parsed, rec) {
            return Err(RmError::new(Code::ApiUnauthenticated, "invalid API key or revoked"));
        }
        if !rec.scopes.contains(&required) {
            return Err(RmError::new(Code::ApiForbidden, format!("API key lacks scope '{}'", scope_name(required))));
        }
        Ok(rec.clone())
    }

    /// 请求前检查：RPM 窗口、每日 token 配额、并发上限（过载 503）。
    /// 通过后 requests_in_window += 1、in_flight += 1。
    pub fn precheck(&mut self, key_id: &str, now_ms: u64) -> RmResult<KeyUsage> {
        let cfg = self.config.clone();
        if self.in_flight >= cfg.max_concurrent {
            return Err(RmError::new(Code::ApiOverloaded, "too many concurrent inference requests; queue full"));
        }
        let rec = self.keys.get(key_id).ok_or_else(|| RmError::new(Code::ApiUnauthenticated, "unknown key"))?;
        if rec.revoked {
            return Err(RmError::new(Code::ApiUnauthenticated, "key revoked"));
        }
        let rpm = rec.rpm_limit;
        let daily = rec.daily_token_limit;
        let u = self.usage.entry(key_id.to_string()).or_insert_with(|| KeyUsage::new(now_ms));
        if now_ms.saturating_sub(u.window_start_ms) >= 60_000 {
            u.window_start_ms = now_ms;
            u.requests_in_window = 0;
        }
        if now_ms.saturating_sub(u.day_start_ms) >= 86_400_000 {
            u.day_start_ms = now_ms;
            u.tokens_used_today = 0;
        }
        if u.requests_in_window >= rpm {
            return Err(RmError::new(Code::ApiQuotaExceeded, format!("rate limit exceeded: {rpm} requests/min")));
        }
        if u.tokens_used_today >= daily {
            return Err(RmError::new(Code::ApiQuotaExceeded, "daily token quota exhausted"));
        }
        u.requests_in_window += 1;
        u.total_requests += 1;
        self.in_flight += 1;
        Ok(u.clone())
    }

    /// 请求结束：扣减 in_flight 并记录 token 用量。
    pub fn finish(&mut self, key_id: &str, tokens: u32) {
        self.in_flight = self.in_flight.saturating_sub(1);
        if let Some(u) = self.usage.get_mut(key_id) {
            u.tokens_used_today += tokens as u64;
            u.total_tokens += tokens as u64;
        }
    }

    pub fn usage(&self, key_id: &str) -> Option<&KeyUsage> {
        self.usage.get(key_id)
    }

    pub fn next_request_id(&mut self) -> String {
        self.request_seq += 1;
        format!("chatcmpl-rm-{:06}", self.request_seq)
    }

    pub fn push_audit(&mut self, rec: AuditRecord) {
        self.audit.push(rec);
        if self.audit.len() > 10_000 {
            self.audit.remove(0);
        }
    }

    pub fn audit_for(&self, request_id: &str) -> Option<&AuditRecord> {
        self.audit.iter().find(|a| a.request_id == request_id)
    }
}

pub fn scope_name(s: Scope) -> &'static str {
    match s {
        Scope::ChatComplete => "chat.complete",
        Scope::ModelsRead => "models.read",
        Scope::AuditRead => "audit.read",
    }
}

// ============================== OpenAI 兼容数据结构 ==============================

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: String,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatCompletionRequest {
    pub model: String,
    pub messages: Vec<ChatMessage>,
    #[serde(default)]
    pub stream: bool,
    pub max_tokens: Option<u32>,
    pub temperature: Option<f32>,
    pub user: Option<String>,
}

/// 解析并校验 `/v1/chat/completions` 请求体。
pub fn parse_chat_request(body: &[u8], cfg: &GatewayConfig) -> RmResult<ChatCompletionRequest> {
    let v: Value = serde_json::from_slice(body).map_err(|e| RmError::new(Code::InvalidFrame, format!("invalid JSON body: {e}")))?;
    let model = v.get("model").and_then(|m| m.as_str()).unwrap_or("").trim().to_string();
    if model.is_empty() {
        return Err(RmError::new(Code::InvalidFrame, "'model' is required"));
    }
    let arr = v.get("messages").and_then(|m| m.as_array()).ok_or_else(|| RmError::new(Code::InvalidFrame, "'messages' array is required"))?;
    if arr.is_empty() {
        return Err(RmError::new(Code::InvalidFrame, "'messages' must not be empty"));
    }
    let mut messages = Vec::with_capacity(arr.len());
    for (i, m) in arr.iter().enumerate() {
        let role = m.get("role").and_then(|r| r.as_str()).unwrap_or("").to_string();
        if !matches!(role.as_str(), "system" | "user" | "assistant" | "tool") {
            return Err(RmError::new(Code::InvalidFrame, format!("messages[{i}].role is invalid")));
        }
        let content = match m.get("content") {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(parts)) => {
                // 只接受 text part；图片 / 音频 v1 不支持
                let mut s = String::new();
                for p in parts {
                    if p.get("type").and_then(|t| t.as_str()) == Some("text") {
                        if let Some(t) = p.get("text").and_then(|t| t.as_str()) {
                            s.push_str(t);
                        }
                    } else {
                        return Err(RmError::new(Code::InvalidFrame, "only text content parts are supported in v1"));
                    }
                }
                s
            }
            _ => return Err(RmError::new(Code::InvalidFrame, format!("messages[{i}].content is required and must be a string"))),
        };
        messages.push(ChatMessage { role, content });
    }
    let stream = v.get("stream").and_then(|s| s.as_bool()).unwrap_or(false);
    let max_tokens = v.get("max_tokens").and_then(|m| m.as_u64()).map(|m| m as u32);
    if let Some(mt) = max_tokens {
        if mt == 0 || mt > cfg.max_completion_tokens {
            return Err(RmError::new(Code::InvalidFrame, format!("max_tokens must be in 1..={}", cfg.max_completion_tokens)));
        }
    }
    let temperature = v.get("temperature").and_then(|t| t.as_f64()).map(|t| t as f32);
    let user = v.get("user").and_then(|u| u.as_str()).map(|s| s.to_string());
    let req = ChatCompletionRequest { model, messages, stream, max_tokens, temperature, user };
    let prompt_tokens = count_prompt_tokens(&req.messages);
    if prompt_tokens > cfg.max_prompt_tokens {
        return Err(RmError::new(Code::InvalidFrame, format!("prompt too long: {prompt_tokens} tokens > limit {}", cfg.max_prompt_tokens)));
    }
    Ok(req)
}

/// 粗略 token 估算：CJK 字符按 1 token/字，其余按每 4 字符 1 token（仅用于演示 / 配额预检）。
pub fn rough_token_count(s: &str) -> u32 {
    let mut cjk = 0u32;
    let mut other = 0u32;
    for ch in s.chars() {
        if ('\u{4E00}'..='\u{9FFF}').contains(&ch) || ('\u{3400}'..='\u{4DBF}').contains(&ch) {
            cjk += 1;
        } else {
            other += 1;
        }
    }
    cjk + (other + 3) / 4 + if cjk > 0 || other > 0 { 4 } else { 0 }
}

pub fn count_prompt_tokens(messages: &[ChatMessage]) -> u32 {
    messages.iter().map(|m| rough_token_count(&m.role) + rough_token_count(&m.content) + 4).sum()
}

/// 第 N 个推理 token 的估算耗时（ms），用于仿真 / 演示（不用于真实推理）。
pub fn simulated_tok_ms(node_tok_per_sec: f64) -> f64 {
    if node_tok_per_sec <= 0.0 {
        return 1000.0;
    }
    1000.0 / node_tok_per_sec
}

/// 模拟推理：生成确定性回复（不加载任何模型权重，仅用于演示 / 联调）。
pub fn mock_reply(model: &str, messages: &[ChatMessage]) -> String {
    let last_user = messages.iter().rev().find(|m| m.role == "user").map(|m| m.content.as_str()).unwrap_or("");
    let mut brief: String = last_user.chars().take(48).collect();
    if last_user.chars().count() > 48 {
        brief.push('…');
    }
    format!(
        "【ResilMesh 离线模拟推理 · {model}】已收到：「{brief}」。当前尚未加载真实 GGUF 模型权重，本回复由网关内置模拟器生成，用于接口联调与压力测试；加载本地模型并完成流水线分片后，将由 llama.cpp RPC 集群返回真实推理结果。"
    )
}

/// 非流式响应体（OpenAI 兼容）。
pub fn build_chat_response(id: &str, model: &str, content: &str, prompt_tokens: u32, completion_tokens: u32, created: u64) -> Value {
    json!({
        "id": id,
        "object": "chat.completion",
        "created": created,
        "model": model,
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": content},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens, "total_tokens": prompt_tokens + completion_tokens}
    })
}

/// 流式响应的单个 SSE 事件（`data: {...}\n\n`）。
pub fn build_sse_chunk(id: &str, model: &str, delta: &str, finish_reason: Option<&str>, created: u64, usage: Option<(u32, u32)>) -> String {
    let mut v = json!({
        "id": id,
        "object": "chat.completion.chunk",
        "created": created,
        "model": model,
        "choices": [{"index": 0, "delta": {"content": delta}, "finish_reason": finish_reason}]
    });
    if let Some((p, c)) = usage {
        v["usage"] = json!({"prompt_tokens": p, "completion_tokens": c, "total_tokens": p + c});
    }
    format!("data: {}\n\n", v)
}

/// 将回复切分为流式 delta（每块 2 个字符，保证中文不被截断）。
pub fn split_sse_pieces(reply: &str) -> Vec<String> {
    let chars: Vec<char> = reply.chars().collect();
    chars.chunks(2).map(|c| c.iter().collect::<String>()).collect()
}

/// 模型列表响应体。
pub fn build_models_response() -> Value {
    let data: Vec<Value> = GATEWAY_MODELS
        .iter()
        .map(|m| {
            json!({
                "id": m,
                "object": "model",
                "created": 1_790_000_000u64,
                "owned_by": "resilmesh",
                "resilmesh": {"runtime": if *m == "resilmesh-mock" { "mock" } else { "llama.cpp-rpc" }}
            })
        })
        .collect();
    json!({"object": "list", "data": data})
}

/// OpenAI 风格错误体。
pub fn error_body(err: &RmError) -> Value {
    let (etype, code_name) = match err.code {
        Code::ApiUnauthenticated | Code::ApiForbidden => ("authentication_error", err.code.name()),
        Code::ApiQuotaExceeded | Code::RateLimited => ("rate_limit_error", err.code.name()),
        Code::ApiOverloaded | Code::AiUnavailable | Code::InferPaused => ("server_error", err.code.name()),
        Code::InvalidFrame | Code::MessageRejected => ("invalid_request_error", err.code.name()),
        _ => ("server_error", err.code.name()),
    };
    json!({
        "error": {
            "message": err.message,
            "type": etype,
            "param": Value::Null,
            "code": code_name,
            "resilmesh_code": format!("0x{:04X}", err.code.as_u32())
        }
    })
}

// ============================== 最小 HTTP 服务器 ==============================

struct HttpRequest {
    method: String,
    path: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Option<HttpRequest> {
    stream.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    let mut reader = BufReader::new(stream.try_clone().ok()?);
    let mut request_line = String::new();
    if reader.read_line(&mut request_line).ok()? == 0 {
        return None;
    }
    let mut parts = request_line.trim_end().split(' ');
    let method = parts.next()?.to_string();
    let path = parts.next()?.split('?').next()?.to_string();
    let mut headers = BTreeMap::new();
    let mut content_length: usize = 0;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).ok()? == 0 {
            break;
        }
        let line = line.trim_end().to_string();
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim().to_string();
            if k == "content-length" {
                content_length = v.parse().unwrap_or(0);
            }
            headers.insert(k, v);
        }
    }
    if content_length > 4 * 1024 * 1024 {
        return None;
    }
    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader.read_exact(&mut body).ok()?;
    }
    Some(HttpRequest { method, path, headers, body })
}

fn write_response(stream: &mut TcpStream, status: u16, reason: &str, content_type: &str, body: &[u8], extra_headers: &[(&str, &str)]) {
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\nX-ResilMesh-Protocol: resilmesh-api/1\r\n",
        body.len()
    );
    for (k, v) in extra_headers {
        head.push_str(&format!("{k}: {v}\r\n"));
    }
    head.push_str("\r\n");
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_connection(stream: TcpStream, state: Arc<Mutex<GatewayState>>, remote: String, now_ms_override: Option<u64>) {
    let mut stream = stream;
    let req = match read_http_request(&mut stream) {
        Some(r) => r,
        None => return,
    };
    let now_ms = now_ms_override.unwrap_or_else(|| std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0));
    let auth = req.headers.get("authorization").cloned();
    let (status, reason, body): (u16, &str, Value) = match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/healthz") => (200, "OK", json!({"status": "ok", "service": "resilmesh-gateway", "version": "0.1.0"})),
        ("GET", "/v1/models") => {
            let st = state.lock().unwrap();
            match st.authenticate(auth.as_deref(), Scope::ModelsRead) {
                Ok(_) => (200, "OK", build_models_response()),
                Err(e) => (e.code.http_status(), "Unauthorized", error_body(&e)),
            }
        }
        ("POST", "/v1/embeddings") | ("POST", "/v1/rerank") => (501, "Not Implemented", error_body(&RmError::new(Code::NoEngine, "endpoint reserved for v1.1 (embeddings / rerank not implemented)"))),
        ("POST", "/v1/chat/completions") => handle_chat(&mut stream, &req, auth.as_deref(), &state, &remote, now_ms),
        _ => (404, "Not Found", error_body(&RmError::new(Code::RoomNotFound, "unknown endpoint"))),
    };
    if status != 0 {
        let bytes = serde_json::to_vec(&body).unwrap_or_else(|_| b"{}".to_vec());
        write_response(&mut stream, status, reason, "application/json; charset=utf-8", &bytes, &[]);
    }
}

fn handle_chat(stream: &mut TcpStream, req: &HttpRequest, auth: Option<&str>, state: &Arc<Mutex<GatewayState>>, remote: &str, now_ms: u64) -> (u16, &'static str, Value) {
    let mut st = state.lock().unwrap();
    let cfg = st.config.clone();
    let rec = match st.authenticate(auth, Scope::ChatComplete) {
        Ok(r) => r,
        Err(e) => {
            let status = e.code.http_status();
            let masked = auth
                .and_then(|h| h.trim().strip_prefix("Bearer ").or_else(|| h.trim().strip_prefix("bearer ")))
                .and_then(parse_api_key)
                .map(|p| resilmesh_crypto::api_key::mask_key_id(&p.key_id))
                .unwrap_or_else(|| "unknown".to_string());
            st.push_audit(AuditRecord {
                ts_ms: now_ms, key_id_masked: masked, request_id: "auth-failed".into(),
                endpoint: "/v1/chat/completions".into(), model: "".into(), status_code: status, prompt_tokens: 0, completion_tokens: 0,
                priority: 3, latency_ms: 0, remote: remote.to_string(), note: e.code.name().to_string(),
            });
            return (status, if status == 403 { "Forbidden" } else { "Unauthorized" }, error_body(&e));
        }
    };
    let parsed = match parse_chat_request(&req.body, &cfg) {
        Ok(p) => p,
        Err(e) => {
            let status = e.code.http_status();
            st.push_audit(AuditRecord {
                ts_ms: now_ms, key_id_masked: resilmesh_crypto::api_key::mask_key_id(&rec.key_id), request_id: "invalid".into(),
                endpoint: "/v1/chat/completions".into(), model: "".into(), status_code: status, prompt_tokens: 0, completion_tokens: 0,
                priority: 3, latency_ms: 0, remote: remote.to_string(), note: format!("bad request: {}", e.message),
            });
            return (status, "Bad Request", error_body(&e));
        }
    };
    let prompt_tokens = count_prompt_tokens(&parsed.messages);
    if let Err(e) = st.precheck(&rec.key_id, now_ms) {
        let status = e.code.http_status();
        st.push_audit(AuditRecord {
            ts_ms: now_ms, key_id_masked: resilmesh_crypto::api_key::mask_key_id(&rec.key_id), request_id: "rejected".into(),
            endpoint: "/v1/chat/completions".into(), model: parsed.model.clone(), status_code: status, prompt_tokens, completion_tokens: 0,
            priority: 3, latency_ms: 0, remote: remote.to_string(), note: e.code.name().to_string(),
        });
        return (status, if status == 429 { "Too Many Requests" } else { "Service Unavailable" }, error_body(&e));
    }
    let request_id = st.next_request_id();
    let model_known = GATEWAY_MODELS.contains(&parsed.model.as_str());
    if !model_known {
        st.finish(&rec.key_id, 0);
        let e = RmError::new(Code::ModelNotFound, format!("model '{}' is not loaded; see GET /v1/models", parsed.model));
        return (404, "Not Found", error_body(&e));
    }
    let reply = mock_reply(&parsed.model, &parsed.messages);
    let completion_tokens = rough_token_count(&reply);
    let created = now_ms / 1000;
    let key_id = rec.key_id.clone();

    if !parsed.stream {
        let body = build_chat_response(&request_id, &parsed.model, &reply, prompt_tokens, completion_tokens, created);
        st.finish(&key_id, completion_tokens);
        st.push_audit(AuditRecord {
            ts_ms: now_ms, key_id_masked: resilmesh_crypto::api_key::mask_key_id(&key_id), request_id: request_id.clone(),
            endpoint: "/v1/chat/completions".into(), model: parsed.model.clone(), status_code: 200, prompt_tokens, completion_tokens,
            priority: 3, latency_ms: 0, remote: remote.to_string(), note: "mock completion (stream=false)".into(),
        });
        return (200, "OK", body);
    }

    // 流式：先释放锁再写 SSE
    drop(st);
    let head = "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream; charset=utf-8\r\nCache-Control: no-cache\r\nConnection: close\r\nX-ResilMesh-Protocol: resilmesh-api/1\r\n\r\n";
    if stream.write_all(head.as_bytes()).is_err() {
        let mut st = state.lock().unwrap();
        st.finish(&key_id, 0);
        return (0, "", Value::Null);
    }
    let _ = stream.flush();
    for piece in split_sse_pieces(&reply) {
        let chunk = build_sse_chunk(&request_id, &parsed.model, &piece, None, created, None);
        if stream.write_all(chunk.as_bytes()).is_err() {
            break;
        }
        let _ = stream.flush();
        std::thread::sleep(Duration::from_millis(2));
    }
    let final_chunk = build_sse_chunk(&request_id, &parsed.model, "", Some("stop"), created, Some((prompt_tokens, completion_tokens)));
    let _ = stream.write_all(final_chunk.as_bytes());
    let _ = stream.write_all(b"data: [DONE]\n\n");
    let _ = stream.flush();

    let mut st = state.lock().unwrap();
    st.finish(&key_id, completion_tokens);
    st.push_audit(AuditRecord {
        ts_ms: now_ms, key_id_masked: resilmesh_crypto::api_key::mask_key_id(&key_id), request_id: request_id.clone(),
        endpoint: "/v1/chat/completions".into(), model: parsed.model.clone(), status_code: 200, prompt_tokens, completion_tokens,
        priority: 3, latency_ms: 0, remote: remote.to_string(), note: "mock completion (stream=true)".into(),
    });
    (0, "", Value::Null)
}

/// 启动最小 HTTP 网关。`shutdown` 置 true 后循环退出（用于测试 / 优雅停止）。
pub fn serve(addr: &str, state: Arc<Mutex<GatewayState>>, shutdown: Arc<AtomicBool>, now_ms_override: Option<u64>) -> std::io::Result<()> {
    let listener = TcpListener::bind(addr)?;
    listener.set_nonblocking(true)?;
    loop {
        if shutdown.load(Ordering::SeqCst) {
            break;
        }
        match listener.accept() {
            Ok((stream, peer)) => {
                let st = Arc::clone(&state);
                let remote = peer.to_string();
                std::thread::spawn(move || handle_connection(stream, st, remote, now_ms_override));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(15));
            }
            Err(_) => break,
        }
    }
    Ok(())
}

/// 端口探测辅助：绑定 0 端口返回实际地址（测试用）。
pub fn bind_ephemeral() -> std::io::Result<(TcpListener, String)> {
    let l = TcpListener::bind("127.0.0.1:0")?;
    let addr = l.local_addr()?.to_string();
    Ok((l, addr))
}

#[cfg(test)]
mod tests {
    use super::*;
    use resilmesh_crypto::api_key::generate_api_key;

    fn chat_scopes() -> BTreeSet<Scope> {
        BTreeSet::from([Scope::ChatComplete, Scope::ModelsRead])
    }

    fn state_with_key() -> (GatewayState, String) {
        let (mat, _rec) = generate_api_key();
        let mut st = GatewayState::new(GatewayConfig::default());
        st.add_key(&mat.key_id, &mat.secret, chat_scopes(), 3, 100_000, 1_000, "test");
        (st, mat.plaintext)
    }

    #[test]
    fn parse_valid_request_and_reject_malformed() {
        let cfg = GatewayConfig::default();
        let body = r#"{"model":"resilmesh-mock","messages":[{"role":"user","content":"A栋有人被困"}],"stream":true,"max_tokens":128}"#;
        let req = parse_chat_request(body.as_bytes(), &cfg).unwrap();
        assert_eq!(req.model, "resilmesh-mock");
        assert!(req.stream);
        assert_eq!(req.messages.len(), 1);
        assert!(parse_chat_request(br#"{"messages":[]}"#, &cfg).is_err());
        assert!(parse_chat_request(br#"{"model":"m","messages":[{"role":"hacker","content":"x"}]}"#, &cfg).is_err());
        assert!(parse_chat_request(br#"{"model":"m","messages":[{"role":"user","content":"x"}],"max_tokens":0}"#, &cfg).is_err());
        assert!(parse_chat_request(br#"{"model":"m","messages":[{"role":"user","content":[{"type":"image_url","image_url":{"url":"x"}}]}]}"#, &cfg).is_err());
        assert!(parse_chat_request(br#"{"model":"m","messages":[{"role":"user","content":[{"type":"text","text":"hi"}]}]}"#, &cfg).is_ok());
    }

    #[test]
    fn authenticate_checks_format_scope_and_revocation() {
        let (mut st, key) = state_with_key();
        let header = format!("Bearer {key}");
        assert!(st.authenticate(Some(&header), Scope::ChatComplete).is_ok());
        assert_eq!(st.authenticate(Some(&header), Scope::AuditRead).unwrap_err().code, Code::ApiForbidden);
        assert_eq!(st.authenticate(None, Scope::ChatComplete).unwrap_err().code, Code::ApiUnauthenticated);
        assert_eq!(st.authenticate(Some("Bearer sk-nope"), Scope::ChatComplete).unwrap_err().code, Code::ApiUnauthenticated);
        let parsed = parse_api_key(&key).unwrap();
        st.revoke_key(&parsed.key_id);
        assert_eq!(st.authenticate(Some(&header), Scope::ChatComplete).unwrap_err().code, Code::ApiUnauthenticated);
    }

    #[test]
    fn rpm_limit_and_window_reset() {
        let (mut st, key) = state_with_key();
        let parsed = parse_api_key(&key).unwrap();
        let id = parsed.key_id.clone();
        for i in 0..3 {
            let u = st.precheck(&id, 1_000 + i).unwrap();
            assert_eq!(u.requests_in_window, i as u32 + 1);
            st.finish(&id, 10);
        }
        let e = st.precheck(&id, 1_500).unwrap_err();
        assert_eq!(e.code, Code::ApiQuotaExceeded);
        assert_eq!(e.code.http_status(), 429);
        // 60 秒后窗口重置
        st.precheck(&id, 61_001).unwrap();
        st.finish(&id, 10);
    }

    #[test]
    fn daily_token_quota_and_overload() {
        let (mat, _) = generate_api_key();
        let mut st = GatewayState::new(GatewayConfig { max_concurrent: 1, ..Default::default() });
        st.add_key(&mat.key_id, &mat.secret, chat_scopes(), 100, 50, 1_000, "tiny");
        st.precheck(&mat.key_id, 1_100).unwrap();
        // 并发已满 → 503
        let e = st.precheck(&mat.key_id, 1_101).unwrap_err();
        assert_eq!(e.code, Code::ApiOverloaded);
        assert_eq!(e.code.http_status(), 503);
        st.finish(&mat.key_id, 60); // 超过 50 token 日配额
        let e = st.precheck(&mat.key_id, 2_000).unwrap_err();
        assert_eq!(e.code, Code::ApiQuotaExceeded);
        assert!(e.message.contains("token quota"));
    }

    #[test]
    fn mock_reply_is_deterministic_and_split_sse_is_safe_for_chinese() {
        let msgs = vec![ChatMessage { role: "user".into(), content: "A 栋 3 单元 2 人被困缺水".into() }];
        let a = mock_reply("resilmesh-mock", &msgs);
        let b = mock_reply("resilmesh-mock", &msgs);
        assert_eq!(a, b);
        assert!(a.contains("A 栋 3 单元"));
        let pieces = split_sse_pieces(&a);
        assert_eq!(pieces.concat(), a);
        assert!(pieces.iter().all(|p| p.chars().count() <= 2));
        let chunk = build_sse_chunk("id", "m", &pieces[0], None, 1, None);
        assert!(chunk.starts_with("data: {"));
        assert!(chunk.ends_with("\n\n"));
        let v: Value = serde_json::from_str(chunk.trim_start_matches("data: ").trim()).unwrap();
        assert_eq!(v["choices"][0]["delta"]["content"], pieces[0]);
    }

    #[test]
    fn error_body_matches_openai_shape() {
        let e = RmError::new(Code::ApiUnauthenticated, "missing Authorization header");
        let v = error_body(&e);
        assert_eq!(v["error"]["code"], "api_unauthorized");
        assert_eq!(v["error"]["type"], "authentication_error");
        assert_eq!(v["error"]["resilmesh_code"], "0x5001");
        assert!(v["error"]["message"].as_str().unwrap().contains("Authorization"));
    }

    fn http_request(addr: &str, raw: &str) -> String {
        let mut s = TcpStream::connect(addr).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
        s.write_all(raw.as_bytes()).unwrap();
        let mut out = String::new();
        let mut buf = [0u8; 4096];
        loop {
            match s.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => out.push_str(&String::from_utf8_lossy(&buf[..n])),
                Err(_) => break,
            }
        }
        out
    }

    #[test]
    fn http_end_to_end_non_streaming_and_auth_errors() {
        let (mat, _) = generate_api_key();
        let st = Arc::new(Mutex::new(GatewayState::new(GatewayConfig::default())));
        {
            let mut g = st.lock().unwrap();
            g.add_key(&mat.key_id, &mat.secret, chat_scopes(), 10, 100_000, 1_000, "e2e");
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        let shutdown = Arc::new(AtomicBool::new(false));
        {
            let st2 = Arc::clone(&st);
            let sd2 = Arc::clone(&shutdown);
            let a2 = addr.clone();
            std::thread::spawn(move || {
                serve(&a2, st2, sd2, Some(1_700_000_000_000)).unwrap();
            });
        }
        // 等服务器就绪
        for _ in 0..50 {
            if TcpStream::connect(&addr).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        // healthz
        let resp = http_request(&addr, "GET /healthz HTTP/1.1\r\nHost: x\r\n\r\n");
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains("\"status\":\"ok\""));
        // 无 Key → 401
        let body = r#"{"model":"resilmesh-mock","messages":[{"role":"user","content":"你好"}]}"#;
        let raw = format!("POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}", body.len(), body);
        let resp = http_request(&addr, &raw);
        assert!(resp.starts_with("HTTP/1.1 401"), "{resp}");
        assert!(resp.contains("api_unauthorized"));
        // 合法 Key → 200 + OpenAI 结构
        let raw = format!(
            "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            mat.plaintext, body.len(), body
        );
        let resp = http_request(&addr, &raw);
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains("\"object\":\"chat.completion\""));
        assert!(resp.contains("resilmesh-mock"));
        assert!(resp.contains("\"usage\""));
        // GET /v1/models
        let raw = format!("GET /v1/models HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\n\r\n", mat.plaintext);
        let resp = http_request(&addr, &raw);
        assert!(resp.starts_with("HTTP/1.1 200 OK"));
        assert!(resp.contains("resilmesh-qwen3-4b-q4km"));
        // 预留端点 → 501
        let raw = format!("POST /v1/embeddings HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Length: 2\r\n\r\n{{}}", mat.plaintext);
        let resp = http_request(&addr, &raw);
        assert!(resp.starts_with("HTTP/1.1 501"), "{resp}");
        // 审计记录
        let g = st.lock().unwrap();
        assert!(g.audit.iter().any(|a| a.status_code == 200 && a.endpoint == "/v1/chat/completions"));
        assert!(g.audit.iter().any(|a| a.status_code == 401));
        assert_eq!(g.in_flight, 0);
        shutdown.store(true, Ordering::SeqCst);
    }

    #[test]
    fn http_streaming_sse_works() {
        let (mat, _) = generate_api_key();
        let st = Arc::new(Mutex::new(GatewayState::new(GatewayConfig::default())));
        {
            let mut g = st.lock().unwrap();
            g.add_key(&mat.key_id, &mat.secret, chat_scopes(), 10, 100_000, 1_000, "sse");
        }
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap().to_string();
        drop(listener);
        let shutdown = Arc::new(AtomicBool::new(false));
        {
            let st2 = Arc::clone(&st);
            let sd2 = Arc::clone(&shutdown);
            let a2 = addr.clone();
            std::thread::spawn(move || {
                serve(&a2, st2, sd2, Some(1_700_000_000_000)).unwrap();
            });
        }
        for _ in 0..50 {
            if TcpStream::connect(&addr).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let body = r#"{"model":"resilmesh-mock","messages":[{"role":"user","content":"测试流式"}],"stream":true}"#;
        let raw = format!(
            "POST /v1/chat/completions HTTP/1.1\r\nHost: x\r\nAuthorization: Bearer {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{}",
            mat.plaintext, body.len(), body
        );
        let resp = http_request(&addr, &raw);
        assert!(resp.starts_with("HTTP/1.1 200 OK"), "{resp}");
        assert!(resp.contains("Content-Type: text/event-stream"));
        assert!(resp.contains("chat.completion.chunk"));
        assert!(resp.contains("data: [DONE]"));
        assert!(resp.contains("\"finish_reason\":\"stop\""));
        shutdown.store(true, Ordering::SeqCst);
    }
}