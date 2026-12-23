//! The query plan: the read model of the relations ([`Relation`]) and the expressions, conditions
//! and aggregates over their columns. A plan contains no SQL: the core ([`super::sql`]) renders the
//! text only from the names in this module, and every value is a parameter.

use std::fmt;

use chrono::NaiveDate;
use kernel::MomentBound;

use crate::error::{Error, Result};
use crate::platform::analytics::AnalyticTypeCode;
use crate::platform::ledger::columns::{DataClass, GlEntryRow, Logical};
use crate::typed::BookColumns;

/// A column of a relation: one of [`Relation::columns`] (or of [`Table::columns`] for an
/// attribute). [`ReadCtx::query`](crate::ctx::ReadCtx::query) rejects any other name.
pub type Col = &'static str;

/// A parameter value.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Param {
    Text(String),
    Int(i64),
    /// A date: `YYYY-MM-DD` on SQLite, a `DATE` on PostgreSQL.
    Date(NaiveDate),
}

/// A path to a key of a JSON column, given by its segments (`["header", "counterparty"]` is
/// `$.header.counterparty`). A segment is a name from the metadata (ASCII letters, digits and `_`),
/// never a piece of a path.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct JsonPath(Vec<String>);

impl JsonPath {
    pub fn new<S: Into<String>>(segments: impl IntoIterator<Item = S>) -> Self {
        JsonPath(segments.into_iter().map(Into::into).collect())
    }

    /// The path one segment deeper.
    pub fn child(&self, segment: &str) -> Self {
        let mut s = self.0.clone();
        s.push(segment.to_string());
        JsonPath(s)
    }

    pub fn segments(&self) -> &[String] {
        &self.0
    }

    /// A key consists of letters, digits, `_` and `.` (an analytic type code from a module or a
    /// user, `user.t1`, which is quoted in the path text): nothing that could close a quoted key.
    pub(super) fn check(&self) -> Result<()> {
        let ok = |s: &String| {
            !s.is_empty()
                && !s.starts_with('.')
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '.')
        };
        if self.0.is_empty() || !self.0.iter().all(ok) {
            return Err(Error::internal(format!("шлях JSON {:?}", self.0)));
        }
        Ok(())
    }
}

impl fmt::Display for JsonPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // A key with characters other than letters, digits and `_` (an analytic type code from a
        // module or a user: `user.t1`) is quoted, the way the SQLite JSON path reads it.
        f.write_str("$")?;
        for s in &self.0 {
            if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                write!(f, ".{s}")?;
            } else {
                write!(f, ".\"{s}\"")?;
            }
        }
        Ok(())
    }
}

/// The table an attribute is read from (an attribute through a dot: a row of it by its id).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Table {
    Catalog,
    Document,
}

/// Columns of a catalog item an attribute may read.
const CATALOG_COLS: [&str; 7] = [
    "id",
    "type",
    "code",
    "name",
    "parent_id",
    "is_group",
    "data",
];

/// Columns of a document an attribute may read.
const DOCUMENT_COLS: [&str; 11] = [
    "id",
    "type",
    "org_id",
    "number",
    "date",
    "seq",
    "status",
    "deletion_mark",
    "comment",
    "based_on_id",
    "body",
];

impl Table {
    /// The table's JSON column.
    pub fn json_col(self) -> Col {
        match self {
            Table::Catalog => "data",
            Table::Document => "body",
        }
    }

    /// The columns an attribute may read.
    pub fn columns(self) -> &'static [&'static str] {
        match self {
            Table::Catalog => &CATALOG_COLS,
            Table::Document => &DOCUMENT_COLS,
        }
    }
}

/// What an attribute takes from the row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Pick {
    /// A column of [`Table::columns`].
    Col(Col),
    /// A key of the JSON column. With `flag`, a missing key of an existing row is «Ні». With
    /// `presentation`, a composite value is read by its single line ([`Expr::Json`]).
    Json {
        path: JsonPath,
        flag: bool,
        presentation: bool,
    },
}

/// One step through a dot.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Step {
    pub table: Table,
    pub pick: Pick,
}

