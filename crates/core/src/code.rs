//! Code practice: short, everyday snippets in several languages. Each line ends
//! with Enter, and the engine fills in indentation the way an editor does, so you
//! practise the brackets, operators and punctuation that code is made of. The
//! snippets live in `templates/code/`, one JSON file per language.

use std::collections::BTreeSet;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::keyboard::key_label;
use crate::rng::Rng;
use crate::template;
use crate::text::{normalize_lines, LineMode};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Language {
    Java,
    Cpp,
    #[default]
    Python,
    Rust,
    /// HTML and XML markup.
    Markup,
}

impl Language {
    pub const ALL: [Language; 5] = [
        Language::Java,
        Language::Cpp,
        Language::Python,
        Language::Rust,
        Language::Markup,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Language::Java => "Java",
            Language::Cpp => "C++",
            Language::Python => "Python",
            Language::Rust => "Rust",
            Language::Markup => "HTML/XML",
        }
    }
}

/// A short program or fragment to type.
#[derive(Clone, Debug, Deserialize)]
pub struct Snippet {
    pub title: String,
    /// Written in JSON as a list of lines.
    #[serde(deserialize_with = "template::joined_lines")]
    pub code: String,
}

/// The longest line in any snippet, so code fits the typing area without wrapping.
pub const MAX_LINE_CHARS: usize = 64;

/// `templates/code/<language>.json`. Its `"language"` names the language for
/// people reading the file.
#[derive(Deserialize)]
struct CodeFile {
    snippets: Vec<Snippet>,
}

fn file(lang: Language) -> (&'static str, &'static str) {
    match lang {
        Language::Java => (
            "code/java.json",
            include_str!("../templates/code/java.json"),
        ),
        Language::Cpp => ("code/cpp.json", include_str!("../templates/code/cpp.json")),
        Language::Python => (
            "code/python.json",
            include_str!("../templates/code/python.json"),
        ),
        Language::Rust => (
            "code/rust.json",
            include_str!("../templates/code/rust.json"),
        ),
        Language::Markup => (
            "code/markup.json",
            include_str!("../templates/code/markup.json"),
        ),
    }
}

fn read(lang: Language) -> CodeFile {
    let (name, json) = file(lang);
    template::read_json(name, json)
}

/// Snippets per language, in the order of [`Language::ALL`].
static SNIPPETS: LazyLock<Vec<Vec<Snippet>>> =
    LazyLock::new(|| Language::ALL.iter().map(|&l| read(l).snippets).collect());

pub fn snippets(lang: Language) -> &'static [Snippet] {
    let i = Language::ALL.iter().position(|&l| l == lang).unwrap_or(0);
    &SNIPPETS[i]
}

fn title_of(lang: Language, s: &Snippet) -> String {
    format!("{} · {}", lang.label(), s.title)
}

/// What a snippet trains: its symbols (the keys code adds to prose).
pub fn describe(code: &str) -> String {
    let symbols: BTreeSet<char> = code.chars().filter(|c| c.is_ascii_punctuation()).collect();
    let lines = code.lines().count();
    let mut parts = vec![format!("{lines} lines")];
    if !symbols.is_empty() {
        let s: Vec<String> = symbols.iter().map(|c| key_label(*c)).collect();
        parts.push(format!("symbols {}", s.join(" ")));
    }
    parts.join(" · ")
}

/// A random snippet in `lang`, never the one titled `avoid` (the one just typed)
/// when there is a choice.
pub fn snippet_drill(lang: Language, rng: &mut Rng, avoid: &str) -> Drill {
    let list = snippets(lang);
    if list.is_empty() {
        return Drill {
            title: format!("{} · no snippets", lang.label()),
            text: format!(
                "Add {} snippets to crates/core/templates/{}",
                lang.label(),
                file(lang).0
            ),
            focus: String::new(),
        };
    }
    let mut i = rng.below(list.len());
    if list.len() > 1 && title_of(lang, &list[i]) == avoid {
        i = (i + 1 + rng.below(list.len() - 1)) % list.len();
    }
    let s = &list[i];
    let text = normalize_lines(&s.code, LineMode::Code);
    Drill {
        title: title_of(lang, s),
        focus: describe(&text),
        text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snippets_are_typeable_and_fit_the_typing_area() {
        for lang in Language::ALL {
            let list = snippets(lang);
            assert!(
                list.len() >= 8,
                "{} has {} snippets",
                lang.label(),
                list.len()
            );
            let (file_name, json) = file(lang);
            let raw: serde_json::Value = serde_json::from_str(json).unwrap();
            assert_eq!(raw["language"], lang.label(), "{file_name}");
            for s in list {
                let text = normalize_lines(&s.code, LineMode::Code);
                let name = title_of(lang, s);
                assert!(text.is_ascii(), "{name}");
                assert!(!text.contains('\t'), "{name}");
                assert!(text.lines().count() >= 5, "{name}");
                for line in text.lines() {
                    assert!(line.len() <= MAX_LINE_CHARS, "{name}: {line}");
                    assert_eq!(line.trim_end(), line, "{name}: trailing space");
                }
                // The text on screen is exactly the snippet as written.
                assert_eq!(text, s.code, "{name}");
                // Indentation is in whole steps.
                let step = if lang == Language::Markup { 2 } else { 4 };
                for line in text.lines() {
                    let indent = line.len() - line.trim_start().len();
                    assert_eq!(indent % step, 0, "{name}: {line}");
                }
            }
        }
    }

    #[test]
    fn picks_a_different_snippet_next_time() {
        let mut rng = Rng::new(9);
        let first = snippet_drill(Language::Rust, &mut rng, "");
        for _ in 0..50 {
            let next = snippet_drill(Language::Rust, &mut rng, &first.title);
            assert_ne!(next.title, first.title);
            assert!(next.title.starts_with("Rust · "));
        }
        assert!(first.focus.contains("symbols"), "{}", first.focus);
        assert!(first.text.contains('\n'));
    }
}
