//! The AI that writes passages: Claude ([`crate::claude`]) or Gemini
//! ([`crate::gemini`]). Both clients share the HTTP setup and retry rules here.
//! API keys are never logged or sent to the browser.

use std::future::Future;
use std::time::Duration;

use typing_core::pricing::{provider_of, Provider};
use typing_core::prompt::{ApiConfig, ApiError, Generation, GenerationRequest};

use crate::claude::Claude;
use crate::gemini::Gemini;

/// Retries after the first attempt, for rate limits, overload and network errors.
const MAX_RETRIES: u32 = 2;
/// The longest pause before a retry. When the API asks for a longer one, the
/// error goes straight back to the app, so you aren't left waiting on a spinner.
const MAX_RETRY_WAIT: Duration = Duration::from_secs(20);

/// One client per provider. A provider without a key is turned off.
pub struct Ai {
    pub claude: Claude,
    pub gemini: Gemini,
}

impl Ai {
    /// From `ANTHROPIC_API_KEY` and `GEMINI_API_KEY` (see each client).
    pub fn from_env() -> Result<Ai, String> {
        Ok(Ai {
            claude: Claude::from_env()?,
            gemini: Gemini::from_env()?,
        })
    }

    pub fn configured(&self, provider: Provider) -> bool {
        match provider {
            Provider::Claude => self.claude.configured(),
            Provider::Gemini => self.gemini.configured(),
        }
    }

    /// Generate one passage with the provider that serves `cfg.model`.
    pub async fn generate(
        &self,
        cfg: &ApiConfig,
        req: &GenerationRequest,
    ) -> Result<Generation, ApiError> {
        match cfg.provider() {
            Provider::Claude => self.claude.generate(cfg, req).await,
            Provider::Gemini => self.gemini.generate(cfg, req).await,
        }
    }

    /// Check a key without generating anything. Returns the model's display name.
    pub async fn model_name(&self, model: &str) -> Result<String, ApiError> {
        match provider_of(model) {
            Provider::Claude => self.claude.model_name(model).await,
            Provider::Gemini => self.gemini.model_name(model).await,
        }
    }
}

pub(crate) fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .user_agent(concat!("typing-coach/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(180))
        .build()
        .map_err(|e| format!("cannot set up the HTTP client: {e}"))
}

/// A short reason for a failed request, without the URL (it is always the API).
pub(crate) fn describe(e: &reqwest::Error) -> String {
    if e.is_timeout() {
        "the request timed out".into()
    } else if e.is_connect() {
        "could not connect".into()
    } else {
        e.to_string()
    }
}

/// The error for a provider that has no API key.
pub(crate) fn no_key(provider: Provider) -> ApiError {
    ApiError::Http {
        provider,
        status: 401,
        kind: "not_configured".into(),
        message: "no API key".into(),
    }
}

/// Run `attempt` until it succeeds, fails for good, or runs out of retries.
/// An attempt's error may carry the pause the API asked for.
pub(crate) async fn with_retries<F, Fut>(
    provider: Provider,
    mut attempt: F,
) -> Result<Generation, ApiError>
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Result<Generation, (ApiError, Option<Duration>)>>,
{
    let mut retries = 0;
    loop {
        let (e, asked) = match attempt().await {
            Ok(g) => return Ok(g),
            Err(failure) => failure,
        };
        if !e.retryable() || retries >= MAX_RETRIES || asked.is_some_and(|w| w > MAX_RETRY_WAIT) {
            return Err(e);
        }
        retries += 1;
        let wait = asked.unwrap_or(Duration::from_millis(1500 * 2u64.pow(retries - 1)));
        tracing::warn!(
            "{} call failed ({e}); retrying in {:.1} s",
            provider.label(),
            wait.as_secs_f64()
        );
        tokio::time::sleep(wait).await;
    }
}
