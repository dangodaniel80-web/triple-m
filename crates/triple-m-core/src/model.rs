//! Model clients: the language models that review code.
//!
//! Free providers sit behind one trait: Ollama on the user's machine (the default) and Groq's
//! free cloud tier. Anthropic is paid and refused in this build.
//! Keys are read from the environment only, and are never printed or logged.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::error::CoreError;

pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
pub const DEFAULT_OLLAMA_MODEL: &str = "llama3.2";
pub const GEMINI_URL: &str =
    "https://generativelanguage.googleapis.com/v1beta/openai/chat/completions";
pub const GROQ_URL: &str = "https://api.groq.com/openai/v1/chat/completions";
pub const DEFAULT_GROQ_MODEL: &str = "openai/gpt-oss-20b";
/// Groq's free tier allows about 8,000 tokens per minute for this model, input and output
/// together. Code runs near 3 bytes a token, so this keeps one request well inside the limit
/// and leaves room for the reply.
pub const GROQ_MAX_INPUT_BYTES: usize = 12_000;
pub const ANTHROPIC_URL: &str = "https://api.anthropic.com/v1/messages";
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
pub const ANTHROPIC_MODEL: &str = "claude-opus-5-5";
pub const MAX_OUTPUT_TOKENS: u32 = 16_000;
/// The most model calls one run may make, as set in the technical design.
pub const MAX_MODEL_CALLS_PER_RUN: usize = 10;

/// One request to a model: instructions plus the material to review.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatRequest {
    pub system: String,
    pub user: String,
}

/// A language model that answers one request with text.
pub trait ModelClient: Send + Sync {
    /// Provider name for reports, such as `ollama` or `anthropic`.
    fn provider(&self) -> &str;
    /// Sends the request and returns the reply text.
    fn complete(&self, request: &ChatRequest) -> Result<String, CoreError>;
    /// The most bytes of material (diff, and rules) sent in one request. A provider with a
    /// small free-tier limit lowers this.
    fn max_input_bytes(&self) -> usize {
        crate::review::DIFF_LIMIT_BYTES
    }
}

/// The JSON body for an Ollama chat request (no streaming).
pub fn ollama_body(model: &str, request: &ChatRequest) -> Value {
    json!({
        "model": model,
        "stream": false,
        "messages": [
            {"role": "system", "content": request.system},
            {"role": "user", "content": request.user}
        ]
    })
}

/// The reply text from an Ollama chat response: `message.content`.
pub fn parse_ollama_reply(body: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("reply is not JSON: {e}"))?;
    value
        .pointer("/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "reply has no message.content".to_string())
}

/// The JSON body for an Anthropic Messages request.
pub fn anthropic_body(model: &str, request: &ChatRequest) -> Value {
    json!({
        "model": model,
        "max_tokens": MAX_OUTPUT_TOKENS,
        "system": request.system,
        "messages": [{"role": "user", "content": request.user}]
    })
}

/// The reply text from an Anthropic response: the text blocks in `content`, in order.
pub fn parse_anthropic_reply(body: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("reply is not JSON: {e}"))?;
    let blocks = value
        .get("content")
        .and_then(Value::as_array)
        .ok_or_else(|| "reply has no content list".to_string())?;
    let text: Vec<&str> = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    if text.is_empty() {
        return Err("reply has no text block".to_string());
    }
    Ok(text.join("\n"))
}

/// The JSON body for an OpenAI-style chat completions request (no streaming).
pub fn openai_body(model: &str, request: &ChatRequest) -> Value {
    json!({
        "model": model,
        "messages": [
            {"role": "system", "content": request.system},
            {"role": "user", "content": request.user}
        ]
    })
}

/// The reply text from an OpenAI-style response: `choices[0].message.content`.
pub fn parse_openai_reply(body: &str) -> Result<String, String> {
    let value: Value = serde_json::from_str(body).map_err(|e| format!("reply is not JSON: {e}"))?;
    value
        .pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(str::to_string)
        .ok_or_else(|| "reply has no choices[0].message.content".to_string())
}

