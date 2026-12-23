//! The monthly totals of the books are **folds** of the derived data («Fold»): sums of book rows by
//! a key, which the platform write API keeps in the transaction that writes the rows. They are a
//! **second, independent computation** of the books.
//!
//! There are two families, and every member is **one declaration**: a structure with
//! `#[derive(Aggregate)]` (`engine-macros`, `platform/storage/tables.rs`: `GlTotalsRow`,
//! `GlSub1TotalsRow`, `GlBalanceRow`, `GlDetailBalanceRow`, `GlCorrTotalsRow`, `RegTotalsRow`,
//! `AccountableBalanceRow`) whose fields are the columns of its table. The derive generates the
//! table (`table!`) and the member below, and the code of the family derives everything else from
//! the member: the full fold (`INSERT … SELECT` of the rebuild, the rule
//! `engine.derived_matches_full`, `ledgerd bases derived check`) and the projection of a book row
//! onto its key (the seal's deltas). No SQL of a fold is written by hand:
//!
//! * [`GlTotalsBy`]: the turnovers or the balance of the general ledger by
//!   `(organization, account, the parts of the key [`KeyPart`][, month])`: by account
//!   (`drv_core_gl_totals`), by the first subconto (`drv_core_gl_sub1_totals`, the turnovers of a
//!   fixed asset, a counterparty, an employee), the balance (`drv_core_gl_balances`) and the
//!   balance by the full detail (`drv_core_gl_detail_balances`, the open keys of an account: the
//!   three subconto and the currency), and by the corresponding account (`drv_core_gl_corr_totals`,
//!   the income statement of a year without the closing entries against 79). Every side of an entry
//!   goes into every member: a part of the key that the side lacks is the empty text, like an empty
//!   dimension of [`RegTotalsBy`], so the rows of a member add up to the account. A new part (the
//!   cost object and the set of dimensions of R) is a variant of [`KeyPart`] with its columns, and
//!   the fold, the rebuild and the check follow;
//! * [`RegTotalsBy`]: the net resources (`sign × r`) of the movements of the registers by
//!   `(register, organization, dimensions, month)` (`drv_core_reg_totals`), or of one register by
//!   some of its dimensions (`drv_core_accountable_balances`, the balance «now»), optionally split
//!   by the sign of the movement.
//!
//! **No norm, no policy, no «today» in a fold**: only integer sums of the rows of the books. The
//! readers apply the rules on top of the keys, so nothing can make a fold stale.
//!
//! How they are kept: every insert of an entry or a movement and every deletion (the delete reads
//! the rows back) projects the row ([`TotalDelta`]) onto the key of every fold the app declares,
//! into the buffer of the connection ([`super::folds`]). A rolled back savepoint or dry run drops
//! the deltas with their rows. Before anything can read the tables without them (a savepoint, a
//! read-only window, a reader of a fold, stage 9 «seal»), the sums go into the tables with one
//! upsert per key (`upsert`). A key whose values net to zero has no row: the rows are exactly those
//! of the full fold, so `ledgerd bases derived clear` and the rebuild at opening give the same
//! tables. A month is the `YYYY-MM` of the row's date; an empty dimension is `''`.
//!
//! Наказ Мінфіну № 356 п. 13, 14 (правильність записів перевіряють підрахунком оборотів і сальдо);
//! Закон № 996-XIV ст. 9 ч. 3.

use std::collections::BTreeMap;

use kernel::Id;
use rusqlite::Connection;
use rusqlite::types::{ToSqlOutput, Value};

use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::sql::{self, Sql};
use crate::platform::storage::Table;

/// The organization column of every fold.
pub const ORG: &str = "org_id";
/// The month (`YYYY-MM`) column of every fold.
pub const PERIOD: &str = "period";

/// A side of a GL entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Dr,
    Cr,
}

impl Side {
    pub const BOTH: [Side; 2] = [Side::Dr, Side::Cr];

    /// The side's account column in `led_core_gl_entries`.
    pub const fn account(self) -> &'static str {
        match self {
            Side::Dr => "dr_account",
            Side::Cr => "cr_account",
        }
    }

    /// The side's quantity column.
    const fn qty(self) -> &'static str {
        match self {
            Side::Dr => "dr_qty",
            Side::Cr => "cr_qty",
        }
    }

    /// The side's currency amount column.
    const fn cur(self) -> &'static str {
        match self {
            Side::Dr => "dr_cur_amount",
            Side::Cr => "cr_cur_amount",
        }
    }
}

/// A part of the key of a [`GlTotalsBy`] member besides the organization, the account and the
/// month: a column of a side of the entry. The cost object and the set of dimensions of R are two
/// more variants with their columns; nothing else changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum KeyPart {
    /// The first subconto of the side's account.
    Sub1,
    /// The second subconto.
    Sub2,
    /// The third subconto.
    Sub3,
    /// The currency of the side. A member keyed by it also folds the currency amount (a sum of one
    /// currency; without the currency in the key it would add up different ones).
    Currency,
    /// The corresponding account: the account of the other side of the entry (empty for a
    /// single-sided entry).
    Corr,
    /// The cost object of the side (`dr_carrier` / `cr_carrier`, R).
    CostObject,
    /// The key of the side's set of dimensions (`dr_dims` / `cr_dims`, R): a column of a fold only.
    /// A reader expands it to the values of the types inside the core and never hands it out.
    Dims,
}

impl KeyPart {
    /// Every part, in the order of [`GlSide::parts`].
    pub const ALL: [KeyPart; 7] = [
        KeyPart::Sub1,
        KeyPart::Sub2,
        KeyPart::Sub3,
        KeyPart::Currency,
        KeyPart::Corr,
        KeyPart::CostObject,
        KeyPart::Dims,
    ];

    /// The full detail of a side as the balance of an account expands it: the three subconto
    /// and the currency.
    pub const DETAIL: [KeyPart; 4] = [
        KeyPart::Sub1,
        KeyPart::Sub2,
        KeyPart::Sub3,
        KeyPart::Currency,
    ];

