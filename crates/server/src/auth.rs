//! Sign-in: Argon2id password hashes, random session tokens in an HttpOnly
//! cookie (only their SHA-256 is stored), a sign-in throttle and a same-origin
//! check against cross-site requests.

use std::collections::{HashMap, VecDeque};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, HeaderValue, Method};
use axum::middleware::Next;
use axum::response::Response;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};

use crate::error::AppError;
use crate::{db, now_secs, AppState};

pub const COOKIE: &str = "tc_session";
/// Sessions last 30 days and are extended while you use the app.
pub const SESSION_SECS: i64 = 30 * 24 * 3600;
/// Extend a session at most once a day.
const RENEW_AFTER_SECS: i64 = 24 * 3600;
/// Longer passwords are refused before hashing.
pub const MAX_PASSWORD_BYTES: usize = 1024;

/// The signed-in user, added to protected requests by [`require_auth`].
#[derive(Clone, Debug)]
pub struct CurrentUser {
    pub id: i64,
    pub username: String,
    pub token_hash: Vec<u8>,
}

// ------------------------------------------------------------------ passwords

pub fn hash_password(password: &str) -> Result<String, String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).map_err(|e| format!("no system randomness: {e}"))?;
    let salt = SaltString::encode_b64(&salt).map_err(|e| e.to_string())?;
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| e.to_string())
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| {
        Argon2::default()
            .verify_password(password.as_bytes(), &h)
            .is_ok()
    })
}

/// Takes as long as a real check, so the response time doesn't reveal whether a
/// username exists.
pub fn verify_dummy(password: &str) {
    static DUMMY: OnceLock<String> = OnceLock::new();
    let hash =
        DUMMY.get_or_init(|| hash_password("no account has this password").unwrap_or_default());
    let _ = verify_password(password, hash);
}

/// Usernames: 1-64 characters of letters, digits and `. _ - @`.
pub fn valid_username(u: &str) -> bool {
    (1..=64).contains(&u.len())
        && u.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-@".contains(c))
}

// ------------------------------------------------------------------ session tokens

pub fn new_token() -> Result<String, AppError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes)
        .map_err(|e| AppError::Internal(format!("no system randomness: {e}")))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

pub fn token_hash(token: &str) -> Vec<u8> {
    Sha256::digest(token.as_bytes()).to_vec()
}

/// The session token from the `Cookie` header(s).
pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|kv| kv.trim().split_once('='))
        .find(|(k, v)| *k == COOKIE && !v.is_empty())
        .map(|(_, v)| v.to_string())
}

/// The page was loaded over HTTPS (through a reverse proxy that sets
/// `X-Forwarded-Proto`), so the cookie should be `Secure`.
pub fn is_https(headers: &HeaderMap) -> bool {
    headers
        .get("x-forwarded-proto")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| {
            v.split(',')
                .next()
                .unwrap_or("")
                .trim()
                .eq_ignore_ascii_case("https")
        })
}

pub fn session_cookie(token: &str, secure: bool) -> HeaderValue {
    let s = format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Strict; Max-Age={SESSION_SECS}{}",
        if secure { "; Secure" } else { "" }
    );
    HeaderValue::from_str(&s).expect("cookie is ASCII")
}

pub fn clear_cookie(secure: bool) -> HeaderValue {
    let s = format!(
        "{COOKIE}=; Path=/; HttpOnly; SameSite=Strict; Max-Age=0{}",
        if secure { "; Secure" } else { "" }
    );
    HeaderValue::from_str(&s).expect("cookie is ASCII")
}

// ------------------------------------------------------------------ middleware

/// Let a request through only with a valid session cookie. Adds [`CurrentUser`]
/// to the request and extends the session (and cookie) once a day.
pub async fn require_auth(
    State(app): State<AppState>,
    mut req: Request,
    next: Next,
) -> Result<Response, AppError> {
    let token = cookie_token(req.headers()).ok_or_else(AppError::signed_out)?;
    let hash = token_hash(&token);
    let now = now_secs();
    let lookup = hash.clone();
    let session = app
        .db
        .call(move |c| Ok(db::find_auth_session(c, &lookup, now)?))
        .await?
        .ok_or_else(AppError::signed_out)?;
    let renew = session.expires_at - now < SESSION_SECS - RENEW_AFTER_SECS;
    if renew {
        let h = hash.clone();
        app.db
            .call(move |c| Ok(db::extend_auth_session(c, &h, now + SESSION_SECS)?))
            .await?;
    }
    let secure = is_https(req.headers());
    req.extensions_mut().insert(CurrentUser {
        id: session.user_id,
        username: session.username,
        token_hash: hash,
    });
    let mut res = next.run(req).await;
    if renew && !res.headers().contains_key(header::SET_COOKIE) {
        res.headers_mut()
            .append(header::SET_COOKIE, session_cookie(&token, secure));
    }
    Ok(res)
}

/// Refuse state-changing requests that another site started. The session cookie
/// is already `SameSite=Strict`; this is a second, independent check.
pub async fn same_origin_only(req: Request, next: Next) -> Result<Response, AppError> {
    if !matches!(*req.method(), Method::GET | Method::HEAD) && !is_same_origin(req.headers()) {
        return Err(AppError::Forbidden("Cross-site request refused.".into()));
    }
    Ok(next.run(req).await)
}

