//! Arithmetic controls of a form package (`checks`).
//!
//! A control is an expression over field tags, written the way the filling rules state it:
//!
//! ```text
//! R90GB = R11GB + R12GB + R13GB + R71GB
//! R180GB = max(0, R90GB - R170GB)
//! J0200526.R021G6 = R101GA + R102GA + R103GA        (a field of an annex: CODE.TAG)
//! R04G11 = sum(RXXXXG010) + sum(RXXXXG11_10)        (sum of a table column)
//! R0102G3 = sumexcept(J0510111.T1RXXXXG17, T1RXXXXG9, 2, 3)   (rows whose key column is not 2, 3)
//! R0103G3 = sumsigned(J0510111.T1RXXXXG20, T1RXXXXG25)       (a row marked 1 counts with minus)
//! abs(R03G7 - round(R01G7 * 0.2, 2)) <= 0.01
//! ```
//!
//! Operators: `+ - * /`, parentheses, unary minus; comparisons `= == != <> < <= > >=`; functions
//! `sum(tag)`, `sumexcept(tag, key, v…)` (the column `tag` over the rows of the same table whose
//! column `key` is none of the numbers `v…`; an empty key is kept), `sumsigned(tag, mark)` and
//! `sumsigned(tag, mark, key, v…)` (the column total in which rows whose column `mark` is 1 are
//! subtracted: the «Ознака (0,1)» of a corrective return, where «1» excludes a row filed earlier
//! and «0» enters one; with `key, v…` the rows of those keys are left out as in `sumexcept`),
//! `abs(x)`, `max(a, b, …)`, `min(a, b, …)`, `round(x)` (to an integer, half away from zero) and
//! `round(x, n)`. An empty field counts as 0. Arithmetic is exact (decimal), never floating point.

use std::collections::BTreeMap;

use rust_decimal::{Decimal, RoundingStrategy};
use serde::Serialize;

use crate::document::{FormData, Severity};

#[derive(Debug, Clone, PartialEq, Eq)]
enum Tok {
    Num(Decimal),
    Ident(String),
    Op(&'static str),
    LParen,
    RParen,
    Comma,
    Dot,
}

fn lex(s: &str) -> Result<Vec<Tok>, String> {
    let chars: Vec<char> = s.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                i += 1;
            }
            let lit: String = chars[start..i].iter().collect();
            out.push(Tok::Num(
                lit.parse()
                    .map_err(|_| format!("некоректне число «{lit}»"))?,
            ));
        } else if c.is_ascii_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            out.push(Tok::Ident(chars[start..i].iter().collect()));
        } else {
            let two: String = chars[i..(i + 2).min(chars.len())].iter().collect();
            let op = match two.as_str() {
                "==" => Some("="),
                "!=" | "<>" => Some("!="),
                "<=" => Some("<="),
                ">=" => Some(">="),
                _ => None,
            };
            if let Some(op) = op {
                out.push(Tok::Op(op));
                i += 2;
                continue;
            }
            out.push(match c {
                '+' => Tok::Op("+"),
                '-' => Tok::Op("-"),
                '*' => Tok::Op("*"),
                '/' => Tok::Op("/"),
                '=' => Tok::Op("="),
                '<' => Tok::Op("<"),
                '>' => Tok::Op(">"),
                '(' => Tok::LParen,
                ')' => Tok::RParen,
                ',' => Tok::Comma,
                '.' => Tok::Dot,
                other => return Err(format!("недопустимий символ «{other}»")),
            });
            i += 1;
        }
    }
    Ok(out)
}

/// The values of a key column that `sumexcept` / `sumsigned` leave out.
type Keys = Vec<Decimal>;