/// Groq's OpenAI-compatible chat endpoint. The key is sent only in the Authorization header.
pub struct GroqClient {
    api_key: String,
    pub model: String,
}

impl GroqClient {
    pub fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }
}

impl ModelClient for GroqClient {
    fn provider(&self) -> &str {
        "groq"
    }

    fn max_input_bytes(&self) -> usize {
        GROQ_MAX_INPUT_BYTES
    }

    fn complete(&self, request: &ChatRequest) -> Result<String, CoreError> {
        let body = openai_body(&self.model, request);
        let auth = format!("Bearer {}", self.api_key);
        let headers = [("Authorization", auth.as_str())];
        let (status, text) = post("groq", GROQ_URL, &headers, &body)?;
        if status == 400 {
            if let Some(reply) = recover_function_call(&text) {
                return Ok(reply);
            }
        }
        if status != 200 {
            return Err(CoreError::Model {
                provider: "groq".into(),
                message: groq_error_message(status, &text),
            });
        }
        parse_openai_reply(&text).map_err(|message| CoreError::Model {
            provider: "groq".into(),
            message,
        })
    }
}

/// Google's Gemini API through its OpenAI-compatible chat endpoint. The key is sent only in the
/// Authorization header. There is no built-in default model, because Google renames them: set
/// `GEMINI_MODEL` to a model name from Google AI Studio.
pub struct GeminiClient {
    api_key: String,
    pub model: String,
}

impl GeminiClient {
    pub fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }
}

impl ModelClient for GeminiClient {
    fn provider(&self) -> &str {
        "gemini"
    }

    fn complete(&self, request: &ChatRequest) -> Result<String, CoreError> {
        let body = openai_body(&self.model, request);
        let auth = format!("Bearer {}", self.api_key);
        let headers = [("Authorization", auth.as_str())];
        let (status, text) = post("gemini", GEMINI_URL, &headers, &body)?;
        if status != 200 {
            return Err(CoreError::Model {
                provider: "gemini".into(),
                message: gemini_error_message(status, &text),
            });
        }
        parse_openai_reply(&text).map_err(|message| CoreError::Model {
            provider: "gemini".into(),
            message,
        })
    }
}

/// A plain sentence for a failed Gemini request, with the HTTP status and a short excerpt.
pub fn gemini_error_message(status: u16, body: &str) -> String {
    let lead = match status {
        400 => "Gemini did not accept the request. Check GEMINI_MODEL: it must be a model name from Google AI Studio.",
        401 | 403 => "Gemini did not accept the key. Check GEMINI_API_KEY in your .env file.",
        404 => "Gemini does not know that model. Check GEMINI_MODEL against the model list in Google AI Studio.",
        429 => "Gemini's free tier limit was reached. Wait a minute and try again.",
        _ => "Gemini could not answer.",
    };
    format!("{lead} (HTTP {status}: {})", short(body).trim())
}

/// Ollama on the user's machine.
pub struct OllamaClient {
    pub base_url: String,
    pub model: String,
}

/// Anthropic's Messages API. The key is sent only in the `x-api-key` header.
pub struct AnthropicClient {
    api_key: String,
    pub model: String,
}

impl AnthropicClient {
    pub fn new(api_key: String, model: String) -> Self {
        Self { api_key, model }
    }
}

/// The HTTP agent for model calls. Uses the same TLS roots as the dependency check, so a
/// TLS-inspecting proxy works when `SSL_CERT_FILE` is set.
fn agent() -> Result<ureq::Agent, CoreError> {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .tls_config(crate::deps::tls_from_env()?)
        .build();
    Ok(ureq::Agent::new_with_config(config))
}