    /// The part's column in a table of totals.
    pub const fn column(self) -> &'static str {
        match self {
            KeyPart::Sub1 => "sub1",
            KeyPart::Sub2 => "sub2",
            KeyPart::Sub3 => "sub3",
            KeyPart::Currency => "currency",
            KeyPart::Corr => "corr",
            KeyPart::CostObject => "carrier",
            KeyPart::Dims => "dims",
        }
    }

    /// The column of a side's part in `led_core_gl_entries`.
    pub const fn entry_column(self, side: Side) -> &'static str {
        match (self, side) {
            (KeyPart::Sub1, Side::Dr) => "dr_sub1",
            (KeyPart::Sub1, Side::Cr) => "cr_sub1",
            (KeyPart::Sub2, Side::Dr) => "dr_sub2",
            (KeyPart::Sub2, Side::Cr) => "cr_sub2",
            (KeyPart::Sub3, Side::Dr) => "dr_sub3",
            (KeyPart::Sub3, Side::Cr) => "cr_sub3",
            (KeyPart::Currency, Side::Dr) => "dr_currency",
            (KeyPart::Currency, Side::Cr) => "cr_currency",
            (KeyPart::Corr, Side::Dr) => "cr_account",
            (KeyPart::Corr, Side::Cr) => "dr_account",
            (KeyPart::CostObject, Side::Dr) => "dr_carrier",
            (KeyPart::CostObject, Side::Cr) => "cr_carrier",
            (KeyPart::Dims, Side::Dr) => "dr_dims",
            (KeyPart::Dims, Side::Cr) => "cr_dims",
        }
    }

    /// Whether the part is of the analytics R: a member keyed by it keeps only the sides that
    /// carry a cost object or a set (or an internal turnover of an allocation).
    const fn is_analytics(self) -> bool {
        matches!(self, KeyPart::CostObject | KeyPart::Dims)
    }

    /// The position of the part in [`KeyPart::ALL`] and in the parts of a side.
    const fn index(self) -> usize {
        match self {
            KeyPart::Sub1 => 0,
            KeyPart::Sub2 => 1,
            KeyPart::Sub3 => 2,
            KeyPart::Currency => 3,
            KeyPart::Corr => 4,
            KeyPart::CostObject => 5,
            KeyPart::Dims => 6,
        }
    }

    /// The value of a side's part in a stored entry; the empty text if there is none.
    fn of_row(self, row: &super::columns::GlEntryRow<'_>, side: Side) -> String {
        let value = match (self, side) {
            (KeyPart::Sub1, Side::Dr) => row.dr_sub1.map(str::to_string),
            (KeyPart::Sub1, Side::Cr) => row.cr_sub1.map(str::to_string),
            (KeyPart::Sub2, Side::Dr) => row.dr_sub2.map(str::to_string),
            (KeyPart::Sub2, Side::Cr) => row.cr_sub2.map(str::to_string),
            (KeyPart::Sub3, Side::Dr) => row.dr_sub3.map(str::to_string),
            (KeyPart::Sub3, Side::Cr) => row.cr_sub3.map(str::to_string),
            (KeyPart::Currency, Side::Dr) => row.dr_currency.map(|c| c.as_str().to_string()),
            (KeyPart::Currency, Side::Cr) => row.cr_currency.map(|c| c.as_str().to_string()),
            (KeyPart::Corr, Side::Dr) => row.cr_account.map(str::to_string),
            (KeyPart::Corr, Side::Cr) => row.dr_account.map(str::to_string),
            (KeyPart::CostObject, Side::Dr) => row.dr_carrier.map(|c| c.to_string()),
            (KeyPart::CostObject, Side::Cr) => row.cr_carrier.map(|c| c.to_string()),
            (KeyPart::Dims, Side::Dr) => row.dr_dims.map(|d| d.text()),
            (KeyPart::Dims, Side::Cr) => row.cr_dims.map(|d| d.text()),
        };
        // saturate: a part the side lacks is the empty text of the key — the full fold's
        // COALESCE(part, '')
        value.unwrap_or_default()
    }
}

/// A member of the family of GL totals by an analytics key: one fold, one rebuild, one check for
/// every member. A **monthly** member keeps the turnovers of each month,
/// `dr_amount, cr_amount, dr_qty, cr_qty`. A **balance** member keeps the net balance of all the
/// books by its key, `net_amount, net_qty` (and `net_cur`, the currency amount, when the currency
/// is part of the key). Only the keys with a non-zero balance have a row, so the balance «now» of
/// the open objects of an account is read from them alone, however many years the books cover. The
/// balance at a moment is that balance less the turnovers after the moment.
#[derive(Debug, Clone, Copy)]
pub struct GlTotalsBy {
    /// The key parts after the account (empty means by account).
    pub key: &'static [KeyPart],
    /// Whether the month is a part of the key (the turnovers by month) or not (the balance).
    pub by_month: bool,
    /// The key parts after the month: a reader of a range of months of an account gets them all
    /// with one range of the index (the corresponding accounts of a year's turnovers).
    pub tail: &'static [KeyPart],
    /// Whether the internal turnovers of an allocation (`EntryKind::Allocation`) are also folded
    /// separately, as `alloc_dr, alloc_cr` after the turnovers (monthly members only), so that a
    /// report can exclude them from an account's turnovers without reading the entries.
    pub allocation: bool,
}

/// The values of a monthly [`GlTotalsBy`] member.
const GL_VALUES: [&str; 4] = ["dr_amount", "cr_amount", "dr_qty", "cr_qty"];
/// The values of a balance [`GlTotalsBy`] member.
const GL_BALANCE_VALUES: [&str; 2] = ["net_amount", "net_qty"];
/// The value of a member of the balance keyed by the currency: the net currency amount.
const GL_BALANCE_CUR: &str = "net_cur";
/// The values of a member by month that folds the internal turnovers of an allocation apart.
const GL_ALLOC_VALUES: [&str; 2] = ["alloc_dr", "alloc_cr"];

