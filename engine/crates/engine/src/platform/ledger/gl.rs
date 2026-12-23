//! General ledger: double entries (`led_core_gl_entries`) and account virtual tables.
//!
//! Queries by an account include all its sub-accounts (`"36"` → 361, 362, 363), resolved by the
//! `parent_code` tree. Balances are presented by account kind: active and passive accounts are
//! collapsed (net on the debit side when positive, on the credit side when negative);
//! active-passive accounts are *expanded* by the full subconto (and currency) detail, so a
//! debtor and a creditor of the same account appear on different sides.

use std::collections::{BTreeMap, HashSet};

use chrono::NaiveDate;
use kernel::{Amount, CurAmount, Currency, Id, Moment, MomentBound, Qty};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::analytics::DimSetKey;
use crate::platform::integrity::LockedRow;
use crate::platform::ledger::accounts::{AccountKind, Chart};
use crate::platform::ledger::columns::{BookColumns, GlEntryRow};
use crate::platform::ledger::registers::{Periodicity, Recorder, SqlParams};
use crate::platform::ledger::source::MovementSource;
use crate::platform::sql;
use crate::platform::typed::Account;
use crate::typed::{AnyDocRef, AnyItemRef};

pub use super::carried::{
    CarriedDims, CarriedSide, SideBalanceRow, SideRead, allocate_table_regulated, regulated_groups,
    split_by_rows, split_regulated, split_regulated_by,
};

/// A double entry produced by posting.
///
/// The accounts on its sides are [`Account`]s, made with the typed entry of the chart
/// ([`acc::entry`](crate::acc::entry) with constants, [`Side::by_kind`](crate::acc::Side::by_kind)
/// for an account read from data) or with [`GlEntry::between`] from two accounts. The JSON and the
/// columns keep the account code.
///
/// ```
/// use engine::gl::GlEntry;
/// use kernel::{Amount, Id};
/// let (cp, contract) = (Id::new(), Id::new());
/// let e = GlEntry::new("361", "702", Amount::from_int(1200))
///     .dr_subs([cp, contract])
///     .content("Реалізація товарів");
/// assert_eq!(e.dr_sub[1].as_deref(), Some(contract.to_string().as_str()));
/// ```
///
/// A side on a currency account carries its amount in the currency ([`GlEntry::dr_cur`]): a
/// [`CurAmount`], so the currency never parts from its amount. JSON keeps the keys `drCurrency`,
/// `drCurAmount`, `crCurrency`, `crCurAmount` (`null` without a currency).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GlEntry {
    /// Debit account (empty only for a credit-only off-balance entry).
    pub dr: Account,
    /// Credit account (empty only for a debit-only off-balance entry).
    pub cr: Account,
    pub amount: Amount,
    pub dr_sub: [Option<String>; 3],
    pub cr_sub: [Option<String>; 3],
    pub dr_qty: Option<Qty>,
    pub cr_qty: Option<Qty>,
    /// The debit amount in the currency of a currency account. A zero currency amount marks an
    /// exchange difference: only hryvnias move, but the currency is named.
    pub dr_cur: Option<CurAmount>,
    /// The amount in the currency on the credit; see [`GlEntry::dr_cur`].
    pub cr_cur: Option<CurAmount>,
    /// A currency code read from data that is not an ISO 4217 code ([`GlEntry::invalid_currency`]):
    /// [`check_entry`] rejects the entry with it rather than keeping a currency that does not
    /// exist.
    invalid_currency: Option<String>,
    pub content: String,
    /// 0 = assigned automatically.
    pub line_no: i64,
    /// Moment override (calculators, closing); defaults to the recorder's moment.
    pub moment: Option<Moment>,
    /// A source other than `primary` for a document's own entry, set with [`GlEntry::source`].
    /// `None` means the writer's source (`primary` for a document).
    pub source: Option<MovementSource>,
    /// The account (with its subconto) that an amount of an expense by element belongs to: the
    /// function account the writer named, which the core replaced with a class 8 account (the
    /// transformation on the ledger write path, [`super::transform`]). It is kept with the entry,
    /// so the closing writes the amount off to that account. `None` for an ordinary entry.
    pub origin: Option<EntryOrigin>,
    /// The subject of the amount's explanation ([`GlEntry::explains`],
    /// `led_core_gl_entries.explain_subject`): the document cell the posting took the amount from
    /// (`field:taxes/3/pdfo`). It is not part of the digest in the journal of movements.
    pub explains: Option<String>,
    /// The code of the class 8 sub-account implied by the nature of the amount, which takes
    /// precedence over the resource it is credited to (a bonus accrual: 812; the ESV part of a
    /// vacation provision: 821). Only the accounting core sets and reads it (`GlEntry::element`,
    /// `GlEntry::element_hint` of `engine::costs`). It is a hint of the write path and is not
    /// stored: the class 8 entry that the core writes instead carries the sub-account itself.
    pub(crate) element_hint: Option<&'static str>,
    /// 🎯 The cost object of the debit: an item of `analytic_object`, allowed only on an account of
    /// the ceiling Р (`engine.analytics_ceiling`, `accounting::analytics::ceiling`). `None` if
    /// there is none.
    pub dr_carrier: Option<Id>,
    /// The cost object of the credit; see [`GlEntry::dr_carrier`].
    pub cr_carrier: Option<Id>,
    /// The entry kind ([`EntryKind`]); `None` for an ordinary entry.
    pub kind: Option<EntryKind>,
    /// The dimension set keys of the debit and the credit. Only the core builds them, never a
    /// module; they are kept so that rewriting a stored entry preserves them.
    pub(crate) dr_dims: Option<DimSetKey>,
    pub(crate) cr_dims: Option<DimSetKey>,
    /// Decomposition hints for the two sides: the analytics values that the writer and the document
    /// give each side, which the write path resolves into the slots, the cost object and the set
    /// ([`crate::analytics::resolve`]). Like `element_hint`, they are never stored as such.
    pub(crate) hints: SideHints,
}

/// Decomposition hints for the two sides of an entry ([`GlEntry::from_line`],
/// [`GlEntry::dr_analytics`], [`GlEntry::dr_by_kind`]): neither stored nor serialized.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SideHints {
    /// The document row the entry comes from; `None` for the header.
    pub(crate) line: Option<crate::analytics::LineRef>,
    /// The debit and credit values the writer gives (they override the document's).
    pub(crate) dr: crate::analytics::Analytics,
    pub(crate) cr: crate::analytics::Analytics,
    /// The paths of the document's analytics blocks in which a side's values were entered
    /// (`engine.analytics_required` is checked only if there is one).
    pub(crate) dr_block: Option<String>,
    pub(crate) cr_block: Option<String>,
    /// The values and the block of the function account in `origin` (the replaced account of a
    /// prior-year correction; its cost object goes to `origin_carrier`).
    pub(crate) origin: crate::analytics::Analytics,
    pub(crate) origin_block: Option<String>,
    /// A value's kind code that is not the code of any analytic type: the write rejects the entry
    /// with it (a bug in the program, never the accountant's error).
    pub(crate) invalid_kind: Option<String>,
    /// The accounts into whose slots the values of the subconto kinds were placed (when given): the
    /// write rejects an entry whose account changed afterwards, because its slots would belong to
    /// another account.
    pub(crate) dr_placed: Option<String>,
    pub(crate) cr_placed: Option<String>,
    /// The part of «Розподілити рядок» that the entry was written for (`analytics::split::expand`):
    /// its values replace those of the row's block (`doc::attach_blocks`).
    pub(crate) part: Option<crate::platform::analytics::split::PartHint>,
    /// П3 ([`GlEntry::dr_cost_object`]): the debit takes the values derived from its cost object by
    /// the rules and `analytics_derived` at the entry date; the write path resolves them into its
    /// set.
    pub(crate) dr_derived: bool,
}

/// Step 1 of the decomposition, run as soon as the values are given ([`resolve::fill_slots`]): a
/// value of a subconto kind of `account` fills its slot, and the others stay in `hints` until the
/// write (the cost object, the set). So an entry never holds a value of a slot that has not been
/// placed: a posting that reads an entry's slots before its write reads the slots that will be
/// written.
///
/// [`resolve::fill_slots`]: crate::platform::analytics::resolve::fill_slots
pub(crate) fn place(
    chart: &crate::platform::ledger::accounts::Chart,
    account: &str,
    given: crate::analytics::Analytics,
    hints: &mut crate::analytics::Analytics,
    slots: &mut [Option<String>; 3],
    placed: &mut Option<String>,
) {
    let values = given.over(hints);
    let left = crate::platform::analytics::resolve::fill_slots(chart, account, &values, slots);
    *hints = crate::analytics::Analytics::of_left(left);
    // Keep the account of the first placement: a later one (the document's blocks, `attach_blocks`)
    // on an account changed since then must not hide the change from the write.
    placed.get_or_insert_with(|| account.to_string());
}

/// The kind of an entry (`led_core_gl_entries.entry_kind`). The column has no `CHECK`: this list
/// and the write-time rule guard it ([`check_entry`]), and an unknown stored value is rejected on
/// reading. A kind added after epoch 9 is an additive change: the rows without it keep their
/// `NULL`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EntryKind {
    /// The internal turnover of 23 or 24 between keys: Дт 23 [object A] Кт 23 [the pool] when a
    /// closing step allocates costs, or Дт 23 [Б] Кт 23 [А] when a document transfers costs between
    /// objects. The trial balance turnovers by account, «Обороти за об'єктами витрат» and the
    /// overhead allocation base leave it out. Both sides are the same account, 23 or 24, with
    /// different keys.
    Allocation,
    /// A correction of a prior-year error (НП(С)БО 6 п. 4; Інструкція № 291, рах. 44 —
    /// «кореспонденцією рахунку 44 … з рахунками бухгалтерського обліку відповідних об'єктів класів
    /// 1-6»): one side is 44x, the other an account of classes 1–6. It is written by an accounting
    /// note (a manual operation). The 44 side keeps the replaced prior-year account (class 7 or 9),
    /// with its analytics and cost object, in `origin_*`.
    PriorYearCorrection,
}

impl EntryKind {
    /// The stored code.
    pub const fn code(self) -> &'static str {
        match self {
            EntryKind::Allocation => "ALLOCATION",
            EntryKind::PriorYearCorrection => "PRIOR_YEAR_CORRECTION",
        }
    }

    /// The kind for a stored code (`None` if it is not in the list).
    pub fn of_code(code: &str) -> Option<Self> {
        match code {
            "ALLOCATION" => Some(EntryKind::Allocation),
            "PRIOR_YEAR_CORRECTION" => Some(EntryKind::PriorYearCorrection),
            _ => None,
        }
    }
}

impl rusqlite::ToSql for EntryKind {
    fn to_sql(&self) -> rusqlite::Result<rusqlite::types::ToSqlOutput<'_>> {
        Ok(rusqlite::types::ToSqlOutput::from(self.code()))
    }
}

impl rusqlite::types::FromSql for EntryKind {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        let code = value.as_str()?;
        EntryKind::of_code(code).ok_or_else(|| {
            rusqlite::types::FromSqlError::Other(format!("невідомий вид проводки «{code}»").into())
        })
    }
}

/// The JSON of a [`GlEntry`]: the keys and their order as when the currency and its amount were
/// two fields of each side (`drCurrency`, `drCurAmount`, …).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GlEntryOut<'a> {
    dr: &'a str,
    cr: &'a str,
    amount: Amount,
    dr_sub: &'a [Option<String>; 3],
    cr_sub: &'a [Option<String>; 3],
    dr_qty: Option<Qty>,
    cr_qty: Option<Qty>,
    dr_currency: Option<Currency>,
    dr_cur_amount: Option<Amount>,
    cr_currency: Option<Currency>,
    cr_cur_amount: Option<Amount>,
    content: &'a str,
    line_no: i64,
    moment: Option<Moment>,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: &'a Option<MovementSource>,
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: &'a Option<EntryOrigin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    explains: &'a Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    dr_carrier: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cr_carrier: Option<Id>,
    #[serde(skip_serializing_if = "Option::is_none")]
    kind: Option<EntryKind>,
}

impl Serialize for GlEntry {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        GlEntryOut {
            dr: &self.dr,
            cr: &self.cr,
            amount: self.amount,
            dr_sub: &self.dr_sub,
            cr_sub: &self.cr_sub,
            dr_qty: self.dr_qty,
            cr_qty: self.cr_qty,
            dr_currency: self.dr_cur.map(CurAmount::currency),
            dr_cur_amount: self.dr_cur.map(CurAmount::amount),
            cr_currency: self.cr_cur.map(CurAmount::currency),
            cr_cur_amount: self.cr_cur.map(CurAmount::amount),
            content: &self.content,
            line_no: self.line_no,
            moment: self.moment,
            source: &self.source,
            origin: &self.origin,
            explains: &self.explains,
            dr_carrier: self.dr_carrier,
            cr_carrier: self.cr_carrier,
            kind: self.kind,
        }
        .serialize(serializer)
    }
}

/// The JSON of a [`GlEntry`] read back ([`GlEntryOut`]).
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct GlEntryIn {
    dr: String,
    cr: String,
    amount: Amount,
    dr_sub: [Option<String>; 3],
    cr_sub: [Option<String>; 3],
    dr_qty: Option<Qty>,
    cr_qty: Option<Qty>,
    dr_currency: Option<Currency>,
    dr_cur_amount: Option<Amount>,
    cr_currency: Option<Currency>,
    cr_cur_amount: Option<Amount>,
    content: String,
    line_no: i64,
    moment: Option<Moment>,
    #[serde(default)]
    source: Option<MovementSource>,
    #[serde(default)]
    origin: Option<EntryOrigin>,
    #[serde(default)]
    explains: Option<String>,
    #[serde(default)]
    dr_carrier: Option<Id>,
    #[serde(default)]
    cr_carrier: Option<Id>,
    #[serde(default)]
    kind: Option<EntryKind>,
}

/// A side's currency amount, built from its two stored parts. A currency without an amount means a
/// zero amount in that currency (an exchange difference); an amount without a currency is not a
/// currency amount at all, so it is an error rather than a guess.
fn cur_of(
    side: &str,
    currency: Option<Currency>,
    amount: Option<Amount>,
) -> std::result::Result<Option<CurAmount>, String> {
    match (currency, amount) {
        (Some(c), a) => Ok(Some(CurAmount::new(a.unwrap_or(Amount::ZERO), c))),
        (None, None) => Ok(None),
        (None, Some(a)) => Err(format!(
            "проводка: сума у валюті {a} на {side} без коду валюти"
        )),
    }
}

impl<'de> Deserialize<'de> for GlEntry {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        let w = GlEntryIn::deserialize(deserializer)?;
        Ok(GlEntry {
            dr: Account::stored(w.dr),
            cr: Account::stored(w.cr),
            amount: w.amount,
            dr_sub: w.dr_sub,
            cr_sub: w.cr_sub,
            dr_qty: w.dr_qty,
            cr_qty: w.cr_qty,
            dr_cur: cur_of("дебеті", w.dr_currency, w.dr_cur_amount)
                .map_err(serde::de::Error::custom)?,
            cr_cur: cur_of("кредиті", w.cr_currency, w.cr_cur_amount)
                .map_err(serde::de::Error::custom)?,
            invalid_currency: None,
            content: w.content,
            line_no: w.line_no,
            moment: w.moment,
            source: w.source,
            origin: w.origin,
            explains: w.explains,
            element_hint: None,
            dr_carrier: w.dr_carrier,
            cr_carrier: w.cr_carrier,
            kind: w.kind,
            dr_dims: None,
            cr_dims: None,
            hints: SideHints::default(),
        })
    }
}

/// The function account of an entry on class 8 ([`GlEntry::origin`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntryOrigin {
    /// The function account (23, 91–94 and their sub-accounts); in JSON, its code.
    #[serde(deserialize_with = "stored_account")]
    pub account: Account,
    pub sub: [Option<String>; 3],
    /// The cost object of the function account (`origin_carrier`, only when the account is of the
    /// ceiling Р): it survives 80x → 23.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub carrier: Option<Id>,
    /// The dimension set key of the function account (`origin_dims`); only the core sets it.
    #[serde(skip)]
    pub(crate) dims: Option<DimSetKey>,
}

/// An account of a JSON the engine wrote (the origin of an entry): its code read back.
fn stored_account<'de, D: Deserializer<'de>>(d: D) -> std::result::Result<Account, D::Error> {
    String::deserialize(d).map(Account::stored)
}

/// A subconto value of an entry, typed where it is made: a catalog item or a document
/// (`Subconto::from(counterparty)` of a `Ref<Counterparty>`), a code of a kind without a catalog
/// ([`Subconto::code`]), or nothing. Values of different types go into one list,
/// `.dr_subs([Subconto::from(cp), Subconto::from(contract), Subconto::NONE])`, instead of
/// identifier strings by position.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Subconto(Option<String>);

impl Subconto {
    /// No value at this position.
    pub const NONE: Subconto = Subconto(None);

    /// A code of a kind without a catalog (a currency, a period).
    pub fn code(code: impl Into<String>) -> Self {
        let code = code.into();
        Subconto((!code.is_empty()).then_some(code))
    }

    /// The stored text, or `None` if empty.
    pub fn text(&self) -> Option<&str> {
        self.0.as_deref()
    }
}

impl<T: crate::typed::Kind> From<crate::typed::Ref<T>> for Subconto {
    fn from(r: crate::typed::Ref<T>) -> Self {
        Subconto(Some(r.id().to_string()))
    }
}

impl<T: crate::typed::Kind> From<Option<crate::typed::Ref<T>>> for Subconto {
    fn from(r: Option<crate::typed::Ref<T>>) -> Self {
        r.map(Subconto::from).unwrap_or_default()
    }
}

impl From<Id> for Subconto {
    fn from(id: Id) -> Self {
        Subconto(Some(id.to_string()))
    }
}

impl From<crate::typed::SubcontoValue> for Subconto {
    fn from(v: crate::typed::SubcontoValue) -> Self {
        Subconto::code(v.text())
    }
}

impl std::fmt::Display for Subconto {
    /// The stored text (empty for none: [`GlEntry::dr_subs`] keeps the position empty).
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0.as_deref().unwrap_or(""))
    }
}

fn subs_from<I, S>(values: I) -> [Option<String>; 3]
where
    I: IntoIterator<Item = S>,
    S: ToString,
{
    let mut out: [Option<String>; 3] = Default::default();
    for (i, v) in values.into_iter().take(3).enumerate() {
        let s = v.to_string();
        out[i] = if s.is_empty() { None } else { Some(s) };
    }
    out
}

impl GlEntry {
    /// An entry of two account codes that are not looked up in the chart. The typed entry
    /// ([`acc::entry`], [`GlEntry::between`]) replaces it; the `disallowed-methods` rule reports
    /// its calls outside the chart and the ledger. The chart checks the accounts when the entry is
    /// written ([`check_entry`]).
    ///
    /// [`acc::entry`]: crate::acc::entry
    pub fn new(dr: &str, cr: &str, amount: Amount) -> Self {
        Self::between(Account::stored(dr), Account::stored(cr), amount)
    }

