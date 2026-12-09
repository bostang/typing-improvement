//! Claude Messages API calls, made by the server with `ANTHROPIC_API_KEY`.
//!
//! The request body (with its cache-friendly layout) and the response parsing
//! live in `typing_core::prompt`; this module only does HTTP. Retries and
//! backoff are in [`crate::ai`]. The key is never logged or sent to the browser.

use std::time::Duration;

use reqwest::header::RETRY_AFTER;
use typing_core::pricing::Provider;
use typing_core::prompt::{self, ApiConfig, ApiError, Generation, GenerationRequest};

use crate::ai::{describe, http_client, no_key, with_retries};

pub const DEFAULT_BASE_URL: &str = "https://api.anthropic.com";

pub struct Claude {
    http: reqwest::Client,
    key: Option<String>,
    base: String,
}

fn network(e: &reqwest::Error) -> ApiError {
    ApiError::Network {
        provider: Provider::Claude,
        detail: describe(e),
    }
}

impl Claude {
    /// `key: None` means Claude is turned off (the rest of the app works).
    pub fn new(key: Option<String>, base_url: &str) -> Result<Claude, String> {
        let base = base_url.trim().trim_end_matches('/');
        Ok(Claude {
            http: http_client()?,
            key: key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()),
            base: if base.is_empty() {
                DEFAULT_BASE_URL.to_string()
            } else {
                base.to_string()
            },
        })
    }

    /// From `ANTHROPIC_API_KEY` and (for testing against a stand-in) `ANTHROPIC_BASE_URL`.
    pub fn from_env() -> Result<Claude, String> {
        let base = std::env::var("ANTHROPIC_BASE_URL").unwrap_or_default();
        Claude::new(std::env::var("ANTHROPIC_API_KEY").ok(), &base)
    }

    pub fn configured(&self) -> bool {
        self.key.is_some()
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    fn key(&self) -> Result<&str, ApiError> {
        self.key.as_deref().ok_or_else(|| no_key(Provider::Claude))
    }

    /// Generate one passage. Rate-limit, overload, server and network errors are
    /// retried (see [`with_retries`]).
    pub async fn generate(
        &self,
        cfg: &ApiConfig,
        req: &GenerationRequest,
    ) -> Result<Generation, ApiError> {
        let key = self.key()?;
        let url = format!("{}/v1/messages", self.base);
        let body = prompt::request_body(cfg, req).to_string();
        let headers = prompt::request_headers(&cfg.model, key);
        with_retries(Provider::Claude, || self.send(&url, &headers, &body)).await
    }

    async fn send(
        &self,
        url: &str,
        headers: &[(&'static str, String)],
        body: &str,
    ) -> Result<Generation, (ApiError, Option<Duration>)> {
        let mut builder = self.http.post(url);
        for (k, v) in headers {
            builder = builder.header(*k, v);
        }
        let response = builder
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| (network(&e), None))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(Duration::from_secs_f64);
        let request_id = response
            .headers()
            .get("request-id")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .to_string();
        let text = response.text().await.map_err(|e| (network(&e), None))?;
        if status == 200 {
            prompt::parse_response(&text).map_err(|e| (e, None))
        } else {
            let e = prompt::parse_error(status, &text);
            tracing::warn!("Claude API returned {status} (request-id {request_id}): {e}");
            Err((e, retry_after))
        }
    }

    /// Check the key for free with the Models API (it bills no tokens). Returns
    /// the model's display name.
    pub async fn model_name(&self, model: &str) -> Result<String, ApiError> {
        let key = self.key()?;
        let url = format!("{}/v1/models/{model}", self.base);
        let mut builder = self.http.get(&url);
        for (k, v) in prompt::request_headers(model, key) {
            if k != "content-type" && k != "anthropic-beta" {
                builder = builder.header(k, v);
            }
        }
        let response = builder.send().await.map_err(|e| network(&e))?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(|e| network(&e))?;
        if status != 200 {
            return Err(prompt::parse_error(status, &text));
        }
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| ApiError::Malformed {
                provider: Provider::Claude,
                detail: e.to_string(),
            })?;
        Ok(v["display_name"].as_str().unwrap_or(model).to_string())
    }
}