/// Sends a JSON POST and returns (status, body). Errors name the provider, never the key.
fn post(
    provider: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: &Value,
) -> Result<(u16, String), CoreError> {
    let fail = |message: String| CoreError::Model {
        provider: provider.to_string(),
        message,
    };
    let mut request = agent()?
        .post(url)
        .header("Content-Type", "application/json");
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    let response = request
        .send(body.to_string())
        .map_err(|e| fail(e.to_string()))?;
    let status = response.status().as_u16();
    let text = response
        .into_body()
        .read_to_string()
        .map_err(|e| fail(e.to_string()))?;
    Ok((status, text))
}

/// Some Groq models answer in their own function-call format even when no functions were offered.
/// Groq then refuses the reply with a `tool_use_failed` error, but the error holds what the model
/// wrote. This reads that call back as a plain JSON reply: `{"name": "x", "arguments": {...}}`
/// becomes `{"action": "x", ...}`, keeping an `action` the model already gave. Any other error
/// returns `None`.
pub fn recover_function_call(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    if value.pointer("/error/code")?.as_str()? != "tool_use_failed" {
        return None;
    }
    let generated = value.pointer("/error/failed_generation")?.as_str()?;
    let call: Value = serde_json::from_str(generated).ok()?;
    let name = call.get("name")?.as_str()?;
    let mut arguments = call.get("arguments").cloned().unwrap_or_else(|| json!({}));
    arguments
        .as_object_mut()?
        .entry("action")
        .or_insert_with(|| json!(name));
    Some(arguments.to_string())
}

/// A plain sentence for a failed Groq request, with the HTTP status and a short excerpt.
pub fn groq_error_message(status: u16, body: &str) -> String {
    let what = match status {
        401 | 403 => "Groq did not accept the key. Check GROQ_API_KEY in your .env file.",
        413 => "The request was too large for Groq's free tier. Review a smaller change.",
        429 => "Groq's free tier limit was reached. Wait a minute and try again, or review a smaller change.",
        _ => "Groq could not answer.",
    };
    format!("{what} (HTTP {status}: {})", short(body))
}

/// The first 300 characters of a provider's reply, with credentials removed, for error messages.
fn short(text: &str) -> String {
    let cut: String = text.chars().take(300).collect();
    crate::secrets::redact(&cut).0
}

impl ModelClient for OllamaClient {
    fn provider(&self) -> &str {
        "ollama"
    }

    fn complete(&self, request: &ChatRequest) -> Result<String, CoreError> {
        let url = format!("{}/api/chat", self.base_url.trim_end_matches('/'));
        let body = ollama_body(&self.model, request);
        let (status, text) = post("ollama", &url, &[], &body)?;
        if status != 200 {
            return Err(CoreError::Model {
                provider: "ollama".into(),
                message: format!("HTTP {status}: {}", short(&text)),
            });
        }
        parse_ollama_reply(&text).map_err(|message| CoreError::Model {
            provider: "ollama".into(),
            message,
        })
    }
}

impl ModelClient for AnthropicClient {
    fn provider(&self) -> &str {
        "anthropic"
    }

    fn complete(&self, request: &ChatRequest) -> Result<String, CoreError> {
        let body = anthropic_body(&self.model, request);
        let headers = [
            ("x-api-key", self.api_key.as_str()),
            ("anthropic-version", ANTHROPIC_VERSION),
        ];
        let (status, text) = post("anthropic", ANTHROPIC_URL, &headers, &body)?;
        if status != 200 {
            return Err(CoreError::Model {
                provider: "anthropic".into(),
                message: format!("HTTP {status}: {}", short(&text)),
            });
        }
        parse_anthropic_reply(&text).map_err(|message| CoreError::Model {
            provider: "anthropic".into(),
            message,
        })
    }
}

