//! Text normalisation: turn whatever Claude (or the user) produced into a single line
//! of characters that can be typed on a standard US keyboard.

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

/// Character-index ranges `[start, end)` of the space-separated words in `chars`.
pub fn word_spans(chars: &[char]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut start = None;
    for (i, &c) in chars.iter().enumerate() {
        match (c == ' ', start) {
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
    }

    #[test]
    fn clean_word_strips_outer_punctuation() {
        assert_eq!(clean_word("\"Don't,"), "don't");
        assert_eq!(clean_word("(long-term)."), "long-term");
        assert_eq!(clean_word("..."), "");
    }
}
