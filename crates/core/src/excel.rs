//! Excel formula practice: realistic spreadsheet formulas, one per line. Each ends
//! with Enter, as when you confirm a cell. Cell references, ranges, sheet names,
//! criteria and numbers are random, so every set is new.

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::rng::Rng;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExcelLevel {
    Basic,
    #[default]
    Intermediate,
    Advanced,
}

impl ExcelLevel {
    pub const ALL: [ExcelLevel; 3] = [
        ExcelLevel::Basic,
        ExcelLevel::Intermediate,
        ExcelLevel::Advanced,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ExcelLevel::Basic => "Basic",
            ExcelLevel::Intermediate => "Intermediate",
            ExcelLevel::Advanced => "Advanced",
        }
    }

    /// What the level covers.
    pub fn blurb(self) -> &'static str {
        match self {
            ExcelLevel::Basic => {
                "Arithmetic and everyday functions: SUM, AVERAGE, MIN, MAX, COUNT, ROUND and text functions."
            }
            ExcelLevel::Intermediate => {
                "IF, COUNTIF, SUMIF, VLOOKUP, IFERROR, TEXT, joining text with &, and absolute references like $B$2."
            }
            ExcelLevel::Advanced => {
                "Nested IF with AND and OR, INDEX and MATCH, XLOOKUP, SUMIFS, LET, FILTER and table references."
            }
        }
    }

    /// Formulas per set (advanced formulas are longer).
    pub fn formulas(self) -> usize {
        match self {
            ExcelLevel::Basic => 10,
            ExcelLevel::Intermediate => 8,
            ExcelLevel::Advanced => 6,
        }
    }
}

const SHEETS: [&str; 6] = ["Data", "Sales", "Prices", "Staff", "Lookup", "Sheet2"];
const QUOTED_SHEETS: [&str; 4] = ["'Q1 Sales'", "'Price List'", "'2026 Budget'", "'Team Data'"];
const WORDS: [&str; 12] = [
    "East", "West", "North", "South", "Paid", "Open", "Closed", "Done", "Pending", "Shipped",
    "Online", "Retail",
];
/// Excel tables: name, number column, category column and its values.
type Table = (
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
);
const TABLES: [Table; 4] = [
    (
        "Sales",
        "Amount",
        "Region",
        &["East", "West", "North", "South"],
    ),
    (
        "Orders",
        "Total",
        "Status",
        &["Paid", "Open", "Shipped", "Pending"],
    ),
    (
        "Staff",
        "Salary",
        "Team",
        &["Sales", "Support", "Design", "Finance"],
    ),
    (
        "Stock",
        "Qty",
        "Store",
        &["Online", "Retail", "Outlet", "Downtown"],
    ),
];
const TEXT_FORMATS: [&str; 5] = [
    "yyyy-mm-dd",
    "dd/mm/yyyy",
    "mmm d, yyyy",
    "$#,##0.00",
    "0.0%",
];

struct Gen<'a> {
    rng: &'a mut Rng,
}

impl Gen<'_> {
    fn pick<T: Copy>(&mut self, xs: &[T]) -> T {
        xs[self.rng.below(xs.len())]
    }
    fn int(&mut self, lo: u32, hi: u32) -> u32 {
        lo + self.rng.below((hi - lo + 1) as usize) as u32
    }
    fn col(&mut self) -> char {
        char::from(b'A' + self.rng.below(8) as u8)
    }
    /// Two different columns.
    fn cols2(&mut self) -> (char, char) {
        let a = self.col();
        let mut b = self.col();
        while b == a {
            b = self.col();
        }
        (a, b)
    }
    fn cell(&mut self) -> String {
        let (c, r) = (self.col(), self.int(2, 60));
        format!("{c}{r}")
    }
    /// Two different cells in the same row (like B7 and D7).
    fn cells2(&mut self) -> (String, String) {
        let (a, b) = self.cols2();
        let r = self.int(2, 60);
        (format!("{a}{r}"), format!("{b}{r}"))
    }
    /// The rows of a block of data, e.g. 2 to 41.
    fn rows(&mut self) -> (u32, u32) {
        let first = self.int(2, 5);
        (first, first + self.int(8, 120))
    }
    fn range(&mut self) -> String {
        let c = self.col();
        let r = self.rows();
        range(c, r)
    }
    /// A number with two decimals below 2, like 1.08 or 0.15.
    fn factor(&mut self) -> String {
        let hundredths = self.pick(&[5, 8, 12, 15, 20, 25, 85, 90, 108, 115, 120, 125]);
        format!("{}.{:02}", hundredths / 100, hundredths % 100)
    }
}

