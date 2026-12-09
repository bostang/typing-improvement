//! Offline practice generators (free, instant, no API call).
//!
//! The weak-key drill scores every word in the built-in dictionary by how many of
//! your weak letters and letter pairs it contains, samples from the best matches,
//! mixes in your problem words, and adds the punctuation, digits, brackets,
//! capitals or line breaks (Enter) you struggle with.

use std::collections::BTreeMap;

use crate::analysis::SessionAnalysis;
use crate::keyboard::key_label;
use crate::profile::Profile;
use crate::rng::Rng;
use crate::words;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drill {
    pub title: String,
    pub text: String,
    /// Human description of what the drill targets.
    pub focus: String,
}

/// What a drill should emphasise. Weights are relative (strongest = 1.0).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Targets {
    pub letters: Vec<(char, f64)>,
    pub bigrams: Vec<(String, f64)>,
    /// Non-letter physical keys, as their unshifted character (e.g. ',' or '/').
    pub symbols: Vec<char>,
    /// Shifted characters are a weakness.
    pub capitals: bool,
    /// Words to mix in (problem words, missed words).
    pub words: Vec<String>,
}

impl Targets {
    pub fn is_empty(&self) -> bool {
        self.letters.is_empty()
            && self.bigrams.is_empty()
            && self.symbols.is_empty()
            && !self.capitals
            && self.words.is_empty()
    }

    pub fn describe(&self) -> String {
        let mut parts = Vec::new();
        if !self.letters.is_empty() {
            let l: Vec<String> = self.letters.iter().map(|(c, _)| c.to_string()).collect();
            parts.push(format!("keys {}", l.join(" ")));
        }
        if !self.symbols.is_empty() {
            let s: Vec<String> = self.symbols.iter().map(|c| key_label(*c)).collect();
            parts.push(format!("symbols {}", s.join(" ")));
        }
        if !self.bigrams.is_empty() {
            let b: Vec<&str> = self.bigrams.iter().map(|(b, _)| b.as_str()).collect();
            parts.push(format!("pairs {}", b.join(" ")));
        }
        if self.capitals {
            parts.push("capitals".into());
        }
        if !self.words.is_empty() {
            parts.push(format!("{} problem words", self.words.len()));
        }
        parts.join(" · ")
    }
}

fn normalise_weights<T: Clone>(v: &[(T, f64)]) -> Vec<(T, f64)> {
    let max = v.iter().map(|x| x.1).fold(0.0, f64::max).max(1e-9);
    v.iter()
        .map(|(k, w)| (k.clone(), (w / max).max(0.15)))
        .collect()
}

pub fn targets_from_profile(p: &Profile) -> Targets {
    let keys = p.weak_keys(6);
    let mut letters = Vec::new();
    let mut symbols = Vec::new();
    for k in &keys {
        if k.key.is_ascii_lowercase() {
            letters.push((k.key, k.score));
        } else if k.key != ' ' {
            symbols.push(k.key);
        }
    }
    let bigrams: Vec<(String, f64)> = p
        .weak_bigrams(4)
        .into_iter()
        .map(|b| (b.bigram, b.score))
        .collect();
    let (shifted, plain) = p.shift_split();
    let capitals =
        shifted.attempts >= 10.0 && shifted.error_rate() > plain.error_rate() * 1.5 + 0.01;
    Targets {
        letters: normalise_weights(&letters),
        bigrams: normalise_weights(&bigrams),
        symbols,
        capitals,
        words: p.problem_words(12),
    }
}

