//! Templates for generated practice text. The templates themselves live in the
//! JSON files under `crates/core/templates/` (see the README there); this module
//! parses them and fills them in.
//!
//! A template is text with `{…}` placeholders, each holding a small expression:
//!
//! - whole numbers, decimals and arithmetic (`+ - * / %` and brackets):
//!   `{int(5, 18) * 5}`, `{price * qty}`, `{q / 4.0}`. Whole numbers divide
//!   without a remainder (`7 / 2` is 3); a decimal anywhere gives a decimal.
//! - text in single quotes: `{pick('BA', 'LH', 'AF')}`. `+` joins text.
//! - variables from the template's `let` list, evaluated in order, so several
//!   placeholders can share a value or derive one from another.
//! - functions: `int(lo, hi)`, `pick(a, b, …)`, `pick(list)` for a list defined in
//!   the same file, `pad(n, width)`, plus the generator's own (`cell()` for Excel,
//!   `money(cents)` for numbers, …). `pick` only evaluates the option it picks.
//!
//! `{{` and `}}` stand for literal braces.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer};

use crate::rng::Rng;

/// A value inside a template.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Int(i64),
    Num(f64),
    Text(String),
}

impl Value {
    /// The value as a whole number.
    pub fn int(&self) -> Result<i64, String> {
        match self {
            Value::Int(n) => Ok(*n),
            Value::Num(x) if x.fract() == 0.0 && x.abs() < 9e15 => Ok(*x as i64),
            other => Err(format!("expected a whole number, got {}", other.quoted())),
        }
    }

    fn num(&self) -> Result<f64, String> {
        match self {
            Value::Int(n) => Ok(*n as f64),
            Value::Num(x) => Ok(*x),
            Value::Text(_) => Err(format!("expected a number, got {}", self.quoted())),
        }
    }

    fn quoted(&self) -> String {
        match self {
            Value::Text(t) => format!("'{t}'"),
            other => other.to_string(),
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::Int(n) => write!(f, "{n}"),
            Value::Num(x) => write!(f, "{x}"),
            Value::Text(t) => f.write_str(t),
        }
    }
}

/// Named lists a template file defines (`"lists": {"months": [...]}`), for `pick(name)`.
pub type Lists = BTreeMap<String, Vec<Value>>;

/// Functions a generator adds to the built-in ones.
pub trait Env {
    /// Call `name` with evaluated arguments, or return `None` if this generator
    /// has no function by that name.
    fn call(
        &mut self,
        name: &str,
        args: &[Value],
        rng: &mut Rng,
        lists: &Lists,
    ) -> Option<Result<Value, String>>;
}

/// Only the built-in functions.
pub struct NoEnv;

impl Env for NoEnv {
    fn call(
        &mut self,
        _: &str,
        _: &[Value],
        _: &mut Rng,
        _: &Lists,
    ) -> Option<Result<Value, String>> {
        None
    }
}

/// A template as written in JSON: plain text, or `{"let": [...], "text": "..."}`.
#[derive(Clone, Debug, Deserialize)]
#[serde(untagged)]
pub enum TemplateDef {
    Text(String),
    WithVars {
        #[serde(rename = "let", default)]
        vars: Vec<String>,
        text: String,
    },
}