/// The side of a row an analytic value is read on ([`Expr::Analytic`]): its account, its three
/// subconto, its cost object and its set of dimensions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SideSel {
    /// The row's own side in [`Relation::Sides`] (`acc`, `s1…s3`, `co`) or in
    /// [`Relation::AnalyticTotals`] (`acc`, `co`; no subconto).
    Own,
    /// The corresponding side of a row of [`Relation::Sides`] (`corr`, `c1…c3`, `cco`).
    Corr,
    /// The debit of an entry ([`Relation::Entries`]).
    Dr,
    /// The credit of an entry.
    Cr,
    /// The function account of an expense by element of an entry (`origin_*`, class 8).
    Origin,
}

/// The columns of a side: the account, the three subconto (`None` if the relation does not keep
/// them, [`Relation::AnalyticTotals`]), the cost object and the key of the set of dimensions (not a
/// column of the model: only [`Expr::Analytic`] reads it, inside the core).
pub(super) struct SideCols {
    pub acc: Col,
    pub subs: Option<[Col; 3]>,
    pub carrier: Col,
    pub dims: Col,
}

impl SideSel {
    /// The side's columns in `relation`; `None` if `relation` has no such side.
    pub(super) fn cols(self, relation: &Relation) -> Option<SideCols> {
        let c = |acc, subs, carrier, dims| SideCols {
            acc,
            subs: Some(subs),
            carrier,
            dims,
        };
        match (self, relation) {
            (SideSel::Own, Relation::Sides { .. }) => {
                Some(c("acc", ["s1", "s2", "s3"], "co", "dims"))
            }
            (SideSel::Own, Relation::AnalyticTotals) => Some(SideCols {
                acc: "acc",
                subs: None,
                carrier: "co",
                dims: "dims",
            }),
            (SideSel::Corr, Relation::Sides { .. }) => {
                Some(c("corr", ["c1", "c2", "c3"], "cco", "cdims"))
            }
            (SideSel::Dr, Relation::Entries) => Some(c(
                "dr_account",
                ["dr_sub1", "dr_sub2", "dr_sub3"],
                "dr_carrier",
                "dr_dims",
            )),
            (SideSel::Cr, Relation::Entries) => Some(c(
                "cr_account",
                ["cr_sub1", "cr_sub2", "cr_sub3"],
                "cr_carrier",
                "cr_dims",
            )),
            (SideSel::Origin, Relation::Entries) => Some(c(
                "origin_account",
                ["origin_sub1", "origin_sub2", "origin_sub3"],
                "origin_carrier",
                "origin_dims",
            )),
            _ => None,
        }
    }
}

/// A value expression over the columns of a relation's row.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Expr {
    /// A column of the row.
    Col(Col),
    /// The value of the analytic type `code` on a side, the only expression for analytics. It is
    /// the subconto of the slot if the side's account has the kind `code` at a position; otherwise
    /// the side's cost object if its type is `code`; otherwise the value of `code` in the side's
    /// set of dimensions; otherwise, on an account whose analytics is derived (the ceiling
    /// `DerivedOnly`), the derived value of a subconto of the side (`analytics_derived` at
    /// [`QueryPlan::at`]). The core resolves the positions by its chart and the accounts by the
    /// ceiling; the key of a set never leaves it.
    Analytic {
        side: SideSel,
        code: AnalyticTypeCode,
    },
    /// `1` when the column is one of the values, else `0`.
    InFlag { col: Col, list: Vec<String> },
    /// A key of a JSON column of the row. With `flag`, a missing key is `0` («Ні»).
    Json {
        col: Col,
        path: JsonPath,
        flag: bool,
        /// Reads a composite value (an address, a person's name: `typed::composite`) by its single
        /// line, `<path>.presentation`, and an old string value of such a field as is.
        presentation: bool,
    },
    /// An attribute of the reference `of`: the row of [`Step::table`] whose id is `of`.
    Attr { of: Box<Expr>, step: Step },
}

