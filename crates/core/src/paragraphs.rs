//! Multi-line practice: everyday documents laid out in lines and paragraphs
//! (emails, notes, lists, recipes, short stories), and a drill of short lines of
//! common words, so pressing Enter becomes part of your rhythm. The documents live
//! in `templates/paragraphs.json`.

use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::rng::Rng;
use crate::template;
use crate::text::{normalize_lines, LineMode};
use crate::words;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ParagraphStyle {
    #[default]
    Documents,
    Lines,
}

impl ParagraphStyle {
    pub const ALL: [ParagraphStyle; 2] = [ParagraphStyle::Documents, ParagraphStyle::Lines];

    pub fn label(self) -> &'static str {
        match self {
            ParagraphStyle::Documents => "Everyday documents",
            ParagraphStyle::Lines => "Line-break drill",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            ParagraphStyle::Documents => {
                "Emails, notes, lists, recipes and short stories, laid out in lines and paragraphs as you would write them."
            }
            ParagraphStyle::Lines => {
                "Common words in short lines, with a blank line between paragraphs, so Enter becomes part of your rhythm."
            }
        }
    }
}

/// A multi-line text to type.
#[derive(Clone, Debug, Deserialize)]
pub struct Document {
    pub title: String,
    /// Written in JSON as a list of lines (an empty line between paragraphs).
    #[serde(deserialize_with = "template::joined_lines")]
    pub text: String,
}

/// `templates/paragraphs.json`.
#[derive(Deserialize)]
struct DocumentsFile {
    documents: Vec<Document>,
}

static DOCUMENTS: LazyLock<Vec<Document>> = LazyLock::new(|| {
    template::read_json::<DocumentsFile>(
        "paragraphs.json",
        include_str!("../templates/paragraphs.json"),
    )
    .documents
});

pub fn documents() -> &'static [Document] {
    &DOCUMENTS
}

/// A random document, never the one titled `avoid` (the one just typed) when
/// there is a choice.
pub fn document_drill(rng: &mut Rng, avoid: &str) -> Drill {
    let list = documents();
    if list.is_empty() {
        return line_drill(rng, 40);
    }
    let mut i = rng.below(list.len());
    if list.len() > 1 && list[i].title == avoid {
        i = (i + 1 + rng.below(list.len() - 1)) % list.len();
    }
    let doc = &list[i];
    let text = normalize_lines(&doc.text, LineMode::Prose);
    let breaks = text.matches('\n').count();
    Drill {
        title: doc.title.clone(),
        focus: format!("{breaks} line breaks · press Enter at every ↵"),
        text,
    }
}

fn capitalize(w: &str) -> String {
    let mut c = w.chars();
    match c.next() {
        Some(f) => f.to_ascii_uppercase().to_string() + c.as_str(),
        None => String::new(),
    }
}

/// About `n_words` common words in lines of 3 to 7 words, grouped into
/// paragraphs of 3 to 5 lines: each line starts with a capital and each
/// paragraph ends with a full stop.
pub fn line_drill(rng: &mut Rng, n_words: usize) -> Drill {
    let top = words::top(200);
    let mut paragraphs: Vec<Vec<String>> = vec![Vec::new()];
    let mut count = 0;
    while count < n_words {
        let len = (3 + rng.below(5)).min(n_words - count).max(1);
        let mut line: Vec<&str> = Vec::with_capacity(len);
        while line.len() < len {
            let w = top[rng.below(top.len())];
            if line.last() != Some(&w) {
                line.push(w);
            }
        }
        count += len;
        let mut text = line.join(" ");
        text = capitalize(&text);
        let current = paragraphs.last_mut().expect("there is always a paragraph");
        current.push(text);
        // A new paragraph only when enough words are left for two more lines.
        let room = n_words.saturating_sub(count) >= 8;
        if room && (current.len() >= 5 || (current.len() >= 3 && rng.chance(0.45))) {
            paragraphs.push(Vec::new());
        }
    }
    let text = paragraphs
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(|p| p.join("\n") + ".")
        .collect::<Vec<_>>()
        .join("\n\n");
    Drill {
        title: "Line-break drill".into(),
        focus: "Short lines: press Enter at the end of each one, twice between paragraphs".into(),
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn documents_are_typeable_and_already_normalised() {
        assert!(documents().len() >= 12);
        for d in documents() {
            let text = normalize_lines(&d.text, LineMode::Prose);
            assert!(text.is_ascii(), "{}", d.title);
            assert_eq!(text, d.text, "{}", d.title);
            assert!(text.lines().count() >= 5, "{}", d.title);
            assert!(text.contains("\n\n"), "{}: no paragraph break", d.title);
        }
    }

    #[test]
    fn line_drill_has_short_capitalised_lines_and_paragraphs() {
        for seed in 0..50 {
            let mut rng = Rng::new(seed);
            let d = line_drill(&mut rng, 60);
            assert_eq!(d.text.split_whitespace().count(), 60, "{}", d.text);
            assert_eq!(normalize_lines(&d.text, LineMode::Prose), d.text);
            assert!(d.text.ends_with('.'));
            for para in d.text.split("\n\n") {
                assert!(para.lines().count() <= 7, "{para}");
                assert!(para.split_whitespace().count() >= 3, "{para}");
            }
            for line in d.text.lines().filter(|l| !l.is_empty()) {
                let n = line.split(' ').count();
                assert!((1..=7).contains(&n), "{line}");
                assert!(line.starts_with(|c: char| c.is_ascii_uppercase()), "{line}");
            }
        }
    }

    #[test]
    fn picks_a_different_document_next_time() {
        let mut rng = Rng::new(4);
        let first = document_drill(&mut rng, "");
        for _ in 0..30 {
            assert_ne!(document_drill(&mut rng, &first.title).title, first.title);
        }
    }
}
