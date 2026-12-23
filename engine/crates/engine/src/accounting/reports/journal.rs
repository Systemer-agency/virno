//! The journal-order builder: turnovers of accounts against their corresponding accounts, with
//! balances, grouped by arbitrary axes (accounts, subconto, periods, documents). One mechanism is
//! behind the «Журнал-ордер і відомість за рахунком», the registers of the journal-order form
//! (Методичні рекомендації по застосуванню регістрів бухгалтерського обліку, наказ МФУ від
//! 29.12.2000 № 356) and the «Головна книга» (там само, п. 10–12).
//!
//! The data come from [`ReadCtx::corr_turnovers_by_subconto`] (one query per own account) and the
//! balances from [`ReadCtx::account_balance`]. Active-passive accounts are expanded by subconto, as
//! in the trial balance, so the registers agree with the ОСВ (п. 7, 13–14). Red storno keeps its
//! sign (п. 9): negative cells are shown with «−».

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use kernel::{Amount, Id, MomentBound, Period};
use serde_json::{Value, json};

use super::columns::{self as col, Cells};
use super::{AccountCard, EntriesJournal, JournalOrder};
use super::{
    Column, Drill, ReportResult, ReportRow, RowStyle, month_label, put_balance, std_params,
};
use crate::accounts::{Account, Chart};
use crate::catalog::{Names, uk_sort_key};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::fields::Fields;
use crate::gl::{AccountQuery, CorrDetailRow, CorrQuery};
use crate::registers::Periodicity;

/// Level of an account in the keys of rows and columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccLevel {
    /// Synthetic account (2 digits, `Chart::top_level`) — наказ № 356, п. 5.
    Synthetic,
    /// Sub-account (the child of the synthetic account: 311, 631).
    Subaccount,
    /// The leaf account of the entry.
    Leaf,
}

/// An axis of the rows. The axes give the levels of the row hierarchy from top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowAxis {
    /// Own account of the turnover (Ж1: a section per account).
    OwnAccount { level: AccLevel },
    /// Corresponding account (matrices Ж2–Ж7: the rows «Дебет рахунків»).
    CorrAccount { level: AccLevel },
    /// The own account's subconto at position 1..=3 (as `bySubconto` of the ОСВ).
    Subconto(SubcontoPos),
    /// The own account's subconto chosen by kind (`counterparty`, `warehouse`, `tax`…); its
    /// position is looked up for every leaf account (`Account::subconto_index`).
    SubcontoKind(String),
    /// Period: a day or a month.
    Period(Periodicity),
    /// Recorder document (Відомість 3.3: «прибутковий документ»).
    Document,
}

/// A subconto position of an account. An account has at most three analytics (План рахунків, Наказ
/// 291; `Account::subconto`), so there is no value for a fourth position.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubcontoPos {
    First,
    Second,
    Third,
}

impl SubcontoPos {
    /// The positions in their order.
    pub const ALL: [SubcontoPos; 3] = [SubcontoPos::First, SubcontoPos::Second, SubcontoPos::Third];

    /// The position's index in an entry's subconto (`0..3`).
    pub fn index0(self) -> usize {
        match self {
            SubcontoPos::First => 0,
            SubcontoPos::Second => 1,
            SubcontoPos::Third => 2,
        }
    }

    /// The number of the position as the user sees it (`1..=3`, «Субконто 2»).
    pub fn number(self) -> usize {
        self.index0() + 1
    }
}

/// What a side (debit or credit of the own accounts) shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SideCols {
    /// The side is not shown.
    None,
    /// One column «Усього за дебетом / кредитом».
    Total,
    /// A column per corresponding account (level `corr_level`) and «Усього».
    ByCorr,
    /// A column per own account (matrices: the columns «Кредит рахунків») and «Усього».
    ByOwn,
}

/// How the balances are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BalanceMode {
    None,
    /// Rows «Сальдо на початок» / «Обороти за період» / «Сальдо на кінець» (as in the account
    /// card); the balance is in the columns `balDr` / `balCr`.
    Rows,
    /// Columns `openDr` / `openCr` / `closeDr` / `closeCr` on every account or subconto row
    /// (відомості аналітичного обліку).
    Columns,
    /// The closing balance of every period row (`closeDr` / `closeCr`); the first axis must be a
    /// `Period`. All periods of the range are shown (Головна книга).
    Running,
}

/// Extra columns of a matrix journal: debits of the row accounts from the credit of accounts that
/// belong to other journals (Журнал 5, розділ III — графи «З журналів 1, 2, 3, 4, 6, 7» перед
/// «Разом витрат за місяць», наказ № 356, п. 39 абз. 2). The cells are `in_<account>`, `inTotal`
/// and `monthTotal` (the journal's credit plus the inflow).
#[derive(Debug, Clone)]
pub struct Inflow {
    /// Debited accounts (the rows) that get the columns.
    pub rows: Vec<String>,
    /// Credited accounts (with sub-accounts) of the other journals.
    pub from: Vec<String>,
    /// Header of the column group.
    pub group: String,
}

/// Specification of a journal-order.
#[derive(Debug, Clone)]
pub struct JournalSpec {
    /// «Журнал 3, розділ I», «Журнал-ордер по рахунку 631 …».
    pub title: String,
    /// Own accounts (with sub-accounts); accounts missing from the chart are skipped.
    pub own: Vec<String>,
    /// Only these corresponding accounts (with sub-accounts), or all of them if `None`.
    pub corr_filter: Option<Vec<String>>,
    /// Leave out these corresponding accounts.
    pub exclude_corr: Vec<String>,
    /// 0..=3 row axes; if empty, there is one row.
    pub rows: Vec<RowAxis>,
    /// Debit turnovers of the own accounts (відомість).
    pub debit: SideCols,
    /// Credit turnovers of the own accounts (журнал).
    pub credit: SideCols,
    /// Account level of the columns (наказ № 356, п. 5: synthetic by default).
    pub corr_level: AccLevel,
    pub balance: BalanceMode,
    /// Only entries from these sources (all if empty).
    pub sources: Vec<String>,
    /// Leave out entries of these sources.
    pub exclude_sources: Vec<String>,
    /// Filter on the own account's subconto (positions 1..=3).
    pub sub_filter: [Option<String>; 3],
    /// The norm printed in the subtitle («Наказ МФУ № 356, п. 27»).
    pub norm: Option<String>,
    /// Columns for the rows' debit from other journals; only with matrix rows (a single
    /// `CorrAccount` axis).
    pub inflow: Option<Inflow>,
}