impl Expr {
    /// Nesting of attributes (the alias of a subquery is unique by it).
    pub(super) fn attr_depth(&self) -> usize {
        match self {
            Expr::Attr { of, .. } => 1 + of.attr_depth(),
            Expr::Col(_) | Expr::Analytic { .. } | Expr::InFlag { .. } | Expr::Json { .. } => 0,
        }
    }

    /// The codes of the analytic types the expression reads.
    pub(super) fn analytic_codes<'e>(&'e self, out: &mut Vec<&'e AnalyticTypeCode>) {
        match self {
            Expr::Analytic { code, .. } => out.push(code),
            Expr::Attr { of, .. } => of.analytic_codes(out),
            Expr::Col(_) | Expr::InFlag { .. } | Expr::Json { .. } => {}
        }
    }
}

/// A comparison operator.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

/// A condition.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Cond {
    And(Vec<Cond>),
    Or(Vec<Cond>),
    /// Negation that treats an unknown (empty) condition as false: `NOT (x = 1)` keeps rows
    /// where `x` is empty, as «не дорівнює» does in 1С.
    Not(Box<Cond>),
    /// `expr op value`; `Ne` also matches an empty value.
    Cmp {
        expr: Expr,
        op: Op,
        value: Param,
    },
    /// `expr` is one of `values`; `negate` also matches an empty value. An empty list is false
    /// (true when negated).
    In {
        expr: Expr,
        values: Vec<Param>,
        negate: bool,
    },
    /// `expr` is empty / not empty.
    Null {
        expr: Expr,
        negate: bool,
    },
    /// `expr`, folded by the rule that every search uses (`usearch` in SQL,
    /// [`kernel::search::fold`]: Unicode lower case, one apostrophe), matches the pattern (`%` and
    /// `_` are wildcards, escaped with `\`, [`kernel::search::like_escape`]). The pattern is folded
    /// by the same rule; it can be any text and is always a parameter.
    Like {
        expr: Expr,
        pattern: String,
        negate: bool,
    },
    /// The row (`date`, `seq`) is inside a moment bound (`included`) or outside.
    Bound {
        bound: MomentBound,
        included: bool,
    },
    Const(bool),
}

/// An aggregate.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Agg {
    /// The sum of a column.
    Sum(Col),
    /// The sum of a column over receipts (`sign > 0`).
    SumIn(Col),
    /// The sum of a column over expenses (`sign < 0`).
    SumOut(Col),
    /// The sum of `sign × column`.
    SumSigned(Col),
    /// The number of rows.
    Count,
}

/// The relation a query reads, with the source conditions (organization, dates, register): the read
/// model of the ledger.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Relation {
    /// General ledger entries, one row per entry.
    Entries,
    /// One row per side of an entry (`side`: `dr` / `cr`; `acc`: the account of the side; `corr`:
    /// the other one; `s1…s3` / `c1…c3`: their subconto). The `branch` conditions apply to both
    /// sides (the account indexes work).
    Sides { branch: Vec<Cond> },
    /// Monthly totals of the entry sides by analytics, the fold `BY_ANALYTICS`: a row per
    /// organization, month (`period`, `YYYY-MM`), account (`acc`), cost object (`co`) and set of
    /// dimensions, for the sides that have a cost object, a set or an internal turnover of an
    /// allocation. `dr` and `cr` are the turnovers, and `adr` and `acr` are the internal turnovers
    /// among them. [`Expr::Analytic`] reads the cost object and the set of a row. The fold keeps no
    /// subconto, so the accounts that have a type the plan reads in a subconto slot, or whose
    /// analytics is derived from their subconto, are not rows of the relation (their sides are read
    /// from [`Relation::Sides`]). Only the core reads this relation (it is not a relation of
    /// `ledger.query.run` or the report builder).
    AnalyticTotals,
    /// The movements of one accumulation register.
    Movements { register: String },
    /// Documents of one type (`table: None`) or the rows of one of their tables (`line_no`,
    /// `line`). `base` holds conditions on the columns of the document (organization, dates,
    /// state), applied before the rows of a table are read.
    Docs {
        doc_type: String,
        table: Option<String>,
        base: Vec<Cond>,
    },
    /// Records of an information register; `base` holds conditions on the records.
    InfoHistory { register: String, base: Vec<Cond> },
    /// The last record of each key (`partition`: the dimensions of the key) among the records that
    /// satisfy `base` (`period <= to`), newest first.
    InfoSlice {
        register: String,
        partition: Vec<Col>,
        base: Vec<Cond>,
    },
}

