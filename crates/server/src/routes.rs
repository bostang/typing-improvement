//! HTTP routes.
//!
//! Public: `GET /api/session`, `POST /api/login`, `POST /api/logout`.
//! Everything else under `/api` needs a session cookie. Other paths serve the
//! web app from `dist/`.

use std::time::Instant;

use axum::extract::{DefaultBodyLimit, Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post, put};
use axum::{Extension, Json, Router};
use tower_http::compression::CompressionLayer;
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;
use typing_core::api::{
    AddWords, Added, AppData, Backup, ChangePassword, CheckKey, GenerateBody, GenerateResponse,
    KeyStatus, LoginRequest, PassageId, RecordSession, SessionInfo, UserInfo, MIN_PASSWORD_CHARS,
};
use typing_core::library::{valid_id, SavedPassage};
use typing_core::pricing::{self, model_info, CallRecord, Ledger, Provider};
use typing_core::settings::Settings;

use crate::auth::{self, CurrentUser, MAX_PASSWORD_BYTES, SESSION_SECS};
use crate::error::AppError;
use crate::{db, now_ms, now_secs, web, AppState};

type ApiResult<T> = Result<Json<T>, AppError>;

pub fn router(state: AppState) -> Router {
    let protected = Router::new()
        .route("/data", get(get_data))
        .route("/settings", put(put_settings))
        .route("/sessions", post(record_session))
        .route("/stats", delete(reset_stats))
        .route("/passages", post(add_passage))
        .route("/passages/{id}", delete(delete_passage))
        .route("/words", post(add_words).delete(clear_words))
        .route("/words/{word}", delete(delete_word))
        .route("/library", delete(clear_library))
        .route("/usage/reset", post(reset_usage))
        .route("/generate", post(generate))
        .route("/check-key", post(check_key))
        .route("/export", get(export))
        .route(
            "/import",
            post(import).layer(DefaultBodyLimit::max(32 * 1024 * 1024)),
        )
        .route("/password", post(change_password))
        .route("/logout-all", post(logout_all))
        .route_layer(middleware::from_fn_with_state(
            state.clone(),
            auth::require_auth,
        ));

    let api = Router::new()
        .route("/session", get(session_info))
        .route("/login", post(login))
        .route("/logout", post(logout))
        .merge(protected)
        .fallback(api_not_found)
        .layer(middleware::from_fn(auth::same_origin_only))
        .layer(SetResponseHeaderLayer::overriding(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-store"),
        ));

    let static_files = ServeDir::new(state.dist.as_ref())
        .append_index_html_on_directories(false)
        .fallback(get(not_found));

    Router::new()
        .route("/", get(web::index))
        .route("/index.html", get(web::index))
        .nest("/api", api)
        .fallback_service(static_files)
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CONTENT_SECURITY_POLICY,
            HeaderValue::from_static("default-src 'none'; frame-ancestors 'none'"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::REFERRER_POLICY,
            HeaderValue::from_static("no-referrer"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::X_FRAME_OPTIONS,
            HeaderValue::from_static("DENY"),
        ))
        .layer(SetResponseHeaderLayer::overriding(
            header::HeaderName::from_static("cross-origin-opener-policy"),
            HeaderValue::from_static("same-origin"),
        ))
        .layer(CompressionLayer::new())
        .with_state(state)
}

async fn api_not_found() -> AppError {
    AppError::NotFound("No such API endpoint.".into())
}

async fn not_found() -> (StatusCode, &'static str) {
    (StatusCode::NOT_FOUND, "Not found")
}

// ------------------------------------------------------------------ sign-in

async fn session_info(State(app): State<AppState>, headers: HeaderMap) -> ApiResult<SessionInfo> {
    let hash = auth::cookie_token(&headers).map(|t| auth::token_hash(&t));
    let now = now_secs();
    let (claude_configured, gemini_configured) = (
        app.ai.configured(Provider::Claude),
        app.ai.configured(Provider::Gemini),
    );
    let info = app
        .db
        .call(move |c| {
            let user = match hash {
                Some(h) => db::find_auth_session(c, &h, now)?.map(|s| UserInfo {
                    username: s.username,
                    claude_configured,
                    gemini_configured,
                }),
                None => None,
            };
            Ok(SessionInfo {
                user,
                setup_required: db::count_users(c)? == 0,
            })
        })
        .await?;
    Ok(Json(info))
}