impl GlTotalsBy {
    fn key_columns(&self) -> Vec<&'static str> {
        let mut out = vec![ORG, "account"];
        out.extend(self.key.iter().map(|p| p.column()));
        if self.by_month {
            out.push(PERIOD);
        }
        out.extend(self.tail.iter().map(|p| p.column()));
        out
    }

    /// Whether the currency amount is folded: the currency is a part of the key of a balance.
    fn folds_cur(&self) -> bool {
        !self.by_month && self.key.contains(&KeyPart::Currency)
    }

    /// Whether the member keeps only the sides of analytics R (its key includes the cost object or
    /// the set): a side that has neither and is not an internal turnover gets no row.
    fn analytics_only(&self) -> bool {
        self.key.iter().chain(self.tail).any(|p| p.is_analytics())
    }

    fn value_columns(&self) -> Vec<&'static str> {
        if self.by_month {
            let mut out = GL_VALUES.to_vec();
            if self.allocation {
                out.extend(GL_ALLOC_VALUES);
            }
            out
        } else {
            let mut out = GL_BALANCE_VALUES.to_vec();
            if self.folds_cur() {
                out.push(GL_BALANCE_CUR);
            }
            out
        }
    }

    /// The fold of one side: its rows for the organizations that `org` selects (`1` or
    /// `org_id = ?1`), with a key part that the side lacks as the empty text.
    fn side_select(&self, side: Side, org: &'static str) -> Sql {
        let mut parts = vec![
            Sql::lit("SELECT org_id, substr(date, 1, 7) AS period, "),
            Sql::lit(side.account()),
            Sql::lit(" AS account"),
        ];
        for p in self.key.iter().chain(self.tail) {
            parts.extend([
                Sql::lit(", COALESCE("),
                Sql::lit(p.entry_column(side)),
                Sql::lit(", '') AS "),
                Sql::lit(p.column()),
            ]);
        }
        parts.push(Sql::lit(match side {
            Side::Dr => {
                ", amount AS dr, 0 AS cr, COALESCE(dr_qty, 0) AS dq, 0 AS cq, \
                 COALESCE(dr_cur_amount, 0) AS dc, 0 AS cc"
            }
            Side::Cr => {
                ", 0 AS dr, amount AS cr, 0 AS dq, COALESCE(cr_qty, 0) AS cq, \
                 0 AS dc, COALESCE(cr_cur_amount, 0) AS cc"
            }
        }));
        let alloc = sql::code_lit(super::gl::EntryKind::Allocation.code());
        if self.allocation {
            parts.extend([
                Sql::lit(", CASE WHEN entry_kind = "),
                alloc.clone(),
                Sql::lit(" THEN 1 ELSE 0 END AS ek"),
            ]);
        }
        parts.extend([
            Sql::lit(" FROM "),
            Sql::lit(super::super::storage::tables::GL_ENTRIES.name()),
            Sql::lit(" WHERE "),
            Sql::lit(side.account()),
            Sql::lit(" IS NOT NULL AND "),
            Sql::lit(side.account()),
            Sql::lit(" <> '' AND "),
            Sql::lit(org),
        ]);
        if self.analytics_only() {
            parts.extend([
                Sql::lit(" AND ("),
                Sql::lit(KeyPart::CostObject.entry_column(side)),
                Sql::lit(" IS NOT NULL OR "),
                Sql::lit(KeyPart::Dims.entry_column(side)),
                Sql::lit(" IS NOT NULL OR entry_kind = "),
                alloc,
                Sql::lit(")"),
            ]);
        }
        Sql::join(parts, "")
    }

    fn select(&self, org: &'static str) -> Sql {
        let key = list(&self.key_columns());
        let head = if self.by_month && self.allocation {
            Sql::lit(
                ", SUM(dr) AS dr_amount, SUM(cr) AS cr_amount, SUM(dq) AS dr_qty, \
                 SUM(cq) AS cr_qty, SUM(ek * dr) AS alloc_dr, SUM(ek * cr) AS alloc_cr FROM (",
            )
        } else if self.by_month {
            Sql::lit(
                ", SUM(dr) AS dr_amount, SUM(cr) AS cr_amount, SUM(dq) AS dr_qty, \
                 SUM(cq) AS cr_qty FROM (",
            )
        } else if self.folds_cur() {
            Sql::lit(
                ", SUM(dr - cr) AS net_amount, SUM(dq - cq) AS net_qty, SUM(dc - cc) AS net_cur \
                 FROM (",
            )
        } else {
            Sql::lit(", SUM(dr - cr) AS net_amount, SUM(dq - cq) AS net_qty FROM (")
        };
        Sql::join(
            [
                Sql::lit("SELECT "),
                key.clone(),
                head,
                self.side_select(Side::Dr, org),
                Sql::lit(" UNION ALL "),
                self.side_select(Side::Cr, org),
                Sql::lit(") GROUP BY "),
                key,
            ],
            "",
        )
    }

    /// The key and values of a side in this member; `None` if the side does not belong to the
    /// member (a member of analytics R and a side without a cost object or a set).
    fn project(&self, s: &GlSide) -> Option<(Vec<KeyVal>, Vec<i64>)> {
        if self.analytics_only()
            && !s.alloc
            && s.parts[KeyPart::CostObject.index()].is_empty()
            && s.parts[KeyPart::Dims.index()].is_empty()
        {
            return None;
        }
        let mut key = vec![
            KeyVal::Text(s.org.to_string()),
            KeyVal::Text(s.account.clone()),
        ];
        for p in self.key {
            key.push(KeyVal::Text(s.parts[p.index()].clone()));
        }
        let [d, c, dq, cq, dc, cc] = s.values;
        if !self.by_month {
            let mut values = vec![d - c, dq - cq];
            if self.folds_cur() {
                values.push(dc - cc);
            }
            return Some((key, values));
        }
        key.push(KeyVal::Text(s.period.clone()));
        for p in self.tail {
            key.push(KeyVal::Text(s.parts[p.index()].clone()));
        }
        let mut values = vec![d, c, dq, cq];
        if self.allocation {
            let (ad, ac) = if s.alloc { (d, c) } else { (0, 0) };
            values.extend([ad, ac]);
        }
        Some((key, values))
    }
}

/// A member of the family of register net resources.
#[derive(Debug, Clone, Copy)]
pub struct RegTotalsBy {
    /// One register; `None` covers every register, with the register code as a key column.
    pub register: Option<&'static str>,
    /// The key dimensions, by number (`1` is `d1`), in this order.
    pub dims: &'static [usize],
    /// Whether the sign of the movement is part of the key (`sign`: `1` is a receipt and `-1` an
    /// expense of a balance register, an increase and a decrease of a turnover one), for a reader
    /// that counts the two separately (the decreasing adjustments of VAT go by their registration).
    pub by_sign: bool,
    /// The folded resources, by number (`1` is `r1`).
    pub resources: &'static [usize],
    /// Whether the month is part of the key (net resources by month) or not (the balance «now» of
    /// the keys that have one; a key that nets to zero has no row).
    pub by_month: bool,
}

impl RegTotalsBy {
    /// The dimension numbers of the key (1-based).
    pub fn dim_numbers(&self) -> Vec<usize> {
        self.dims.to_vec()
    }

    /// The numbers of the folded resources (1-based).
    pub fn resource_numbers(&self) -> Vec<usize> {
        self.resources.to_vec()
    }

