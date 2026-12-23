//! Talking to the AI service the person chose. Two kinds of web API cover every provider:
//! Anthropic's Messages API (Claude) and the OpenAI Chat Completions API, which OpenAI,
//! Google Gemini, xAI Grok, OpenRouter, Ollama, LM Studio and many others accept. Replies
//! are streamed, so the words appear as the AI writes them.
use super::attachments::{Attachment, Content};
use anyhow::{Context, Result, bail};
use serde_json::{Map, Value, json};
use std::{
    io::{BufRead, BufReader},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

/// The web API a provider speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wire {
    Anthropic,
    OpenAi,
}

/// Where and how to reach one AI model.
#[derive(Clone, Debug)]
pub struct Endpoint {
    pub wire: Wire,
    /// For Anthropic the address without `/v1`; for the others the address ending in `/v1`
    /// (or the provider's equivalent).
    pub base_url: String,
    pub api_key: Option<String>,
    pub model: String,
}

/// A tool the AI may call.
#[derive(Clone, Debug)]
pub struct ToolDef {
    pub name: String,
    pub description: String,
    pub schema: Value,
}

/// A tool call the AI asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Call {
    pub id: String,
    pub name: String,
    pub args: Map<String, Value>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToolResult {
    pub id: String,
    pub name: String,
    pub content: String,
    pub is_error: bool,
}

/// One turn of the conversation. Assistant turns keep the provider's own message, which
/// is sent back unchanged (it can carry reasoning the provider needs to see again).
#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    User {
        text: String,
        attachments: Vec<Attachment>,
    },
    Assistant {
        raw: Value,
        text: String,
        calls: Vec<Call>,
    },
    Results(Vec<ToolResult>),
}

const ANTHROPIC_VERSION: &str = "2026-10-21";
const MAX_TOKENS: u32 = 16000;

// ring needs only a C compiler on every platform we build for (aws-lc also needs CMake
// and NASM on Windows); TLS 1.3 with classic key exchange is what the AI services accept.
#[allow(deprecated)]
pub(crate) fn agent() -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .unversioned_rustls_crypto_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .http_status_as_error(false)
        .timeout_connect(Some(Duration::from_secs(20)))
        .timeout_recv_response(Some(Duration::from_secs(300)))
        .user_agent(concat!("ThermalPrint/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

pub(crate) fn url(base: &str, path: &str) -> String {
    format!("{}/{}", base.trim().trim_end_matches('/'), path)
}

pub(crate) fn with_auth<B>(
    endpoint: &Endpoint,
    request: ureq::RequestBuilder<B>,
) -> ureq::RequestBuilder<B> {
    let key = endpoint
        .api_key
        .as_deref()
        .map(str::trim)
        .filter(|k| !k.is_empty());
    match endpoint.wire {
        Wire::Anthropic => {
            let request = request.header("anthropic-version", ANTHROPIC_VERSION);
            match key {
                Some(key) => request.header("x-api-key", key),
                None => request,
            }
        }
        Wire::OpenAi => match key {
            Some(key) => request.header("Authorization", &format!("Bearer {key}")),
            None => request,
        },
    }
}

/// A request the AI service turned down, with its HTTP status, so the interface can
/// explain it in plain words.
#[derive(Debug)]
pub struct ServiceError {
    pub status: u16,
    pub message: String,
}

impl std::fmt::Display for ServiceError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "The AI service answered {}: {}",
            self.status, self.message
        )
    }
}

impl std::error::Error for ServiceError {}

/// The provider's own explanation of a failed request, or the start of its answer.
pub(crate) fn failure(status: u16, body: &str) -> anyhow::Error {
    let parsed: Option<Value> = serde_json::from_str(body).ok();
    let message = parsed
        .as_ref()
        .and_then(|v| {
            v.pointer("/error/message")
                .or_else(|| v.get("message"))
                .or_else(|| v.get("error"))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| body.chars().take(300).collect());
    anyhow::Error::new(ServiceError {
        status,
        message: message.trim().to_owned(),
    })
}

/// A connection that never reached the AI service.
#[derive(Debug)]
pub struct Unreachable {
    pub address: String,
    pub detail: String,
}

impl std::fmt::Display for Unreachable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Cannot reach {}: {}", self.address, self.detail)
    }
}

