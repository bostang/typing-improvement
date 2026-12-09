//! End-to-end tests of the HTTP API, with an in-memory database and local
//! stand-ins for the Claude and Gemini APIs (no real calls, nothing billed).

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::Path;
use axum::http::{header, HeaderMap, Request, StatusCode, Uri};
use axum::routing::{get, post};
use axum::{Json, Router};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;
use typing_core::analysis::{KeySample, SessionAnalysis};
use typing_core::api::{AppData, Backup, GenerateResponse};
use typing_core::pricing;
use typing_core::settings::CacheTtl;
use typing_server::ai::Ai;
use typing_server::claude::Claude;
use typing_server::db::{self, Db};
use typing_server::gemini::Gemini;
use typing_server::{auth, now_ms, router, AppState};

const PASSWORD: &str = "test password for ana";
const KEY: &str = "test-key-not-real";

type Seen = Arc<Mutex<Vec<(HeaderMap, Value)>>>;
/// Gemini calls: the full request URI, headers and body.
type SeenGemini = Arc<Mutex<Vec<(String, HeaderMap, Value)>>>;

fn gemini_error(status: StatusCode, body: Value) -> (StatusCode, Json<Value>) {
    (status, Json(json!({"error": body})))
}

/// A stand-in for `generativelanguage.googleapis.com`. The first passage misses
/// the cache, later ones hit it. The key `bad-key` gets Google's 400
/// API_KEY_INVALID, and `gemini-4-neon` answers like a free-tier key would: 429
/// with a 45-second retry delay.
async fn gemini_generate(
    log: SeenGemini,
    Path(call): Path<String>,
    uri: Uri,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> (StatusCode, Json<Value>) {
    if headers
        .get("x-goog-api-key")
        .is_some_and(|k| k == "bad-key")
    {
        return gemini_error(
            StatusCode::BAD_REQUEST,
            json!({"code": 400, "message": "API key not valid. Please pass a valid API key.", "status": "INVALID_ARGUMENT",
                   "details": [{"@type": "type.googleapis.com/google.rpc.ErrorInfo", "reason": "API_KEY_INVALID"}]}),
        );
    }
    let n = {
        let mut l = log.lock().unwrap();
        l.push((uri.to_string(), headers, body.clone()));
        l.iter()
            .filter(|(u, _, _)| u.contains(":generateContent"))
            .count()
            - 1
    };
    let model = call.trim_end_matches(":generateContent").to_string();
    if model == "gemini-4-neon" {
        return gemini_error(
            StatusCode::TOO_MANY_REQUESTS,
            json!({"code": 429, "message": "Quota exceeded for this model on the free tier.", "status": "RESOURCE_EXHAUSTED",
                   "details": [{"@type": "type.googleapis.com/google.rpc.RetryInfo", "retryDelay": "45s"}]}),
        );
    }
    let passage = json!({
        "title": format!("Mock Gemini passage {n}"),
        "text": "Small steps, taken daily, add up to large changes.",
        "takeaway": "Keep going.",
        "source": "Original"
    });
    let cached = if n == 0 { 0 } else { 4900 };
    (
        StatusCode::OK,
        Json(json!({
            "candidates": [{
                "content": {"role": "model", "parts": [{"text": passage.to_string(), "thoughtSignature": "c2ln"}]},
                "finishReason": "STOP",
                "index": 0
            }],
            "usageMetadata": {"promptTokenCount": 5000, "cachedContentTokenCount": cached,
                              "candidatesTokenCount": 300, "thoughtsTokenCount": 120, "totalTokenCount": 5420},
            // A dated version the price table doesn't list: priced as the model asked for.
            "modelVersion": format!("{model}-001"),
            "responseId": format!("resp-{n}")
        })),
    )
}

/// A stand-in for `api.anthropic.com` (the first message call writes the cache,
/// later ones read it; the key `bad-key` gets a 401), plus [`gemini_generate`].
async fn mock_apis() -> (String, Seen, SeenGemini) {
    let seen: Seen = Arc::default();
    let log = seen.clone();
    let gemini_seen: SeenGemini = Arc::default();
    let glog = gemini_seen.clone();
    let app = Router::new()
        .route(
            "/v1/messages",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let log = log.clone();
                async move {
                    if headers.get("x-api-key").is_some_and(|k| k == "bad-key") {
                        let err = json!({"type": "error", "error": {"type": "authentication_error", "message": "invalid x-api-key"}});
                        return (StatusCode::UNAUTHORIZED, Json(err));
                    }
                    let n = {
                        let mut l = log.lock().unwrap();
                        l.push((headers, body.clone()));
                        l.len() - 1
                    };
                    let passage = json!({
                        "title": format!("Mock passage {n}"),
                        "text": "Small steps, taken daily, add up to large changes.",
                        "takeaway": "Keep going.",
                        "source": "Original"
                    });
                    let (write, read) = if n == 0 { (2350, 0) } else { (0, 2350) };
                    (
                        StatusCode::OK,
                        Json(json!({
                            "id": format!("msg_{n}"),
                            "type": "message",
                            "role": "assistant",
                            "model": body["model"],
                            "content": [{"type": "text", "text": passage.to_string()}],
                            "stop_reason": "end_turn",
                            "usage": {"input_tokens": 104, "output_tokens": 388,
                                      "cache_creation_input_tokens": write, "cache_read_input_tokens": read}
                        })),
                    )
                }
            }),
        )
        .route(
            "/v1/models/{id}",
            get(|Path(id): Path<String>| async move { Json(json!({"id": id, "display_name": format!("Mock {id}")})) }),
        )
        .route(
            "/v1beta/models/{call}",
            post(move |path, uri, headers, body| gemini_generate(glog.clone(), path, uri, headers, body)).get(
                |Path(id): Path<String>, headers: HeaderMap| async move {
                    if headers.get("x-goog-api-key").is_none() {
                        return gemini_error(StatusCode::FORBIDDEN, json!({"code": 403, "message": "no key", "status": "PERMISSION_DENIED"}));
                    }
                    (StatusCode::OK, Json(json!({"name": format!("models/{id}"), "displayName": format!("Mock {id}")})))
                },
            ),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (format!("http://{addr}"), seen, gemini_seen)
}

