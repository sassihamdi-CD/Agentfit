//! Thin, local-only HTTP client for the Ollama API.
//!
//! The client speaks Ollama's native `/api/*` endpoints. It accepts both the
//! native root (`http://127.0.0.1:11434`) and the OpenAI-compatible base URL
//! OpenCode uses (`http://127.0.0.1:11434/v1`) and derives the native root.

use std::time::Duration;

use reqwest::Client;
use serde::de::DeserializeOwned;

use super::types::{
    ChatRequest, ChatResponse, PsResponse, ShowResponse, TagsResponse, VersionResponse,
};

/// Errors produced while talking to Ollama.
#[derive(Debug, thiserror::Error)]
pub enum OllamaError {
    #[error("invalid Ollama URL '{url}': {reason}")]
    InvalidUrl { url: String, reason: String },

    #[error("HTTP request failed: {0}")]
    Http(#[from] reqwest::Error),

    #[error("Ollama returned HTTP {status}: {message}")]
    Status { status: u16, message: String },

    #[error("Ollama API error: {0}")]
    Api(String),

    #[error("failed to decode Ollama response: {0}")]
    Decode(#[from] serde_json::Error),
}

impl OllamaError {
    /// Stable machine classification for reports.
    pub fn kind(&self) -> &'static str {
        match self {
            OllamaError::InvalidUrl { .. } => "invalid_url",
            OllamaError::Http(e) if e.is_timeout() => "timeout",
            OllamaError::Http(e) if e.is_connect() => "connect",
            OllamaError::Http(_) => "http",
            OllamaError::Status { .. } => "http_status",
            OllamaError::Api(_) => "api_error",
            OllamaError::Decode(_) => "decode",
        }
    }
}

/// Normalize a user/OpenCode/OLLAMA_HOST supplied address to the native API
/// root without a trailing slash.
///
/// Examples:
/// - `http://localhost:11434/` -> `http://localhost:11434`
/// - `http://localhost:11434/v1` -> `http://localhost:11434`
/// - `localhost:11434` -> `http://localhost:11434`
/// - `:11434` -> `http://127.0.0.1:11434`
pub fn normalize_base_url(input: &str) -> Result<String, OllamaError> {
    let mut raw = input.trim().to_string();
    if raw.is_empty() {
        return Err(OllamaError::InvalidUrl {
            url: input.to_string(),
            reason: "empty URL".to_string(),
        });
    }

    // OLLAMA_HOST style: leading `:port` means all interfaces; for a local
    // diagnostic client, dial loopback.
    if raw.starts_with(':') {
        raw = format!("127.0.0.1{raw}");
    }
    if !raw.starts_with("http://") && !raw.starts_with("https://") {
        raw = format!("http://{raw}");
    }

    // Strip trailing slashes and OpenAI-compatible suffixes.
    while raw.ends_with('/') {
        raw.pop();
    }
    for suffix in ["/v1", "/api"] {
        if let Some(stripped) = raw.strip_suffix(suffix) {
            raw = stripped.to_string();
            break;
        }
    }
    while raw.ends_with('/') {
        raw.pop();
    }

    // Validate parseability.
    let parsed = url::Url::parse(&raw).map_err(|e| OllamaError::InvalidUrl {
        url: input.to_string(),
        reason: e.to_string(),
    })?;
    if parsed.host_str().is_none() {
        return Err(OllamaError::InvalidUrl {
            url: input.to_string(),
            reason: "missing host".to_string(),
        });
    }
    Ok(raw)
}

/// Resolve the Ollama base URL from explicit value, `OLLAMA_HOST`, or default.
pub fn resolve_base_url(explicit: Option<&str>) -> Result<String, OllamaError> {
    if let Some(value) = explicit {
        return normalize_base_url(value);
    }
    if let Ok(host) = std::env::var("AGENTFIT_OLLAMA_URL") {
        if !host.trim().is_empty() {
            return normalize_base_url(&host);
        }
    }
    if let Ok(host) = std::env::var("OLLAMA_HOST") {
        if !host.trim().is_empty() {
            return normalize_base_url(&host);
        }
    }
    normalize_base_url("http://127.0.0.1:11434")
}

/// Client for a single Ollama server.
#[derive(Debug, Clone)]
pub struct OllamaClient {
    http: Client,
    base: String,
}

impl OllamaClient {
    /// Build a client. `connect_timeout` bounds only connection establishment;
    /// individual requests carry their own total timeout.
    pub fn new(base_url: &str, connect_timeout: Duration) -> Result<Self, OllamaError> {
        let base = normalize_base_url(base_url)?;
        let http = Client::builder()
            .connect_timeout(connect_timeout)
            .build()
            .map_err(|e| OllamaError::InvalidUrl {
                url: base.clone(),
                reason: format!("could not build HTTP client: {e}"),
            })?;
        Ok(Self { http, base })
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.base, path)
    }

