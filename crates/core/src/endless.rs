//! Endless practice: text that keeps coming, a piece at a time, for as long as you
//! keep typing. Good for building endurance, or for typing while you listen to a
//! podcast. See [`crate::engine::Session::endless`] and [`crate::endurance`].

use serde::{Deserialize, Serialize};

use crate::drills::{build_text, targets_from_profile, Targets};
use crate::paragraphs::documents;
use crate::profile::Profile;
use crate::rng::Rng;
use crate::text::{normalize_lines, LineMode};
use crate::words;

/// Where endless text comes from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum EndlessSource {
    /// The 200 most common words, all lower case: easy to keep going.
    #[default]
    CommonWords,
    /// Words built around your weak keys and letter pairs.
    WeakKeys,
    /// Emails, notes and stories one after another, typed with Enter.
    Documents,
}

impl EndlessSource {
    pub const ALL: [EndlessSource; 3] = [
        EndlessSource::CommonWords,
        EndlessSource::WeakKeys,
        EndlessSource::Documents,
    ];

    pub fn label(self) -> &'static str {
        match self {
            EndlessSource::CommonWords => "Common words",
            EndlessSource::WeakKeys => "Weak keys",
            EndlessSource::Documents => "Documents",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            EndlessSource::CommonWords => {
                "Everyday lower-case words. Little to think about, so you can keep going while you listen to something."
            }
            EndlessSource::WeakKeys => {
                "Words built around the keys and letter pairs you miss or hesitate on."
            }
            EndlessSource::Documents => {
                "Emails, notes and short stories one after another, with Enter at the end of each line."
            }
        }
    }
}

/// Words in a piece of common-word or weak-key text.
const WORDS_PER_PIECE: usize = 40;

/// Endless text, a piece at a time.
pub struct Feed {
    source: EndlessSource,
    rng: Rng,
    /// Weak-key targets, worked out once at the start.
    targets: Option<Targets>,
    /// Documents in the order they'll come.
    order: Vec<usize>,
    next_doc: usize,
    last_word: Option<&'static str>,
}

impl Feed {
    pub fn new(source: EndlessSource, profile: &Profile, seed: u64) -> Self {
        let mut rng = Rng::new(seed);
        let targets = match source {
            EndlessSource::WeakKeys => Some(targets_from_profile(profile)),
            _ => None,
        }
        // Same rule as the weak-key drill: without weak keys, common words.
        .filter(|t| {
            !(t.letters.is_empty() && t.bigrams.is_empty() && t.symbols.is_empty() && !t.capitals)
        });
        let mut order: Vec<usize> = (0..documents().len()).collect();
        rng.shuffle(&mut order);
        Feed {
            source,
            rng,
            targets,
            order,
            next_doc: 0,
            last_word: None,
        }
    }

    pub fn source(&self) -> EndlessSource {
        self.source
    }

    /// What the text practises, for the screen.
    pub fn focus(&self) -> String {
        match (self.source, &self.targets) {
            (EndlessSource::WeakKeys, Some(t)) => t.describe(),
            (EndlessSource::WeakKeys, None) => {
                "Not enough data on your weak keys yet, so: common words.".into()
            }
            (EndlessSource::CommonWords, _) => "the 200 most common English words".into(),
            (EndlessSource::Documents, _) => "line breaks, capitals and punctuation".into(),
        }
    }

    /// The next piece of text. It ends with what separates it from the next
    /// piece (a space, or line breaks), so pieces can be added one after another.
    pub fn next_piece(&mut self) -> String {
        let (text, sep) = match (self.source, &self.targets) {
            (EndlessSource::Documents, _) if !self.order.is_empty() => {
                let doc = &documents()[self.order[self.next_doc]];
                self.next_doc += 1;
                if self.next_doc == self.order.len() {
                    // Start again in a new order, never with the document just typed.
                    let last = self.order[self.order.len() - 1];
                    self.rng.shuffle(&mut self.order);
                    if self.order.len() > 1 && self.order[0] == last {
                        self.order.swap(0, 1);
                    }
                    self.next_doc = 0;
                }
                (normalize_lines(&doc.text, LineMode::Prose), "\n\n")
            }
            (EndlessSource::WeakKeys, Some(t)) => {
                let text = build_text(t, &mut self.rng, WORDS_PER_PIECE);
                // Text in short lines (when Enter is a weak key) goes on on a new line.
                let sep = if text.contains('\n') { "\n" } else { " " };
                (text, sep)
            }
            _ => (self.common_words(), " "),
        };
        text + sep
    }