fn range(col: char, (a, b): (u32, u32)) -> String {
    format!("{col}{a}:{col}{b}")
}

fn abs_range(col: char, (a, b): (u32, u32)) -> String {
    format!("${col}${a}:${col}${b}")
}

fn basic(g: &mut Gen) -> String {
    match g.rng.below(14) {
        0 => format!("=SUM({})", g.range()),
        1 => format!("=AVERAGE({})", g.range()),
        2 => {
            let f = g.pick(&["MAX", "MIN"]);
            format!("={f}({})", g.range())
        }
        3 => {
            let f = g.pick(&["COUNT", "COUNTA"]);
            format!("={f}({})", g.range())
        }
        4 => {
            let (a, b) = g.cells2();
            let op = g.pick(&['+', '-', '*', '/']);
            format!("={a}{op}{b}")
        }
        5 => format!("={}*{}", g.cell(), g.factor()),
        6 => {
            let (a, b) = g.cells2();
            format!("=ROUND({a}*{b},2)")
        }
        7 => format!("=SUM({},{},{})", g.cell(), g.cell(), g.cell()),
        8 => {
            let (a, b) = g.cells2();
            format!("=({a}+{b})/2")
        }
        9 => format!("=TODAY()-{}", g.cell()),
        10 => {
            let f = g.pick(&["UPPER", "LOWER", "PROPER", "LEN", "TRIM"]);
            format!("={f}({})", g.cell())
        }
        11 => {
            let r = g.range();
            format!("=SUM({r})/COUNT({r})")
        }
        12 => format!("={}*(1+{}%)", g.cell(), g.int(2, 25)),
        _ => {
            let r = g.range();
            format!("=MAX({r})-MIN({r})")
        }
    }
}

fn intermediate(g: &mut Gen) -> String {
    match g.rng.below(16) {
        0 => {
            let n = g.int(5, 18) * 5;
            format!("=IF({}>={n},\"Pass\",\"Fail\")", g.cell())
        }
        1 => {
            let (a, b) = g.cells2();
            let w = g.pick(&WORDS);
            format!("=IF({a}=\"{w}\",{b}*{},0)", g.factor())
        }
        2 => format!("=COUNTIF({},\"{}\")", g.range(), g.pick(&WORDS)),
        3 => format!("=COUNTIF({},\">{}\")", g.range(), g.int(1, 40) * 25),
        4 => {
            let (a, b) = g.cols2();
            let r = g.rows();
            let w = g.pick(&WORDS);
            format!("=SUMIF({},\"{w}\",{})", range(a, r), range(b, r))
        }
        5 => format!("=AVERAGEIF({},\">0\")", g.range()),
        6 => {
            let (c, sheet, last, k) = (g.cell(), g.pick(&SHEETS), g.int(20, 500), g.int(2, 4));
            format!("=VLOOKUP({c},{sheet}!$A$2:$D${last},{k},FALSE)")
        }
        7 => {
            let (a, b) = g.cells2();
            format!("=IFERROR({a}/{b},0)")
        }
        8 => format!("=ROUND(AVERAGE({}),{})", g.range(), g.int(0, 2)),
        9 => format!("=TEXT({},\"{}\")", g.cell(), g.pick(&TEXT_FORMATS)),
        10 => {
            let c = g.cell();
            match g.rng.below(3) {
                0 => format!("=LEFT({c},{})", g.int(1, 6)),
                1 => format!("=RIGHT({c},{})", g.int(1, 6)),
                _ => format!("=MID({c},{},{})", g.int(2, 6), g.int(2, 8)),
            }
        }
        11 => {
            let (a, b) = g.cells2();
            if g.rng.chance(0.5) {
                format!("={a}&\" \"&{b}")
            } else {
                format!("=CONCAT({a},\", \",{b})")
            }
        }
        12 => {
            let c = g.col();
            let r = g.rows();
            format!("={c}{}/SUM({})", r.0, abs_range(c, r))
        }
        13 => format!("=DATEDIF({},TODAY(),\"y\")", g.cell()),
        14 => {
            let rate = g.pick(&["3.5", "4.25", "5", "6.1", "7.4"]);
            let months = g.pick(&[60, 120, 180, 240, 360]);
            let amount = g.int(5, 60) * 5000;
            format!("=PMT({rate}%/12,{months},-{amount})")
        }
        _ => {
            if g.rng.chance(0.5) {
                format!("=COUNTBLANK({})", g.range())
            } else {
                let (a, b) = g.cols2();
                let r = g.rows();
                format!("=SUMPRODUCT({},{})", range(a, r), range(b, r))
            }
        }
    }
}