    /// An entry Дт `dr` Кт `cr` for `amount` without analytics, from two accounts of the chart:
    /// constants (`acc::SALES_REVENUE.account()`) or accounts [`Account::parse`]d from data.
    pub fn between(dr: Account, cr: Account, amount: Amount) -> Self {
        GlEntry {
            dr,
            cr,
            amount,
            dr_sub: Default::default(),
            cr_sub: Default::default(),
            dr_qty: None,
            cr_qty: None,
            dr_cur: None,
            cr_cur: None,
            invalid_currency: None,
            content: String::new(),
            line_no: 0,
            moment: None,
            source: None,
            origin: None,
            explains: None,
            element_hint: None,
            dr_carrier: None,
            cr_carrier: None,
            kind: None,
            dr_dims: None,
            cr_dims: None,
            hints: SideHints::default(),
        }
    }

    /// Single-sided entry on an off-balance account (debit).
    pub fn debit_only(dr: &str, amount: Amount) -> Self {
        Self::between(Account::stored(dr), Account::NONE, amount)
    }

    /// Single-sided entry on an off-balance account (credit).
    pub fn credit_only(cr: &str, amount: Amount) -> Self {
        Self::between(Account::NONE, Account::stored(cr), amount)
    }

    /// The stored subconto of the two sides (the typed sides of [`acc::entry`]).
    ///
    /// [`acc::entry`]: crate::acc::entry
    pub(crate) fn with_subs(mut self, dr: [Option<String>; 3], cr: [Option<String>; 3]) -> Self {
        self.dr_sub = dr;
        self.cr_sub = cr;
        self
    }

    /// Debit subconto values in order (≤ 3).
    pub fn dr_subs<I, S>(mut self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: ToString,
    {
        self.dr_sub = subs_from(values);
        self
    }

    /// Credit subconto values in order (≤ 3).
    pub fn cr_subs<I, S>(mut self, values: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: ToString,
    {
        self.cr_sub = subs_from(values);
        self
    }

    /// Marks the entry as coming from row `line` of a document table: for both sides, the values of
    /// that row's «Аналітика» block override the header's. Without it the entry takes the header's
    /// values. A hint of the write path, not stored.
    pub fn from_line(mut self, line: crate::analytics::LineRef) -> Self {
        self.hints.line = Some(line);
        self
    }

    /// Adds analytics values for the debit (a card's cost address, values a posting knows),
    /// overriding those already given. A value of a subconto kind of the debit account fills its
    /// slot immediately ([`place`]); the others go to the cost object or the set at the write
    /// ([`crate::analytics::resolve`]). Give the values after the account is final.
    pub fn dr_analytics(
        mut self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: &crate::analytics::Analytics,
    ) -> Self {
        let h = &mut self.hints;
        place(
            chart,
            self.dr.code(),
            values.clone(),
            &mut h.dr,
            &mut self.dr_sub,
            &mut h.dr_placed,
        );
        self
    }

    /// Analytics values for the credit; see [`GlEntry::dr_analytics`].
    pub fn cr_analytics(
        mut self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: &crate::analytics::Analytics,
    ) -> Self {
        let h = &mut self.hints;
        place(
            chart,
            self.cr.code(),
            values.clone(),
            &mut h.cr,
            &mut self.cr_sub,
            &mut h.cr_placed,
        );
        self
    }

    /// Debit values by the code of their kind, a subconto kind of the chart or a type of R
    /// (`.dr_by_kind(&chart, [(ExpenseItem::CODE, item), (Division::CODE, division)])`); pairs
    /// without a value are left out. A module passes what it knows, whichever account the
    /// accountant chose: a value of a subconto kind of the account fills its slot immediately
    /// ([`place`]), and a value of R goes to the cost object or the set at the write. The write
    /// rejects a code that is not the code of a type (an error in the program). Give the values
    /// after the account is final.
    pub fn dr_by_kind<'k>(
        self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: impl IntoIterator<Item = impl crate::analytics::doc::KindValue<'k>>,
    ) -> Self {
        match crate::analytics::Analytics::of(values) {
            Ok(v) => self.dr_analytics(chart, &v),
            Err(e) => {
                let mut s = self;
                s.hints.invalid_kind = Some(e.to_string());
                s
            }
        }
    }

    /// Credit values by the code of their kind; see [`GlEntry::dr_by_kind`].
    pub fn cr_by_kind<'k>(
        self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: impl IntoIterator<Item = impl crate::analytics::doc::KindValue<'k>>,
    ) -> Self {
        match crate::analytics::Analytics::of(values) {
            Ok(v) => self.cr_analytics(chart, &v),
            Err(e) => {
                let mut s = self;
                s.hints.invalid_kind = Some(e.to_string());
                s
            }
        }
    }

    /// Takes the debit of a costing request as resolved when the request was written (its slots,
    /// cost object and set), so that the calculator writes the issue to the request's debit account
    /// without knowing the document or the rules.
    pub fn dr_resolved_of(mut self, request: &crate::CostingRequest) -> Self {
        self.dr_sub = request.dr_sub.clone();
        self.dr_carrier = request.dr_carrier;
        self.dr_dims = request.dr_dims;
        self
    }

    /// Analytics values for both sides ([`GlEntry::dr_analytics`]).
    pub fn analytics(
        self,
        chart: &crate::platform::ledger::accounts::Chart,
        values: &crate::analytics::Analytics,
    ) -> Self {
        self.dr_analytics(chart, values).cr_analytics(chart, values)
    }

    /// The values of analytics the writer gave the debit (before the write resolves them).
    pub fn dr_values(&self) -> &crate::analytics::Analytics {
        &self.hints.dr
    }

    /// The values of analytics the writer gave the credit.
    pub fn cr_values(&self) -> &crate::analytics::Analytics {
        &self.hints.cr
    }

    pub fn dr_qty(mut self, qty: Qty) -> Self {
        self.dr_qty = Some(qty);
        self
    }

    pub fn cr_qty(mut self, qty: Qty) -> Self {
        self.cr_qty = Some(qty);
        self
    }

    /// The amount in the currency of the debit (a currency account):
    /// `.dr_cur(CurAmount::new(amount, Currency::USD))`; a zero amount names the currency of an
    /// exchange difference.
    pub fn dr_cur(mut self, cur: CurAmount) -> Self {
        self.dr_cur = Some(cur);
        self
    }

    /// The amount in the currency of the credit; see [`GlEntry::dr_cur`].
    pub fn cr_cur(mut self, cur: CurAmount) -> Self {
        self.cr_cur = Some(cur);
        self
    }

    /// Sets the debit currency from a code read from data (a cash desk, a contract; the catalog
    /// `currency` does not check its codes): `.dr_cur_read(Currency::parse(code), x)`. With an ISO
    /// 4217 currency it acts like [`GlEntry::dr_cur`]; any other code makes the entry invalid, and
    /// [`check_entry`] rejects it naming the code ([`GlEntry::invalid_currency`]).
    pub fn dr_cur_read(
        self,
        currency: std::result::Result<Currency, kernel::ValueError>,
        amount: Amount,
    ) -> Self {
        match currency {
            Ok(c) => self.dr_cur(CurAmount::new(amount, c)),
            Err(e) => self.invalid_currency(e.input()),
        }
    }

    /// The credit in the currency of a code read from the data; see [`GlEntry::dr_cur_read`].
    pub fn cr_cur_read(
        self,
        currency: std::result::Result<Currency, kernel::ValueError>,
        amount: Amount,
    ) -> Self {
        match currency {
            Ok(c) => self.cr_cur(CurAmount::new(amount, c)),
            Err(e) => self.invalid_currency(e.input()),
        }
    }

    /// A side whose currency code (read from data) is not in ISO 4217: the entry is invalid, and
    /// [`check_entry`] rejects it naming `code` rather than keeping a currency that does not exist.
    pub fn invalid_currency(mut self, code: &str) -> Self {
        self.invalid_currency = Some(code.to_string());
        self
    }

    /// The currency code of the debit (`"USD"`), as the field `dr_currency` gave it before
    /// [`GlEntry::dr_cur`]: for the code not yet moved to [`CurAmount`].
    pub fn dr_currency_code(&self) -> Option<String> {
        self.dr_cur.map(|c| c.currency().to_string())
    }

    /// The currency code of the credit; see [`GlEntry::dr_currency_code`].
    pub fn cr_currency_code(&self) -> Option<String> {
        self.cr_cur.map(|c| c.currency().to_string())
    }

    /// The debit amount in the currency, as a number without the currency (see
    /// [`GlEntry::dr_cur`]).
    pub fn dr_cur_amount(&self) -> Option<Amount> {
        self.dr_cur.map(CurAmount::amount)
    }

    /// The credit amount in the currency, as a number; see [`GlEntry::dr_cur_amount`].
    pub fn cr_cur_amount(&self) -> Option<Amount> {
        self.cr_cur.map(CurAmount::amount)
    }

    /// Removes the currency from the debit (for the entry that the core writes instead on a hryvnia
    /// account).
    pub fn without_dr_cur(mut self) -> Self {
        self.dr_cur = None;
        self
    }

    /// Removes the currency from the credit; see [`GlEntry::without_dr_cur`].
    pub fn without_cr_cur(mut self) -> Self {
        self.cr_cur = None;
        self
    }

    pub fn content(mut self, content: impl Into<String>) -> Self {
        self.content = content.into();
        self
    }

    /// Marks an entry of a document's own posting with a source other than `primary`, so that
    /// reports and financial statements can tell it from the main entry, as they tell closing steps
    /// apart (`AccountQuery::only_source`, `CorrQuery::exclude_source`). The entry still belongs to
    /// the document: it is removed and rewritten with the document's other movements. Only a
    /// document's posting may set it, and never to the code of a calculator, whose rows are the
    /// calculator's alone (the exchange differences of `fx_settlement`). Calculators and closing
    /// steps write under their own code. The code consists of lowercase Latin letters, digits and
    /// `_`.
    pub fn source(mut self, code: &str) -> Self {
        self.source = Some(code.into());
        self
    }

    /// A work-in-progress turnover between its keys, Дт 23 [one object, division, product] Кт 23
    /// [another]: sets the kind [`EntryKind::Allocation`] when both sides are the same account. The
    /// trial balance turnovers by account leave such an entry out, and without the kind it is
    /// rejected (`engine.allocation_kind`). An entry between two different accounts stays ordinary.
    pub fn internal_turnover(mut self) -> Self {
        if !self.dr.is_empty() && self.dr == self.cr {
            self.kind = Some(EntryKind::Allocation);
        }
        self
    }

    /// The function account an entry on class 8 belongs to ([`GlEntry::origin`]).
    pub fn origin(mut self, account: &str, sub: [Option<String>; 3]) -> Self {
        self.origin = Some(EntryOrigin {
            account: Account::stored(account),
            sub,
            carrier: None,
            dims: None,
        });
        self
    }

    /// Sets the subject whose explanation says how the amount was computed: a document posting
    /// names the cell it took the amount from (`Subject::cell("taxes", 3, "pdfo").to_string()`).
    /// The entries that the core writes instead of this one (the class 8 scheme) keep it.
    pub fn explains(mut self, subject: impl Into<String>) -> Self {
        self.explains = Some(subject.into());
        self
    }

    pub fn line(mut self, line_no: i64) -> Self {
        self.line_no = line_no;
        self
    }

    pub fn at(mut self, moment: Moment) -> Self {
        self.moment = Some(moment);
        self
    }

    /// Whether the entry is empty: zero amount, no quantity and no currency amount.
    pub fn is_empty(&self) -> bool {
        self.amount.is_zero()
            && self.dr_qty.is_none_or(Qty::is_zero)
            && self.cr_qty.is_none_or(Qty::is_zero)
            && self.dr_cur.is_none_or(CurAmount::is_zero)
            && self.cr_cur.is_none_or(CurAmount::is_zero)
            && self.invalid_currency.is_none()
    }
}

/// A stored entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredGlEntry {
    pub id: i64,
    pub recorder_id: Id,
    /// The organization of the entry (`led_core_gl_entries.org_id`; the rule
    /// `engine.entry_org_is_recorder_org` compares it with the recorder's).
    #[serde(skip)]
    pub org: Id,
    pub line_no: i64,
    pub source: MovementSource,
    pub moment: Moment,
    #[serde(flatten)]
    pub entry: GlEntry,
}

/// A turnover of an account by the function account it belongs to
/// ([`ReadCtx::origin_turnovers`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OriginTurnover {
    pub account: String,
    pub sub: [Option<String>; 3],
    /// A debit turnover (with an origin) or a credit one.
    pub debit: bool,
    pub origin: EntryOrigin,
    pub amount: Amount,
}

/// Parameters of account balance/turnover queries.
///
/// ```
/// use engine::gl::AccountQuery;
/// let q = AccountQuery::new("36").by_subconto(1).sub(0, "counterparty-id");
/// assert_eq!(q.group_by_subconto, 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AccountQuery {
    /// Account code; sub-accounts are included. Empty = all accounts.
    pub account: String,
    /// Group results by the first N subconto (0..=3).
    pub group_by_subconto: usize,
    /// Filter by subconto values (position 0..=2).
    pub sub_filter: [Option<String>; 3],
    /// Group by currency as well.
    pub by_currency: bool,
    /// Entries with these sources are not counted (e.g. a closing step's own entries).
    pub exclude_sources: Vec<String>,
    /// When not empty, only entries with one of these sources are counted, e.g. the
    /// exchange differences of the `fx` step for line 3410 of the cash flow statement.
    pub sources: Vec<String>,
}

/// An account with the value of its **first** subconto, narrowed by the second and third if needed.
/// A bounded read of an account takes it ([`ReadCtx::account_net_of`]) to read the entries of one
/// object of the account rather than all of the account's entries.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubcontoKey {
    account: String,
    subs: [Option<String>; 3],
}

impl SubcontoKey {
    /// The account `account` (its sub-accounts included) with the first subconto `sub1`.
    pub fn new(account: &str, sub1: impl ToString) -> Self {
        SubcontoKey {
            account: account.to_string(),
            subs: [Some(sub1.to_string()), None, None],
        }
    }

    /// Narrows the key by the second subconto.
    pub fn sub2(mut self, value: impl ToString) -> Self {
        self.subs[1] = Some(value.to_string());
        self
    }

    /// Narrows the key by the third subconto.
    pub fn sub3(mut self, value: impl ToString) -> Self {
        self.subs[2] = Some(value.to_string());
        self
    }

    /// The query of the key.
    pub fn query(&self) -> AccountQuery {
        AccountQuery {
            sub_filter: self.subs.clone(),
            ..AccountQuery::new(&self.account)
        }
    }
}

impl AccountQuery {
    pub fn new(account: &str) -> Self {
        AccountQuery {
            account: account.to_string(),
            ..Default::default()
        }
    }

    pub fn by_subconto(mut self, levels: usize) -> Self {
        self.group_by_subconto = levels.min(3);
        self
    }

    /// Filters subconto at position `index` (0-based).
    pub fn sub(mut self, index: usize, value: impl ToString) -> Self {
        if index < 3 {
            self.sub_filter[index] = Some(value.to_string());
        }
        self
    }

    pub fn by_currency(mut self) -> Self {
        self.by_currency = true;
        self
    }

    /// Leaves out entries with this `source`.
    pub fn exclude_source(mut self, source: &str) -> Self {
        self.exclude_sources.push(source.to_string());
        self
    }

    /// Counts only entries with this `source` (may be called several times: any of them).
    pub fn only_source(mut self, source: &str) -> Self {
        self.sources.push(source.to_string());
        self
    }
}

/// The «Деталізація» setting of a report by subconto (1C «Детализация по субконто»): the subconto
/// kinds in the order of the report levels. For every leaf account it gives the positions of the
/// kinds the account has (in that order, skipping the others), the subconto key of a level and the
/// level from which only turnovers are shown (the first turnover-only kind).
///
/// ```
/// use engine::gl::SubcontoDetail;
/// let d = SubcontoDetail::Kinds(vec!["cash_flow_item".into(), "bank_account".into()]);
/// let subs = vec!["bank_account".to_string(), "cash_flow_item".to_string()];
/// assert_eq!(d.positions(&subs), vec![1, 0]);
/// assert_eq!(SubcontoDetail::Levels(1).positions(&subs), vec![0]);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubcontoDetail {
    /// The first N subconto of every account, in the account's own order (`bySubconto` 0–3).
    Levels(usize),
    /// The kinds in this order; an account without a kind skips it.
    Kinds(Vec<String>),
}

impl Default for SubcontoDetail {
    fn default() -> Self {
        SubcontoDetail::Levels(0)
    }
}

impl SubcontoDetail {
    /// No detail: the accounts only.
    pub fn is_empty(&self) -> bool {
        match self {
            SubcontoDetail::Levels(n) => *n == 0,
            SubcontoDetail::Kinds(k) => k.is_empty(),
        }
    }

    /// The subconto positions (0-based) of an account with the subconto kinds `kinds`, level by
    /// level.
    pub fn positions(&self, kinds: &[String]) -> Vec<usize> {
        match self {
            SubcontoDetail::Levels(n) => (0..(*n).min(kinds.len()).min(3)).collect(),
            SubcontoDetail::Kinds(list) => list
                .iter()
                .filter_map(|k| kinds.iter().position(|x| x == k))
                .filter(|p| *p < 3)
                .collect(),
        }
    }

    /// The key of the first `levels` levels of the detail: the values at `positions` in their
    /// order.
    pub fn key(
        positions: &[usize],
        levels: usize,
        sub: &[Option<String>; 3],
    ) -> [Option<String>; 3] {
        let mut out: [Option<String>; 3] = Default::default();
        for (i, p) in positions.iter().take(levels.min(3)).enumerate() {
            out[i] = sub[*p].clone();
        }
        out
    }
}

/// Balance row: per leaf account (and subconto/currency when grouped).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccBalanceRow {
    pub account: String,
    pub sub: [Option<String>; 3],
    pub currency: Option<String>,
    pub dr: Amount,
    pub cr: Amount,
    /// Net quantity (debit − credit).
    pub qty: Qty,
    /// Net amount in the row's currency (debit − credit), read only through [`AccBalanceRow::cur`].
    /// A query that is not by currency keeps 0 here, because amounts in different currencies are
    /// not added together.
    cur_amount: Amount,
}

impl AccBalanceRow {
    /// Net balance (debit − credit).
    pub fn net(&self) -> Amount {
        self.dr - self.cr
    }

    /// The row's net amount in its currency, typed (`None` if the row has no currency: the query is
    /// not by currency ([`AccountQuery::by_currency`]), or the account is in hryvnias). A currency
    /// amount exists only with its currency, so a row that groups several currencies has none.
    pub fn cur(&self) -> Option<CurAmount> {
        cur_of_row(self.currency.as_deref(), self.cur_amount)
    }

    /// The net amount in a currency over the `rows` of a query by currency: the sum of the rows
    /// that have one ([`AccBalanceRow::cur`]), or `None` if none does. Rows in different currencies
    /// are an error («Не можна додати суми в USD і EUR»): their amounts do not add up to one
    /// number.
    pub fn cur_total<'r>(
        rows: impl IntoIterator<Item = &'r AccBalanceRow>,
    ) -> std::result::Result<Option<CurAmount>, kernel::KernelError> {
        rows.into_iter().filter_map(AccBalanceRow::cur).try_fold(
            None,
            |sum: Option<CurAmount>, c| match sum {
                None => Ok(Some(c)),
                Some(s) => s.checked_add(c).map(Some),
            },
        )
    }
}