impl std::error::Error for Unreachable {}

pub(crate) fn unreachable(endpoint: &Endpoint, error: ureq::Error) -> anyhow::Error {
    anyhow::Error::new(Unreachable {
        address: endpoint.base_url.clone(),
        detail: error.to_string(),
    })
}

/// The models the provider offers, for the model picker. Also used by Test connection,
/// because listing models checks the address and key without spending tokens.
pub fn list_models(endpoint: &Endpoint) -> Result<Vec<String>> {
    let path = match endpoint.wire {
        Wire::Anthropic => "v1/models?limit=1000",
        Wire::OpenAi => "models",
    };
    let mut response = with_auth(endpoint, agent().get(&url(&endpoint.base_url, path)))
        .call()
        .map_err(|e| unreachable(endpoint, e))?;
    let status = response.status().as_u16();
    let body = response.body_mut().read_to_string().unwrap_or_default();
    if status != 200 {
        return Err(failure(status, &body));
    }
    let value: Value =
        serde_json::from_str(&body).context("The AI service sent an unreadable model list")?;
    let list = value
        .get("data")
        .or_else(|| value.get("models"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut models: Vec<String> = list
        .iter()
        .filter_map(|m| {
            m.get("id")
                .or_else(|| m.get("name"))
                .and_then(Value::as_str)
                .map(|id| id.trim_start_matches("models/").to_owned())
        })
        .collect();
    models.sort();
    models.dedup();
    Ok(models)
}

fn anthropic_body(endpoint: &Endpoint, system: &str, tools: &[ToolDef], history: &[Msg]) -> Value {
    let mut messages = Vec::new();
    for msg in history {
        match msg {
            Msg::User { text, attachments } => {
                messages.push(json!({"role": "user", "content": anthropic_user(text, attachments)}))
            }
            Msg::Assistant { raw, text, calls } => {
                let content = if raw.is_array() {
                    raw.clone()
                } else {
                    let mut blocks = Vec::new();
                    if !text.is_empty() {
                        blocks.push(json!({"type": "text", "text": text}));
                    }
                    for call in calls {
                        blocks.push(json!({"type": "tool_use", "id": call.id, "name": call.name, "input": call.args}));
                    }
                    Value::Array(blocks)
                };
                messages.push(json!({"role": "assistant", "content": content}));
            }
            Msg::Results(results) => {
                let blocks: Vec<Value> = results
                    .iter()
                    .map(|r| json!({"type": "tool_result", "tool_use_id": r.id, "content": r.content, "is_error": r.is_error}))
                    .collect();
                messages.push(json!({"role": "user", "content": blocks}));
            }
        }
    }
    let tools: Vec<Value> = tools
        .iter()
        .map(|t| json!({"name": t.name, "description": t.description, "input_schema": t.schema}))
        .collect();
    json!({
        "model": endpoint.model,
        "max_tokens": MAX_TOKENS,
        "system": system,
        "messages": messages,
        "tools": tools,
        "stream": true,
    })
}

fn file_text(name: &str, text: &str) -> String {
    format!("Attached file {name}:\n```\n{text}\n```")
}

fn anthropic_user(text: &str, attachments: &[Attachment]) -> Value {
    if attachments.is_empty() {
        return json!(text);
    }
    let mut blocks = Vec::new();
    for file in attachments {
        blocks.push(match &file.content {
            Content::Image { media_type, base64 } => {
                json!({"type": "image", "source": {"type": "base64", "media_type": media_type, "data": base64}})
            }
            Content::Pdf { base64, .. } => {
                json!({"type": "document", "title": file.name, "source": {"type": "base64", "media_type": "application/pdf", "data": base64}})
            }
            Content::Text(content) => json!({"type": "text", "text": file_text(&file.name, content)}),
        });
    }
    blocks.push(json!({"type": "text", "text": text}));
    Value::Array(blocks)
}

fn openai_user(text: &str, attachments: &[Attachment]) -> Value {
    if attachments.is_empty() {
        return json!(text);
    }
    let image = |media_type: &str, data: &str| json!({"type": "image_url", "image_url": {"url": format!("data:{media_type};base64,{data}")}});
    let mut parts = Vec::new();
    for file in attachments {
        match &file.content {
            Content::Image { media_type, base64 } => parts.push(image(media_type, base64)),
            Content::Pdf {
                text: content,
                first_page_png,
                ..
            } => {
                parts.push(json!({"type": "text", "text": file_text(&file.name, content)}));
                if let Some(png) = first_page_png {
                    parts.push(image("image/png", png));
                }
            }
            Content::Text(content) => {
                parts.push(json!({"type": "text", "text": file_text(&file.name, content)}))
            }
        }
    }
    parts.push(json!({"type": "text", "text": text}));
    Value::Array(parts)
}

fn openai_body(endpoint: &Endpoint, system: &str, tools: &[ToolDef], history: &[Msg]) -> Value {
    let mut messages = vec![json!({"role": "system", "content": system})];
    for msg in history {
        match msg {
            Msg::User { text, attachments } => {
                messages.push(json!({"role": "user", "content": openai_user(text, attachments)}))
            }
            Msg::Assistant { raw, text, calls } => {
                if raw.is_object() {
                    messages.push(raw.clone());
                } else {
                    messages.push(openai_assistant(text, calls, &[]));
                }
            }
            Msg::Results(results) => {
                for r in results {
                    messages
                        .push(json!({"role": "tool", "tool_call_id": r.id, "content": r.content}));
                }
            }
        }
    }
    let tools: Vec<Value> = tools
        .iter()
        .map(|t| json!({"type": "function", "function": {"name": t.name, "description": t.description, "parameters": t.schema}}))
        .collect();
    json!({
        "model": endpoint.model,
        "messages": messages,
        "tools": tools,
        "stream": true,
    })
}

fn openai_assistant(text: &str, calls: &[Call], extras: &[Map<String, Value>]) -> Value {
    let mut message = json!({"role": "assistant", "content": if text.is_empty() { Value::Null } else { json!(text) }});
    if !calls.is_empty() {
        let list: Vec<Value> = calls
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let mut call = json!({
                    "id": c.id,
                    "type": "function",
                    "function": {"name": c.name, "arguments": Value::Object(c.args.clone()).to_string()},
                });
                // Anything else the provider attached to the call (Gemini's thought
                // signature, for one) goes back as it came.
                if let (Some(extra), Some(map)) = (extras.get(i), call.as_object_mut()) {
                    for (k, v) in extra {
                        map.entry(k.clone()).or_insert_with(|| v.clone());
                    }
                }
                call
            })
            .collect();
        message["tool_calls"] = Value::Array(list);
    }
    message
}