/// A parsed expression.
#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Num(Decimal),
    /// (form code or main, tag)
    Field(Option<String>, String),
    Sum(Option<String>, String),
    /// `sumexcept(code.tag, key, v…)`: the column total over the rows whose `key` is not one of
    /// `v`.
    SumExcept(Option<String>, String, String, Keys),
    /// `sumsigned(code.tag, mark[, key, v…])`: the column total, with rows whose `mark` is 1
    /// counted with a minus and rows whose `key` is one of `v` left out.
    SumSigned(Option<String>, String, String, Option<(String, Keys)>),
    Neg(Box<Expr>),
    Bin(&'static str, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

struct Parser {
    toks: Vec<Tok>,
    pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    /// `, COLUMN` of `sumsigned(…)`.
    fn column_after_comma(&mut self) -> Result<String, String> {
        match (self.eat(&Tok::Comma), self.peek().cloned()) {
            (true, Some(Tok::Ident(k))) => {
                self.pos += 1;
                Ok(k)
            }
            _ => Err("sumsigned(колонка, ознака[, ключ, значення…]): бракує колонки".into()),
        }
    }

    fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut left = self.term()?;
        while let Some(Tok::Op(op @ ("+" | "-"))) = self.peek().cloned() {
            self.pos += 1;
            let right = self.term()?;
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut left = self.factor()?;
        while let Some(Tok::Op(op @ ("*" | "/"))) = self.peek().cloned() {
            self.pos += 1;
            let right = self.factor()?;
            left = Expr::Bin(op, Box::new(left), Box::new(right));
        }
        Ok(left)
    }

    fn reference(&mut self, first: String) -> Result<(Option<String>, String), String> {
        if self.eat(&Tok::Dot) {
            match self.peek().cloned() {
                Some(Tok::Ident(tag)) => {
                    self.pos += 1;
                    Ok((Some(first), tag))
                }
                _ => Err(format!("після «{first}.» очікувалося поле")),
            }
        } else {
            Ok((None, first))
        }
    }

    fn factor(&mut self) -> Result<Expr, String> {
        match self.peek().cloned() {
            Some(Tok::Num(n)) => {
                self.pos += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Op("-")) => {
                self.pos += 1;
                Ok(Expr::Neg(Box::new(self.factor()?)))
            }
            Some(Tok::LParen) => {
                self.pos += 1;
                let e = self.expr()?;
                if !self.eat(&Tok::RParen) {
                    return Err("бракує «)»".into());
                }
                Ok(e)
            }
            Some(Tok::Ident(name)) => {
                self.pos += 1;
                if self.eat(&Tok::LParen) {
                    let f = name.to_ascii_lowercase();
                    if f == "sum" {
                        let Some(Tok::Ident(first)) = self.peek().cloned() else {
                            return Err("sum() приймає поле-колонку".into());
                        };
                        self.pos += 1;
                        let (code, tag) = self.reference(first)?;
                        if !self.eat(&Tok::RParen) {
                            return Err("бракує «)» після sum(…)".into());
                        }
                        return Ok(Expr::Sum(code, tag));
                    }
                    if f == "sumexcept" {
                        let Some(Tok::Ident(first)) = self.peek().cloned() else {
                            return Err("sumexcept() приймає поле-колонку".into());
                        };
                        self.pos += 1;
                        let (code, tag) = self.reference(first)?;
                        let key = match (self.eat(&Tok::Comma), self.peek().cloned()) {
                            (true, Some(Tok::Ident(k))) => {
                                self.pos += 1;
                                k
                            }
                            _ => return Err("sumexcept(…): другим має бути колонка-ключ".into()),
                        };
                        let mut values = Vec::new();
                        while self.eat(&Tok::Comma) {
                            match self.peek().cloned() {
                                Some(Tok::Num(n)) => {
                                    self.pos += 1;
                                    values.push(n);
                                }
                                _ => return Err("sumexcept(…): значення ключа — числа".into()),
                            }
                        }
                        if values.is_empty() || !self.eat(&Tok::RParen) {
                            return Err(
                                "sumexcept(колонка, ключ, значення…) — бракує значень або «)»"
                                    .into(),
                            );
                        }
                        return Ok(Expr::SumExcept(code, tag, key, values));
                    }
                    if f == "sumsigned" {
                        let Some(Tok::Ident(first)) = self.peek().cloned() else {
                            return Err("sumsigned() приймає поле-колонку".into());
                        };
                        self.pos += 1;
                        let (code, tag) = self.reference(first)?;
                        let mark = self.column_after_comma()?;
                        if self.eat(&Tok::RParen) {
                            return Ok(Expr::SumSigned(code, tag, mark, None));
                        }
                        let key = self.column_after_comma()?;
                        let mut values = Vec::new();
                        while self.eat(&Tok::Comma) {
                            match self.peek().cloned() {
                                Some(Tok::Num(n)) => {
                                    self.pos += 1;
                                    values.push(n);
                                }
                                _ => return Err("sumsigned(…): значення ключа — числа".into()),
                            }
                        }
                        if values.is_empty() || !self.eat(&Tok::RParen) {
                            return Err(
                                "sumsigned(колонка, ознака, ключ, значення…) — бракує значень або «)»"
                                    .into(),
                            );
                        }
                        return Ok(Expr::SumSigned(code, tag, mark, Some((key, values))));
                    }
                    if !matches!(f.as_str(), "abs" | "max" | "min" | "round") {
                        return Err(format!("невідома функція «{name}»"));
                    }
                    let mut args = vec![self.expr()?];
                    while self.eat(&Tok::Comma) {
                        args.push(self.expr()?);
                    }
                    if !self.eat(&Tok::RParen) {
                        return Err(format!("бракує «)» після {name}(…)"));
                    }
                    let ok = match f.as_str() {
                        "abs" => args.len() == 1,
                        "round" => (1..=2).contains(&args.len()),
                        _ => !args.is_empty(),
                    };
                    if !ok {
                        return Err(format!("неправильна кількість аргументів {name}(…)"));
                    }
                    Ok(Expr::Call(f, args))
                } else {
                    let (code, tag) = self.reference(name)?;
                    Ok(Expr::Field(code, tag))
                }
            }
            other => Err(format!("неочікуваний елемент виразу: {other:?}")),
        }
    }
}

/// A parsed control: `left <op> right`.
#[derive(Debug, Clone, PartialEq)]
struct Parsed {
    left: Expr,
    op: &'static str,
    right: Expr,
}

fn parse(src: &str) -> Result<Parsed, String> {
    let toks = lex(src)?;
    let mut p = Parser { toks, pos: 0 };
    let left = p.expr()?;
    let op = match p.peek() {
        Some(Tok::Op(op @ ("=" | "!=" | "<" | "<=" | ">" | ">="))) => *op,
        _ => return Err("контроль має містити порівняння (=, <=, …)".into()),
    };
    p.pos += 1;
    let right = p.expr()?;
    if p.pos != p.toks.len() {
        return Err("зайві символи в кінці виразу".into());
    }
    Ok(Parsed { left, op, right })
}

/// A package's forms by code, with every copy of an annex in order (a rent declaration has an annex
/// 5 for every water body code); `main` is the code for fields without a prefix.
pub struct Scope<'a> {
    pub main: &'a str,
    pub forms: BTreeMap<&'a str, Vec<&'a FormData>>,
}

