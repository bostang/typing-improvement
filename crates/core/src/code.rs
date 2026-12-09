//! Code practice: short, everyday snippets in several languages. Each line ends
//! with Enter, and the engine fills in indentation the way an editor does, so you
//! practise the brackets, operators and punctuation that code is made of.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::keyboard::key_label;
use crate::rng::Rng;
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
pub struct Snippet {
    pub title: &'static str,
    pub code: &'static str,
}

/// The longest line in any snippet, so code fits the typing area without wrapping.
pub const MAX_LINE_CHARS: usize = 64;

pub fn snippets(lang: Language) -> &'static [Snippet] {
    match lang {
        Language::Java => JAVA,
        Language::Cpp => CPP,
        Language::Python => PYTHON,
        Language::Rust => RUST,
        Language::Markup => MARKUP,
    }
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
    let mut i = rng.below(list.len());
    if list.len() > 1 && title_of(lang, &list[i]) == avoid {
        i = (i + 1 + rng.below(list.len() - 1)) % list.len();
    }
    let s = &list[i];
    let text = normalize_lines(s.code, LineMode::Code);
    Drill {
        title: title_of(lang, s),
        focus: describe(&text),
        text,
    }
}

const PYTHON: &[Snippet] = &[
    Snippet {
        title: "Binary search",
        code: r##"
def binary_search(items, target):
    lo, hi = 0, len(items) - 1
    while lo <= hi:
        mid = (lo + hi) // 2
        if items[mid] == target:
            return mid
        if items[mid] < target:
            lo = mid + 1
        else:
            hi = mid - 1
    return -1
"##,
    },
    Snippet {
        title: "Most common words",
        code: r##"
from collections import Counter

def top_words(text, n=5):
    words = [w.strip(".,!?").lower() for w in text.split()]
    counts = Counter(w for w in words if w)
    return counts.most_common(n)
"##,
    },
    Snippet {
        title: "Dataclass",
        code: r##"
from dataclasses import dataclass, field

@dataclass
class Invoice:
    number: str
    items: list[tuple[str, float]] = field(default_factory=list)

    def total(self) -> float:
        return round(sum(price for _, price in self.items), 2)
"##,
    },
    Snippet {
        title: "Reading a CSV file",
        code: r##"
import csv

def load_prices(path):
    prices = {}
    with open(path, newline="") as f:
        for row in csv.DictReader(f):
            prices[row["sku"]] = float(row["price"])
    return prices
"##,
    },
    Snippet {
        title: "Generator",
        code: r##"
def fibonacci(limit):
    a, b = 0, 1
    while a < limit:
        yield a
        a, b = b, a + b

print(list(fibonacci(100)))
"##,
    },
    Snippet {
        title: "Timing decorator",
        code: r##"
import time
from functools import wraps

def timed(func):
    @wraps(func)
    def wrapper(*args, **kwargs):
        start = time.perf_counter()
        result = func(*args, **kwargs)
        elapsed = time.perf_counter() - start
        print(f"{func.__name__} took {elapsed:.3f}s")
        return result
    return wrapper
"##,
    },
    Snippet {
        title: "Grouping with a dict",
        code: r##"
from collections import defaultdict

def group_by_city(people):
    groups = defaultdict(list)
    for person in people:
        groups[person["city"]].append(person["name"])
    return {c: sorted(names) for c, names in groups.items()}
"##,
    },
    Snippet {
        title: "Handling bad input",
        code: r##"
def parse_age(value):
    try:
        age = int(value)
    except (TypeError, ValueError):
        return None
    if not 0 <= age <= 130:
        raise ValueError(f"age out of range: {age}")
    return age
"##,
    },
    Snippet {
        title: "A small class",
        code: r##"
class Stack:
    def __init__(self):
        self._items = []

    def push(self, item):
        self._items.append(item)

    def pop(self):
        if not self._items:
            raise IndexError("pop from empty stack")
        return self._items.pop()

    def __len__(self):
        return len(self._items)
"##,
    },
];

