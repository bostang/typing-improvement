//! Built-in English word list for offline drills, roughly ordered from most to least
//! common, with extra coverage for rarer letters (j, k, q, v, x, z) so every key can
//! be drilled with real words. The lists live in `templates/words.json`.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::Deserialize;

use crate::template;

/// `templates/words.json`. `common` holds lines of words, most common first.
#[derive(Deserialize)]
struct WordsFile {
    common: Vec<String>,
    contractions: Vec<String>,
    operators: Vec<String>,
}

static FILE: LazyLock<WordsFile> =
    LazyLock::new(|| template::read_json("words.json", include_str!("../templates/words.json")));

static WORDS: LazyLock<Vec<&'static str>> = LazyLock::new(|| {
    let mut seen = BTreeSet::new();
    FILE.common
        .iter()
        .flat_map(|line| line.split_whitespace())
        .filter(|w| seen.insert(*w))
        .collect()
});

static CONTRACTIONS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| FILE.contractions.iter().map(String::as_str).collect());

static OPERATORS: LazyLock<Vec<&'static str>> =
    LazyLock::new(|| FILE.operators.iter().map(String::as_str).collect());

/// The word list with duplicates removed, most common first.
pub fn list() -> &'static [&'static str] {
    &WORDS
}

/// Contractions (`don't`, `it's`, ...) for apostrophe practice.
pub fn contractions() -> &'static [&'static str] {
    &CONTRACTIONS
}

/// Operators (`=`, `==`, `+=`, ...) mixed into drills when `=` is a weak key.
pub fn operators() -> &'static [&'static str] {
    &OPERATORS
}

/// The most frequent `n` words, for warm-up drills.
pub fn top(n: usize) -> &'static [&'static str] {
    let l = list();
    &l[..n.min(l.len())]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_is_clean_and_covers_every_letter() {
        let l = list();
        assert!(l.len() > 900, "only {} words", l.len());
        for w in l {
            assert!(w.chars().all(|c| c.is_ascii_lowercase()), "bad word {w:?}");
        }
        for c in 'a'..='z' {
            let n = l.iter().filter(|w| w.contains(c)).count();
            assert!(n >= 12, "letter {c} only appears in {n} words");
        }
        assert!(contractions().iter().all(|w| w.contains('\'')));
        assert!(!operators().is_empty() && operators().iter().all(|o| !o.contains(' ')));
    }
}