struct Harness {
    app: Router,
    seen: Seen,
    gemini_seen: SeenGemini,
}

/// Only Claude has a key (or nothing, with `None`).
async fn harness(key: Option<&str>) -> Harness {
    harness_with(key, None).await
}

async fn harness_with(claude_key: Option<&str>, gemini_key: Option<&str>) -> Harness {
    let (base, seen, gemini_seen) = mock_apis().await;
    let db = Db::open_in_memory();
    let hash = auth::hash_password(PASSWORD).unwrap();
    db.with(|c| db::create_user(c, "Ana", &hash, now_ms()).unwrap());
    let ai = Ai {
        claude: Claude::new(claude_key.map(str::to_string), &base).unwrap(),
        gemini: Gemini::new(gemini_key.map(str::to_string), &base).unwrap(),
    };
    let dist = std::env::temp_dir().join(format!(
        "typing-coach-test-dist-{}-{}",
        std::process::id(),
        now_ms()
    ));
    Harness {
        app: router(AppState::new(db, ai, dist)),
        seen,
        gemini_seen,
    }
}

struct Reply {
    status: StatusCode,
    headers: HeaderMap,
    body: Value,
}

impl Harness {
    async fn send(
        &self,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
        site: &str,
    ) -> Reply {
        let mut req = Request::builder()
            .method(method)
            .uri(path)
            .header("sec-fetch-site", site);
        if let Some(c) = cookie {
            req = req.header(header::COOKIE, format!("tc_session={c}"));
        }
        let req = match body {
            Some(b) => req
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(b.to_string())),
            None => req.body(Body::empty()),
        }
        .unwrap();
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes();
        let body = serde_json::from_slice(&bytes)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&bytes).into()));
        Reply {
            status,
            headers,
            body,
        }
    }

    async fn call(
        &self,
        method: &str,
        path: &str,
        cookie: Option<&str>,
        body: Option<Value>,
    ) -> Reply {
        self.send(method, path, cookie, body, "same-origin").await
    }

    async fn login(&self, password: &str) -> Reply {
        self.call(
            "POST",
            "/api/login",
            None,
            Some(json!({"username": "ana", "password": password})),
        )
        .await
    }

    /// Sign in and return the session token from the cookie.
    async fn sign_in(&self) -> String {
        let r = self.login(PASSWORD).await;
        assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
        let cookie = r
            .headers
            .get(header::SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(
            cookie.contains("HttpOnly") && cookie.contains("SameSite=Strict"),
            "{cookie}"
        );
        cookie
            .split(';')
            .next()
            .unwrap()
            .trim_start_matches("tc_session=")
            .to_string()
    }
}

