//! Global app state (Leptos signals), persistence and the main actions.

use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::{Deserialize, Serialize};
use typing_core::analysis::SessionAnalysis;
use typing_core::api::{
    AddWords, Added, AppData, GenerateBody, GenerateResponse, PassageId, RecordSession,
    SessionInfo, UserInfo,
};
use typing_core::code::{self, Language};
use typing_core::drills::{self, Drill};
use typing_core::endless::EndlessSource;
use typing_core::endurance::Endurance;
use typing_core::excel::{self, ExcelLevel};
use typing_core::library::{bankable, Library, SavedPassage};
use typing_core::numbers::{self, NumberStyle};
use typing_core::paragraphs::{self, ParagraphStyle};
use typing_core::pricing::{self, Ledger, Provider};
use typing_core::profile::Profile;
use typing_core::prompt::{self, ApiConfig, GenerationRequest, MAX_PRACTICE_WORDS};
use typing_core::rng::Rng;
use typing_core::settings::Settings;
use typing_core::text::{normalize, normalize_lines, LineMode, TextStyle};

use crate::api::{self, ApiError};
use crate::storage::{self, KEY_API, KEY_CURRENT};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Practice,
    Insights,
    Library,
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SourceTab {
    /// A passage written by Claude or Gemini.
    Ai,
    Drills,
    Saved,
    Custom,
    Excel,
    Code,
    Numbers,
    Paragraphs,
    Endless,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DrillKind {
    WeakKeys,
    ProblemWords,
    WordBank,
    CommonWords,
    Mistakes,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum TextKind {
    Ai {
        category: String,
    },
    Drill(DrillKind),
    Saved {
        id: String,
    },
    Custom,
    Excel(ExcelLevel),
    Code(Language),
    Numbers(NumberStyle),
    Paragraphs(ParagraphStyle),
    /// Text that keeps coming until you stop (the text is made as you type).
    Endless(EndlessSource),
}

impl TextKind {
    pub fn label(&self) -> &'static str {
        match self {
            TextKind::Ai { .. } => "ai",
            TextKind::Drill(_) => "drill",
            TextKind::Saved { .. } => "library",
            TextKind::Custom => "custom",
            TextKind::Excel(_) => "excel",
            TextKind::Code(_) => "code",
            TextKind::Numbers(_) => "numbers",
            TextKind::Paragraphs(_) => "paragraphs",
            TextKind::Endless(_) => "endless",
        }
    }
}

/// The text currently loaded for practice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PracticeText {
    pub title: String,
    pub text: String,
    pub kind: TextKind,
    #[serde(default)]
    pub takeaway: String,
    #[serde(default)]
    pub source: String,
    /// What a drill or targeted passage focuses on.
    #[serde(default)]
    pub focus: String,
    /// Prose, code, formulas or numbers: how it's shown and which words count.
    #[serde(default)]
    pub style: TextStyle,
}

impl PracticeText {
    /// Built-in practice (drills, formulas, code, numbers, lines).
    pub fn from_drill(d: Drill, kind: TextKind, style: TextStyle) -> Self {
        PracticeText {
            title: d.title,
            text: d.text,
            kind,
            takeaway: String::new(),
            source: String::new(),
            focus: d.focus,
            style,
        }
    }

    pub fn category(&self) -> String {
        match &self.kind {
            TextKind::Ai { category } => category.clone(),
            TextKind::Drill(_) => "drill".into(),
            TextKind::Saved { .. } => "saved".into(),
            TextKind::Custom if self.style == TextStyle::Code => "code".into(),
            TextKind::Custom => "pasted".into(),
            TextKind::Excel(_) => "excel".into(),
            TextKind::Code(_) => "code".into(),
            TextKind::Numbers(_) => "numbers".into(),
            TextKind::Paragraphs(_) => "paragraphs".into(),
            TextKind::Endless(_) => "endless".into(),
        }
    }
}

