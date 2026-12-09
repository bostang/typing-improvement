//! Number practice: everyday sentences full of numbers, groups of digits weighted
//! towards the digits you miss or hesitate on, and data-entry records typed one
//! per line.

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::profile::Profile;
use crate::rng::Rng;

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

const MONTHS: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

struct Num<'a> {
    rng: &'a mut Rng,
}

impl Num<'_> {
    fn int(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.rng.below((hi - lo + 1) as usize) as u64
    }
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.rng.below(xs.len())]
    }
    /// `(hour, minute)` with minutes in steps of five.
    fn hm(&mut self, from: u64, to: u64) -> (u64, u64) {
        (self.int(from, to), self.int(0, 11) * 5)
    }
    /// `7:45`
    fn time(&mut self, from: u64, to: u64) -> String {
        let (h, m) = self.hm(from, to);
        format!("{h}:{m:02}")
    }
    /// `(month name, day)`, days 1 to 20 so a later day fits in the month.
    fn month_day(&mut self) -> (&'static str, u64) {
        (self.pick(&MONTHS), self.int(1, 20))
    }
    /// `2026-04-17`, sometimes `04/17/2026`.
    fn date(&mut self) -> String {
        let (y, m, d) = (self.int(2025, 2027), self.int(1, 12), self.int(1, 28));
        if self.rng.chance(0.7) {
            format!("{y}-{m:02}-{d:02}")
        } else {
            format!("{m:02}/{d:02}/{y}")
        }
    }
    /// A fictional phone number: `(212) 555-0142`.
    fn phone(&mut self) -> String {
        let area = self.pick(&[202, 212, 305, 415, 503, 617, 646, 718, 917]);
        format!("({area}) 555-01{:02}", self.int(0, 99))
    }
}