impl JournalSpec {
    pub fn new(title: impl Into<String>, own: &[&str]) -> Self {
        JournalSpec {
            title: title.into(),
            own: own.iter().map(|s| s.to_string()).collect(),
            corr_filter: None,
            exclude_corr: Vec::new(),
            rows: Vec::new(),
            debit: SideCols::None,
            credit: SideCols::None,
            corr_level: AccLevel::Synthetic,
            balance: BalanceMode::None,
            sources: Vec::new(),
            exclude_sources: Vec::new(),
            sub_filter: Default::default(),
            norm: None,
            inflow: None,
        }
    }
    pub fn rows(mut self, rows: Vec<RowAxis>) -> Self {
        self.rows = rows;
        self
    }
    pub fn debit(mut self, cols: SideCols) -> Self {
        self.debit = cols;
        self
    }
    pub fn credit(mut self, cols: SideCols) -> Self {
        self.credit = cols;
        self
    }
    pub fn corr_level(mut self, level: AccLevel) -> Self {
        self.corr_level = level;
        self
    }
    pub fn balance(mut self, mode: BalanceMode) -> Self {
        self.balance = mode;
        self
    }
    pub fn corr_filter(mut self, accounts: Vec<String>) -> Self {
        self.corr_filter = Some(accounts);
        self
    }
    pub fn exclude_corr(mut self, accounts: &[&str]) -> Self {
        self.exclude_corr = accounts.iter().map(|s| s.to_string()).collect();
        self
    }
    /// Filters by the own account's subconto at `index` (0..=2).
    pub fn sub(mut self, index: usize, value: Option<String>) -> Self {
        if index < 3 {
            self.sub_filter[index] = value;
        }
        self
    }
    pub fn norm(mut self, norm: impl Into<String>) -> Self {
        self.norm = Some(norm.into());
        self
    }
    pub fn inflow(mut self, inflow: Inflow) -> Self {
        self.inflow = Some(inflow);
        self
    }
}

/// Code of an account cut to a level.
fn cut(chart: &Chart, code: &str, level: AccLevel) -> String {
    if code.is_empty() {
        return String::new();
    }
    match level {
        AccLevel::Leaf => code.to_string(),
        AccLevel::Synthetic => chart.top_level(code).to_string(),
        AccLevel::Subaccount => {
            // Walks up to the ancestor whose parent is the synthetic account (this may be the
            // account itself).
            let mut current = code;
            loop {
                match chart.get(current).and_then(|a| a.parent_code.as_deref()) {
                    Some(parent) if chart.get(parent).is_some_and(|p| p.parent_code.is_some()) => {
                        current = parent;
                    }
                    _ => return current.to_string(),
                }
            }
        }
    }
}

/// Order of account codes: by code, the auxiliary `00` and «без кореспонденції» last.
fn account_order(code: &str) -> String {
    match code {
        "" => "\u{10FFFF}".to_string(),
        "00" => "\u{10FFFE}".to_string(),
        c => c.to_string(),
    }
}

/// A key part of a row.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Part {
    Account(String),
    Value(Option<String>),
    Date(NaiveDate),
    Doc(Id),
}

/// Opening and closing balances, debit and credit.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct Bal {
    open_dr: Amount,
    open_cr: Amount,
    close_dr: Amount,
    close_cr: Amount,
}

impl Bal {
    fn add(&mut self, o: &Bal) {
        self.open_dr += o.open_dr;
        self.open_cr += o.open_cr;
        self.close_dr += o.close_dr;
        self.close_cr += o.close_cr;
    }
}

#[derive(Debug, Default)]
struct Node {
    sums: BTreeMap<String, Amount>,
    bal: Option<Bal>,
    /// The leaf own accounts behind the row's turnovers and balances.
    leaves: BTreeSet<String>,
    children: BTreeMap<Part, Node>,
}

impl Node {
    fn child(&mut self, part: Part) -> &mut Node {
        self.children.entry(part).or_default()
    }
}

/// One turnover: a row of the correspondence query with its keys.
struct Fact {
    path: Vec<Part>,
    leaf: String,
    /// `(column key, amount)` pairs for the side columns and the totals.
    cells: Vec<(String, Amount)>,
}

/// What the cells of a row point to: own account, corresponding account, subconto by position,
/// period, document.
#[derive(Debug, Clone, Default)]
struct Scope {
    own: Option<String>,
    corr: Option<String>,
    subs: Vec<(Axis, Option<String>)>,
    period: Option<(NaiveDate, NaiveDate)>,
    doc: Option<Id>,
}

#[derive(Debug, Clone)]
enum Axis {
    Pos(usize),
    Kind(String),
}

struct Builder<'a, 'c> {
    ctx: &'a ReadCtx<'c>,
    chart: Chart,
    org: Id,
    from: NaiveDate,
    to: NaiveDate,
    spec: &'a JournalSpec,
    own: Vec<String>,
    names: Names<'a>,
    titles: BTreeMap<Id, String>,
    /// Columns that have a non-zero cell: debit and credit.
    dr_cols: BTreeSet<String>,
    cr_cols: BTreeSet<String>,
    /// Columns of the [`Inflow`] that have a non-zero cell.
    in_cols: BTreeSet<String>,
}

const NONE: &str = "none";

fn col_code(key: &str) -> &str {
    // saturate: a key without «_» has no code of its column
    key.split_once('_').map(|(_, c)| c).unwrap_or("")
}

impl Builder<'_, '_> {
    fn sub_levels(&self, axes: &[RowAxis]) -> usize {
        axes.iter()
            .map(|a| match a {
                RowAxis::Subconto(n) => n.number(),
                RowAxis::SubcontoKind(_) => 3,
                RowAxis::OwnAccount { .. }
                | RowAxis::CorrAccount { .. }
                | RowAxis::Period(_)
                | RowAxis::Document => 0,
            })
            .max()
            // saturate: no level found: the top one
            .unwrap_or(0)
            .max(
                self.spec
                    .sub_filter
                    .iter()
                    .rposition(Option::is_some)
                    // saturate: no position found: the first one
                    .map_or(0, |i| i + 1),
            )
    }

    fn sub_of(&self, leaf: &str, sub: &[Option<String>; 3], axis: &RowAxis) -> Option<String> {
        match axis {
            RowAxis::Subconto(n) => sub[n.index0()].clone(),
            RowAxis::SubcontoKind(kind) => self
                .chart
                .get(leaf)
                .and_then(|a| a.subconto_index(kind))
                .and_then(|i| sub[i].clone()),
            RowAxis::OwnAccount { .. }
            | RowAxis::CorrAccount { .. }
            | RowAxis::Period(_)
            | RowAxis::Document => None,
        }
    }