impl<'a> Scope<'a> {
    pub fn new(main: &'a FormData) -> Self {
        let mut forms = BTreeMap::new();
        forms.insert(main.code.as_str(), vec![main]);
        Scope {
            main: main.code.as_str(),
            forms,
        }
    }

    pub fn with(mut self, data: &'a FormData) -> Self {
        self.forms.entry(data.code.as_str()).or_default().push(data);
        self
    }

    /// The first copy of a form: a field of one form (`J0200526.R021G7`).
    fn form(&self, code: &Option<String>) -> Option<&'a FormData> {
        self.copies(code).first().copied()
    }

    /// Every copy of a form: `sum(…)` adds the column over all of them.
    fn copies(&self, code: &Option<String>) -> &[&'a FormData] {
        self.forms
            // saturate: a control of the main form names no form code
            .get(code.as_deref().unwrap_or(self.main))
            // saturate: a form the package does not hold has no copies to check
            .map_or(&[], Vec::as_slice)
    }
}

fn evaluate(e: &Expr, scope: &Scope<'_>) -> Result<Decimal, String> {
    Ok(match e {
        Expr::Num(n) => *n,
        Expr::Field(code, tag) => scope
            .form(code)
            .map(|f| {
                if f.rows.contains_key(tag) {
                    f.column_sum(tag)
                } else {
                    f.number(tag)
                }
            })
            // saturate: a control of the main form names no form code
            .unwrap_or_default(),
        Expr::Sum(code, tag) => scope
            .copies(code)
            .iter()
            .map(|f| f.column_sum(tag) + f.number(tag))
            .sum(),
        Expr::SumExcept(code, tag, key, values) => scope
            .copies(code)
            .iter()
            .filter_map(|f| f.rows.get(tag).map(|col| (f, col)))
            .flat_map(|(f, col)| {
                let keys = f.rows.get(key);
                col.iter()
                    .filter(move |(n, _)| {
                        let k = keys
                            .and_then(|k| k.get(n))
                            .and_then(crate::values::FieldValue::as_decimal);
                        !k.is_some_and(|k| values.contains(&k))
                    })
                    .filter_map(|(_, v)| v.as_decimal())
            })
            .sum(),
        Expr::SumSigned(code, tag, mark, except) => scope
            .copies(code)
            .iter()
            .filter_map(|f| f.rows.get(tag).map(|col| (f, col)))
            .flat_map(|(f, col)| {
                let cell = move |c: &str, n: &u32| {
                    f.rows
                        .get(c)
                        .and_then(|k| k.get(n))
                        .and_then(crate::values::FieldValue::as_decimal)
                };
                col.iter()
                    .filter(move |(n, _)| {
                        except.as_ref().is_none_or(|(key, values)| {
                            !cell(key, n).is_some_and(|k| values.contains(&k))
                        })
                    })
                    .filter_map(move |(n, v)| {
                        let v = v.as_decimal()?;
                        Some(if cell(mark, n) == Some(1.into()) {
                            -v
                        } else {
                            v
                        })
                    })
            })
            .sum(),
        Expr::Neg(x) => -evaluate(x, scope)?,
        Expr::Bin(op, a, b) => {
            let (a, b) = (evaluate(a, scope)?, evaluate(b, scope)?);
            match *op {
                "+" => a + b,
                "-" => a - b,
                "*" => a * b,
                _ => {
                    if b.is_zero() {
                        return Err("ділення на нуль".into());
                    }
                    a / b
                }
            }
        }
        Expr::Call(f, args) => {
            let vals = args
                .iter()
                .map(|a| evaluate(a, scope))
                .collect::<Result<Vec<_>, _>>()?;
            match f.as_str() {
                "abs" => vals[0].abs(),
                "max" => vals.iter().copied().fold(vals[0], Decimal::max),
                "min" => vals.iter().copied().fold(vals[0], Decimal::min),
                _ => {
                    // saturate: ROUND without the second argument rounds to whole numbers (the control language of the DPS)
                    let dp = vals.get(1).map(|d| d.trunc()).unwrap_or_default();
                    // saturate: the number of decimals of ROUND is clamped to 0…12; a negative or huge argument rounds to whole numbers
                    let dp = u32::try_from(dp.mantissa()).unwrap_or(0).min(12);
                    vals[0].round_dp_with_strategy(dp, RoundingStrategy::MidpointAwayFromZero)
                }
            }
        }
    })
}