/// What an endless session adds to its results.
#[derive(Clone, Debug, PartialEq)]
pub struct EndlessResult {
    /// How speed held up (sessions of a minute or more).
    pub endurance: Option<Endurance>,
    /// From the first key press to the last, breaks included.
    pub total_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SessionResult {
    pub text: PracticeText,
    pub analysis: SessionAnalysis,
    pub new_best: bool,
    /// Set for endless sessions.
    pub endless: Option<EndlessResult>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Toast {
    pub id: u64,
    pub kind: ToastKind,
    pub message: String,
}

/// Where the app stands with the server.
#[derive(Clone, Debug, PartialEq)]
pub enum Auth {
    /// Asking the server who is signed in.
    Checking,
    /// The server couldn't be reached at start-up.
    Offline,
    SignedOut {
        /// No account exists yet (create one with the server's `user add`).
        setup_required: bool,
    },
    SignedIn {
        username: String,
        /// The server has a Claude API key.
        claude_ready: bool,
        /// The server has a Gemini API key.
        gemini_ready: bool,
    },
}

fn ready_in(auth: &Auth, provider: Provider) -> bool {
    match auth {
        Auth::SignedIn {
            claude_ready,
            gemini_ready,
            ..
        } => match provider {
            Provider::Claude => *claude_ready,
            Provider::Gemini => *gemini_ready,
        },
        _ => false,
    }
}

#[derive(Clone, Copy)]
pub struct AppState {
    pub auth: RwSignal<Auth>,
    /// Settings, statistics and the library have arrived from the server.
    pub loaded: RwSignal<bool>,
    pub view: RwSignal<View>,
    pub source_tab: RwSignal<SourceTab>,
    pub settings: RwSignal<Settings>,
    pub profile: RwSignal<Profile>,
    pub library: RwSignal<Library>,
    pub ledger: RwSignal<Ledger>,
    pub current: RwSignal<Option<PracticeText>>,
    pub result: RwSignal<Option<SessionResult>>,
    /// Bumped to restart the typing area with the same text.
    pub run: RwSignal<u64>,
    pub generating: RwSignal<bool>,
    pub gen_error: RwSignal<Option<String>>,
    pub toasts: RwSignal<Vec<Toast>>,
    counter: StoredValue<u64>,
    /// The settings the server last confirmed (changes are sent after a short pause).
    saved_settings: StoredValue<Option<Settings>>,
    settings_seq: StoredValue<u64>,
}

/// High-resolution monotonic clock in milliseconds.
pub fn perf_now() -> f64 {
    web_sys::window()
        .and_then(|w| w.performance())
        .map(|p| p.now())
        .unwrap_or_else(js_sys::Date::now)
}

/// Wall-clock time (Unix epoch milliseconds).
pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

/// `1:05`, `12:40`, `1:02:03`
pub fn fmt_duration(ms: f64) -> String {
    let total = (ms / 1000.0).round().max(0.0) as u64;
    let (h, m, s) = (total / 3600, (total % 3600) / 60, total % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// `Today 14:05`, `Dec 7 14:05`
pub fn fmt_date(ts: f64) -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    if ts <= 0.0 {
        return String::new();
    }
    let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(ts));
    let now = js_sys::Date::new_0();
    let time = format!("{:02}:{:02}", d.get_hours(), d.get_minutes());
    let same_day = d.get_full_year() == now.get_full_year()
        && d.get_month() == now.get_month()
        && d.get_date() == now.get_date();
    if same_day {
        format!("Today {time}")
    } else if d.get_full_year() == now.get_full_year() {
        format!(
            "{} {} {time}",
            MONTHS[d.get_month() as usize % 12],
            d.get_date()
        )
    } else {
        format!(
            "{} {}, {}",
            MONTHS[d.get_month() as usize % 12],
            d.get_date(),
            d.get_full_year()
        )
    }
}

/// `12,345`
pub fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Display name for a session kind stored in the history.
pub fn kind_label(kind: &str) -> &'static str {
    match kind {
        "ai" => "AI passage",
        "drill" => "Drill",
        "library" => "Saved",
        "excel" => "Excel",
        "code" => "Code",
        "numbers" => "Numbers",
        "paragraphs" => "Paragraphs",
        "endless" => "Endless",
        _ => "Your text",
    }
}

impl AppState {
    pub fn new() -> Self {
        // The browser-only version could keep the Claude key here; the server holds it now.
        storage::remove(KEY_API);
        let state = AppState {
            auth: RwSignal::new(Auth::Checking),
            loaded: RwSignal::new(false),
            view: RwSignal::new(View::Practice),
            source_tab: RwSignal::new(SourceTab::Ai),
            settings: RwSignal::new(Settings::default()),
            profile: RwSignal::new(Profile::default()),
            library: RwSignal::new(Library::default()),
            ledger: RwSignal::new(Ledger::default()),
            current: RwSignal::new(storage::load(KEY_CURRENT)),
            result: RwSignal::new(None),
            run: RwSignal::new(0),
            generating: RwSignal::new(false),
            gen_error: RwSignal::new(None),
            toasts: RwSignal::new(Vec::new()),
            counter: StoredValue::new(0),
            saved_settings: StoredValue::new(None),
            settings_seq: StoredValue::new(0),
        };
        state.persist();
        state.bootstrap();
        state
    }