/// The (scaled) currency amount of a query group: the sum itself in a query by currency, otherwise
/// 0, because a group of several currencies has no currency amount.
fn cur_of_query(q: &AccountQuery, scaled: i64) -> Amount {
    if q.by_currency {
        Amount::from_scaled(scaled)
    } else {
        Amount::ZERO
    }
}

/// The amount `amount` in the currency `code` of a row of a query by currency.
fn cur_of_row(code: Option<&str>, amount: Amount) -> Option<CurAmount> {
    code.and_then(|c| Currency::parse(c).ok())
        .map(|c| CurAmount::new(amount, c))
}

impl AccTurnoverRow {
    /// The debit turnover in the row currency, typed ([`AccBalanceRow::cur`]).
    pub fn cur_debit(&self) -> Option<CurAmount> {
        cur_of_row(self.currency.as_deref(), self.cur_dr)
    }

    /// The credit turnover in the row currency, typed.
    pub fn cur_credit(&self) -> Option<CurAmount> {
        cur_of_row(self.currency.as_deref(), self.cur_cr)
    }
}

/// Turnover row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccTurnoverRow {
    pub account: String,
    pub sub: [Option<String>; 3],
    pub currency: Option<String>,
    pub dr: Amount,
    pub cr: Amount,
    pub qty_dr: Qty,
    pub qty_cr: Qty,
    /// The turnovers in the row currency: read only through [`AccTurnoverRow::cur_debit`] /
    /// [`AccTurnoverRow::cur_credit`]; 0 for a query not by currency (as [`AccBalanceRow::cur`]).
    cur_dr: Amount,
    cur_cr: Amount,
}

/// Turnover of an account against a corresponding account.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrRow {
    /// Leaf account within the queried account.
    pub account: String,
    /// Corresponding account (other side of the entry; empty for single-sided entries).
    pub corr: String,
    /// Debit turnover of `account` against credit of `corr`.
    pub dr: Amount,
    /// Credit turnover of `account` against debit of `corr`.
    pub cr: Amount,
}

/// Filter of entry lists.
#[derive(Debug, Clone, Default)]
pub struct EntryQuery {
    pub org: Option<Id>,
    pub from: Option<NaiveDate>,
    pub to: Option<NaiveDate>,
    /// Entries where this account (with sub-accounts) is on either side.
    pub account: Option<String>,
    /// Subconto filter applied to the side that matches `account`.
    pub sub_filter: [Option<String>; 3],
    /// Debit account (with sub-accounts).
    pub dr: Option<String>,
    /// Credit account (with sub-accounts).
    pub cr: Option<String>,
    pub recorder: Option<Id>,
    /// Only entries with this `source` (`primary`, a calculator or closing step code).
    pub source: Option<MovementSource>,
    /// Only entries with one of these sources (combined with `source` when both are set).
    pub sources: Vec<String>,
    /// Entries with these sources are left out.
    pub exclude_sources: Vec<String>,
    /// Only the entries with these ids: the sides that a read by analytics found
    /// ([`ReadCtx::analytic_sides`], «Картка аналітики»). The card reads its entries by the table's
    /// key instead of filtering the period's entries.
    pub ids: Option<Vec<i64>>,
    pub limit: Option<i64>,
}

/// Turnovers of an account against corresponding accounts, with the subconto of **both** sides and
/// the source (`ReadCtx::corr_turnovers_by_subconto`). Used by the cash flow statement (Ф3: cash
/// accounts by `cash_flow_item` against the other side) and by any report that needs "who paid what
/// for which article".
///
/// ```
/// use engine::gl::CorrQuery;
/// let q = CorrQuery::new("31", "2026-01-01".parse().unwrap(), "2026-03-31".parse().unwrap())
///     .by_subconto(2)
///     .corr("36")
///     .by_corr_subconto(1)
///     .only_source("primary");
/// assert_eq!(q.group_by_corr_subconto, 1);
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorrQuery {
    /// Own account (with sub-accounts).
    pub account: String,
    pub from: NaiveDate,
    pub to: NaiveDate,
    /// Corresponding account filter (with sub-accounts); `None`: any account.
    pub corr: Option<String>,
    /// Filter on the own side's subconto (positions 0..=2).
    pub sub_filter: [Option<String>; 3],
    /// Filter of the corresponding side subconto.
    pub corr_sub_filter: [Option<String>; 3],
    /// Group by the first N subconto of the own side (0..=3).
    pub group_by_subconto: usize,
    /// Group by the first N subconto of the corresponding side (0..=3).
    pub group_by_corr_subconto: usize,
    /// Keep the source of entries as a grouping key.
    pub by_source: bool,
    /// Only these sources (empty — all).
    pub sources: Vec<String>,
    /// Leave out these sources.
    pub exclude_sources: Vec<String>,
    /// Group by day or month of the entry date ([`CorrDetailRow::period`]); `None`: the whole range
    /// in one group.
    pub periodicity: Periodicity,
    /// Keep the recorder (document) of entries as a grouping key ([`CorrDetailRow::recorder`]).
    pub by_recorder: bool,
    /// Keep the own side's cost object and set as a grouping key ([`CorrDetailRow::side`]), for the
    /// reads of the closing steps.
    pub by_side: bool,
}

impl CorrQuery {
    pub fn new(account: &str, from: NaiveDate, to: NaiveDate) -> Self {
        CorrQuery {
            account: account.to_string(),
            from,
            to,
            corr: None,
            sub_filter: Default::default(),
            corr_sub_filter: Default::default(),
            group_by_subconto: 0,
            group_by_corr_subconto: 0,
            by_source: false,
            sources: Vec::new(),
            exclude_sources: Vec::new(),
            periodicity: Periodicity::None,
            by_recorder: false,
            by_side: false,
        }
    }
    /// Also groups the turnovers by the own side: its cost object and set ([`CorrDetailRow::side`];
    /// [`CorrQuery::by_subconto`] groups by the slots).
    pub fn by_side(mut self) -> Self {
        self.by_side = true;
        self
    }
    /// Groups the turnovers by day or month (journal-orders by dates, the general ledger).
    pub fn periodicity(mut self, periodicity: Periodicity) -> Self {
        self.periodicity = periodicity;
        self
    }
    /// Groups the turnovers by the recorder document (Відомість 3.3: by incoming document).
    pub fn by_recorder(mut self) -> Self {
        self.by_recorder = true;
        self
    }
    pub fn corr(mut self, account: &str) -> Self {
        self.corr = Some(account.to_string());
        self
    }
    pub fn by_subconto(mut self, levels: usize) -> Self {
        self.group_by_subconto = levels.min(3);
        self
    }
    pub fn by_corr_subconto(mut self, levels: usize) -> Self {
        self.group_by_corr_subconto = levels.min(3);
        self
    }
    pub fn sub(mut self, index: usize, value: impl ToString) -> Self {
        if index < 3 {
            self.sub_filter[index] = Some(value.to_string());
        }
        self
    }
    pub fn corr_sub(mut self, index: usize, value: impl ToString) -> Self {
        if index < 3 {
            self.corr_sub_filter[index] = Some(value.to_string());
        }
        self
    }
    pub fn by_source(mut self) -> Self {
        self.by_source = true;
        self
    }
    pub fn only_source(mut self, source: &str) -> Self {
        self.sources.push(source.to_string());
        self
    }
    pub fn exclude_source(mut self, source: &str) -> Self {
        self.exclude_sources.push(source.to_string());
        self
    }
}

/// A row of [`ReadCtx::corr_turnovers_by_subconto`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CorrDetailRow {
    /// Leaf account within the queried account.
    pub account: String,
    /// Own subconto (positions beyond `group_by_subconto` are empty).
    pub sub: [Option<String>; 3],
    /// Corresponding leaf account (empty for single-sided entries).
    pub corr: String,
    /// Subconto of the corresponding side (empty beyond `group_by_corr_subconto`).
    pub corr_sub: [Option<String>; 3],
    /// Source of the entries when `by_source`, otherwise `None`.
    pub source: Option<MovementSource>,
    /// First day of the period (day or month) with [`CorrQuery::periodicity`], else `None`.
    pub period: Option<NaiveDate>,
    /// Recorder of the entries with [`CorrQuery::by_recorder`], else `None`.
    pub recorder: Option<Id>,
    /// Debit turnover of `account` against credit of `corr` (negative for red storno).
    pub dr: Amount,
    /// Credit turnover of `account` against debit of `corr` (negative for red storno).
    pub cr: Amount,
    /// The own side's cost object with [`CorrQuery::by_side`], else `None`.
    pub carrier: Option<Id>,
    /// The own side's set with [`CorrQuery::by_side`], else none.
    #[serde(skip)]
    pub dims: CarriedDims,
}

impl CorrDetailRow {
    /// The own side as read: its slots (as far as grouped), cost object and set.
    pub fn side(&self) -> CarriedSide {
        CarriedSide::new(self.sub.clone(), self.carrier, self.dims)
    }
}

/// Splits a net balance (debit − credit) into its debit and credit sides. The trial balance
/// ([`ReadCtx::account_balance`]) and the report builder (`gl.balances`) share this rule.
///
/// The rule is the same for every kind of account: a positive net is a debit balance, a negative
/// one a credit balance. The kind decides *where* it is applied: an active-passive account is split
/// per full detail key (subconto and currency), so a debtor and a creditor of one account stay on
/// different sides and assets and liabilities are not offset (НП(С)БО 1, розд. IV, п. 3, абз. 2);
/// an active or passive account is split once per reported row.
///
/// ```
/// use engine::gl::split_balance;
/// use engine::AccountKind;
/// use kernel::Amount;
/// assert_eq!(split_balance(AccountKind::ActivePassive, Amount::from_int(-400)), (Amount::ZERO, Amount::from_int(400)));
/// assert_eq!(split_balance(AccountKind::Active, Amount::from_int(5)), (Amount::from_int(5), Amount::ZERO));
/// ```
pub fn split_balance(kind: AccountKind, net: Amount) -> (Amount, Amount) {
    match kind {
        AccountKind::ActivePassive if net.is_positive() => (net, Amount::ZERO),
        AccountKind::ActivePassive => (Amount::ZERO, -net),
        AccountKind::Active | AccountKind::Passive if net.is_negative() => (Amount::ZERO, -net),
        AccountKind::Active | AccountKind::Passive => (net, Amount::ZERO),
    }
}

/// [`split_balance`] on scaled integers (kopecks).
pub(crate) fn split_scaled(kind: AccountKind, net: i64) -> (i64, i64) {
    let (d, c) = split_balance(kind, Amount::from_scaled(net));
    (d.to_scaled(), c.to_scaled())
}

#[derive(Debug, Clone)]
struct DetailRow {
    account: String,
    sub: [Option<String>; 3],
    currency: Option<String>,
    amount: i64,
    qty: i64,
    cur: i64,
}

pub(crate) fn codes_under(chart: &Chart, account: &str) -> Result<Vec<String>> {
    chart.require(account)?;
    Ok(chart
        .subtree(account)
        .into_iter()
        .map(|a| a.code.clone())
        .collect())
}

/// `source IN (…)` / `source NOT IN (…)` conditions.
pub(super) fn source_conds(
    p: &mut SqlParams,
    conds: &mut Vec<String>,
    include: &[String],
    exclude: &[String],
) {
    if !include.is_empty() {
        let phs: Vec<String> = include.iter().map(|s| p.push(s.clone())).collect();
        conds.push(format!("source IN ({})", phs.join(",")));
    }
    if !exclude.is_empty() {
        let phs: Vec<String> = exclude.iter().map(|s| p.push(s.clone())).collect();
        conds.push(format!("source NOT IN ({})", phs.join(",")));
    }
}

pub(crate) type GroupKey = (String, [Option<String>; 3], Option<String>);

type Subs = [Option<String>; 3];
/// Grouping key of `corr_turnovers_by_subconto`: account, subconto, corr account, its
/// subconto, source, period, recorder.
type CorrKey = (
    String,
    Subs,
    String,
    Subs,
    Option<MovementSource>,
    Option<NaiveDate>,
    Option<Id>,
    (Option<Id>, CarriedDims),
);
/// A row of its SQL query: the key columns and the summed amount.
type CorrSqlRow = (
    String,
    Subs,
    String,
    Subs,
    MovementSource,
    Option<NaiveDate>,
    Option<Id>,
    (Option<Id>, Option<DimSetKey>),
    i64,
);

fn group_key(
    account: &str,
    sub: &[Option<String>; 3],
    currency: &Option<String>,
    levels: usize,
    by_currency: bool,
) -> GroupKey {
    let mut s: [Option<String>; 3] = Default::default();
    for (i, v) in sub.iter().enumerate().take(levels) {
        s[i] = v.clone();
    }
    (
        account.to_string(),
        s,
        if by_currency { currency.clone() } else { None },
    )
}

/// Balance rows of a query, built from the net (amount, quantity, currency amount) of every full
/// detail key (account, subconto, currency) at the bound. They are grouped by the query's subconto
/// levels and currency, and active-passive accounts are expanded by the full detail
/// ([`ReadCtx::account_balance`]; the month-end balances of a check,
/// `platform::integrity::month_end`, group the same way).
pub(crate) fn balance_rows(
    detail: BTreeMap<GroupKey, (i64, i64, i64)>,
    q: &AccountQuery,
    chart: &Chart,
) -> Vec<AccBalanceRow> {
    // (dr, cr, net, qty, cur) per group key
    let mut groups: BTreeMap<GroupKey, (i64, i64, i64, i64, i64)> = BTreeMap::new();
    for ((account, sub, currency), (net, qty, cur)) in detail {
        let kind = chart
            .get(&account)
            .map(|a| a.kind)
            .unwrap_or(AccountKind::ActivePassive);
        let key = group_key(
            &account,
            &sub,
            &currency,
            q.group_by_subconto,
            q.by_currency,
        );
        let g = groups.entry(key).or_default();
        if kind == AccountKind::ActivePassive {
            let (d, c) = split_scaled(kind, net);
            g.0 += d;
            g.1 += c;
        }
        g.2 += net;
        g.3 += qty;
        g.4 += cur;
    }
    let mut out = Vec::new();
    for ((account, sub, currency), (gdr, gcr, net, qty, cur)) in groups {
        let kind = chart
            .get(&account)
            .map(|a| a.kind)
            .unwrap_or(AccountKind::ActivePassive);
        let (d, c) = if kind == AccountKind::ActivePassive {
            (gdr, gcr)
        } else {
            split_scaled(kind, net)
        };
        if d == 0 && c == 0 && qty == 0 && cur == 0 {
            continue;
        }
        out.push(AccBalanceRow {
            account,
            sub,
            currency,
            dr: Amount::from_scaled(d),
            cr: Amount::from_scaled(c),
            qty: Qty::from_scaled(qty),
            cur_amount: cur_of_query(q, cur),
        });
    }
    out
}

/// The balance rows of a query from the debit and the credit detail rows through the bound:
/// the net per full detail key, then [`balance_rows`].
fn balance_of_detail(
    dr: Vec<DetailRow>,
    cr: Vec<DetailRow>,
    q: &AccountQuery,
    chart: &Chart,
) -> Vec<AccBalanceRow> {
    // Net per full detail key.
    let mut detail: BTreeMap<GroupKey, (i64, i64, i64)> = BTreeMap::new();
    for r in dr {
        let e = detail.entry((r.account, r.sub, r.currency)).or_default();
        e.0 += r.amount;
        e.1 += r.qty;
        e.2 += r.cur;
    }
    for r in cr {
        let e = detail.entry((r.account, r.sub, r.currency)).or_default();
        e.0 -= r.amount;
        e.1 -= r.qty;
        e.2 -= r.cur;
    }
    balance_rows(detail, q, chart)
}