const JAVA: &[Snippet] = &[
    Snippet {
        title: "Hello, names",
        code: r##"
public class Greeter {
    public static void main(String[] args) {
        String[] names = {"Ada", "Linus", "Grace"};
        for (String name : names) {
            System.out.println("Hello, " + name + "!");
        }
    }
}
"##,
    },
    Snippet {
        title: "Binary search",
        code: r##"
static int binarySearch(int[] items, int target) {
    int lo = 0, hi = items.length - 1;
    while (lo <= hi) {
        int mid = (lo + hi) >>> 1;
        if (items[mid] == target) return mid;
        if (items[mid] < target) lo = mid + 1;
        else hi = mid - 1;
    }
    return -1;
}
"##,
    },
    Snippet {
        title: "Records and streams",
        code: r##"
record Order(String id, String region, double amount) {}

Map<String, Double> totals = orders.stream()
    .filter(o -> o.amount() > 0)
    .collect(Collectors.groupingBy(
        Order::region,
        Collectors.summingDouble(Order::amount)));
"##,
    },
    Snippet {
        title: "Bank account class",
        code: r##"
public class BankAccount {
    private final String owner;
    private double balance;

    public BankAccount(String owner, double balance) {
        this.owner = owner;
        this.balance = balance;
    }

    public void deposit(double amount) {
        if (amount <= 0) {
            throw new IllegalArgumentException("Bad amount");
        }
        balance += amount;
    }
}
"##,
    },
    Snippet {
        title: "Reading a file",
        code: r##"
List<String> readLines(Path path) throws IOException {
    List<String> lines = new ArrayList<>();
    try (BufferedReader in = Files.newBufferedReader(path)) {
        String line;
        while ((line = in.readLine()) != null) {
            if (!line.isBlank()) {
                lines.add(line.trim());
            }
        }
    }
    return lines;
}
"##,
    },
    Snippet {
        title: "Counting words",
        code: r##"
Map<String, Integer> countWords(String text) {
    Map<String, Integer> counts = new HashMap<>();
    for (String word : text.toLowerCase().split("\\W+")) {
        if (word.isEmpty()) continue;
        counts.merge(word, 1, Integer::sum);
    }
    return counts;
}
"##,
    },
    Snippet {
        title: "Interfaces",
        code: r##"
interface Shape {
    double area();
}

record Circle(double r) implements Shape {
    public double area() { return Math.PI * r * r; }
}

record Rect(double w, double h) implements Shape {
    public double area() { return w * h; }
}
"##,
    },
    Snippet {
        title: "Switch expression",
        code: r##"
enum Level { LOW, MEDIUM, HIGH }

String describe(Level level) {
    return switch (level) {
        case LOW -> "All good";
        case MEDIUM -> "Keep an eye on it";
        case HIGH -> "Act now";
    };
}
"##,
    },
];

const CPP: &[Snippet] = &[
    Snippet {
        title: "Average of a vector",
        code: r##"
#include <iostream>
#include <vector>

int main() {
    std::vector<int> scores{72, 88, 95, 61};
    int total = 0;
    for (int s : scores) {
        total += s;
    }
    double avg = static_cast<double>(total) / scores.size();
    std::cout << "Average: " << avg << '\n';
    return 0;
}
"##,
    },
    Snippet {
        title: "A small class",
        code: r##"
class Counter {
public:
    explicit Counter(int start = 0) : value_(start) {}

    void increment() { ++value_; }
    int value() const { return value_; }

private:
    int value_;
};
"##,
    },
    Snippet {
        title: "Function template",
        code: r##"
template <typename T>
const T& clamp_to(const T& v, const T& lo, const T& hi) {
    if (v < lo) return lo;
    if (hi < v) return hi;
    return v;
}
"##,
    },
    Snippet {
        title: "Sorting with a lambda",
        code: r##"
struct Player {
    std::string name;
    int score;
};

void rank(std::vector<Player>& players) {
    auto by_score = [](const Player& a, const Player& b) {
        return a.score > b.score;
    };
    std::sort(players.begin(), players.end(), by_score);
}
"##,
    },
    Snippet {
        title: "Counting words",
        code: r##"
using WordCounts = std::unordered_map<std::string, int>;

WordCounts count_words(const std::string& text) {
    WordCounts counts;
    std::istringstream in(text);
    std::string word;
    while (in >> word) {
        ++counts[word];
    }
    return counts;
}
"##,
    },
    Snippet {
        title: "Smart pointers",
        code: r##"
struct Node {
    int value;
    std::unique_ptr<Node> next;
};

void push_front(std::unique_ptr<Node>& head, int value) {
    auto node = std::make_unique<Node>();
    node->value = value;
    node->next = std::move(head);
    head = std::move(node);
}
"##,
    },
    Snippet {
        title: "Binary search",
        code: r##"
int find_index(const std::vector<int>& v, int target) {
    auto it = std::lower_bound(v.begin(), v.end(), target);
    if (it != v.end() && *it == target) {
        return static_cast<int>(it - v.begin());
    }
    return -1;
}
"##,
    },
    Snippet {
        title: "Reading a file",
        code: r##"
std::vector<std::string> read_lines(const std::string& path) {
    std::ifstream file(path);
    if (!file) {
        throw std::runtime_error("cannot open " + path);
    }
    std::vector<std::string> lines;
    for (std::string line; std::getline(file, line);) {
        lines.push_back(line);
    }
    return lines;
}
"##,
    },
];