async fn login(
    State(app): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<LoginRequest>,
) -> Result<Response, AppError> {
    let wrong = || AppError::Unauthorized("Wrong username or password.".into());
    let username = body.username.trim().to_string();
    let key = username.to_lowercase();
    app.throttle.check(&key)?;
    if username.is_empty() || username.len() > 64 || body.password.len() > MAX_PASSWORD_BYTES {
        app.throttle.fail(&key);
        return Err(wrong());
    }
    let lookup = username.clone();
    let user = app.db.call(move |c| Ok(db::find_user(c, &lookup)?)).await?;
    let password = body.password;
    let user = tokio::task::spawn_blocking(move || match user {
        Some(u) if auth::verify_password(&password, &u.password_hash) => Some(u),
        Some(_) => None,
        None => {
            auth::verify_dummy(&password);
            None
        }
    })
    .await
    .map_err(|e| AppError::Internal(format!("password check failed: {e}")))?;
    let Some(user) = user else {
        app.throttle.fail(&key);
        tracing::warn!("failed sign-in attempt");
        return Err(wrong());
    };
    app.throttle.clear(&key);

    let token = auth::new_token()?;
    let hash = auth::token_hash(&token);
    let now = now_secs();
    let user_agent: String = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .chars()
        .take(200)
        .collect();
    let user_id = user.id;
    app.db
        .call(move |c| {
            db::purge_expired_sessions(c, now)?;
            db::create_auth_session(c, &hash, user_id, now, now + SESSION_SECS, &user_agent)?;
            Ok(())
        })
        .await?;
    tracing::info!("{} signed in", user.username);
    let mut res = Json(user_info(&app, user.username)).into_response();
    res.headers_mut().append(
        header::SET_COOKIE,
        auth::session_cookie(&token, auth::is_https(&headers)),
    );
    Ok(res)
}

async fn logout(State(app): State<AppState>, headers: HeaderMap) -> Result<Response, AppError> {
    if let Some(token) = auth::cookie_token(&headers) {
        let hash = auth::token_hash(&token);
        app.db
            .call(move |c| Ok(db::delete_auth_session(c, &hash)?))
            .await?;
    }
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().append(
        header::SET_COOKIE,
        auth::clear_cookie(auth::is_https(&headers)),
    );
    Ok(res)
}

async fn logout_all(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let ended = app
        .db
        .call(move |c| Ok(db::delete_user_sessions(c, user.id, None)?))
        .await?;
    tracing::info!("signed out {ended} session(s)");
    let mut res = StatusCode::NO_CONTENT.into_response();
    res.headers_mut().append(
        header::SET_COOKIE,
        auth::clear_cookie(auth::is_https(&headers)),
    );
    Ok(res)
}

async fn change_password(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<ChangePassword>,
) -> Result<StatusCode, AppError> {
    let key = user.username.to_lowercase();
    app.throttle.check(&key)?;
    if body.new.chars().count() < MIN_PASSWORD_CHARS {
        return Err(AppError::BadRequest(format!(
            "Use at least {MIN_PASSWORD_CHARS} characters for the new password."
        )));
    }
    if body.new.len() > MAX_PASSWORD_BYTES || body.current.len() > MAX_PASSWORD_BYTES {
        return Err(AppError::BadRequest("That password is too long.".into()));
    }
    let uid = user.id;
    let row = app
        .db
        .call(move |c| Ok(db::find_user(c, &user.username)?))
        .await?
        .ok_or_else(AppError::signed_out)?;
    let (current, new) = (body.current, body.new);
    let hash = tokio::task::spawn_blocking(move || {
        if auth::verify_password(&current, &row.password_hash) {
            auth::hash_password(&new).map(Some)
        } else {
            Ok(None)
        }
    })
    .await
    .map_err(|e| AppError::Internal(format!("password task failed: {e}")))?
    .map_err(AppError::Internal)?;
    let Some(hash) = hash else {
        // 400, not 401: a typo here must not sign you out.
        app.throttle.fail(&key);
        return Err(AppError::BadRequest(
            "Your current password is wrong.".into(),
        ));
    };
    let keep = user.token_hash;
    app.db
        .call(move |c| {
            db::set_password(c, uid, &hash)?;
            db::delete_user_sessions(c, uid, Some(&keep))?;
            Ok(())
        })
        .await?;
    tracing::info!("password changed; other sessions signed out");
    Ok(StatusCode::NO_CONTENT)
}