fn advanced(g: &mut Gen) -> String {
    match g.rng.below(18) {
        0 => {
            let (a, b) = g.cells2();
            let n = g.int(4, 18) * 5;
            format!("=IF(AND({a}>={n},{b}<>\"No\"),\"Approved\",\"Review\")")
        }
        1 => {
            let c = g.cell();
            let low = g.int(2, 8) * 10;
            let high = low + g.int(2, 6) * 10;
            format!("=IF({c}>{high},\"High\",IF({c}>{low},\"Medium\",\"Low\"))")
        }
        2 => {
            let (a, b) = g.cols2();
            let r = g.rows();
            format!(
                "=INDEX({},MATCH({},{},0))",
                range(a, r),
                g.cell(),
                range(b, r)
            )
        }
        3 => {
            let (a, b) = g.cols2();
            let r = g.rows();
            let rb = range(b, r);
            format!("=INDEX({},MATCH(MAX({rb}),{rb},0))", range(a, r))
        }
        4 => {
            let (c, sheet, col) = (g.cell(), g.pick(&SHEETS), g.pick(&['B', 'C', 'D', 'E']));
            format!("=XLOOKUP({c},{sheet}!A:A,{sheet}!{col}:{col},\"Not found\")")
        }
        5 => {
            let r = g.rows();
            let (a, b) = g.cols2();
            let mut c = g.col();
            while c == a || c == b {
                c = g.col();
            }
            let w = g.pick(&WORDS);
            let limit = format!("${}${}", g.pick(&['H', 'I', 'J']), g.int(1, 4));
            format!(
                "=SUMIFS({},{},\"{w}\",{},\">=\"&{limit})",
                range(a, r),
                range(b, r),
                range(c, r)
            )
        }
        6 => {
            let (a, b) = g.cols2();
            let r = g.rows();
            let w = g.pick(&WORDS);
            let n = g.int(1, 40) * 25;
            format!(
                "=COUNTIFS({},\"{w}\",{},\">{n}\")",
                range(a, r),
                range(b, r)
            )
        }
        7 => {
            let (c, sheet, k) = (g.cell(), g.pick(&QUOTED_SHEETS), g.int(2, 6));
            format!("=IFERROR(VLOOKUP({c},{sheet}!$A:$F,{k},FALSE),\"\")")
        }
        8 => {
            let (a, b) = g.cols2();
            let r = g.rows();
            let w = g.pick(&WORDS);
            format!("=SUMPRODUCT(({}=\"{w}\")*{})", range(a, r), range(b, r))
        }
        9 => format!(
            "=LET(total,SUM({}),tax,total*{}%,total+tax)",
            g.range(),
            g.int(5, 25)
        ),
        10 => {
            let (first, last) = g.rows();
            let col = g.pick(&['B', 'C', 'D']);
            let w = g.pick(&WORDS);
            format!("=FILTER(A{first}:F{last},{col}{first}:{col}{last}=\"{w}\",\"None\")")
        }
        11 => format!("=TEXTJOIN(\", \",TRUE,UNIQUE({}))", g.range()),
        12 => format!("=SORT(UNIQUE({}))", g.range()),
        13 => {
            let (table, amount, category, values) = g.pick(&TABLES);
            let w = g.pick(values);
            format!("=SUMIFS({table}[{amount}],{table}[{category}],\"{w}\")")
        }
        14 => {
            let (a, b) = g.cells2();
            format!("=ROUND(({a}-{b})/{b}*100,1)&\"%\"")
        }
        15 => {
            let (a, b) = g.cells2();
            format!("=IF(OR({a}=\"\",{b}=\"\"),\"Missing\",{a}*{b})")
        }
        16 => {
            let c = g.cell();
            format!("=NETWORKDAYS({c},EOMONTH({c},{}))", g.int(0, 3))
        }
        _ => {
            let r = g.rows();
            let (a, b) = g.cols2();
            let mut c = g.col();
            while c == a || c == b {
                c = g.col();
            }
            let w = g.pick(&WORDS);
            format!(
                "=AVERAGEIFS({},{},\"{w}\",{},\"<>\")",
                range(a, r),
                range(b, r),
                range(c, r)
            )
        }
    }
}