    fn key_columns(&self) -> Vec<&'static str> {
        let dims = reg_dimensions();
        let mut out = Vec::new();
        if self.register.is_none() {
            out.push("register");
        }
        out.push(ORG);
        out.extend(self.dim_numbers().into_iter().map(|n| dims[n - 1]));
        if self.by_sign {
            out.push("sign");
        }
        if self.by_month {
            out.push(PERIOD);
        }
        out
    }

    fn value_columns(&self) -> Vec<&'static str> {
        let res = reg_resources();
        self.resource_numbers()
            .into_iter()
            .map(|n| res[n - 1])
            .collect()
    }

    fn select(&self, org: &'static str) -> Sql {
        let dims = reg_dimensions();
        let mut out = vec![Sql::lit("SELECT ")];
        let mut group: Vec<Sql> = Vec::new();
        if self.register.is_none() {
            out.push(Sql::lit("register, "));
            group.push(Sql::lit("register"));
        }
        out.push(Sql::lit("org_id"));
        group.push(Sql::lit("org_id"));
        for n in self.dim_numbers() {
            let d = dims[n - 1];
            let coalesced = Sql::join([Sql::lit("COALESCE("), Sql::lit(d), Sql::lit(", '')")], "");
            out.extend([
                Sql::lit(", "),
                coalesced.clone(),
                Sql::lit(" AS "),
                Sql::lit(d),
            ]);
            group.push(coalesced);
        }
        if self.by_sign {
            out.push(Sql::lit(", sign"));
            group.push(Sql::lit("sign"));
        }
        if self.by_month {
            out.push(Sql::lit(", substr(date, 1, 7) AS period"));
            group.push(Sql::lit("substr(date, 1, 7)"));
        }
        for r in self.value_columns() {
            out.extend([
                Sql::lit(", SUM(sign * "),
                Sql::lit(r),
                Sql::lit(") AS "),
                Sql::lit(r),
            ]);
        }
        out.extend([
            Sql::lit(" FROM "),
            Sql::lit(super::super::storage::tables::REG_MOVEMENTS.name()),
            Sql::lit(" WHERE "),
            Sql::lit(org),
        ]);
        if let Some(code) = self.register {
            out.extend([Sql::lit(" AND register = "), sql::code_lit(code)]);
        }
        out.extend([Sql::lit(" GROUP BY "), Sql::join(group, ", ")]);
        Sql::join(out, "")
    }

    fn project(&self, m: &RegRow) -> Option<(Vec<KeyVal>, Vec<i64>)> {
        if let Some(code) = self.register
            && code != m.register
        {
            return None;
        }
        let mut key = Vec::new();
        if self.register.is_none() {
            key.push(KeyVal::Text(m.register.clone()));
        }
        key.push(KeyVal::Text(m.org.to_string()));
        for n in self.dim_numbers() {
            key.push(KeyVal::Text(m.dims[n - 1].clone()));
        }
        if self.by_sign {
            key.push(KeyVal::Int(m.sign));
        }
        if self.by_month {
            key.push(KeyVal::Text(m.period.clone()));
        }
        let values = self
            .resource_numbers()
            .into_iter()
            .map(|n| m.values[n - 1])
            .collect();
        Some((key, values))
    }
}

/// The movement columns named `<letter><number>` (`d` for dimensions, `r` for resources), in
/// declaration order ([`super::columns::RegMovementRow`]).
fn reg_columns(letter: char) -> Vec<&'static str> {
    use crate::typed::BookColumns;
    super::columns::RegMovementRow::COLUMNS
        .iter()
        .map(|c| c.name)
        .filter(|n| {
            n.strip_prefix(letter)
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        })
        .collect()
}

/// The dimensions `d<N>` of the movements.
pub fn reg_dimensions() -> Vec<&'static str> {
    reg_columns('d')
}

/// The resources `r<N>` of the movements.
pub fn reg_resources() -> Vec<&'static str> {
    reg_columns('r')
}

/// A fold of the books by a key: a member of one of the two families. Its table, full fold, delta
/// projection and check all follow from it.
#[derive(Debug, Clone, Copy)]
pub enum Fold {
    Gl(GlTotalsBy),
    Reg(RegTotalsBy),
    /// The documents by organization and type ([`DocCountsBy`]).
    Docs(DocCountsBy),
}

/// The number of an organization's documents by type (`drv_core_doc_counts`): `docs` counts every
/// stored document, `deleted` those marked for deletion. The exact total of a journal filtered only
/// by organization and types is then a sum of a few rows, not a count of every document on each
/// call. The document writer notes the deltas ([`DocCount`]) in the statement that writes the row.
#[derive(Debug, Clone, Copy)]
pub struct DocCountsBy;

impl DocCountsBy {
    fn key_columns(&self) -> Vec<&'static str> {
        vec![ORG, "type"]
    }

    fn value_columns(&self) -> Vec<&'static str> {
        vec!["docs", "deleted"]
    }

    fn select(&self, org: &'static str) -> Sql {
        Sql::join(
            [
                Sql::lit(
                    "SELECT org_id, type, COUNT(*) AS docs, SUM(deletion_mark) AS deleted FROM ",
                ),
                Sql::lit(super::super::storage::tables::DOCUMENTS.name()),
                Sql::lit(" WHERE "),
                Sql::lit(org),
                Sql::lit(" GROUP BY org_id, type"),
            ],
            "",
        )
    }

    fn project(&self, d: &DocCount) -> (Vec<KeyVal>, Vec<i64>) {
        (
            vec![
                KeyVal::Text(d.org.to_string()),
                KeyVal::Text(d.doc_type.clone()),
            ],
            vec![d.docs, d.deleted],
        )
    }
}

/// A document written (`docs: 1`), moved out of its organization (`docs: -1`) or marked for
/// deletion (`deleted: ±1`), as [`DocCountsBy`] reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct DocCount {
    pub(crate) org: Id,
    pub(crate) doc_type: String,
    pub(crate) docs: i64,
    pub(crate) deleted: i64,
}

impl Fold {
    /// The key columns, in the order of the table and of [`Fold::select`].
    pub fn key(&self) -> Vec<&'static str> {
        match self {
            Fold::Gl(g) => g.key_columns(),
            Fold::Reg(r) => r.key_columns(),
            Fold::Docs(d) => d.key_columns(),
        }
    }

    /// The folded values, in the order of the table after the key.
    pub fn values(&self) -> Vec<&'static str> {
        match self {
            Fold::Gl(g) => g.value_columns(),
            Fold::Reg(r) => r.value_columns(),
            Fold::Docs(d) => d.value_columns(),
        }
    }

    /// The fold: `SELECT <key>, <values> FROM <the books> WHERE <org> … GROUP BY <key>`, with each
    /// output column named after its table column. `org` is the condition on the organization of
    /// the book rows: `1` for every organization, `org_id = ?1` for one.
    pub fn select(&self, org: &'static str) -> Sql {
        match self {
            Fold::Gl(g) => g.select(org),
            Fold::Reg(r) => r.select(org),
            Fold::Docs(d) => d.select(org),
        }
    }

    /// How the table `table` declared for the fold (`table!`, the single source of the schema)
    /// differs from what the fold writes. Its columns must be the key, `TEXT NOT NULL` (`sign` is
    /// `INTEGER NOT NULL`), then the values, `BIGINT NOT NULL DEFAULT 0`. Its primary key must be
    /// the key of the fold (organization, account or register and dimensions, then the month and
    /// the parts read by a range of months, [`GlTotalsBy::tail`], so a reader of one key reads its
    /// months with one range of the index), without rowid. `None` if the table matches the fold.
    pub fn table_mismatch(&self, table: Table) -> Option<String> {
        use store::table::{Column, DefaultValue, Type};
        let key = self.key();
        let mut wanted: Vec<Column> = key
            .iter()
            .map(|k| {
                Column::new(
                    k,
                    if *k == "sign" {
                        Type::Integer
                    } else {
                        Type::Text
                    },
                )
            })
            .collect();
        wanted.extend(
            self.values()
                .into_iter()
                .map(|v| Column::new(v, Type::BigInt).default(DefaultValue::Lit("0"))),
        );
        let shape = table.shape();
        let mut out = Vec::new();
        if shape.columns != wanted.as_slice() {
            out.push(format!(
                "стовпці {:?}, а згортка пише {:?}",
                shape.columns.iter().map(|c| c.name()).collect::<Vec<_>>(),
                wanted.iter().map(|c| c.name()).collect::<Vec<_>>()
            ));
        }
        if shape.primary_key != key.as_slice() {
            out.push(format!(
                "первинний ключ {:?}, а ключ згортки {:?}",
                shape.primary_key, key
            ));
        }
        if !shape.without_rowid {
            out.push("без WITHOUT ROWID".to_string());
        }
        (!out.is_empty()).then(|| format!("{}: {}", table.name(), out.join("; ")))
    }

    /// The key and values that a book row adds to this fold; `None` if the row does not belong to
    /// it.
    pub(super) fn project(&self, d: &TotalDelta) -> Option<(Vec<KeyVal>, Vec<i64>)> {
        match (self, d) {
            (Fold::Gl(g), TotalDelta::Gl(s)) => g.project(s),
            (Fold::Reg(r), TotalDelta::Reg(m)) => r.project(m),
            (Fold::Docs(c), TotalDelta::Doc(d)) => Some(c.project(d)),
            _ => None,
        }
    }
}