#[derive(Clone, Debug, PartialEq)]
enum Expr {
    Lit(Value),
    Var(String),
    Neg(Box<Expr>),
    Bin(char, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Text(String),
    Expr(Expr),
}

/// A parsed template, ready to fill in.
#[derive(Clone, Debug)]
pub struct Template {
    source: String,
    vars: Vec<(String, Expr)>,
    parts: Vec<Part>,
}

impl Template {
    pub fn parse(def: &TemplateDef) -> Result<Template, String> {
        let (vars, text): (&[String], &String) = match def {
            TemplateDef::Text(t) => (&[], t),
            TemplateDef::WithVars { vars, text } => (vars, text),
        };
        let mut parsed = Vec::with_capacity(vars.len());
        for v in vars {
            let (name, src) = v
                .split_once('=')
                .ok_or_else(|| format!("\"{v}\" should look like \"name = expression\""))?;
            let name = name.trim();
            if !is_ident(name) {
                return Err(format!("\"{name}\" is not a valid variable name"));
            }
            let e = parse_expr(src).map_err(|e| format!("in \"{v}\": {e}"))?;
            parsed.push((name.to_string(), e));
        }
        Ok(Template {
            source: text.clone(),
            vars: parsed,
            parts: parse_parts(text).map_err(|e| format!("in \"{text}\": {e}"))?,
        })
    }

    /// The template text as written.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Fill the template in.
    pub fn render(
        &self,
        rng: &mut Rng,
        lists: &Lists,
        env: &mut dyn Env,
    ) -> Result<String, String> {
        let mut cx = Ctx {
            rng,
            lists,
            env,
            vars: BTreeMap::new(),
        };
        self.fill(&mut cx)
            .map_err(|e| format!("{e} (in \"{}\")", self.source))
    }

