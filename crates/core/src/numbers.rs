//! Number practice: everyday sentences full of numbers, groups of digits weighted
//! towards the digits you miss or hesitate on, and data-entry records typed one
//! per line. The sentence and record templates live in `templates/numbers.json`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::profile::Profile;
use crate::rng::Rng;
use crate::template::{self, Env, Lists, Template, TemplateDef, Value};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum NumberStyle {
    #[default]
    Sentences,
    Digits,
    Records,
}

impl NumberStyle {
    pub const ALL: [NumberStyle; 3] = [
        NumberStyle::Sentences,
        NumberStyle::Digits,
        NumberStyle::Records,
    ];

    pub fn label(self) -> &'static str {
        match self {
            NumberStyle::Sentences => "In sentences",
            NumberStyle::Digits => "Digit groups",
            NumberStyle::Records => "Data entry",
        }
    }

    pub fn blurb(self) -> &'static str {
        match self {
            NumberStyle::Sentences => {
                "Everyday sentences with times, prices, dates, quantities and phone numbers."
            }
            NumberStyle::Digits => {
                "Groups of digits on the number row, with more of the digits you miss or hesitate on."
            }
            NumberStyle::Records => {
                "Lines of data - dates, IDs, amounts, percentages - with Enter after each record, like filling in a sheet."
            }
        }
    }
}

