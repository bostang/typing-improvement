//! Long-term skill profile.
//!
//! Every finished session is merged in with exponential decay (half-life measured
//! in typed characters), so the profile reflects how you type *now* and keys you
//! have fixed fade out of the "needs work" list.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::analysis::{KeySample, SessionAnalysis};
use crate::keyboard::{self, Finger};

/// After this many typed characters, old key statistics count half as much.
pub const KEY_HALF_LIFE_CHARS: f64 = 3000.0;
/// Problem words fade more slowly.
pub const WORD_HALF_LIFE_CHARS: f64 = 12000.0;
pub const MAX_HISTORY: usize = 1000;
pub const MAX_WORDS: usize = 400;
/// Minimum (weighted) first attempts before a key is ranked.
pub const MIN_KEY_ATTEMPTS: f64 = 10.0;
pub const MIN_BIGRAM_ATTEMPTS: f64 = 6.0;
/// Characters typed before the weakness ranking is considered meaningful.
pub const ENOUGH_DATA_CHARS: f64 = 150.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Agg {
    pub attempts: f64,
    pub errors: f64,
    pub lat_sum: f64,
    pub lat_n: f64,
}

impl Agg {
    fn scale(&mut self, f: f64) {
        self.attempts *= f;
        self.errors *= f;
        self.lat_sum *= f;
        self.lat_n *= f;
    }
    fn add_sample(&mut self, s: &KeySample) {
        self.attempts += s.attempts as f64;
        self.errors += s.errors as f64;
        self.lat_sum += s.lat_sum;
        self.lat_n += s.lat_n as f64;
    }
    pub fn merge(&mut self, o: &Agg) {
        self.attempts += o.attempts;
        self.errors += o.errors;
        self.lat_sum += o.lat_sum;
        self.lat_n += o.lat_n;
    }
    pub fn error_rate(&self) -> f64 {
        if self.attempts > 0.0 {
            self.errors / self.attempts
        } else {
            0.0
        }
    }
    /// Average clean latency in milliseconds.
    pub fn avg_ms(&self) -> Option<f64> {
        (self.lat_n >= 1.0).then(|| self.lat_sum / self.lat_n)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct WordAgg {
    pub misses: f64,
    pub slow: f64,
    pub last_ts: f64,
}

impl WordAgg {
    fn weight(&self) -> f64 {
        self.misses + self.slow * 0.5
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionSummary {
    /// Unix epoch milliseconds.
    pub ts: f64,
    pub wpm: f64,
    pub raw_wpm: f64,
    pub accuracy: f64,
    pub consistency: f64,
    pub duration_ms: f64,
    pub chars: u32,
    pub errors: u32,
    /// "ai", "drill", "library" or "custom".
    pub kind: String,
    pub title: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    /// Exact expected character -> stats.
    pub keys: BTreeMap<String, Agg>,
    pub bigrams: BTreeMap<String, Agg>,
    /// expected+typed -> weight.
    pub confusions: BTreeMap<String, f64>,
    pub words: BTreeMap<String, WordAgg>,
    pub history: Vec<SessionSummary>,
    pub total_sessions: u32,
    pub total_chars: u64,
    pub total_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct KeyInsight {
    /// Physical (unshifted) key.
    pub key: char,
    pub attempts: f64,
    /// Smoothed error rate, 0..1.
    pub error_rate: f64,
    /// Unsmoothed share of presses that were mistakes (for display).
    pub raw_error_rate: f64,
    pub avg_ms: Option<f64>,
    /// Average latency relative to your overall average (1.0 = typical).
    pub slowness: f64,
    pub score: f64,
    /// Characters most often typed instead of this key.
    pub mistypes: Vec<char>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct BigramInsight {
    pub bigram: String,
    pub attempts: f64,
    pub error_rate: f64,
    /// Unsmoothed share of presses that were mistakes (for display).
    pub raw_error_rate: f64,
    pub avg_ms: Option<f64>,
    pub slowness: f64,
    pub score: f64,
}

/// Combine error rate and relative slowness into one weakness score.
fn weakness(error_rate: f64, slowness: f64) -> f64 {
    error_rate * 6.0 + (slowness - 1.0).max(0.0) * 0.9
}

/// Slowness (time ÷ your average) above which a key or pair counts as slow.
const KEY_SLOW: f64 = 1.15;
const BIGRAM_SLOW: f64 = 1.2;

/// A key or pair is worth practising only if it is clearly worse than your average:
/// a (smoothed) error rate well above your overall rate, or clearly slower.
fn stands_out(error_rate: f64, slowness: f64, global_error_rate: f64, slow: f64) -> bool {
    error_rate > global_error_rate * 1.3 + 0.004 || slowness > slow
}

impl Profile {
    pub fn record(&mut self, a: &SessionAnalysis, summary: SessionSummary) {
        let chars = a.chars as f64;
        let f = 0.5f64.powf(chars / KEY_HALF_LIFE_CHARS);
        for v in self.keys.values_mut() {
            v.scale(f);
        }
        for v in self.bigrams.values_mut() {
            v.scale(f);
        }
        for v in self.confusions.values_mut() {
            *v *= f;
        }
        for (k, s) in &a.keys {
            self.keys.entry(k.clone()).or_default().add_sample(s);
        }
        for (k, s) in &a.bigrams {
            self.bigrams.entry(k.clone()).or_default().add_sample(s);
        }
        for (k, n) in &a.confusions {
            *self.confusions.entry(k.clone()).or_default() += *n as f64;
        }
        self.keys.retain(|_, v| v.attempts >= 0.05);
        self.bigrams.retain(|_, v| v.attempts >= 0.05);
        self.confusions.retain(|_, v| *v >= 0.05);

        // Problem words: missed or slow words gain weight; words typed cleanly recover.
        let wf = 0.5f64.powf(chars / WORD_HALF_LIFE_CHARS);
        for w in self.words.values_mut() {
            w.misses *= wf;
            w.slow *= wf;
        }
        let missed: BTreeSet<&str> = a.missed_words.iter().map(String::as_str).collect();
        let slow: BTreeSet<&str> = a.slow_words.iter().map(String::as_str).collect();
        for w in &a.words {
            if w.len() < 2 {
                continue;
            }
            if missed.contains(w.as_str()) {
                let e = self.words.entry(w.clone()).or_default();
                e.misses += 1.0;
                e.last_ts = summary.ts;
            } else if slow.contains(w.as_str()) {
                let e = self.words.entry(w.clone()).or_default();
                e.slow += 1.0;
                e.last_ts = summary.ts;
            } else if let Some(e) = self.words.get_mut(w) {
                e.misses *= 0.5;
                e.slow *= 0.5;
            }
        }
        self.words.retain(|_, w| w.weight() >= 0.25);
        if self.words.len() > MAX_WORDS {
            let mut v: Vec<(String, f64)> = self
                .words
                .iter()
                .map(|(k, w)| (k.clone(), w.weight()))
                .collect();
            v.sort_by(|a, b| b.1.total_cmp(&a.1));
            let keep: BTreeSet<String> = v.into_iter().take(MAX_WORDS).map(|x| x.0).collect();
            self.words.retain(|k, _| keep.contains(k));
        }

        self.total_sessions += 1;
        self.total_chars += a.chars as u64;
        self.total_ms += a.duration_ms;
        self.history.push(summary);
        if self.history.len() > MAX_HISTORY {
            let extra = self.history.len() - MAX_HISTORY;
            self.history.drain(..extra);
        }
    }

    /// Totals over every key.
    pub fn global(&self) -> Agg {
        let mut g = Agg::default();
        for a in self.keys.values() {
            g.merge(a);
        }
        g
    }

    pub fn has_enough_data(&self) -> bool {
        self.global().attempts >= ENOUGH_DATA_CHARS
    }

    /// Statistics per physical key (shifted characters folded into their key).
    pub fn base_keys(&self) -> BTreeMap<char, Agg> {
        let mut out: BTreeMap<char, Agg> = BTreeMap::new();
        for (k, a) in &self.keys {
            if let Some(base) = k.chars().next().and_then(keyboard::base_key) {
                out.entry(base).or_default().merge(a);
            }
        }
        out
    }

    /// `(shifted characters, unshifted characters)` statistics.
    pub fn shift_split(&self) -> (Agg, Agg) {
        let mut shifted = Agg::default();
        let mut plain = Agg::default();
        for (k, a) in &self.keys {
            if let Some(c) = k.chars().next() {
                if keyboard::needs_shift(c) {
                    shifted.merge(a);
                } else {
                    plain.merge(a);
                }
            }
        }
        (shifted, plain)
    }

    pub fn fingers(&self) -> Vec<(Finger, Agg)> {
        let mut map: BTreeMap<Finger, Agg> = BTreeMap::new();
        for (k, a) in self.base_keys() {
            if let Some(f) = keyboard::finger(k) {
                map.entry(f).or_default().merge(&a);
            }
        }
        Finger::ALL
            .iter()
            .map(|f| (*f, map.get(f).cloned().unwrap_or_default()))
            .collect()
    }

    fn baselines(&self) -> (f64, f64) {
        let g = self.global();
        (
            g.error_rate().max(0.005),
            g.avg_ms().unwrap_or(250.0).max(1.0),
        )
    }

    /// All ranked keys, weakest first.
    pub fn key_insights(&self) -> Vec<KeyInsight> {
        let (g_err, g_ms) = self.baselines();
        let mut mistypes: BTreeMap<char, Vec<(char, f64)>> = BTreeMap::new();
        for (pair, w) in &self.confusions {
            let mut it = pair.chars();
            if let (Some(exp), Some(typed)) = (it.next(), it.next()) {
                if let Some(base) = keyboard::base_key(exp) {
                    mistypes.entry(base).or_default().push((typed, *w));
                }
            }
        }
        let mut out: Vec<KeyInsight> = self
            .base_keys()
            .into_iter()
            .filter(|(_, a)| a.attempts >= MIN_KEY_ATTEMPTS)
            .map(|(key, a)| {
                let prior = 8.0;
                let error_rate = (a.errors + prior * g_err) / (a.attempts + prior);
                let avg_ms = a.avg_ms();
                let slowness = match avg_ms {
                    Some(ms) if a.lat_n >= 5.0 => ms / g_ms,
                    _ => 1.0,
                };
                let mut m = mistypes.remove(&key).unwrap_or_default();
                m.sort_by(|x, y| y.1.total_cmp(&x.1));
                KeyInsight {
                    key,
                    attempts: a.attempts,
                    error_rate,
                    raw_error_rate: a.error_rate(),
                    avg_ms,
                    slowness,
                    score: weakness(error_rate, slowness),
                    mistypes: m.into_iter().take(3).map(|x| x.0).collect(),
                }
            })
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out
    }

    /// Keys that are measurably worse than your average, weakest first.
    pub fn weak_keys(&self, n: usize) -> Vec<KeyInsight> {
        if !self.has_enough_data() {
            return Vec::new();
        }
        let (g_err, _) = self.baselines();
        self.key_insights()
            .into_iter()
            .filter(|k| stands_out(k.error_rate, k.slowness, g_err, KEY_SLOW))
            .take(n)
            .collect()
    }

    pub fn weak_bigrams(&self, n: usize) -> Vec<BigramInsight> {
        if !self.has_enough_data() {
            return Vec::new();
        }
        let (g_err, g_ms) = self.baselines();
        let mut out: Vec<BigramInsight> = self
            .bigrams
            .iter()
            .filter(|(_, a)| a.attempts >= MIN_BIGRAM_ATTEMPTS)
            .map(|(bg, a)| {
                let prior = 4.0;
                let error_rate = (a.errors + prior * g_err) / (a.attempts + prior);
                let avg_ms = a.avg_ms();
                let slowness = match avg_ms {
                    Some(ms) if a.lat_n >= 3.0 => ms / g_ms,
                    _ => 1.0,
                };
                BigramInsight {
                    bigram: bg.clone(),
                    attempts: a.attempts,
                    error_rate,
                    raw_error_rate: a.error_rate(),
                    avg_ms,
                    slowness,
                    score: weakness(error_rate, slowness),
                }
            })
            .filter(|b| stands_out(b.error_rate, b.slowness, g_err, BIGRAM_SLOW))
            .collect();
        out.sort_by(|a, b| b.score.total_cmp(&a.score));
        out.truncate(n);
        out
    }

    /// Words you most often miss or slow down on.
    pub fn problem_words(&self, n: usize) -> Vec<String> {
        let mut v: Vec<(&String, f64)> = self.words.iter().map(|(k, w)| (k, w.weight())).collect();
        v.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(b.0)));
        v.into_iter().take(n).map(|(k, _)| k.clone()).collect()
    }

    /// `(expected, typed, weight)`, most frequent first.
    pub fn top_confusions(&self, n: usize) -> Vec<(char, char, f64)> {
        let mut v: Vec<(char, char, f64)> = self
            .confusions
            .iter()
            .filter_map(|(k, w)| {
                let mut it = k.chars();
                Some((it.next()?, it.next()?, *w))
            })
            .collect();
        v.sort_by(|a, b| b.2.total_cmp(&a.2));
        v.truncate(n);
        v
    }

    pub fn best_wpm(&self) -> f64 {
        self.history.iter().map(|h| h.wpm).fold(0.0, f64::max)
    }

    /// Average WPM and accuracy over the last `n` sessions.
    pub fn recent_average(&self, n: usize) -> Option<(f64, f64)> {
        let start = self.history.len().saturating_sub(n);
        let recent = &self.history[start..];
        if recent.is_empty() {
            return None;
        }
        let k = recent.len() as f64;
        Some((
            recent.iter().map(|h| h.wpm).sum::<f64>() / k,
            recent.iter().map(|h| h.accuracy).sum::<f64>() / k,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::analyze;
    use crate::engine::{ErrorMode, Session};

    /// Type `text`, hitting `bad` instead of every `weak` character once first.
    fn session_with_weak_key(text: &str, weak: char, bad: char) -> SessionAnalysis {
        let mut s = Session::new(text, ErrorMode::StopOnError);
        let mut t = 0.0;
        for c in text.chars() {
            if c == weak {
                s.type_char(bad, t);
                t += 300.0;
            }
            s.type_char(c, t);
            t += if c == weak { 400.0 } else { 150.0 };
        }
        analyze(&s)
    }

    fn summary(a: &SessionAnalysis) -> SessionSummary {
        SessionSummary {
            ts: 1.0,
            wpm: a.wpm,
            accuracy: a.accuracy,
            chars: a.chars,
            kind: "drill".into(),
            ..Default::default()
        }
    }

    #[test]
    fn ranks_the_key_you_miss_first() {
        let text =
            "the quick brown fox jumps over the lazy dog while quiet queens quote quaint quilts";
        let mut p = Profile::default();
        for _ in 0..4 {
            let a = session_with_weak_key(text, 'q', 'w');
            p.record(&a, summary(&a));
        }
        assert!(p.has_enough_data());
        let weak = p.weak_keys(3);
        assert_eq!(weak[0].key, 'q', "{weak:?}");
        assert_eq!(weak[0].mistypes.first(), Some(&'w'));
        assert!(p.problem_words(10).contains(&"quiet".to_string()));
        assert_eq!(p.total_sessions, 4);
        assert_eq!(p.history.len(), 4);
        // Keys typed cleanly at a normal pace are never listed as weak.
        for k in p.weak_keys(20) {
            assert!(k.key == 'q' || k.slowness > KEY_SLOW, "{k:?}");
        }
    }

    #[test]
    fn a_clean_even_typist_has_no_weak_keys() {
        let text = "the quick brown fox jumps over the lazy dog and keeps on running far away";
        let mut p = Profile::default();
        for _ in 0..4 {
            let mut s = Session::new(text, ErrorMode::StopOnError);
            let mut t = 0.0;
            for c in text.chars() {
                s.type_char(c, t);
                t += 150.0;
            }
            let a = analyze(&s);
            p.record(&a, summary(&a));
        }
        assert!(p.has_enough_data());
        assert!(p.weak_keys(6).is_empty(), "{:?}", p.weak_keys(6));
        assert!(p.weak_bigrams(6).is_empty());
    }

    #[test]
    fn old_mistakes_decay_and_clean_words_recover() {
        let text = "alpha beta gamma delta";
        let mut p = Profile::default();
        let a = session_with_weak_key(text, 'g', 'h');
        p.record(&a, summary(&a));
        let before = p.keys["g"].errors;
        assert!(p.words.contains_key("gamma"));
        // Now type it cleanly many times.
        for _ in 0..30 {
            let mut s = Session::new(text, ErrorMode::StopOnError);
            let mut t = 0.0;
            for c in text.chars() {
                s.type_char(c, t);
                t += 150.0;
            }
            let a = analyze(&s);
            p.record(&a, summary(&a));
        }
        assert!(p.keys["g"].errors < before * 0.9);
        assert!(!p.words.contains_key("gamma"));
    }
}