/// A value in a fold key.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum KeyVal {
    Text(String),
    Int(i64),
}

impl rusqlite::ToSql for KeyVal {
    fn to_sql(&self) -> rusqlite::Result<ToSqlOutput<'_>> {
        Ok(match self {
            KeyVal::Text(s) => ToSqlOutput::from(s.as_str()),
            KeyVal::Int(n) => ToSqlOutput::Owned(Value::Integer(*n)),
        })
    }
}

/// A side of a GL entry as the [`GlTotalsBy`] folds read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct GlSide {
    pub(crate) org: Id,
    pub(crate) period: String,
    pub(crate) account: String,
    pub(crate) side: Side,
    /// The parts of the key, by [`KeyPart::ALL`], the empty text for one the side lacks.
    pub(crate) parts: [String; KeyPart::ALL.len()],
    /// `[debit amount, credit amount, debit qty, credit qty, debit currency amount, credit
    /// currency amount]`.
    pub(crate) values: [i64; 6],
    /// The entry is an internal turnover of an allocation (`EntryKind::Allocation`).
    pub(crate) alloc: bool,
}

/// A register movement as the [`RegTotalsBy`] folds read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RegRow {
    pub(crate) register: String,
    pub(crate) org: Id,
    pub(crate) period: String,
    pub(crate) sign: i64,
    pub(crate) dims: [String; 6],
    /// The net (`sign × r`) resources.
    pub(crate) values: [i64; 4],
}

/// A row of the books added (or, with the values negated, deleted) in a transaction.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum TotalDelta {
    Gl(GlSide),
    Reg(RegRow),
    Doc(DocCount),
}

/// `YYYY-MM` of a `YYYY-MM-DD` date.
pub(crate) fn period_of(date: chrono::NaiveDate) -> String {
    use chrono::Datelike;
    format!("{:04}-{:02}", date.year(), date.month())
}

/// The six dimensions of a register row with `''` for an empty one.
pub(crate) fn dims6(dims: &[Option<String>]) -> [String; 6] {
    let mut out: [String; 6] = Default::default();
    for (i, d) in dims.iter().take(6).enumerate() {
        out[i] = d.clone().unwrap_or_default();
    }
    out
}

/// The sides of a GL entry as stored, with `factor` `1` (written) or `-1` (deleted).
pub(crate) fn gl_sides(row: &super::columns::GlEntryRow<'_>, factor: i64) -> Vec<GlSide> {
    let mut out = Vec::with_capacity(2);
    for side in Side::BOTH {
        let (account, qty, cur) = match side {
            Side::Dr => (row.dr_account, row.dr_qty, row.dr_cur_amount),
            Side::Cr => (row.cr_account, row.cr_qty, row.cr_cur_amount),
        };
        let Some(account) = account.filter(|a| !a.is_empty()) else {
            continue;
        };
        let amount = row.amount * factor;
        // saturate: a side without a quantity (NULL) adds none — the full fold's COALESCE(qty, 0)
        let qty = qty.unwrap_or(0) * factor;
        // saturate: a side without a currency amount (NULL) adds none — COALESCE(cur, 0)
        let cur = cur.unwrap_or(0) * factor;
        let values = match side {
            Side::Dr => [amount, 0, qty, 0, cur, 0],
            Side::Cr => [0, amount, 0, qty, 0, cur],
        };
        out.push(GlSide {
            org: row.org_id,
            period: period_of(row.date),
            account: account.to_string(),
            side,
            parts: KeyPart::ALL.map(|p| p.of_row(row, side)),
            values,
            alloc: row.entry_kind == Some(super::gl::EntryKind::Allocation),
        });
    }
    out
}

/// The columns that a deletion of entries reads back (`RETURNING`) for the folds: the organization,
/// date, amount, entry kind and, for each side, the account, quantity, currency amount and every
/// [`KeyPart`]. [`gl_sides_deleted`] reads them.
pub(crate) fn gl_returning() -> Sql {
    let mut cols = vec!["org_id", "date", "amount", "entry_kind"];
    for side in Side::BOTH {
        cols.push(side.account());
        cols.push(side.qty());
        cols.push(side.cur());
        cols.extend(KeyPart::ALL.iter().map(|p| p.entry_column(side)));
    }
    list(&cols)
}

