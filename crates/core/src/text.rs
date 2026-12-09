//! Text normalisation: turn whatever Claude (or the user) produced into characters
//! that can be typed on a standard US keyboard: a single line for prose, or lines
//! (typed with Enter) for code, formulas and multi-line practice.

use serde::{Deserialize, Serialize};

/// Map a non-ASCII character to typeable ASCII, or `None` to drop it.
fn fold(c: char) -> Option<&'static str> {
    Some(match c {
        '\u{2018}' | '\u{2019}' | '\u{201A}' | '\u{201B}' | '\u{2032}' | '\u{00B4}' => "'",
        '\u{201C}' | '\u{201D}' | '\u{201E}' | '\u{201F}' | '\u{2033}' | '\u{00AB}'
        | '\u{00BB}' => "\"",
        '\u{2010}' | '\u{2011}' | '\u{2012}' | '\u{2212}' => "-",
        '\u{2013}' | '\u{2014}' | '\u{2015}' => " - ",
        '\u{2026}' => "...",
        '\u{00A0}' | '\u{2002}' | '\u{2003}' | '\u{2007}' | '\u{2009}' | '\u{200A}'
        | '\u{202F}' | '\u{205F}' | '\u{2022}' | '\u{00B7}' => " ",
        'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' => "a",
        'À' | 'Á' | 'Â' | 'Ã' | 'Ä' | 'Å' | 'Ā' => "A",
        'ç' | 'ć' | 'č' => "c",
        'Ç' | 'Ć' | 'Č' => "C",
        'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ę' | 'ě' => "e",
        'È' | 'É' | 'Ê' | 'Ë' | 'Ē' => "E",
        'ì' | 'í' | 'î' | 'ï' | 'ī' => "i",
        'Ì' | 'Í' | 'Î' | 'Ï' => "I",
        'ñ' | 'ń' => "n",
        'Ñ' => "N",
        'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' => "o",
        'Ò' | 'Ó' | 'Ô' | 'Õ' | 'Ö' | 'Ø' => "O",
        'ù' | 'ú' | 'û' | 'ü' | 'ū' => "u",
        'Ù' | 'Ú' | 'Û' | 'Ü' => "U",
        'ý' | 'ÿ' => "y",
        'Ý' => "Y",
        'š' | 'ś' => "s",
        'Š' | 'Ś' => "S",
        'ž' | 'ź' | 'ż' => "z",
        'Ž' | 'Ź' | 'Ż' => "Z",
        'ł' => "l",
        'Ł' => "L",
        'æ' => "ae",
        'Æ' => "AE",
        'œ' => "oe",
        'Œ' => "OE",
        'ß' => "ss",
        _ => return None,
    })
}

/// Normalise text for typing: ASCII only, smart punctuation folded to plain
/// punctuation, all whitespace (including newlines) collapsed to single spaces.
pub fn normalize(input: &str) -> String {
    let mut folded = String::with_capacity(input.len());
    for c in input.chars() {
        if c.is_ascii() {
            if c.is_ascii_whitespace() {
                folded.push(' ');
            } else if !c.is_ascii_control() {
                folded.push(c);
            }
        } else if let Some(s) = fold(c) {
            folded.push_str(s);
        } else if c.is_whitespace() {
            folded.push(' ');
        }
    }
    let mut out = String::with_capacity(folded.len());
    let mut prev_space = true; // also trims leading spaces
    for c in folded.chars() {
        if c == ' ' {
            if !prev_space {
                out.push(' ');
            }
            prev_space = true;
        } else {
            out.push(c);
            prev_space = false;
        }
    }
    while out.ends_with(' ') {
        out.pop();
    }
    out
}

/// How [`normalize_lines`] treats the inside of each line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineMode {
    /// Each line is normalised like prose: trimmed, runs of spaces collapsed.
    Prose,
    /// Indentation and inner spacing are kept: tabs become spaces (4-column tab
    /// stops), the indentation every line shares is removed and trailing spaces
    /// are dropped.
    Code,
}

/// Fold one line of code to typeable ASCII, keeping its spacing.
fn fold_code_line(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    for c in line.chars() {
        if c == '\t' {
            let col = out.chars().count();
            out.push_str(&" ".repeat(4 - col % 4));
        } else if c.is_ascii() {
            if c.is_ascii_whitespace() {
                out.push(' ');
            } else if !c.is_ascii_control() {
                out.push(c);
            }
        } else if let Some(s) = fold(c) {
            out.push_str(s);
        } else if c.is_whitespace() {
            out.push(' ');
        }
    }
    out.truncate(out.trim_end_matches(' ').len());
    out
}

/// Normalise text but keep its line breaks, for practice that includes Enter.
/// Line endings become `\n`, runs of blank lines shrink to one, and blank lines at
/// the start and end are dropped.
pub fn normalize_lines(input: &str, mode: LineMode) -> String {
    let input = input.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines: Vec<String> = input
        .split('\n')
        .map(|l| match mode {
            LineMode::Prose => normalize(l),
            LineMode::Code => fold_code_line(l),
        })
        .collect();
    if mode == LineMode::Code {
        let indent = lines
            .iter()
            .filter(|l| !l.is_empty())
            .map(|l| l.len() - l.trim_start_matches(' ').len())
            .min()
            .unwrap_or(0);
        for l in lines.iter_mut().filter(|l| !l.is_empty()) {
            l.drain(..indent);
        }
    }
    let mut out = String::with_capacity(input.len());
    let mut blank_before = false;
    for line in lines {
        if line.is_empty() {
            blank_before = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank_before { "\n\n" } else { "\n" });
        }
        blank_before = false;
        out.push_str(&line);
    }
    out
}