/// `1234567` -> `1,234,567`
pub fn grouped(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Cents as an amount: `128450` -> `1,284.50`
pub fn money(cents: u64) -> String {
    format!("{}.{:02}", grouped(cents / 100), cents % 100)
}

/// `3725` seconds -> `1:02:05`, `330` -> `5:30`.
fn race_time(total_secs: u64) -> String {
    let (h, m, s) = (total_secs / 3600, total_secs % 3600 / 60, total_secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Sentence and record templates, from `templates/numbers.json`.
struct NumberTemplates {
    lists: Lists,
    sentences: Vec<Template>,
    records: Vec<Template>,
}

#[derive(Deserialize)]
struct NumbersFile {
    #[serde(default)]
    lists: BTreeMap<String, Vec<serde_json::Value>>,
    sentences: Vec<TemplateDef>,
    records: Vec<TemplateDef>,
}

fn load() -> Result<NumberTemplates, String> {
    let f: NumbersFile =
        template::read_json("numbers.json", include_str!("../templates/numbers.json"));
    Ok(NumberTemplates {
        lists: template::lists_from(f.lists)?,
        sentences: template::parse_all(&f.sentences, "sentence")?,
        records: template::parse_all(&f.records, "record")?,
    })
}

static TEMPLATES: LazyLock<NumberTemplates> =
    LazyLock::new(|| load().unwrap_or_else(|e| panic!("crates/core/templates/numbers.json: {e}")));

/// The sentence templates (`records == false`) or the data-entry ones.
pub fn templates(records: bool) -> &'static [Template] {
    if records {
        &TEMPLATES.records
    } else {
        &TEMPLATES.sentences
    }
}

/// Number formats for the templates: `money(cents)`, `grouped(n)`,
/// `race_time(seconds)`, `clock(from_hour, to_hour)`, `date()` and `phone()`.
struct Formats;

fn signed(n: i64, f: fn(u64) -> String) -> String {
    if n < 0 {
        format!("-{}", f(n.unsigned_abs()))
    } else {
        f(n as u64)
    }
}

impl Env for Formats {
    fn call(
        &mut self,
        name: &str,
        args: &[Value],
        rng: &mut Rng,
        lists: &Lists,
    ) -> Option<Result<Value, String>> {
        let one = |f: fn(u64) -> String| match args {
            [v] => v.int().map(|n| Value::Text(signed(n, f))),
            _ => Err(format!("{name}() takes 1 value")),
        };
        Some(match name {
            "money" => one(money),
            "grouped" => one(grouped),
            "race_time" => one(race_time),
            "clock" => match args {
                [a, b] => match (a.int(), b.int()) {
                    (Ok(from), Ok(to)) if (0..=23).contains(&from) && from <= to && to <= 23 => {
                        let h = from + rng.below((to - from + 1) as usize) as i64;
                        Ok(Value::Text(format!("{h}:{:02}", rng.below(12) * 5)))
                    }
                    _ => Err("clock(from, to) takes two hours from 0 to 23".into()),
                },
                _ => Err("clock() takes 2 values".into()),
            },
            "date" if args.is_empty() => Ok(Value::Text(date(rng))),
            "phone" if args.is_empty() => match lists.get("area_codes") {
                Some(codes) if !codes.is_empty() => {
                    let area = &codes[rng.below(codes.len())];
                    Ok(Value::Text(format!("({area}) 555-01{:02}", rng.below(100))))
                }
                _ => Err("phone() needs a list called area_codes".into()),
            },
            "date" | "phone" => Err(format!("{name}() takes no values")),
            _ => return None,
        })
    }
}

/// `2026-04-17`, sometimes `04/17/2026`.
fn date(rng: &mut Rng) -> String {
    let (y, m, d) = (2025 + rng.below(3), 1 + rng.below(12), 1 + rng.below(28));
    if rng.chance(0.7) {
        format!("{y}-{m:02}-{d:02}")
    } else {
        format!("{m:02}/{d:02}/{y}")
    }
}

/// Fill in one of `list`, never the one at `last` when there is a choice.
/// Returns the text and the template used.
fn fill(list: &[Template], rng: &mut Rng, last: Option<usize>) -> Option<(String, usize)> {
    for _ in 0..20 {
        let k = next_kind(rng, list.len(), last);
        if let Ok(text) = list[k].render(rng, &TEMPLATES.lists, &mut Formats) {
            return Some((text, k));
        }
    }
    None
}

/// How often each digit 0-9 should come up: digits you miss or hesitate on more
/// than your other keys come up more (up to 3x), once there is enough data.
pub fn digit_weights(p: &Profile) -> [f64; 10] {
    let mut w = [1.0; 10];
    if !p.has_enough_data() {
        return w;
    }
    let keys = p.key_insights();
    let avg = keys.iter().map(|k| k.score).sum::<f64>() / keys.len().max(1) as f64;
    if avg <= 0.0 {
        return w;
    }
    for k in keys {
        if let Some(d) = k.key.to_digit(10) {
            w[d as usize] = (k.score / avg).clamp(0.6, 3.0);
        }
    }
    w
}

/// A different kind each time until all have been used.
fn next_kind(rng: &mut Rng, kinds: usize, last: Option<usize>) -> usize {
    if kinds < 2 {
        return 0;
    }
    let k = rng.below(kinds);
    if Some(k) == last {
        (k + 1 + rng.below(kinds - 1)) % kinds
    } else {
        k
    }
}

/// About `n_words` words (or digit groups) of number practice.
pub fn number_drill(
    style: NumberStyle,
    rng: &mut Rng,
    n_words: usize,
    weights: &[f64; 10],
) -> Drill {
    match style {
        NumberStyle::Sentences => {
            let mut out: Vec<String> = Vec::new();
            let (mut words, mut last) = (0, None);
            while words < n_words && !TEMPLATES.sentences.is_empty() {
                let Some((s, k)) = fill(&TEMPLATES.sentences, rng, last) else {
                    break;
                };
                last = Some(k);
                words += s.split(' ').count();
                out.push(s);
            }
            Drill {
                title: "Numbers in sentences".into(),
                text: out.join(" "),
                focus: "Times, prices, dates, quantities and phone numbers".into(),
            }
        }
        NumberStyle::Digits => {
            let groups: Vec<String> = (0..n_words)
                .map(|_| {
                    let len = 2 + rng.below(5);
                    (0..len)
                        .map(|_| char::from(b'0' + rng.weighted(weights) as u8))
                        .collect()
                })
                .collect();
            let mut weak: Vec<(usize, f64)> = weights
                .iter()
                .copied()
                .enumerate()
                .filter(|(_, w)| *w >= 1.3)
                .collect();
            weak.sort_by(|a, b| b.1.total_cmp(&a.1));
            let focus = if weak.is_empty() {
                "All ten digits, evenly mixed".to_string()
            } else {
                let d: Vec<String> = weak.iter().take(4).map(|(d, _)| d.to_string()).collect();
                format!(
                    "More of the digits you miss or hesitate on: {}",
                    d.join(" ")
                )
            };
            Drill {
                title: "Digit groups".into(),
                text: groups.join(" "),
                focus,
            }
        }
        NumberStyle::Records => {
            let lines = (n_words / 6).clamp(3, 30);
            let mut out = Vec::with_capacity(lines);
            let mut last = None;
            while out.len() < lines && !TEMPLATES.records.is_empty() {
                let Some((s, k)) = fill(&TEMPLATES.records, rng, last) else {
                    break;
                };
                last = Some(k);
                out.push(s);
            }
            Drill {
                title: "Data entry".into(),
                text: out.join("\n"),
                focus: "Dates, IDs, amounts and percentages, one record per line".into(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_grouped_numbers_and_money() {
        assert_eq!(grouped(7), "7");
        assert_eq!(grouped(1234), "1,234");
        assert_eq!(grouped(1234567), "1,234,567");
        assert_eq!(money(5), "0.05");
        assert_eq!(money(128450), "1,284.50");
        assert_eq!(race_time(330), "5:30");
        assert_eq!(race_time(3 * 3600 + 65), "3:01:05");
    }

    #[test]
    fn every_style_is_typeable_and_full_of_numbers() {
        let even = [1.0; 10];
        for style in NumberStyle::ALL {
            for seed in 0..100 {
                let mut rng = Rng::new(seed);
                let d = number_drill(style, &mut rng, 40, &even);
                assert!(d.text.is_ascii(), "{}", d.text);
                assert!(!d.text.contains("  "), "{}", d.text);
                let digits = d.text.chars().filter(char::is_ascii_digit).count();
                assert!(digits * 10 >= d.text.len(), "{}", d.text);
                match style {
                    NumberStyle::Records => {
                        assert_eq!(d.text.lines().count(), 6, "{}", d.text);
                    }
                    NumberStyle::Digits => {
                        assert_eq!(d.text.split(' ').count(), 40);
                        assert!(d.text.chars().all(|c| c == ' ' || c.is_ascii_digit()));
                    }
                    NumberStyle::Sentences => {
                        assert!(d.text.split(' ').count() >= 40);
                        assert!(d.text.ends_with('.') && !d.text.contains('\n'));
                    }
                }
            }
        }
    }

    #[test]
    fn every_template_fills_in_for_any_seed() {
        assert!(templates(false).len() >= 12 && templates(true).len() >= 5);
        for records in [false, true] {
            for t in templates(records) {
                for seed in 0..80 {
                    let s = t
                        .render(&mut Rng::new(seed), &TEMPLATES.lists, &mut Formats)
                        .unwrap();
                    assert!(
                        s.is_ascii() && !s.contains("  ") && !s.contains('\n'),
                        "{s}"
                    );
                    assert!(s.chars().any(|c| c.is_ascii_digit()), "{s}");
                    if !records {
                        assert!(s.ends_with('.'), "{s}");
                    }
                }
            }
        }
        let mut rng = Rng::new(1);
        let mut f = |name: &str, args: &[Value]| {
            Formats
                .call(name, args, &mut rng, &TEMPLATES.lists)
                .unwrap()
        };
        assert_eq!(
            f("money", &[Value::Int(128450)]).unwrap(),
            Value::Text("1,284.50".into())
        );
        assert_eq!(
            f("grouped", &[Value::Int(-1234)]).unwrap(),
            Value::Text("-1,234".into())
        );
        assert!(f("clock", &[Value::Int(9), Value::Int(30)]).is_err());
        assert!(f("money", &[]).is_err());
    }

    #[test]
    fn digit_groups_favour_weighted_digits() {
        let mut weights = [0.6; 10];
        weights[7] = 3.0;
        let mut rng = Rng::new(3);
        let d = number_drill(NumberStyle::Digits, &mut rng, 200, &weights);
        let sevens = d.text.chars().filter(|&c| c == '7').count();
        let ones = d.text.chars().filter(|&c| c == '1').count();
        assert!(sevens > ones * 3, "{sevens} vs {ones}");
        assert!(d.focus.ends_with(": 7"), "{}", d.focus);
        assert_eq!(digit_weights(&Profile::default()), [1.0; 10]);
    }
}