/// An arithmetic control of a form.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformCheck")]
pub struct Check {
    /// The expression (`R90GB = R11GB + R12GB`).
    pub expr: String,
    /// What the control means, for the accountant: «Рядок 9 = сума рядків 1–8 колонки Б».
    pub message: String,
    pub severity: Severity,
    /// The tag the problem is shown at (by default the first field of the left part).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(skip)]
    parsed: Result<Parsed, String>,
}

impl PartialEq for Check {
    fn eq(&self, other: &Self) -> bool {
        self.expr == other.expr && self.message == other.message && self.severity == other.severity
    }
}

/// Result of a failed control.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckFailure {
    pub field: Option<String>,
    pub form: Option<String>,
    pub message: String,
    pub severity: Severity,
}

fn first_field(e: &Expr) -> Option<(Option<String>, String)> {
    match e {
        Expr::Field(c, t)
        | Expr::Sum(c, t)
        | Expr::SumExcept(c, t, _, _)
        | Expr::SumSigned(c, t, _, _) => Some((c.clone(), t.clone())),
        Expr::Num(_) => None,
        Expr::Neg(x) => first_field(x),
        Expr::Bin(_, a, b) => first_field(a).or_else(|| first_field(b)),
        Expr::Call(_, args) => args.iter().find_map(first_field),
    }
}

fn show(d: Decimal) -> String {
    d.normalize().to_string()
}

impl Check {
    /// An error-level control.
    pub fn new(expr: &str, message: &str) -> Self {
        Check {
            expr: expr.to_string(),
            message: message.to_string(),
            severity: Severity::Error,
            field: None,
            parsed: parse(expr),
        }
    }

    /// Shows the problem at `tag`.
    pub fn at(mut self, tag: &str) -> Self {
        self.field = Some(tag.to_string());
        self
    }

    /// The syntax error of the expression, if any.
    pub fn syntax_error(&self) -> Option<&str> {
        self.parsed.as_ref().err().map(String::as_str)
    }

