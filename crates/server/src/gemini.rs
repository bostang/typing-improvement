//! Gemini `generateContent` calls, made by the server with `GEMINI_API_KEY`.
//!
//! The request body (with its cacheable opening) and the response parsing live
//! in `typing_core::gemini`; this module only does HTTP. Retries and backoff are
//! in [`crate::ai`]. The key travels in the `x-goog-api-key` header, never in
//! the URL, and is never logged or sent to the browser.

use std::time::Duration;

use reqwest::header::RETRY_AFTER;
use typing_core::gemini as api;
use typing_core::pricing::Provider;
use typing_core::prompt::{ApiConfig, ApiError, Generation, GenerationRequest};

use crate::ai::{describe, http_client, no_key, with_retries};

pub const DEFAULT_BASE_URL: &str = "https://generativelanguage.googleapis.com";
const KEY_HEADER: &str = "x-goog-api-key";

pub struct Gemini {
    http: reqwest::Client,
    key: Option<String>,
    base: String,
}

fn network(e: &reqwest::Error) -> ApiError {
    ApiError::Network {
        provider: Provider::Gemini,
        detail: describe(e),
    }
}

impl Gemini {
    /// `key: None` means Gemini is turned off (the rest of the app works).
    pub fn new(key: Option<String>, base_url: &str) -> Result<Gemini, String> {
        let base = base_url.trim().trim_end_matches('/');
        Ok(Gemini {
            http: http_client()?,
            key: key.map(|k| k.trim().to_string()).filter(|k| !k.is_empty()),
            base: if base.is_empty() {
                DEFAULT_BASE_URL.to_string()
            } else {
                base.to_string()
            },
        })
    }

    /// From `GEMINI_API_KEY` and (for testing against a stand-in) `GEMINI_BASE_URL`.
    pub fn from_env() -> Result<Gemini, String> {
        let base = std::env::var("GEMINI_BASE_URL").unwrap_or_default();
        Gemini::new(std::env::var("GEMINI_API_KEY").ok(), &base)
    }

    pub fn configured(&self) -> bool {
        self.key.is_some()
    }

    pub fn base_url(&self) -> &str {
        &self.base
    }

    fn key(&self) -> Result<&str, ApiError> {
        self.key.as_deref().ok_or_else(|| no_key(Provider::Gemini))
    }

    /// `{base}/v1beta/models/{model}`. Only models from the price table reach
    /// here (the request is validated first), so the id is safe in a path.
    fn model_url(&self, model: &str) -> String {
        format!("{}/{}/models/{model}", self.base, api::API_VERSION)
    }

    /// Generate one passage. Rate-limit, overload, server and network errors are
    /// retried (see [`with_retries`]).
    pub async fn generate(
        &self,
        cfg: &ApiConfig,
        req: &GenerationRequest,
    ) -> Result<Generation, ApiError> {
        let key = self.key()?;
        let url = format!("{}:generateContent", self.model_url(&cfg.model));
        let body = api::request_body(cfg, req).to_string();
        with_retries(Provider::Gemini, || self.send(&url, key, &body)).await
    }

    async fn send(
        &self,
        url: &str,
        key: &str,
        body: &str,
    ) -> Result<Generation, (ApiError, Option<Duration>)> {
        let response = self
            .http
            .post(url)
            .header("content-type", "application/json")
            .header(KEY_HEADER, key)
            .body(body.to_string())
            .send()
            .await
            .map_err(|e| (network(&e), None))?;
        let status = response.status().as_u16();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<f64>().ok());
        let text = response.text().await.map_err(|e| (network(&e), None))?;
        if status == 200 {
            return api::parse_response(&text).map_err(|e| (e, None));
        }
        let e = api::parse_error(status, &text);
        tracing::warn!("Gemini API returned {status}: {e}");
        let wait = retry_after
            .or_else(|| api::retry_delay_secs(&text))
            .filter(|s| s.is_finite() && *s >= 0.0)
            .map(Duration::from_secs_f64);
        Err((e, wait))
    }

    /// Check the key by reading the model's details (`models.get`), which
    /// generates nothing. Returns the model's display name.
    pub async fn model_name(&self, model: &str) -> Result<String, ApiError> {
        let key = self.key()?;
        let response = self
            .http
            .get(self.model_url(model))
            .header(KEY_HEADER, key)
            .send()
            .await
            .map_err(|e| network(&e))?;
        let status = response.status().as_u16();
        let text = response.text().await.map_err(|e| network(&e))?;
        if status != 200 {
            return Err(api::parse_error(status, &text));
        }
        let v: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| ApiError::Malformed {
                provider: Provider::Gemini,
                detail: e.to_string(),
            })?;
        Ok(v["displayName"].as_str().unwrap_or(model).to_string())
    }
}
