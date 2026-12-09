//! Saved passages ("articles") and the personal word bank.

use serde::{Deserialize, Serialize};

use crate::prompt::MAX_WORD_CHARS;
use crate::text::clean_word;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPassage {
    pub id: String,
    pub title: String,
    pub text: String,
    /// Category id ("book-insights", "custom", "drill", ...).
    pub category: String,
    pub takeaway: String,
    pub source: String,
    pub created_ts: f64,
    pub practiced: u32,
    pub best_wpm: f64,
    pub best_accuracy: f64,
    pub last_ts: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedWord {
    pub word: String,
    pub added_ts: f64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub passages: Vec<SavedPassage>,
    pub words: Vec<SavedWord>,
    /// Titles of recently generated passages, sent to Claude to avoid repeats.
    pub recent_titles: Vec<String>,
}

pub const MAX_RECENT_TITLES: usize = 12;
pub const MAX_PASSAGE_CHARS: usize = 20_000;

/// A cleaned word the word bank accepts (it must also fit in a Claude request).
pub fn bankable(w: &str) -> bool {
    !w.is_empty() && w.chars().count() <= MAX_WORD_CHARS && !w.chars().any(char::is_control)
}

/// Passage ids: 1-64 characters of `A-Z a-z 0-9 _ -`.
pub fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

impl SavedPassage {
    /// Basic limits for a passage sent by the web app.
    pub fn validate(&self) -> Result<(), String> {
        let n = |s: &str| s.chars().count();
        if !valid_id(&self.id) {
            return Err("invalid passage id".into());
        }
        if self.text.trim().is_empty() || n(&self.text) > MAX_PASSAGE_CHARS {
            return Err(format!(
                "a passage must have 1 to {MAX_PASSAGE_CHARS} characters"
            ));
        }
        if n(&self.title) > 300
            || n(&self.category) > 40
            || n(&self.takeaway) > 2000
            || n(&self.source) > 500
        {
            return Err("the passage's title, category, takeaway or source is too long".into());
        }
        Ok(())
    }
}

impl Library {
    pub fn passage(&self, id: &str) -> Option<&SavedPassage> {
        self.passages.iter().find(|p| p.id == id)
    }

    pub fn find_by_text(&self, text: &str) -> Option<&SavedPassage> {
        self.passages.iter().find(|p| p.text == text)
    }

    /// Save a passage (newest first). Returns the id of the saved passage; if the
    /// same text is already saved, nothing changes and the existing id is returned.
    pub fn add_passage(&mut self, p: SavedPassage) -> String {
        if let Some(existing) = self.find_by_text(&p.text) {
            return existing.id.clone();
        }
        let id = p.id.clone();
        self.passages.insert(0, p);
        id
    }

    pub fn remove_passage(&mut self, id: &str) {
        self.passages.retain(|p| p.id != id);
    }

    pub fn record_practice(&mut self, id: &str, wpm: f64, accuracy: f64, ts: f64) {
        if let Some(p) = self.passages.iter_mut().find(|p| p.id == id) {
            p.practiced += 1;
            p.last_ts = ts;
            if wpm > p.best_wpm {
                p.best_wpm = wpm;
            }
            if accuracy > p.best_accuracy {
                p.best_accuracy = accuracy;
            }
        }
    }

    /// Add a word to the word bank. Returns false if it was empty, too long or
    /// already there.
    pub fn add_word(&mut self, word: &str, ts: f64) -> bool {
        let w = clean_word(word);
        if !bankable(&w) || self.has_word(&w) {
            return false;
        }
        self.words.insert(
            0,
            SavedWord {
                word: w,
                added_ts: ts,
            },
        );
        true
    }

    /// Add every word in free text (split on whitespace and commas). Returns how many were new.
    pub fn add_words_from(&mut self, text: &str, ts: f64) -> usize {
        text.split(|c: char| c.is_whitespace() || c == ',' || c == ';')
            .filter(|w| self.add_word(w, ts))
            .count()
    }

    pub fn remove_word(&mut self, word: &str) {
        self.words.retain(|w| w.word != word);
    }

    pub fn has_word(&self, word: &str) -> bool {
        self.words.iter().any(|w| w.word == word)
    }

    pub fn word_strings(&self) -> Vec<String> {
        self.words.iter().map(|w| w.word.clone()).collect()
    }

    pub fn push_recent_title(&mut self, title: &str) {
        self.recent_titles.retain(|t| t != title);
        self.recent_titles.push(title.to_string());
        if self.recent_titles.len() > MAX_RECENT_TITLES {
            let extra = self.recent_titles.len() - MAX_RECENT_TITLES;
            self.recent_titles.drain(..extra);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn passages_dedupe_by_text_and_track_bests() {
        let mut lib = Library::default();
        let p = SavedPassage {
            id: "a".into(),
            text: "hello".into(),
            ..Default::default()
        };
        assert_eq!(lib.add_passage(p.clone()), "a");
        let dup = SavedPassage {
            id: "b".into(),
            ..p
        };
        assert_eq!(lib.add_passage(dup), "a");
        assert_eq!(lib.passages.len(), 1);
        lib.record_practice("a", 50.0, 97.0, 1.0);
        lib.record_practice("a", 45.0, 99.0, 2.0);
        let s = lib.passage("a").unwrap();
        assert_eq!((s.practiced, s.best_wpm, s.best_accuracy), (2, 50.0, 99.0));
    }

    #[test]
    fn word_bank_cleans_and_dedupes() {
        let mut lib = Library::default();
        assert_eq!(
            lib.add_words_from("Rhythm, rhythm; \"Necessary\"  ", 0.0),
            2
        );
        assert_eq!(lib.word_strings(), vec!["necessary", "rhythm"]);
        lib.remove_word("rhythm");
        assert!(!lib.has_word("rhythm"));
    }

    #[test]
    fn recent_titles_are_capped() {
        let mut lib = Library::default();
        for i in 0..20 {
            lib.push_recent_title(&format!("t{i}"));
        }
        assert_eq!(lib.recent_titles.len(), MAX_RECENT_TITLES);
        assert_eq!(lib.recent_titles.last().unwrap(), "t19");
    }
}