    fn fact_path(&self, r: &CorrDetailRow) -> Vec<Part> {
        self.spec
            .rows
            .iter()
            .map(|axis| match axis {
                RowAxis::OwnAccount { level } => {
                    Part::Account(cut(&self.chart, &r.account, *level))
                }
                RowAxis::CorrAccount { level } => Part::Account(cut(&self.chart, &r.corr, *level)),
                RowAxis::Subconto(_) | RowAxis::SubcontoKind(_) => {
                    Part::Value(self.sub_of(&r.account, &r.sub, axis))
                }
                // saturate: a row without its period is at the start of the report
                RowAxis::Period(_) => Part::Date(r.period.unwrap_or(self.from)),
                RowAxis::Document => match r.recorder {
                    Some(id) => Part::Doc(id),
                    None => Part::Value(None),
                },
            })
            .collect()
    }

    fn corr_allowed(&self, corr: &str) -> bool {
        if let Some(list) = &self.spec.corr_filter
            && (corr.is_empty() || !list.iter().any(|c| self.chart.is_under(corr, c)))
        {
            return false;
        }
        !self
            .spec
            .exclude_corr
            .iter()
            .any(|c| !corr.is_empty() && self.chart.is_under(corr, c))
    }

    fn column(&self, side: SideCols, prefix: &str, leaf: &str, corr: &str) -> Option<String> {
        let level = self.spec.corr_level;
        match side {
            SideCols::None | SideCols::Total => None,
            SideCols::ByCorr => {
                let c = cut(&self.chart, corr, level);
                Some(format!("{prefix}_{}", if c.is_empty() { NONE } else { &c }))
            }
            SideCols::ByOwn => Some(format!("{prefix}_{}", cut(&self.chart, leaf, level))),
        }
    }

    fn facts(&mut self) -> Result<Vec<Fact>> {
        let levels = self.sub_levels(&self.spec.rows);
        let periodicity = self
            .spec
            .rows
            .iter()
            .find_map(|a| match a {
                RowAxis::Period(p) => Some(*p),
                RowAxis::OwnAccount { .. }
                | RowAxis::CorrAccount { .. }
                | RowAxis::Subconto(_)
                | RowAxis::SubcontoKind(_)
                | RowAxis::Document => None,
            })
            // saturate: a query without a period axis is not grouped by period
            .unwrap_or_default();
        let by_doc = self.spec.rows.contains(&RowAxis::Document);
        let mut out = Vec::new();
        for own in self.own.clone() {
            let mut q = CorrQuery::new(&own, self.from, self.to)
                .by_subconto(levels)
                .periodicity(periodicity);
            if by_doc {
                q = q.by_recorder();
            }
            q.sub_filter = self.spec.sub_filter.clone();
            q.sources = self.spec.sources.clone();
            q.exclude_sources = self.spec.exclude_sources.clone();
            for r in self.ctx.corr_turnovers_by_subconto(&self.org, &q)? {
                if !self.corr_allowed(&r.corr) {
                    continue;
                }
                let mut cells = Vec::new();
                if self.spec.debit != SideCols::None && !r.dr.is_zero() {
                    if let Some(k) = self.column(self.spec.debit, "dr", &r.account, &r.corr) {
                        self.dr_cols.insert(k.clone());
                        cells.push((k, r.dr));
                    }
                    cells.push((col::DR_TOTAL.key().to_string(), r.dr));
                }
                if self.spec.credit != SideCols::None && !r.cr.is_zero() {
                    if let Some(k) = self.column(self.spec.credit, "cr", &r.account, &r.corr) {
                        self.cr_cols.insert(k.clone());
                        cells.push((k, r.cr));
                    }
                    cells.push((col::CR_TOTAL.key().to_string(), r.cr));
                    if self.spec.inflow.is_some() {
                        cells.push((col::MONTH_TOTAL.key().to_string(), r.cr));
                    }
                }
                if cells.is_empty() {
                    continue;
                }
                out.push(Fact {
                    path: self.fact_path(&r),
                    leaf: r.account.clone(),
                    cells,
                });
            }
        }
        out.extend(self.inflow_facts()?);
        Ok(out)
    }

    /// Turnovers of the [`Inflow`]: the debit of a row account from the credit of an account of
    /// another journal, keyed as the matrix row of that account.
    fn inflow_facts(&mut self) -> Result<Vec<Fact>> {
        let Some(inflow) = &self.spec.inflow else {
            return Ok(Vec::new());
        };
        let [RowAxis::CorrAccount { level }] = self.spec.rows.as_slice() else {
            return Ok(Vec::new());
        };
        let level = *level;
        let mut out = Vec::new();
        for row in inflow.rows.iter().filter(|a| self.chart.get(a).is_some()) {
            let q = CorrQuery::new(row, self.from, self.to);
            for r in self.ctx.corr_turnovers_by_subconto(&self.org, &q)? {
                if r.dr.is_zero()
                    || r.corr.is_empty()
                    || !inflow.from.iter().any(|c| self.chart.is_under(&r.corr, c))
                {
                    continue;
                }
                let k = format!("in_{}", cut(&self.chart, &r.corr, self.spec.corr_level));
                self.in_cols.insert(k.clone());
                out.push(Fact {
                    path: vec![Part::Account(cut(&self.chart, &r.account, level))],
                    // The own accounts of the matrix are the credited ones, so the row has no leaf
                    // of theirs.
                    leaf: String::new(),
                    cells: vec![
                        (k, r.dr),
                        (col::IN_TOTAL.key().to_string(), r.dr),
                        (col::MONTH_TOTAL.key().to_string(), r.dr),
                    ],
                });
            }
        }
        Ok(out)
    }

    /// Columns of the [`Inflow`] and «Разом витрат за місяць».
    fn inflow_columns(&self) -> Vec<Column> {
        let Some(inflow) = &self.spec.inflow else {
            return Vec::new();
        };
        let mut keys: Vec<&String> = self.in_cols.iter().collect();
        keys.sort_by_key(|k| account_order(col_code(k)));
        let mut cols: Vec<Column> = keys
            .into_iter()
            .map(|k| {
                let code = col_code(k);
                let name = self
                    .account(code)
                    .map(|a| a.name.clone())
                    // saturate: a missing value shows as blank in the row
                    .unwrap_or_default();
                col::turnover(k.as_str())
                    .column(code)
                    .group(inflow.group.clone())
                    .hint(format!("{code} «{name}»"))
            })
            .collect();
        cols.push(col::IN_TOTAL.column("Усього").group(inflow.group.clone()));
        cols.push(col::MONTH_TOTAL.column("Разом витрат за місяць"));
        cols
    }

