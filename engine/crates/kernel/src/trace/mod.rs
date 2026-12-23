//! Calculation traces: arithmetic that records how a number was obtained.
//!
//! A [`Trace`] is the stored fact of one calculation: the result, the tree of the formula
//! ([`Node`]) with the value at every node, the operands with their [`Unit`]s and [`Source`]s,
//! the [`Reason`]s of the branches taken, the tables the formula sums ([`TraceTable`]) and the
//! nested traces. The explanation a user reads is this trace plus what the registry of
//! calculation rules knows about the rule when the trace is read — names, norms, clauses of the
//! accounting policy — so the trace itself carries only codes and values.
//!
//! A trace is built by [`Calc`], and only by it: the call that computes a number makes the node
//! with that number, so a formula cannot say one thing and the amount of the document another.
//! [`Calc::off`] runs the same code with the same numbers and records nothing — a pure rule has
//! one implementation and its plain signature calls it with the recording off:
//!
//! ```
//! use kernel::trace::{Calc, Source, Trace, Val};
//! use kernel::{Amount, Date, Decimal};
//!
//! /// ПДФО = (нараховано − пільга) × ставка, rounded to the kopeck (ПКУ п. 167.1, пп. 164.6).
//! fn pdfo_t(c: &mut Calc, income: &Val, psp: &Val, rate: &Val) -> Val {
//!     let base = c.sub_nonzero(income, psp);
//!     let tax = c.mul(&base, rate);
//!     c.money(&tax)
//! }
//!
//! /// The plain signature: the same code with the recording off.
//! fn pdfo(income: Amount, psp: Amount, rate: Decimal) -> Amount {
//!     let mut c = Calc::off();
//!     let income = c.amount("income", income, Source::Input);
//!     let psp = c.amount("psp", psp, Source::Input);
//!     let rate = c.rate("rate", rate, Source::Input);
//!     pdfo_t(&mut c, &income, &psp, &rate).amount()
//! }
//!
//! let income: Amount = "4500".parse().unwrap();
//! let psp: Amount = "1664".parse().unwrap();
//! let rate = Decimal::new(18, 2);
//!
//! // the recorded calculation: every operand says where it came from
//! let mut c = Calc::on();
//! let i = c.amount("income", income, || Source::field("taxes/0/pdfoBase"));
//! let p = c.amount("psp", psp, || Source::field("taxes/0/psp"));
//! let r = c.rate("rate", rate, || {
//!     Source::norm("pdfo_rate", Date::from_ymd_opt(2016, 1, 1).unwrap(), "ПКУ п. 167.1")
//! });
//! let tax = pdfo_t(&mut c, &i, &p, &r);
//! let trace = c.finish("payroll.pdfo", &tax).expect("the recording is on");
//!
//! // (4 500,00 − 1 664,00) × 18 % = 510,48
//! assert_eq!(tax.amount(), pdfo(income, psp, rate));
//! assert_eq!(trace.result().to_string(), "510.48");
//! assert_eq!(trace.formula_text(), "round2((income − psp) × rate)");
//! // the tree computed again from its leaves gives the same number
//! assert_eq!(trace.eval(), Ok(tax.decimal()));
//!
//! // the stored form: one trace — one sequence of bytes, and it reads back equal
//! let json = trace.to_json();
//! assert_eq!(Trace::from_json(&json).unwrap(), trace);
//! assert_eq!(Trace::from_json(&json).unwrap().to_json(), json);
//! ```
//!
//! # What holds
//!
//! * **The number and the tree are one.** The value of a node is computed by the call that
//!   makes the node, with the checked form of the plain `Decimal` arithmetic the engine uses
//!   and in the order of the calls. Rounding is a node of its own (`ROUND` with the number of
//!   decimals and the rule, [`Rounding`]); nothing is rounded silently.
//! * **[`Trace::eval`] repeats the calculation** from the leaves and gives the result digit for
//!   digit, also after the trace went through JSON: the text of a value keeps every decimal.
//!   [`Trace::verify`] checks every value written in a stored trace.
//! * **On and off agree**: the numbers and the units of [`Calc::off`] are those of
//!   [`Calc::on`]. With the recording off nothing of the trace is allocated, and the closures
//!   that build sources, reasons and tables are not called.
//! * **One trace — one text.** [`Trace::to_json`] writes the fields in a fixed order, so equal
//!   traces give equal bytes: the content hash of a stored explanation.
//!
//! # JSON
//!
//! ```json
//! {"rule": "payroll.pdfo",
//!  "result": {"unit": "MONEY", "value": "510.48"},
//!  "formula": {"op": "ROUND", "scale": 2, "value": {"unit": "MONEY", "value": "510.48"}, "args": [
//!    {"op": "MUL", "value": {"unit": "MONEY_EXACT", "value": "510.4800"}, "args": [
//!      {"op": "SUB", "value": {"unit": "MONEY", "value": "2836.00"}, "args": [
//!        {"operand": "income", "value": {"unit": "MONEY", "value": "4500.00"},
//!         "source": {"kind": "FIELD", "path": "taxes/0/pdfoBase"}},
//!        {"child": "psp", "value": {"unit": "MONEY", "value": "1664.00"}}]},
//!      {"operand": "rate", "value": {"unit": "RATE", "value": "0.18"},
//!       "source": {"kind": "NORM", "code": "pdfo_rate", "validFrom": "2016-01-01",
//!                  "legalRef": "ПКУ п. 167.1"}}]}]},
//!  "reasons": [], "tables": [],
//!  "children": [{"key": "psp", "rule": "payroll.psp", "result": {…}, "formula": {…},
//!                "reasons": [{"code": "PSP_APPLIED", "params": {…}}], "tables": [], "children": []}]}
//! ```
//!
//! An amount in a foreign currency and the rate of a currency carry the code of the currency
//! after the value — `{"unit": "MONEY", "value": "100.00", "currency": "USD"}`,
//! `{"unit": "FX_RATE", "value": "41.2500", "currency": "USD"}` ([`Calc::cur_amount`],
//! [`Calc::fx_rate`]); an amount without `currency` is in hryvnias, so the JSON of a trace in
//! hryvnias is what it was before currencies. The arithmetic carries the currency: an amount
//! times a number stays in its currency, times the rate of its currency it is hryvnias
//! ([`Calc::to_uah`]: «100,00 USD × 41,25 = 4 125,00»); [`Trace::verify`] checks the currency of
//! every operation as it checks its number.
//!
//! A node is one of four kinds, told by its first key: `op` (with `args`; `ROUND` has `scale`
//! and, unless it is the rounding of the engine, `mode`; `ALLOCATE` has `index` and `scale`),
//! `operand` (with `source`), `sumOf` (`{table, column}`) and `child` (the key of a nested
//! trace). Every node has `value`, any node may have `reason`. With the `schema` feature
//! [`schema`] gives the JSON Schema of all this.