fn is_same_origin(h: &HeaderMap) -> bool {
    let get = |name: &str| h.get(name).and_then(|v| v.to_str().ok());
    // Every current browser sends Sec-Fetch-Site.
    if let Some(site) = get("sec-fetch-site") {
        return site == "same-origin";
    }
    if let Some(origin) = get("origin") {
        let origin_host = origin.split_once("://").map(|(_, rest)| rest).unwrap_or("");
        let host = get("x-forwarded-host")
            .or_else(|| get("host"))
            .unwrap_or("");
        return !origin_host.is_empty() && origin_host.eq_ignore_ascii_case(host);
    }
    // Not a browser (curl, scripts): nothing to forge.
    true
}

// ------------------------------------------------------------------ throttle

/// Limits failed sign-ins: 5 per username and 30 in total per 15 minutes.
#[derive(Default)]
pub struct Throttle {
    failures: Mutex<HashMap<String, VecDeque<Instant>>>,
}

const WINDOW: Duration = Duration::from_secs(15 * 60);
const PER_USER: usize = 5;
const GLOBAL: usize = 30;
const GLOBAL_KEY: &str = "\0all";

impl Throttle {
    fn prune(map: &mut HashMap<String, VecDeque<Instant>>, now: Instant) {
        for q in map.values_mut() {
            while q.front().is_some_and(|t| now.duration_since(*t) >= WINDOW) {
                q.pop_front();
            }
        }
        map.retain(|_, q| !q.is_empty());
    }

    /// `Err` when this username (or everyone) has failed too often recently.
    pub fn check(&self, user_key: &str) -> Result<(), AppError> {
        let now = Instant::now();
        let mut map = self.failures.lock().unwrap_or_else(|p| p.into_inner());
        Self::prune(&mut map, now);
        for (key, limit) in [(user_key, PER_USER), (GLOBAL_KEY, GLOBAL)] {
            if let Some(q) = map.get(key).filter(|q| q.len() >= limit) {
                let wait = WINDOW
                    .saturating_sub(now.duration_since(q[0]))
                    .as_secs()
                    .max(1);
                let minutes = wait.div_ceil(60);
                return Err(AppError::TooManyRequests {
                    message: format!(
                        "Too many failed sign-ins. Try again in {minutes} minute{}.",
                        if minutes == 1 { "" } else { "s" }
                    ),
                    retry_after_secs: wait,
                });
            }
        }
        Ok(())
    }

    pub fn fail(&self, user_key: &str) {
        let now = Instant::now();
        let mut map = self.failures.lock().unwrap_or_else(|p| p.into_inner());
        for key in [user_key, GLOBAL_KEY] {
            map.entry(key.to_string()).or_default().push_back(now);
        }
        // Bound memory if someone sprays random usernames.
        if map.len() > 10_000 {
            map.retain(|k, _| k == GLOBAL_KEY);
        }
    }

    pub fn clear(&self, user_key: &str) {
        self.failures
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .remove(user_key);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passwords_hash_with_argon2id_and_verify() {
        let h = hash_password("correct horse battery").unwrap();
        assert!(h.starts_with("$argon2id$"));
        assert!(verify_password("correct horse battery", &h));
        assert!(!verify_password("Correct horse battery", &h));
        assert!(!verify_password("x", "not a hash"));
        assert_ne!(h, hash_password("correct horse battery").unwrap(), "salted");
    }

    #[test]
    fn tokens_are_random_and_cookies_parse() {
        let a = new_token().unwrap();
        assert_eq!(a.len(), 43);
        assert_ne!(a, new_token().unwrap());
        let mut h = HeaderMap::new();
        h.insert(
            header::COOKIE,
            HeaderValue::from_str(&format!("theme=dark; {COOKIE}={a}")).unwrap(),
        );
        assert_eq!(cookie_token(&h), Some(a));
        let c = session_cookie("t", true);
        let c = c.to_str().unwrap();
        assert!(c.contains("HttpOnly") && c.contains("SameSite=Strict") && c.ends_with("; Secure"));
    }

    #[test]
    fn same_origin_rules() {
        let h = |pairs: &[(&'static str, &'static str)]| {
            let mut m = HeaderMap::new();
            for (k, v) in pairs {
                m.insert(*k, HeaderValue::from_static(v));
            }
            m
        };
        assert!(is_same_origin(&h(&[("sec-fetch-site", "same-origin")])));
        assert!(!is_same_origin(&h(&[
            ("sec-fetch-site", "cross-site"),
            ("origin", "http://a:1"),
            ("host", "a:1")
        ])));
        assert!(!is_same_origin(&h(&[("sec-fetch-site", "same-site")])));
        assert!(is_same_origin(&h(&[
            ("origin", "http://127.0.0.1:8080"),
            ("host", "127.0.0.1:8080")
        ])));
        assert!(!is_same_origin(&h(&[
            ("origin", "https://evil.example"),
            ("host", "127.0.0.1:8080")
        ])));
        assert!(!is_same_origin(&h(&[
            ("origin", "null"),
            ("host", "127.0.0.1:8080")
        ])));
        assert!(is_same_origin(&h(&[])));
    }

    #[test]
    fn throttle_blocks_after_five_failures() {
        let t = Throttle::default();
        for _ in 0..PER_USER {
            assert!(t.check("ana").is_ok());
            t.fail("ana");
        }
        assert!(matches!(
            t.check("ana"),
            Err(AppError::TooManyRequests { .. })
        ));
        assert!(t.check("bo").is_ok());
        t.clear("ana");
        assert!(t.check("ana").is_ok());
    }
}