    fn persist(&self) {
        let s = *self;
        // The text on screen is remembered per browser, so a reload keeps it.
        Effect::new(move |_| {
            s.current.with(|v| match v {
                Some(t) => storage::save(KEY_CURRENT, t),
                None => storage::remove(KEY_CURRENT),
            })
        });
        // Settings go to the server 400 ms after the last change.
        Effect::new(move |_| {
            let current = s.settings.get();
            if !s.loaded.get_untracked()
                || s.saved_settings
                    .with_value(|v| v.as_ref() == Some(&current))
            {
                return;
            }
            s.settings_seq.update_value(|n| *n += 1);
            let seq = s.settings_seq.get_value();
            set_timeout(
                move || {
                    if s.settings_seq.get_value() == seq && s.loaded.get_untracked() {
                        s.save_settings();
                    }
                },
                std::time::Duration::from_millis(400),
            );
        });
    }

    fn save_settings(&self) {
        let s = *self;
        let sent = self.settings.get_untracked();
        spawn_local(async move {
            match api::put::<_, Settings>("/api/settings", &sent).await {
                Ok(stored) => {
                    s.saved_settings.set_value(Some(stored.clone()));
                    // The server corrects out-of-range values; show what it kept.
                    if stored != sent && s.settings.get_untracked() == sent {
                        s.settings.set(stored);
                    }
                }
                Err(e) => s.report(&e, "Couldn't save your settings"),
            }
        });
    }

    /// Ask the server who is signed in, then load their data.
    pub fn bootstrap(&self) {
        let s = *self;
        self.auth.set(Auth::Checking);
        spawn_local(async move {
            match api::get::<SessionInfo>("/api/session").await {
                Ok(SessionInfo { user: Some(u), .. }) => s.signed_in(u).await,
                Ok(SessionInfo {
                    user: None,
                    setup_required,
                }) => s.auth.set(Auth::SignedOut { setup_required }),
                Err(_) => s.auth.set(Auth::Offline),
            }
        });
    }

    /// After signing in: remember who, then fetch everything.
    pub async fn signed_in(&self, user: UserInfo) {
        self.auth.set(Auth::SignedIn {
            username: user.username,
            claude_ready: user.claude_configured,
            gemini_ready: user.gemini_configured,
        });
        match api::get::<AppData>("/api/data").await {
            Ok(d) => self.apply_data(d),
            Err(ApiError::SignedOut(_)) => self.signed_out(None),
            Err(_) => self.auth.set(Auth::Offline),
        }
    }

    /// Replace everything shown with what the server sent.
    pub fn apply_data(&self, d: AppData) {
        self.saved_settings.set_value(Some(d.settings.clone()));
        let mut settings = d.settings;
        // If only the other provider has a key on the server, use that one (the
        // change is saved like any other).
        let chosen = settings.provider;
        if !self.auth.with_untracked(|a| ready_in(a, chosen))
            && self.auth.with_untracked(|a| ready_in(a, chosen.other()))
        {
            settings.provider = chosen.other();
        }
        self.settings.set(settings);
        self.profile.set(d.profile);
        self.library.set(d.library);
        self.ledger.set(d.ledger);
        self.loaded.set(true);
    }