    fn fill(&self, cx: &mut Ctx) -> Result<String, String> {
        for (name, e) in &self.vars {
            let v = cx.eval(e)?;
            cx.vars.insert(name.clone(), v);
        }
        let mut out = String::new();
        for p in &self.parts {
            match p {
                Part::Text(t) => out.push_str(t),
                Part::Expr(e) => out.push_str(&cx.eval(e)?.to_string()),
            }
        }
        Ok(out)
    }
}

/// Parse a file's templates; errors say which one (`"advanced template 3: ..."`).
pub fn parse_all(defs: &[TemplateDef], what: &str) -> Result<Vec<Template>, String> {
    defs.iter()
        .enumerate()
        .map(|(i, d)| Template::parse(d).map_err(|e| format!("{what} template {}: {e}", i + 1)))
        .collect()
}

/// A file's lists, which may hold text and numbers.
pub fn lists_from(raw: BTreeMap<String, Vec<serde_json::Value>>) -> Result<Lists, String> {
    raw.into_iter()
        .map(|(name, items)| {
            let values = items
                .into_iter()
                .map(|v| match v {
                    serde_json::Value::String(s) => Ok(Value::Text(s)),
                    serde_json::Value::Number(n) => n
                        .as_i64()
                        .map(Value::Int)
                        .or_else(|| n.as_f64().map(Value::Num))
                        .ok_or_else(|| format!("list \"{name}\": bad number {n}")),
                    other => Err(format!(
                        "list \"{name}\" may only hold text and numbers, not {other}"
                    )),
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok((name, values))
        })
        .collect()
}

/// Parse a JSON file from `crates/core/templates/`, built into the app. A broken
/// file is a build mistake (the tests catch it), so this panics with its name.
pub fn read_json<T: DeserializeOwned>(name: &str, json: &str) -> T {
    serde_json::from_str(json)
        .unwrap_or_else(|e| panic!("crates/core/templates/{name} is not valid: {e}"))
}

/// Deserialize a list of lines (`["line 1", "", "line 3"]`) as one text.
pub fn joined_lines<'de, D: Deserializer<'de>>(d: D) -> Result<String, D::Error> {
    Vec::<String>::deserialize(d).map(|lines| lines.join("\n"))
}

fn is_ident(s: &str) -> bool {
    let mut cs = s.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

// ---------------------------------------------------------------- parsing

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Int(i64),
    Num(f64),
    Str(String),
    Ident(String),
    Op(char),
}

fn describe(t: &Tok) -> String {
    match t {
        Tok::Int(n) => n.to_string(),
        Tok::Num(x) => x.to_string(),
        Tok::Str(s) => format!("'{s}'"),
        Tok::Ident(s) => s.clone(),
        Tok::Op(c) => format!("\"{c}\""),
    }
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let cs: Vec<char> = src.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < cs.len() && cs[i].is_ascii_digit() {
                i += 1;
            }
            let decimal =
                cs.get(i) == Some(&'.') && cs.get(i + 1).is_some_and(char::is_ascii_digit);
            if decimal {
                i += 1;
                while i < cs.len() && cs[i].is_ascii_digit() {
                    i += 1;
                }
            }
            let t: String = cs[start..i].iter().collect();
            out.push(if decimal {
                Tok::Num(t.parse().map_err(|_| format!("bad number {t}"))?)
            } else {
                Tok::Int(t.parse().map_err(|_| format!("number too large: {t}"))?)
            });
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < cs.len() && (cs[i].is_ascii_alphanumeric() || cs[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(cs[start..i].iter().collect()));
        } else if c == '\'' {
            i += 1;
            let mut t = String::new();
            loop {
                match cs.get(i) {
                    None => return Err("text in quotes has no closing '".into()),
                    Some('\'') => {
                        i += 1;
                        break;
                    }
                    Some('\\') => {
                        let Some(&n) = cs.get(i + 1) else {
                            return Err("text in quotes has no closing '".into());
                        };
                        t.push(n);
                        i += 2;
                    }
                    Some(&ch) => {
                        t.push(ch);
                        i += 1;
                    }
                }
            }
            out.push(Tok::Str(t));
        } else if "+-*/%(),".contains(c) {
            out.push(Tok::Op(c));
            i += 1;
        } else {
            return Err(format!("unexpected \"{c}\""));
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek_op(&self) -> Option<char> {
        match self.toks.get(self.pos) {
            Some(Tok::Op(c)) => Some(*c),
            _ => None,
        }
    }

    fn eat(&mut self, op: char) -> bool {
        if self.peek_op() == Some(op) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut left = self.term()?;
        while let Some(op @ ('+' | '-')) = self.peek_op() {
            self.pos += 1;
            left = Expr::Bin(op, Box::new(left), Box::new(self.term()?));
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut left = self.unary()?;
        while let Some(op @ ('*' | '/' | '%')) = self.peek_op() {
            self.pos += 1;
            left = Expr::Bin(op, Box::new(left), Box::new(self.unary()?));
        }
        Ok(left)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat('-') {
            Ok(Expr::Neg(Box::new(self.unary()?)))
        } else {
            self.primary()
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let tok = self.toks.get(self.pos).cloned();
        self.pos += 1;
        match tok {
            Some(Tok::Int(n)) => Ok(Expr::Lit(Value::Int(n))),
            Some(Tok::Num(x)) => Ok(Expr::Lit(Value::Num(x))),
            Some(Tok::Str(s)) => Ok(Expr::Lit(Value::Text(s))),
            Some(Tok::Ident(name)) => {
                if !self.eat('(') {
                    return Ok(Expr::Var(name));
                }
                let mut args = Vec::new();
                if !self.eat(')') {
                    loop {
                        args.push(self.expr()?);
                        if self.eat(')') {
                            break;
                        }
                        if !self.eat(',') {
                            return Err(format!("expected \",\" or \")\" in {name}(...)"));
                        }
                    }
                }
                Ok(Expr::Call(name, args))
            }
            Some(Tok::Op('(')) => {
                let e = self.expr()?;
                if !self.eat(')') {
                    return Err("a \"(\" has no closing \")\"".into());
                }
                Ok(e)
            }
            Some(t) => Err(format!("unexpected {}", describe(&t))),
            None => Err("the expression ends too soon".into()),
        }
    }
}

fn parse_expr(src: &str) -> Result<Expr, String> {
    let toks = tokenize(src)?;
    if toks.is_empty() {
        return Err("empty expression".into());
    }
    let mut p = Parser { toks, pos: 0 };
    let e = p.expr()?;
    match p.toks.get(p.pos) {
        Some(t) => Err(format!("unexpected {} after the expression", describe(t))),
        None => Ok(e),
    }
}

fn parse_parts(text: &str) -> Result<Vec<Part>, String> {
    let cs: Vec<char> = text.chars().collect();
    let mut parts = Vec::new();
    let mut lit = String::new();
    let mut i = 0;
    while i < cs.len() {
        match cs[i] {
            '{' if cs.get(i + 1) == Some(&'{') => {
                lit.push('{');
                i += 2;
            }
            '}' if cs.get(i + 1) == Some(&'}') => {
                lit.push('}');
                i += 2;
            }
            '{' => {
                // The placeholder ends at the first } outside quotes.
                let mut j = i + 1;
                let mut quoted = false;
                while j < cs.len() && (quoted || cs[j] != '}') {
                    if quoted && cs[j] == '\\' {
                        j += 1;
                    } else if cs[j] == '\'' {
                        quoted = !quoted;
                    }
                    j += 1;
                }
                if j >= cs.len() {
                    return Err("a \"{\" has no closing \"}\"".into());
                }
                let src: String = cs[i + 1..j].iter().collect();
                if !lit.is_empty() {
                    parts.push(Part::Text(std::mem::take(&mut lit)));
                }
                parts.push(Part::Expr(
                    parse_expr(&src).map_err(|e| format!("{{{src}}}: {e}"))?,
                ));
                i = j + 1;
            }
            '}' => return Err("a \"}\" has no opening \"{\" (write }} for a brace)".into()),
            c => {
                lit.push(c);
                i += 1;
            }
        }
    }
    if !lit.is_empty() {
        parts.push(Part::Text(lit));
    }
    Ok(parts)
}

// ---------------------------------------------------------------- evaluation

struct Ctx<'a> {
    rng: &'a mut Rng,
    lists: &'a Lists,
    env: &'a mut dyn Env,
    vars: BTreeMap<String, Value>,
}

impl Ctx<'_> {
    fn eval(&mut self, e: &Expr) -> Result<Value, String> {
        match e {
            Expr::Lit(v) => Ok(v.clone()),
            Expr::Var(name) => self.vars.get(name).cloned().ok_or_else(|| {
                if self.lists.contains_key(name) {
                    format!("\"{name}\" is a list: write pick({name})")
                } else {
                    format!("unknown name \"{name}\"")
                }
            }),
            Expr::Neg(x) => match self.eval(x)? {
                Value::Int(n) => Ok(Value::Int(-n)),
                Value::Num(f) => Ok(Value::Num(-f)),
                t => Err(format!("can't put a minus before {}", t.quoted())),
            },
            Expr::Bin(op, a, b) => {
                let a = self.eval(a)?;
                let b = self.eval(b)?;
                arith(*op, a, b)
            }
            Expr::Call(name, args) => self.call(name, args),
        }
    }

    fn call(&mut self, name: &str, args: &[Expr]) -> Result<Value, String> {
        if name == "pick" {
            if let [Expr::Var(list)] = args {
                if !self.vars.contains_key(list) {
                    let items = self
                        .lists
                        .get(list)
                        .ok_or_else(|| format!("no list called \"{list}\""))?;
                    if items.is_empty() {
                        return Err(format!("the list \"{list}\" is empty"));
                    }
                    return Ok(items[self.rng.below(items.len())].clone());
                }
            }
            if args.is_empty() {
                return Err("pick() needs something to pick from".into());
            }
            let i = self.rng.below(args.len());
            return self.eval(&args[i]);
        }
        let vals = args
            .iter()
            .map(|a| self.eval(a))
            .collect::<Result<Vec<_>, _>>()?;
        match name {
            "int" => {
                let [lo, hi] = arity2(name, &vals)?;
                let (lo, hi) = (lo.int()?, hi.int()?);
                if hi < lo {
                    return Err(format!(
                        "int({lo}, {hi}): the first number must be the smaller"
                    ));
                }
                let span = usize::try_from(hi - lo + 1).map_err(|_| "int() range too large")?;
                Ok(Value::Int(lo + self.rng.below(span) as i64))
            }
            "pad" => {
                let [n, width] = arity2(name, &vals)?;
                let (n, width) = (n.int()?, width.int()?);
                let width = usize::try_from(width.clamp(0, 30)).unwrap_or(0);
                Ok(Value::Text(format!("{n:0width$}")))
            }
            _ => match self.env.call(name, &vals, self.rng, self.lists) {
                Some(r) => r,
                None => Err(format!("unknown function \"{name}\"")),
            },
        }
    }
}

fn arity2<'v>(name: &str, vals: &'v [Value]) -> Result<[&'v Value; 2], String> {
    match vals {
        [a, b] => Ok([a, b]),
        _ => Err(format!("{name}() takes 2 values, got {}", vals.len())),
    }
}

fn arith(op: char, a: Value, b: Value) -> Result<Value, String> {
    match (a, b) {
        (Value::Text(x), y) if op == '+' => Ok(Value::Text(x + &y.to_string())),
        (x, Value::Text(y)) if op == '+' => Ok(Value::Text(x.to_string() + &y)),
        (Value::Int(x), Value::Int(y)) => {
            if matches!(op, '/' | '%') && y == 0 {
                return Err("division by zero".into());
            }
            let r = match op {
                '+' => x.checked_add(y),
                '-' => x.checked_sub(y),
                '*' => x.checked_mul(y),
                '/' => x.checked_div(y),
                _ => x.checked_rem(y),
            };
            r.map(Value::Int)
                .ok_or_else(|| "number too large".to_string())
        }
        (x, y) => {
            let (x, y) = (x.num()?, y.num()?);
            let r = match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '/' => x / y,
                _ => x % y,
            };
            if r.is_finite() {
                Ok(Value::Num(r))
            } else {
                Err("the result is not a number (division by zero?)".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render(text: &str, vars: &[&str], lists: &Lists, seed: u64) -> Result<String, String> {
        let def = TemplateDef::WithVars {
            vars: vars.iter().map(|v| v.to_string()).collect(),
            text: text.to_string(),
        };
        Template::parse(&def)?.render(&mut Rng::new(seed), lists, &mut NoEnv)
    }

    fn plain(text: &str) -> String {
        render(text, &[], &Lists::new(), 1).unwrap()
    }

    #[test]
    fn arithmetic_follows_the_usual_rules() {
        assert_eq!(plain("{1 + 2 * 3}"), "7");
        assert_eq!(plain("{(1 + 2) * 3}"), "9");
        assert_eq!(plain("{7 / 2} {7 % 2} {-3 + 1}"), "3 1 -2");
        assert_eq!(plain("{26 / 4.0} {24 / 4.0}"), "6.5 6");
        assert_eq!(plain("{'ab' + 'cd' + 1}"), "abcd1");
        assert_eq!(plain("{pad(7, 2)}:{pad(5, 2)} {pad(123, 2)}"), "07:05 123");
    }

    #[test]
    fn braces_text_and_variables() {
        assert_eq!(plain("{{x}} costs ${'}' + 'x'}"), "{x} costs $}x");
        let out = render(
            "{low} < {high}",
            &["low = int(2, 8) * 10", "high = low + int(2, 6) * 10"],
            &Lists::new(),
            3,
        )
        .unwrap();
        let (low, high) = out.split_once(" < ").unwrap();
        let (low, high): (i64, i64) = (low.parse().unwrap(), high.parse().unwrap());
        assert!(
            low % 10 == 0 && (20..=80).contains(&low) && high - low >= 20,
            "{out}"
        );
    }

    #[test]
    fn int_and_pick_stay_in_range() {
        let mut lists = Lists::new();
        lists.insert(
            "codes".into(),
            vec![Value::Int(202), Value::Text("x".into())],
        );
        for seed in 0..200 {
            let out = render(
                "{int(-5, 5)} {pick('a', 'b')} {pick(codes)}",
                &[],
                &lists,
                seed,
            )
            .unwrap();
            let parts: Vec<&str> = out.split(' ').collect();
            let n: i64 = parts[0].parse().unwrap();
            assert!((-5..=5).contains(&n));
            assert!(parts[1] == "a" || parts[1] == "b");
            assert!(parts[2] == "202" || parts[2] == "x");
        }
    }

    /// Counts calls, to check that `pick` only evaluates what it picks.
    struct Counter(u32);
    impl Env for Counter {
        fn call(
            &mut self,
            name: &str,
            _: &[Value],
            _: &mut Rng,
            _: &Lists,
        ) -> Option<Result<Value, String>> {
            (name == "tick").then(|| {
                self.0 += 1;
                Ok(Value::Int(self.0 as i64))
            })
        }
    }

    #[test]
    fn pick_evaluates_only_its_choice_and_env_adds_functions() {
        let t =
            Template::parse(&TemplateDef::Text("{pick(tick(), tick(), tick())}".into())).unwrap();
        let mut env = Counter(0);
        assert_eq!(
            t.render(&mut Rng::new(1), &Lists::new(), &mut env).unwrap(),
            "1"
        );
        assert_eq!(env.0, 1);
    }

    #[test]
    fn mistakes_are_reported_clearly() {
        let lists = Lists::new();
        let err = |text: &str, vars: &[&str]| render(text, vars, &lists, 1).unwrap_err();
        assert!(err("{nope()}", &[]).contains("unknown function \"nope\""));
        assert!(err("{x}", &[]).contains("unknown name \"x\""));
        assert!(err("{int(5, 1)}", &[]).contains("smaller"));
        assert!(err("{1 / 0}", &[]).contains("division by zero"));
        assert!(err("{'a' * 2}", &[]).contains("expected a number"));
        assert!(err("{pick(missing)}", &[]).contains("no list called"));
        assert!(err("{1 +}", &[]).contains("ends too soon"));
        assert!(err("{1 2}", &[]).contains("after the expression"));
        assert!(err("{'open}", &[]).contains("closing"));
        assert!(err("open {1", &[]).contains("no closing"));
        assert!(err("a } b", &[]).contains("no opening"));
        assert!(err("x", &["2x = 1"]).contains("not a valid variable name"));
        assert!(err("x", &["no equals sign"]).contains("name = expression"));
        // Errors name the template.
        assert!(err("{x} here", &[]).contains("(in \"{x} here\")"));
    }

    #[test]
    fn reads_lists_and_lines_from_json() {
        let raw: BTreeMap<String, Vec<serde_json::Value>> =
            serde_json::from_str(r#"{"a": [1, 2.5, "x"]}"#).unwrap();
        let lists = lists_from(raw).unwrap();
        assert_eq!(
            lists["a"],
            vec![Value::Int(1), Value::Num(2.5), Value::Text("x".into())]
        );
        let bad: BTreeMap<String, Vec<serde_json::Value>> =
            serde_json::from_str(r#"{"a": [true]}"#).unwrap();
        assert!(lists_from(bad).is_err());

        #[derive(Deserialize)]
        struct Doc {
            #[serde(deserialize_with = "joined_lines")]
            text: String,
        }
        let d: Doc = serde_json::from_str(r#"{"text": ["one", "", "two"]}"#).unwrap();
        assert_eq!(d.text, "one\n\ntwo");
        let defs: Vec<TemplateDef> =
            serde_json::from_str(r#"["{1}", {"let": ["a = 2"], "text": "{a}"}, {"text": "x"}]"#)
                .unwrap();
        assert_eq!(parse_all(&defs, "test").unwrap().len(), 3);
    }
}