/// Whose entries [`ReadCtx::gl_detail`] reads.
#[derive(Debug, Clone, Copy)]
enum Recorders<'r> {
    All,
    /// Every recorder except this one (a document being posted reads its balances without its own
    /// entries).
    Without(&'r Id),
    /// Only this recorder, by its index (the part of the folds that `Without` leaves out).
    Only(&'r Id),
}

impl<'r> Recorders<'r> {
    fn without(exclude: Option<&'r Id>) -> Self {
        match exclude {
            Some(r) => Recorders::Without(r),
            None => Recorders::All,
        }
    }
}

impl ReadCtx<'_> {
    fn gl_detail(
        &self,
        org: &Id,
        q: &AccountQuery,
        lower: Option<MomentBound>,
        upper: Option<MomentBound>,
        recorders: Recorders<'_>,
        chart: &Chart,
    ) -> Result<(Vec<DetailRow>, Vec<DetailRow>)> {
        // An empty account means "all accounts".
        let codes = if q.account.is_empty() {
            None
        } else {
            Some(codes_under(chart, &q.account)?)
        };
        let mut side_rows = Vec::new();
        for side in ["dr", "cr"] {
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let account_cond = match &codes {
                Some(codes) => format!("{side}_account IN {}", p.push_list(codes.iter().cloned())),
                None => format!("{side}_account IS NOT NULL"),
            };
            let mut conds = vec![format!("org_id = {o}"), account_cond];
            if let Some(u) = upper {
                conds.push(p.included(u, ""));
            }
            if let Some(l) = lower {
                conds.push(p.excluded(l, ""));
            }
            for (i, f) in q.sub_filter.iter().enumerate() {
                if let Some(v) = f {
                    let ph = p.push(v.clone());
                    conds.push(format!("{side}_sub{} = {ph}", sql::int(i + 1)));
                }
            }
            // One recorder's entries are read by the recorder index, named explicitly: without
            // `ANALYZE` statistics the planner would pick the account and date index and walk the
            // account's whole history.
            let mut indexed = String::new();
            match recorders {
                Recorders::All => {}
                Recorders::Without(r) => {
                    let ph = p.push(*r);
                    conds.push(format!("recorder_id <> {ph}"));
                }
                Recorders::Only(r) => {
                    let ph = p.push(*r);
                    conds.push(format!("recorder_id = {ph}"));
                    use crate::platform::storage::tables::{GL_ENTRIES, GL_ENTRIES_IX_RECORDER};
                    indexed = crate::platform::sql::indexed_by(&GL_ENTRIES, GL_ENTRIES_IX_RECORDER);
                }
            }
            source_conds(&mut p, &mut conds, &q.sources, &q.exclude_sources);
            let sql = format!(
                "SELECT {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency,
                        SUM(amount), SUM(COALESCE({side}_qty, 0)), SUM(COALESCE({side}_cur_amount, 0))
                 FROM led_core_gl_entries{indexed} WHERE {}
                 GROUP BY {side}_account, {side}_sub1, {side}_sub2, {side}_sub3, {side}_currency",
                conds.join(" AND ")
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let rows = stmt.query_map(refs.as_slice(), |r| {
                Ok(DetailRow {
                    account: r.get(0)?,
                    sub: [r.get(1)?, r.get(2)?, r.get(3)?],
                    currency: r.get(4)?,
                    amount: r.get(5)?,
                    qty: r.get(6)?,
                    cur: r.get(7)?,
                })
            })?;
            side_rows.push(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        let cr = side_rows.pop().unwrap_or_default();
        let dr = side_rows.pop().unwrap_or_default();
        Ok((dr, cr))
    }

    /// The accounts of `q` if its balance at a moment can be read from the ledger folds
    /// (`totals.rs`; the folds hold every row this connection sees, [`ReadCtx::folds`]): the query
    /// must be for one account (its subtree) and every source (a left-out recorder is subtracted by
    /// its own entries, `account_balance_with`). The folds keep the books' full detail (the
    /// account, the three subconto, the currency: [`super::totals::BALANCE_BY_DETAIL`]), so they
    /// serve any grouping, narrowing, account kind and currency. `None` means the rows are read.
    fn totals_fit(&self, q: &AccountQuery, chart: &Chart) -> Result<Option<Vec<String>>> {
        if q.account.is_empty() || !q.sources.is_empty() || !q.exclude_sources.is_empty() {
            return Ok(None);
        }
        codes_under(chart, &q.account).map(Some)
    }

    /// [`ReadCtx::gl_detail`] through `at` from the folds, as net rows (a debit row with a key's
    /// net balance, the rows after `at` reversed; readers take only a key's net): the current
    /// balance of the books less what came after `at`. Both ways read the open keys and what is
    /// after `at`, not the years of the books before it:
    ///
    /// * `net_only` for the account or one object of it (the first subconto, no other narrowing and
    ///   no currency): the net of the whole key, `drv_core_gl_balances` (or the object's rows in
    ///   `drv_core_gl_detail_balances`) less the turnovers of the months after the month of `at`
    ///   (`drv_core_gl_totals` / `drv_core_gl_sub1_totals`, one range of their index) and the
    ///   entries of the month of `at` after it; the rows have only the account;
    /// * otherwise the full detail: every open key of `drv_core_gl_detail_balances` (narrowed by
    ///   the query's subconto) less every entry after `at` (the entry indexes by account and date).
    ///   These are, key by key, the rows the scan would give, so an active-passive account's
    ///   balance expands and a currency account keeps its currency amount exactly as when computed
    ///   from the entries (`balance_rows`).
    fn gl_detail_by_totals(
        &self,
        org: &Id,
        q: &AccountQuery,
        codes: &[String],
        at: MomentBound,
        chart: &Chart,
        net_only: bool,
    ) -> Result<(Vec<DetailRow>, Vec<DetailRow>)> {
        let folds = self.folds()?;
        let by_months = net_only && q.sub_filter[1..].iter().all(Option::is_none);
        let month = kernel::Period::of(at.moment().date);
        // The entries after `at`: those of its month (later months come from the folds) or all of
        // them.
        let (later_dr, later_cr) = self.gl_detail(
            org,
            q,
            Some(at),
            by_months.then(|| MomentBound::end_of_day(month.last_day())),
            Recorders::All,
            chart,
        )?;
        let sub1 = q.sub_filter[0].as_ref();
        let mut dr = Vec::new();
        let mut cr = Vec::new();
        for r in later_dr {
            cr.push(r);
        }
        for r in later_cr {
            dr.push(r);
        }
        if by_months {
            // Account → [net amount, net qty].
            let mut nets: BTreeMap<String, [i64; 2]> = BTreeMap::new();
            let mut read = |sql: &str, sign: i64| -> Result<()> {
                let mut p = SqlParams::new();
                let o = p.push(*org);
                let m = p.push(month.to_string());
                let list = p.push_list(codes.iter().cloned());
                let mut text = sql
                    .replace("{o}", &o)
                    .replace("{m}", &m)
                    .replace("{codes}", &list);
                if let Some(v) = sub1 {
                    let ph = p.push(v.clone());
                    text.push_str(&format!(" AND sub1 = {ph}"));
                }
                text.push_str(" GROUP BY account");
                let mut stmt = folds.conn().prepare_cached(&text)?;
                let refs = p.refs();
                let mut rows = stmt.query(refs.as_slice())?;
                while let Some(r) = rows.next()? {
                    let slot = nets.entry(r.get(0)?).or_default();
                    for (i, v) in slot.iter_mut().enumerate() {
                        *v += sign * r.get::<_, i64>(1 + i)?;
                    }
                }
                Ok(())
            };
            if sub1.is_some() {
                read(
                    "SELECT account, SUM(net_amount), SUM(net_qty) FROM drv_core_gl_detail_balances
                      WHERE org_id = {o} AND account IN {codes}",
                    1,
                )?;
                read(
                    "SELECT account, SUM(dr_amount - cr_amount), SUM(dr_qty - cr_qty)
                       FROM drv_core_gl_sub1_totals
                      WHERE org_id = {o} AND account IN {codes} AND period > {m}",
                    -1,
                )?;
            } else {
                read(
                    "SELECT account, SUM(net_amount), SUM(net_qty) FROM drv_core_gl_balances
                      WHERE org_id = {o} AND account IN {codes}",
                    1,
                )?;
                read(
                    "SELECT account, SUM(dr_amount - cr_amount), SUM(dr_qty - cr_qty)
                       FROM drv_core_gl_totals
                      WHERE org_id = {o} AND account IN {codes} AND period > {m}",
                    -1,
                )?;
            }
            for (account, [net, qty]) in nets {
                if net != 0 || qty != 0 {
                    dr.push(DetailRow {
                        account,
                        sub: [None, None, None],
                        currency: None,
                        amount: net,
                        qty,
                        cur: 0,
                    });
                }
            }
            return Ok((dr, cr));
        }
        // The full detail: the open keys, narrowed by the subconto of the query.
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let list = p.push_list(codes.iter().cloned());
        let mut text = format!(
            "SELECT account, sub1, sub2, sub3, currency, net_amount, net_qty, net_cur
               FROM drv_core_gl_detail_balances WHERE org_id = {o} AND account IN {list}"
        );
        for (i, f) in q.sub_filter.iter().enumerate() {
            if let Some(v) = f {
                let ph = p.push(v.clone());
                text.push_str(&format!(" AND sub{} = {ph}", sql::int(i + 1)));
            }
        }
        // A part of the key a side lacks is the empty text in the folds, `None` in the entries.
        let part = |v: String| (!v.is_empty()).then_some(v);
        let mut stmt = folds.conn().prepare_cached(&text)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            Ok(DetailRow {
                account: r.get(0)?,
                sub: [part(r.get(1)?), part(r.get(2)?), part(r.get(3)?)],
                currency: part(r.get(4)?),
                amount: r.get(5)?,
                qty: r.get(6)?,
                cur: r.get(7)?,
            })
        })?;
        for r in rows {
            dr.push(r?);
        }
        Ok((dr, cr))
    }

    /// Account balance at a bound (`account_balance`).
    pub fn account_balance(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "account_balance");
        let chart = self.chart()?;
        self.account_balance_with(org, q, at, None, &chart)
    }

    pub(crate) fn account_balance_with(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
        exclude_recorder: Option<&Id>,
        chart: &Chart,
    ) -> Result<Vec<AccBalanceRow>> {
        // Without one recorder (a document being posted reads its balances without itself): the
        // folds less that recorder's entries through `at`. The folds hold every recorder, so a
        // posting does not have to sum the history of its accounts.
        let folds = match self.totals_fit(q, chart)? {
            Some(codes) if self.later_is_shorter(org, &codes, at)? => Some(codes),
            _ => None,
        };
        let (dr, cr) = match folds {
            Some(codes) => {
                let (mut dr, mut cr) =
                    self.gl_detail_by_totals(org, q, &codes, at, chart, false)?;
                if let Some(r) = exclude_recorder {
                    let (own_dr, own_cr) =
                        self.gl_detail(org, q, None, Some(at), Recorders::Only(r), chart)?;
                    cr.extend(own_dr);
                    dr.extend(own_cr);
                }
                (dr, cr)
            }
            None => self.gl_detail(
                org,
                q,
                None,
                Some(at),
                Recorders::without(exclude_recorder),
                chart,
            )?,
        };
        Ok(balance_of_detail(dr, cr, q, chart))
    }

    /// [`ReadCtx::account_balance_with`] computed from every entry, never the folds: the reference
    /// side of the tests «the folds = the scan».
    #[cfg(test)]
    pub(crate) fn account_balance_scan(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
        exclude_recorder: Option<&Id>,
        chart: &Chart,
    ) -> Result<Vec<AccBalanceRow>> {
        let recorders = Recorders::without(exclude_recorder);
        let (dr, cr) = self.gl_detail(org, q, None, Some(at), recorders, chart)?;
        Ok(balance_of_detail(dr, cr, q, chart))
    }

    /// Whether the books of `codes` after the month of `at` are no longer than those before it,
    /// counted in months with turnovers (the first and last month of each account in
    /// `drv_core_gl_totals`, two index reads per account). If so, the full-detail balance is read
    /// as the current open keys less the entries after `at`, otherwise from the entries up to `at`,
    /// so the shorter side of the moment is read (a balance at the start of the books is not
    /// computed as the open keys less every entry since). A computation chooses this way; the
    /// interactive read ([`ReadCtx::account_balance_by_folds`]) always takes the folds.
    fn later_is_shorter(&self, org: &Id, codes: &[String], at: MomentBound) -> Result<bool> {
        let folds = self.folds()?;
        let month = kernel::Period::of(at.moment().date);
        let mut first: Option<kernel::Period> = None;
        let mut last: Option<kernel::Period> = None;
        for code in codes {
            for (sql, slot, earlier) in [
                (
                    "SELECT MIN(period) FROM drv_core_gl_totals WHERE org_id = ?1 AND account = ?2",
                    &mut first,
                    true,
                ),
                (
                    "SELECT MAX(period) FROM drv_core_gl_totals WHERE org_id = ?1 AND account = ?2",
                    &mut last,
                    false,
                ),
            ] {
                let found: Option<String> = folds
                    .conn()
                    .prepare_cached(sql)?
                    .query_row(rusqlite::params![org, code], |r| r.get(0))?;
                let Some(found) = found else { continue };
                let p: kernel::Period = found
                    .parse()
                    .map_err(|e| crate::Error::internal(format!("the month `{found}`: {e}")))?;
                if (*slot).is_none_or(|s| if earlier { p < s } else { p > s }) {
                    *slot = Some(p);
                }
            }
        }
        Ok(match (first, last) {
            (Some(first), Some(last)) => month.months_until(last) <= first.months_until(month) + 1,
            _ => true,
        })
    }

    /// [`ReadCtx::account_balance`] read from the folds only: the balance «now» of the account's
    /// open keys less its entries after `at` (O(open keys + the entries after `at`), not the years
    /// of the books before it). It serves an interactive use case (`report.keyBalance.list`). A
    /// query that the folds cannot serve is rejected; it is never read from every entry instead.
    pub fn account_balance_by_folds(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>> {
        let chart = self.chart()?;
        let Some(codes) = self.totals_fit(q, &chart)? else {
            return Err(crate::Error::internal(format!(
                "the balance of `{}` from the folds: they do not serve the query",
                q.account
            )));
        };
        let (dr, cr) = self.gl_detail_by_totals(org, q, &codes, at, &chart, false)?;
        Ok(balance_of_detail(dr, cr, q, &chart))
    }

    /// The net balance (debit − credit) of one object of an account at a moment ([`SubcontoKey`]; a
    /// bounded read): [`ReadCtx::account_net`] of the key.
    pub fn account_net_of(&self, org: &Id, key: &SubcontoKey, at: MomentBound) -> Result<Amount> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "account_net_of");
        self.account_net(org, &key.query(), at)
    }

    /// Balance rows of one object of an account at a moment ([`SubcontoKey`]; a bounded read by the
    /// indexes of the account and its first subconto), by currency if `by_currency`:
    /// [`ReadCtx::account_balance`] of the key's query.
    pub fn account_balance_of(
        &self,
        org: &Id,
        key: &SubcontoKey,
        by_currency: bool,
        at: MomentBound,
    ) -> Result<Vec<AccBalanceRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "account_balance_of");
        let mut q = key.query();
        q.by_currency = by_currency;
        self.account_balance(org, &q, at)
    }

    /// The net balance (debit − credit) of an account subtree at a bound.
    pub fn account_net(&self, org: &Id, q: &AccountQuery, at: MomentBound) -> Result<Amount> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).

        let _read = crate::platform::verdict::capture::method(self.capture_key(), "account_net");
        // The net balance is a sum for any kind of account: take it from the ledger folds when they
        // can serve the query.
        let chart = self.chart()?;
        if let Some(codes) = self.totals_fit(q, &chart)? {
            let mut plain = q.clone();
            plain.group_by_subconto = 0;
            let (dr, cr) = self.gl_detail_by_totals(org, &plain, &codes, at, &chart, true)?;
            let net: i64 =
                dr.iter().map(|r| r.amount).sum::<i64>() - cr.iter().map(|r| r.amount).sum::<i64>();
            return Ok(Amount::from_scaled(net));
        }
        let mut flat = q.clone();
        flat.group_by_subconto = 3;
        Ok(self
            .account_balance(org, &flat, at)?
            .iter()
            .map(AccBalanceRow::net)
            .sum())
    }

    /// Account turnovers for dates `from..=to` (`account_turnovers`).
    pub fn account_turnovers(
        &self,
        org: &Id,
        q: &AccountQuery,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<AccTurnoverRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "account_turnovers");
        let chart = self.chart()?;
        self.account_turnovers_with(org, q, from, to, &chart)
    }

    pub(crate) fn account_turnovers_with(
        &self,
        org: &Id,
        q: &AccountQuery,
        from: NaiveDate,
        to: NaiveDate,
        chart: &Chart,
    ) -> Result<Vec<AccTurnoverRow>> {
        let (dr, cr) = self.gl_detail(
            org,
            q,
            Some(MomentBound::start_of_day(from)),
            Some(MomentBound::end_of_day(to)),
            Recorders::All,
            chart,
        )?;
        let mut groups: BTreeMap<GroupKey, [i64; 6]> = BTreeMap::new();
        for r in dr {
            let g = groups
                .entry(group_key(
                    &r.account,
                    &r.sub,
                    &r.currency,
                    q.group_by_subconto,
                    q.by_currency,
                ))
                .or_default();
            g[0] += r.amount;
            g[2] += r.qty;
            g[4] += r.cur;
        }
        for r in cr {
            let g = groups
                .entry(group_key(
                    &r.account,
                    &r.sub,
                    &r.currency,
                    q.group_by_subconto,
                    q.by_currency,
                ))
                .or_default();
            g[1] += r.amount;
            g[3] += r.qty;
            g[5] += r.cur;
        }
        Ok(groups
            .into_iter()
            .filter(|(_, v)| v.iter().any(|x| *x != 0))
            .map(|((account, sub, currency), v)| AccTurnoverRow {
                account,
                sub,
                currency,
                dr: Amount::from_scaled(v[0]),
                cr: Amount::from_scaled(v[1]),
                qty_dr: Qty::from_scaled(v[2]),
                qty_cr: Qty::from_scaled(v[3]),
                cur_dr: cur_of_query(q, v[4]),
                cur_cr: cur_of_query(q, v[5]),
            })
            .collect())
    }

    /// Balances at a bound, grouped for every leaf account by the subconto key that `key` builds
    /// from its full subconto («Деталізація»: the kinds of an account in any order,
    /// [`SubcontoDetail`]); `None` leaves that full key out. The filters, sources and currency of
    /// `q` apply; its `group_by_subconto` does not.
    ///
    /// Active and passive accounts are split once per group (net). Active-passive ones are expanded
    /// by the full detail, as in [`ReadCtx::account_balance`], but not by turnover-only subconto
    /// kinds ([`crate::app::SubcontoMode::TurnoverOnly`]): a cash flow item keeps no balance to
    /// expand by.
    pub fn account_balance_by(
        &self,
        org: &Id,
        q: &AccountQuery,
        at: MomentBound,
        chart: &Chart,
        key: &dyn Fn(&str, &Subs) -> Option<Subs>,
    ) -> Result<Vec<AccBalanceRow>> {
        let (dr, cr) = self.gl_detail(org, q, None, Some(at), Recorders::All, chart)?;
        // Net per expansion key (account, full subconto without the turnover-only kinds, currency)
        // and its group (subconto key, currency of the query).
        type Expansion = (GroupKey, Subs, Option<String>);
        let mut detail: BTreeMap<Expansion, (i64, i64, i64)> = BTreeMap::new();
        for (rows, sign) in [(dr, 1i64), (cr, -1i64)] {
            for r in rows {
                let Some(group) = key(&r.account, &r.sub) else {
                    continue;
                };
                let expand = self.expansion_key(chart, &r.account, &r.sub);
                let shown = if q.by_currency {
                    r.currency.clone()
                } else {
                    None
                };
                let e = detail
                    .entry(((r.account, expand, r.currency), group, shown))
                    .or_default();
                e.0 += sign * r.amount;
                e.1 += sign * r.qty;
                e.2 += sign * r.cur;
            }
        }
        // (dr, cr, net, qty, cur) per (account, group key, currency)
        let mut groups: BTreeMap<GroupKey, (i64, i64, i64, i64, i64)> = BTreeMap::new();
        for (((account, _, _), group, currency), (net, qty, cur)) in detail {
            let kind = chart
                .get(&account)
                .map(|a| a.kind)
                .unwrap_or(AccountKind::ActivePassive);
            let g = groups.entry((account, group, currency)).or_default();
            if kind == AccountKind::ActivePassive {
                let (d, c) = split_scaled(kind, net);
                g.0 += d;
                g.1 += c;
            }
            g.2 += net;
            g.3 += qty;
            g.4 += cur;
        }
        Ok(groups
            .into_iter()
            .filter_map(|((account, sub, currency), (gdr, gcr, net, qty, cur))| {
                let kind = chart
                    .get(&account)
                    .map(|a| a.kind)
                    .unwrap_or(AccountKind::ActivePassive);
                let (d, c) = if kind == AccountKind::ActivePassive {
                    (gdr, gcr)
                } else {
                    split_scaled(kind, net)
                };
                (d != 0 || c != 0 || qty != 0 || cur != 0).then(|| AccBalanceRow {
                    account,
                    sub,
                    currency,
                    dr: Amount::from_scaled(d),
                    cr: Amount::from_scaled(c),
                    qty: Qty::from_scaled(qty),
                    cur_amount: cur_of_query(q, cur),
                })
            })
            .collect())
    }

    /// Turnovers for dates `from..=to` grouped by the subconto key `key` builds from the full
    /// subconto of every leaf account (see [`ReadCtx::account_balance_by`]).
    pub fn account_turnovers_by(
        &self,
        org: &Id,
        q: &AccountQuery,
        from: NaiveDate,
        to: NaiveDate,
        chart: &Chart,
        key: &dyn Fn(&str, &Subs) -> Option<Subs>,
    ) -> Result<Vec<AccTurnoverRow>> {
        let mut full = q.clone();
        full.group_by_subconto = 3;
        let mut groups: BTreeMap<GroupKey, [i64; 6]> = BTreeMap::new();
        for r in self.account_turnovers_with(org, &full, from, to, chart)? {
            let Some(group) = key(&r.account, &r.sub) else {
                continue;
            };
            let g = groups.entry((r.account, group, r.currency)).or_default();
            for (a, v) in g.iter_mut().zip([
                r.dr.to_scaled(),
                r.cr.to_scaled(),
                r.qty_dr.to_scaled(),
                r.qty_cr.to_scaled(),
                r.cur_dr.to_scaled(),
                r.cur_cr.to_scaled(),
            ]) {
                *a += v;
            }
        }
        Ok(groups
            .into_iter()
            .filter(|(_, v)| v.iter().any(|x| *x != 0))
            .map(|((account, sub, currency), v)| AccTurnoverRow {
                account,
                sub,
                currency,
                dr: Amount::from_scaled(v[0]),
                cr: Amount::from_scaled(v[1]),
                qty_dr: Qty::from_scaled(v[2]),
                qty_cr: Qty::from_scaled(v[3]),
                cur_dr: Amount::from_scaled(v[4]),
                cur_cr: Amount::from_scaled(v[5]),
            })
            .collect())
    }

    /// The full subconto of a leaf account without the values of its turnover-only kinds: the
    /// detail an active-passive account is expanded by.
    fn expansion_key(&self, chart: &Chart, account: &str, sub: &Subs) -> Subs {
        let mut out = sub.clone();
        if let Some(acc) = chart.get(account) {
            for (i, kind) in acc.subconto.iter().enumerate().take(3) {
                if self.app().is_turnover_only(kind) {
                    out[i] = None;
                }
            }
        }
        out
    }

    /// Turnovers of an account subtree against corresponding accounts (`corr_turnovers`).
    /// Entries between two sub-accounts of the subtree appear on both sides.
    pub fn corr_turnovers(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<CorrRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "corr_turnovers");
        let chart = self.chart()?;
        let codes = codes_under(&chart, account)?;
        let set: HashSet<&str> = codes.iter().map(String::as_str).collect();
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let f = p.push(from);
        let t = p.push(to);
        let l1 = p.push_list(codes.iter().cloned());
        let l2 = p.push_list(codes.iter().cloned());
        let sql = format!(
            "SELECT COALESCE(dr_account, ''), COALESCE(cr_account, ''), SUM(amount) FROM led_core_gl_entries
             WHERE org_id = {o} AND date >= {f} AND date <= {t} AND (dr_account IN {l1} OR cr_account IN {l2})
             GROUP BY dr_account, cr_account"
        );
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut acc: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
        for row in rows {
            let (d, c, sum) = row?;
            if set.contains(d.as_str()) {
                acc.entry((d.clone(), c.clone())).or_default().0 += sum;
            }
            if set.contains(c.as_str()) {
                acc.entry((c, d)).or_default().1 += sum;
            }
        }
        Ok(acc
            .into_iter()
            .filter(|(_, (d, c))| *d != 0 || *c != 0)
            .map(|((account, corr), (d, c))| CorrRow {
                account,
                corr,
                dr: Amount::from_scaled(d),
                cr: Amount::from_scaled(c),
            })
            .collect())
    }

    /// Turnovers of an account subtree against corresponding accounts, with the subconto of both
    /// sides and (optionally) the source. Amounts keep their sign: a red storno entry gives a
    /// negative turnover on its own side. Entries between two sub-accounts of the queried subtree
    /// appear on both sides, as in [`ReadCtx::corr_turnovers`].
    ///
    /// When only the turnovers of an account by corresponding account are asked for (no analytics,
    /// source, recorder or periodicity), the whole months of the period are read from the folds
    /// (`drv_core_gl_corr_totals`, [`super::totals::BY_CORR`]: O(months × pairs of accounts),
    /// regardless of how many entries the months have) and the days of its first and last month
    /// outside those months from the entries (the income statement of a year, the previous year's
    /// income for the profit tax).
    pub fn corr_turnovers_by_subconto(
        &self,
        org: &Id,
        q: &CorrQuery,
    ) -> Result<Vec<CorrDetailRow>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "corr_turnovers_by_subconto",
        );
        let chart = self.chart()?;
        let plain = q.group_by_subconto == 0
            && q.group_by_corr_subconto == 0
            && q.sub_filter.iter().all(Option::is_none)
            && q.corr_sub_filter.iter().all(Option::is_none)
            && !q.by_source
            && q.sources.is_empty()
            && q.exclude_sources.is_empty()
            && matches!(q.periodicity, Periodicity::None)
            && !q.by_recorder
            && !q.by_side;
        // The whole months of the period.
        let first = kernel::Period::of(q.from);
        let first = if q.from == first.first_day() {
            first
        } else {
            first.next()
        };
        let last = kernel::Period::of(q.to);
        let last = if q.to == last.last_day() {
            last
        } else {
            last.prev()
        };
        if !plain || first > last {
            return self.corr_turnovers_of_entries(org, q, &chart);
        }
        // Taken before reading the edge days, so both see one state of the books (`ledger::folds`).
        let folds = self.folds()?;
        // (account, corr) → (debit, credit)
        let mut acc: BTreeMap<(String, String), (i64, i64)> = BTreeMap::new();
        let mut add = |rows: Vec<CorrDetailRow>| {
            for r in rows {
                let e = acc.entry((r.account, r.corr)).or_default();
                e.0 += r.dr.to_scaled();
                e.1 += r.cr.to_scaled();
            }
        };
        if q.from < first.first_day() {
            let mut edge = q.clone();
            edge.to = first.prev().last_day();
            add(self.corr_turnovers_of_entries(org, &edge, &chart)?);
        }
        if last.last_day() < q.to {
            let mut edge = q.clone();
            edge.from = last.next().first_day();
            add(self.corr_turnovers_of_entries(org, &edge, &chart)?);
        }
        let mut p = SqlParams::new();
        let o = p.push(*org);
        let own = p.push_list(codes_under(&chart, &q.account)?);
        let f = p.push(first.to_string());
        let t = p.push(last.to_string());
        let mut text = format!(
            "SELECT account, corr, SUM(dr_amount), SUM(cr_amount) FROM drv_core_gl_corr_totals
              WHERE org_id = {o} AND account IN {own} AND period BETWEEN {f} AND {t}"
        );
        if let Some(c) = &q.corr {
            let l = p.push_list(codes_under(&chart, c)?);
            text.push_str(&format!(" AND corr IN {l}"));
        }
        text.push_str(" GROUP BY account, corr");
        {
            let mut stmt = folds.conn().prepare_cached(&text)?;
            let refs = p.refs();
            let mut rows = stmt.query(refs.as_slice())?;
            while let Some(r) = rows.next()? {
                let e = acc.entry((r.get(0)?, r.get(1)?)).or_default();
                e.0 += r.get::<_, i64>(2)?;
                e.1 += r.get::<_, i64>(3)?;
            }
        }
        Ok(acc
            .into_iter()
            .filter(|(_, (d, c))| *d != 0 || *c != 0)
            .map(|((account, corr), (d, c))| CorrDetailRow {
                account,
                sub: Default::default(),
                corr,
                corr_sub: Default::default(),
                source: None,
                period: None,
                recorder: None,
                dr: Amount::from_scaled(d),
                cr: Amount::from_scaled(c),
                carrier: None,
                dims: CarriedDims::NONE,
            })
            .collect())
    }

    /// The turnovers of [`ReadCtx::corr_turnovers_by_subconto`] read from the ledger rows
    /// (`led_core_gl_entries`): what the correspondence fold (`drv_core_gl_corr_totals`, whole
    /// months by account and correspondent) does not hold, namely queries with analytics, sources,
    /// periodicity or recorders, and the days of the months at the edges of the period. It is not a
    /// second way to read the fold: the proptest in `saldo.rs` uses it as the reference to compare
    /// the fold with.
    pub(super) fn corr_turnovers_of_entries(
        &self,
        org: &Id,
        q: &CorrQuery,
        chart: &Chart,
    ) -> Result<Vec<CorrDetailRow>> {
        let own = codes_under(chart, &q.account)?;
        let corr_codes = match &q.corr {
            Some(c) => Some(codes_under(chart, c)?),
            None => None,
        };
        let mut acc: BTreeMap<CorrKey, (i64, i64)> = BTreeMap::new();
        for (own_side, other) in [("dr", "cr"), ("cr", "dr")] {
            let mut p = SqlParams::new();
            let o = p.push(*org);
            let f = p.push(q.from);
            let t = p.push(q.to);
            let list = p.push_list(own.iter().cloned());
            let mut conds = vec![
                format!("org_id = {o}"),
                format!("date >= {f}"),
                format!("date <= {t}"),
                format!("{own_side}_account IN {list}"),
            ];
            if let Some(codes) = &corr_codes {
                let l = p.push_list(codes.iter().cloned());
                // `+`: the other side's term uses no index, so the search goes by the own side's
                // index, in whatever order the indexes were created (`golden_tests::plans`)
                conds.push(format!("+{other}_account IN {l}"));
            }
            for (i, v) in q.sub_filter.iter().enumerate() {
                if let Some(v) = v {
                    let ph = p.push(v.clone());
                    conds.push(format!("{own_side}_sub{} = {ph}", sql::int(i + 1)));
                }
            }
            for (i, v) in q.corr_sub_filter.iter().enumerate() {
                if let Some(v) = v {
                    let ph = p.push(v.clone());
                    conds.push(format!("+{other}_sub{} = {ph}", sql::int(i + 1)));
                }
            }
            source_conds(&mut p, &mut conds, &q.sources, &q.exclude_sources);
            // Uses the same period expressions as the register turnovers (`registers.rs`).
            let period_col = match q.periodicity {
                Periodicity::None => "NULL",
                Periodicity::Day => "date",
                Periodicity::Month => "substr(date, 1, 7) || '-01'",
            };
            let recorder_col = if q.by_recorder { "recorder_id" } else { "NULL" };
            let carrier_col = match (q.by_side, own_side) {
                (false, _) => "NULL",
                (true, "dr") => "dr_carrier",
                (true, _) => "cr_carrier",
            };
            let dims_col = match (q.by_side, own_side) {
                (false, _) => "NULL",
                (true, "dr") => "dr_dims",
                (true, _) => "cr_dims",
            };
            let sql = format!(
                "SELECT {own_side}_account, {own_side}_sub1, {own_side}_sub2, {own_side}_sub3,
                        COALESCE({other}_account, ''), {other}_sub1, {other}_sub2, {other}_sub3,
                        source, {period_col}, {recorder_col}, {carrier_col}, {dims_col}, SUM(amount)
                 FROM led_core_gl_entries WHERE {}
                 GROUP BY {own_side}_account, {own_side}_sub1, {own_side}_sub2, {own_side}_sub3,
                          {other}_account, {other}_sub1, {other}_sub2, {other}_sub3, source,
                          {period_col}, {recorder_col}, {carrier_col}, {dims_col}",
                conds.join(" AND ")
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let rows = stmt.query_map(refs.as_slice(), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    [r.get(1)?, r.get(2)?, r.get(3)?],
                    r.get::<_, String>(4)?,
                    [r.get(5)?, r.get(6)?, r.get(7)?],
                    r.get::<_, MovementSource>(8)?,
                    r.get::<_, Option<NaiveDate>>(9)?,
                    r.get::<_, Option<Id>>(10)?,
                    (
                        r.get::<_, Option<Id>>(11)?,
                        r.get::<_, Option<DimSetKey>>(12)?,
                    ),
                    r.get::<_, i64>(13)?,
                ))
            })?;
            for row in rows {
                let (account, sub, corr, corr_sub, source, period, recorder, (carrier, dims), sum): CorrSqlRow =
                    row?;
                let cut = |s: [Option<String>; 3], n: usize| -> [Option<String>; 3] {
                    let mut out: [Option<String>; 3] = Default::default();
                    for (i, v) in s.into_iter().enumerate().take(n) {
                        out[i] = v;
                    }
                    out
                };
                let key = (
                    account,
                    cut(sub, q.group_by_subconto),
                    corr,
                    cut(corr_sub, q.group_by_corr_subconto),
                    q.by_source.then_some(source),
                    period,
                    recorder,
                    (carrier, CarriedDims::of(dims)),
                );
                let e = acc.entry(key).or_default();
                if own_side == "dr" {
                    e.0 += sum;
                } else {
                    e.1 += sum;
                }
            }
        }
        Ok(acc
            .into_iter()
            .filter(|(_, (d, c))| *d != 0 || *c != 0)
            .map(
                |(
                    (account, sub, corr, corr_sub, source, period, recorder, (carrier, dims)),
                    (d, c),
                )| {
                    CorrDetailRow {
                        account,
                        sub,
                        corr,
                        corr_sub,
                        source,
                        period,
                        recorder,
                        dr: Amount::from_scaled(d),
                        cr: Amount::from_scaled(c),
                        carrier,
                        dims,
                    }
                },
            )
            .collect())
    }

    /// The entries of one object of an account ([`SubcontoKey`]; a bounded read by the indexes of
    /// the account and its first subconto), dated `from..=to` if given, in the order of
    /// [`ReadCtx::gl_entries`].
    pub fn key_entries(
        &self,
        org: &Id,
        key: &SubcontoKey,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<StoredGlEntry>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "key_entries");
        let q = key.query();
        self.gl_entries(&EntryQuery {
            org: Some(*org),
            from,
            to,
            account: Some(q.account),
            sub_filter: q.sub_filter,
            ..Default::default()
        })
    }

    /// Lists the entries ordered by moment and line.
    pub fn gl_entries(&self, q: &EntryQuery) -> Result<Vec<StoredGlEntry>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).

        let _read = crate::platform::verdict::capture::method(self.capture_key(), "gl_entries");
        let chart = if q.account.is_some() || q.dr.is_some() || q.cr.is_some() {
            Some(self.chart()?)
        } else {
            None
        };
        let mut p = SqlParams::new();
        let sql = gl_entries_sql(q, chart.as_ref(), &mut p)?;
        let mut stmt = self.conn().prepare_cached(&sql)?;
        let refs = p.refs();
        let rows = stmt.query_map(refs.as_slice(), stored_entry)?;
        let mut out: Vec<StoredGlEntry> = rows.collect::<rusqlite::Result<_>>()?;
        let app = self.app();
        in_step_order(
            &mut out,
            |a, b| a.moment == b.moment && a.recorder_id == b.recorder_id,
            |e| source_rank_of(app, &e.source),
        );
        Ok(out)
    }

    /// An organization's entries with an account (and its sub-accounts) on either side, dated
    /// `from..=to`, with source `source` when given, in the order of [`ReadCtx::gl_entries`]. It
    /// reads by the side indexes `(org_id, account, date)` (`led_core_gl_entries__ix_dr`, `_cr`),
    /// so it is bounded by account × period and never reads all of the organization's entries (the
    /// test `account_entries_read_by_the_indexes_of_the_sides`).
    pub fn account_entries(
        &self,
        org: &Id,
        account: &str,
        from: NaiveDate,
        to: NaiveDate,
        source: Option<&str>,
    ) -> Result<Vec<StoredGlEntry>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "account_entries");
        self.gl_entries(&account_entries_query(org, account, from, to, source))
    }

    /// The net balance (debit − credit) of an account at a moment by its second subconto alone,
    /// such as the goods of one store on 282 (subconto «item, warehouse») without the item. It
    /// reads by the partial indexes of the second subconto (`led_core_gl_entries__ix_dr_sub2`,
    /// `_cr_sub2`), bounded by the store. It works only for the accounts of
    /// [`SECOND_SUBCONTO_KEYED`]; another account is an error, since it would read every entry of
    /// the account. [`ReadCtx::account_net`] of the query `sub(1, second)` gives the same amount.
    pub fn account_net_by_second(
        &self,
        org: &Id,
        account: &str,
        second: AnyItemRef,
        at: MomentBound,
    ) -> Result<Amount> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "account_net_by_second");
        let mut total = 0i64;
        for (side, sign) in [("dr", 1i64), ("cr", -1i64)] {
            let mut p = SqlParams::new();
            let sql = by_subconto_sql(
                Keyed::SECOND,
                side,
                account,
                org,
                Some(&second.id()),
                None,
                at,
                &mut p,
            )?;
            total += sign * self.sum_of(&sql, &p)?;
        }
        Ok(Amount::from_scaled(total))
    }

    /// The turnovers `(debit, credit)` of an account by its third subconto alone, in the moments
    /// after `after` (`None`: from the start) through `through`, such as one object of costs on 23
    /// (subconto «expense item, division, product») across every expense item and division. It
    /// reads by the partial indexes of the third subconto (`led_core_gl_entries__ix_dr_sub3`,
    /// `_cr_sub3`), bounded by the object; the balance is their difference from the start. `third`
    /// `None` means the entries without a third subconto (the pool «без об'єкта» of 23), read by
    /// the same index (`IS NULL`). It works only for the accounts of [`THIRD_SUBCONTO_KEYED`]
    /// (another account is an error); [`ReadCtx::account_net`] of the query `sub(2, third)` gives
    /// the same balance.
    pub fn account_turnover_by_third(
        &self,
        org: &Id,
        account: &str,
        third: Option<AnyItemRef>,
        after: Option<MomentBound>,
        through: MomentBound,
    ) -> Result<(Amount, Amount)> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "account_turnover_by_third",
        );
        let third = third.map(|t| t.id());
        let mut sums = [0i64; 2];
        for (i, side) in ["dr", "cr"].into_iter().enumerate() {
            let mut p = SqlParams::new();
            let sql = by_subconto_sql(
                Keyed::THIRD,
                side,
                account,
                org,
                third.as_ref(),
                after,
                through,
                &mut p,
            )?;
            sums[i] = self.sum_of(&sql, &p)?;
        }
        Ok((Amount::from_scaled(sums[0]), Amount::from_scaled(sums[1])))
    }

    /// Runs a query of [`by_subconto_sql`] and returns its single sum.
    fn sum_of(&self, sql: &str, p: &SqlParams) -> Result<i64> {
        let refs = p.refs();
        Ok(self
            .conn()
            .prepare_cached(sql)?
            .query_row(refs.as_slice(), |r| r.get(0))?)
    }
}