/// Reads a server-sent event stream, calling `each` with every `data:` payload.
fn read_events(
    reader: impl std::io::Read,
    stop: &AtomicBool,
    mut each: impl FnMut(&str) -> Result<bool>,
) -> Result<()> {
    let reader = BufReader::new(reader);
    for line in reader.lines() {
        if stop.load(Ordering::Relaxed) {
            bail!("Stopped");
        }
        let line = line.context("The connection to the AI service was interrupted")?;
        if let Some(data) = line.strip_prefix("data:") {
            let data = data.trim();
            if data == "[DONE]" {
                break;
            }
            if !data.is_empty() && !each(data)? {
                break;
            }
        }
    }
    Ok(())
}

fn parse_args(text: &str) -> Result<Map<String, Value>> {
    if text.trim().is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_str::<Value>(text) {
        Ok(Value::Object(map)) => Ok(map),
        _ => bail!("The AI sent tool arguments that are not valid JSON"),
    }
}

/// Ask the model for its next turn. `on_text` receives the reply as it is written.
pub fn chat(
    endpoint: &Endpoint,
    system: &str,
    tools: &[ToolDef],
    history: &[Msg],
    on_text: &mut dyn FnMut(&str),
    stop: &AtomicBool,
) -> Result<Msg> {
    let (path, body) = match endpoint.wire {
        Wire::Anthropic => (
            "v1/messages",
            anthropic_body(endpoint, system, tools, history),
        ),
        Wire::OpenAi => (
            "chat/completions",
            openai_body(endpoint, system, tools, history),
        ),
    };
    let mut response = with_auth(endpoint, agent().post(&url(&endpoint.base_url, path)))
        .header("Accept", "text/event-stream")
        .send_json(&body)
        .map_err(|e| unreachable(endpoint, e))?;
    let status = response.status().as_u16();
    if status != 200 {
        let body = response.body_mut().read_to_string().unwrap_or_default();
        return Err(failure(status, &body));
    }
    let reader = response.body_mut().as_reader();
    match endpoint.wire {
        Wire::Anthropic => read_anthropic(reader, on_text, stop),
        Wire::OpenAi => read_openai(reader, on_text, stop),
    }
}