/// Whether a stored column of the entries is a column of [`Relation::Entries`]. Every column of the
/// declaration ([`GlEntryRow`]) is, except the keys of the sets of dimensions (a value of a
/// dimension is read only by [`Expr::Analytic`]) and the technical links of the program. The
/// identity of the row (its id, its line) stays, because the relation is ordered by it.
const fn entry_col_published(i: usize) -> bool {
    let c = &<GlEntryRow<'static> as BookColumns>::COLUMNS[i];
    !matches!(c.logical, Logical::Hash)
        && (!matches!(c.class, DataClass::Technical) || c.rowid || same(c.name, "line_no"))
}

/// `a == b` at compile time.
const fn same(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The number of columns of [`Relation::Entries`].
const ENTRY_COL_COUNT: usize = {
    let cols = <GlEntryRow<'static> as BookColumns>::COLUMNS;
    let (mut i, mut n) = (0, 0);
    while i < cols.len() {
        if entry_col_published(i) {
            n += 1;
        }
        i += 1;
    }
    n
};

/// Columns of an entry of the general ledger ([`Relation::Entries`]): from the declaration of the
/// books, never a hand list.
pub(super) const ENTRY_COLS: [&str; ENTRY_COL_COUNT] = {
    let cols = <GlEntryRow<'static> as BookColumns>::COLUMNS;
    let mut out = [""; ENTRY_COL_COUNT];
    let (mut i, mut n) = (0, 0);
    while i < cols.len() {
        if entry_col_published(i) {
            out[n] = cols[i].name;
            n += 1;
        }
        i += 1;
    }
    out
};

/// Columns of a side of an entry ([`Relation::Sides`]).
pub(super) const SIDE_NAMES: [&str; 27] = [
    "id",
    "org_id",
    "recorder_id",
    "line_no",
    "source",
    "date",
    "seq",
    "content",
    "side",
    "acc",
    "corr",
    "s1",
    "s2",
    "s3",
    "c1",
    "c2",
    "c3",
    "cur",
    "dr",
    "cr",
    "qdr",
    "qcr",
    "cdr",
    "ccr",
    "co",
    "cco",
    "kind",
];

/// Columns of a row of the monthly totals by analytics ([`Relation::AnalyticTotals`]).
const ANALYTIC_TOTAL_COLS: [&str; 8] = ["org_id", "period", "acc", "co", "dr", "cr", "adr", "acr"];

/// Columns of a movement of an accumulation register ([`Relation::Movements`]).
const MOVEMENT_COLS: [&str; 20] = [
    "id",
    "register",
    "recorder_id",
    "line_no",
    "source",
    "org_id",
    "date",
    "seq",
    "sign",
    "d1",
    "d2",
    "d3",
    "d4",
    "d5",
    "d6",
    "r1",
    "r2",
    "r3",
    "r4",
    "attrs",
];

/// Columns of a document ([`Relation::Docs`] without a table).
pub(super) const DOC_COLS: [&str; 10] = [
    "id",
    "org_id",
    "number",
    "date",
    "seq",
    "status",
    "deletion_mark",
    "comment",
    "based_on_id",
    "body",
];

/// Columns of a row of a table of a document: the document's and the row's.
const DOC_LINE_COLS: [&str; 12] = [
    "id",
    "org_id",
    "number",
    "date",
    "seq",
    "status",
    "deletion_mark",
    "comment",
    "based_on_id",
    "body",
    "line_no",
    "line",
];

/// Columns of an information record.
pub(super) const INFO_COLS: [&str; 7] =
    ["d1", "d2", "d3", "period", "value", "recorder_id", "org_id"];

/// The dimensions of an information record (the slice key).
const INFO_DIMS: [&str; 3] = ["d1", "d2", "d3"];

impl Relation {
    /// The columns of a row of the relation.
    pub fn columns(&self) -> &'static [&'static str] {
        match self {
            Relation::Entries => &ENTRY_COLS,
            Relation::Sides { .. } => &SIDE_NAMES,
            Relation::AnalyticTotals => &ANALYTIC_TOTAL_COLS,
            Relation::Movements { .. } => &MOVEMENT_COLS,
            Relation::Docs { table: None, .. } => &DOC_COLS,
            Relation::Docs { table: Some(_), .. } => &DOC_LINE_COLS,
            Relation::InfoHistory { .. } | Relation::InfoSlice { .. } => &INFO_COLS,
        }
    }
}