/// The accounts whose second subconto is a key of their balance, with a partial index on each side
/// by it (`led_core_gl_entries__ix_dr_sub2`, `_cr_sub2` in the declaration
/// [`crate::platform::storage::tables::GL_ENTRIES`], predicate `<side>_account = '<code>'`): 282
/// «Товари в торгівлі» by store (subconto «item, warehouse»; the average markup of a store, П(С)БО
/// 9 п. 22). The predicate names the code as a literal, so the query does too
/// ([`net_by_second_sql`]): SQLite uses a partial index only for the same literal term.
pub const SECOND_SUBCONTO_KEYED: &[&str] = &["282"];

/// The accounts whose third subconto is a key of their turnovers and balance, with a partial index
/// on each side by it (`led_core_gl_entries__ix_dr_sub3`, `_cr_sub3` in the declaration
/// [`crate::platform::storage::tables::GL_ENTRIES`], predicate `<side>_account = '<code>'`): 23
/// «Виробництво» by object of costs (subconto «expense item, division, product»; the work in
/// progress of a service is counted by its object). The query names the code as a literal, as for
/// [`SECOND_SUBCONTO_KEYED`].
pub const THIRD_SUBCONTO_KEYED: &[&str] = &["23"];

/// A subconto that keys the reads of some accounts by its partial indexes.
#[derive(Clone, Copy)]
struct Keyed {
    /// The subconto number (column `<side>_sub<n>`).
    n: u8,
    accounts: &'static [&'static str],
    read: &'static str,
}

impl Keyed {
    const SECOND: Keyed = Keyed {
        n: 2,
        accounts: SECOND_SUBCONTO_KEYED,
        read: "account_net_by_second",
    };
    const THIRD: Keyed = Keyed {
        n: 3,
        accounts: THIRD_SUBCONTO_KEYED,
        read: "account_turnover_by_third",
    };
}

/// The query of [`ReadCtx::account_entries`].
fn account_entries_query(
    org: &Id,
    account: &str,
    from: NaiveDate,
    to: NaiveDate,
    source: Option<&str>,
) -> EntryQuery {
    EntryQuery {
        org: Some(*org),
        from: Some(from),
        to: Some(to),
        account: Some(account.to_string()),
        source: source.map(MovementSource::from),
        ..Default::default()
    }
}

