//! Excel formula practice: realistic spreadsheet formulas, one per line. Each ends
//! with Enter, as when you confirm a cell. Cell references, ranges, sheet names,
//! criteria and numbers are random, so every set is new. The formula templates
//! and their vocabulary live in `templates/excel.json`.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use serde::{Deserialize, Serialize};

use crate::drills::Drill;
use crate::rng::Rng;
use crate::template::{self, Env, Lists, Template, TemplateDef, Value};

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

/// The formulas and their vocabulary, from `templates/excel.json`.
struct Formulas {
    lists: Lists,
    tables: Vec<Table>,
    basic: Vec<Template>,
    intermediate: Vec<Template>,
    advanced: Vec<Template>,
}

/// An Excel table, for structured references like `Sales[Amount]`.
#[derive(Deserialize)]
struct Table {
    name: String,
    /// A column of numbers.
    amount: String,
    /// A column of categories, and some of its values.
    category: String,
    values: Vec<String>,
}

#[derive(Deserialize)]
struct ExcelFile {
    #[serde(default)]
    lists: BTreeMap<String, Vec<serde_json::Value>>,
    #[serde(default)]
    tables: Vec<Table>,
    basic: Vec<TemplateDef>,
    intermediate: Vec<TemplateDef>,
    advanced: Vec<TemplateDef>,
}

fn load() -> Result<Formulas, String> {
    let f: ExcelFile = template::read_json("excel.json", include_str!("../templates/excel.json"));
    Ok(Formulas {
        lists: template::lists_from(f.lists)?,
        tables: f.tables,
        basic: template::parse_all(&f.basic, "basic")?,
        intermediate: template::parse_all(&f.intermediate, "intermediate")?,
        advanced: template::parse_all(&f.advanced, "advanced")?,
    })
}

static FORMULAS: LazyLock<Formulas> =
    LazyLock::new(|| load().unwrap_or_else(|e| panic!("crates/core/templates/excel.json: {e}")));

impl Formulas {
    fn level(&self, level: ExcelLevel) -> &[Template] {
        match level {
            ExcelLevel::Basic => &self.basic,
            ExcelLevel::Intermediate => &self.intermediate,
            ExcelLevel::Advanced => &self.advanced,
        }
    }
}

/// The formula templates for a level (to list or test them).
pub fn templates(level: ExcelLevel) -> &'static [Template] {
    FORMULAS.level(level)
}

/// The sheet a formula is written on. Within one formula, every `cell()` is on
/// the same row, every `range()` covers the same rows, and each new cell, range
/// or `col()` takes a different column (A to H), as in real formulas like
/// `=SUMIF(A2:A41,"East",C2:C41)`.
struct Sheet<'a> {
    tables: &'a [Table],
    used: Vec<char>,
    row: Option<i64>,
    rows: Option<(i64, i64)>,
    table: Option<usize>,
}

impl<'a> Sheet<'a> {
    fn new(tables: &'a [Table]) -> Self {
        Sheet {
            tables,
            used: Vec::new(),
            row: None,
            rows: None,
            table: None,
        }
    }

    fn col(&mut self, rng: &mut Rng) -> char {
        let free: Vec<char> = ('A'..='H').filter(|c| !self.used.contains(c)).collect();
        let c = if free.is_empty() {
            char::from(b'A' + rng.below(8) as u8)
        } else {
            free[rng.below(free.len())]
        };
        self.used.push(c);
        c
    }

    /// The row for cells, 2 to 60.
    fn row(&mut self, rng: &mut Rng) -> i64 {
        *self.row.get_or_insert_with(|| 2 + rng.below(59) as i64)
    }

    /// The rows of a block of data, e.g. 2 to 41.
    fn rows(&mut self, rng: &mut Rng) -> (i64, i64) {
        *self.rows.get_or_insert_with(|| {
            let first = 2 + rng.below(4) as i64;
            (first, first + 8 + rng.below(113) as i64)
        })
    }

