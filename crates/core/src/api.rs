//! JSON shapes shared by the web app and the server (`/api/...`).

use serde::{Deserialize, Serialize};

use crate::analysis::SessionAnalysis;
use crate::library::Library;
use crate::pricing::{CallRecord, Ledger};
use crate::profile::{Profile, SessionSummary};
use crate::prompt::{ApiConfig, GeneratedPassage, GenerationRequest};
use crate::settings::Settings;

/// `GET /api/session`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionInfo {
    pub user: Option<UserInfo>,
    /// No account exists yet: create one with the server's `user add` command.
    pub setup_required: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UserInfo {
    pub username: String,
    /// The server has a Claude API key (`ANTHROPIC_API_KEY`).
    pub claude_configured: bool,
    /// The server has a Gemini API key (`GEMINI_API_KEY`).
    pub gemini_configured: bool,
}

/// `POST /api/login`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

/// `POST /api/password`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ChangePassword {
    pub current: String,
    pub new: String,
}

/// Shortest password the server accepts.
pub const MIN_PASSWORD_CHARS: usize = 10;

/// `GET /api/data`: everything the app shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppData {
    pub settings: Settings,
    pub profile: Profile,
    pub library: Library,
    pub ledger: Ledger,
}

/// `POST /api/sessions`: a finished typing session.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RecordSession {
    pub analysis: SessionAnalysis,
    pub summary: SessionSummary,
    /// The saved passage that was practised, if any.
    #[serde(default)]
    pub passage_id: Option<String>,
}

/// `POST /api/words`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct AddWords {
    pub words: Vec<String>,
}

/// Reply to `POST /api/words`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Added {
    pub added: usize,
}

/// Reply to `POST /api/passages` (the id of the saved passage, which is the
/// existing one when the same text was already saved).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PassageId {
    pub id: String,
}

/// `POST /api/generate`
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GenerateBody {
    pub config: ApiConfig,
    pub request: GenerationRequest,
}

/// Reply to `POST /api/generate`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GenerateResponse {
    pub passage: GeneratedPassage,
    /// Tokens, cost and cache savings of this call.
    pub record: CallRecord,
    /// Updated running totals.
    pub ledger: Ledger,
}

/// `POST /api/check-key`: checks the key of the provider that serves `model`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CheckKey {
    pub model: String,
}

/// Reply to `POST /api/check-key`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeyStatus {
    pub display_name: String,
}

/// Body of every failed API call.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

pub const BACKUP_APP: &str = "typing-coach";

/// Backup file (`GET /api/export`, `POST /api/import`). The browser-only version
/// exported the same format, so its backups import cleanly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Backup {
    pub app: String,
    pub version: u32,
    pub exported_ts: f64,
    #[serde(default)]
    pub settings: Option<Settings>,
    #[serde(default)]
    pub profile: Option<Profile>,
    #[serde(default)]
    pub library: Option<Library>,
    #[serde(default)]
    pub ledger: Option<Ledger>,
}