/// A query: keys, aggregates, conditions; grouped by the keys or a plain list of rows.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct QueryPlan {
    pub from: Relation,
    /// The selected key expressions (grouped when `aggs` is not empty).
    pub keys: Vec<Expr>,
    pub aggs: Vec<Agg>,
    pub conds: Vec<Cond>,
    /// Lists rows in chronological order (documents: date, moment, id, row; information records:
    /// period and dimensions; entries and movements: date, moment, recorder, row).
    pub chronological: bool,
    pub limit: Option<usize>,
    /// The date at which derived analytics are read ([`Expr::Analytic`] on an account whose
    /// analytics is derived: the records of `analytics_derived` in force on it), that is, the end
    /// of a report; `None` reads the latest records.
    pub at: Option<NaiveDate>,
}

impl QueryPlan {
    pub fn new(from: Relation) -> Self {
        QueryPlan {
            from,
            keys: Vec::new(),
            aggs: Vec::new(),
            conds: Vec::new(),
            chronological: false,
            limit: None,
            at: None,
        }
    }

    /// Checks every name in the plan against the read model. A column of another relation, or a
    /// JSON path that is not made of names, is an internal error and never becomes a query.
    pub(super) fn check(&self) -> Result<()> {
        let cols = self.from.columns();
        match &self.from {
            Relation::Entries | Relation::Movements { .. } | Relation::AnalyticTotals => {}
            Relation::Sides { .. } => {}
            Relation::Docs { table, base, .. } => {
                if let Some(t) = table {
                    JsonPath::new(["tables", t.as_str()]).check()?;
                }
                check_conds(base, &DOC_COLS, None)?;
            }
            Relation::InfoHistory { base, .. } => check_conds(base, &INFO_COLS, None)?,
            Relation::InfoSlice {
                partition, base, ..
            } => {
                for c in partition {
                    check_col(c, &INFO_DIMS)?;
                }
                check_conds(base, &INFO_COLS, None)?;
            }
        }
        if let Relation::Sides { branch } = &self.from {
            check_conds(branch, cols, Some(&self.from))?;
        }
        for k in &self.keys {
            check_expr(k, cols, Some(&self.from))?;
        }
        for a in &self.aggs {
            match a {
                Agg::Sum(c) => check_col(c, cols)?,
                Agg::SumIn(c) | Agg::SumOut(c) | Agg::SumSigned(c) => {
                    check_col(c, cols)?;
                    check_col("sign", cols)?;
                }
                Agg::Count => {}
            }
        }
        check_conds(&self.conds, cols, Some(&self.from))
    }

    /// The codes of the analytic types the plan reads (in its keys, its conditions and the
    /// conditions of its relation), each once.
    pub(super) fn analytic_codes(&self) -> Vec<AnalyticTypeCode> {
        let mut out = Vec::new();
        for k in &self.keys {
            k.analytic_codes(&mut out);
        }
        let mut conds: Vec<&Cond> = self.conds.iter().collect();
        match &self.from {
            Relation::Sides { branch } => conds.extend(branch),
            Relation::Docs { base, .. }
            | Relation::InfoHistory { base, .. }
            | Relation::InfoSlice { base, .. } => conds.extend(base),
            Relation::Entries | Relation::Movements { .. } | Relation::AnalyticTotals => {}
        }
        for c in conds {
            c.analytic_codes(&mut out);
        }
        let mut codes: Vec<AnalyticTypeCode> = out.into_iter().cloned().collect();
        codes.sort();
        codes.dedup();
        codes
    }
}