const RUST: &[Snippet] = &[
    Snippet {
        title: "Struct and impl",
        code: r##"
#[derive(Debug, Clone, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

impl Point {
    fn distance(&self, other: &Point) -> f64 {
        let dx = self.x - other.x;
        let dy = self.y - other.y;
        (dx * dx + dy * dy).sqrt()
    }
}
"##,
    },
    Snippet {
        title: "Enums and match",
        code: r##"
enum Command {
    Move { x: i32, y: i32 },
    Say(String),
    Quit,
}

fn run(cmd: Command) -> String {
    match cmd {
        Command::Move { x, y } => format!("go to ({x}, {y})"),
        Command::Say(text) => text,
        Command::Quit => "bye".to_string(),
    }
}
"##,
    },
    Snippet {
        title: "Errors with ?",
        code: r##"
use std::fs;
use std::io;

fn count_lines(path: &str) -> io::Result<usize> {
    let text = fs::read_to_string(path)?;
    Ok(text.lines().filter(|l| !l.trim().is_empty()).count())
}
"##,
    },
    Snippet {
        title: "Iterator chain",
        code: r##"
fn top_scores(scores: &[(String, u32)], n: usize) -> Vec<&str> {
    let mut sorted: Vec<_> = scores.iter().collect();
    sorted.sort_by(|a, b| b.1.cmp(&a.1));
    sorted.iter().take(n).map(|(s, _)| s.as_str()).collect()
}
"##,
    },
    Snippet {
        title: "Counting words",
        code: r##"
use std::collections::HashMap;

fn word_counts(text: &str) -> HashMap<String, usize> {
    let mut counts = HashMap::new();
    for word in text.split_whitespace() {
        *counts.entry(word.to_lowercase()).or_insert(0) += 1;
    }
    counts
}
"##,
    },
    Snippet {
        title: "Traits",
        code: r##"
trait Shape {
    fn area(&self) -> f64;
    fn name(&self) -> &str {
        "shape"
    }
}

struct Circle {
    radius: f64,
}

impl Shape for Circle {
    fn area(&self) -> f64 {
        std::f64::consts::PI * self.radius * self.radius
    }
}
"##,
    },
    Snippet {
        title: "Binary search",
        code: r##"
use std::cmp::Ordering;

fn find(items: &[i32], target: i32) -> Option<usize> {
    let (mut lo, mut hi) = (0, items.len());
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        match items[mid].cmp(&target) {
            Ordering::Equal => return Some(mid),
            Ordering::Less => lo = mid + 1,
            Ordering::Greater => hi = mid,
        }
    }
    None
}
"##,
    },
    Snippet {
        title: "Generics and a test",
        code: r##"
fn largest<T: PartialOrd + Copy>(items: &[T]) -> Option<T> {
    let mut iter = items.iter().copied();
    let first = iter.next()?;
    Some(iter.fold(first, |a, b| if b > a { b } else { a }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_largest() {
        assert_eq!(largest(&[3, 9, 4]), Some(9));
    }
}
"##,
    },
];

const MARKUP: &[Snippet] = &[
    Snippet {
        title: "HTML page",
        code: r##"
<!DOCTYPE html>
<html lang="en">
  <head>
    <meta charset="utf-8">
    <title>My Notes</title>
    <link rel="stylesheet" href="style.css">
  </head>
  <body>
    <h1>Today</h1>
    <p>Three things worth remembering.</p>
  </body>
</html>
"##,
    },
    Snippet {
        title: "HTML form",
        code: r##"
<form action="/signup" method="post">
  <label for="email">Email</label>
  <input id="email" name="email" type="email" required>
  <label for="plan">Plan</label>
  <select id="plan" name="plan">
    <option value="free">Free</option>
    <option value="pro" selected>Pro</option>
  </select>
  <button type="submit">Sign up</button>
</form>
"##,
    },
    Snippet {
        title: "HTML table",
        code: r##"
<table>
  <thead>
    <tr><th>Item</th><th>Qty</th><th>Price</th></tr>
  </thead>
  <tbody>
    <tr><td>Notebook</td><td>3</td><td>$4.50</td></tr>
    <tr><td>Pen</td><td>10</td><td>$1.20</td></tr>
  </tbody>
</table>
"##,
    },
    Snippet {
        title: "HTML navigation",
        code: r##"
<nav class="site-nav">
  <ul>
    <li><a href="/" class="active">Home</a></li>
    <li><a href="/blog">Blog</a></li>
    <li><a href="/about">About</a></li>
    <li><a href="mailto:hello@example.com">Contact</a></li>
  </ul>
</nav>
"##,
    },
    Snippet {
        title: "HTML article",
        code: r##"
<article class="post">
  <header>
    <h2>Five Minutes a Day</h2>
    <time datetime="2026-03-14">March 14, 2026</time>
  </header>
  <p>Short, focused practice beats <em>long</em> sessions.</p>
  <img src="keyboard.jpg" alt="A keyboard" width="600">
</article>
"##,
    },
    Snippet {
        title: "XML config",
        code: r##"
<?xml version="1.0" encoding="UTF-8"?>
<config version="2">
  <database host="localhost" port="5432">
    <name>inventory</name>
    <pool min="2" max="10"/>
  </database>
  <logging level="info" file="logs/app.log"/>
</config>
"##,
    },
    Snippet {
        title: "XML catalog",
        code: r##"
<catalog>
  <book id="bk101" available="true">
    <title>Practical Typing</title>
    <author>J. Rivera</author>
    <price currency="USD">24.95</price>
  </book>
  <book id="bk102" available="false">
    <title>Spreadsheet Basics</title>
    <author>M. Chen</author>
    <price currency="USD">19.50</price>
  </book>
</catalog>
"##,
    },
    Snippet {
        title: "Maven dependency",
        code: r##"
<dependencies>
  <dependency>
    <groupId>org.junit.jupiter</groupId>
    <artifactId>junit-jupiter</artifactId>
    <version>5.10.2</version>
    <scope>test</scope>
  </dependency>
</dependencies>
"##,
    },
    Snippet {
        title: "SVG icon",
        code: r##"
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100">
  <circle cx="50" cy="50" r="40" fill="#2a78d6"/>
  <rect x="30" y="30" width="40" height="40" fill="white"/>
  <text x="50" y="56" text-anchor="middle">Hi</text>
</svg>
"##,
    },
];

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
            for s in list {
                let text = normalize_lines(s.code, LineMode::Code);
                let name = title_of(lang, s);
                assert!(text.is_ascii(), "{name}");
                assert!(!text.contains('\t'), "{name}");
                assert!(text.lines().count() >= 5, "{name}");
                for line in text.lines() {
                    assert!(line.len() <= MAX_LINE_CHARS, "{name}: {line}");
                    assert_eq!(line.trim_end(), line, "{name}: trailing space");
                }
                // The text on screen is exactly the snippet as written.
                assert_eq!(text, s.code.trim_matches('\n'), "{name}");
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