    async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        timeout: Duration,
    ) -> Result<T, OllamaError> {
        let resp = self
            .http
            .get(self.url(path))
            .timeout(timeout)
            .send()
            .await?;
        Self::decode(resp).await
    }

    async fn post_json<B: serde::Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
        timeout: Duration,
    ) -> Result<T, OllamaError> {
        let resp = self
            .http
            .post(self.url(path))
            .json(body)
            .timeout(timeout)
            .send()
            .await?;
        Self::decode(resp).await
    }

    fn status_error(status: reqwest::StatusCode, text: String) -> OllamaError {
        let message = serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("error").and_then(|e| e.as_str()).map(str::to_string))
            .unwrap_or_else(|| {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    format!("HTTP {}", status.as_u16())
                } else if trimmed.len() > 500 {
                    format!("{}…", &trimmed[..500])
                } else {
                    trimmed.to_string()
                }
            });
        OllamaError::Status {
            status: status.as_u16(),
            message,
        }
    }

    async fn decode<T: DeserializeOwned>(resp: reqwest::Response) -> Result<T, OllamaError> {
        let status = resp.status();
        if !status.is_success() {
            let text = resp.text().await.unwrap_or_default();
            return Err(Self::status_error(status, text));
        }
        let value = resp.json::<T>().await?;
        Ok(value)
    }

    pub async fn version(&self, timeout: Duration) -> Result<VersionResponse, OllamaError> {
        self.get_json("/api/version", timeout).await
    }

    pub async fn tags(&self, timeout: Duration) -> Result<TagsResponse, OllamaError> {
        self.get_json("/api/tags", timeout).await
    }

    pub async fn ps(&self, timeout: Duration) -> Result<PsResponse, OllamaError> {
        self.get_json("/api/ps", timeout).await
    }

    pub async fn show(&self, model: &str, timeout: Duration) -> Result<ShowResponse, OllamaError> {
        self.post_json("/api/show", &serde_json::json!({ "model": model }), timeout)
            .await
    }

    pub async fn chat(
        &self,
        request: &ChatRequest,
        timeout: Duration,
    ) -> Result<ChatResponse, OllamaError> {
        self.post_json("/api/chat", request, timeout).await
    }

    /// Like [`OllamaClient::chat`] but also returns the raw response body,
    /// used by the verbose diagnostic mode.
    pub async fn chat_raw(
        &self,
        request: &ChatRequest,
        timeout: Duration,
    ) -> Result<(ChatResponse, String), OllamaError> {
        let resp = self
            .http
            .post(self.url("/api/chat"))
            .json(request)
            .timeout(timeout)
            .send()
            .await?;
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            return Err(Self::status_error(status, text));
        }
        let parsed = serde_json::from_str::<ChatResponse>(&text)?;
        Ok((parsed, text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_common_forms() {
        assert_eq!(
            normalize_base_url("http://127.0.0.1:11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434/").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434/v1").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url("http://localhost:11434/api").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url("localhost:11434").unwrap(),
            "http://localhost:11434"
        );
        assert_eq!(
            normalize_base_url(":11434").unwrap(),
            "http://127.0.0.1:11434"
        );
        // Reverse-proxy path prefixes are preserved except the /v1 suffix.
        assert_eq!(
            normalize_base_url("https://gw.example.com/ollama/v1").unwrap(),
            "https://gw.example.com/ollama"
        );
    }

    #[test]
    fn rejects_empty_and_hostless() {
        assert!(normalize_base_url("   ").is_err());
        assert!(normalize_base_url("http://").is_err());
    }

    #[test]
    fn client_builds_with_normalized_url() {
        let c = OllamaClient::new("http://localhost:11434/v1", Duration::from_secs(2)).unwrap();
        assert_eq!(c.base_url(), "http://localhost:11434");
        assert_eq!(c.url("/api/tags"), "http://localhost:11434/api/tags");
    }
}