/// Targets for "practice my mistakes" right after a session.
pub fn targets_from_session(a: &SessionAnalysis, p: &Profile) -> Targets {
    let mut letters: BTreeMap<char, f64> = BTreeMap::new();
    let mut symbols = Vec::new();
    let mut capitals = false;
    for (c, errors, _) in a.error_keys() {
        if c.is_ascii_alphabetic() {
            if c.is_ascii_uppercase() {
                capitals = true;
            }
            *letters.entry(c.to_ascii_lowercase()).or_default() += errors as f64;
        } else if let Some(base) = crate::keyboard::base_key(c) {
            if base != ' ' && !symbols.contains(&base) {
                symbols.push(base);
            }
        }
    }
    let mut letters: Vec<(char, f64)> = letters.into_iter().collect();
    letters.sort_by(|x, y| y.1.total_cmp(&x.1));
    letters.truncate(6);
    let mut words: Vec<String> = a.missed_words.clone();
    words.extend(a.slow_words.iter().cloned());
    words.retain(|w| w.len() >= 2);
    let mut t = targets_from_profile(p);
    t.letters = normalise_weights(&letters);
    t.symbols = symbols;
    t.capitals = capitals;
    t.words = words;
    t
}

/// Build drill text: `n_words` words emphasising the targets.
pub fn build_text(t: &Targets, rng: &mut Rng, n_words: usize) -> String {
    let dict = words::list();
    let n_dict = dict.len() as f64;
    let mut cands: Vec<(&str, f64)> = dict
        .iter()
        .enumerate()
        .filter_map(|(rank, w)| {
            let mut s = 0.0;
            for (c, wt) in &t.letters {
                s += w.matches(*c).count() as f64 * wt;
            }
            for (bg, wt) in &t.bigrams {
                s += w.matches(bg.as_str()).count() as f64 * wt * 1.5;
            }
            if s <= 0.0 {
                return None;
            }
            let freq = 1.0 - 0.4 * (rank as f64 / n_dict);
            let len_f = match w.len() {
                0..=2 => 0.6,
                3..=9 => 1.0,
                _ => 0.7,
            };
            Some((*w, s * freq * len_f))
        })
        .collect();
    cands.sort_by(|a, b| b.1.total_cmp(&a.1));
    cands.truncate(150);
    let weights: Vec<f64> = cands.iter().map(|c| c.1).collect();
    let top = words::top(200);

    let pool = cands.len() + t.words.len();
    let per_word_cap = ((n_words as f64 / pool.max(1) as f64).ceil() as u32 + 1).max(3);
    let mut counts: BTreeMap<String, u32> = BTreeMap::new();
    let mut out: Vec<String> = Vec::with_capacity(n_words);
    let mut guard = 0;
    while out.len() < n_words && guard < n_words * 50 {
        guard += 1;
        let w: String = if !t.words.is_empty() && (cands.is_empty() || rng.chance(0.25)) {
            t.words[rng.below(t.words.len())].clone()
        } else if !cands.is_empty() {
            cands[rng.weighted(&weights)].0.to_string()
        } else {
            top[rng.below(top.len())].to_string()
        };
        if out.last() == Some(&w) && pool > 1 {
            continue;
        }
        let c = counts.entry(w.clone()).or_default();
        if *c >= per_word_cap && guard < n_words * 40 {
            continue;
        }
        *c += 1;
        out.push(w);
    }
    decorate(&mut out, t, rng);
    if t.symbols.contains(&'\n') {
        return in_lines(&out, rng);
    }
    out.join(" ")
}

/// Join words into short lines (4 to 8 words), for when Enter is a weak key.
fn in_lines(words: &[String], rng: &mut Rng) -> String {
    let mut text = String::new();
    let (mut on_line, mut line_len) = (0, 4 + rng.below(5));
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            if on_line >= line_len {
                text.push('\n');
                on_line = 0;
                line_len = 4 + rng.below(5);
            } else {
                text.push(' ');
            }
        }
        text.push_str(w);
        on_line += 1;
    }
    text
}

fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

