//! Typing Coach server.
//!
//! * serves the web app that `trunk build` writes to `dist/`
//! * stores settings, statistics, the library and API usage in SQLite ([`db`])
//! * signs you in with a password and an HttpOnly session cookie ([`auth`])
//! * makes the Claude and Gemini API calls, so no API key ever reaches the
//!   browser ([`ai`], [`claude`], [`gemini`])

pub mod ai;
pub mod auth;
pub mod claude;
pub mod db;
pub mod error;
pub mod gemini;
pub mod routes;
pub mod web;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

pub use routes::router;

/// Shared by every request handler.
#[derive(Clone)]
pub struct AppState {
    pub db: db::Db,
    pub ai: Arc<ai::Ai>,
    pub throttle: Arc<auth::Throttle>,
    /// Directory with the built web app.
    pub dist: Arc<PathBuf>,
}

impl AppState {
    pub fn new(db: db::Db, ai: ai::Ai, dist: PathBuf) -> Self {
        AppState {
            db,
            ai: Arc::new(ai),
            throttle: Arc::new(auth::Throttle::default()),
            dist: Arc::new(dist),
        }
    }
}

/// Unix epoch milliseconds (the unit the web app uses for timestamps).
pub fn now_ms() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64() * 1000.0)
        .unwrap_or(0.0)
}

/// Unix epoch seconds (used for sign-in sessions).
pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