    /// Number of leading axes that a balance can be grouped by (accounts and subconto).
    fn balance_depth(&self) -> usize {
        self.spec
            .rows
            .iter()
            .take_while(|a| {
                matches!(
                    a,
                    RowAxis::OwnAccount { .. } | RowAxis::Subconto(_) | RowAxis::SubcontoKind(_)
                )
            })
            .count()
    }

    fn account_query(&self, own: &str, levels: usize) -> AccountQuery {
        let mut q = AccountQuery::new(own).by_subconto(levels);
        q.sub_filter = self.spec.sub_filter.clone();
        q.sources = self.spec.sources.clone();
        q.exclude_sources = self.spec.exclude_sources.clone();
        q
    }

    /// Returns the debit and credit balance of the own accounts at a bound (expanded as in the
    /// ОСВ).
    fn balance_at(&self, at: MomentBound) -> Result<(Amount, Amount)> {
        let (mut dr, mut cr) = (Amount::ZERO, Amount::ZERO);
        for own in &self.own {
            for r in self
                .ctx
                .account_balance(&self.org, &self.account_query(own, 0), at)?
            {
                dr += r.dr;
                cr += r.cr;
            }
        }
        Ok((dr, cr))
    }

    /// The subconto position of a subconto axis on the leaf account `leaf`.
    fn axis_pos(&self, leaf: &str, axis: &RowAxis) -> Option<usize> {
        match axis {
            RowAxis::Subconto(n) => Some(n.index0()),
            RowAxis::SubcontoKind(kind) => {
                self.chart.get(leaf).and_then(|a| a.subconto_index(kind))
            }
            RowAxis::OwnAccount { .. }
            | RowAxis::CorrAccount { .. }
            | RowAxis::Period(_)
            | RowAxis::Document => None,
        }
    }

    /// Whether a subconto axis is, on the leaf `leaf`, a turnover-only kind (a cash flow item,
    /// a movement of equity): its rows and the rows under them have no balance.
    fn flow_axis(&self, leaf: &str, axis: &RowAxis) -> bool {
        let Some(pos) = self.axis_pos(leaf, axis) else {
            return false;
        };
        self.chart
            .get(leaf)
            .and_then(|a| a.subconto.get(pos))
            .is_some_and(|k| self.ctx.app().is_turnover_only(k))
    }

    /// The number of the leading `axes` a balance of the leaf `leaf` is grouped by: up to its
    /// first turnover-only subconto.
    fn leaf_depth(&self, leaf: &str, axes: &[RowAxis]) -> usize {
        axes.iter().take_while(|a| !self.flow_axis(leaf, a)).count()
    }

    /// Adds the row balances (`BalanceMode::Columns`) down to the depth of [`balance_depth`]. An
    /// active or a passive account is split by the net of the row, and an active-passive one is
    /// expanded by its detail ([`ReadCtx::account_balance_by`]). There is no balance under a
    /// turnover-only subconto.
    fn add_balances(&self, root: &mut Node) -> Result<()> {
        let depth = self.balance_depth();
        let axes = &self.spec.rows[..depth];
        let mut by_path: BTreeMap<Vec<Part>, (Bal, BTreeSet<String>)> = BTreeMap::new();
        // Picks the subconto of a leaf that the rows of its balance are grouped by.
        let key = |leaf: &str, sub: &[Option<String>; 3]| -> Option<[Option<String>; 3]> {
            let mut out: [Option<String>; 3] = Default::default();
            for axis in &axes[..self.leaf_depth(leaf, axes)] {
                if let Some(p) = self.axis_pos(leaf, axis) {
                    out[p] = sub[p].clone();
                }
            }
            Some(out)
        };
        for own in &self.own {
            let q = self.account_query(own, 0);
            for (open, at) in [
                (true, MomentBound::start_of_day(self.from)),
                (false, MomentBound::end_of_day(self.to)),
            ] {
                for r in self
                    .ctx
                    .account_balance_by(&self.org, &q, at, &self.chart, &key)?
                {
                    let path: Vec<Part> = axes[..self.leaf_depth(&r.account, axes)]
                        .iter()
                        .map(|axis| match axis {
                            RowAxis::OwnAccount { level } => {
                                Part::Account(cut(&self.chart, &r.account, *level))
                            }
                            // A balance has only the own account and subconto axes
                            // (`balance_depth`); the other axes give no value here.
                            RowAxis::CorrAccount { .. }
                            | RowAxis::Subconto(_)
                            | RowAxis::SubcontoKind(_)
                            | RowAxis::Period(_)
                            | RowAxis::Document => {
                                Part::Value(self.sub_of(&r.account, &r.sub, axis))
                            }
                        })
                        .collect();
                    let e = by_path.entry(path).or_default();
                    e.1.insert(r.account.clone());
                    if open {
                        e.0.open_dr += r.dr;
                        e.0.open_cr += r.cr;
                    } else {
                        e.0.close_dr += r.dr;
                        e.0.close_cr += r.cr;
                    }
                }
            }
        }
        for (path, (bal, leaves)) in by_path {
            let mut node = &mut *root;
            node.bal.get_or_insert_with(Bal::default).add(&bal);
            node.leaves.extend(leaves.iter().cloned());
            for part in path {
                node = node.child(part);
                node.bal.get_or_insert_with(Bal::default).add(&bal);
                node.leaves.extend(leaves.iter().cloned());
            }
        }
        // Rows of turnovers without a balance get zeros (the balance of a period is never «unknown»
        // at the depth of the balance), except the rows of a turnover-only subconto.
        fn fill(b: &Builder<'_, '_>, node: &mut Node, axes: &[RowAxis]) {
            let Some((axis, rest)) = axes.split_first() else {
                return;
            };
            for ch in node.children.values_mut() {
                if !ch.leaves.is_empty() && ch.leaves.iter().all(|l| b.flow_axis(l, axis)) {
                    continue;
                }
                ch.bal.get_or_insert_with(Bal::default);
                fill(b, ch, rest);
            }
        }
        fill(self, root, axes);
        Ok(())
    }

    fn title_of(&mut self, id: &Id) -> Result<String> {
        if let Some(t) = self.titles.get(id) {
            return Ok(t.clone());
        }
        // saturate: a document without a title gets a blank name
        let t = self.ctx.document_title(id)?.unwrap_or_default();
        self.titles.insert(*id, t.clone());
        Ok(t)
    }

    fn account(&self, code: &str) -> Option<&Account> {
        self.chart.get(code)
    }