/// Sprinkle in the punctuation, digits and capitals the typist needs to practise.
fn decorate(words: &mut Vec<String>, t: &Targets, rng: &mut Rng) {
    if words.is_empty() {
        return;
    }
    let has = |c: char| t.symbols.contains(&c);

    let digits: Vec<char> = t
        .symbols
        .iter()
        .copied()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if !digits.is_empty() {
        for i in (1..words.len()).rev() {
            if rng.chance(0.14) {
                let len = 2 + rng.below(3);
                let num: String = (0..len)
                    .map(|_| {
                        if rng.chance(0.7) {
                            digits[rng.below(digits.len())]
                        } else {
                            char::from(b'0' + rng.below(10) as u8)
                        }
                    })
                    .collect();
                words.insert(i, num);
            }
        }
    }
    if has('\'') {
        let cs = words::contractions();
        for w in words.iter_mut() {
            if rng.chance(0.15) {
                *w = cs[rng.below(cs.len())].to_string();
            } else if rng.chance(0.06) {
                *w = format!("\"{w}\"");
            }
        }
    }
    if has('-') {
        let mut i = 0;
        while i + 1 < words.len() {
            if rng.chance(0.1) {
                let next = words.remove(i + 1);
                words[i] = format!("{}-{}", words[i], next);
            }
            i += 1;
        }
    }
    if has('9') || has('0') {
        for w in words.iter_mut() {
            if rng.chance(0.08) {
                *w = format!("({w})");
            }
        }
    }
    if has('[') || has(']') {
        for w in words.iter_mut() {
            if rng.chance(0.12) {
                *w = if rng.chance(0.5) {
                    format!("[{w}]")
                } else {
                    format!("{{{w}}}")
                };
            }
        }
    }
    if has('=') {
        const OPS: [&str; 5] = ["=", "==", "+=", "+", "=>"];
        for i in (1..words.len()).rev() {
            if rng.chance(0.1) {
                words.insert(i, OPS[rng.below(OPS.len())].to_string());
            }
        }
    }
    let comma = if has(',') { 0.18 } else { 0.0 };
    let semi = if has(';') { 0.1 } else { 0.0 };
    let mut enders: Vec<char> = Vec::new();
    if has('.') {
        enders.push('.');
    }
    if has('/') {
        enders.push('?');
    }
    if has('1') {
        enders.push('!');
    }
    let cap_rate = if t.capitals { 0.25 } else { 0.0 };
    let mut capitalize_next = !enders.is_empty() || t.capitals;
    let n = words.len();
    for (i, w) in words.iter_mut().enumerate() {
        if capitalize_next || (cap_rate > 0.0 && rng.chance(cap_rate)) {
            *w = capitalize(w);
        }
        capitalize_next = false;
        if i + 1 == n {
            break;
        }
        if !enders.is_empty() && rng.chance(0.14) {
            w.push(enders[rng.below(enders.len())]);
            capitalize_next = true;
        } else if rng.chance(comma) {
            w.push(',');
        } else if rng.chance(semi) {
            w.push(if rng.chance(0.5) { ';' } else { ':' });
        }
    }
    if !enders.is_empty() {
        if let Some(last) = words.last_mut() {
            last.push(enders[0]);
        }
    }
}

pub fn weak_keys_drill(p: &Profile, rng: &mut Rng, n_words: usize) -> Drill {
    let t = targets_from_profile(p);
    if t.letters.is_empty() && t.bigrams.is_empty() && t.symbols.is_empty() && !t.capitals {
        let mut d = common_words_drill(rng, n_words);
        d.title = "Warm-up".into();
        d.focus =
            "Not enough data yet: type a few passages and the coach will find your weak keys."
                .into();
        return d;
    }
    Drill {
        title: "Weak-key drill".into(),
        text: build_text(&t, rng, n_words),
        focus: t.describe(),
    }
}

pub fn mistakes_drill(a: &SessionAnalysis, p: &Profile, rng: &mut Rng, n_words: usize) -> Drill {
    let t = targets_from_session(a, p);
    if t.letters.is_empty() && t.symbols.is_empty() && t.words.is_empty() {
        return weak_keys_drill(p, rng, n_words);
    }
    Drill {
        title: "Fix this session's mistakes".into(),
        text: build_text(&t, rng, n_words),
        focus: t.describe(),
    }
}