fn read_anthropic(
    reader: impl std::io::Read,
    on_text: &mut dyn FnMut(&str),
    stop: &AtomicBool,
) -> Result<Msg> {
    let mut blocks: Vec<Value> = Vec::new();
    let mut partial: Vec<String> = Vec::new();
    let mut stop_reason = String::new();
    read_events(reader, stop, |data| {
        let event: Value =
            serde_json::from_str(data).context("The AI service sent an unreadable reply")?;
        match event["type"].as_str().unwrap_or("") {
            "content_block_start" => {
                let index = event["index"].as_u64().unwrap_or(0) as usize;
                while blocks.len() <= index {
                    blocks.push(Value::Null);
                    partial.push(String::new());
                }
                blocks[index] = event["content_block"].clone();
            }
            "content_block_delta" => {
                let index = event["index"].as_u64().unwrap_or(0) as usize;
                let delta = &event["delta"];
                let Some(block) = blocks.get_mut(index) else {
                    return Ok(true);
                };
                let mut append = |field: &str, piece: &str| {
                    let current = block[field].as_str().unwrap_or("").to_owned();
                    block[field] = json!(current + piece);
                };
                match delta["type"].as_str().unwrap_or("") {
                    "text_delta" => {
                        let piece = delta["text"].as_str().unwrap_or("");
                        append("text", piece);
                        on_text(piece);
                    }
                    "thinking_delta" => {
                        append("thinking", delta["thinking"].as_str().unwrap_or(""))
                    }
                    "signature_delta" => block["signature"] = delta["signature"].clone(),
                    "input_json_delta" => {
                        partial[index].push_str(delta["partial_json"].as_str().unwrap_or(""))
                    }
                    _ => {}
                }
            }
            "content_block_stop" => {
                let index = event["index"].as_u64().unwrap_or(0) as usize;
                if let Some(block) = blocks.get_mut(index)
                    && block["type"] == "tool_use"
                {
                    block["input"] = Value::Object(parse_args(&partial[index])?);
                }
            }
            "message_delta" => {
                if let Some(reason) = event.pointer("/delta/stop_reason").and_then(Value::as_str) {
                    stop_reason = reason.to_owned();
                }
            }
            "message_stop" => return Ok(false),
            "error" => {
                let message = event
                    .pointer("/error/message")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown error");
                bail!("The AI service reported an error: {message}");
            }
            _ => {}
        }
        Ok(true)
    })?;
    if stop_reason == "refusal" {
        bail!("The AI declined this request.");
    }
    blocks.retain(|b| !b.is_null());
    let text = blocks
        .iter()
        .filter(|b| b["type"] == "text")
        .filter_map(|b| b["text"].as_str())
        .collect::<Vec<_>>()
        .join("");
    let calls = blocks
        .iter()
        .filter(|b| b["type"] == "tool_use")
        .map(|b| Call {
            id: b["id"].as_str().unwrap_or_default().to_owned(),
            name: b["name"].as_str().unwrap_or_default().to_owned(),
            args: b["input"].as_object().cloned().unwrap_or_default(),
        })
        .collect();
    if stop_reason == "max_tokens" && text.is_empty() {
        bail!("The AI's reply was too long and was cut off. Try a smaller request.");
    }
    Ok(Msg::Assistant {
        raw: Value::Array(blocks),
        text,
        calls,
    })
}