    /// Reload statistics, library and usage after a change the server refused.
    pub fn resync(&self) {
        let s = *self;
        spawn_local(async move {
            if let Ok(d) = api::get::<AppData>("/api/data").await {
                s.profile.set(d.profile);
                s.library.set(d.library);
                s.ledger.set(d.ledger);
            }
        });
    }

    /// Back to the sign-in page. Nothing of the account stays in memory.
    pub fn signed_out(&self, message: Option<&str>) {
        self.loaded.set(false);
        self.saved_settings.set_value(None);
        self.auth.set(Auth::SignedOut {
            setup_required: false,
        });
        self.profile.set(Profile::default());
        self.library.set(Library::default());
        self.ledger.set(Ledger::default());
        self.result.set(None);
        self.gen_error.set(None);
        self.generating.set(false);
        if let Some(m) = message {
            self.toast(ToastKind::Info, m);
        }
    }

    /// Sign out on this device.
    pub fn sign_out(&self) {
        let s = *self;
        spawn_local(async move {
            let _ = api::post_empty("/api/logout").await;
            s.current.set(None);
            s.signed_out(Some("Signed out"));
        });
    }

    /// Show an API failure. A 401 means the session ended, so go to sign-in.
    pub fn report(&self, e: &ApiError, what: &str) {
        match e {
            ApiError::SignedOut(_) => self.signed_out(Some("Your session ended. Sign in again.")),
            e => self.toast(ToastKind::Error, format!("{what}: {e}")),
        }
    }

    pub fn username(&self) -> String {
        self.auth.with(|a| match a {
            Auth::SignedIn { username, .. } => username.clone(),
            _ => String::new(),
        })
    }

    /// The server has an API key for this provider.
    pub fn provider_ready(&self, provider: Provider) -> bool {
        self.auth.with(|a| ready_in(a, provider))
    }

    /// Who writes passages (from settings).
    pub fn provider(&self) -> Provider {
        self.settings.with(|s| s.provider)
    }

    /// The chosen provider can write passages (the server has its key).
    pub fn ai_ready(&self) -> bool {
        self.provider_ready(self.provider())
    }

    fn next_id(&self) -> u64 {
        self.counter.update_value(|c| *c += 1);
        self.counter.get_value()
    }

    /// A fresh random seed for drills.
    pub fn seed(&self) -> u64 {
        (js_sys::Math::random() * 9_007_199_254_740_991.0) as u64 ^ self.next_id()
    }

    pub fn toast(&self, kind: ToastKind, message: impl Into<String>) {
        let id = self.next_id();
        self.toasts.update(|t| {
            t.push(Toast {
                id,
                kind,
                message: message.into(),
            });
            if t.len() > 4 {
                t.remove(0);
            }
        });
        let toasts = self.toasts;
        set_timeout(
            move || toasts.update(|t| t.retain(|x| x.id != id)),
            std::time::Duration::from_millis(if kind == ToastKind::Error { 7000 } else { 4200 }),
        );
    }

    /// Load a text into the typing area.
    pub fn start_text(&self, t: PracticeText) {
        self.current.set(Some(t));
        self.result.set(None);
        self.run.update(|r| *r += 1);
        self.view.set(View::Practice);
        if let Some(w) = web_sys::window() {
            w.scroll_to_with_x_and_y(0.0, 0.0);
        }
    }

    /// Restart the current text from the beginning.
    pub fn restart(&self) {
        self.result.set(None);
        self.run.update(|r| *r += 1);
    }

