//! The web app: `index.html` with a strict Content-Security-Policy, plus the
//! static files Trunk built.

use std::path::Path;

use axum::extract::State;
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{Html, IntoResponse, Response};
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::AppState;

const NOT_BUILT: &str = "<!doctype html><meta charset=utf-8><title>Typing Coach</title>\
<h1>The web app hasn't been built yet</h1>\
<p>In the project folder, run <code>trunk build --release</code>, then reload this page.</p>";

/// `GET /` and `GET /index.html`.
pub async fn index(State(app): State<AppState>) -> Response {
    match tokio::fs::read_to_string(app.dist.join("index.html")).await {
        Ok(html) => {
            let csp = HeaderValue::from_str(&content_security_policy(&html))
                .unwrap_or_else(|_| HeaderValue::from_static("default-src 'self'"));
            (
                [
                    (
                        header::CONTENT_TYPE,
                        HeaderValue::from_static("text/html; charset=utf-8"),
                    ),
                    (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                    (header::CONTENT_SECURITY_POLICY, csp),
                ],
                html,
            )
                .into_response()
        }
        Err(_) => (StatusCode::SERVICE_UNAVAILABLE, Html(NOT_BUILT)).into_response(),
    }
}

pub fn dist_is_built(dist: &Path) -> bool {
    dist.join("index.html").is_file()
}

/// Scripts may only come from this server, plus the exact inline scripts in
/// `index.html` (Trunk's loader), allowed by hash. Read per request, so a
/// rebuild by `trunk watch` is picked up on reload.
pub fn content_security_policy(html: &str) -> String {
    let hashes: Vec<String> = inline_scripts(html)
        .into_iter()
        .map(|s| format!("'sha256-{}'", STANDARD.encode(Sha256::digest(s.as_bytes()))))
        .collect();
    format!(
        "default-src 'self'; script-src 'self' 'wasm-unsafe-eval' {}; style-src 'self' 'unsafe-inline'; \
         img-src 'self' data:; connect-src 'self'; object-src 'none'; base-uri 'none'; \
         form-action 'self'; frame-ancestors 'none'",
        hashes.join(" ")
    )
}

/// The contents of every `<script>` without a `src` attribute.
fn inline_scripts(html: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = html;
    while let Some(start) = rest.find("<script") {
        let after = &rest[start..];
        let Some(tag_end) = after.find('>') else {
            break;
        };
        let tag = &after[..tag_end];
        let body_start = tag_end + 1;
        let Some(close) = after[body_start..].find("</script>") else {
            break;
        };
        if !tag.contains("src=") {
            out.push(&after[body_start..body_start + close]);
        }
        rest = &after[body_start + close + "</script>".len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashes_only_inline_scripts() {
        let html = r#"<script type="module">
import init from '/app.js';
</script><script src="/x.js"></script><script>alert(1)</script>"#;
        assert_eq!(
            inline_scripts(html),
            vec!["\nimport init from '/app.js';\n", "alert(1)"]
        );
        let csp = content_security_policy(html);
        assert_eq!(csp.matches("'sha256-").count(), 2);
        // Known value: sha256("alert(1)").
        assert!(
            csp.contains("'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"),
            "{csp}"
        );
        assert!(
            !csp.contains("'unsafe-inline' 'wasm")
                && !csp.contains("script-src 'self' 'unsafe-inline'")
        );
    }
}