#[derive(Default)]
struct PendingCall {
    id: String,
    name: String,
    arguments: String,
    extra: Map<String, Value>,
}

fn read_openai(
    reader: impl std::io::Read,
    on_text: &mut dyn FnMut(&str),
    stop: &AtomicBool,
) -> Result<Msg> {
    let mut text = String::new();
    let mut calls: Vec<PendingCall> = Vec::new();
    read_events(reader, stop, |data| {
        let event: Value =
            serde_json::from_str(data).context("The AI service sent an unreadable reply")?;
        if let Some(message) = event.pointer("/error/message").and_then(Value::as_str) {
            bail!("The AI service reported an error: {message}");
        }
        let Some(delta) = event.pointer("/choices/0/delta") else {
            return Ok(true);
        };
        if let Some(piece) = delta.get("content").and_then(Value::as_str) {
            text.push_str(piece);
            on_text(piece);
        }
        if let Some(list) = delta.get("tool_calls").and_then(Value::as_array) {
            for (position, item) in list.iter().enumerate() {
                let index = item
                    .get("index")
                    .and_then(Value::as_u64)
                    .map_or(position, |i| i as usize);
                while calls.len() <= index {
                    calls.push(PendingCall::default());
                }
                let call = &mut calls[index];
                if let Some(id) = item.get("id").and_then(Value::as_str) {
                    call.id = id.to_owned();
                }
                if let Some(name) = item.pointer("/function/name").and_then(Value::as_str) {
                    call.name.push_str(name);
                }
                if let Some(args) = item.pointer("/function/arguments").and_then(Value::as_str) {
                    call.arguments.push_str(args);
                }
                if let Some(map) = item.as_object() {
                    for (k, v) in map {
                        if !matches!(k.as_str(), "index" | "id" | "type" | "function") {
                            call.extra.insert(k.clone(), v.clone());
                        }
                    }
                }
            }
        }
        Ok(true)
    })?;
    let mut parsed = Vec::new();
    let mut extras = Vec::new();
    for (i, call) in calls.into_iter().enumerate() {
        if call.name.is_empty() {
            continue;
        }
        parsed.push(Call {
            id: if call.id.is_empty() {
                format!("call_{i}")
            } else {
                call.id
            },
            name: call.name,
            args: parse_args(&call.arguments)?,
        });
        extras.push(call.extra);
    }
    let raw = openai_assistant(&text, &parsed, &extras);
    Ok(Msg::Assistant {
        raw,
        text,
        calls: parsed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anthropic_streams_text_tools_and_reasoning_blocks() {
        let stream = r#"event: message_start
data: {"type":"message_start","message":{"id":"m"}}

data: {"type":"content_block_start","index":0,"content_block":{"type":"thinking","thinking":""}}
data: {"type":"content_block_delta","index":0,"delta":{"type":"signature_delta","signature":"sig"}}
data: {"type":"content_block_stop","index":0}
data: {"type":"content_block_start","index":1,"content_block":{"type":"text","text":""}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"Adding "}}
data: {"type":"content_block_delta","index":1,"delta":{"type":"text_delta","text":"a QR code."}}
data: {"type":"content_block_stop","index":1}
data: {"type":"content_block_start","index":2,"content_block":{"type":"tool_use","id":"t1","name":"add_objects","input":{}}}
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":"{\"objects\": [{\"type\""}}
data: {"type":"content_block_delta","index":2,"delta":{"type":"input_json_delta","partial_json":": \"qr\", \"content\": \"x\"}]}"}}
data: {"type":"content_block_stop","index":2}
data: {"type":"message_delta","delta":{"stop_reason":"tool_use"}}
data: {"type":"message_stop"}
"#;
        let mut seen = String::new();
        let msg = read_anthropic(
            stream.as_bytes(),
            &mut |t| seen.push_str(t),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(seen, "Adding a QR code.");
        let Msg::Assistant { raw, text, calls } = msg else {
            panic!()
        };
        assert_eq!(text, "Adding a QR code.");
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].name, "add_objects");
        assert_eq!(calls[0].args["objects"][0]["type"], "qr");
        assert_eq!(raw[0]["signature"], "sig");
        // The reasoning block goes back unchanged on the next request.
        let body = anthropic_body(
            &Endpoint {
                wire: Wire::Anthropic,
                base_url: String::new(),
                api_key: None,
                model: "m".into(),
            },
            "s",
            &[],
            &[
                Msg::User {
                    text: "hi".into(),
                    attachments: vec![],
                },
                Msg::Assistant {
                    raw: raw.clone(),
                    text,
                    calls,
                },
            ],
        );
        assert_eq!(body["messages"][1]["content"], raw);
        assert!(body.get("temperature").is_none());
    }

    #[test]
    fn openai_streams_text_and_tool_calls_and_keeps_extra_fields() {
        let stream = r#"data: {"choices":[{"delta":{"role":"assistant","content":"Sure"}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"c1","type":"function","function":{"name":"get_label","arguments":""},"extra_content":{"google":{"thought_signature":"abc"}}}]}}]}
data: {"choices":[{"delta":{"tool_calls":[{"index":0,"function":{"arguments":"{}"}}]}}]}
data: {"choices":[{"delta":{},"finish_reason":"tool_calls"}]}
data: [DONE]
"#;
        let msg = read_openai(stream.as_bytes(), &mut |_| {}, &AtomicBool::new(false)).unwrap();
        let Msg::Assistant { raw, text, calls } = msg else {
            panic!()
        };
        assert_eq!(text, "Sure");
        assert_eq!(calls[0].name, "get_label");
        assert_eq!(
            raw["tool_calls"][0]["extra_content"]["google"]["thought_signature"],
            "abc"
        );
        assert_eq!(raw["tool_calls"][0]["function"]["arguments"], "{}");
    }

    #[test]
    fn errors_keep_the_status_and_the_services_words() {
        let error = failure(401, r#"{"error":{"message":"invalid x-api-key"}}"#);
        let service = error.downcast_ref::<ServiceError>().unwrap();
        assert_eq!(service.status, 401);
        assert_eq!(service.message, "invalid x-api-key");
    }

    #[test]
    fn attachments_go_as_pictures_documents_and_text() {
        let files = vec![
            Attachment {
                name: "logo.png".into(),
                path: Some("logo.png".into()),
                content: Content::Image {
                    media_type: "image/png".into(),
                    base64: "AAA".into(),
                },
            },
            Attachment {
                name: "a.pdf".into(),
                path: Some("a.pdf".into()),
                content: Content::Pdf {
                    base64: "PDF".into(),
                    text: "Ship to".into(),
                    first_page_png: Some("PNG".into()),
                },
            },
            Attachment {
                name: "l.zpl".into(),
                path: Some("l.zpl".into()),
                content: Content::Text("^XA^XZ".into()),
            },
        ];
        let claude = anthropic_user("make this", &files);
        assert_eq!(claude[0]["type"], "image");
        assert_eq!(claude[1]["type"], "document");
        assert!(claude[2]["text"].as_str().unwrap().contains("^XA^XZ"));
        assert_eq!(claude[3]["text"], "make this");
        let other = openai_user("make this", &files);
        assert_eq!(other[0]["image_url"]["url"], "data:image/png;base64,AAA");
        assert!(other[1]["text"].as_str().unwrap().contains("Ship to"));
        assert_eq!(other[2]["image_url"]["url"], "data:image/png;base64,PNG");
        assert_eq!(anthropic_user("plain", &[]), json!("plain"));
    }
}