    pub fn build_drill(&self, kind: DrillKind) -> Drill {
        let mut rng = Rng::new(self.seed());
        let n = self
            .settings
            .with_untracked(|s| s.drill_words)
            .clamp(10, 200);
        self.profile.with_untracked(|p| match kind {
            DrillKind::WeakKeys => drills::weak_keys_drill(p, &mut rng, n),
            DrillKind::ProblemWords => drills::problem_words_drill(p, &mut rng, n),
            DrillKind::CommonWords => drills::common_words_drill(&mut rng, n),
            DrillKind::WordBank => {
                let words = self.library.with_untracked(|l| l.word_strings());
                drills::word_list_drill(&words, &mut rng, n, "Word bank")
            }
            DrillKind::Mistakes => match self
                .result
                .with_untracked(|r| r.as_ref().map(|r| r.analysis.clone()))
            {
                Some(a) => drills::mistakes_drill(&a, p, &mut rng, n),
                None => drills::weak_keys_drill(p, &mut rng, n),
            },
        })
    }

    pub fn start_drill(&self, kind: DrillKind) {
        if kind == DrillKind::WordBank && self.library.with_untracked(|l| l.words.is_empty()) {
            self.toast(
                ToastKind::Info,
                "Your word bank is empty. Add words from results, Insights or the Library.",
            );
            return;
        }
        let d = self.build_drill(kind);
        self.start_text(PracticeText::from_drill(
            d,
            TextKind::Drill(kind),
            TextStyle::Prose,
        ));
    }

    /// Title of the text on screen, so "next" can pick a different one.
    fn current_title(&self) -> String {
        self.current
            .with_untracked(|c| c.as_ref().map(|t| t.title.clone()))
            .unwrap_or_default()
    }

    /// Words per drill, also the length of number and line-break practice.
    fn drill_words(&self) -> usize {
        self.settings
            .with_untracked(|s| s.drill_words)
            .clamp(10, 200)
    }

    /// A fresh set of Excel formulas at the chosen level.
    pub fn start_excel(&self) {
        let level = self.settings.with_untracked(|s| s.excel_level);
        let mut rng = Rng::new(self.seed());
        let d = excel::formula_drill(level, &mut rng, level.formulas());
        self.start_text(PracticeText::from_drill(
            d,
            TextKind::Excel(level),
            TextStyle::Formulas,
        ));
    }

    /// A code snippet in the chosen language (a different one from the last).
    pub fn start_code(&self) {
        let lang = self.settings.with_untracked(|s| s.code_language);
        let mut rng = Rng::new(self.seed());
        let d = code::snippet_drill(lang, &mut rng, &self.current_title());
        self.start_text(PracticeText::from_drill(
            d,
            TextKind::Code(lang),
            TextStyle::Code,
        ));
    }

    /// Number practice in the chosen style. Digit groups favour the digits you
    /// miss or hesitate on.
    pub fn start_numbers(&self) {
        let style = self.settings.with_untracked(|s| s.number_style);
        let weights = self.profile.with_untracked(numbers::digit_weights);
        let mut rng = Rng::new(self.seed());
        let d = numbers::number_drill(style, &mut rng, self.drill_words(), &weights);
        self.start_text(PracticeText::from_drill(
            d,
            TextKind::Numbers(style),
            TextStyle::Numbers,
        ));
    }

    /// A multi-line document, or a drill of short lines.
    pub fn start_paragraphs(&self) {
        let style = self.settings.with_untracked(|s| s.paragraph_style);
        let mut rng = Rng::new(self.seed());
        let d = match style {
            ParagraphStyle::Documents => {
                paragraphs::document_drill(&mut rng, &self.current_title())
            }
            ParagraphStyle::Lines => paragraphs::line_drill(&mut rng, self.drill_words()),
        };
        self.start_text(PracticeText::from_drill(
            d,
            TextKind::Paragraphs(style),
            TextStyle::Prose,
        ));
    }

    /// Endless practice from the chosen source: text keeps coming until you stop.
    /// The typing area makes the text as you go.
    pub fn start_endless(&self) {
        let source = self.settings.with_untracked(|s| s.endless_source);
        self.start_text(PracticeText {
            title: format!("Endless · {}", source.label()),
            text: String::new(),
            kind: TextKind::Endless(source),
            takeaway: String::new(),
            source: String::new(),
            focus: String::new(),
            style: TextStyle::Prose,
        });
    }