// ------------------------------------------------------------------ data

async fn get_data(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> ApiResult<AppData> {
    Ok(Json(
        app.db
            .call(move |c| Ok(db::load_app_data(c, user.id)?))
            .await?,
    ))
}

async fn put_settings(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(mut settings): Json<Settings>,
) -> ApiResult<Settings> {
    settings.sanitize();
    let s = settings.clone();
    app.db
        .call(move |c| Ok(db::save_settings(c, user.id, &s)?))
        .await?;
    Ok(Json(settings))
}

async fn record_session(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<RecordSession>,
) -> Result<StatusCode, AppError> {
    let a = &body.analysis;
    if a.chars == 0
        || a.chars > 200_000
        || a.keys.len() > 2_000
        || a.bigrams.len() > 20_000
        || a.words.len() > 50_000
    {
        return Err(AppError::BadRequest(
            "That session doesn't look valid.".into(),
        ));
    }
    if body.passage_id.as_deref().is_some_and(|id| !valid_id(id)) {
        return Err(AppError::BadRequest("Invalid passage id.".into()));
    }
    if body.summary.kind.len() > 20 || body.summary.title.chars().count() > 300 {
        return Err(AppError::BadRequest(
            "That session doesn't look valid.".into(),
        ));
    }
    app.db
        .call(move |c| Ok(db::record_session(c, user.id, &body)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reset_stats(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<StatusCode, AppError> {
    app.db
        .call(move |c| Ok(db::reset_stats(c, user.id)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn add_passage(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(p): Json<SavedPassage>,
) -> ApiResult<PassageId> {
    p.validate().map_err(AppError::BadRequest)?;
    let id = app
        .db
        .call(move |c| Ok(db::add_passage(c, user.id, &p)?))
        .await?;
    Ok(Json(PassageId { id }))
}

async fn delete_passage(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(id): Path<String>,
) -> Result<StatusCode, AppError> {
    if app
        .db
        .call(move |c| Ok(db::delete_passage(c, user.id, &id)?))
        .await?
    {
        Ok(StatusCode::NO_CONTENT)
    } else {
        Err(AppError::NotFound(
            "That passage isn't in your library.".into(),
        ))
    }
}

async fn add_words(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<AddWords>,
) -> ApiResult<Added> {
    if body.words.len() > 5_000 || body.words.iter().map(String::len).sum::<usize>() > 200_000 {
        return Err(AppError::BadRequest("Too many words at once.".into()));
    }
    let ts = now_ms();
    let added = app
        .db
        .call(move |c| Ok(db::add_words(c, user.id, &body.words, ts)?))
        .await?;
    Ok(Json(Added { added }))
}

async fn delete_word(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Path(word): Path<String>,
) -> Result<StatusCode, AppError> {
    app.db
        .call(move |c| Ok(db::delete_word(c, user.id, &word)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_words(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<StatusCode, AppError> {
    app.db
        .call(move |c| Ok(db::clear_words(c, user.id)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn clear_library(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<StatusCode, AppError> {
    app.db
        .call(move |c| Ok(db::clear_library(c, user.id)?))
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn reset_usage(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> ApiResult<Ledger> {
    let ledger = app
        .db
        .call(move |c| {
            db::reset_usage(c, user.id)?;
            Ok(db::load_ledger(c, user.id)?)
        })
        .await?;
    Ok(Json(ledger))
}

async fn export(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
) -> Result<Response, AppError> {
    let now = now_ms();
    let backup = app
        .db
        .call(move |c| Ok(db::export(c, user.id, now)?))
        .await?;
    let json =
        serde_json::to_string_pretty(&backup).map_err(|e| AppError::Internal(e.to_string()))?;
    let filename = format!("typing-coach-backup-{}.json", date_from_unix_ms(now));
    let disposition = HeaderValue::from_str(&format!("attachment; filename=\"{filename}\""))
        .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/json"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
        ],
        json,
    )
        .into_response())
}

async fn import(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(backup): Json<Backup>,
) -> ApiResult<AppData> {
    let data = app
        .db
        .call(move |c| {
            let skipped = db::import(c, user.id, &backup)?;
            if skipped > 0 {
                tracing::warn!("import skipped {skipped} invalid passage(s)");
            }
            Ok(db::load_app_data(c, user.id)?)
        })
        .await?;
    Ok(Json(data))
}

/// `2026-12-07` (UTC).
fn date_from_unix_ms(ms: f64) -> String {
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = (ms / 86_400_000.0).floor() as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

// ------------------------------------------------------------------ Claude and Gemini

fn user_info(app: &AppState, username: String) -> UserInfo {
    UserInfo {
        username,
        claude_configured: app.ai.configured(Provider::Claude),
        gemini_configured: app.ai.configured(Provider::Gemini),
    }
}

fn not_configured(provider: Provider) -> AppError {
    AppError::Unavailable(format!(
        "The server has no {} API key. Add {} to the .env file next to the server and restart it.",
        provider.label(),
        provider.key_var()
    ))
}

async fn generate(
    State(app): State<AppState>,
    Extension(user): Extension<CurrentUser>,
    Json(body): Json<GenerateBody>,
) -> ApiResult<GenerateResponse> {
    let cfg = body.config;
    let mut req = body.request;
    cfg.validate().map_err(AppError::BadRequest)?;
    req.avoid_titles.clear(); // filled in from the database below
    req.validate().map_err(AppError::BadRequest)?;
    if !app.ai.configured(cfg.provider()) {
        return Err(not_configured(cfg.provider()));
    }
    let uid = user.id;
    req.avoid_titles = app
        .db
        .call(move |c| Ok(db::recent_titles(c, uid, 8)?))
        .await?;

    // Run the call in its own task: if the browser goes away mid-call, the
    // passage is still recorded (and its cost counted).
    let task = tokio::spawn(async move {
        let started = Instant::now();
        let g = app
            .ai
            .generate(&cfg, &req)
            .await
            .map_err(|e| AppError::Upstream(e.to_string()))?;
        let latency_ms = started.elapsed().as_secs_f64() * 1000.0;
        // Price by the model that answered (a Claude fallback model, say), unless
        // it isn't in the price table (Gemini may report a dated version).
        let model = if model_info(&g.model).is_some() {
            g.model.clone()
        } else {
            cfg.model.clone()
        };
        let cost = pricing::cost(&g.usage, &model, cfg.cache_ttl);
        let record = CallRecord {
            ts: now_ms(),
            model,
            usage: g.usage.clone(),
            cost: cost.total,
            saved: cost.saved(),
            latency_ms,
            fell_back: g.fell_back,
        };
        let (rec, passage, category) = (record.clone(), g.passage.clone(), req.category.clone());
        let ledger = app
            .db
            .call(move |c| {
                db::insert_generation(c, uid, &rec, &cfg, &category, &passage)?;
                Ok(db::load_ledger(c, uid)?)
            })
            .await?;
        tracing::info!(
            "passage \"{}\" by {} · {} cached tokens read · ${:.4}",
            g.passage.title,
            record.model,
            record.usage.cache_read_input_tokens,
            record.cost
        );
        Ok::<_, AppError>(GenerateResponse {
            passage: g.passage,
            record,
            ledger,
        })
    });
    let res = task
        .await
        .map_err(|e| AppError::Internal(format!("generation task failed: {e}")))??;
    Ok(Json(res))
}

async fn check_key(
    State(app): State<AppState>,
    Json(body): Json<CheckKey>,
) -> ApiResult<KeyStatus> {
    let Some(model) = model_info(&body.model).filter(|m| m.selectable) else {
        return Err(AppError::BadRequest(format!(
            "Unsupported model {:?}.",
            body.model
        )));
    };
    if !app.ai.configured(model.provider) {
        return Err(not_configured(model.provider));
    }
    let display_name = app
        .ai
        .model_name(model.id)
        .await
        .map_err(|e| AppError::Upstream(e.to_string()))?;
    Ok(Json(KeyStatus { display_name }))
}

#[cfg(test)]
mod tests {
    use super::date_from_unix_ms;

    #[test]
    fn dates() {
        assert_eq!(date_from_unix_ms(0.0), "1970-01-01");
        assert_eq!(date_from_unix_ms(1_796_601_600_000.0), "2026-12-07");
        assert_eq!(date_from_unix_ms(951_782_400_000.0), "2000-02-29");
    }
}