fn analysis() -> SessionAnalysis {
    let mut keys = BTreeMap::new();
    keys.insert(
        "e".to_string(),
        KeySample {
            attempts: 40,
            errors: 6,
            lat_sum: 6000.0,
            lat_n: 30,
        },
    );
    SessionAnalysis {
        wpm: 48.0,
        accuracy: 95.0,
        chars: 250,
        duration_ms: 60_000.0,
        keys,
        words: vec!["hello".into(), "world".into()],
        missed_words: vec!["world".into()],
        ..Default::default()
    }
}

#[tokio::test]
async fn sign_in_data_and_claude_flow() {
    let h = harness(Some(KEY)).await;

    // Signed out.
    let r = h.call("GET", "/api/session", None, None).await;
    assert_eq!(r.body, json!({"user": null, "setup_required": false}));
    assert_eq!(r.headers[header::CACHE_CONTROL], "no-store");
    assert_eq!(
        h.call("GET", "/api/data", None, None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        h.call("GET", "/api/data", Some("forged"), None)
            .await
            .status,
        StatusCode::UNAUTHORIZED
    );
    let r = h.login("wrong password").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);
    assert_eq!(r.body["error"], "Wrong username or password.");
    assert!(r.headers.get(header::SET_COOKIE).is_none());

    let token = h.sign_in().await;
    let t = Some(token.as_str());
    let r = h.call("GET", "/api/session", t, None).await;
    assert_eq!(
        r.body["user"],
        json!({"username": "Ana", "claude_configured": true, "gemini_configured": false})
    );

    // Another site can't change anything, even with the cookie.
    let r = h
        .send("PUT", "/api/settings", t, Some(json!({})), "cross-site")
        .await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);

    // Settings are sanitised and stored.
    let r = h
        .call(
            "PUT",
            "/api/settings",
            t,
            Some(json!({"model": "claude-haiku-5-5", "drill_words": 5000})),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.body["drill_words"], 200);

    // Library.
    let p = json!({"id": "p1", "title": "Hello", "text": "hello world", "category": "custom"});
    assert_eq!(
        h.call("POST", "/api/passages", t, Some(p.clone()))
            .await
            .body,
        json!({"id": "p1"})
    );
    let dup = json!({"id": "p2", "title": "Again", "text": "hello world"});
    assert_eq!(
        h.call("POST", "/api/passages", t, Some(dup)).await.body,
        json!({"id": "p1"})
    );
    let bad = json!({"id": "../x", "text": "t"});
    assert_eq!(
        h.call("POST", "/api/passages", t, Some(bad)).await.status,
        StatusCode::BAD_REQUEST
    );
    let r = h
        .call(
            "POST",
            "/api/words",
            t,
            Some(json!({"words": ["Rhythm, queue", "rhythm"]})),
        )
        .await;
    assert_eq!(r.body, json!({"added": 2}));
    assert_eq!(
        h.call("DELETE", "/api/words/queue", t, None).await.status,
        StatusCode::NO_CONTENT
    );

    // A finished session updates the profile and the practised passage.
    let rec = json!({
        "analysis": analysis(),
        "summary": {"ts": 1000.0, "wpm": 48.0, "accuracy": 95.0, "chars": 250, "kind": "library", "title": "Hello"},
        "passage_id": "p1"
    });
    assert_eq!(
        h.call("POST", "/api/sessions", t, Some(rec)).await.status,
        StatusCode::NO_CONTENT
    );
    let data: AppData =
        serde_json::from_value(h.call("GET", "/api/data", t, None).await.body).unwrap();
    assert_eq!(data.settings.model, "claude-haiku-5-5");
    assert_eq!(data.profile.history.len(), 1);
    assert_eq!(data.profile.total_chars, 250);
    assert!(data.profile.words.contains_key("world"));
    assert_eq!(data.library.passages[0].practiced, 1);
    assert_eq!(data.library.word_strings(), vec!["rhythm"]);

    // Claude: the server calls the API with its own key and records the cost.
    let gen = json!({
        "config": {"model": "claude-opus-5-5", "effort": "low", "cache_ttl": "FiveMinutes"},
        "request": {"category": "science", "avoid_titles": ["ignored, the server fills this in"]}
    });
    let r = h.call("POST", "/api/generate", t, Some(gen.clone())).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let first: GenerateResponse = serde_json::from_value(r.body).unwrap();
    assert_eq!(first.passage.title, "Mock passage 0");
    assert_eq!(first.record.usage.cache_creation_input_tokens, 2350);
    assert_eq!(first.ledger.requests, 1);
    let second: GenerateResponse =
        serde_json::from_value(h.call("POST", "/api/generate", t, Some(gen)).await.body).unwrap();
    assert!(second.record.usage.cache_hit());
    assert_eq!((second.ledger.requests, second.ledger.cache_hits), (2, 1));
    assert!(second.ledger.saved > 0.0);
    {
        let seen = h.seen.lock().unwrap();
        let (headers, body) = &seen[1];
        assert_eq!(headers["x-api-key"], KEY);
        assert!(headers
            .get("anthropic-dangerous-direct-browser-access")
            .is_none());
        let msg = body["messages"][0]["content"].as_str().unwrap();
        assert!(
            msg.contains("Recent titles to avoid: \"Mock passage 0\""),
            "{msg}"
        );
        assert!(!msg.contains("ignored"));
        assert_eq!(
            seen[0].1["system"], seen[1].1["system"],
            "cached prefix must not change"
        );
    }
    let bad = json!({"config": {"model": "claude-opus-4-8", "effort": "low"}, "request": {"category": "science"}});
    assert_eq!(
        h.call("POST", "/api/generate", t, Some(bad)).await.status,
        StatusCode::BAD_REQUEST
    );
    let r = h
        .call(
            "POST",
            "/api/check-key",
            t,
            Some(json!({"model": "claude-opus-5-5"})),
        )
        .await;
    assert_eq!(r.body["display_name"], "Mock claude-opus-5-5");
    // Gemini has no key on this server.
    let r = h
        .call(
            "POST",
            "/api/check-key",
            t,
            Some(json!({"model": "gemini-4-hydrogen"})),
        )
        .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(r.body["error"].as_str().unwrap().contains("GEMINI_API_KEY"));
    let r = h.call("POST", "/api/usage/reset", t, None).await;
    assert_eq!(r.body["requests"], 0);

    // Export, then import the same file.
    let r = h.call("GET", "/api/export", t, None).await;
    assert!(r.headers[header::CONTENT_DISPOSITION]
        .to_str()
        .unwrap()
        .starts_with("attachment; filename=\"typing-coach-backup-"));
    let backup: Backup = serde_json::from_value(r.body.clone()).unwrap();
    assert_eq!(backup.library.as_ref().unwrap().passages.len(), 1);
    let r = h.call("POST", "/api/import", t, Some(r.body)).await;
    assert_eq!(r.status, StatusCode::OK);
    let r = h
        .call(
            "POST",
            "/api/import",
            t,
            Some(json!({"app": "other", "version": 1, "exported_ts": 0})),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // Unknown endpoints are JSON 404s; the page itself explains a missing build.
    let r = h.call("GET", "/api/nope", t, None).await;
    assert_eq!(
        (r.status, r.body["error"].as_str()),
        (StatusCode::NOT_FOUND, Some("No such API endpoint."))
    );
    let r = h.call("GET", "/", None, None).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(r.headers[header::X_FRAME_OPTIONS], "DENY");

    // Sign out ends the session on the server.
    let r = h.call("POST", "/api/logout", t, None).await;
    assert!(r.headers[header::SET_COOKIE]
        .to_str()
        .unwrap()
        .contains("Max-Age=0"));
    assert_eq!(
        h.call("GET", "/api/data", t, None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn failed_sign_ins_are_throttled() {
    let h = harness(None).await;
    for _ in 0..5 {
        assert_eq!(h.login("nope").await.status, StatusCode::UNAUTHORIZED);
    }
    let r = h.login(PASSWORD).await;
    assert_eq!(r.status, StatusCode::TOO_MANY_REQUESTS);
    assert!(r.headers.contains_key(header::RETRY_AFTER));
    // Unknown usernames are throttled separately and get the same answer.
    let r = h
        .call(
            "POST",
            "/api/login",
            None,
            Some(json!({"username": "bo", "password": "x"})),
        )
        .await;
    assert_eq!(r.body["error"], "Wrong username or password.");
}

#[tokio::test]
async fn changing_the_password_signs_out_other_devices() {
    let h = harness(None).await;
    let a = h.sign_in().await;
    let b = h.sign_in().await;
    let change = |current: &str, new: &str| json!({"current": current, "new": new});
    let r = h
        .call(
            "POST",
            "/api/password",
            Some(&a),
            Some(change("wrong", "a brand new password")),
        )
        .await;
    assert_eq!(
        r.status,
        StatusCode::BAD_REQUEST,
        "a typo must not sign you out"
    );
    let r = h
        .call(
            "POST",
            "/api/password",
            Some(&a),
            Some(change(PASSWORD, "short")),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = h
        .call(
            "POST",
            "/api/password",
            Some(&a),
            Some(change(PASSWORD, "a brand new password")),
        )
        .await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(
        h.call("GET", "/api/data", Some(&a), None).await.status,
        StatusCode::OK
    );
    assert_eq!(
        h.call("GET", "/api/data", Some(&b), None).await.status,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(h.login(PASSWORD).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.login("a brand new password").await.status, StatusCode::OK);

    assert_eq!(
        h.call("POST", "/api/logout-all", Some(&a), None)
            .await
            .status,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        h.call("GET", "/api/data", Some(&a), None).await.status,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn gemini_flow_uses_its_own_key_and_its_cache() {
    let h = harness_with(None, Some(KEY)).await;
    let token = h.sign_in().await;
    let t = Some(token.as_str());
    let r = h.call("GET", "/api/session", t, None).await;
    assert_eq!(
        r.body["user"],
        json!({"username": "Ana", "claude_configured": false, "gemini_configured": true})
    );

    // The choice of writer is part of the settings.
    let r = h
        .call(
            "PUT",
            "/api/settings",
            t,
            Some(json!({"provider": "Gemini", "gemini_model": "gemini-3.5-flash-lite"})),
        )
        .await;
    assert_eq!(
        (r.body["provider"].as_str(), r.body["gemini_model"].as_str()),
        (Some("Gemini"), Some("gemini-3.5-flash-lite"))
    );
    let r = h
        .call(
            "PUT",
            "/api/settings",
            t,
            Some(json!({"provider": "Gemini", "gemini_model": "claude-opus-5-5"})),
        )
        .await;
    assert_eq!(
        r.body["gemini_model"], "gemini-4-hydrogen",
        "a Claude model can't be the Gemini model"
    );

    let gen = json!({"config": {"model": "gemini-4-hydrogen", "effort": "low"}, "request": {"category": "nature"}});
    let first: GenerateResponse = serde_json::from_value(
        h.call("POST", "/api/generate", t, Some(gen.clone()))
            .await
            .body,
    )
    .unwrap();
    assert_eq!(first.passage.title, "Mock Gemini passage 0");
    assert!(!first.record.usage.cache_hit());
    assert_eq!(first.record.model, "gemini-4-hydrogen");
    let r = h.call("POST", "/api/generate", t, Some(gen)).await;
    assert_eq!(r.status, StatusCode::OK, "{:?}", r.body);
    let second: GenerateResponse = serde_json::from_value(r.body).unwrap();
    let u = &second.record.usage;
    assert_eq!(
        (u.input_tokens, u.cache_read_input_tokens, u.output_tokens),
        (100, 4900, 420)
    );
    let expected = pricing::cost(u, "gemini-4-hydrogen", CacheTtl::FiveMinutes);
    assert!((second.record.cost - expected.total).abs() < 1e-12);
    assert!(second.record.saved > 0.0);
    assert_eq!((second.ledger.requests, second.ledger.cache_hits), (2, 1));
    {
        let seen = h.gemini_seen.lock().unwrap();
        assert_eq!(seen.len(), 2);
        let (uri, headers, body) = &seen[1];
        assert_eq!(
            uri, "/v1beta/models/gemini-4-hydrogen:generateContent",
            "the key never goes in the URL"
        );
        assert_eq!(headers["x-goog-api-key"], KEY);
        assert!(headers.get("x-api-key").is_none());
        assert_eq!(
            body["generationConfig"]["thinkingConfig"]["thinkingLevel"],
            "LOW"
        );
        let msg = body["contents"][0]["parts"][0]["text"].as_str().unwrap();
        assert!(
            msg.contains("Recent titles to avoid: \"Mock Gemini passage 0\""),
            "{msg}"
        );
        assert_eq!(
            seen[0].2["systemInstruction"], body["systemInstruction"],
            "cached opening must not change"
        );
        assert!(h.seen.lock().unwrap().is_empty(), "nothing went to Claude");
    }
    let r = h
        .call(
            "POST",
            "/api/check-key",
            t,
            Some(json!({"model": "gemini-4-hydrogen"})),
        )
        .await;
    assert_eq!(r.body["display_name"], "Mock gemini-4-hydrogen");

    // Claude has no key here.
    let claude = json!({"config": {"model": "claude-opus-5-5", "effort": "low"}, "request": {"category": "nature"}});
    let r = h.call("POST", "/api/generate", t, Some(claude)).await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(r.body["error"]
        .as_str()
        .unwrap()
        .contains("ANTHROPIC_API_KEY"));

    // A long retry delay comes straight back instead of keeping you waiting.
    let neon = json!({"config": {"model": "gemini-4-neon", "effort": "low"}, "request": {"category": "nature"}});
    let started = std::time::Instant::now();
    let r = h.call("POST", "/api/generate", t, Some(neon)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    let msg = r.body["error"].as_str().unwrap();
    assert!(
        msg.contains("429") && msg.contains("Free-tier keys"),
        "{msg}"
    );
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
    let neon_calls = h
        .gemini_seen
        .lock()
        .unwrap()
        .iter()
        .filter(|(u, _, _)| u.contains("gemini-4-neon"))
        .count();
    assert_eq!(
        neon_calls, 1,
        "no retries when Google asks for a 45 s pause"
    );
}

#[tokio::test]
async fn claude_problems_are_reported_without_signing_out() {
    let gen = json!({"config": {"model": "claude-opus-5-5", "effort": "low"}, "request": {"category": "history"}});

    let h = harness(None).await;
    let t = h.sign_in().await;
    let r = h
        .call("POST", "/api/generate", Some(&t), Some(gen.clone()))
        .await;
    assert_eq!(r.status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(r.body["error"]
        .as_str()
        .unwrap()
        .contains("ANTHROPIC_API_KEY"));
    assert_eq!(
        h.call("GET", "/api/session", Some(&t), None).await.body["user"]["claude_configured"],
        false
    );

    let h = harness(Some("bad-key")).await;
    let t = h.sign_in().await;
    let r = h.call("POST", "/api/generate", Some(&t), Some(gen)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert!(
        r.body["error"]
            .as_str()
            .unwrap()
            .contains("ANTHROPIC_API_KEY"),
        "{:?}",
        r.body
    );
    assert_eq!(
        h.call("GET", "/api/data", Some(&t), None).await.status,
        StatusCode::OK
    );

    // The same for a Gemini key that Google rejects.
    let h = harness_with(None, Some("bad-key")).await;
    let t = h.sign_in().await;
    let gen = json!({"config": {"model": "gemini-4-hydrogen", "effort": "low"}, "request": {"category": "history"}});
    let r = h.call("POST", "/api/generate", Some(&t), Some(gen)).await;
    assert_eq!(r.status, StatusCode::BAD_GATEWAY);
    assert!(
        r.body["error"].as_str().unwrap().contains("GEMINI_API_KEY"),
        "{:?}",
        r.body
    );
    assert_eq!(
        h.call("GET", "/api/data", Some(&t), None).await.status,
        StatusCode::OK
    );
}

#[tokio::test]
async fn serves_the_built_app_with_a_strict_csp() {
    let h = harness(None).await;
    let dir = std::env::temp_dir().join(format!(
        "typing-coach-test-built-{}-{}",
        std::process::id(),
        now_ms()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("index.html"),
        "<html><script type=\"module\">alert(1)</script></html>",
    )
    .unwrap();
    std::fs::write(dir.join("app.js"), "console.log(1)").unwrap();
    let db = Db::open_in_memory();
    let ai = Ai {
        claude: Claude::new(None, "").unwrap(),
        gemini: Gemini::new(None, "").unwrap(),
    };
    let app = router(AppState::new(db, ai, dir.clone()));
    let h = Harness {
        app,
        seen: h.seen,
        gemini_seen: h.gemini_seen,
    };
    let r = h.call("GET", "/", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    let csp = r.headers[header::CONTENT_SECURITY_POLICY].to_str().unwrap();
    assert!(csp.contains("script-src 'self' 'wasm-unsafe-eval' 'sha256-bhHHL3z2vDgxUt0W3dWQOrprscmda2Y5pLsLg4GF+pI='"), "{csp}");
    assert!(csp.contains("frame-ancestors 'none'"));
    let r = h.call("GET", "/app.js", None, None).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.headers[header::X_CONTENT_TYPE_OPTIONS], "nosniff");
    assert_eq!(
        h.call("GET", "/missing.js", None, None).await.status,
        StatusCode::NOT_FOUND
    );
    let r = h.call("GET", "/api/session", None, None).await;
    assert_eq!(r.body["setup_required"], true);
    std::fs::remove_dir_all(dir).ok();
}