    /// Practise code the user pasted (line breaks and indentation kept).
    pub fn practice_code(&self, raw: &str, save: bool) -> bool {
        let text = normalize_lines(raw, LineMode::Code);
        if text.chars().filter(|c| !c.is_whitespace()).count() < 2 {
            self.toast(ToastKind::Error, "Paste some code first.");
            return false;
        }
        let first: String = text
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(40)
            .collect();
        let t = PracticeText {
            title: format!("Your code · {first}"),
            focus: code::describe(&text),
            text,
            kind: TextKind::Custom,
            takeaway: String::new(),
            source: String::new(),
            style: TextStyle::Code,
        };
        if save {
            self.save_text(&t);
        }
        self.start_text(t);
        true
    }

    /// The per-request part of a passage request, from settings and your profile.
    pub fn build_request(&self) -> GenerationRequest {
        let s = self.settings.get_untracked();
        let mut req = GenerationRequest {
            category: s.category.clone(),
            custom_topic: s.custom_topic.clone(),
            length: s.length,
            difficulty: s.difficulty,
            // The server adds the titles of your latest passages.
            ..Default::default()
        };
        if s.target_weak {
            self.profile.with_untracked(|p| {
                req.focus_keys = p
                    .weak_keys(5)
                    .into_iter()
                    .filter(|k| k.key.is_ascii_alphanumeric() || ",.;'".contains(k.key))
                    .take(4)
                    .map(|k| k.key)
                    .collect();
                req.focus_bigrams = p.weak_bigrams(3).into_iter().map(|b| b.bigram).collect();
                req.practice_words = p
                    .problem_words(6)
                    .into_iter()
                    .filter(|w| bankable(w))
                    .collect();
            });
            let mut bank = self.library.with_untracked(|l| l.word_strings());
            let mut rng = Rng::new(self.seed());
            rng.shuffle(&mut bank);
            for w in bank.into_iter().filter(|w| bankable(w)).take(3) {
                if !req.practice_words.contains(&w) {
                    req.practice_words.push(w);
                }
            }
            req.practice_words.truncate(MAX_PRACTICE_WORDS);
        }
        req
    }

    /// Ask the server for a new passage from Claude or Gemini. Cost and cache
    /// usage come back with it.
    pub fn generate(&self) {
        if self.generating.get_untracked() {
            return;
        }
        let provider = self.settings.with_untracked(|s| s.provider);
        if !self.auth.with_untracked(|a| ready_in(a, provider)) {
            self.gen_error.set(Some(format!(
                "{} isn't set up on the server yet. Settings → Passage writer explains how.",
                provider.label()
            )));
            return;
        }
        let config = ApiConfig::from(&self.settings.get_untracked());
        let request = self.build_request();
        if let Err(e) = config.validate().and_then(|_| request.validate()) {
            self.gen_error
                .set(Some(format!("Can't ask for this passage: {e}")));
            return;
        }
        let targeted = !(request.focus_keys.is_empty()
            && request.focus_bigrams.is_empty()
            && request.practice_words.is_empty());
        let focus = if targeted {
            let mut parts = Vec::new();
            if !request.focus_keys.is_empty() {
                let k: Vec<String> = request.focus_keys.iter().map(|c| c.to_string()).collect();
                parts.push(format!("keys {}", k.join(" ")));
            }
            if !request.focus_bigrams.is_empty() {
                parts.push(format!("pairs {}", request.focus_bigrams.join(" ")));
            }
            if !request.practice_words.is_empty() {
                parts.push(format!("words {}", request.practice_words.join(", ")));
            }
            format!("Targeted: {}", parts.join(" · "))
        } else {
            String::new()
        };
        let category = request.category.clone();
        self.generating.set(true);
        self.gen_error.set(None);
        let state = *self;
        spawn_local(async move {
            let result = api::post::<_, GenerateResponse>(
                "/api/generate",
                &GenerateBody { config, request },
            )
            .await;
            state.generating.set(false);
            match result {
                Ok(r) => {
                    state.ledger.set(r.ledger);
                    state
                        .library
                        .update(|l| l.push_recent_title(&r.passage.title));
                    let usage = &r.record.usage;
                    let cache_note = if usage.cache_hit() {
                        format!(
                            "Cache hit: {} prompt tokens read at a discount",
                            fmt_int(usage.cache_read_input_tokens)
                        )
                    } else if usage.cache_creation_input_tokens > 0 {
                        format!(
                            "Prompt cached ({} tokens) - your next passages will reuse it",
                            fmt_int(usage.cache_creation_input_tokens)
                        )
                    } else if pricing::provider_of(&r.record.model) == Provider::Gemini {
                        "Passage ready - no cache hit this time".to_string()
                    } else {
                        "Passage ready".to_string()
                    };
                    state.toast(
                        ToastKind::Success,
                        format!("{cache_note} · {}", pricing::format_usd(r.record.cost)),
                    );
                    if r.record.fell_back {
                        state.toast(
                            ToastKind::Info,
                            "The main model declined, so a fallback model wrote this passage.",
                        );
                    }
                    state.start_text(PracticeText {
                        title: r.passage.title,
                        text: r.passage.text,
                        kind: TextKind::Ai { category },
                        takeaway: r.passage.takeaway,
                        source: r.passage.source,
                        focus,
                        style: TextStyle::Prose,
                    });
                }
                Err(ApiError::SignedOut(_)) => {
                    state.signed_out(Some("Your session ended. Sign in again."))
                }
                Err(e) => state.gen_error.set(Some(e.to_string())),
            }
        });
    }