/// True when the address names this computer: localhost, 127.x.x.x or ::1.
pub fn is_local_host(url: &str) -> bool {
    let rest = url.split("://").last().unwrap_or(url);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let authority = authority.rsplit('@').next().unwrap_or("");
    let host = if let Some(stripped) = authority.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let host = host.to_ascii_lowercase();
    host == "localhost" || host == "::1" || host.starts_with("127.") && host.split('.').count() == 4
}

/// Picks the provider. This build is free-only: Ollama (the default) or Groq's free tier.
/// Anthropic is paid, so choosing it is refused. The Anthropic client code is kept but unused.
pub fn client_from_settings(
    raw: impl Fn(&str) -> Option<String>,
) -> Result<Box<dyn ModelClient>, CoreError> {
    // A blank setting, such as one copied unchanged from .env.example, counts as not set.
    let get = |key: &str| raw(key).filter(|v| !v.trim().is_empty());
    let provider = get("TRIPLE_M_PROVIDER")
        .unwrap_or_else(|| "ollama".to_string())
        .trim()
        .to_ascii_lowercase();
    match provider.as_str() {
        "ollama" => {
            let base_url = get("OLLAMA_HOST").unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string());
            // A .env file in a folder you did not write could point this at someone else's
            // server and receive your code. A server on another machine needs a deliberate yes.
            if !is_local_host(&base_url) && get("TRIPLE_M_ALLOW_REMOTE_OLLAMA").is_none() {
                return Err(CoreError::Setting(format!(
                    "OLLAMA_HOST is {base_url}, which is not on this computer, so your code would be sent there. If you trust it, set TRIPLE_M_ALLOW_REMOTE_OLLAMA=1. Otherwise remove OLLAMA_HOST, and check any .env file in this folder."
                )));
            }
            Ok(Box::new(OllamaClient {
                base_url,
                model: get("OLLAMA_MODEL").unwrap_or_else(|| DEFAULT_OLLAMA_MODEL.to_string()),
            }))
        }
        "groq" => {
            let key = get("GROQ_API_KEY").ok_or_else(|| {
                CoreError::Setting(
                    "GROQ_API_KEY is not set. Put it in .env or the environment. It is never printed.".to_string(),
                )
            })?;
            Ok(Box::new(GroqClient::new(
                key,
                get("GROQ_MODEL").unwrap_or_else(|| DEFAULT_GROQ_MODEL.to_string()),
            )))
        }
        "gemini" => {
            let key = get("GEMINI_API_KEY").ok_or_else(|| {
                CoreError::Setting(
                    "GEMINI_API_KEY is not set. Put it in .env or the environment. It is never printed.".to_string(),
                )
            })?;
            let model = get("GEMINI_MODEL").ok_or_else(|| {
                CoreError::Setting(
                    "GEMINI_MODEL is not set. Copy a model name from Google AI Studio into .env.".to_string(),
                )
            })?;
            Ok(Box::new(GeminiClient::new(key, model)))
        }
        "anthropic" => Err(CoreError::Setting(
            "Anthropic is disabled in this build because it is paid. Use TRIPLE_M_PROVIDER=ollama, groq or gemini, or leave it blank.".to_string(),
        )),
        other => Err(CoreError::Setting(format!(
            "TRIPLE_M_PROVIDER '{other}' is not known: use ollama, groq or gemini"
        ))),
    }
}