    /// Text of a row part and the code (accounts only).
    fn part_text(&mut self, axis: &RowAxis, part: &Part) -> Result<(Option<String>, String)> {
        Ok(match part {
            Part::Account(code) if code.is_empty() => (None, "Без кореспонденції".to_string()),
            Part::Account(code) => (
                Some(code.clone()),
                self.account(code)
                    .map(|a| a.name.clone())
                    // saturate: a missing value shows as blank in the row
                    .unwrap_or_default(),
            ),
            Part::Value(None) => (None, crate::catalog::NOT_SPECIFIED.to_string()),
            Part::Value(Some(v)) => (None, self.names.get(v)),
            Part::Date(d) => (
                None,
                match axis {
                    RowAxis::Period(Periodicity::Month) => month_label(*d),
                    RowAxis::Period(Periodicity::Day | Periodicity::None)
                    | RowAxis::OwnAccount { .. }
                    | RowAxis::CorrAccount { .. }
                    | RowAxis::Subconto(_)
                    | RowAxis::SubcontoKind(_)
                    | RowAxis::Document => kernel::format_date_ua(*d),
                },
            ),
            Part::Doc(id) => (None, self.title_of(id)?),
        })
    }

    fn sort_key(&mut self, part: &Part) -> Result<String> {
        Ok(match part {
            Part::Account(code) => account_order(code),
            Part::Date(d) => d.to_string(),
            Part::Value(None) => "\u{10FFFF}".to_string(),
            Part::Value(Some(v)) => uk_sort_key(&self.names.get(v)),
            Part::Doc(id) => uk_sort_key(&self.title_of(id)?),
        })
    }

    /// Bounds of a period row.
    fn period_bounds(&self, axis: &RowAxis, d: NaiveDate) -> (NaiveDate, NaiveDate) {
        match axis {
            RowAxis::Period(Periodicity::Month) => {
                let p = Period::of(d);
                (p.first_day().max(self.from), p.last_day().min(self.to))
            }
            RowAxis::Period(Periodicity::Day | Periodicity::None)
            | RowAxis::OwnAccount { .. }
            | RowAxis::CorrAccount { .. }
            | RowAxis::Subconto(_)
            | RowAxis::SubcontoKind(_)
            | RowAxis::Document => (d, d),
        }
    }

    fn scope_with(&self, scope: &Scope, axis: &RowAxis, part: &Part) -> Scope {
        let mut s = scope.clone();
        match (axis, part) {
            (RowAxis::OwnAccount { .. }, Part::Account(c)) => s.own = Some(c.clone()),
            (RowAxis::CorrAccount { .. }, Part::Account(c)) => s.corr = Some(c.clone()),
            (RowAxis::Subconto(n), Part::Value(v)) => {
                s.subs.push((Axis::Pos(n.index0()), v.clone()));
            }
            (RowAxis::SubcontoKind(k), Part::Value(v)) => {
                s.subs.push((Axis::Kind(k.clone()), v.clone()))
            }
            (RowAxis::Period(_), Part::Date(d)) => s.period = Some(self.period_bounds(axis, *d)),
            (RowAxis::Document, Part::Doc(id)) => s.doc = Some(*id),
            _ => {}
        }
        s
    }

    /// Returns the account and `subN` params of a drill. The subconto positions come from `account`
    /// if all the leaves of the row agree on them, otherwise from the single leaf of the row;
    /// failing both, the subconto filter is left out.
    fn sub_params(
        &self,
        account: &str,
        leaves: &BTreeSet<String>,
        scope: &Scope,
    ) -> (String, Value) {
        let mut params = json!({});
        let mut account = account.to_string();
        let pos_on = |code: &str, axis: &Axis| -> Option<usize> {
            match axis {
                Axis::Pos(p) => Some(*p),
                Axis::Kind(k) => self.chart.get(code).and_then(|a| a.subconto_index(k)),
            }
        };
        let mut wanted: Vec<(Axis, String)> = scope
            .subs
            .iter()
            .filter_map(|(a, v)| v.clone().map(|v| (a.clone(), v)))
            .collect();
        for (i, v) in self.spec.sub_filter.iter().enumerate() {
            if let Some(v) = v {
                wanted.push((Axis::Pos(i), v.clone()));
            }
        }
        let mut subs: Vec<(usize, String)> = Vec::new();
        for (axis, value) in &wanted {
            let here = pos_on(&account, axis);
            let agree = here.is_some()
                && leaves
                    .iter()
                    .filter(|l| self.chart.is_under(l, &account))
                    .all(|l| pos_on(l, axis) == here);
            let pos = if agree {
                here
            } else if leaves.len() == 1 {
                // saturate: an account without leaves is its own leaf
                account = leaves.iter().next().cloned().unwrap_or(account);
                pos_on(&account, axis)
            } else {
                None
            };
            if let Some(p) = pos {
                subs.push((p, value.clone()));
            }
        }
        for (p, v) in subs {
            // The name is sent along for the client's parameter field (`<param>$`).
            params[format!("sub{}$", p + 1)] = json!(self.names.get(&v));
            params[format!("sub{}", p + 1)] = json!(v);
        }
        (account, params)
    }

    fn range_of(&self, scope: &Scope) -> (NaiveDate, NaiveDate) {
        // saturate: a scope without its period is the period of the report
        scope.period.unwrap_or((self.from, self.to))
    }

    /// Returns the own account of a cell: the row's account, the column's (matrix) or the single
    /// own account of the journal.
    fn own_of(&self, scope: &Scope, column_own: Option<&str>) -> Option<String> {
        scope
            .own
            .clone()
            .or_else(|| column_own.map(str::to_string))
            .or_else(|| (self.own.len() == 1).then(|| self.own[0].clone()))
    }

    /// Drill of a turnover cell to the entries journal.
    fn turnover_drill(&self, key: &str, leaves: &BTreeSet<String>, scope: &Scope) -> Option<Drill> {
        if key == col::MONTH_TOTAL.key() || key == col::IN_TOTAL.key() {
            return None;
        }
        if let Some(cr) = key.strip_prefix("in_") {
            // The cell is the debit of the row account from the credit of the column account.
            let dr = scope.corr.clone().filter(|c| !c.is_empty())?;
            let (from, to) = self.range_of(scope);
            return Some(Drill::report(
                EntriesJournal::CODE,
                std_params(&self.org, from, to, json!({"dr": dr, "cr": cr})),
            ));
        }
        let debit = key.starts_with("dr");
        let mode = if debit {
            self.spec.debit
        } else {
            self.spec.credit
        };
        let total = key.ends_with("Total");
        let code = (!total).then(|| col_code(key));
        let column_own = match (mode, code) {
            (SideCols::ByOwn, Some(c)) => Some(c),
            _ => None,
        };
        let own = self.own_of(scope, column_own)?;
        let corr = match (mode, code) {
            (SideCols::ByCorr, Some(c)) if c != NONE => Some(c.to_string()),
            (SideCols::ByCorr, Some(_)) => None,
            _ => scope.corr.clone().filter(|c| !c.is_empty()),
        };
        let leaves: BTreeSet<String> = leaves
            .iter()
            .filter(|l| self.chart.is_under(l, &own))
            .cloned()
            .collect();
        let (account, mut extra) = self.sub_params(&own, &leaves, scope);
        extra["account"] = json!(account);
        if debit {
            extra["dr"] = json!(account);
            if let Some(c) = corr {
                extra["cr"] = json!(c);
            }
        } else {
            extra["cr"] = json!(account);
            if let Some(c) = corr {
                extra["dr"] = json!(c);
            }
        }
        if let Some(d) = scope.doc {
            extra["document"] = json!(d);
            if let Some(t) = self.titles.get(&d) {
                extra["document$"] = json!(t);
            }
        }
        let (from, to) = self.range_of(scope);
        Some(Drill::report(
            EntriesJournal::CODE,
            std_params(&self.org, from, to, extra),
        ))
    }