    /// Store a finished session on the server. The profile on screen was already
    /// updated with the same calculation.
    pub fn record_session(&self, rec: RecordSession) {
        let s = *self;
        spawn_local(async move {
            if let Err(e) = api::post_unit("/api/sessions", &rec).await {
                s.report(&e, "This session wasn't saved");
            }
        });
    }

    /// The saved passage with this text, if any.
    pub fn saved_id_for(&self, text: &str) -> Option<String> {
        self.library
            .with(|l| l.find_by_text(text).map(|p| p.id.clone()))
    }

    /// Save a practice text to the library. Returns the passage id.
    pub fn save_text(&self, t: &PracticeText) -> String {
        if let Some(id) = self
            .library
            .with_untracked(|l| l.find_by_text(&t.text).map(|p| p.id.clone()))
        {
            return id;
        }
        let id = format!("p{}-{}", now_ms() as u64, self.next_id());
        let passage = SavedPassage {
            id: id.clone(),
            title: t.title.clone(),
            text: t.text.clone(),
            category: t.category(),
            takeaway: t.takeaway.clone(),
            source: t.source.clone(),
            created_ts: now_ms(),
            ..Default::default()
        };
        if let Err(e) = passage.validate() {
            self.toast(ToastKind::Error, format!("Can't save this passage: {e}"));
            return id;
        }
        self.library.update(|l| {
            l.add_passage(passage.clone());
        });
        self.toast(ToastKind::Success, "Saved to your library");
        let s = *self;
        spawn_local(async move {
            match api::post::<_, PassageId>("/api/passages", &passage).await {
                Ok(r) if r.id != passage.id => s.library.update(|l| {
                    if let Some(p) = l.passages.iter_mut().find(|p| p.id == passage.id) {
                        p.id = r.id;
                    }
                }),
                Ok(_) => {}
                Err(e) => {
                    s.report(&e, "Couldn't save the passage");
                    s.resync();
                }
            }
        });
        id
    }

    pub fn delete_passage(&self, id: &str) {
        self.library.update(|l| l.remove_passage(id));
        let (s, path) = (*self, format!("/api/passages/{}", api::segment(id)));
        spawn_local(async move {
            if let Err(e) = api::delete(&path).await {
                s.report(&e, "Couldn't delete the passage");
                s.resync();
            }
        });
    }

    /// Add words (each entry may hold several, separated by spaces or commas).
    /// Returns how many were new.
    pub fn add_words(&self, entries: Vec<String>) -> usize {
        let ts = now_ms();
        let mut added = 0;
        self.library.update(|l| {
            for e in &entries {
                added += l.add_words_from(e, ts);
            }
        });
        if added > 0 {
            let s = *self;
            spawn_local(async move {
                if let Err(e) =
                    api::post::<_, Added>("/api/words", &AddWords { words: entries }).await
                {
                    s.report(&e, "Couldn't save the words");
                    s.resync();
                }
            });
        }
        added
    }