pub(crate) mod arith;
mod calc;
mod eval;
mod json;
mod node;
#[cfg(feature = "schema")]
pub mod schema;
mod source;
mod table;
#[cfg(test)]
mod tests;
mod value;

use std::borrow::Cow;
use std::sync::Arc;

use thiserror::Error;

pub use calc::{Calc, IntoReason, IntoSource, IntoTable, Val};
pub use node::{Node, NodeKind, Op, OpCode, Rounding};
pub use source::{Basis, DocRef, Reason, Redaction, Source};
pub use table::{Cell, Column, TableRef, TraceTable};
pub use value::{Unit, Value};

use value::Num;

/// The code of the operand that stands for a value with no recorded tree: one computed with the
/// recording off and then used in a recorded calculation, or a subtree deeper than
/// [`MAX_FORMULA_DEPTH`]. A rule never declares this code, so the check of the operands against the
/// registry of rules reports such a trace.
pub const UNTRACED: &str = "untraced";

/// The deepest formula the builder records. An operation over a tree this deep takes it as a single
/// [`UNTRACED`] operand with the same number, so a calculation that chains operations in a loop
/// (use [`Calc::sum`] and tables for lists) cannot build a tree that overflows the stack or the
/// nesting limit of the JSON parser.
pub const MAX_FORMULA_DEPTH: usize = 48;