impl Cond {
    fn analytic_codes<'e>(&'e self, out: &mut Vec<&'e AnalyticTypeCode>) {
        match self {
            Cond::And(list) | Cond::Or(list) => list.iter().for_each(|c| c.analytic_codes(out)),
            Cond::Not(inner) => inner.analytic_codes(out),
            Cond::Cmp { expr, .. }
            | Cond::In { expr, .. }
            | Cond::Null { expr, .. }
            | Cond::Like { expr, .. } => expr.analytic_codes(out),
            Cond::Bound { .. } | Cond::Const(_) => {}
        }
    }
}

fn check_col(c: &str, cols: &[&str]) -> Result<()> {
    if cols.contains(&c) {
        Ok(())
    } else {
        Err(Error::internal(format!(
            "колонка «{c}» поза моделлю читання"
        )))
    }
}

/// `relation` is the relation whose sides an [`Expr::Analytic`] reads (`None` for the `base`
/// conditions of documents or records, which have no sides).
fn check_expr(e: &Expr, cols: &[&str], relation: Option<&Relation>) -> Result<()> {
    match e {
        Expr::Col(c) | Expr::InFlag { col: c, .. } => check_col(c, cols),
        Expr::Analytic { side, code } => match relation.and_then(|r| side.cols(r)) {
            Some(sc) => {
                check_col(sc.acc, cols)?;
                check_col(sc.carrier, cols)?;
                sc.subs
                    .iter()
                    .flatten()
                    .try_for_each(|c| check_col(c, cols))
            }
            None => Err(Error::internal(format!(
                "аналітика «{code}» сторони {side:?} поза моделлю читання"
            ))),
        },
        Expr::Json { col, path, .. } => {
            check_col(col, cols)?;
            path.check()
        }
        Expr::Attr { of, step } => {
            check_expr(of, cols, relation)?;
            check_col("id", step.table.columns())?;
            match &step.pick {
                Pick::Col(c) => check_col(c, step.table.columns()),
                Pick::Json { path, .. } => path.check(),
            }
        }
    }
}

fn check_conds(conds: &[Cond], cols: &[&str], relation: Option<&Relation>) -> Result<()> {
    conds.iter().try_for_each(|c| check_cond(c, cols, relation))
}

fn check_cond(c: &Cond, cols: &[&str], relation: Option<&Relation>) -> Result<()> {
    match c {
        Cond::And(list) | Cond::Or(list) => check_conds(list, cols, relation),
        Cond::Not(inner) => check_cond(inner, cols, relation),
        Cond::Cmp { expr, .. }
        | Cond::In { expr, .. }
        | Cond::Null { expr, .. }
        | Cond::Like { expr, .. } => check_expr(expr, cols, relation),
        Cond::Bound { .. } => {
            check_col("date", cols)?;
            check_col("seq", cols)
        }
        Cond::Const(_) => Ok(()),
    }
}

/// A raw value of a key column of a row.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KeyVal {
    Null,
    Int(i64),
    Text(String),
}

impl KeyVal {
    pub fn text(&self) -> Option<String> {
        match self {
            KeyVal::Null => None,
            KeyVal::Int(i) => Some(i.to_string()),
            KeyVal::Text(s) => Some(s.clone()),
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            KeyVal::Text(s) => Some(s),
            KeyVal::Null | KeyVal::Int(_) => None,
        }
    }

    pub fn is_null(&self) -> bool {
        matches!(self, KeyVal::Null)
    }
}