    fn card_drill(
        &self,
        leaves: &BTreeSet<String>,
        scope: &Scope,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Option<Drill> {
        let own = self.own_of(scope, None)?;
        let leaves: BTreeSet<String> = leaves
            .iter()
            .filter(|l| self.chart.is_under(l, &own))
            .cloned()
            .collect();
        let (account, mut extra) = self.sub_params(&own, &leaves, scope);
        extra["account"] = json!(account);
        Some(Drill::report(
            AccountCard::CODE,
            std_params(&self.org, from, to, extra),
        ))
    }

    fn row_of(&mut self, node: &Node, level: u32, scope: &Scope, keys: &[String]) -> ReportRow {
        let mut row = ReportRow::new(level);
        for k in keys {
            if let Some(v) = node.sums.get(k) {
                row = row.sum(&col::turnover(k.as_str()), *v);
                if !v.is_zero()
                    && let Some(d) = self.turnover_drill(k, &node.leaves, scope)
                {
                    row = row.drill(k, d);
                }
            }
        }
        if let Some(b) = node.bal
            && self.spec.balance == BalanceMode::Columns
        {
            row = row
                .pair(&col::OPEN_DR, &col::OPEN_CR, b.open_dr, b.open_cr)
                .pair(&col::CLOSE_DR, &col::CLOSE_CR, b.close_dr, b.close_cr);
            let (from, to) = self.range_of(scope);
            if let Some(d) = self.card_drill(&node.leaves, scope, from, to) {
                row = row.drill_cells(
                    &[
                        col::OPEN_DR.key(),
                        col::OPEN_CR.key(),
                        col::CLOSE_DR.key(),
                        col::CLOSE_CR.key(),
                    ],
                    &d,
                );
            }
        }
        row
    }

    fn rows_of(
        &mut self,
        node: &Node,
        depth: usize,
        scope: &Scope,
        keys: &[String],
    ) -> Result<Vec<ReportRow>> {
        let Some(axis) = self.spec.rows.get(depth).cloned() else {
            return Ok(Vec::new());
        };
        let mut sorted: Vec<(String, &Part, &Node)> = Vec::new();
        for (part, ch) in &node.children {
            sorted.push((self.sort_key(part)?, part, ch));
        }
        sorted.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(b.1)));
        let mut out = Vec::new();
        for (_, part, ch) in sorted {
            let s = self.scope_with(scope, &axis, part);
            let level = u32::try_from(depth)
                .map_err(|_| Error::internal("рівень рядка журналу не вміщується в u32"))?;
            let mut row = self.row_of(ch, level, &s, keys);
            let (code, text) = self.part_text(&axis, part)?;
            if let Some(c) = &code {
                row = row.text(&col::ROW, c);
            }
            row = row.text(&col::ROW_NAME, &text);
            if let Part::Date(d) = part {
                row = row.day(&col::PERIOD, *d);
            }
            // Drill of the name: a document, a subconto card, the journal-order of an account.
            let name_drill = match (&axis, part) {
                (RowAxis::Document, Part::Doc(id)) => Some(Drill::document(*id)),
                (RowAxis::Subconto(_) | RowAxis::SubcontoKind(_), Part::Value(Some(_))) => {
                    let (from, to) = self.range_of(&s);
                    self.card_drill(&ch.leaves, &s, from, to)
                }
                (RowAxis::OwnAccount { .. } | RowAxis::CorrAccount { .. }, Part::Account(c))
                    if !c.is_empty() =>
                {
                    let (from, to) = self.range_of(&s);
                    let side = match (self.spec.debit, self.spec.credit) {
                        (SideCols::None, _) => "CREDIT",
                        (_, SideCols::None) => "DEBIT",
                        _ => "BOTH",
                    };
                    Some(Drill::report(
                        JournalOrder::CODE,
                        std_params(&self.org, from, to, json!({"account": c, "side": side})),
                    ))
                }
                _ => None,
            };
            if let Some(d) = name_drill {
                // The code column «row» exists only with an account axis (see the columns).
                let has_code_column =
                    self.spec.rows.iter().any(|a| {
                        matches!(a, RowAxis::OwnAccount { .. } | RowAxis::CorrAccount { .. })
                    });
                let cells: &[&str] = if has_code_column {
                    &[col::ROW.key(), col::ROW_NAME.key()]
                } else {
                    &[col::ROW_NAME.key()]
                };
                row = row.drill_cells(cells, &d);
            }
            let children = self.rows_of(ch, depth + 1, &s, keys)?;
            if !children.is_empty() {
                row = row.style(RowStyle::Group);
                row.children = children;
            }
            out.push(row);
        }
        Ok(out)
    }

    fn axis_label(&self, axis: &RowAxis) -> String {
        match axis {
            RowAxis::OwnAccount { .. } => "Рахунок".to_string(),
            RowAxis::CorrAccount { .. } => match (self.spec.debit, self.spec.credit) {
                (SideCols::None, _) => "Дебет рахунків".to_string(),
                (_, SideCols::None) => "Кредит рахунків".to_string(),
                _ => "Кор. рахунок".to_string(),
            },
            RowAxis::Subconto(n) => format!("Аналітика {}", n.number()),
            RowAxis::SubcontoKind(k) => self
                .ctx
                .app()
                .subconto_kind(k)
                .map(|s| s.label.clone())
                .unwrap_or_else(|| k.clone()),
            RowAxis::Period(Periodicity::Month) => "Місяць".to_string(),
            RowAxis::Period(_) => "Дата".to_string(),
            RowAxis::Document => "Документ".to_string(),
        }
    }

    fn row_columns(&self) -> Vec<Column> {
        let account_axis = self
            .spec
            .rows
            .iter()
            .find(|a| matches!(a, RowAxis::OwnAccount { .. } | RowAxis::CorrAccount { .. }));
        let others: Vec<String> = self
            .spec
            .rows
            .iter()
            .filter(|a| !matches!(a, RowAxis::OwnAccount { .. } | RowAxis::CorrAccount { .. }))
            .map(|a| self.axis_label(a))
            .collect();
        let mut cols = Vec::new();
        match account_axis {
            Some(a) => {
                cols.push(col::ROW.column(&self.axis_label(a)));
                let mut name = vec!["Найменування".to_string()];
                name.extend(others);
                cols.push(col::ROW_NAME.column(&name.join(" / ")));
            }
            None => {
                let label = if others.is_empty() {
                    "Найменування".to_string()
                } else {
                    others.join(" / ")
                };
                cols.push(col::ROW_NAME.column(&label));
            }
        }
        cols
    }

    fn side_columns(&self, debit: bool) -> Vec<Column> {
        let (mode, set, prefix) = if debit {
            (self.spec.debit, &self.dr_cols, "dr")
        } else {
            (self.spec.credit, &self.cr_cols, "cr")
        };
        let single = (self.own.len() == 1).then(|| self.own[0].as_str());
        let group = match (mode, debit, single) {
            (SideCols::ByCorr, true, Some(a)) => format!("У дебет рахунку {a} з кредиту рахунків"),
            (SideCols::ByCorr, true, None) => "У дебет з кредиту рахунків".to_string(),
            (SideCols::ByCorr, false, Some(a)) => format!("З кредиту рахунку {a} в дебет рахунків"),
            (SideCols::ByCorr, false, None) => "З кредиту в дебет рахунків".to_string(),
            (SideCols::ByOwn, true, _) => "Дебет рахунків".to_string(),
            (SideCols::ByOwn, false, _) => "Кредит рахунків".to_string(),
            _ => String::new(),
        };
        let total = format!("{prefix}Total");
        match mode {
            SideCols::None => Vec::new(),
            SideCols::Total => vec![col::turnover(total.as_str()).column(if debit {
                "Усього за дебетом"
            } else {
                "Усього за кредитом"
            })],
            SideCols::ByCorr | SideCols::ByOwn => {
                let mut keys: Vec<&String> = set.iter().collect();
                keys.sort_by_key(|k| {
                    account_order(if col_code(k) == NONE { "" } else { col_code(k) })
                });
                let mut cols: Vec<Column> = keys
                    .into_iter()
                    .map(|k| {
                        let code = col_code(k);
                        if code == NONE {
                            col::turnover(k.as_str())
                                .column("Без кор.")
                                .group(group.clone())
                                .hint("Без кореспонденції (позабалансовий облік)")
                        } else {
                            let name = self
                                .account(code)
                                .map(|a| a.name.clone())
                                // saturate: a missing value shows as blank in the row
                                .unwrap_or_default();
                            col::turnover(k.as_str())
                                .column(code)
                                .group(group.clone())
                                .hint(format!("{code} «{name}»"))
                        }
                    })
                    .collect();
                cols.push(col::turnover(total.as_str()).column("Усього").group(group));
                cols
            }
        }
    }
}