/// Reads settings from a map. Used in tests; the CLI reads the real environment.
pub fn settings_from(map: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
    move |key: &str| map.get(key).map(|v| v.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request() -> ChatRequest {
        ChatRequest {
            system: "Review the change.".into(),
            user: "diff text".into(),
        }
    }

    #[test]
    fn ollama_body_disables_streaming_and_keeps_both_messages() {
        let body = ollama_body("llama3.2", &request());
        assert_eq!(body["model"], "llama3.2");
        assert_eq!(body["stream"], false);
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "diff text");
    }

    #[test]
    fn ollama_reply_is_read_from_message_content() {
        let reply =
            r#"{"model":"x","message":{"role":"assistant","content":"Looks fine."},"done":true}"#;
        assert_eq!(parse_ollama_reply(reply).unwrap(), "Looks fine.");
        assert!(parse_ollama_reply(r#"{"error":"model not found"}"#).is_err());
    }

    #[test]
    fn anthropic_body_sets_the_output_limit_and_one_user_turn() {
        let body = anthropic_body(ANTHROPIC_MODEL, &request());
        assert_eq!(body["model"], "claude-opus-5-5");
        assert_eq!(body["max_tokens"], MAX_OUTPUT_TOKENS);
        assert_eq!(body["messages"][0]["role"], "user");
        assert_eq!(body["system"], "Review the change.");
    }

    #[test]
    fn anthropic_reply_joins_text_blocks_and_skips_others() {
        let reply = r#"{"content":[{"type":"text","text":"First."},{"type":"thinking","thinking":"hidden"},{"type":"text","text":"Second."}],"stop_reason":"end_turn"}"#;
        assert_eq!(parse_anthropic_reply(reply).unwrap(), "First.\nSecond.");
        assert!(parse_anthropic_reply(r#"{"content":[]}"#).is_err());
    }

    #[test]
    fn ollama_is_the_default_provider() {
        let client = client_from_settings(settings_from(HashMap::new())).unwrap();
        assert_eq!(client.provider(), "ollama");
    }

    #[test]
    fn a_rejected_function_call_is_read_back_as_a_reply() {
        // The shape Groq returned, with the model's own call inside.
        let body = r#"{"error":{"message":"Tool choice is none, but model called a tool","type":"invalid_request_error","code":"tool_use_failed","failed_generation":"{\"name\": \"read_diff\", \"arguments\": {\"input\":\"Cargo.toml\",\"reason\":\"Get added dependency\"}}"}}"#;
        let reply: Value = serde_json::from_str(&recover_function_call(body).unwrap()).unwrap();
        assert_eq!(reply["action"], "read_diff");
        assert_eq!(reply["input"], "Cargo.toml");
        // An action the model already wrote is kept.
        let with_action = r#"{"error":{"code":"tool_use_failed","failed_generation":"{\"name\": \"changed_files\", \"arguments\": {\"action\":\"changed_files\",\"input\":\"\"}}"}}"#;
        let reply: Value =
            serde_json::from_str(&recover_function_call(with_action).unwrap()).unwrap();
        assert_eq!(reply["action"], "changed_files");
        // Other errors are not recovered.
        assert!(recover_function_call(r#"{"error":{"code":"rate_limit_exceeded"}}"#).is_none());
        assert!(recover_function_call("not json").is_none());
    }

    #[test]
    fn gemini_needs_a_key_and_a_model_name() {
        let ok = client_from_settings(settings_from(HashMap::from([
            ("TRIPLE_M_PROVIDER", "gemini"),
            ("GEMINI_API_KEY", "k"),
            ("GEMINI_MODEL", "some-model"),
        ])))
        .unwrap();
        assert_eq!(ok.provider(), "gemini");
        for missing in ["GEMINI_API_KEY", "GEMINI_MODEL"] {
            let mut map = HashMap::from([
                ("TRIPLE_M_PROVIDER", "gemini"),
                ("GEMINI_API_KEY", "k"),
                ("GEMINI_MODEL", "m"),
            ]);
            map.remove(missing);
            let err = client_from_settings(settings_from(map)).err().unwrap();
            assert!(err.to_string().contains(missing), "{err}");
        }
        assert!(gemini_error_message(429, "{}").contains("limit was reached"));
    }

    #[test]
    fn groq_errors_are_plain_sentences() {
        assert!(groq_error_message(429, "{}").contains("limit was reached"));
        assert!(groq_error_message(413, "{}").contains("too large"));
        assert!(groq_error_message(401, "{}").contains("GROQ_API_KEY"));
        assert!(groq_error_message(500, "{}").contains("HTTP 500"));
    }

    #[test]
    fn groq_is_chosen_with_a_key_and_needs_one() {
        let with_key = client_from_settings(settings_from(HashMap::from([
            ("TRIPLE_M_PROVIDER", "groq"),
            ("GROQ_API_KEY", "test-key"),
        ])))
        .unwrap();
        assert_eq!(with_key.provider(), "groq");
        let without = client_from_settings(settings_from(HashMap::from([(
            "TRIPLE_M_PROVIDER",
            "groq",
        )])));
        assert!(matches!(without, Err(CoreError::Setting(ref m)) if m.contains("GROQ_API_KEY")));
    }

    #[test]
    fn openai_reply_is_read_from_the_first_choice() {
        let reply = r#"{"choices":[{"message":{"role":"assistant","content":"Looks fine."}}]}"#;
        assert_eq!(parse_openai_reply(reply).unwrap(), "Looks fine.");
        assert!(parse_openai_reply(r#"{"choices":[]}"#).is_err());
    }

    #[test]
    fn openai_body_has_system_and_user_turns() {
        let body = openai_body("m", &request());
        assert_eq!(body["messages"][0]["role"], "system");
        assert_eq!(body["messages"][1]["content"], "diff text");
    }

    #[test]
    fn anthropic_is_refused_even_with_a_key() {
        let refused = client_from_settings(settings_from(HashMap::from([
            ("TRIPLE_M_PROVIDER", "anthropic"),
            ("ANTHROPIC_API_KEY", "some-key"),
        ])));
        assert!(matches!(refused, Err(CoreError::Setting(ref m)) if m.contains("disabled")));
    }

    #[test]
    fn blank_settings_count_as_unset() {
        // This is what a copy of .env.example looks like before anyone edits it.
        let blanks = HashMap::from([
            ("TRIPLE_M_PROVIDER", ""),
            ("OLLAMA_HOST", ""),
            ("OLLAMA_MODEL", ""),
            ("ANTHROPIC_API_KEY", ""),
        ]);
        let client = client_from_settings(settings_from(blanks)).unwrap();
        assert_eq!(client.provider(), "ollama");
    }

    #[test]
    fn unknown_provider_is_refused() {
        let err = client_from_settings(settings_from(HashMap::from([(
            "TRIPLE_M_PROVIDER",
            "openai",
        )])));
        assert!(matches!(err, Err(CoreError::Setting(ref m)) if m.contains("not known")));
    }

    #[test]
    fn a_remote_ollama_host_needs_a_deliberate_yes() {
        for local in [
            "http://localhost:11434",
            "http://127.0.0.1:11434",
            "http://[::1]:11434",
            "localhost:11434",
        ] {
            assert!(is_local_host(local), "{local}");
        }
        for remote in [
            "http://evil.example.com:11434",
            "http://127.0.0.1.evil.example.com",
            "http://localhost@evil.example.com",
            "http://192.168.1.5:11434",
            "https://x.com/localhost",
        ] {
            assert!(!is_local_host(remote), "{remote}");
        }
        let blocked = client_from_settings(settings_from(HashMap::from([(
            "OLLAMA_HOST",
            "http://evil.example.com",
        )])));
        assert!(
            matches!(blocked, Err(CoreError::Setting(ref m)) if m.contains("not on this computer"))
        );
        let allowed = client_from_settings(settings_from(HashMap::from([
            ("OLLAMA_HOST", "http://evil.example.com"),
            ("TRIPLE_M_ALLOW_REMOTE_OLLAMA", "1"),
        ])));
        assert!(allowed.is_ok());
    }

    #[test]
    fn error_excerpts_have_credentials_removed() {
        let key = format!("gsk_{}", "a".repeat(30));
        let message = groq_error_message(401, &format!("bad key {key}"));
        assert!(!message.contains(&key));
    }
}