    /// Evaluates the control. `Ok(None)` means it holds.
    pub fn run(&self, scope: &Scope<'_>) -> Result<Option<CheckFailure>, String> {
        let p = self
            .parsed
            .as_ref()
            .map_err(|e| format!("контроль «{}»: {e}", self.expr))?;
        let l = evaluate(&p.left, scope)?;
        let r = evaluate(&p.right, scope)?;
        let ok = match p.op {
            "=" => l == r,
            "!=" => l != r,
            "<" => l < r,
            "<=" => l <= r,
            ">" => l > r,
            _ => l >= r,
        };
        if ok {
            return Ok(None);
        }
        let (form, field) = match &self.field {
            Some(f) => (None, Some(f.clone())),
            None => match first_field(&p.left) {
                Some((c, t)) => (c, Some(t)),
                None => (None, None),
            },
        };
        let detail = match p.op {
            "=" => format!("у формі {} ≠ {} за розрахунком", show(l), show(r)),
            _ => format!("ліва частина {}, права {}", show(l), show(r)),
        };
        Ok(Some(CheckFailure {
            field,
            form,
            message: format!("{} ({}: {detail})", self.message, self.expr),
            severity: self.severity,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forms::{
        Dec0, Int, J0200126, J0200126Code, J0200526, J0200526Code, J0500111, J0500111Required,
        J0510111, J1201016, J1201016Code, J1201016Required, Number,
    };
    use kernel::Amount;
    use rust_decimal_macros::dec;

    fn decl() -> FormData {
        let mut d = J0200126::new();
        d.R11GB = Some(Dec0::from(20025));
        d.R71GB = Some(Dec0::from(-48));
        d.R90GB = Some(Dec0::from(19977));
        d.R101GB = Some(Dec0::from(12000));
        d.R111GB = Some(Dec0::from(2000));
        d.R160GB = Some(Dec0::from(1500));
        d.R170GB = Some(Dec0::from(15500));
        d.R180GB = Some(Dec0::from(4477));
        d.into_data(J0200126Code::J0200126)
    }

    #[test]
    fn vat_declaration_controls() {
        // Example 3: the VAT return of October 2026.
        let d = decl();
        let s = Scope::new(&d);
        let ok = [
            "R90GB = R11GB + R12GB + R13GB + R71GB",
            "R170GB = R101GB + R102GB + R103GB + R111GB + R112GB + R113GB + R160GB",
            "R180GB = max(0, R90GB - R170GB)",
            "R190GB = max(0, R170GB - R90GB)",
            "abs(R180GB - 4477) <= 0.5",
        ];
        for e in ok {
            assert_eq!(Check::new(e, "x").run(&s).unwrap(), None, "{e}");
        }
        let f = Check::new("R90GB = R11GB", "Рядок 9")
            .run(&s)
            .unwrap()
            .unwrap();
        assert_eq!(f.field.as_deref(), Some("R90GB"));
        assert!(f.message.contains("19977 ≠ 20025"), "{}", f.message);
    }

    #[test]
    fn columns_annexes_and_rounding() {
        let mut pn = J1201016::new(J1201016Required {
            HNUM: Int::from(1u32),
            HNAMESEL: "А".into(),
            HNAMEBUY: "Б".into(),
            HKSEL: Int::code("1"),
            HKBUY: "2".into(),
        });
        pn.RXXXXG010
            .set(1, Amount::new(dec!(1200)))
            .set(2, Amount::new(dec!(500)));
        pn.RXXXXG11_10
            .set(1, Number::from(dec!(240.00)))
            .set(2, Number::from(dec!(100.00)));
        pn.R04G11 = Some(Amount::new(dec!(2040)).into());
        pn.R01G7 = Some(Amount::new(dec!(1700)).into());
        pn.R03G7 = Some(Amount::new(dec!(340)).into());
        let pn = pn.into_data(J1201016Code::J1201016);
        let s = Scope::new(&pn);
        for e in [
            "R04G11 = sum(RXXXXG010) + sum(RXXXXG11_10)",
            "abs(R03G7 - round(R01G7 * 0.2, 2)) <= 0.01",
            "round(2.5) = 3",
            "round(-2.5) = -3",
        ] {
            assert_eq!(Check::new(e, "x").run(&s).unwrap(), None, "{e}");
        }
        let main = decl();
        let mut d1 = J0200526::new();
        d1.R021G7 = Some(Dec0::from(12000));
        let d1 = d1.into_data(J0200526Code::J0200526);
        let s = Scope::new(&main).with(&d1);
        assert_eq!(
            Check::new("J0200526.R021G7 = R101GB", "Д1")
                .run(&s)
                .unwrap(),
            None
        );
        let f = Check::new("J0200526.R021G7 = R101GB + 1", "Д1")
            .run(&s)
            .unwrap()
            .unwrap();
        assert_eq!(f.form.as_deref(), Some("J0200526"));
    }

    #[test]
    fn sum_adds_the_column_of_every_copy_of_an_annex() {
        // A declaration with two annexes of the same form: `sum(…)` must add up both, not only the
        // first
        let main = decl();
        let annex = |v: i64| {
            let mut d = J0200526::new();
            d.R021G7 = Some(Dec0::from(v));
            d.into_data(J0200526Code::J0200526)
        };
        let (d1, d2) = (annex(12000), annex(3000));
        let s = Scope::new(&main).with(&d1).with(&d2);
        assert_eq!(
            Check::new("sum(J0200526.R021G7) = 15000", "x")
                .run(&s)
                .unwrap(),
            None
        );
        // A single field of the form is still read from the first copy.
        assert_eq!(
            Check::new("J0200526.R021G7 = 12000", "x").run(&s).unwrap(),
            None
        );
    }

    #[test]
    fn sum_except_skips_rows_by_key() {
        let mut d1 = J0510111::new();
        d1.T1RXXXXG17
            .set(1, Amount::new(dec!(2000)))
            .set(2, Amount::new(dec!(18000)))
            .set(3, Amount::new(dec!(500)));
        d1.T1RXXXXG9.set(1, Int::code("3")).set(3, Int::code("10"));
        let d1 = FormData::from(d1);
        let mut main = J0500111::new(J0500111Required {
            HNUM: Int::from(1u32),
        });
        main.R0102G3 = Some(Amount::new(dec!(18500)).into());
        let main = FormData::from(main);
        let s = Scope::new(&main).with(&d1);
        let ok = "R0102G3 = sumexcept(J0510111.T1RXXXXG17, T1RXXXXG9, 2, 3, 11, 12)";
        assert_eq!(Check::new(ok, "x").run(&s).unwrap(), None);
        // The row with КТН 3 counted would give 20 500.
        let f = Check::new("R0102G3 = J0510111.T1RXXXXG17", "x")
            .run(&s)
            .unwrap();
        assert!(f.is_some());
        for bad in [
            "R1 = sumexcept(T1)",
            "R1 = sumexcept(T1, K)",
            "R1 = sumexcept(T1, K, X)",
            "R1 = sumexcept(T1, 2, 3)",
        ] {
            assert!(Check::new(bad, "x").syntax_error().is_some(), "{bad}");
        }
    }

    /// «Звітний новий» J0500111 (Порядок № 4, розд. II, підрозд. 3, п. 7, п. 10 пп. 1): a Д1 row
    /// marked «1» excludes a filed one, a row marked «0» enters one; row 3 is the difference.
    #[test]
    fn sumsigned_subtracts_the_rows_marked_1() {
        let mut d1 = J0510111::new();
        d1.T1RXXXXG20
            .set(1, Amount::new(dec!(4400)))
            .set(2, Amount::new(dec!(4620)))
            .set(3, Amount::new(dec!(440)));
        d1.T1RXXXXG25
            .set(1, Int::from(1u32))
            .set(2, Int::from(0u32));
        d1.T1RXXXXG9.set(3, Int::code("3"));
        let d1 = FormData::from(d1);
        let mut main = J0500111::new(J0500111Required {
            HNUM: Int::from(1u32),
        });
        main.R0103G3 = Some(Amount::new(dec!(220)).into());
        main.R0104G3 = Some(Amount::new(dec!(660)).into());
        let main = FormData::from(main);
        let s = Scope::new(&main).with(&d1);
        let ok = "R0103G3 = sumsigned(J0510111.T1RXXXXG20, T1RXXXXG25, T1RXXXXG9, 3)";
        assert_eq!(Check::new(ok, "x").run(&s).unwrap(), None);
        // 4 620 − 4 400 + 440 = 660
        let all = "R0104G3 = sumsigned(J0510111.T1RXXXXG20, T1RXXXXG25)";
        assert_eq!(Check::new(all, "x").run(&s).unwrap(), None);
        for bad in [
            "R1 = sumsigned(T1)",
            "R1 = sumsigned(T1, M, K)",
            "R1 = sumsigned(T1, M, K, X)",
        ] {
            assert!(Check::new(bad, "x").syntax_error().is_some(), "{bad}");
        }
    }

    #[test]
    fn syntax_errors() {
        for bad in [
            "R1 +",
            "R1",
            "foo(R1) = 1",
            "R1 = (R2",
            "R1 = 1 1",
            "R1 = 2 $",
        ] {
            assert!(Check::new(bad, "x").syntax_error().is_some(), "{bad}");
        }
        let d = decl();
        assert!(Check::new("R1 = 1 / 0", "x").run(&Scope::new(&d)).is_err());
    }
}