/// The sum of one side of an account by a keyed subconto ([`ReadCtx::account_net_by_second`],
/// [`ReadCtx::account_turnover_by_third`]) in the moments after `after` through `through`, with the
/// account written as the literal of its partial index predicate.
#[expect(
    clippy::too_many_arguments,
    reason = "the parts of one query of the two reads; a struct of them would only name them again"
)]
fn by_subconto_sql(
    keyed: Keyed,
    side: &'static str,
    account: &str,
    org: &Id,
    key: Option<&Id>,
    after: Option<MomentBound>,
    through: MomentBound,
    p: &mut SqlParams,
) -> Result<String> {
    let Some(code) = keyed.accounts.iter().find(|c| **c == account) else {
        return Err(Error::Internal(format!(
            "{}: рахунок {account} не має індексу {}-ї аналітики",
            keyed.read, keyed.n
        )));
    };
    let n = sql::int(keyed.n);
    // The account is written as the literal of its partial index predicate: it is one of the keyed
    // account constants, never a value from a request.
    let code = sql::Sql::lit(code);
    let o = p.push(*org);
    // Without a key, take the entries without this subconto (NULL), by the same partial index.
    let k = match key {
        Some(key) => format!("= {}", p.push(key.to_string())),
        None => "IS NULL".to_string(),
    };
    let mut bound = p.included(through, "");
    if let Some(after) = after {
        bound = format!("{bound} AND {}", p.excluded(after, ""));
    }
    // INDEXED BY: use the partial index in any database, with or without statistics; without them
    // SQLite uses the account index (every entry of the account) for the entries without the
    // subconto
    Ok(format!(
        "SELECT COALESCE(SUM(amount), 0) FROM led_core_gl_entries
         INDEXED BY led_core_gl_entries__ix_{side}_sub{n}
         WHERE org_id = {o} AND {side}_account = '{}' AND {side}_sub{n} {k} AND {bound}",
        code.sql_text()
    ))
}

/// The SQL of [`ReadCtx::gl_entries`] (its parameters go into `p`); `chart` is given when the query
/// names an account.
fn gl_entries_sql(q: &EntryQuery, chart: Option<&Chart>, p: &mut SqlParams) -> Result<String> {
    let mut conds: Vec<String> = Vec::new();
    // An account of an organization is read by the sides (below), the organization there.
    if let Some(o) = &q.org
        && q.account.is_none()
    {
        let ph = p.push(*o);
        conds.push(format!("org_id = {ph}"));
    }
    if let Some(f) = q.from {
        let ph = p.push(f);
        conds.push(format!("date >= {ph}"));
    }
    if let Some(t) = q.to {
        let ph = p.push(t);
        conds.push(format!("date <= {ph}"));
    }
    if let Some(r) = &q.recorder {
        let ph = p.push(*r);
        conds.push(format!("recorder_id = {ph}"));
    }
    if let Some(s) = &q.source {
        let ph = p.push(s.clone());
        conds.push(format!("source = {ph}"));
    }
    source_conds(p, &mut conds, &q.sources, &q.exclude_sources);
    if let (Some(chart), Some(a)) = (&chart, &q.account) {
        let codes = codes_under(chart, a)?;
        let side_cond = |side: &str, p: &mut SqlParams| {
            let list = p.push_list(codes.iter().cloned());
            let mut c = vec![format!("{side}_account IN {list}")];
            for (i, f) in q.sub_filter.iter().enumerate() {
                if let Some(v) = f {
                    let ph = p.push(v.clone());
                    c.push(format!("{side}_sub{} = {ph}", sql::int(i + 1)));
                }
            }
            format!("({})", c.join(" AND "))
        };
        let debit = side_cond("dr", p);
        let credit = side_cond("cr", p);
        // Each side is searched by its own index (`led_core_gl_entries__ix_dr`, `_cr`, `_dr_sub`,
        // `_cr_sub`: organization, account, first subconto, date), and the rows are then read by
        // id. With `org_id = ? AND (debit OR credit)`, SQLite (the databases are not ANALYZEd)
        // would read every entry of the organization by the organization alone: ≈ 75 ms a query on
        // a full database, and the depreciation of one month runs 56 queries. The rows are the same
        // (the ids of either side), and the ORDER BY below sets their order.
        if let Some(o) = &q.org {
            let mut within = vec![format!("org_id = {}", p.push(*o))];
            if let Some(f) = q.from {
                let ph = p.push(f);
                within.push(format!("date >= {ph}"));
            }
            if let Some(t) = q.to {
                let ph = p.push(t);
                within.push(format!("date <= {ph}"));
            }
            let within = within.join(" AND ");
            conds.push(format!(
                "id IN (SELECT id FROM led_core_gl_entries WHERE {within} AND {debit} \
                 UNION ALL SELECT id FROM led_core_gl_entries WHERE {within} AND {credit})"
            ));
        } else {
            conds.push(format!("({debit} OR {credit})"));
        }
    }
    if let Some(ids) = &q.ids {
        let list = p.push_list(ids.iter().copied());
        conds.push(format!("id IN {list}"));
    }
    let dr = match (&chart, &q.dr) {
        (Some(chart), Some(a)) => Some(codes_under(chart, a)?),
        _ => None,
    };
    let cr = match (&chart, &q.cr) {
        (Some(chart), Some(a)) => Some(codes_under(chart, a)?),
        _ => None,
    };
    // When both sides are named, SQLite estimates the indexes `led_core_gl_entries__ix_dr` and
    // `_cr` equally (the databases have no statistics) and would break the tie by the order they
    // were created in (`golden_tests::plans`). The side with the shorter list (the debit if they
    // are equal) searches by its index; the other is only a filter (`+`: no index takes the term),
    // and the rows are the same.
    let by_credit = matches!((&dr, &cr), (Some(d), Some(c)) if c.len() < d.len());
    let both = dr.is_some() && cr.is_some();
    let dr_plus = if both && by_credit { "+" } else { "" };
    let cr_plus = if both && !by_credit { "+" } else { "" };
    if let Some(codes) = dr {
        let list = p.push_list(codes);
        conds.push(format!("{dr_plus}dr_account IN {list}"));
    }
    if let Some(codes) = cr {
        let list = p.push_list(codes);
        conds.push(format!("{cr_plus}cr_account IN {list}"));
    }
    let where_sql = if conds.is_empty() {
        "1".to_string()
    } else {
        conds.join(" AND ")
    };
    let limit = q
        .limit
        .map(|l| format!(" LIMIT {}", sql::int(l.max(0))))
        .unwrap_or_default();
    // Select every column of the declaration and read it by its position ([`stored_entry`]).
    // `ReadCtx::gl_entries` then puts a document's entries in the order they were written: its own
    // first, then the closing steps in their order, not by the text of their codes. This is done in
    // Rust, not SQL, because a rank in `ORDER BY` would cost every query of the books an expression
    // per row. A page (`limit`) is cut in SQL order and ordered within itself.
    Ok(format!(
        "SELECT {cols} FROM led_core_gl_entries WHERE {where_sql}
         ORDER BY date, seq, recorder_id, source <> 'primary', source, line_no, id{limit}",
        cols = GlEntryRow::SELECT,
    ))
}

impl ReadCtx<'_> {
    /// The turnovers of the leaf accounts under `account` from `from` (`None`: from the beginning)
    /// to the end of `to`, by the function account they belong to ([`GlEntry::origin`]): the debits
    /// that carry an origin, and every credit, keyed by its origin or, without one, by the
    /// corresponding debit account and its subconto (the write-off «Дт 92 Кт 811» belongs to 92).
    /// Entries of the document `skip` (the closing being written) are left out. The class 8 closing
    /// writes off what is left per function account, with its cost object and set
    /// (`origin_carrier`, `origin_dims`).
    pub fn origin_turnovers(
        &self,
        org: &Id,
        account: &str,
        from: Option<NaiveDate>,
        to: NaiveDate,
        skip: Option<Id>,
    ) -> Result<Vec<OriginTurnover>> {
        let chart = self.chart()?;
        let codes = codes_under(&chart, account)?;
        if codes.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for debit in [true, false] {
            let mut p = SqlParams::new();
            let org_ph = p.push(*org);
            let to_ph = p.push(to);
            let list = p.push_list(codes.iter().cloned());
            let mut window = String::new();
            if let Some(from) = from {
                window.push_str(&format!(" AND date >= {}", p.push(from)));
            }
            if let Some(skip) = skip {
                window.push_str(&format!(" AND recorder_id <> {}", p.push(skip)));
            }
            // The side being read and the origin a row on it belongs to: its own or, for a credit
            // without one, the corresponding debit account and its subconto; a debit without an
            // origin is left out.
            let side = if debit { "dr" } else { "cr" };
            let other = if debit { "cr" } else { "dr" };
            let with_origin = if debit {
                " AND origin_account IS NOT NULL"
            } else {
                ""
            };
            let sql = format!(
                "SELECT {side}_account, {side}_sub1, {side}_sub2, {side}_sub3,
                        COALESCE(origin_account, {other}_account),
                        CASE WHEN origin_account IS NULL THEN {other}_sub1 ELSE origin_sub1 END,
                        CASE WHEN origin_account IS NULL THEN {other}_sub2 ELSE origin_sub2 END,
                        CASE WHEN origin_account IS NULL THEN {other}_sub3 ELSE origin_sub3 END,
                        CASE WHEN origin_account IS NULL THEN {other}_carrier ELSE origin_carrier END,
                        CASE WHEN origin_account IS NULL THEN {other}_dims ELSE origin_dims END,
                        SUM(amount)
                 FROM led_core_gl_entries
                 WHERE org_id = {org_ph} AND date <= {to_ph} AND {side}_account IN {list}{with_origin}{window}
                 GROUP BY 1, 2, 3, 4, 5, 6, 7, 8, 9, 10"
            );
            let mut stmt = self.conn().prepare_cached(&sql)?;
            let refs = p.refs();
            let rows = stmt.query_map(refs.as_slice(), |r| {
                Ok(OriginTurnover {
                    account: r.get(0)?,
                    sub: [r.get(1)?, r.get(2)?, r.get(3)?],
                    debit,
                    origin: EntryOrigin {
                        account: Account::stored(
                            r.get::<_, Option<String>>(4)?.unwrap_or_default(),
                        ),
                        sub: [r.get(5)?, r.get(6)?, r.get(7)?],
                        carrier: r.get(8)?,
                        dims: r.get(9)?,
                    },
                    amount: Amount::from_scaled(r.get(10)?),
                })
            })?;
            out.extend(rows.collect::<rusqlite::Result<Vec<_>>>()?);
        }
        Ok(out)
    }

    /// All entries of a document (primary and derived).
    pub fn recorder_entries(&self, recorder: &Id) -> Result<Vec<StoredGlEntry>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "recorder_entries");
        self.gl_entries(&EntryQuery {
            recorder: Some(*recorder),
            ..Default::default()
        })
    }
}

/// The rank of an entry's or movement's source in a document's order: 0 for the document's own
/// (`primary`), `i + 1` for the closing step at place `i` of [`crate::App::closing_steps`] (sorted
/// by `order`), and after the steps for any other source (a calculator). So the entries of
/// «Закриття місяця» read in step order (the closing of 901 to 791 after the steps that debit 901),
/// not by the text of their codes.
pub(crate) fn source_rank_of(app: &crate::App, source: &str) -> usize {
    if source == "primary" {
        return 0;
    }
    let steps = app.closing_steps();
    match steps.iter().position(|s| s.code() == source) {
        Some(i) => i + 1,
        None => steps.len() + 1,
    }
}

/// Sorts every run of `same` neighbouring rows (one moment of one recorder; the rows are read in
/// that order) by `rank`, keeping the order within a rank (the sort is stable).
pub(crate) fn in_step_order<T>(
    rows: &mut [T],
    same: impl Fn(&T, &T) -> bool,
    rank: impl Fn(&T) -> usize,
) {
    let mut i = 0;
    while i < rows.len() {
        let mut j = i + 1;
        while j < rows.len() && same(&rows[i], &rows[j]) {
            j += 1;
        }
        rows[i..j].sort_by_key(&rank);
        i = j;
    }
}

/// The positions of a GL entry's columns in a row read with the `SELECT` generated from its
/// declaration ([`GlEntryRow`], [`crate::platform::ledger::columns::column_at`]), computed at
/// compile time. The readers of the ledger module also name the columns through them
/// ([`name`](at::name)), because a hand-written list of columns drifts (`book-column-lists`).
pub(super) mod at {
    use crate::platform::ledger::columns::{BookColumns, GlEntryRow, column_at};

    /// The name of the column at `place`.
    pub fn name(place: usize) -> &'static str {
        <GlEntryRow<'static> as BookColumns>::COLUMNS[place].name
    }

    const fn at(name: &str) -> usize {
        column_at(<GlEntryRow<'static> as BookColumns>::COLUMNS, name)
    }

    pub const ID: usize = at("id");
    pub const RECORDER: usize = at("recorder_id");
    pub const LINE_NO: usize = at("line_no");
    pub const SOURCE: usize = at("source");
    pub const ORG: usize = at("org_id");
    pub const DATE: usize = at("date");
    pub const SEQ: usize = at("seq");
    pub const DR: usize = at("dr_account");
    pub const CR: usize = at("cr_account");
    pub const AMOUNT: usize = at("amount");
    pub const DR_SUB: [usize; 3] = [at("dr_sub1"), at("dr_sub2"), at("dr_sub3")];
    pub const CR_SUB: [usize; 3] = [at("cr_sub1"), at("cr_sub2"), at("cr_sub3")];
    pub const DR_QTY: usize = at("dr_qty");
    pub const CR_QTY: usize = at("cr_qty");
    /// The currency of a side and its amount.
    pub const DR_CUR: (usize, usize) = (at("dr_currency"), at("dr_cur_amount"));
    pub const CR_CUR: (usize, usize) = (at("cr_currency"), at("cr_cur_amount"));
    pub const CONTENT: usize = at("content");
    pub const ORIGIN: usize = at("origin_account");
    pub const ORIGIN_SUB: [usize; 3] = [at("origin_sub1"), at("origin_sub2"), at("origin_sub3")];
    pub const EXPLAINS: usize = at("explain_subject");
    pub const DR_CARRIER: usize = at("dr_carrier");
    pub const CR_CARRIER: usize = at("cr_carrier");
    pub const ORIGIN_CARRIER: usize = at("origin_carrier");
    pub const DR_DIMS: usize = at("dr_dims");
    pub const CR_DIMS: usize = at("cr_dims");
    pub const ORIGIN_DIMS: usize = at("origin_dims");
    pub const KIND: usize = at("entry_kind");
}

/// The details (and key) of the finding that an entry rule reports at write time
/// ([`super::entry_rules`]): the entry's line, its source and the sides the problem is on.
#[derive(Serialize)]
struct EntryProblemDetails<'a> {
    line: i64,
    source: &'a MovementSource,
    #[serde(skip_serializing_if = "<[String]>::is_empty")]
    sides: &'a [String],
}

/// The entries of `org` dated within `[from, to]` (`None`: open) whose kind a rule of the chart
/// checks across the database, in the order of the book: those with both sides on the same account,
/// with a side under `under` (its code and sub-accounts) or with a kind given. The chart knows what
/// the kind must be (`accounting::analytics::entry`); the book only narrows the rows.
pub(crate) fn kind_candidates(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Option<NaiveDate>,
    to: Option<NaiveDate>,
    under: &'static str,
) -> Result<Vec<StoredGlEntry>> {
    let sql = format!(
        "SELECT {cols} FROM led_core_gl_entries
          WHERE org_id = ?1 AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
            AND (dr_account = cr_account OR substr(dr_account, 1, length(?4)) = ?4
                 OR substr(cr_account, 1, length(?4)) = ?4 OR entry_kind IS NOT NULL)
          ORDER BY date, seq, recorder_id, source <> 'primary', source, line_no, id",
        cols = GlEntryRow::SELECT,
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let rows = stmt.query_map(rusqlite::params![org, from, to, under], stored_entry)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// A stored entry from a row read with the `SELECT` generated for [`GlEntryRow`] ([`at`]). The
/// account of a side that has none is `''`.
fn stored_entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredGlEntry> {
    let account = |i: usize| -> rusqlite::Result<String> {
        // saturate: a side without an account is stored as NULL and read as `''`, the account
        // of a `StoredGlEntry` a side does not have (the doc above)
        Ok(r.get::<_, Option<String>>(i)?.unwrap_or_default())
    };
    let sub = |i: [usize; 3]| -> rusqlite::Result<[Option<String>; 3]> {
        Ok([r.get(i[0])?, r.get(i[1])?, r.get(i[2])?])
    };
    Ok(StoredGlEntry {
        id: r.get(at::ID)?,
        recorder_id: r.get(at::RECORDER)?,
        org: r.get(at::ORG)?,
        line_no: r.get(at::LINE_NO)?,
        source: r.get(at::SOURCE)?,
        moment: Moment::new(r.get(at::DATE)?, r.get(at::SEQ)?),
        entry: GlEntry {
            dr: Account::stored(account(at::DR)?),
            cr: Account::stored(account(at::CR)?),
            amount: r.get(at::AMOUNT)?,
            dr_sub: sub(at::DR_SUB)?,
            cr_sub: sub(at::CR_SUB)?,
            dr_qty: r.get::<_, Option<i64>>(at::DR_QTY)?.map(Qty::from_scaled),
            cr_qty: r.get::<_, Option<i64>>(at::CR_QTY)?.map(Qty::from_scaled),
            dr_cur: stored_cur(r, at::DR_CUR, "дебеті")?,
            cr_cur: stored_cur(r, at::CR_CUR, "кредиті")?,
            invalid_currency: None,
            content: r.get(at::CONTENT)?,
            line_no: r.get(at::LINE_NO)?,
            moment: None,
            source: None,
            origin: {
                let sub = sub(at::ORIGIN_SUB)?;
                r.get::<_, Option<String>>(at::ORIGIN)?
                    .map(|account| -> rusqlite::Result<EntryOrigin> {
                        Ok(EntryOrigin {
                            account: Account::stored(account),
                            sub,
                            carrier: r.get(at::ORIGIN_CARRIER)?,
                            dims: r.get(at::ORIGIN_DIMS)?,
                        })
                    })
                    .transpose()?
            },
            explains: r.get(at::EXPLAINS)?,
            element_hint: None,
            dr_carrier: r.get(at::DR_CARRIER)?,
            cr_carrier: r.get(at::CR_CARRIER)?,
            kind: r.get(at::KIND)?,
            dr_dims: r.get(at::DR_DIMS)?,
            cr_dims: r.get(at::CR_DIMS)?,
            hints: SideHints::default(),
        },
    })
}

/// The amount in the currency of a side from the columns `{side}_currency` and
/// `{side}_cur_amount` (at `(currency, amount)`) of a stored entry ([`cur_of`]).
fn stored_cur(
    r: &rusqlite::Row<'_>,
    (currency_at, amount_at): (usize, usize),
    side: &str,
) -> rusqlite::Result<Option<CurAmount>> {
    let currency: Option<Currency> = r.get(currency_at)?;
    let amount = r.get::<_, Option<i64>>(amount_at)?.map(Amount::from_scaled);
    cur_of(side, currency, amount).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(
            amount_at,
            rusqlite::types::Type::Integer,
            e.into(),
        )
    })
}

