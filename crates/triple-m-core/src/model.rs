//! Model clients: the language models that review code.
//!
//! Two providers sit behind one trait. Ollama runs on the user's machine and is the default.
//! Anthropic is paid and is used only when the user chooses it and supplies a key.
//! Keys are read from the environment only, and are never printed or logged.

use std::collections::HashMap;

use serde_json::{json, Value};

use crate::error::CoreError;

pub const DEFAULT_OLLAMA_URL: &str = "http://localhost:11434";
pub const DEFAULT_OLLAMA_MODEL: &str = "llama3.2";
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

fn agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .http_status_as_error(false)
        .build();
    ureq::Agent::new_with_config(config)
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
    let mut request = agent().post(url).header("Content-Type", "application/json");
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

fn short(text: &str) -> String {
    text.chars().take(300).collect()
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

/// Picks the provider from settings. `get` reads one setting, for example from the environment.
/// Ollama is used unless `TRIPLE_M_PROVIDER` says `anthropic`, which also needs `ANTHROPIC_API_KEY`.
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
        "ollama" => Ok(Box::new(OllamaClient {
            base_url: get("OLLAMA_HOST").unwrap_or_else(|| DEFAULT_OLLAMA_URL.to_string()),
            model: get("OLLAMA_MODEL").unwrap_or_else(|| DEFAULT_OLLAMA_MODEL.to_string()),
        })),
        "anthropic" => {
            let key = get("ANTHROPIC_API_KEY")
                .filter(|k| !k.trim().is_empty())
                .ok_or_else(|| {
                    CoreError::Setting(
                        "TRIPLE_M_PROVIDER is anthropic but ANTHROPIC_API_KEY is not set"
                            .to_string(),
                    )
                })?;
            Ok(Box::new(AnthropicClient::new(
                key,
                get("ANTHROPIC_MODEL").unwrap_or_else(|| ANTHROPIC_MODEL.to_string()),
            )))
        }
        other => Err(CoreError::Setting(format!(
            "TRIPLE_M_PROVIDER '{other}' is not known: use ollama or anthropic"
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
    fn anthropic_needs_a_key_and_refuses_an_empty_one() {
        let missing = client_from_settings(settings_from(HashMap::from([(
            "TRIPLE_M_PROVIDER",
            "anthropic",
        )])));
        assert!(
            matches!(missing, Err(CoreError::Setting(ref m)) if m.contains("ANTHROPIC_API_KEY"))
        );
        let empty = client_from_settings(settings_from(HashMap::from([
            ("TRIPLE_M_PROVIDER", "anthropic"),
            ("ANTHROPIC_API_KEY", "  "),
        ])));
        assert!(empty.is_err());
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
}