/// Repeat a word list (problem words, word bank) in shuffled order.
pub fn word_list_drill(list: &[String], rng: &mut Rng, n_words: usize, title: &str) -> Drill {
    let list: Vec<&String> = list.iter().filter(|w| !w.is_empty()).collect();
    if list.is_empty() {
        return common_words_drill(rng, n_words);
    }
    let mut out: Vec<String> = Vec::with_capacity(n_words);
    while out.len() < n_words {
        let mut round: Vec<&String> = list.clone();
        rng.shuffle(&mut round);
        if round.len() > 1 && out.last() == Some(round[0]) {
            round.swap(0, 1);
        }
        out.extend(round.into_iter().cloned());
    }
    out.truncate(n_words);
    let mut focus = list
        .iter()
        .take(8)
        .map(|s| s.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    if list.len() > 8 {
        focus.push_str(&format!(" and {} more", list.len() - 8));
    }
    Drill {
        title: title.into(),
        text: out.join(" "),
        focus,
    }
}

pub fn problem_words_drill(p: &Profile, rng: &mut Rng, n_words: usize) -> Drill {
    let words = p.problem_words(25);
    if words.is_empty() {
        let mut d = common_words_drill(rng, n_words);
        d.focus = "No problem words yet: words you miss or hesitate on will collect here.".into();
        return d;
    }
    word_list_drill(&words, rng, n_words, "Problem words")
}

pub fn common_words_drill(rng: &mut Rng, n_words: usize) -> Drill {
    let top = words::top(200);
    let mut out: Vec<&str> = Vec::with_capacity(n_words);
    while out.len() < n_words {
        let w = top[rng.below(top.len())];
        if out.last() != Some(&w) {
            out.push(w);
        }
    }
    Drill {
        title: "Common words".into(),
        text: out.join(" "),
        focus: "the 200 most common English words".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn targets(letters: &[char]) -> Targets {
        Targets {
            letters: letters.iter().map(|c| (*c, 1.0)).collect(),
            ..Default::default()
        }
    }

    #[test]
    fn weak_letter_drills_are_dense_in_those_letters() {
        let mut rng = Rng::new(7);
        let text = build_text(&targets(&['q', 'z']), &mut rng, 40);
        let words: Vec<&str> = text.split(' ').collect();
        assert_eq!(words.len(), 40);
        let hits = words
            .iter()
            .filter(|w| w.contains('q') || w.contains('z'))
            .count();
        assert!(hits >= 36, "only {hits}/40 words contain q or z: {text}");
    }

    #[test]
    fn symbols_and_capitals_are_added() {
        let mut rng = Rng::new(3);
        let t = Targets {
            letters: vec![('e', 1.0)],
            symbols: vec![',', '.', '5'],
            capitals: true,
            ..Default::default()
        };
        let text = build_text(&t, &mut rng, 60);
        assert!(text.contains(','), "{text}");
        assert!(text.contains('.'), "{text}");
        assert!(text.contains('5'), "{text}");
        assert!(text.chars().next().unwrap().is_ascii_uppercase(), "{text}");
        assert!(text.chars().all(|c| c.is_ascii() && c != '\n'));
    }

    #[test]
    fn enter_and_code_symbols_are_added() {
        let mut rng = Rng::new(11);
        let t = Targets {
            letters: vec![('t', 1.0)],
            symbols: vec!['\n', '[', '='],
            ..Default::default()
        };
        let text = build_text(&t, &mut rng, 80);
        assert!(text.contains('\n'), "{text}");
        assert!(text.contains('[') || text.contains('{'), "{text}");
        assert!(text.contains('='), "{text}");
        assert!(text.lines().all(|l| l.split(' ').count() <= 16), "{text}");
        assert_eq!(t.describe(), "keys t · symbols Enter [ =");
    }

    #[test]
    fn word_list_drill_uses_every_word() {
        let mut rng = Rng::new(1);
        let list = vec![
            "rhythm".to_string(),
            "necessary".to_string(),
            "quay".to_string(),
        ];
        let d = word_list_drill(&list, &mut rng, 12, "Word bank");
        for w in &list {
            assert!(d.text.contains(w.as_str()));
        }
        assert_eq!(d.text.split(' ').count(), 12);
    }

    #[test]
    fn empty_profile_falls_back_to_warm_up() {
        let mut rng = Rng::new(1);
        let d = weak_keys_drill(&Profile::default(), &mut rng, 20);
        assert_eq!(d.title, "Warm-up");
        assert_eq!(d.text.split(' ').count(), 20);
    }
}