/// Columns written in the code as a list `a, b, c`.
fn list(cols: &[&'static str]) -> Sql {
    Sql::join(cols.iter().map(|c| Sql::lit(c)), ", ")
}

/// The sides of a deleted entry, its values negated, from a row of [`gl_returning`].
pub(crate) fn gl_sides_deleted(r: &rusqlite::Row<'_>) -> rusqlite::Result<Vec<GlSide>> {
    let org: Id = r.get(0)?;
    let date: chrono::NaiveDate = r.get(1)?;
    let amount: i64 = r.get(2)?;
    let alloc =
        r.get::<_, Option<String>>(3)?.as_deref() == Some(super::gl::EntryKind::Allocation.code());
    let mut out = Vec::with_capacity(2);
    let mut at = 4;
    for side in Side::BOTH {
        let account: Option<String> = r.get(at)?;
        let qty: Option<i64> = r.get(at + 1)?;
        let cur: Option<i64> = r.get(at + 2)?;
        let mut parts: [String; KeyPart::ALL.len()] = Default::default();
        for (i, slot) in parts.iter_mut().enumerate() {
            // saturate: a part the side lacks is the empty text of the key, as in `of_row`
            *slot = r.get::<_, Option<String>>(at + 3 + i)?.unwrap_or_default();
        }
        at += 3 + KeyPart::ALL.len();
        let Some(account) = account.filter(|a| !a.is_empty()) else {
            continue;
        };
        // saturate: a side without a quantity (NULL) took none — the full fold's COALESCE(qty, 0)
        let qty = -qty.unwrap_or(0);
        // saturate: the same for the currency amount — COALESCE(cur, 0)
        let cur = -cur.unwrap_or(0);
        out.push(GlSide {
            org,
            period: period_of(date),
            account,
            side,
            parts,
            values: match side {
                Side::Dr => [-amount, 0, qty, 0, cur, 0],
                Side::Cr => [0, -amount, 0, qty, 0, cur],
            },
            alloc,
        });
    }
    Ok(out)
}

/// How many keys one upsert statement carries.
const CHUNK: usize = 64;

impl WriteCtx<'_> {
    /// Adds a book row to the folds through the buffer of the connection ([`super::folds`]), which
    /// every fold reader flushes first.
    pub(crate) fn note_total(&mut self, delta: TotalDelta) {
        super::folds::note(self.conn(), self.app(), &delta);
    }
}

/// Adds `sums` to the table of a fold, one upsert per key, and deletes the keys that net to zero,
/// so the rows are those of the full fold regardless of the write history. The upsert reports
/// whether each row it wrote is now zero, so the deletion runs only for a chunk that zeroed a key.
/// The fold buffer goes into the tables after every posting ([`super::folds`]), and a statement
/// prepared for nothing costs CPU on every posting (in the seeding of the demo bases, deleting on
/// every flush would be half of the preparations the buffer adds).
pub(super) fn upsert(
    conn: &Connection,
    table: Table,
    fold: &Fold,
    sums: BTreeMap<Vec<KeyVal>, Vec<i64>>,
) -> Result<()> {
    let key = fold.key();
    let values = fold.values();
    let cols: Vec<&'static str> = key.iter().chain(&values).copied().collect();
    let placeholders = |n: usize| {
        Sql::join(
            [
                Sql::lit("("),
                Sql::join(std::iter::repeat_n(Sql::lit("?"), n), ","),
                Sql::lit(")"),
            ],
            "",
        )
    };
    let set = Sql::join(
        values.iter().map(|&v| {
            Sql::join(
                [
                    Sql::lit(v),
                    Sql::lit(" = "),
                    Sql::lit(v),
                    Sql::lit(" + excluded."),
                    Sql::lit(v),
                ],
                "",
            )
        }),
        ", ",
    );
    let zero = Sql::join(
        values
            .iter()
            .map(|&v| Sql::join([Sql::lit(v), Sql::lit(" = 0")], "")),
        " AND ",
    );
    let sums: Vec<_> = sums.into_iter().collect();
    for chunk in sums.chunks(CHUNK) {
        let mut params: Vec<&dyn rusqlite::ToSql> = Vec::new();
        for (k, v) in chunk {
            params.extend(k.iter().map(|x| -> &dyn rusqlite::ToSql { x }));
            params.extend(v.iter().map(|x| -> &dyn rusqlite::ToSql { x }));
        }
        let rows = Sql::join(
            std::iter::repeat_n(placeholders(cols.len()), chunk.len()),
            ",",
        );
        let sql = format!(
            "INSERT INTO {t}({c}) VALUES {rows} ON CONFLICT({k}) DO UPDATE SET {set} \
             RETURNING {zero}",
            t = sql::table(table.name()),
            c = list(&cols).sql_text(),
            rows = rows.sql_text(),
            k = list(&key).sql_text(),
            set = set.sql_text(),
            zero = zero.sql_text(),
        );
        let zeroed = crate::platform::write_guard::platform_write(|| -> rusqlite::Result<bool> {
            let mut stmt = conn.prepare(&sql)?;
            let mut rows = stmt.query(params.as_slice())?;
            let mut any = false;
            while let Some(r) = rows.next()? {
                any |= r.get::<_, bool>(0)?;
            }
            Ok(any)
        })?;
        if !zeroed {
            continue;
        }
        let params: Vec<&dyn rusqlite::ToSql> = chunk
            .iter()
            .flat_map(|(k, _)| k.iter().map(|x| -> &dyn rusqlite::ToSql { x }))
            .collect();
        let keys = Sql::join(
            std::iter::repeat_n(placeholders(key.len()), chunk.len()),
            ",",
        );
        let sql = format!(
            "DELETE FROM {t} WHERE {zero} AND ({k}) IN (VALUES {keys})",
            t = sql::table(table.name()),
            zero = zero.sql_text(),
            k = list(&key).sql_text(),
            keys = keys.sql_text(),
        );
        execute(conn, &sql, &params)?;
    }
    Ok(())
}