/// Validates an entry against the chart. Returns user-facing messages.
pub(crate) fn check_entry(chart: &Chart, e: &GlEntry) -> std::result::Result<(), String> {
    let title = format!(
        "Проводка Дт {} Кт {}",
        if e.dr.is_empty() { "—" } else { &e.dr },
        if e.cr.is_empty() { "—" } else { &e.cr }
    );
    if e.dr.is_empty() && e.cr.is_empty() {
        return Err(format!("{title}: не вказано рахунків"));
    }
    if let Some(code) = &e.invalid_currency {
        return Err(format!(
            "{title}: код валюти «{code}» відсутній у переліку валют ISO 4217, наприклад USD"
        ));
    }
    let mut off = Vec::new();
    for (side, code, sub, qty, cur) in [
        ("Дт", &e.dr, &e.dr_sub, e.dr_qty, e.dr_cur),
        ("Кт", &e.cr, &e.cr_sub, e.cr_qty, e.cr_cur),
    ] {
        if code.is_empty() {
            continue;
        }
        let Some(acc) = chart.get(code) else {
            return Err(format!(
                "{title}: рахунок {code} відсутній у плані рахунків"
            ));
        };
        if !chart.is_leaf(code) {
            return Err(format!(
                "{title}: рахунок {code} має субрахунки, проводки можливі лише на субрахунок"
            ));
        }
        let used = sub
            .iter()
            .rposition(Option::is_some)
            .map(|i| i + 1)
            .unwrap_or(0);
        if used > acc.subconto.len() {
            return Err(format!(
                "{title}: рахунок {side} {code} має {} вид(и) аналітики, передано {used}",
                acc.subconto.len()
            ));
        }
        if qty.is_some_and(|q| !q.is_zero()) && !acc.quantitative {
            return Err(format!("{title}: рахунок {code} не веде кількісний облік"));
        }
        if cur.is_some() && !acc.currency {
            return Err(format!("{title}: рахунок {code} не веде валютний облік"));
        }
        off.push(acc.off_balance);
    }
    // The closing reads the function account of an expense by element (class 8,
    // [`GlEntry::origin`]) to write off class 8 by the turnovers by origin, so it must be an
    // account of the chart (the database references it,
    // `led_core_gl_entries.origin_account REFERENCES pri_core_accounts`), a leaf with no more
    // analytics than it keeps, and on the balance sheet
    if let Some(o) = &e.origin {
        let code = o.account.as_str();
        let Some(acc) = chart.get(code) else {
            return Err(format!(
                "{title}: рахунок витрат {code} (рахунок-функція проводки) відсутній у плані рахунків"
            ));
        };
        if !chart.is_leaf(code) {
            return Err(format!(
                "{title}: рахунок витрат {code} має субрахунки, рахунком-функцією може бути лише субрахунок"
            ));
        }
        if acc.off_balance {
            return Err(format!(
                "{title}: позабалансовий рахунок {code} не може бути рахунком витрат проводки"
            ));
        }
        let used = o
            .sub
            .iter()
            .rposition(Option::is_some)
            .map(|i| i + 1)
            // saturate: an origin without subconto uses none of the analytics of its account
            .unwrap_or(0);
        if used > acc.subconto.len() {
            return Err(format!(
                "{title}: рахунок витрат {code} має {} вид(и) аналітики, передано {used}",
                acc.subconto.len()
            ));
        }
    }
    let single = e.dr.is_empty() || e.cr.is_empty();
    if single && !off.iter().all(|o| *o) {
        return Err(format!(
            "{title}: одностороння проводка можлива лише на позабалансовому рахунку"
        ));
    }
    if off.len() == 2 && off[0] != off[1] {
        return Err(format!(
            "{title}: позабалансовий рахунок не може кореспондувати з балансовим"
        ));
    }
    Ok(())
}

/// Scaled quantities and currency amounts of an entry, as stored.
struct StorableValues {
    dr_qty: Option<i64>,
    cr_qty: Option<i64>,
    dr_cur_amount: Option<i64>,
    cr_cur_amount: Option<i64>,
}

/// The stored row of the entry `e` of `recorder` under `source` ([`GlEntryRow`]). Its values are
/// already checked against the limits of their types, so storage never saturates and account sums
/// stay far from the `i64` range.
fn gl_row<'a>(
    recorder: &Recorder,
    source: &'a MovementSource,
    e: &'a GlEntry,
    scaled: &StorableValues,
    moment: Moment,
    author: super::writer::Author,
) -> GlEntryRow<'a> {
    let opt = |s: &'a str| (!s.is_empty()).then_some(s);
    let origin = e.origin.as_ref();
    GlEntryRow {
        recorder_id: recorder.id,
        line_no: e.line_no,
        source,
        org_id: recorder.org,
        date: moment.date,
        seq: moment.seq,
        dr_account: opt(&e.dr),
        cr_account: opt(&e.cr),
        amount: e.amount.to_scaled(),
        dr_sub1: e.dr_sub[0].as_deref(),
        dr_sub2: e.dr_sub[1].as_deref(),
        dr_sub3: e.dr_sub[2].as_deref(),
        cr_sub1: e.cr_sub[0].as_deref(),
        cr_sub2: e.cr_sub[1].as_deref(),
        cr_sub3: e.cr_sub[2].as_deref(),
        dr_qty: scaled.dr_qty,
        cr_qty: scaled.cr_qty,
        dr_currency: e.dr_cur.map(CurAmount::currency),
        dr_cur_amount: scaled.dr_cur_amount,
        cr_currency: e.cr_cur.map(CurAmount::currency),
        cr_cur_amount: scaled.cr_cur_amount,
        content: &e.content,
        origin_account: origin.map(|o| o.account.as_str()),
        origin_sub1: origin.and_then(|o| o.sub[0].as_deref()),
        origin_sub2: origin.and_then(|o| o.sub[1].as_deref()),
        origin_sub3: origin.and_then(|o| o.sub[2].as_deref()),
        explain_subject: e.explains.as_deref(),
        dr_carrier: e.dr_carrier,
        cr_carrier: e.cr_carrier,
        origin_carrier: origin.and_then(|o| o.carrier),
        dr_dims: e.dr_dims,
        cr_dims: e.cr_dims,
        origin_dims: origin.and_then(|o| o.dims),
        entry_kind: e.kind,
        author,
    }
}

fn storable_values(e: &GlEntry) -> Result<StorableValues> {
    let too_large = |what: &str, value: String| {
        Error::validation(format!(
            "Проводка Дт {} Кт {}: {what} {value} перевищує допустиму межу",
            e.dr, e.cr
        ))
    };
    let amount = |what: &str, a: Option<Amount>| -> Result<Option<i64>> {
        match a {
            None => Ok(None),
            Some(a) if a.in_range() => Ok(a.try_to_scaled().ok()),
            Some(a) => Err(too_large(what, a.to_string())),
        }
    };
    let qty = |q: Option<Qty>| -> Result<Option<i64>> {
        match q {
            None => Ok(None),
            Some(q) if q.in_range() => Ok(q.try_to_scaled().ok()),
            Some(q) => Err(too_large("кількість", q.to_string())),
        }
    };
    amount("сума", Some(e.amount))?;
    Ok(StorableValues {
        dr_qty: qty(e.dr_qty)?,
        cr_qty: qty(e.cr_qty)?,
        dr_cur_amount: amount("валютна сума", e.dr_cur_amount())?,
        cr_cur_amount: amount("валютна сума", e.cr_cur_amount())?,
    })
}

impl ReadCtx<'_> {
    /// Whether `recorder` already holds exactly the row `e` (numbered: `e.line_no` > 0) under
    /// `source` at line `e.line_no`: the columns [`WriteCtx::insert_gl_entry`] would write are
    /// compared with the stored ones (`WriteCtx::replace_changed`). An empty entry counts as
    /// unchanged when the line has no row.
    pub(crate) fn gl_line_unchanged(
        &self,
        recorder: &Recorder,
        source: &MovementSource,
        e: &GlEntry,
    ) -> Result<bool> {
        // The stored rows of this line number as canonical lines (compared as bytes in Rust; SQL
        // builds no canonical line).
        let stored = stored_lines_of_line(self.conn(), &recorder.id, source, e.line_no)?;
        if e.is_empty() {
            return Ok(stored.is_empty());
        }
        let [stored] = stored.as_slice() else {
            return Ok(false);
        };
        // The row as the write would store it: its sides resolved.
        let chart = self.chart()?;
        let Some(resolved) = self.resolved_entry(recorder, e, &chart)? else {
            return Ok(false);
        };
        let e = resolved.as_ref();
        let scaled = storable_values(e)?;
        let moment = e.moment.unwrap_or(recorder.moment);
        // The declaration's canonical line covers every guarded column, including the class 8
        // function account, the cost objects, the sets and the text. The author is not part of the
        // line: this row is only compared.
        let row = gl_row(
            recorder,
            source,
            e,
            &scaled,
            moment,
            super::writer::Author::COMPARED_ONLY,
        );
        Ok(*stored == row.canonical_line()?)
    }
}

/// The canonical lines of the stored rows of `recorder` under `source` at the line `line_no`.
fn stored_lines_of_line(
    conn: &rusqlite::Connection,
    recorder: &Id,
    source: &str,
    line_no: i64,
) -> Result<Vec<Vec<u8>>> {
    type G = GlEntryRow<'static>;
    static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    let sql = SQL.get_or_init(|| {
        format!(
            "SELECT {} FROM {} WHERE recorder_id = ?1 AND source = ?2 AND line_no = ?3",
            G::GUARDED_COLUMNS,
            G::TABLE
        )
    });
    let mut stmt = conn.prepare_cached(sql)?;
    let mut rows = stmt.query(rusqlite::params![recorder, source, line_no])?;
    let mut out = Vec::new();
    while let Some(r) = rows.next()? {
        out.push(super::canonical::stored_line::<G>(r, 0)?);
    }
    Ok(out)
}

impl WriteCtx<'_> {
    /// Validates an entry against the chart and inserts it. Empty entries (all amounts zero) are
    /// skipped and `None` is returned. `author` is the version of the module that writes it
    /// ([`super::writer::author`]), resolved by the platform's writer.
    pub(in crate::platform::ledger) fn insert_gl_entry(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        e: &GlEntry,
        chart: &Chart,
        author: super::writer::Author,
    ) -> Result<Option<i64>> {
        if e.is_empty() {
            return Ok(None);
        }
        // Decompose the sides into the slots, the cost object and the set before the chart checks
        // (a slot filled here may be required) and before the class 8 transformation (which carries
        // them into `origin_*`).
        let resolved = self.resolve_entry(recorder, source, e, chart)?;
        let e = resolved.as_ref();
        check_entry(chart, e).map_err(Error::validation)?;
        self.check_analytics(recorder, source, e, chart)?;
        storable_values(e)?;
        // Checks the limits of the calculator or closing step that is writing now on the entry as
        // the writer built it (the transformation below is the core's, not the writer's).
        self.derived_entry_check(&recorder.id, source, e)?;
        // Only a type that writes records may have the document's own entry.
        if source.is_primary() {
            // An entry without its own moment takes the recorder's moment.
            let date = match e.moment {
                Some(m) => m.date,
                None => recorder.moment.date,
            };
            self.judge_entry_grant(recorder, date)?;
        }
        self.integrity_before_write(&recorder.id)?;
        // The transformation of the write path by the accounting policy (class 8,
        // `super::transform`): the rows the entry is written as.
        let rows = super::transform::transform_entry(self, recorder, source, e, chart)?;
        let mut first = None;
        for row in rows.as_deref().unwrap_or(std::slice::from_ref(e)) {
            if rows.is_some() {
                check_entry(chart, row).map_err(Error::validation)?;
            }
            // The rows the core writes instead of the entry keep the subject that explains it.
            let explained;
            let row = match (&row.explains, &e.explains) {
                (None, Some(subject)) => {
                    explained = row.clone().explains(subject.clone());
                    &explained
                }
                _ => row,
            };
            let id = self.insert_entry_row(recorder, source, row, author)?;
            first = first.or(Some(id));
        }
        self.integrity_after_write(&recorder.id, Some(source.as_str()));
        Ok(first)
    }

    /// Applies the entry rules that the accounting core registered ([`super::entry_rules`]: the
    /// ceiling of the cost object and of the sets of dimensions, the kinds of an entry) to the
    /// entry as its writer built it. Each problem is reported under its rule: 1001 for a document,
    /// an internal error for a derived writer and for a defect in the core.
    fn check_analytics(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        e: &GlEntry,
        chart: &Chart,
    ) -> Result<()> {
        use super::entry_rules::{Blame, EntryCheck, EntryRules};
        let app = self.app();
        let Some(rules) = app.slot::<EntryRules>() else {
            return Ok(());
        };
        let mut problems = Vec::new();
        {
            let read = self.read();
            let check = EntryCheck { recorder, chart };
            for rule in &rules.0 {
                problems.extend(rule(&read, &check, e)?);
            }
        }
        if problems.is_empty() {
            return Ok(());
        }
        let closing_step = app
            .closing_steps()
            .iter()
            .any(|s| s.code() == source.as_str());
        let derived = closing_step || !self.integrity_state().ledger.scopes.is_empty();
        // An entry without its own moment takes the recorder's moment.
        let date = match e.moment {
            Some(m) => m.date,
            None => recorder.moment.date,
        };
        let title = format!(
            "Проводка Дт {} Кт {}",
            if e.dr.is_empty() { "—" } else { e.dr.code() },
            if e.cr.is_empty() { "—" } else { e.cr.code() }
        );
        for p in problems {
            let text = format!("{title}: {}", p.text);
            let details = serde_json::to_value(EntryProblemDetails {
                line: e.line_no,
                source,
                sides: &p.sides,
            })?;
            let finding = crate::platform::integrity::Finding::new(text.clone())
                .org(recorder.org)
                .document(recorder.id)
                .at(date)
                .key(details.clone())
                .details(details);
            let error = if derived || p.blame == Blame::Core {
                Error::internal(text)
            } else {
                Error::validation(text)
            };
            self.write_rule_violation(p.rule, finding, error)?;
        }
        Ok(())
    }

    /// One row of [`WriteCtx::insert_gl_entry`] (checked): the insert, the lock of the period,
    /// the monthly totals and the watchers of entries.
    fn insert_entry_row(
        &mut self,
        recorder: &Recorder,
        source: &MovementSource,
        e: &GlEntry,
        author: super::writer::Author,
    ) -> Result<i64> {
        let scaled = storable_values(e)?;
        let moment = e.moment.unwrap_or(recorder.moment);
        // The row of the books' column declaration: `INSERT` and the order of its values are
        // generated from it.
        let row = gl_row(recorder, source, e, &scaled, moment, author);
        super::columns::insert_row::<GlEntryRow<'_>>(self.conn(), &row.insert_params())?;
        let rowid = store::last_insert_id(self.conn());
        // `engine.period_lock_movements` (Закон № 996-XIV ст. 9 ч. 5, 7)
        self.guard_locked_insert(
            LockedRow::Entry,
            AnyDocRef(recorder.id),
            &recorder.org,
            moment.date,
            rowid,
        )?;
        self.touch(&recorder.id);
        // Note that the organization's entries changed from the row's date.
        self.note_books(
            &recorder.org,
            super::writer::InputClass::Entries,
            moment.date.into(),
        )?;
        // The monthly totals (the folds of the derived data, `totals.rs`): the sides of the row as
        // stored.
        for side in super::totals::gl_sides(&row, 1) {
            self.note_total(super::totals::TotalDelta::Gl(side));
        }
        self.note_entry_touch(&recorder.id, || {
            Ok(vec![e.dr.to_string(), e.cr.to_string()])
        })?;
        Ok(rowid)
    }

    /// Remembers that the running calculator touched entries of `recorder` on `accounts`, when
    /// another calculator watches entries (`Calculator::watches_entries`).
    fn note_entry_touch(
        &mut self,
        recorder: &Id,
        accounts: impl FnOnce() -> Result<Vec<String>>,
    ) -> Result<()> {
        let Some(writer) = self.entry_writer.clone() else {
            return Ok(());
        };
        if !self
            .app()
            .calculators()
            .iter()
            .any(|c| c.code() != writer && !c.watches_entries().is_empty())
        {
            return Ok(());
        }
        let accounts = accounts()?;
        if accounts.is_empty() {
            return Ok(());
        }
        self.entry_touches.push(crate::ctx::EntryTouch {
            recorder: *recorder,
            writer,
            accounts,
        });
        Ok(())
    }

    /// Deletes entries of a recorder (optionally of one source and/or line).
    pub(in crate::platform::ledger) fn delete_gl_entries(
        &mut self,
        recorder_id: &Id,
        source: Option<&str>,
        line_no: Option<i64>,
    ) -> Result<usize> {
        // What a calculator or a closing step may delete.
        self.derived_delete_check(recorder_id, source, LockedRow::Entry)?;
        // `engine.period_lock_movements`: entries of the closed period about to go
        self.guard_locked_delete(LockedRow::Entry, recorder_id, source, line_no)?;
        // Entries of a module that the build lacks are kept (the «модуль відсутній» mode).
        self.guard_absent_authors(
            super::writer::author::AuthoredTable::Entries,
            recorder_id,
            source,
            line_no,
            None,
        )?;
        self.integrity_before_write(recorder_id)?;
        // The DELETE returns what the totals and the entry watchers need (RETURNING: one statement,
        // prepared and run inside the write API flag). The SQL text is built once per process, so
        // the statement is cached: a replay of a key deletes the corrections of every step.
        static SQL: std::sync::OnceLock<String> = std::sync::OnceLock::new();
        let sql = SQL.get_or_init(|| {
            format!(
                "DELETE FROM led_core_gl_entries WHERE recorder_id = ?1 AND (?2 IS NULL OR source = ?2)
                 AND (?3 IS NULL OR line_no = ?3)
                 RETURNING {returning}",
                returning = super::totals::gl_returning().sql_text()
            )
        });
        let conn = self.conn();
        type Gone = (Id, chrono::NaiveDate, Vec<super::totals::GlSide>);
        let gone: Vec<Gone> = crate::platform::write_guard::platform_write(|| {
            let mut stmt = conn.prepare_cached(sql)?;
            let rows = stmt.query_map(rusqlite::params![recorder_id, source, line_no], |r| {
                Ok((r.get(0)?, r.get(1)?, super::totals::gl_sides_deleted(r)?))
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })?;
        let n = gone.len();
        // The accounts of the entries a calculator deletes, for the watchers of entries.
        self.note_entry_touch(recorder_id, || {
            Ok(gone
                .iter()
                .flat_map(|g| &g.2)
                .map(|s| s.account.clone())
                .collect())
        })?;
        // Note that the organization's entries changed from the date of every deleted row.
        for (org, date, _) in &gone {
            self.note_books(org, super::writer::InputClass::Entries, (*date).into())?;
        }
        // The monthly totals lose the deleted entries.
        for side in gone.into_iter().flat_map(|g| g.2) {
            self.note_total(super::totals::TotalDelta::Gl(side));
        }
        if n > 0 {
            self.touch(recorder_id);
            self.integrity_after_write(recorder_id, source);
        }
        Ok(n)
    }
}

/// Rewrites the debit side of `recorder`'s entries, bypassing the writer of the books: a fixture
/// for tests of old databases (`engine::testing::TestApp::legacy_entry`). It exists only in test
/// builds and lives next to the writer of the books, so that no other module writes their rows (the
/// checks `ledger-writes`, `writer-sql`).
#[cfg(any(test, feature = "test-stubs"))]
pub(crate) fn rewrite_debit_for_tests(
    conn: &rusqlite::Connection,
    recorder: &str,
    dr: &str,
    subs: [Option<String>; 3],
) -> rusqlite::Result<usize> {
    let [s1, s2, s3] = subs;
    crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "UPDATE led_core_gl_entries SET dr_account = ?1, dr_sub1 = ?2, dr_sub2 = ?3, dr_sub3 = ?4
             WHERE recorder_id = ?5",
            rusqlite::params![dr, s1, s2, s3, recorder],
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::chart_291;

    fn chart() -> Chart {
        Chart::from_accounts(chart_291())
    }

    #[test]
    fn entry_checks() {
        let c = chart();
        let a = Amount::from_int(10);
        assert!(check_entry(&c, &GlEntry::new("361", "702", a)).is_ok());
        assert!(
            check_entry(&c, &GlEntry::new("36", "702", a))
                .unwrap_err()
                .contains("має субрахунки")
        );
        assert!(
            check_entry(&c, &GlEntry::new("999", "702", a))
                .unwrap_err()
                .contains("відсутній")
        );
        assert!(
            check_entry(&c, &GlEntry::new("361", "702", a).dr_subs(["a", "b", "c"]))
                .unwrap_err()
                .contains("аналітики")
        );
        assert!(
            check_entry(&c, &GlEntry::new("361", "702", a).dr_qty(Qty::from_int(1)))
                .unwrap_err()
                .contains("кількісний")
        );
        assert!(check_entry(&c, &GlEntry::new("281", "631", a).dr_qty(Qty::from_int(1))).is_ok());
        assert!(
            check_entry(
                &c,
                &GlEntry::new("311", "702", a).dr_cur(CurAmount::new(a, Currency::USD))
            )
            .unwrap_err()
            .contains("валютний")
        );
        assert!(
            check_entry(
                &c,
                &GlEntry::new("312", "702", a).dr_cur(CurAmount::new(a, Currency::USD))
            )
            .is_ok()
        );
        assert!(check_entry(&c, &GlEntry::debit_only("01", a)).is_ok());
        assert!(
            check_entry(&c, &GlEntry::debit_only("281", a))
                .unwrap_err()
                .contains("одностороння")
        );
        assert!(
            check_entry(&c, &GlEntry::new("01", "281", a))
                .unwrap_err()
                .contains("забалансовий")
        );
        assert!(check_entry(&c, &GlEntry::new("", "", a)).is_err());
    }

    #[test]
    fn empty_entries() {
        assert!(GlEntry::new("361", "702", Amount::ZERO).is_empty());
        assert!(
            !GlEntry::new("281", "281", Amount::ZERO)
                .dr_qty(Qty::from_int(1))
                .is_empty()
        );
        assert!(!GlEntry::new("361", "702", Amount::from_scaled(1)).is_empty());
        // An exchange difference in a currency: hryvnias, no currency amount.
        assert!(
            GlEntry::new("312", "714", Amount::ZERO)
                .dr_cur(CurAmount::zero(Currency::USD))
                .is_empty()
        );
        assert!(
            !GlEntry::new("312", "714", Amount::ZERO)
                .dr_cur(CurAmount::new(Amount::from_int(1), Currency::USD))
                .is_empty()
        );
    }

    #[test]
    fn a_currency_read_from_a_code_is_the_typed_one() {
        let a = Amount::from_int(100);
        let usd = CurAmount::new(a, Currency::USD);
        let old = GlEntry::new("312", "702", a)
            .dr_cur_read(Currency::parse("USD"), a)
            .cr_cur_read(Currency::parse("usd"), a);
        let new = GlEntry::new("312", "702", a).dr_cur(usd).cr_cur(usd);
        assert_eq!(old, new);
        assert_eq!(old.dr_currency_code().as_deref(), Some("USD"));
        assert_eq!(old.cr_cur_amount(), Some(a));
        assert_eq!(GlEntry::new("312", "702", a).dr_currency_code(), None);
    }

    #[test]
    fn a_currency_that_is_not_iso_4217_rejects_the_entry() {
        let a = Amount::from_int(100);
        let e = GlEntry::new("312", "702", a).dr_cur_read(Currency::parse("ДОЛ"), a);
        assert_eq!(e.dr_cur, None);
        assert_eq!(
            check_entry(&chart(), &e).unwrap_err(),
            "Проводка Дт 312 Кт 702: код валюти «ДОЛ» відсутній у переліку валют ISO 4217, \
             наприклад USD"
        );
        // Three Latin letters that are no code of the list too.
        let e = GlEntry::new("312", "702", a).dr_cur_read(Currency::parse("XYZ"), a);
        assert_eq!(
            check_entry(&chart(), &e).unwrap_err(),
            "Проводка Дт 312 Кт 702: код валюти «XYZ» відсутній у переліку валют ISO 4217, \
             наприклад USD"
        );
        // Not «empty» even with nothing else in it, so it is not skipped silently.
        assert!(
            !GlEntry::new("312", "702", Amount::ZERO)
                .dr_cur_read(Currency::parse(""), Amount::ZERO)
                .is_empty()
        );
    }

    #[test]
    fn the_json_of_an_entry_keeps_the_keys_of_the_currency() {
        let a = Amount::from_int(100);
        let e = GlEntry::new("312", "714", a)
            .dr_cur(CurAmount::zero(Currency::USD))
            .content("Курсова різниця");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["drCurrency"], serde_json::json!("USD"));
        assert_eq!(v["drCurAmount"], serde_json::json!(Amount::ZERO));
        assert_eq!(v["crCurrency"], serde_json::Value::Null);
        assert_eq!(v["crCurAmount"], serde_json::Value::Null);
        let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
        assert_eq!(
            keys,
            [
                "dr",
                "cr",
                "amount",
                "drSub",
                "crSub",
                "drQty",
                "crQty",
                "drCurrency",
                "drCurAmount",
                "crCurrency",
                "crCurAmount",
                "content",
                "lineNo",
                "moment"
            ]
        );
        let back: GlEntry = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(back, e);
        // An amount in a currency without the currency is not read as one.
        let mut bad = v;
        bad["drCurrency"] = serde_json::Value::Null;
        let err = serde_json::from_value::<GlEntry>(bad)
            .unwrap_err()
            .to_string();
        assert!(err.contains("без коду валюти"), "{err}");
    }
}