    pub fn remove_word(&self, word: &str) {
        self.library.update(|l| l.remove_word(word));
        let (s, path) = (*self, format!("/api/words/{}", api::segment(word)));
        spawn_local(async move {
            if let Err(e) = api::delete(&path).await {
                s.report(&e, "Couldn't remove the word");
                s.resync();
            }
        });
    }

    pub fn clear_words(&self) {
        self.library.update(|l| l.words.clear());
        let s = *self;
        spawn_local(async move {
            if let Err(e) = api::delete("/api/words").await {
                s.report(&e, "Couldn't clear the word bank");
                s.resync();
            }
        });
    }

    pub fn practice_saved(&self, id: &str) {
        let Some(p) = self.library.with_untracked(|l| l.passage(id).cloned()) else {
            return;
        };
        self.start_text(PracticeText {
            style: TextStyle::of_category(&p.category),
            title: p.title,
            text: p.text,
            kind: TextKind::Saved { id: p.id },
            takeaway: p.takeaway,
            source: p.source,
            focus: String::new(),
        });
    }

    /// Practise text the user pasted. With `keep_lines`, its line breaks stay and
    /// are typed with Enter.
    pub fn practice_custom(&self, raw: &str, save: bool, keep_lines: bool) -> bool {
        let text = if keep_lines {
            normalize_lines(raw, LineMode::Prose)
        } else {
            normalize(raw)
        };
        if text.chars().filter(|c| !c.is_whitespace()).count() < 2 {
            self.toast(ToastKind::Error, "Paste or type some text first.");
            return false;
        }
        let title = {
            let words: Vec<&str> = text.split_whitespace().take(6).collect();
            let mut t = words.join(" ");
            if text.split_whitespace().count() > 6 {
                t.push_str("...");
            }
            t
        };
        let t = PracticeText {
            title,
            text,
            kind: TextKind::Custom,
            takeaway: String::new(),
            source: String::new(),
            focus: String::new(),
            style: TextStyle::Prose,
        };
        if save {
            self.save_text(&t);
        }
        self.start_text(t);
        true
    }

    pub fn add_word(&self, word: &str) {
        if self.add_words(vec![word.to_string()]) > 0 {
            self.toast(
                ToastKind::Success,
                format!("Added \"{word}\" to your word bank"),
            );
        }
    }

    /// "Next" after finishing: same kind of source, fresh text.
    pub fn next_text(&self) {
        let Some(cur) = self.current.get_untracked() else {
            return;
        };
        match cur.kind {
            TextKind::Ai { .. } => self.generate(),
            TextKind::Drill(kind) => self.start_drill(kind),
            TextKind::Saved { id } => {
                let next = self.library.with_untracked(|l| {
                    let i = l.passages.iter().position(|p| p.id == id)?;
                    l.passages
                        .get((i + 1) % l.passages.len())
                        .map(|p| p.id.clone())
                });
                match next {
                    Some(n) => self.practice_saved(&n),
                    None => self.restart(),
                }
            }
            TextKind::Custom => self.restart(),
            TextKind::Excel(_) => self.start_excel(),
            TextKind::Code(_) => self.start_code(),
            TextKind::Numbers(_) => self.start_numbers(),
            TextKind::Paragraphs(_) => self.start_paragraphs(),
            TextKind::Endless(_) => self.start_endless(),
        }
    }
}

/// Category label for a stored category id.
pub fn category_label(id: &str) -> String {
    match id {
        "drill" => "Drill".into(),
        "saved" => "Saved".into(),
        "pasted" => "Your text".into(),
        "excel" => "Excel formulas".into(),
        "code" => "Code".into(),
        "numbers" => "Numbers".into(),
        "paragraphs" => "Paragraphs".into(),
        "endless" => "Endless".into(),
        other => prompt::category(other)
            .map(|c| c.label.to_string())
            .unwrap_or_else(|| other.to_string()),
    }
}