/// One write statement of the platform (never cached: `write_guard`).
fn execute(conn: &Connection, sql: &str, params: &[&dyn rusqlite::ToSql]) -> Result<()> {
    crate::platform::write_guard::platform_write(|| conn.execute(sql, params))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    use kernel::{Amount, Moment, MomentBound};
    use proptest::prelude::*;

    use crate::platform::ledger::registers::{MovementQuery, Recorder, RegMovement};
    use crate::testing::TestApp;

    // The keys are ids: a stored reference dimension that is not an id means a damaged database.
    const VALUES: &[&str] = &[
        "",
        "00000000-0000-7000-8000-0000000000b1",
        "00000000-0000-7000-8000-0000000000b2",
    ];

    type Key = (chrono::NaiveDate, Vec<Option<String>>);

    /// The net resources by month end and key, as a comparison that sums movements sees them.
    fn by_month(
        rows: &[crate::platform::ledger::registers::StoredMovement],
    ) -> BTreeMap<Key, Vec<Amount>> {
        let mut out: BTreeMap<Key, Vec<Amount>> = BTreeMap::new();
        for m in rows {
            let end = kernel::Period::of(m.moment.date).last_day();
            let dims = m.row.dims.iter().map(|(_, v)| v.clone()).collect();
            let slot = out
                .entry((end, dims))
                .or_insert_with(|| vec![Amount::ZERO; 3]);
            for (i, r) in ["amount", "curAmount", "vatAmount"].iter().enumerate() {
                let v = m.row.amount(r).expect("a resource of the test register");
                slot[i] += if m.sign < 0 { -v } else { v };
            }
        }
        out.retain(|_, v| v.iter().any(|a| !a.is_zero()));
        out
    }

    proptest! {
        #![proptest_config(ProptestConfig { cases: 24, ..ProptestConfig::default() })]

        /// The net movements of a register by month and key from `drv_core_reg_totals` equal the sums of
        /// its movements (the fast path of the month-end mirrors), also after a recorder's rows
        /// are replaced and deleted.
        #[test]
        fn the_monthly_totals_equal_the_sums_of_the_movements(
            moves in prop::collection::vec(
                (0u32..100, any::<bool>(), 0usize..3, 0usize..3, 0usize..2, -500_000i64..500_000),
                1..40,
            ),
            through in 0u32..110,
        ) {
            let (mut t, org, recorders) = crate::platform::ledger::saldo::tests::stub_base(4);
            let start = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
            let write = |t: &mut TestApp, moves: &[(u32, bool, usize, usize, usize, i64)]| {
                t.write(|tx| {
                    for (i, (d, sign, cp, contract, side, amount)) in moves.iter().enumerate() {
                        let rec = Recorder {
                            id: recorders[i % recorders.len()],
                            org,
                            moment: Moment::new(start + chrono::Days::new(u64::from(*d)), i as i64 + 1),
                        };
                        let moment = rec.moment;
                        let m = RegMovement::new("settlements", if *sign { 1 } else { -1 })
                            .dim("counterparty", VALUES[*cp])
                            .dim("contract", VALUES[*contract])
                            .dim("side", ["CUSTOMER", "SUPPLIER"][*side])
                            .amount("amount", Amount::from_scaled(*amount))
                            .amount("vatAmount", Amount::from_scaled(amount / 6))
                            .at(moment);
                        tx.test_insert_movement(&rec, &crate::MovementSource::PRIMARY, &m)?;
                        // Balances of the accountable persons (`drv_core_accountable_balances`, a
                        // balance fold without the month): no demo database ends with an open
                        // advance, so its «incremental = full» is shown here.
                        let a = RegMovement::new(
                            crate::accounting::accountable::REGISTER,
                            if *sign { 1 } else { -1 },
                        )
                        .dim("employee", VALUES[*cp])
                        .amount("amount", Amount::from_scaled(*amount))
                        .at(moment);
                        tx.test_insert_movement(&rec, &crate::MovementSource::PRIMARY, &a)?;
                    }
                    Ok(())
                });
            };
            write(&mut t, &moves);
            // A recorder's rows deleted and the rest written once more.
            t.write(|tx| {
                tx.delete_movements(&recorders[0], None, None)?;
                Ok(())
            });
            write(&mut t, &moves[moves.len() / 2..]);
            // Incremental = full: every fold of the derived data equals the full fold of the books
            // after the writes, the deletions and the rewrites.
            let mismatches = t.read(|ctx| {
                let mut out = Vec::new();
                for d in ctx.app().derived() {
                    out.extend(crate::platform::storage::tiers::fold_mismatches(
                        &ctx.folds()?,
                        d.derived,
                        None,
                        (None, None),
                        10,
                    )?);
                }
                Ok(out)
            });
            prop_assert!(mismatches.is_empty(), "{mismatches:?}");
            // The balance of one key from the folds (whole months) plus the movements of the month
            // equals the one from every movement, both for a key and for a key narrowed by another
            // dimension.
            let at = MomentBound::Through(Moment::new(
                start + chrono::Days::new(u64::from(through)),
                20,
            ));
            for cp in ["00000000-0000-7000-8000-0000000000b1", "00000000-0000-7000-8000-0000000000b2"] {
                for key in [
                    crate::platform::ledger::registers::RegKey::of(cp),
                    crate::platform::ledger::registers::RegKey::of(cp).eq("side", "CUSTOMER"),
                ] {
                    // The scan reads the movements: it excludes a source that the database does not
                    // have, which the folds do not serve.
                    let (folds, scan) = t.read(|ctx| {
                        let every = crate::platform::ledger::registers::Exclude {
                            recorder: None,
                            sources: vec!["-".to_string()],
                        };
                        Ok((
                            ctx.key_balance_total("settlements", &org, at, &key)?,
                            ctx.key_balance_total_excluding("settlements", &org, at, &key, &every)?,
                        ))
                    });
                    prop_assert_eq!(folds, scan);
                    // Without one recorder (a document being posted reads its key without itself):
                    // the folds less the recorder's movements equal the scan without it, both in
                    // total and by a dimension.
                    let (folds, scan) = t.read(|ctx| without_recorder(ctx, &org, at, &key, recorders[1]));
                    prop_assert_eq!(folds, scan);
                }
            }
            let through = start + chrono::Days::new(u64::from(through));
            let end = kernel::Period::of(through).last_day();
            let (scan, totals) = t.read(|ctx| {
                let scan = ctx.movements(
                    &MovementQuery::new("settlements", org).through(MomentBound::end_of_day(end)),
                )?;
                Ok((scan, ctx.monthly_net_movements("settlements", &org, through)?))
            });
            prop_assert_eq!(by_month(&totals), by_month(&scan));
            // Inside a write transaction that wrote and deleted rows not sealed yet: the folds with
            // the buffer of the connection (the check of a closing step).
            let (scan, totals, without) = t.write(|tx| {
                tx.delete_movements(&recorders[1], None, None)?;
                let mut more = Vec::new();
                for (i, m) in moves.iter().enumerate().take(5) {
                    more.push((m.0 + 3, !m.1, m.2, (m.3 + 1) % 3, m.4, m.5 / 2 + i as i64));
                }
                for (i, (d, sign, cp, contract, side, amount)) in more.iter().enumerate() {
                    let rec = Recorder {
                        id: recorders[(i + 2) % recorders.len()],
                        org,
                        moment: Moment::new(start + chrono::Days::new(u64::from(*d)), 1_000 + i as i64),
                    };
                    let m = RegMovement::new("settlements", if *sign { 1 } else { -1 })
                        .dim("counterparty", VALUES[*cp])
                        .dim("contract", VALUES[*contract])
                        .dim("side", ["CUSTOMER", "SUPPLIER"][*side])
                        .amount("amount", Amount::from_scaled(*amount))
                        .amount("vatAmount", Amount::from_scaled(amount / 6))
                        .at(rec.moment);
                    tx.test_insert_movement(&rec, &crate::MovementSource::PRIMARY, &m)?;
                }
                let read = tx.read();
                let scan = read.movements(
                    &MovementQuery::new("settlements", org).through(MomentBound::end_of_day(end)),
                )?;
                // Takes the balance without a recorder that wrote rows not yet sealed, before the
                // seal. This also covers the recorder whose rows were deleted and partly written
                // again with another contract (`recorders[1]`: a repost that changes the key) and
                // the one whose rows are only sealed (`recorders[0]` with fewer than four new
                // rows).
                let mut without = Vec::new();
                for cp in ["00000000-0000-7000-8000-0000000000b1", "00000000-0000-7000-8000-0000000000b2"] {
                    let key = crate::platform::ledger::registers::RegKey::of(cp);
                    for r in recorders.iter().copied() {
                        without.push(without_recorder(&read, &org, at, &key, r)?);
                    }
                }
                Ok((scan, read.monthly_net_movements("settlements", &org, through)?, without))
            });
            prop_assert_eq!(by_month(&totals), by_month(&scan));
            for (folds, scan) in without {
                prop_assert_eq!(folds, scan);
            }
        }
    }

    /// A balance two ways: the total and by the contract.
    type Balances = (
        crate::platform::ledger::registers::RegRow,
        Vec<crate::platform::ledger::registers::RegRow>,
    );

    /// The balance of `key` at `at` without the movements of `recorder`, both as a posting reads it
    /// (the folds less the recorder's movements) and by scanning every movement (also excluding a
    /// source, which the folds do not serve), in total and by contract.
    fn without_recorder(
        ctx: &crate::ctx::ReadCtx<'_>,
        org: &Id,
        at: MomentBound,
        key: &crate::platform::ledger::registers::RegKey,
        recorder: Id,
    ) -> crate::Result<(Balances, Balances)> {
        use crate::platform::ledger::registers::Exclude;
        let own = Exclude::recorder(recorder);
        let scan = Exclude {
            recorder: Some(recorder),
            sources: vec!["-".to_string()],
        };
        let read = |e: &Exclude| -> crate::Result<_> {
            Ok((
                ctx.key_balance_total_excluding("settlements", org, at, key, e)?,
                ctx.key_balance_excluding("settlements", org, at, key, &["contract"], e)?,
            ))
        };
        Ok((read(&own)?, read(&scan)?))
    }

    /// The general ledger member that a `#[derive(Aggregate)]` declared.
    fn gl(f: Fold) -> GlTotalsBy {
        match f {
            Fold::Gl(g) => g,
            Fold::Reg(_) | Fold::Docs(_) => unreachable!("a fold of the general ledger"),
        }
    }

    use crate::platform::storage::tables::{
        GlBalanceRow, GlCorrTotalsRow, GlDetailBalanceRow, GlSub1TotalsRow, GlTotalsRow,
    };

    #[test]
    fn keys_of_the_totals() {
        let d = chrono::NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
        assert_eq!(period_of(d), "2026-03");
        let dims = dims6(&[Some("a".into()), None, Some("c".into())]);
        assert_eq!(dims, ["a", "", "c", "", "", ""].map(String::from));
    }

    #[test]
    fn a_member_of_the_gl_family_names_its_key_parts_by_the_sides() {
        let select = gl(GlSub1TotalsRow::FOLD).select("1").sql_text().to_string();
        for side in Side::BOTH {
            assert!(
                select.contains(KeyPart::Sub1.entry_column(side)),
                "{select}"
            );
        }
        assert_eq!(
            GlSub1TotalsRow::FOLD.key(),
            vec![ORG, "account", "sub1", PERIOD]
        );
        assert_eq!(GlTotalsRow::FOLD.key(), vec![ORG, "account", PERIOD]);
        assert_eq!(
            crate::platform::storage::tables::GL_SUB1_TOTALS
                .shape()
                .primary_key,
            ["org_id", "account", "sub1", "period"]
        );
        assert_eq!(
            GlSub1TotalsRow::FOLD.table_mismatch(crate::platform::storage::tables::GL_SUB1_TOTALS),
            None
        );
    }

    /// The full-detail balance keys every side, with a part the side lacks as the empty text, and
    /// folds the currency amount because the currency is in its key; the balance by account does
    /// not (it would add up different currencies).
    #[test]
    fn the_balance_by_detail_keys_every_side_by_its_full_detail() {
        let f = GlDetailBalanceRow::FOLD;
        assert_eq!(
            f.key(),
            vec![ORG, "account", "sub1", "sub2", "sub3", "currency"]
        );
        assert_eq!(f.values(), vec!["net_amount", "net_qty", "net_cur"]);
        assert_eq!(GlBalanceRow::FOLD.values(), vec!["net_amount", "net_qty"]);
        let select = f.select("1").sql_text().to_string();
        for side in Side::BOTH {
            for p in KeyPart::DETAIL {
                let part = format!("COALESCE({}, '') AS {}", p.entry_column(side), p.column());
                assert!(select.contains(&part), "{select}");
                assert!(
                    !select.contains(&format!("{} IS NOT NULL", p.entry_column(side))),
                    "{select}"
                );
            }
        }
        let side = GlSide {
            org: Id::new(),
            period: "2026-03".into(),
            account: "361".into(),
            side: Side::Cr,
            parts: [
                "k".into(),
                String::new(),
                String::new(),
                String::new(),
                "701".into(),
                String::new(),
                String::new(),
            ],
            values: [0, 500, 0, 2, 0, 7],
            alloc: false,
        };
        let (key, values) = gl(GlDetailBalanceRow::FOLD).project(&side).unwrap();
        assert_eq!(
            key[2..],
            [
                KeyVal::Text("k".into()),
                KeyVal::Text(String::new()),
                KeyVal::Text(String::new()),
                KeyVal::Text(String::new())
            ]
        );
        assert_eq!(values, vec![-500, -2, -7]);
        assert_eq!(
            gl(GlBalanceRow::FOLD).project(&side).unwrap().1,
            vec![-500, -2]
        );
        // The turnovers by the corresponding account: the month before it in the key.
        let corr = GlCorrTotalsRow::FOLD;
        assert_eq!(corr.key(), vec![ORG, "account", PERIOD, "corr"]);
        let (key, values) = gl(GlCorrTotalsRow::FOLD).project(&side).unwrap();
        assert_eq!(
            key[2..],
            [KeyVal::Text("2026-03".into()), KeyVal::Text("701".into())]
        );
        assert_eq!(values, vec![0, 500, 0, 2]);
        let select = corr.select("1").sql_text().to_string();
        assert!(
            select.contains("COALESCE(cr_account, '') AS corr"),
            "{select}"
        );
        assert!(
            select.contains("COALESCE(dr_account, '') AS corr"),
            "{select}"
        );
    }

    #[test]
    fn a_member_of_one_register_folds_its_dimensions_and_the_sign() {
        let m = RegTotalsBy {
            register: Some("vat.invoices"),
            dims: &[3, 5],
            by_sign: true,
            resources: &[1],
            by_month: true,
        };
        let f = Fold::Reg(m);
        assert_eq!(f.key(), vec![ORG, "d3", "d5", "sign", PERIOD]);
        assert_eq!(f.values(), vec!["r1"]);
        let select = f.select("1").sql_text().to_string();
        assert!(select.contains("register = 'vat.invoices'"), "{select}");
        assert!(
            select.contains("GROUP BY org_id, COALESCE(d3, ''), COALESCE(d5, ''), sign"),
            "{select}"
        );
    }
}
