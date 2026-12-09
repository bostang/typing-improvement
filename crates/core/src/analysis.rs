//! Per-session analysis: speed, accuracy, consistency, and the raw material for
//! finding weak keys (per-key and per-letter-pair errors and latencies, confusions,
//! missed and slow words).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::engine::Session;
use crate::text::{clean_word, word_spans};

/// Key presses slower than this are treated as pauses, not as the key's speed.
pub const MAX_LATENCY_MS: f64 = 1500.0;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct KeySample {
    /// First attempts at this character.
    pub attempts: u32,
    /// First attempts that were wrong.
    pub errors: u32,
    /// Sum of clean inter-key latencies (correct, in flow, below [`MAX_LATENCY_MS`]).
    pub lat_sum: f64,
    pub lat_n: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SeriesPoint {
    /// Seconds since the first keystroke.
    pub t: f64,
    /// Net WPM up to `t`.
    pub wpm: f64,
    /// Raw WPM (all key presses) up to `t`.
    pub raw: f64,
    /// Mistakes in the bucket ending at `t`.
    pub errors: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SessionAnalysis {
    pub wpm: f64,
    pub raw_wpm: f64,
    /// Percent of key presses that were correct.
    pub accuracy: f64,
    /// 0-100, higher means a steadier rhythm.
    pub consistency: f64,
    pub duration_ms: f64,
    pub chars: u32,
    pub keystrokes: u32,
    pub errors: u32,
    /// Positions left wrong at the end (free mode only).
    pub uncorrected: u32,
    pub backspaces: u32,
    /// Keyed by the expected character (exact, e.g. `"A"` and `"a"` are separate).
    pub keys: BTreeMap<String, KeySample>,
    /// Lower-case letter pairs, e.g. `"th"`.
    pub bigrams: BTreeMap<String, KeySample>,
    /// `expected` followed by `typed`, e.g. `"tr"` = typed r when t was expected.
    pub confusions: BTreeMap<String, u32>,
    /// Every distinct word in the text (cleaned, lower-case).
    pub words: Vec<String>,
    /// Words with at least one mistake.
    pub missed_words: Vec<String>,
    /// Words typed cleanly but much slower than your pace.
    pub slow_words: Vec<String>,
    pub series: Vec<SeriesPoint>,
}

impl SessionAnalysis {
    /// Characters with mistakes this session, most errors first: `(char, errors, attempts)`.
    pub fn error_keys(&self) -> Vec<(char, u32, u32)> {
        let mut v: Vec<(char, u32, u32)> = self
            .keys
            .iter()
            .filter(|(_, s)| s.errors > 0)
            .filter_map(|(k, s)| k.chars().next().map(|c| (c, s.errors, s.attempts)))
            .collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v
    }

    /// Keep only the words `keep` accepts (see [`crate::text::TextStyle::keeps_word`]),
    /// so code tokens or bare numbers never become problem words.
    pub fn retain_words(&mut self, keep: impl Fn(&str) -> bool) {
        self.words.retain(|w| keep(w));
        self.missed_words.retain(|w| keep(w));
        self.slow_words.retain(|w| keep(w));
    }

    /// Confusions as `(expected, typed, count)`, most frequent first.
    pub fn confusion_list(&self) -> Vec<(char, char, u32)> {
        let mut v: Vec<(char, char, u32)> = self
            .confusions
            .iter()
            .filter_map(|(k, n)| {
                let mut it = k.chars();
                Some((it.next()?, it.next()?, *n))
            })
            .collect();
        v.sort_by_key(|x| std::cmp::Reverse(x.2));
        v
    }
}

fn mean_std(v: &[f64]) -> (f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0);
    }
    let n = v.len() as f64;
    let mean = v.iter().sum::<f64>() / n;
    let var = v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n;
    (mean, var.sqrt())
}

/// Map a coefficient of variation to a 0-100 consistency score (same shape as the
/// "kogasa" curve popularised by Monkeytype).
fn consistency_from_cv(cv: f64) -> f64 {
    let x = cv + cv.powi(3) / 3.0 + cv.powi(5) / 5.0;
    (100.0 * (1.0 - x.tanh())).clamp(0.0, 100.0)
}