    fn common_words(&mut self) -> String {
        let top = words::top(200);
        let mut out: Vec<&str> = Vec::with_capacity(WORDS_PER_PIECE);
        while out.len() < WORDS_PER_PIECE && !top.is_empty() {
            let w = top[self.rng.below(top.len())];
            if top.len() > 1
                && (out.last() == Some(&w) || (out.is_empty() && self.last_word == Some(w)))
            {
                continue;
            }
            out.push(w);
        }
        self.last_word = out.last().copied();
        out.join(" ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::analysis::KeySample;
    use crate::engine::{ErrorMode, Session};

    fn feed_text(source: EndlessSource, profile: &Profile, pieces: usize) -> (Feed, String) {
        let mut f = Feed::new(source, profile, 7);
        let text: String = (0..pieces).map(|_| f.next_piece()).collect();
        (f, text)
    }

    #[test]
    fn common_words_go_on_and_on_without_repeats_in_a_row() {
        let (f, text) = feed_text(EndlessSource::CommonWords, &Profile::default(), 10);
        assert!(text.ends_with(' ') && !text.starts_with(' '));
        let words: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(words.len(), 10 * WORDS_PER_PIECE);
        assert!(words.windows(2).all(|w| w[0] != w[1]), "{text}");
        assert!(words.iter().all(|w| words::top(200).contains(w)));
        assert!(f.focus().contains("200"));
    }

    #[test]
    fn documents_follow_each_other_and_all_come_round() {
        let n = documents().len();
        let (_, text) = feed_text(EndlessSource::Documents, &Profile::default(), 2 * n + 1);
        assert!(!text.starts_with('\n') && text.ends_with("\n\n"));
        let docs: Vec<String> = documents()
            .iter()
            .map(|d| normalize_lines(&d.text, LineMode::Prose))
            .collect();
        // Every document comes once in each round, after a blank line.
        for d in &docs {
            assert!(text.matches(d.as_str()).count() >= 2, "{d}");
        }
        assert!(docs.iter().any(|d| text.starts_with(d.as_str())));
        assert_eq!(normalize_lines(&text, LineMode::Prose), text.trim_end());
    }

    #[test]
    fn weak_keys_use_the_profile_or_fall_back_to_common_words() {
        let (f, text) = feed_text(EndlessSource::WeakKeys, &Profile::default(), 2);
        assert!(f.focus().starts_with("Not enough data"));
        assert_eq!(text.split_whitespace().count(), 2 * WORDS_PER_PIECE);

        let mut p = Profile::default();
        let mut q = KeySample {
            attempts: 400,
            errors: 80,
            ..Default::default()
        };
        q.lat_sum = 400.0 * 400.0;
        q.lat_n = 400;
        let mut a = crate::analysis::SessionAnalysis::default();
        a.keys.insert("q".into(), q);
        for c in "abcdefghijklmnoprstuvwxyz".chars() {
            a.keys.insert(
                c.to_string(),
                KeySample {
                    attempts: 400,
                    errors: 2,
                    lat_sum: 400.0 * 150.0,
                    lat_n: 400,
                },
            );
        }
        p.record(&a, Default::default());
        let (f, text) = feed_text(EndlessSource::WeakKeys, &p, 3);
        assert!(!f.focus().starts_with("Not enough data"), "{}", f.focus());
        assert!(text.matches('q').count() >= 10, "{text}");
    }

    #[test]
    fn pieces_join_into_one_session() {
        for source in EndlessSource::ALL {
            let mut f = Feed::new(source, &Profile::default(), 3);
            let mut s = Session::endless(&f.next_piece(), ErrorMode::StopOnError);
            for _ in 0..3 {
                let more = f.next_piece();
                s.extend(&more);
            }
            let text: String = s.target().iter().collect();
            assert!(
                !text.contains("  ") && !text.contains("\n\n\n"),
                "{source:?}"
            );
            assert!(!source.label().is_empty() && !source.blurb().is_empty());
        }
    }
}