/// A row of a query: the keys, then the aggregates (an empty sum is zero).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub keys: Vec<KeyVal>,
    pub vals: Vec<i64>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(from: Relation, key: Expr) -> QueryPlan {
        QueryPlan {
            keys: vec![key],
            ..QueryPlan::new(from)
        }
    }

    fn refused(p: &QueryPlan) -> String {
        match p.check() {
            Ok(()) => panic!("{p:?} passed the check"),
            Err(e) => {
                assert_eq!(e.code(), Error::internal("").code());
                e.to_string()
            }
        }
    }

    #[test]
    fn a_plan_reads_only_the_columns_of_its_relation() {
        // A column of another relation, or no column at all, is never rendered.
        assert!(refused(&plan(Relation::Entries, Expr::Col("acc"))).contains("«acc»"));
        assert!(
            refused(&plan(Relation::Entries, Expr::Col("1); DROP TABLE x; --"))).contains("DROP")
        );
        refused(&plan(
            Relation::Sides { branch: vec![] },
            Expr::Col("dr_account"),
        ));
        refused(&QueryPlan {
            aggs: vec![Agg::SumIn("amount")],
            ..QueryPlan::new(Relation::Entries)
        });
        refused(&QueryPlan {
            conds: vec![Cond::Bound {
                bound: MomentBound::start_of_day(NaiveDate::MIN),
                included: true,
            }],
            ..QueryPlan::new(Relation::InfoHistory {
                register: "x".into(),
                base: vec![],
            })
        });
        // Branch and base conditions are checked too.
        refused(&QueryPlan::new(Relation::Sides {
            branch: vec![Cond::Null {
                expr: Expr::Col("dr_account"),
                negate: false,
            }],
        }));
        refused(&QueryPlan::new(Relation::Docs {
            doc_type: "x".into(),
            table: Some("goods".into()),
            base: vec![Cond::Null {
                expr: Expr::Col("line"),
                negate: false,
            }],
        }));
        // An attribute reads the columns of its table.
        refused(&plan(
            Relation::Entries,
            Expr::Attr {
                of: Box::new(Expr::Col("dr_sub1")),
                step: Step {
                    table: Table::Catalog,
                    pick: Pick::Col("body"),
                },
            },
        ));
        // The columns of the model pass.
        let ok = QueryPlan {
            keys: vec![Expr::Col("acc"), Expr::Col("s1")],
            aggs: vec![Agg::Sum("dr"), Agg::Count],
            ..QueryPlan::new(Relation::Sides { branch: vec![] })
        };
        assert!(ok.check().is_ok());
        let docs = plan(
            Relation::Docs {
                doc_type: "trade.sales_invoice".into(),
                table: Some("goods".into()),
                base: vec![],
            },
            Expr::Json {
                col: "line",
                path: JsonPath::new(["qty"]),
                flag: false,
                presentation: false,
            },
        );
        assert!(docs.check().is_ok());
    }

    #[test]
    fn a_json_path_is_a_path_of_names() {
        let p = JsonPath::new(["header", "counterparty"]);
        assert_eq!(p.to_string(), "$.header.counterparty");
        assert_eq!(
            p.child("presentation").to_string(),
            "$.header.counterparty.presentation"
        );
        assert!(p.check().is_ok());
        // An analytic type code with a dot is one quoted key.
        let code = JsonPath::new(["drAnalytics", "user.t1"]);
        assert_eq!(code.to_string(), "$.drAnalytics.\"user.t1\"");
        assert!(code.check().is_ok());
        for bad in [
            vec![],
            vec![".a"],
            vec!["a", ""],
            vec!["x[0]"],
            vec!["a'"],
            vec!["a\""],
        ] {
            assert!(JsonPath::new(bad.clone()).check().is_err(), "{bad:?}");
        }
        let key = |path: JsonPath| Expr::Json {
            col: "body",
            path,
            flag: false,
            presentation: false,
        };
        let docs = Relation::Docs {
            doc_type: "x".into(),
            table: None,
            base: vec![],
        };
        refused(&plan(docs.clone(), key(JsonPath::new(["a b"]))));
        assert!(
            plan(docs, key(JsonPath::new(["header", "a_1"])))
                .check()
                .is_ok()
        );
        // The table name of a document is checked too.
        refused(&QueryPlan::new(Relation::Docs {
            doc_type: "x".into(),
            table: Some("goods') l, documents d2 --".into()),
            base: vec![],
        }));
    }
}