/// `125` minutes -> `2:05:00`, `52` -> `52:00` (minutes and seconds otherwise).
fn race_time(total_secs: u64) -> String {
    let (h, m, s) = (total_secs / 3600, total_secs % 3600 / 60, total_secs % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn sentence(g: &mut Num, kind: usize) -> String {
    match kind {
        0 => {
            let airline = g.pick(&["BA", "LH", "AF", "KL", "NZ", "QF", "AC", "IB"]);
            let flight = g.int(100, 9899);
            let gate = format!("{}{}", g.pick(&['A', 'B', 'C', 'D', 'E']), g.int(1, 48));
            let at = g.time(6, 21);
            let mins = g.int(45, 190);
            format!("Flight {airline} {flight} leaves gate {gate} at {at} and lands {mins} minutes later.")
        }
        1 => {
            let qty = g.int(2, 48);
            let price = g.int(150, 4999);
            format!(
                "We ordered {qty} boxes at ${} each, so the total came to ${}.",
                money(price),
                money(price * qty)
            )
        }
        2 => {
            let (phone, at, guests) = (g.phone(), g.time(10, 19), g.int(2, 12));
            format!("Call {phone} before {at} to book a table for {guests}.")
        }
        3 => {
            let (year, people, schools) = (g.int(1890, 2025), g.int(1200, 98000), g.int(2, 40));
            format!(
                "In {year} the town had {} residents and {schools} schools.",
                grouped(people)
            )
        }
        4 => {
            let (room, floor) = (g.int(101, 940), g.int(1, 12));
            let (month, from) = g.month_day();
            let to = from + g.int(2, 8);
            format!("Room {room} on floor {floor} is free from {month} {from} to {month} {to}.")
        }
        5 => {
            let km = g.int(3, 21);
            let pace = g.int(270, 420);
            format!(
                "She ran {km} km in {}, a pace of {} per km.",
                race_time(km * pace),
                race_time(pace)
            )
        }
        6 => {
            let (invoice, amount) = (g.int(10000, 99999), g.int(2500, 2_500_000));
            let (month, day) = g.month_day();
            format!(
                "Invoice #{invoice} for ${} is due on {month} {day}.",
                money(amount)
            )
        }
        7 => {
            let (flour, milk, eggs) = (g.int(10, 60) * 10, g.int(4, 30) * 10, g.int(2, 4));
            format!("The recipe needs {flour} g of flour, {milk} ml of milk and {eggs} eggs.")
        }
        8 => {
            let (bus, every) = (g.int(1, 299), g.pick(&[6, 8, 10, 12, 15, 20, 30]));
            let (from, to) = (g.time(5, 9), g.time(18, 23));
            format!("Bus {bus} stops here every {every} minutes between {from} and {to}.")
        }
        9 => {
            let (major, minor, patch) = (g.int(1, 9), g.int(0, 19), g.int(0, 40));
            let (bugs, pct) = (g.int(3, 140), g.int(5, 60));
            format!(
                "Version {major}.{minor}.{patch} fixed {bugs} bugs and cut load time by {pct}%."
            )
        }
        10 => {
            let (kg, tenths) = (g.int(0, 24), g.int(1, 9));
            let (a, b, c) = (g.int(10, 80), g.int(10, 60), g.int(5, 40));
            format!("The parcel weighs {kg}.{tenths} kg and measures {a} x {b} x {c} cm.")
        }
        11 => {
            let pct = g.pick(&[10, 15, 20, 25, 30, 40, 50]);
            let items = g.int(3, 12);
            let before = g.int(20, 500) * 100 - 1;
            let after = before * (100 - pct) / 100;
            format!(
                "Save {pct}% on {items} items and the bill drops from ${} to ${}.",
                money(before),
                money(after)
            )
        }
        12 => {
            let rounds = g.int(3, 12);
            let a = g.int(12, 98);
            let b = g.int(10, a);
            let left = g.int(5, 60);
            format!(
                "After {rounds} rounds the score is {a} to {b}, with {left} points left to play."
            )
        }
        13 => {
            let (train, platform) = (g.int(100, 9999), g.int(1, 16));
            let (from, to) = (g.time(5, 11), g.time(12, 22));
            format!("Train {train} departs from platform {platform} at {from} and arrives at {to}.")
        }
        14 => {
            let (number, letter) = (g.int(1, 42), g.pick(&['A', 'B', 'C', 'D']));
            let (rent, bills) = (g.int(18, 90) * 25, g.int(40, 180));
            format!(
                "Apartment {number}{letter} rents for ${} a month, plus ${bills} for power and water.",
                grouped(rent)
            )
        }
        _ => {
            let (tablets, hours) = (g.int(1, 2), g.pick(&[4, 6, 8, 12]));
            let most = tablets * 24 / hours;
            format!(
                "Take {tablets} tablets every {hours} hours, and no more than {most} in 24 hours."
            )
        }
    }
}

const SENTENCE_KINDS: usize = 16;

fn record(g: &mut Num, kind: usize) -> String {
    match kind {
        0 => {
            let (date, invoice) = (g.date(), g.int(10000, 99999));
            let (qty, price) = (g.int(1, 48), g.int(99, 24999));
            format!(
                "{date} INV-{invoice} {qty} x ${} = ${}",
                money(price),
                money(price * qty)
            )
        }
        1 => {
            let date = g.date();
            let (h, m) = (g.int(6, 10), g.pick(&[0, 15, 30, 45]));
            let quarters = g.int(16, 40);
            let end = h * 60 + m + quarters * 15;
            let hours = quarters as f64 / 4.0;
            format!(
                "{date} {h:02}:{m:02}-{:02}:{:02} {hours} h Room {}",
                end / 60,
                end % 60,
                g.int(1, 40)
            )
        }
        2 => {
            let date = g.date();
            let (temp, tenths) = (g.int(0, 39) as i64 - 5, g.int(0, 9));
            let (humidity, wind, pressure) = (g.int(20, 95), g.int(0, 60), g.int(985, 1035));
            format!("{date} {temp}.{tenths} C {humidity}% {wind} km/h {pressure} hPa")
        }
        3 => {
            let (a, b) = (g.int(0, 9999), g.int(0, 9999));
            let balance = g.int(1000, 2_000_000);
            let (rate, hundredths) = (g.int(0, 9), g.int(0, 99));
            format!(
                "ACC-{a:04}-{b:04} ${} {rate}.{hundredths:02}% {}",
                money(balance),
                g.date()
            )
        }
        4 => {
            let (id, phone, ext) = (g.int(1000, 9999), g.phone(), g.int(100, 4999));
            format!("#{id} {phone} ext. {ext} {}", g.date())
        }
        _ => {
            let (sku, qty, price, reorder) = (
                g.int(100000, 999999),
                g.int(0, 480),
                g.int(99, 9999),
                g.int(5, 50),
            );
            format!(
                "SKU {sku} qty {qty} @ ${} reorder at {reorder}",
                money(price)
            )
        }
    }
}

const RECORD_KINDS: usize = 6;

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
            let mut g = Num { rng };
            let mut out: Vec<String> = Vec::new();
            let (mut words, mut last) = (0, None);
            while words < n_words {
                let k = next_kind(g.rng, SENTENCE_KINDS, last);
                last = Some(k);
                let s = sentence(&mut g, k);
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
            let mut g = Num { rng };
            let lines = (n_words / 6).clamp(3, 30);
            let mut out = Vec::with_capacity(lines);
            let mut last = None;
            for _ in 0..lines {
                let k = next_kind(g.rng, RECORD_KINDS, last);
                last = Some(k);
                out.push(record(&mut g, k));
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