/// Function names in a formula, in order of first use (`SUM`, `VLOOKUP`, ...).
pub fn functions(formula: &str) -> Vec<String> {
    let chars: Vec<char> = formula.chars().collect();
    let mut out: Vec<String> = Vec::new();
    let mut in_quotes = false;
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            in_quotes = !in_quotes;
        }
        if !in_quotes && c.is_ascii_uppercase() && (i == 0 || !chars[i - 1].is_ascii_alphanumeric())
        {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_uppercase() || chars[i].is_ascii_digit()) {
                i += 1;
            }
            if chars.get(i) == Some(&'(') {
                let name: String = chars[start..i].iter().collect();
                if !out.contains(&name) {
                    out.push(name);
                }
            }
            continue;
        }
        i += 1;
    }
    out
}

/// `n` formulas at this level, one per line.
pub fn formula_drill(level: ExcelLevel, rng: &mut Rng, n: usize) -> Drill {
    let mut g = Gen { rng };
    let mut formulas: Vec<String> = Vec::with_capacity(n);
    let mut guard = 0;
    while formulas.len() < n && guard < n * 20 {
        guard += 1;
        let f = match level {
            ExcelLevel::Basic => basic(&mut g),
            ExcelLevel::Intermediate => intermediate(&mut g),
            ExcelLevel::Advanced => advanced(&mut g),
        };
        let shape = |f: &str| f.split('(').next().unwrap_or("").to_string();
        if formulas.contains(&f) || formulas.last().is_some_and(|l| shape(l) == shape(&f)) {
            continue;
        }
        formulas.push(f);
    }
    let mut used: Vec<String> = Vec::new();
    for f in &formulas {
        for name in functions(f) {
            if !used.contains(&name) {
                used.push(name);
            }
        }
    }
    let focus = if used.is_empty() {
        "Cell references and arithmetic".to_string()
    } else {
        format!("Functions: {}", used.join(", "))
    };
    Drill {
        title: format!("Excel formulas · {}", level.label()),
        text: formulas.join("\n"),
        focus,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Brackets balance and quotes pair up; spaces only appear inside quotes.
    fn well_formed(f: &str) -> bool {
        let (mut depth, mut dq, mut sq) = (0i32, false, false);
        for c in f.chars() {
            match c {
                '"' if !sq => dq = !dq,
                '\'' if !dq => sq = !sq,
                '(' if !dq && !sq => depth += 1,
                ')' if !dq && !sq => {
                    depth -= 1;
                    if depth < 0 {
                        return false;
                    }
                }
                ' ' if !dq && !sq => return false,
                _ => {}
            }
        }
        depth == 0 && !dq && !sq
    }

    #[test]
    fn every_level_writes_well_formed_formulas() {
        for level in ExcelLevel::ALL {
            for seed in 0..200 {
                let mut rng = Rng::new(seed);
                let d = formula_drill(level, &mut rng, level.formulas());
                let lines: Vec<&str> = d.text.split('\n').collect();
                assert_eq!(lines.len(), level.formulas(), "{}", d.text);
                for f in lines {
                    assert!(f.starts_with('='), "{f}");
                    assert!(f.is_ascii(), "{f}");
                    assert!(well_formed(f), "{f}");
                    assert!(f.len() <= 90, "{f}");
                }
                assert!(d.focus.starts_with("Functions: ") || level == ExcelLevel::Basic);
            }
        }
    }

    #[test]
    fn finds_function_names_outside_quotes() {
        assert_eq!(
            functions("=IFERROR(VLOOKUP(A2,Data!$A:$F,3,FALSE),\"SUM(\")"),
            vec!["IFERROR", "VLOOKUP"]
        );
        assert_eq!(functions("=B2*C2"), Vec::<String>::new());
        assert_eq!(functions("=LOG10(A1)+SUM(B1:B4)"), vec!["LOG10", "SUM"]);
    }

    #[test]
    fn sets_differ_and_avoid_repeats() {
        let mut rng = Rng::new(5);
        let a = formula_drill(ExcelLevel::Intermediate, &mut rng, 8);
        let b = formula_drill(ExcelLevel::Intermediate, &mut rng, 8);
        assert_ne!(a.text, b.text);
        let lines: Vec<&str> = a.text.lines().collect();
        let mut unique = lines.clone();
        unique.sort();
        unique.dedup();
        assert_eq!(unique.len(), lines.len());
    }
}