#[cfg(test)]
mod same_line_tests {
    use super::*;
    use crate::testing::TestApp;

    /// A rewrite compares the canonical line of the stored row with that of the row about to be
    /// written, as bytes in Rust (no SQL text of a line). The same entry gives the same line; a
    /// different text, cost object or kind does not.
    #[test]
    fn same_line_is_compared_in_rust() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Рядок»");
        let doc = t.manual(org, "2026-01-15", &[("23", "631", "100")]);
        let stored = t.read(|ctx| ctx.recorder_entries(&doc));
        let [stored] = stored.as_slice() else {
            panic!("one entry: {stored:?}");
        };
        let recorder = crate::testing::recorder(crate::typed::AnyDocRef(doc), org, stored.moment);
        let same = |e: &GlEntry| t.read(|ctx| ctx.gl_line_unchanged(&recorder, &stored.source, e));
        let e = stored.entry.clone().line(stored.line_no);
        assert!(same(&e));
        assert!(!same(&e.clone().content("Інший зміст")));
        let mut with_carrier = e.clone();
        with_carrier.dr_carrier = Some(org);
        assert!(!same(&with_carrier));
        let mut with_kind = e.clone();
        with_kind.kind = Some(EntryKind::Allocation);
        assert!(!same(&with_kind));
    }
}

#[cfg(test)]
mod key_read_tests {
    use super::*;
    use crate::testing::TestApp;

    fn date(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    fn plan(t: &TestApp, sql: &str, p: &SqlParams) -> Vec<String> {
        let refs = p.refs();
        t.conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(refs.as_slice(), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// A month of an account's entries is read by each side's `(org_id, account, date)` index,
    /// never by the organization alone and never by a scan.
    #[test]
    fn account_entries_read_by_the_indexes_of_the_sides() {
        let t = TestApp::new();
        let chart = t.read(|ctx| ctx.chart());
        for source in [None, Some("retail.markup")] {
            let q = account_entries_query(
                &Id::new(),
                "282",
                date("2026-03-01"),
                date("2026-03-31"),
                source,
            );
            let mut p = SqlParams::new();
            let sql = gl_entries_sql(&q, Some(&chart), &mut p).unwrap();
            let plan = plan(&t, &sql, &p);
            for side in ["dr", "cr"] {
                let by_index = format!(
                    "SEARCH led_core_gl_entries USING COVERING INDEX led_core_gl_entries__ix_{side} \
                     (org_id=? AND {side}_account=? AND date>? AND date<?)"
                );
                assert!(plan.contains(&by_index), "{side}: {plan:?}");
            }
            assert!(!plan.iter().any(|l| l.starts_with("SCAN")), "{plan:?}");
        }
    }

    /// A store's balance on 282 is read only by the partial index of the second subconto on each
    /// side.
    #[test]
    fn the_balance_by_the_second_subconto_reads_its_partial_index() {
        let t = TestApp::new();
        for side in ["dr", "cr"] {
            let mut p = SqlParams::new();
            let sql = by_subconto_sql(
                Keyed::SECOND,
                side,
                "282",
                &Id::new(),
                Some(&Id::new()),
                None,
                MomentBound::end_of_day(date("2026-03-31")),
                &mut p,
            )
            .unwrap();
            let plan = plan(&t, &sql, &p);
            assert_eq!(plan.len(), 1, "{plan:?}");
            assert!(
                plan[0].starts_with(&format!(
                    "SEARCH led_core_gl_entries USING INDEX led_core_gl_entries__ix_{side}_sub2 \
                     (org_id=? AND {side}_sub2=? AND "
                )),
                "{plan:?}"
            );
        }
    }

    /// A store's balance by the second subconto equals the balance of the query `sub(1, store)`
    /// (every item of the store, without another store or a later entry); another account is
    /// rejected, not scanned.
    #[test]
    fn the_balance_by_the_second_subconto_is_the_balance_of_the_query() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Магазин»");
        let (i1, i2, w1, w2) = (Id::new(), Id::new(), Id::new(), Id::new());
        t.legacy_entry(org, "2026-03-02", "282", [Some(i1), Some(w1), None], "100");
        t.legacy_entry(org, "2026-03-03", "282", [Some(i2), Some(w1), None], "50");
        t.legacy_entry(org, "2026-03-04", "282", [Some(i1), Some(w2), None], "70");
        t.legacy_entry(org, "2026-04-02", "282", [Some(i1), Some(w1), None], "9");
        // A credit of the first store: the debit side of a legacy entry moved to the credit.
        let credit = t.legacy_entry(org, "2026-03-05", "282", [Some(i2), Some(w1), None], "30");
        crate::platform::write_guard::platform_write(|| {
            t.conn.execute(
                "UPDATE led_core_gl_entries SET cr_account = dr_account, cr_sub1 = dr_sub1,
                    cr_sub2 = dr_sub2, cr_sub3 = dr_sub3, dr_account = '92', dr_sub1 = NULL,
                    dr_sub2 = NULL, dr_sub3 = NULL
                 WHERE recorder_id = ?1",
                [credit.to_string()],
            )
        })
        .unwrap();
        // The raw rewrite of the entry bypasses the writer, so the derived totals are rebuilt, as
        // `legacy_entry` does after its own insert.
        crate::platform::storage::tiers::rebuild_all(&t.app, &mut t.conn)
            .expect("rebuild the derived data");
        let at = MomentBound::end_of_day(date("2026-03-31"));
        for (w, expected) in [(w1, "120"), (w2, "70")] {
            let by_key = t.read(|ctx| ctx.account_net_by_second(&org, "282", AnyItemRef(w), at));
            let by_query =
                t.read(|ctx| ctx.account_net(&org, &AccountQuery::new("282").sub(1, w), at));
            assert_eq!(by_key, by_query);
            assert_eq!(by_key, expected.parse::<Amount>().unwrap());
        }
        let refused = by_subconto_sql(
            Keyed::SECOND,
            "dr",
            "281",
            &org,
            Some(&w1),
            None,
            at,
            &mut SqlParams::new(),
        );
        assert!(refused.is_err());
    }

    /// The turnovers of an object of costs on 23 are read only by the partial index of the third
    /// subconto on each side, both from the start and within a window.
    #[test]
    fn the_turnovers_by_the_third_subconto_read_their_partial_index() {
        let t = TestApp::new();
        let object = Id::new();
        for (key, after) in [
            (Some(&object), None),
            (
                Some(&object),
                Some(MomentBound::end_of_day(date("2026-02-28"))),
            ),
            // The pool «без об'єкта»: the entries without the third subconto.
            (None, None),
        ] {
            for side in ["dr", "cr"] {
                let mut p = SqlParams::new();
                let sql = by_subconto_sql(
                    Keyed::THIRD,
                    side,
                    "23",
                    &Id::new(),
                    key,
                    after,
                    MomentBound::end_of_day(date("2026-03-31")),
                    &mut p,
                )
                .unwrap();
                let plan = plan(&t, &sql, &p);
                assert_eq!(plan.len(), 1, "{plan:?}");
                assert!(
                    plan[0].starts_with(&format!(
                        "SEARCH led_core_gl_entries USING INDEX led_core_gl_entries__ix_{side}_sub3 \
                         (org_id=? AND {side}_sub3=? AND "
                    )),
                    "{plan:?}"
                );
            }
        }
    }

    /// A cost object's turnovers by the third subconto equal those of the query `sub(2, object)`
    /// (every expense item and division, without another object, an entry before the window or a
    /// later one); from the start, their difference is its balance; another account is rejected,
    /// not scanned.
    #[test]
    fn the_turnovers_by_the_third_subconto_are_those_of_the_query() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Послуги»");
        let (e1, e2, d1, o1, o2) = (Id::new(), Id::new(), Id::new(), Id::new(), Id::new());
        t.legacy_entry(
            org,
            "2026-02-10",
            "23",
            [Some(e1), Some(d1), Some(o1)],
            "40",
        );
        t.legacy_entry(
            org,
            "2026-03-02",
            "23",
            [Some(e1), Some(d1), Some(o1)],
            "100",
        );
        t.legacy_entry(org, "2026-03-03", "23", [Some(e2), None, Some(o1)], "50");
        t.legacy_entry(
            org,
            "2026-03-04",
            "23",
            [Some(e1), Some(d1), Some(o2)],
            "70",
        );
        t.legacy_entry(org, "2026-04-02", "23", [Some(e1), Some(d1), Some(o1)], "9");
        // A credit of the first object: the debit side of a legacy entry moved to the credit.
        let credit = t.legacy_entry(
            org,
            "2026-03-05",
            "23",
            [Some(e2), Some(d1), Some(o1)],
            "30",
        );
        crate::platform::write_guard::platform_write(|| {
            t.conn.execute(
                "UPDATE led_core_gl_entries SET cr_account = dr_account, cr_sub1 = dr_sub1,
                    cr_sub2 = dr_sub2, cr_sub3 = dr_sub3, dr_account = '903', dr_sub1 = NULL,
                    dr_sub2 = NULL, dr_sub3 = NULL
                 WHERE recorder_id = ?1",
                [credit.to_string()],
            )
        })
        .unwrap();
        // The «без об'єкта» pool: costs without a third subconto, one of them after the moment.
        t.legacy_entry(org, "2026-03-06", "23", [Some(e1), Some(d1), None], "25");
        t.legacy_entry(org, "2026-04-03", "23", [Some(e2), None, None], "7");
        let from = MomentBound::end_of_day(date("2026-02-28"));
        let at = MomentBound::end_of_day(date("2026-03-31"));
        let a = |v: &str| v.parse::<Amount>().unwrap();
        // The reference: the balance rows of 23 by all three subcontos, netted over the rows of one
        // third subconto.
        let rows =
            t.read(|ctx| ctx.account_balance(&org, &AccountQuery::new("23").by_subconto(3), at));
        let net_of = |third: Option<Id>| -> Amount {
            let third = third.map(|o| o.to_string());
            rows.iter()
                .filter(|r| r.sub[2] == third)
                .map(AccBalanceRow::net)
                .sum()
        };
        for (o, window, balance) in [
            (Some(o1), (a("150"), a("30")), a("160")),
            (Some(o2), (a("70"), a("0")), a("70")),
            (None, (a("25"), a("0")), a("25")),
        ] {
            let in_window = t.read(|ctx| {
                ctx.account_turnover_by_third(&org, "23", o.map(AnyItemRef), Some(from), at)
            });
            assert_eq!(in_window, window);
            let (dr, cr) = t
                .read(|ctx| ctx.account_turnover_by_third(&org, "23", o.map(AnyItemRef), None, at));
            if let Some(o) = o {
                let by_query =
                    t.read(|ctx| ctx.account_net(&org, &AccountQuery::new("23").sub(2, o), at));
                assert_eq!(dr - cr, by_query);
            }
            assert_eq!(dr - cr, net_of(o));
            assert_eq!(dr - cr, balance);
        }
        let refused = by_subconto_sql(
            Keyed::THIRD,
            "dr",
            "20",
            &org,
            Some(&o1),
            None,
            at,
            &mut SqlParams::new(),
        );
        assert!(refused.is_err());
    }

    /// Every account of [`SECOND_SUBCONTO_KEYED`] and [`THIRD_SUBCONTO_KEYED`] has a partial index
    /// on each side in the base schema, with the predicate its query names. The partial indexes
    /// name a single code (`<side>_account = '282'`, `'23'`), while the reads of an account take
    /// its subtree (`codes_under`), so the two agree only while the keyed accounts stay leaves.
    /// They are leaves of the program's chart, and an organization cannot open a sub-account under
    /// a leaf (the setup rejects it, `accounting::setup::draft`). A keyed account that gets
    /// sub-accounts in the program's chart must be removed from the keyed lists.
    #[test]
    fn the_subconto_keyed_accounts_are_leaves_of_the_chart() {
        let t = TestApp::new();
        let chart = t.read(|ctx| ctx.chart());
        for code in Keyed::SECOND.accounts.iter().chain(Keyed::THIRD.accounts) {
            assert!(chart.get(code).is_some(), "{code}");
            assert!(chart.is_leaf(code), "{code}");
        }
    }

    #[test]
    fn every_subconto_keyed_account_has_its_indexes() {
        // The schema is the declarations of the tables: the DDL of `GL_ENTRIES`.
        let ddl = crate::platform::storage::tables::GL_ENTRIES.ddl();
        for keyed in [Keyed::SECOND, Keyed::THIRD] {
            let n = keyed.n;
            for code in keyed.accounts {
                for side in ["dr", "cr"] {
                    let index = format!(
                        "CREATE INDEX led_core_gl_entries__ix_{side}_sub{n} ON led_core_gl_entries(org_id, {side}_sub{n}, date, seq) WHERE {side}_account = '{code}'"
                    );
                    assert!(ddl.contains(&index), "{side} {code}: {ddl:#?}");
                }
            }
        }
    }
}