/// The deepest nesting of traces the builder records (the [`budget`] of a stored trace is 4):
/// [`Calc::child`] takes a trace that already nests this many levels as a plain operand. Together
/// with [`MAX_FORMULA_DEPTH`], this keeps the JSON of any trace the builder makes within the
/// nesting the JSON parser can read, so a stored trace always reads back.
pub const MAX_CHILD_DEPTH: usize = 12;

/// The budget of one stored trace. The builder does not enforce it; the storage and the test runner
/// do, with [`Trace::stats`] and [`Trace::truncate_tables`].
pub mod budget {
    /// Formula nodes in a trace and its nested traces.
    pub const NODES: usize = 200;
    /// Levels of nested traces.
    pub const CHILD_DEPTH: usize = 4;
    /// Tables of a trace and its nested traces.
    pub const TABLES: usize = 4;
    /// Rows a table keeps when the trace is too large to store.
    pub const TABLE_ROWS: usize = 60;
    /// The size of a trace's JSON in bytes above which it is not stored as it is.
    pub const BYTES: usize = 64 * 1024;
}

/// What can be wrong with a stored trace. The messages are for the test runner and the
/// integrity findings, in Ukrainian like the other messages of the kernel.
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum TraceError {
    #[error("Слід розрахунку: ділення на нуль у вузлі {path}")]
    DivisionByZero { path: String },
    #[error("Слід розрахунку: переповнення числа у вузлі {path}")]
    Overflow { path: String },
    #[error("Слід розрахунку: сума ваг розподілу у вузлі {path} дорівнює нулю")]
    ZeroWeights { path: String },
    #[error("Слід розрахунку: операція {op} у вузлі {path} не приймає {found} аргументів")]
    Arity {
        path: String,
        op: &'static str,
        found: usize,
    },
    #[error("Слід розрахунку: у {path} записано {stated}, а перерахунок дає {computed}")]
    Mismatch {
        path: String,
        stated: String,
        computed: String,
    },
    #[error("Слід розрахунку: вузол {path} посилається на вкладений слід «{key}», якого немає")]
    UnknownChild { path: String, key: String },
    #[error(
        "Слід розрахунку: вузол {path} посилається на стовпець «{table}.{column}», якого немає або який не підсумовується"
    )]
    UnknownColumn {
        path: String,
        table: String,
        column: String,
    },
    #[error("Слід розрахунку: вузол {path} називає причину {code}, якої немає серед причин сліду")]
    UnknownReason { path: String, code: String },
    #[error(
        "Слід розрахунку: таблиця «{table}», стовпець «{column}», {}: «{text}» не є значенням одиниці стовпця",
        .row.map_or_else(|| "підсумок".to_string(), |r| format!("рядок {r}"))
    )]
    BadCell {
        table: String,
        column: String,
        row: Option<usize>,
        text: String,
    },
    #[error("Слід розрахунку: {path} має два записи «{key}» ({what})")]
    Duplicate {
        path: String,
        what: &'static str,
        key: String,
    },
    #[error("Слід розрахунку: «{text}» не є канонічним записом значення одиниці {unit}")]
    InvalidValue { unit: &'static str, text: String },
    #[error("Некоректний JSON сліду розрахунку: {message}")]
    Json { message: String },
}

/// A nested trace of a [`Trace`] under its key.
#[derive(Debug, Clone, PartialEq)]
pub struct Child {
    pub(crate) key: Cow<'static, str>,
    pub(crate) trace: Trace,
}

impl Child {
    pub fn key(&self) -> &str {
        &self.key
    }

    pub fn trace(&self) -> &Trace {
        &self.trace
    }
}

/// The stored fact of one calculation; see the [module](self). Made by [`Calc::finish`] and
/// read back by [`Trace::from_json`].
#[derive(Debug, Clone)]
pub struct Trace {
    pub(crate) rule: Cow<'static, str>,
    pub(crate) result: Num,
    pub(crate) formula: Arc<Node>,
    pub(crate) reasons: Vec<Reason>,
    pub(crate) tables: Vec<TraceTable>,
    pub(crate) children: Vec<Child>,
}