    /// `table('name' | 'amount' | 'category' | 'value')` of one table per formula.
    fn table(&mut self, args: &[Value], rng: &mut Rng) -> Result<Value, String> {
        if self.tables.is_empty() {
            return Err("table() needs \"tables\" in excel.json".into());
        }
        let tables = self.tables;
        let t = &tables[*self.table.get_or_insert_with(|| rng.below(tables.len()))];
        let field = match args {
            [Value::Text(f)] => f.as_str(),
            _ => return Err("table() takes 'name', 'amount', 'category' or 'value'".into()),
        };
        let v = match field {
            "name" => t.name.clone(),
            "amount" => t.amount.clone(),
            "category" => t.category.clone(),
            "value" if !t.values.is_empty() => t.values[rng.below(t.values.len())].clone(),
            "value" => return Err(format!("table {} has no values", t.name)),
            other => return Err(format!("table() has no field '{other}'")),
        };
        Ok(Value::Text(v))
    }
}

impl Env for Sheet<'_> {
    fn call(
        &mut self,
        name: &str,
        args: &[Value],
        rng: &mut Rng,
        _: &Lists,
    ) -> Option<Result<Value, String>> {
        let no_args = |v: Value| {
            if args.is_empty() {
                Ok(v)
            } else {
                Err(format!("{name}() takes no values"))
            }
        };
        Some(match name {
            "col" => {
                let c = self.col(rng);
                no_args(Value::Text(c.to_string()))
            }
            "cell" => {
                let (c, r) = (self.col(rng), self.row(rng));
                no_args(Value::Text(format!("{c}{r}")))
            }
            "range" => {
                let c = self.col(rng);
                let (a, b) = self.rows(rng);
                no_args(Value::Text(format!("{c}{a}:{c}{b}")))
            }
            "row" => {
                let r = self.row(rng);
                no_args(Value::Int(r))
            }
            "first" => {
                let (a, _) = self.rows(rng);
                no_args(Value::Int(a))
            }
            "last" => {
                let (_, b) = self.rows(rng);
                no_args(Value::Int(b))
            }
            "table" => self.table(args, rng),
            _ => return None,
        })
    }
}

/// One formula from a template, written on a fresh sheet.
fn render(t: &Template, rng: &mut Rng) -> Result<String, String> {
    let data = &*FORMULAS;
    t.render(rng, &data.lists, &mut Sheet::new(&data.tables))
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
    let list = templates(level);
    let mut formulas: Vec<String> = Vec::with_capacity(n);
    let mut guard = 0;
    while !list.is_empty() && formulas.len() < n && guard < n * 20 {
        guard += 1;
        // A template that can't be filled in is skipped (the tests make sure
        // every built-in one can).
        let Ok(f) = render(&list[rng.below(list.len())], rng) else {
            continue;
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
    fn every_template_fills_in_for_any_seed() {
        for level in ExcelLevel::ALL {
            assert!(templates(level).len() >= 10, "{level:?}");
            for t in templates(level) {
                for seed in 0..60 {
                    let f = render(t, &mut Rng::new(seed)).unwrap();
                    assert!(well_formed(&f) && f.is_ascii(), "{f} from {}", t.source());
                }
            }
        }
        // Cells in one formula share a row and use different columns.
        let t = Template::parse(&TemplateDef::Text(
            "{cell()} {cell()} {range()} {range()}".into(),
        ))
        .unwrap();
        for seed in 0..50 {
            let out = render(&t, &mut Rng::new(seed)).unwrap();
            let v: Vec<&str> = out.split(' ').collect();
            assert_eq!(v[0][1..], v[1][1..], "{out}");
            assert_eq!(
                v[2][1..].split(':').next(),
                v[3][1..].split(':').next(),
                "{out}"
            );
            let cols: std::collections::BTreeSet<char> =
                v.iter().map(|x| x.chars().next().unwrap()).collect();
            assert_eq!(cols.len(), 4, "{out}");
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