/// Period of a register: «за березень 2025 р.» for a calendar month (registers are kept monthly,
/// наказ № 356, п. 4), «за 2025 р.» for a calendar year, else «01.03.2025–15.03.2025».
pub fn register_period(from: NaiveDate, to: NaiveDate) -> String {
    let p = Period::of(from);
    if from == p.first_day() && to == p.last_day() {
        return format!("за {} р.", p.label_ua());
    }
    if from == p.year_start().first_day() && to == p.year_end().last_day() {
        return format!("за {} р.", p.year());
    }
    super::period_subtitle(from, to)
}

/// Builds a journal-order by its specification for the period `from..=to` (see the module
/// documentation).
pub fn build_journal(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    spec: &JournalSpec,
) -> Result<ReportResult> {
    let chart = ctx.chart()?;
    let own: Vec<String> = spec
        .own
        .iter()
        .filter(|c| chart.get(c).is_some())
        .cloned()
        .collect();
    let mut b = Builder {
        ctx,
        chart,
        org: *org,
        from,
        to,
        spec,
        own,
        names: ctx.names(),
        titles: BTreeMap::new(),
        dr_cols: BTreeSet::new(),
        cr_cols: BTreeSet::new(),
        in_cols: BTreeSet::new(),
    };
    let facts = b.facts()?;
    let mut root = Node::default();
    for f in &facts {
        let mut node = &mut root;
        for (k, v) in &f.cells {
            *node.sums.entry(k.clone()).or_default() += *v;
        }
        if !f.leaf.is_empty() {
            node.leaves.insert(f.leaf.clone());
        }
        for part in &f.path {
            node = node.child(part.clone());
            for (k, v) in &f.cells {
                *node.sums.entry(k.clone()).or_default() += *v;
            }
            if !f.leaf.is_empty() {
                node.leaves.insert(f.leaf.clone());
            }
        }
    }
    let running = spec.balance == BalanceMode::Running
        && matches!(spec.rows.first(), Some(RowAxis::Period(_)));
    // A running balance needs the periods as the first axis; otherwise no balance is shown.
    let mode = match spec.balance {
        BalanceMode::Running if !running => BalanceMode::None,
        m @ (BalanceMode::None
        | BalanceMode::Rows
        | BalanceMode::Columns
        | BalanceMode::Running) => m,
    };
    if running && let Some(RowAxis::Period(p)) = spec.rows.first() {
        // Every period of the range gets a row (Головна книга: a line per month, п. 12).
        let month = *p == Periodicity::Month;
        let mut d = if month {
            Period::of(from).first_day()
        } else {
            from
        };
        while d <= to {
            root.child(Part::Date(d));
            d = if month {
                Period::of(d).next().first_day()
            } else {
                match d.succ_opt() {
                    Some(next) => next,
                    None => break,
                }
            };
        }
    }
    if spec.balance == BalanceMode::Columns {
        b.add_balances(&mut root)?;
    }

    let mut columns = b.row_columns();
    match mode {
        BalanceMode::Columns => columns.extend([
            col::OPEN_DR.column("Дт").group("Сальдо на початок").state(),
            col::OPEN_CR.column("Кт").group("Сальдо на початок").state(),
        ]),
        BalanceMode::Rows => columns.extend([
            col::BAL_DR.column("Дт").group("Сальдо").state(),
            col::BAL_CR.column("Кт").group("Сальдо").state(),
        ]),
        // A running balance has only the closing columns (added below), and the no-balance mode has
        // none.
        BalanceMode::Running | BalanceMode::None => {}
    }
    columns.extend(b.side_columns(true));
    columns.extend(b.side_columns(false));
    columns.extend(b.inflow_columns());
    if matches!(mode, BalanceMode::Columns | BalanceMode::Running) {
        columns.extend([
            col::CLOSE_DR.column("Дт").group("Сальдо на кінець").state(),
            col::CLOSE_CR.column("Кт").group("Сальдо на кінець").state(),
        ]);
    }
    let keys: Vec<String> = columns
        .iter()
        .filter(|c| {
            c.key.starts_with("dr")
                || c.key.starts_with("cr")
                || c.key.starts_with("in_")
                || c.key == col::IN_TOTAL.key()
                || c.key == col::MONTH_TOTAL.key()
        })
        .map(|c| c.key.clone())
        .collect();

    let mut subtitle = vec![format!(
        "{}, {}",
        ctx.repr(&org.to_string())?,
        register_period(from, to)
    )];
    let sub_names: Vec<String> = spec
        .sub_filter
        .iter()
        .flatten()
        .map(|s| b.names.get(s))
        .collect();
    if !sub_names.is_empty() {
        subtitle.push(sub_names.join(", "));
    }
    if let Some(n) = &spec.norm {
        subtitle.push(n.clone());
    }
    let mut result = ReportResult::new(spec.title.clone(), subtitle.join("; "), columns);

    let mut rows = b.rows_of(&root, 0, &Scope::default(), &keys)?;
    if spec.rows.is_empty() && !root.sums.is_empty() {
        let s = Scope::default();
        let row = b.row_of(&root, 0, &s, &keys).text(&col::ROW_NAME, "Усього");
        rows.push(row);
    }
    for k in &keys {
        if let Some(v) = root.sums.get(k)
            && !v.is_zero()
        {
            result.totals.put(k, *v);
        }
    }
    match mode {
        BalanceMode::Columns => {
            // saturate: a root without a balance is zero (no movement)
            let bal = root.bal.unwrap_or_default();
            put_bal(&mut result, &bal);
            result.rows = rows;
        }
        BalanceMode::Rows => {
            let (odr, ocr) = b.balance_at(MomentBound::start_of_day(from))?;
            let (cdr, ccr) = b.balance_at(MomentBound::end_of_day(to))?;
            let bal = Bal {
                open_dr: odr,
                open_cr: ocr,
                close_dr: cdr,
                close_cr: ccr,
            };
            // As on the paper forms (п. 22), the rows «Обороти за період» and «Сальдо на кінець»
            // close the register; a separate line of totals would repeat the turnovers.
            result.totals = Default::default();
            let card = b.card_drill(&root.leaves, &Scope::default(), from, to);
            let mut open = ReportRow::new(0)
                .style(RowStyle::Total)
                .text(&col::ROW_NAME, "Сальдо на початок")
                .pair(&col::BAL_DR, &col::BAL_CR, odr, ocr);
            let mut turn = ReportRow::new(0)
                .style(RowStyle::Total)
                .text(&col::ROW_NAME, "Обороти за період");
            for k in &keys {
                if let Some(v) = root.sums.get(k) {
                    turn = turn.sum(&col::turnover(k.as_str()), *v);
                }
            }
            let mut close = ReportRow::new(0)
                .style(RowStyle::Total)
                .text(&col::ROW_NAME, "Сальдо на кінець")
                .pair(&col::BAL_DR, &col::BAL_CR, cdr, ccr);
            if let Some(d) = card {
                open = open.drill_cells(&[col::BAL_DR.key(), col::BAL_CR.key()], &d);
                close = close.drill_cells(&[col::BAL_DR.key(), col::BAL_CR.key()], &d);
            }
            if rows.is_empty() && bal == Bal::default() {
                result.rows = Vec::new();
            } else {
                result.rows.push(open);
                // Without an axis the single row «Усього» is the turnover row itself.
                if !spec.rows.is_empty() {
                    result.rows.extend(rows);
                }
                result.rows.push(turn);
                result.rows.push(close);
            }
        }
        BalanceMode::Running => {
            let (odr, ocr) = b.balance_at(MomentBound::start_of_day(from))?;
            let mut first = ReportRow::new(0)
                .style(RowStyle::Total)
                .text(
                    &col::ROW_NAME,
                    format!("Сальдо на {}", kernel::format_date_ua(from)),
                )
                .pair(&col::CLOSE_DR, &col::CLOSE_CR, odr, ocr);
            if let Some(d) = b.card_drill(&root.leaves, &Scope::default(), from, from) {
                first = first.drill_cells(&[col::CLOSE_DR.key(), col::CLOSE_CR.key()], &d);
            }
            let mut out = vec![first];
            let mut cdr = odr;
            let mut ccr = ocr;
            for mut row in rows {
                let start = row
                    .cells
                    .get(col::PERIOD.key())
                    .and_then(Value::as_str)
                    // saturate: a drill date that does not parse counts as not given, and the start
                    // of the report is used
                    .and_then(|s| kernel::parse_date(s).ok())
                    // saturate: a drill date that does not parse counts as not given, and the start
                    // of the report is used
                    .unwrap_or(from);
                let end = match spec.rows.first() {
                    Some(RowAxis::Period(Periodicity::Month)) => Period::of(start).last_day(),
                    _ => start,
                }
                .min(to);
                (cdr, ccr) = b.balance_at(MomentBound::end_of_day(end))?;
                row = row.pair(&col::CLOSE_DR, &col::CLOSE_CR, cdr, ccr);
                if let Some(d) = b.card_drill(&root.leaves, &Scope::default(), from, end) {
                    row = row.drill_cells(&[col::CLOSE_DR.key(), col::CLOSE_CR.key()], &d);
                }
                out.push(row);
            }
            put_bal(
                &mut result,
                &Bal {
                    open_dr: odr,
                    open_cr: ocr,
                    close_dr: cdr,
                    close_cr: ccr,
                },
            );
            result.rows = out;
        }
        BalanceMode::None => result.rows = rows,
    }
    Ok(result)
}

/// Writes the balances into the totals. Balances are states, shown as `0,00` when zero.
fn put_bal(result: &mut ReportResult, b: &Bal) {
    put_balance(
        &mut result.totals,
        col::OPEN_DR.key(),
        col::OPEN_CR.key(),
        b.open_dr,
        b.open_cr,
    );
    put_balance(
        &mut result.totals,
        col::CLOSE_DR.key(),
        col::CLOSE_CR.key(),
        b.close_dr,
        b.close_cr,
    );
}