/// What kind of text is being typed. It decides how the text is shown and which of
/// its words count towards your problem words.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TextStyle {
    #[default]
    Prose,
    /// Program code: shown smaller, in lines; its tokens are not words.
    Code,
    /// Spreadsheet formulas, one per line.
    Formulas,
    /// Text built around numbers.
    Numbers,
}

impl TextStyle {
    /// The style of a saved passage, from its category.
    pub fn of_category(category: &str) -> TextStyle {
        match category {
            "code" => TextStyle::Code,
            "excel" => TextStyle::Formulas,
            "numbers" => TextStyle::Numbers,
            _ => TextStyle::Prose,
        }
    }

    /// Whether a (cleaned) word from this kind of text should count towards your
    /// problem words. Code tokens, formulas and bare numbers would crowd out the
    /// real words you want to practise.
    pub fn keeps_word(self, w: &str) -> bool {
        match self {
            TextStyle::Prose => true,
            TextStyle::Code | TextStyle::Formulas => false,
            TextStyle::Numbers => {
                w.chars().any(|c| c.is_ascii_alphabetic()) && !w.chars().any(|c| c.is_ascii_digit())
            }
        }
    }

    /// Shown in a smaller font with more lines in view.
    pub fn is_code_like(self) -> bool {
        matches!(self, TextStyle::Code | TextStyle::Formulas)
    }
}

/// Character-index ranges `[start, end)` of the words in `chars` (separated by
/// spaces or line breaks).
pub fn word_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, &c) in chars.iter().enumerate() {
        match (c.is_whitespace(), start) {
            (false, None) => start = Some(i),
            (true, Some(s)) => {
                spans.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        spans.push((s, chars.len()));
    }
    spans
}

/// Lower-case a word and strip surrounding punctuation (inner apostrophes and
/// hyphens are kept, e.g. `"Don't,"` -> `don't`).
pub fn clean_word(w: &str) -> String {
    w.trim_matches(|c: char| !c.is_ascii_alphanumeric())
        .to_ascii_lowercase()
}

pub fn word_count(s: &str) -> usize {
    s.split_whitespace().count()
}

/// Rough token estimate (about 4 characters per token for English prose).
pub fn approx_tokens(s: &str) -> usize {
    s.len().div_ceil(4)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_smart_punctuation_and_whitespace() {
        let s = "  \u{201C}Hello\u{201D}\u{2014}it\u{2019}s  caf\u{00E9}\u{2026}\nNew line\t";
        assert_eq!(normalize(s), "\"Hello\" - it's cafe... New line");
    }

    #[test]
    fn drops_untypeable_characters() {
        assert_eq!(normalize("ok \u{1F600} done"), "ok done");
    }

    #[test]
    fn word_spans_split_on_spaces() {
        let chars: Vec<char> = "ab cd  e".chars().collect();
        assert_eq!(word_spans(&chars), vec![(0, 2), (3, 5), (7, 8)]);
        let lines: Vec<char> = "ab\n  cd".chars().collect();
        assert_eq!(word_spans(&lines), vec![(0, 2), (5, 7)]);
    }

    #[test]
    fn prose_lines_keep_breaks_and_one_blank_line() {
        let s = "\n\n  Hi  Sam,\r\n\r\n\r\n\u{201C}Thanks\u{201D}\tfor  it.\nBest,\n  \n";
        assert_eq!(
            normalize_lines(s, LineMode::Prose),
            "Hi Sam,\n\n\"Thanks\" for it.\nBest,"
        );
    }

    #[test]
    fn code_lines_keep_indentation_and_drop_the_shared_part() {
        let s = "    def f(x):\n\treturn  x  # tab\n\n\n        \n    print(f(1))   \n";
        assert_eq!(
            normalize_lines(s, LineMode::Code),
            "def f(x):\nreturn  x  # tab\n\nprint(f(1))"
        );
        let nested = "  if a:\n      b()\n  c()";
        assert_eq!(
            normalize_lines(nested, LineMode::Code),
            "if a:\n    b()\nc()"
        );
        // Tabs expand to the next 4-column stop.
        assert_eq!(normalize_lines("x\ta\n\tb", LineMode::Code), "x   a\n    b");
        // Already normalised text is unchanged.
        let code = "fn main() {\n    println!(\"hi\");\n}";
        assert_eq!(normalize_lines(code, LineMode::Code), code);
    }

    #[test]
    fn text_styles_decide_which_words_count() {
        assert!(TextStyle::Prose.keeps_word("anything"));
        assert!(!TextStyle::Code.keeps_word("println"));
        assert!(!TextStyle::Formulas.keeps_word("vlookup"));
        assert!(TextStyle::Numbers.keeps_word("invoice"));
        assert!(!TextStyle::Numbers.keeps_word("4821"));
        assert!(!TextStyle::Numbers.keeps_word("inv-4821"));
        assert_eq!(TextStyle::of_category("code"), TextStyle::Code);
        assert_eq!(TextStyle::of_category("excel"), TextStyle::Formulas);
        assert_eq!(TextStyle::of_category("stoicism"), TextStyle::Prose);
    }

    #[test]
    fn clean_word_strips_outer_punctuation() {
        assert_eq!(clean_word("\"Don't,"), "don't");
        assert_eq!(clean_word("(long-term)."), "long-term");
        assert_eq!(clean_word("..."), "");
    }
}