impl PartialEq for Trace {
    fn eq(&self, other: &Trace) -> bool {
        self.rule == other.rule
            && self.result.same(&other.result)
            && self.formula == other.formula
            && self.reasons == other.reasons
            && self.tables == other.tables
            && self.children == other.children
    }
}

/// The size of a trace with its nested traces, to compare with the [`budget`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraceStats {
    /// Nodes of all the formulas.
    pub nodes: usize,
    /// Levels of nested traces: 0 without any.
    pub child_depth: usize,
    /// Tables.
    pub tables: usize,
    /// Rows of the longest table.
    pub rows: usize,
}

impl TraceStats {
    /// Whether the trace is within the [`budget`] of nodes, nesting and tables (the size in
    /// bytes is the length of [`Trace::to_json`]).
    pub fn within_budget(&self) -> bool {
        self.nodes <= budget::NODES
            && self.child_depth <= budget::CHILD_DEPTH
            && self.tables <= budget::TABLES
    }
}

impl Trace {
    /// The code of the calculation rule (`payroll.pdfo`).
    pub fn rule(&self) -> &str {
        &self.rule
    }

    /// The number the calculation gave.
    pub fn result(&self) -> Value {
        Value::from_num(self.result)
    }

    /// The root of the formula.
    pub fn formula(&self) -> &Node {
        &self.formula
    }

    /// The formula as one line over the codes of the operands ([`Node::infix`]).
    pub fn formula_text(&self) -> String {
        self.formula.infix()
    }

    /// The reasons of the branches taken, in the order the calculation met them.
    pub fn reasons(&self) -> &[Reason] {
        &self.reasons
    }

    /// The reason with a code.
    pub fn reason(&self, code: &str) -> Option<&Reason> {
        self.reasons.iter().find(|r| r.code == code)
    }

    pub fn tables(&self) -> &[TraceTable] {
        &self.tables
    }

    /// The table with a code.
    pub fn table(&self, code: &str) -> Option<&TraceTable> {
        self.tables.iter().find(|t| t.code == code)
    }

    /// The nested traces, in the order the calculation added them.
    pub fn children(&self) -> &[Child] {
        &self.children
    }

    /// The nested trace under a key.
    pub fn child(&self, key: &str) -> Option<&Trace> {
        self.children
            .iter()
            .find(|c| c.key == key)
            .map(|c| &c.trace)
    }

    /// The operand nodes of the formula of this trace (not of nested traces), left to right.
    pub fn operands(&self) -> Vec<&Node> {
        let mut out = Vec::new();
        self.formula.walk(&mut |node| {
            if matches!(node.kind, NodeKind::Operand { .. }) {
                out.push(node);
            }
        });
        out
    }

    /// Levels of nested traces below this one: 0 without any.
    pub(crate) fn child_depth(&self) -> usize {
        self.children
            .iter()
            .map(|c| c.trace.child_depth() + 1)
            .max()
            // saturate: a trace without children has the depth 0
            .unwrap_or(0)
    }

    /// The size of the trace including its nested traces.
    pub fn stats(&self) -> TraceStats {
        let mut stats = TraceStats {
            nodes: self.formula.count(),
            child_depth: 0,
            tables: self.tables.len(),
            // saturate: a trace without tables has no rows
            rows: self.tables.iter().map(|t| t.rows.len()).max().unwrap_or(0),
        };
        for child in &self.children {
            let nested = child.trace.stats();
            stats.nodes += nested.nodes;
            stats.child_depth = stats.child_depth.max(nested.child_depth + 1);
            stats.tables += nested.tables;
            stats.rows = stats.rows.max(nested.rows);
        }
        stats
    }

    /// Cuts every table of the trace and of its nested traces to `max_rows` rows
    /// ([`TraceTable::truncate`]); `true` if a table became shorter. A column that a formula sums
    /// keeps its total, so the trace still verifies.
    pub fn truncate_tables(&mut self, max_rows: usize) -> bool {
        let mut cut = false;
        for table in &mut self.tables {
            cut |= table.truncate(max_rows);
        }
        for child in &mut self.children {
            cut |= child.trace.truncate_tables(max_rows);
        }
        cut
    }
}