pub fn analyze(s: &Session) -> SessionAnalysis {
    let target = s.target();
    let ks = s.keystrokes();
    let duration_ms = s.duration_ms().max(1.0);
    let minutes = duration_ms / 60_000.0;
    let keystrokes = ks.len() as u32;
    let errors = ks.iter().filter(|k| !k.correct).count() as u32;
    let correct_chars = s.correct_chars();
    let uncorrected = (0..s.len())
        .filter(|&i| matches!(s.state(i), crate::engine::CharState::Wrong))
        .count() as u32;

    let mut a = SessionAnalysis {
        wpm: correct_chars as f64 / 5.0 / minutes,
        raw_wpm: keystrokes as f64 / 5.0 / minutes,
        accuracy: if keystrokes == 0 {
            100.0
        } else {
            (keystrokes - errors) as f64 * 100.0 / keystrokes as f64
        },
        duration_ms,
        // Indentation filled in after Enter isn't typed, so it isn't counted.
        chars: s.typeable_len() as u32,
        keystrokes,
        errors,
        uncorrected,
        backspaces: s.backspaces(),
        ..Default::default()
    };

    // Per-key, per-bigram and confusion data come from first attempts only, so a
    // correction never counts as a second miss and recovery pauses never count as
    // slowness.
    for k in ks.iter().filter(|k| k.first) {
        let clean_latency = k
            .dt_ms
            .filter(|dt| k.correct && !k.after_error && *dt <= MAX_LATENCY_MS);
        let e = a.keys.entry(k.expected.to_string()).or_default();
        e.attempts += 1;
        if !k.correct {
            e.errors += 1;
            *a.confusions
                .entry(format!("{}{}", k.expected, k.typed))
                .or_default() += 1;
        }
        if let Some(dt) = clean_latency {
            e.lat_sum += dt;
            e.lat_n += 1;
        }
        if k.pos >= 1 {
            let p = target[k.pos - 1];
            let c = target[k.pos];
            if p.is_ascii_alphabetic() && c.is_ascii_alphabetic() {
                let key: String = [p.to_ascii_lowercase(), c.to_ascii_lowercase()]
                    .iter()
                    .collect();
                let b = a.bigrams.entry(key).or_default();
                b.attempts += 1;
                if !k.correct {
                    b.errors += 1;
                }
                if let Some(dt) = clean_latency {
                    b.lat_sum += dt;
                    b.lat_n += 1;
                }
            }
        }
    }

    // Words: missed if any character had a mistake; slow if clean but far below pace.
    let mut time_at: Vec<Option<f64>> = vec![None; target.len()];
    for k in ks.iter().filter(|k| k.correct) {
        time_at[k.pos] = Some(k.t_ms);
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut missed = std::collections::BTreeSet::new();
    let mut slow: Vec<(String, f64)> = Vec::new();
    for (start, end) in word_spans(target) {
        let word: String = target[start..end].iter().collect();
        let w = clean_word(&word);
        if w.is_empty() {
            continue;
        }
        if seen.insert(w.clone()) {
            a.words.push(w.clone());
        }
        let had_error = (start..end).any(|i| s.ever_wrong(i));
        if had_error {
            if missed.insert(w.clone()) {
                a.missed_words.push(w.clone());
            }
            continue;
        }
        if start == 0 || end - start < 3 {
            continue;
        }
        if let (Some(t0), Some(t1)) = (time_at[start - 1], time_at[end - 1]) {
            let dur = t1 - t0;
            if dur > 0.0 {
                let word_wpm = (end - start + 1) as f64 / 5.0 / (dur / 60_000.0);
                slow.push((w, word_wpm));
            }
        }
    }
    slow.sort_by(|x, y| x.1.total_cmp(&y.1));
    let pace = a.wpm;
    let mut slow_seen = std::collections::BTreeSet::new();
    a.slow_words = slow
        .into_iter()
        .filter(|(w, wpm)| *wpm < pace * 0.6 && !missed.contains(w))
        .filter(|(w, _)| slow_seen.insert(w.clone()))
        .take(6)
        .map(|(w, _)| w)
        .collect();

    // Consistency: variation of raw speed across one-second buckets.
    let secs = (duration_ms / 1000.0).floor() as usize;
    a.consistency = if secs >= 3 {
        let mut buckets = vec![0u32; secs];
        for k in ks {
            let idx = (k.t_ms / 1000.0) as usize;
            if idx < secs {
                buckets[idx] += 1;
            }
        }
        let vals: Vec<f64> = buckets.iter().map(|&c| c as f64 * 12.0).collect();
        let (mean, std) = mean_std(&vals);
        if mean > 0.0 {
            consistency_from_cv(std / mean)
        } else {
            0.0
        }
    } else {
        let dts: Vec<f64> = ks
            .iter()
            .filter_map(|k| k.dt_ms.filter(|d| k.correct && *d <= MAX_LATENCY_MS))
            .collect();
        let (mean, std) = mean_std(&dts);
        if mean > 0.0 {
            consistency_from_cv(std / mean)
        } else {
            100.0
        }
    };

    // Speed over time, at most ~90 points.
    let total_s = duration_ms / 1000.0;
    let step = (total_s / 90.0).ceil().max(1.0);
    let mut t = step;
    let mut points = Vec::new();
    loop {
        let t_end = t.min(total_s);
        let upto = |k: &&crate::engine::Keystroke| k.t_ms <= t_end * 1000.0 + 1e-6;
        let correct = ks.iter().filter(upto).filter(|k| k.correct).count() as f64;
        let all = ks.iter().filter(upto).count() as f64;
        let bucket_errors = ks
            .iter()
            .filter(|k| {
                !k.correct && k.t_ms > (t_end - step) * 1000.0 && k.t_ms <= t_end * 1000.0 + 1e-6
            })
            .count() as u32;
        let mins = (t_end / 60.0).max(1.0 / 60.0);
        points.push(SeriesPoint {
            t: t_end,
            wpm: correct / 5.0 / mins,
            raw: all / 5.0 / mins,
            errors: bucket_errors,
        });
        if t >= total_s {
            break;
        }
        t += step;
    }
    a.series = points;
    a
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ErrorMode, Session};

    fn run(text: &str, presses: &[(char, f64)], mode: ErrorMode) -> SessionAnalysis {
        let mut s = Session::new(text, mode);
        for &(c, t) in presses {
            s.type_char(c, t);
        }
        analyze(&s)
    }

    #[test]
    fn records_errors_confusions_and_missed_words() {
        // "the cat": typo r instead of t at position 0, then correct.
        let presses = [
            ('r', 0.0),
            ('t', 300.0),
            ('h', 400.0),
            ('e', 500.0),
            (' ', 600.0),
            ('c', 700.0),
            ('a', 800.0),
            ('t', 900.0),
        ];
        let a = run("the cat", &presses, ErrorMode::StopOnError);
        assert_eq!(a.errors, 1);
        assert_eq!(a.keystrokes, 8);
        assert_eq!(a.keys["t"].attempts, 2); // first attempts at both t's
        assert_eq!(a.keys["t"].errors, 1);
        assert_eq!(a.confusions["tr"], 1);
        assert_eq!(a.missed_words, vec!["the".to_string()]);
        assert_eq!(a.words, vec!["the".to_string(), "cat".to_string()]);
        // The correction itself is not a first attempt, so it never counts as speed;
        // the next key ('h') is back in flow and does.
        assert_eq!(a.keys["h"].lat_n, 1);
        assert_eq!(a.keys["e"].lat_n, 1);
        assert_eq!(a.bigrams["he"].lat_n, 1);
        // First key of the session has no latency.
        assert_eq!(a.keys["t"].lat_n, 1); // only the 't' in "cat"
        assert!((a.accuracy - 87.5).abs() < 1e-9);
    }

    #[test]
    fn wpm_uses_correct_characters() {
        // 10 chars over 6 seconds -> 20 wpm.
        let text = "abcde abcd";
        let presses: Vec<(char, f64)> = text
            .chars()
            .enumerate()
            .map(|(i, c)| (c, i as f64 * 6000.0 / 9.0))
            .collect();
        let a = run(text, &presses, ErrorMode::StopOnError);
        assert!((a.wpm - 20.0).abs() < 1e-6, "{}", a.wpm);
        assert!(!a.series.is_empty());
        assert!((a.series.last().unwrap().t - 6.0).abs() < 1e-9);
    }

    #[test]
    fn multi_line_text_counts_only_typed_characters() {
        let text = "if a:\n    go now\nend";
        let presses: Vec<(char, f64)> = "if a:\ngo now\nend"
            .chars()
            .enumerate()
            .map(|(i, c)| (c, i as f64 * 200.0))
            .collect();
        let mut a = run(text, &presses, ErrorMode::StopOnError);
        assert_eq!(a.chars, 16);
        assert_eq!(a.keystrokes, 16);
        assert_eq!(a.keys["\n"].attempts, 2);
        assert_eq!(a.words, vec!["if", "a", "go", "now", "end"]);
        a.retain_words(|w| w.len() > 2);
        assert_eq!(a.words, vec!["now", "end"]);
    }

    #[test]
    fn free_mode_counts_uncorrected_errors() {
        let a = run("ab", &[('a', 0.0), ('x', 200.0)], ErrorMode::Free);
        assert_eq!(a.uncorrected, 1);
        assert_eq!(a.confusions["bx"], 1);
    }
}
