//! User settings (persisted by the app).

use serde::{Deserialize, Serialize};

use crate::code::Language;
use crate::endless::EndlessSource;
use crate::engine::ErrorMode;
use crate::excel::ExcelLevel;
use crate::numbers::NumberStyle;
use crate::paragraphs::ParagraphStyle;
use crate::pricing::{model_info, Provider};
use crate::prompt::{self, EFFORTS, MAX_TOPIC_CHARS};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CacheTtl {
    /// 5-minute cache, refreshed for free by every hit. Cheapest while you keep
    /// generating passages less than five minutes apart.
    #[default]
    FiveMinutes,
    /// 1-hour cache: costs 2x to write (vs 1.25x) but survives long breaks.
    OneHour,
}

impl CacheTtl {
    pub fn write_multiplier(self) -> f64 {
        match self {
            CacheTtl::FiveMinutes => 1.25,
            CacheTtl::OneHour => 2.0,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Length {
    Short,
    #[default]
    Medium,
    Long,
}

impl Length {
    pub const ALL: [Length; 3] = [Length::Short, Length::Medium, Length::Long];
    pub fn words(self) -> usize {
        match self {
            Length::Short => 50,
            Length::Medium => 100,
            Length::Long => 180,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Length::Short => "Short",
            Length::Medium => "Medium",
            Length::Long => "Long",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Difficulty {
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub const ALL: [Difficulty; 3] = [Difficulty::Easy, Difficulty::Normal, Difficulty::Hard];
    pub fn id(self) -> &'static str {
        match self {
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Difficulty::Easy => "Easy",
            Difficulty::Normal => "Normal",
            Difficulty::Hard => "Hard",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Who writes passages.
    pub provider: Provider,
    /// The Claude model.
    pub model: String,
    /// The Gemini model.
    pub gemini_model: String,
    /// "low" | "medium" | "high": Claude's effort, or Gemini's thinking level.
    pub effort: String,
    /// Claude's prompt-cache lifetime (Gemini caches on its own).
    pub cache_ttl: CacheTtl,
    pub error_mode: ErrorMode,
    pub category: String,
    pub custom_topic: String,
    pub length: Length,
    pub difficulty: Difficulty,
    /// Ask the AI to weave your weak keys and problem words into passages.
    pub target_weak: bool,
    /// Words per offline drill (also the length of number and line-break practice).
    pub drill_words: usize,
    pub show_live_wpm: bool,
    /// Code practice language.
    pub code_language: Language,
    pub excel_level: ExcelLevel,
    pub number_style: NumberStyle,
    pub paragraph_style: ParagraphStyle,
    /// What endless practice types.
    pub endless_source: EndlessSource,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            provider: Provider::Claude,
            model: Provider::Claude.default_model().into(),
            gemini_model: Provider::Gemini.default_model().into(),
            effort: "low".into(),
            cache_ttl: CacheTtl::FiveMinutes,
            error_mode: ErrorMode::StopOnError,
            category: "self-improvement".into(),
            custom_topic: String::new(),
            length: Length::Medium,
            difficulty: Difficulty::Normal,
            target_weak: false,
            drill_words: 40,
            show_live_wpm: true,
            code_language: Language::default(),
            excel_level: ExcelLevel::default(),
            number_style: NumberStyle::default(),
            paragraph_style: ParagraphStyle::default(),
            endless_source: EndlessSource::default(),
        }
    }
}

pub const MIN_DRILL_WORDS: usize = 10;
pub const MAX_DRILL_WORDS: usize = 200;

impl Settings {
    /// The model that writes the next passage.
    pub fn active_model(&self) -> &str {
        match self.provider {
            Provider::Claude => &self.model,
            Provider::Gemini => &self.gemini_model,
        }
    }

    /// Replace unknown or out-of-range values with defaults, so settings saved by
    /// an older version (or edited by hand) are always usable.
    pub fn sanitize(&mut self) {
        let d = Settings::default();
        let offered =
            |id: &str, p: Provider| model_info(id).is_some_and(|m| m.selectable && m.provider == p);
        if !offered(&self.model, Provider::Claude) {
            self.model = d.model;
        }
        if !offered(&self.gemini_model, Provider::Gemini) {
            self.gemini_model = d.gemini_model;
        }
        if !EFFORTS.contains(&self.effort.as_str()) {
            self.effort = d.effort;
        }
        if prompt::category(&self.category).is_none() {
            self.category = d.category;
        }
        self.custom_topic = self
            .custom_topic
            .chars()
            .filter(|c| !c.is_control())
            .take(MAX_TOPIC_CHARS)
            .collect();
        self.drill_words = self.drill_words.clamp(MIN_DRILL_WORDS, MAX_DRILL_WORDS);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_fixes_bad_values_and_old_fields_are_ignored() {
        // Settings saved by the browser-only version still parse.
        let old = r#"{"model":"claude-opus-4-8","effort":"turbo","remember_key":true,
            "api_base":"https://api.anthropic.com","category":"nope","drill_words":5000}"#;
        let mut s: Settings = serde_json::from_str(old).unwrap();
        s.sanitize();
        assert_eq!(s.model, "claude-opus-5-5");
        assert_eq!(s.effort, "low");
        assert_eq!(s.category, "self-improvement");
        assert_eq!(s.drill_words, MAX_DRILL_WORDS);
        // Saved before Gemini existed: Claude stays the writer.
        assert_eq!(s.provider, Provider::Claude);
        // Saved before code, Excel, number and line practice existed.
        assert_eq!(s.code_language, Language::Python);
        assert_eq!(s.excel_level, ExcelLevel::Intermediate);
        assert_eq!(s.endless_source, EndlessSource::CommonWords);
        assert_eq!(s.gemini_model, "gemini-4-hydrogen");
        let mut good = Settings {
            model: "claude-haiku-5-5".into(),
            ..Settings::default()
        };
        good.sanitize();
        assert_eq!(good.model, "claude-haiku-5-5");
        assert_eq!(good.active_model(), "claude-haiku-5-5");
    }

    #[test]
    fn each_provider_keeps_its_own_model() {
        let mut s = Settings {
            provider: Provider::Gemini,
            model: "claude-sonnet-5-5".into(),
            gemini_model: "gemini-3.5-flash-lite".into(),
            ..Settings::default()
        };
        s.sanitize();
        assert_eq!(s.active_model(), "gemini-3.5-flash-lite");
        s.provider = Provider::Claude;
        assert_eq!(s.active_model(), "claude-sonnet-5-5");
        // A model in the wrong slot is replaced by that slot's default.
        let mut mixed = Settings {
            model: "gemini-4-neon".into(),
            gemini_model: "claude-opus-5-5".into(),
            ..s
        };
        mixed.sanitize();
        assert_eq!(mixed.model, "claude-opus-5-5");
        assert_eq!(mixed.gemini_model, "gemini-4-hydrogen");
        let json = serde_json::to_string(&mixed).unwrap();
        assert!(json.contains("\"provider\":\"Claude\""), "{json}");
        let practice = Settings {
            code_language: Language::Rust,
            number_style: NumberStyle::Records,
            endless_source: EndlessSource::Documents,
            ..Settings::default()
        };
        let back: Settings =
            serde_json::from_str(&serde_json::to_string(&practice).unwrap()).unwrap();
        assert_eq!(back, practice);
    }
}
