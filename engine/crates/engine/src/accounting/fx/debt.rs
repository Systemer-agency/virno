//! The exchange difference of a settled currency debt: the calculator [`DebtDifference`] (source
//! [`CODE`] `fx_settlement`, «Курсова різниця») is the only writer of the difference that a
//! payment, a refund or a return books on the date of the operation for the part of a currency
//! monetary item that it settles.
//!
//! Law: НП(С)БО 21 «Вплив змін валютних курсів» (наказ Мінфіну № 193, ред. від 05.11.2024,
//! https://zakon.rada.gov.ua/laws/show/z0515-00), п. 4: receivables and payables to be settled in a
//! fixed amount of a currency are monetary items; п. 8: «Визначення курсових різниць за монетарними
//! статтями в іноземній валюті проводиться на дату балансу, а також на дату здійснення
//! господарської операції в її межах»; абз. 2–3: 714 / 945 for operating activity, 744 / 974 for
//! investing and financing (one rule of the core, [`super::difference_targets`]); п. 6: an advance
//! is a non-monetary item kept at the rate of the day it was paid or received.
//!
//! **Why a calculator, not the posting**: the settled part leaves the item at its book value, the
//! proportional share of the item's hryvnias just before the document (the average valuation; an
//! advance leaves at its historical value), and that value depends on every earlier document of the
//! item. A document entered or changed back-dated changes the book value before the later
//! settlements, so their differences follow the final chronology (the scenario
//! `cash/fx-backdated-payment-recalculates-later-settlement`). The rule
//! `fx_settlement.incremental_equals_full`, which the engine derives for every calculator, checks
//! it. A document declares only **what** it settles at the rate of its date (the attribute
//! [`FX_DEBT`] of its movement) and never writes the difference: [`book_difference`] is private to
//! the core (`engine-seal`, `debt_difference_outside_calculator`), and the rule
//! `engine.fx_difference_by_calculator` rolls back a posting that books one itself.
//!
//! Two kinds of keys:
//!
//! * **a contract**: a key of the register `settlements` (counterparty, contract, side) of a
//!   contract in a foreign currency. Its movements are replayed in moment order from the change,
//!   the balance of the register carried on in memory; a movement marked [`FX_DEBT`] is one of:
//!   - a payment (the document's entries money ↔ the debt account, Дт 31 Кт 362 / Дт 632 Кт 31):
//!     the settled part against the share of the debt account just before it
//!     ([`settlements::fx::settled_difference`]);
//!   - a refund of an advance (money ↔ the advance account, Дт 681 Кт 31 / Дт 31 Кт 371): the
//!     refunded advance at its historical value ([`settlements::fx::advance_refund_difference`]);
//!   - a return or a price decrease (no money): the part of the debt it settles is taken against
//!     its book value, and the part above the debt is an advance at the rate of the document, with
//!     no difference ([`settlements::fx::return_difference`]).
//!
//!   The calculator writes the entry Дт 362 Кт 714 / Дт 945 Кт 362 (632, 681, 371) and the
//!   hryvnia-only movement of `settlements` (`engine.settlements_match_ledger`). The split of the
//!   money into the debt and the advance is the job of the calculator `settlement_split`: this one
//!   runs after it in every round ([`Calculator::after`]) and reads the split it left.
//! * **a money holder**: a key of the register `cash` in a foreign currency, for the money
//!   documents that settle a currency item outside the settlements of a contract (the attribute
//!   [`FX_DEBT`] of their `cash` movement): «Інша операція» on a currency account (685, 377, 372
//!   …), the refund of an overpayment that the buyer demanded back on 685, and payments under a
//!   financial contract (a loan, a deposit, interest, an operating lease). Every entry of the
//!   document between the money and a currency item settles the item: its hryvnias against the
//!   share of the item's ledger balance (the account with its subconto, in the currency) just
//!   before the document, plus what the document itself added to it first (the interest a repayment
//!   accrues up to its date). The later settlements of the same item from another holder are
//!   computed again too ([`DebtDifference`] reads them by item), as are the refunds of a contract's
//!   685 after a change of the demand that moved the overpayment there (its `settlements` movement
//!   carries [`DebtValue::Book`]).
//!
//!   The reads do not grow with the documents that settle an item ([`ItemLedgers`]): the entries of
//!   the item from the first moment the run needs it are read once (the documents that settle it
//!   from a holder are found among them), and its balance just before that moment once, when a
//!   document needs it. The balance just before every later document is carried on in memory with
//!   the entries of every source, the differences just booked in place of the stored ones (as
//!   `fx_money` carries the balance of a holder).
//!
//! Advances (371, 681) are non-monetary items (п. 6): they are never revalued, and a refund takes
//! them out at the historical value. Only the documents of modules declare a settlement: documents
//! taken as entered («Введення залишків», «Ручна операція»; Закон № 996-XIV ст. 9) and
//! «Взаємозалік» declare none and get no difference; the month-end revaluation brings the item to
//! the rate.

use std::collections::{BTreeMap, BTreeSet};

use kernel::{Amount, CurAmount, Currency, Id, Moment, MomentBound, Valued};
use serde::{Deserialize, Serialize};

use crate::accounting::cash::{CashRecord, HolderKind};
use crate::accounting::settlements::{
    self, Balance, LedgerParts, Position, SettlementRecord, Side, accounts::SideAccounts,
};
use crate::document::MovementSet;
use crate::error::Result;
use crate::gl::{AccBalanceRow, AccountQuery, EntryQuery, GlEntry, StoredGlEntry};
use crate::kinds::Contract;
use crate::platform::ledger::calc::{Calculator, DimKey, Span, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::posting::PostingReads;
use crate::registers::{DimFilter, MovementQuery, Recorder, RegMovement, StoredMovement};
use crate::typed::Kind;

/// The code of the calculator [`DebtDifference`]: the source of the exchange differences of the
/// settled currency items.
pub const CODE: &str = "fx_settlement";

/// The attribute of a movement by which a document declares that it settles currency items at the
/// rate of its date ([`DebtValue`]): on its `settlements` movement, the debt (or the advance) of
/// its contract; on its `cash` movement, the items its money is posted against.
pub const FX_DEBT: &str = "fxDebt";

/// What the document left in the registers of the items it settles ([`FX_DEBT`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DebtValue {
    /// The items moved at the rate of the date, as the ledger: the difference moves the register
    /// of the item too (`settlements`, `accountable`).
    Rate,
    /// The register of the item took its book value already (the debt of a financial contract,
    /// `finance_debt`): the difference is an entry only.
    Book,
}

impl DebtValue {
    /// The declaration of a stored movement (`None` if there is none); a value that is not a
    /// [`DebtValue`] is a data error.
    pub fn of(m: &StoredMovement) -> Result<Option<DebtValue>> {
        let Some(v) = m.attrs.as_ref().and_then(|a| a.get(FX_DEBT)) else {
            return Ok(None);
        };
        serde_json::from_value(v.clone())
            .map(Some)
            .map_err(|e| crate::error::Error::internal(format!("«{FX_DEBT}» руху {}: {e}", m.id)))
    }

    /// `m` with the declaration (other attributes kept).
    pub fn stamp(self, mut m: RegMovement) -> RegMovement {
        let mut attrs = match m.attrs.take() {
            Some(serde_json::Value::Object(o)) => o,
            _ => serde_json::Map::new(),
        };
        attrs.insert(FX_DEBT.into(), serde_json::json!(self));
        m.attrs = Some(serde_json::Value::Object(attrs));
        m
    }
}

/// The accounts of the calculator's entries: currency items (34 investments, 36 / 37 receivables
/// and advances, 50 – 53, 60 – 63 liabilities, 68 other liabilities and advances received) and the
/// exchange differences of operating and non-operating activity.
const ACCOUNTS: &[&str] = &[
    crate::acc::SHORT_TERM_BILLS_RECEIVED.code(),
    crate::acc::CUSTOMERS.code(),
    crate::acc::OTHER_DEBTORS_GROUP.code(),
    crate::acc::LONG_TERM_LOANS.code(),
    crate::acc::LONG_TERM_BILLS_ISSUED.code(),
    crate::acc::BONDS.code(),
    crate::acc::LONG_TERM_LEASE_LIABILITIES.code(),
    crate::acc::OTHER_LONG_TERM_LIABILITIES.code(),
    crate::acc::SHORT_TERM_LOANS.code(),
    crate::acc::CURRENT_PORTION_OF_LONG_TERM_DEBT.code(),
    crate::acc::SHORT_TERM_BILLS_ISSUED.code(),
    crate::acc::SUPPLIERS_GROUP.code(),
    crate::acc::OTHER_SETTLEMENTS.code(),
    crate::acc::OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::OPERATING_EXCHANGE_LOSSES.code(),
    crate::acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// The registers of the items that the difference moves with the entry ([`DebtValue::Rate`]).
const REGISTERS: &[&str] = &[
    SettlementRecord::CODE,
    crate::accounting::accountable::REGISTER,
];

/// The account and the contract of an item, and the month: the accounting policy is dated, and one
/// run goes over many months.
type TargetsKey = (
    String,
    Option<crate::typed::Ref<crate::kinds::Contract>>,
    kernel::Period,
);

/// What the entries read once per run of the calculator: the chart, the accounts and the items
/// of a gain and a loss, by [`TargetsKey`].
#[derive(Default)]
pub(crate) struct Refs {
    chart: Option<crate::Chart>,
    targets: BTreeMap<TargetsKey, super::FxTargets>,
    items: BTreeMap<(&'static str, &'static str), Option<Id>>,
    registers: Option<crate::register_side::RegisterAccounts>,
}

impl Refs {
    /// The chart of accounts (an `Arc` inside: a clone is cheap).
    fn chart(&mut self, ctx: &dyn PostingReads) -> Result<crate::Chart> {
        if let Some(c) = &self.chart {
            return Ok(c.clone());
        }
        let c = ctx.chart()?;
        self.chart = Some(c.clone());
        Ok(c)
    }

    fn targets(
        &mut self,
        ctx: &dyn PostingReads,
        org: &Id,
        date: kernel::Date,
        account: &str,
        contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
    ) -> Result<super::FxTargets> {
        let key = (account.to_string(), contract, kernel::Period::of(date));
        if let Some(t) = self.targets.get(&key) {
            return Ok(*t);
        }
        let t = super::difference_targets(ctx, org, date, account, contract)?;
        self.targets.insert(key, t);
        Ok(t)
    }

    fn item(
        &mut self,
        ctx: &dyn PostingReads,
        catalog: &'static str,
        code: &'static str,
    ) -> Result<Option<Id>> {
        if let Some(id) = self.items.get(&(catalog, code)) {
            return Ok(*id);
        }
        let id = ctx.catalog_by_code(catalog, code)?.map(|i| i.id);
        self.items.insert((catalog, code), id);
        Ok(id)
    }
}

/// One difference to book on a currency item ([`book_difference`]).
#[derive(Debug, Clone)]
pub(crate) struct Difference {
    /// The account of the item and its subconto.
    pub account: String,
    pub subs: [Option<String>; 3],
    /// The contract of the item (it names the activity of the difference).
    pub contract: Option<Id>,
    pub currency: Currency,
    /// The change of the item's hryvnias on its debit: positive is a gain Дт item Кт 714 (744),
    /// more receivable or less payable; negative is a loss Дт 945 (974) Кт item.
    pub debit: Amount,
    pub content: String,
}

/// A difference entry added to `set` on `line`: Дт item Кт 714 (744) or Дт 945 (974) Кт item, with
/// the side of the item named in its currency with no amount in it (НП(С)БО 21 п. 8). Private to
/// the core: the calculator [`DebtDifference`] is the only writer (a module that books it in a
/// posting does not compile: `engine-seal`, `debt_difference_outside_calculator`).
pub(crate) fn book_difference(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    org: &Id,
    date: kernel::Date,
    refs: &mut Refs,
    d: &Difference,
    line: i64,
) -> Result<()> {
    if d.debit.is_zero() {
        return Ok(());
    }
    let t = refs.targets(
        ctx,
        org,
        date,
        &d.account,
        d.contract.map(crate::typed::Ref::new),
    )?;
    let gain = d.debit.is_positive();
    let (other, kind, item) = if gain {
        (
            t.gain,
            "income_item",
            refs.item(ctx, "income_item", t.gain_item)?,
        )
    } else {
        (
            t.loss,
            "expense_item",
            refs.item(ctx, "expense_item", t.loss_item)?,
        )
    };
    let chart = refs.chart(ctx)?;
    let currency_account = chart.get(&d.account).is_some_and(|a| a.currency);
    let none = CurAmount::zero(d.currency);
    let subs = d.subs.clone().map(|s| s.filter(|v| !v.is_empty()));
    let mut e = if d.debit.is_positive() {
        let mut e = GlEntry::between(
            crate::typed::Account::stored(&d.account),
            crate::typed::Account::stored(other),
            d.debit,
        );
        e.dr_sub = subs;
        if currency_account {
            e = e.dr_cur(none);
        }
        if let Some(id) = item {
            e = e.cr_by_kind(&chart, [(kind, id)]);
        }
        e
    } else {
        let mut e = GlEntry::between(
            crate::typed::Account::stored(other),
            crate::typed::Account::stored(&d.account),
            -d.debit,
        );
        e.cr_sub = subs;
        if currency_account {
            e = e.cr_cur(none);
        }
        if let Some(id) = item {
            e = e.dr_by_kind(&chart, [(kind, id)]);
        }
        e
    };
    e = e.content(d.content.clone()).line(line);
    set.entry(e);
    Ok(())
}

/// The calculator «Курсова різниця розрахунків» (`fx_settlement`): see the module
/// documentation.
pub struct DebtDifference;

/// One recorder of a contract key: what it moved the register by, whether it settles at the rate of
/// its date, and the lines of the calculator's own rows of the key on it.
#[derive(Debug)]
struct Step {
    recorder: Recorder,
    /// The primary movements of the key, signed (the register: debt − advance).
    primary: (Amount, Amount),
    /// All movements of the key except the calculator's own.
    moved: (Amount, Amount),
    settles: bool,
    /// The document moved an item outside the contract at its book value ([`DebtValue::Book`]:
    /// the overpayment a buyer demands back, moved to 685).
    moves_item: bool,
    /// The line of the recorder's primary movement of the key, which is also the line of the
    /// calculator's rows of the key on the recorder (the lines of each source are its own).
    line: i64,
    own_lines: Vec<i64>,
}

/// The settlement a marked recorder of a contract makes ([`DebtDifference::contract_difference`]).
#[derive(Debug, Clone, Copy)]
struct Settled {
    uah: Amount,
    /// In the contract currency.
    cur: CurAmount,
}

impl Settled {
    fn zero(currency: Currency) -> Settled {
        Settled {
            uah: Amount::ZERO,
            cur: CurAmount::zero(currency),
        }
    }
}

/// The register balance of a contract key just before a step: the balance before the first replayed
/// step (read once, when a step needs it) plus what the earlier steps moved it by.
struct RegisterBefore {
    start: Option<(Amount, Amount)>,
    /// What the replayed steps moved the key by so far (with the differences just booked).
    moved: (Amount, Amount),
}

impl RegisterBefore {
    /// The balance just before the step whose predecessors moved the key by `moved_before`.
    fn before(
        &mut self,
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        filter: &DimFilter,
        from: Moment,
        moved_before: (Amount, Amount),
    ) -> Result<(Amount, Amount)> {
        let start = match self.start {
            Some(s) => s,
            None => {
                let f = SettlementRecord::F;
                let row = tx.balance_total(
                    SettlementRecord::CODE,
                    org,
                    MomentBound::Before(from),
                    filter,
                )?;
                let s = (
                    row.amount(f.amount.name())?,
                    row.amount(f.cur_amount.name())?,
                );
                self.start = Some(s);
                s
            }
        };
        Ok((start.0 + moved_before.0, start.1 + moved_before.1))
    }
}

/// A currency item outside the settlements of a contract: the account, its subconto, the
/// currency.
type Item = (String, [Option<String>; 3], Currency);

/// A money document that settles items from a holder: its key in the order of the run, the
/// recorder and what it left in the registers of the items.
type Marked = ((Moment, Id), (Recorder, DebtValue));

/// What one side of an entry moved an item by (debit − credit), as the balance of the ledger
/// counts it.
#[derive(Debug, Clone, Copy)]
struct ItemRow {
    moment: Moment,
    recorder: Id,
    /// The calculator's own row: rewritten when its recorder is replayed.
    own: bool,
    uah: Amount,
    /// In the item currency.
    cur: CurAmount,
}

/// The ledger of one item from `from` on, read once per run.
struct ItemLedger {
    from: Moment,
    /// The balance just before `from` (hryvnias, currency): read when a document needs it.
    start: Option<(Amount, Amount)>,
    /// Sides of entries on the item, in its currency, from `from` on, with the differences the run
    /// rewrote in place of the stored ones.
    rows: Vec<ItemRow>,
    /// The documents with a primary entry between the money and the item from `from` on (any
    /// currency): the candidates for a later settlement of it.
    money: Vec<(Moment, Id)>,
}

/// The items outside the settlements of contracts that a run of [`DebtDifference`] settles: the
/// balance of an item just before a document without reading its ledger for each document.
///
/// Documents are replayed in moment order, so an item is read from the first moment the run needs
/// it, and every rewrite of the run is at that moment or later. The balance read once before that
/// moment plus the rows after it (kept by [`ItemLedgers::forget_own`] and [`ItemLedgers::add_own`])
/// is therefore the ledger. An earlier moment, if it is ever needed, reads the item again.
#[derive(Default)]
struct ItemLedgers {
    ledgers: BTreeMap<Item, ItemLedger>,
    /// The mark of a money document ([`FX_DEBT`] on its `cash` movement), read once per run.
    marks: BTreeMap<Id, Option<Marked>>,
}

/// The query of an item: the account (with its sub-accounts) and the subconto it names.
fn item_query(item: &Item) -> [Option<String>; 3] {
    item.1.clone().map(|s| s.filter(|v| !v.is_empty()))
}

/// Whether a side of an entry is on the item (any currency): the account under the account of
/// the item and the subconto the item names.
fn on_item(chart: &crate::Chart, item: &Item, account: &str, subs: &[Option<String>; 3]) -> bool {
    chart.is_under(account, &item.0)
        && item_query(item)
            .iter()
            .zip(subs)
            .all(|(want, got)| want.as_ref().is_none_or(|w| got.as_ref() == Some(w)))
}

/// What the entry moved the item by in its currency (debit − credit; the sides without the item
/// currency are not in its balance, as `account_balance` by currency).
fn item_move(chart: &crate::Chart, item: &Item, e: &GlEntry) -> Option<(Amount, CurAmount)> {
    let mut moved: Option<(Amount, CurAmount)> = None;
    for (dr, account, subs, cur) in [
        (true, &e.dr, &e.dr_sub, e.dr_cur),
        (false, &e.cr, &e.cr_sub, e.cr_cur),
    ] {
        let Some(cur) = cur.filter(|c| c.currency() == item.2) else {
            continue;
        };
        if !on_item(chart, item, account, subs) {
            continue;
        }
        let (uah, cur) = if dr {
            (e.amount, cur)
        } else {
            (-e.amount, -cur)
        };
        moved = Some(match moved {
            // Both in the currency of the item (the filter above).
            Some((u, c)) => (u + uah, CurAmount::new(c.amount() + cur.amount(), item.2)),
            None => (uah, cur),
        });
    }
    moved
}

impl ItemLedgers {
    /// The ledger of `item` from `from` or earlier; it is read if the run has none that starts
    /// there.
    fn ledger(
        &mut self,
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        chart: &crate::Chart,
        item: &Item,
        from: Moment,
    ) -> Result<&mut ItemLedger> {
        let fresh = self.ledgers.get(item).is_none_or(|l| l.from > from);
        if fresh {
            let q = EntryQuery {
                org: Some(*org),
                from: Some(from.date),
                account: Some(item.0.clone()),
                sub_filter: item_query(item),
                ..EntryQuery::default()
            };
            let own = tx.code();
            let (mut rows, mut money) = (Vec::new(), Vec::new());
            for e in tx.gl_entries(&q)? {
                if e.moment < from {
                    continue;
                }
                if e.source == "primary"
                    && (is_holder_money(chart, &e.entry.dr) || is_holder_money(chart, &e.entry.cr))
                {
                    money.push((e.moment, e.recorder_id));
                }
                if let Some((uah, cur)) = item_move(chart, item, &e.entry) {
                    rows.push(ItemRow {
                        moment: e.moment,
                        recorder: e.recorder_id,
                        own: e.source == own,
                        uah,
                        cur,
                    });
                }
            }
            self.ledgers.insert(
                item.clone(),
                ItemLedger {
                    from,
                    start: None,
                    rows,
                    money,
                },
            );
        }
        self.ledgers
            .get_mut(item)
            .ok_or_else(|| crate::error::Error::internal("статтю не прочитано"))
    }

    /// The balance of `item` just before `at` (hryvnias, currency): one read of the ledger per
    /// item and run, then the rows in memory.
    fn before(
        &mut self,
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        chart: &crate::Chart,
        item: &Item,
        at: Moment,
    ) -> Result<(Amount, Amount)> {
        let ledger = self.ledger(tx, org, chart, item, at)?;
        let (mut uah, mut cur) = match ledger.start {
            Some(s) => s,
            None => {
                let (account, _, currency) = item;
                let mut q = AccountQuery::new(account).by_currency();
                for (n, s) in item_query(item).iter().enumerate() {
                    if let Some(s) = s {
                        q = q.sub(n, s);
                    }
                }
                let rows: Vec<AccBalanceRow> = tx
                    .account_balance(org, &q, MomentBound::Before(ledger.from))?
                    .into_iter()
                    .filter(|r| r.cur().is_some_and(|c| c.currency() == *currency))
                    .collect();
                let s = (
                    rows.iter().map(AccBalanceRow::net).sum(),
                    rows.iter()
                        .filter_map(AccBalanceRow::cur)
                        .map(|c| c.amount())
                        .sum(),
                );
                ledger.start = Some(s);
                s
            }
        };
        // The rows are in the currency of the item (`item_move`).
        for r in ledger.rows.iter().filter(|r| r.moment < at) {
            uah += r.uah;
            cur += r.cur.amount();
        }
        Ok((uah, cur))
    }

    /// The later documents that settle `item` from a money holder, from `from` on (`out` holds
    /// those the run already has).
    fn later(
        &mut self,
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        chart: &crate::Chart,
        item: &Item,
        from: Moment,
        out: &mut BTreeMap<(Moment, Id), (Recorder, DebtValue)>,
    ) -> Result<()> {
        let candidates: Vec<(Moment, Id)> = self
            .ledger(tx, org, chart, item, from)?
            .money
            .iter()
            .filter(|(m, _)| *m >= from)
            .copied()
            .collect();
        for at in candidates {
            if out.contains_key(&at) {
                continue;
            }
            let mark = match self.marks.get(&at.1) {
                Some(mark) => *mark,
                None => {
                    let mark = Self::mark_of(tx, &at.1)?;
                    self.marks.insert(at.1, mark);
                    mark
                }
            };
            if let Some((k, v)) = mark {
                out.insert(k, v);
            }
        }
        Ok(())
    }

    /// The mark of a money document: its primary `cash` movement with [`FX_DEBT`].
    fn mark_of(tx: &DerivedTx<'_, '_>, recorder: &Id) -> Result<Option<Marked>> {
        for m in tx.recorder_movements(recorder)? {
            if m.source == "primary"
                && m.register == crate::accounting::cash::REGISTER
                && let Some(value) = DebtValue::of(&m)?
            {
                return Ok(Some(((m.moment, m.recorder_id), (m.recorder(), value))));
            }
        }
        Ok(None)
    }

    /// The calculator's own rows of `recorder` (at `at`) are deleted, so they are removed from
    /// every item.
    fn forget_own(&mut self, recorder: &Id, at: Moment) {
        for l in self.ledgers.values_mut() {
            l.rows.retain(|r| !(r.own && r.recorder == *recorder));
            // A rewrite before the balance read: read it again (the run goes in moment order, so
            // this does not happen).
            if at < l.from {
                l.start = None;
            }
        }
    }

    /// The calculator's newly written entry `e` of `recorder` (at `at`) joins every item it is on.
    fn add_own(&mut self, chart: &crate::Chart, recorder: &Id, at: Moment, e: &GlEntry) {
        for (item, l) in &mut self.ledgers {
            let Some((uah, cur)) = item_move(chart, item, e) else {
                continue;
            };
            if at < l.from {
                l.start = None;
                continue;
            }
            let n = l.rows.partition_point(|r| r.moment <= at);
            l.rows.insert(
                n,
                ItemRow {
                    moment: at,
                    recorder: *recorder,
                    own: true,
                    uah,
                    cur,
                },
            );
        }
    }
}

/// `query` through the last moment of `span`, when it has one (`platform::ledger::cutoff`).
fn bounded(query: MovementQuery, span: Span) -> MovementQuery {
    match span.through {
        Some(through) => query.through(MomentBound::Through(through)),
        None => query,
    }
}

impl DebtDifference {
    /// Replays the key `(counterparty, contract, side)` from `from` (inclusive).
    #[expect(
        clippy::too_many_arguments,
        reason = "the parts of one key of the register and the run"
    )]
    fn rebuild_contract(
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        counterparty: crate::typed::Ref<crate::kinds::Counterparty>,
        contract: crate::typed::Ref<crate::kinds::Contract>,
        side: Side,
        span: Span,
        refs: &mut Refs,
        items: &mut BTreeMap<Item, Moment>,
    ) -> Result<()> {
        let f = SettlementRecord::F;
        let from = span.from;
        let filter = settlements::filter(counterparty, contract, side);
        let movements = tx.movements(&bounded(
            MovementQuery::new(SettlementRecord::CODE, *org)
                .filter(filter.clone())
                .after(MomentBound::Before(from)),
            span,
        ))?;
        let own = tx.code().to_string();
        let signed = |m: &StoredMovement| -> Result<(Amount, Amount)> {
            let (uah, cur) = (
                m.row.amount(f.amount.name())?,
                m.row.amount(f.cur_amount.name())?,
            );
            Ok(if m.sign < 0 { (-uah, -cur) } else { (uah, cur) })
        };
        let mut steps: BTreeMap<(Moment, Id), Step> = BTreeMap::new();
        // A hryvnia contract keeps `curAmount` = `amount` in the register: such a key is not read
        // further (the contract currency is a read of the catalog).
        let mut in_currency = false;
        for m in &movements {
            let step = steps
                .entry((m.moment, m.recorder_id))
                .or_insert_with(|| Step {
                    recorder: m.recorder(),
                    primary: (Amount::ZERO, Amount::ZERO),
                    moved: (Amount::ZERO, Amount::ZERO),
                    settles: false,
                    moves_item: false,
                    line: i64::MAX,
                    own_lines: Vec::new(),
                });
            if m.source == own {
                step.own_lines.push(m.line_no);
                continue;
            }
            let (uah, cur) = signed(m)?;
            in_currency |= uah != cur;
            step.moved = (step.moved.0 + uah, step.moved.1 + cur);
            if m.source == "primary" {
                step.primary = (step.primary.0 + uah, step.primary.1 + cur);
                step.line = step.line.min(m.line_no);
                match DebtValue::of(m)? {
                    Some(DebtValue::Rate) => step.settles = true,
                    Some(DebtValue::Book) => step.moves_item = true,
                    None => {}
                }
            }
        }
        if !in_currency && steps.values().all(|s| s.own_lines.is_empty()) {
            return Ok(());
        }
        // The overpayment the buyer demanded back is on the contract's 685, so its refunds follow a
        // back-dated change of the demand.
        let currency = super::contract_currency_of(tx, &contract.id())?;
        if side == Side::Customer && currency.is_foreign() && steps.values().any(|s| s.moves_item) {
            let subs = [
                Some(counterparty.to_string()),
                Some(contract.to_string()),
                None,
            ];
            let item = (
                crate::accounting::chart::acc::OTHER_CREDITORS
                    .code()
                    .to_string(),
                subs,
                currency,
            );
            let at = items.entry(item).or_insert(from);
            *at = (*at).min(from);
        }
        if steps.values().all(|s| !s.settles && s.own_lines.is_empty()) {
            return Ok(());
        }
        let foreign = currency.is_foreign();
        // The party's settlement accounts: a nonresident is on 362 / 632, a domestic party (even
        // under a contract in a currency) on 361 / 631 (`settlements::foreign_accounts`); all four
        // are currency accounts of the chart.
        let party = crate::accounting::settlements::foreign_accounts(tx, &counterparty.id())?;
        let accounts = SideAccounts::resolve(tx, org, from.date, side, party)?;
        let chart = refs.chart(tx)?;
        let debt_in_currency = chart.get(&accounts.debt).is_some_and(|a| a.currency);
        // The register balance just before `from`: read when a refund or a return needs it (a
        // payment reads the ledger only).
        let mut register = RegisterBefore {
            start: None,
            moved: (Amount::ZERO, Amount::ZERO),
        };
        let (cp_s, contract_s) = (counterparty.to_string(), contract.to_string());
        for step in steps.into_values() {
            for line in &step.own_lines {
                tx.delete_movements(&step.recorder.id, Some(*line))?;
                tx.delete_gl_entries(&step.recorder.id, Some(*line))?;
            }
            let moved_before = register.moved;
            register.moved = (moved_before.0 + step.moved.0, moved_before.1 + step.moved.1);
            if !step.settles || !foreign || !debt_in_currency {
                continue;
            }
            let Some(d) = Self::contract_difference(
                tx,
                org,
                &step,
                (&mut register, moved_before, &filter, from),
                (&cp_s, &contract_s),
                (side, currency, &accounts),
            )?
            else {
                continue;
            };
            if d.debit.is_zero() {
                continue;
            }
            let line = step.line;
            let mut set = MovementSet::new();
            book_difference(tx, &mut set, org, step.recorder.moment.date, refs, &d, line)?;
            // The register mirrors the hryvnias of the item: «нам винні» (customer) grows with a
            // debit of the receivable, «ми винні» (supplier) with a credit of the payable.
            let grows = match side {
                Side::Customer => d.debit.is_positive(),
                Side::Supplier => d.debit.is_negative(),
            };
            let delta = d.debit.abs();
            set.movement(
                RegMovement::new(SettlementRecord::CODE, if grows { 1 } else { -1 })
                    .dim(f.counterparty.name(), counterparty)
                    .dim(f.contract.name(), contract)
                    .dim(f.side.name(), side.code())
                    .amount(f.amount.name(), delta)
                    .amount(f.cur_amount.name(), Amount::ZERO)
                    .amount(f.vat_amount.name(), Amount::ZERO)
                    .line(line),
            );
            register.moved.0 += if grows { delta } else { -delta };
            for e in &set.gl {
                tx.insert_gl_entry(&step.recorder, e, &chart)?;
            }
            for m in &set.regs {
                tx.insert_movement(&step.recorder, m)?;
            }
        }
        Ok(())
    }

    /// The difference for a contract's recorder that settles at the rate of its date, from its own
    /// entries (the split `settlement_split` left) and the balance just before it.
    fn contract_difference(
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        step: &Step,
        (register, moved_before, filter, from): (
            &mut RegisterBefore,
            (Amount, Amount),
            &DimFilter,
            Moment,
        ),
        (cp, contract): (&str, &str),
        (side, currency, accounts): (Side, Currency, &SideAccounts),
    ) -> Result<Option<Difference>> {
        let chart = tx.chart()?;
        let ledger = Position::at(
            tx,
            org,
            accounts,
            side,
            crate::typed::Ref::new(Id::parse(cp)?),
            crate::typed::Ref::new(Id::parse(contract)?),
            MomentBound::Before(step.recorder.moment),
        )?;
        // The money of the document against the debt and the advance accounts of the key, in the
        // direction that settles them.
        let (mut debt, mut advance) = (Settled::zero(currency), Settled::zero(currency));
        for s in tx.recorder_entries(&step.recorder.id)? {
            if s.source != "primary" {
                continue;
            }
            let e = &s.entry;
            for (money_dr, item, subs, money_cur) in [
                (true, &e.cr, &e.cr_sub, e.dr_cur),
                (false, &e.dr, &e.dr_sub, e.cr_cur),
            ] {
                let money = if money_dr { &e.dr } else { &e.cr };
                if !is_holder_money(&chart, money) || !accounts.is_key(item, subs, cp, contract) {
                    continue;
                }
                // A money side without a currency amount is a hryvnia holder, which settles nothing
                // in the currency; a currency other than the contract's is an error (added below).
                // saturate: a hryvnia holder settles nothing in the currency
                let cur = money_cur.unwrap_or(CurAmount::zero(currency));
                let is_debt = accounts.debt_accounts.contains(item.as_str());
                // For customers, money in settles the debt and money out settles the advance; for
                // suppliers it is the reverse.
                let settles = match (side, is_debt) {
                    (Side::Customer, true) | (Side::Supplier, false) => money_dr,
                    (Side::Customer, false) | (Side::Supplier, true) => !money_dr,
                };
                if !settles {
                    continue;
                }
                let part = if is_debt { &mut debt } else { &mut advance };
                part.uah += e.amount;
                part.cur = part.cur.checked_add(cur)?;
            }
        }
        let code = currency.as_str();
        if debt.cur.is_positive() {
            // П(С)БО 21 п. 8: the settled part against its book value
            let diff = settlements::fx::settled_difference(
                ledger.debt_uah,
                ledger.debt_cur,
                debt.uah,
                debt.cur,
            )?;
            let note = debt.cur.checked_cmp(ledger.debt_cur)?.is_lt().then(|| {
                format!(
                    ": погашено {} {code} з {} {code} боргу; балансова оцінка погашеної частини {} = {} × {} / {} (середня оцінка боргу за договором), за курсом дня {}",
                    kernel::format_amount_ua(debt.cur.amount()),
                    kernel::format_amount_ua(ledger.debt_cur.amount()),
                    kernel::format_amount_ua(debt.uah - diff),
                    kernel::format_amount_ua(ledger.debt_uah),
                    kernel::format_amount_ua(debt.cur.amount()),
                    kernel::format_amount_ua(ledger.debt_cur.amount()),
                    kernel::format_amount_ua(debt.uah),
                )
            });
            return Ok(Some(Self::of_contract(
                accounts.debt.clone(),
                side,
                (cp, contract),
                currency,
                diff,
                match note {
                    Some(note) => format!(
                        "Курсова різниця при погашенні заборгованості в {code} на дату розрахунку{note}"
                    ),
                    None => format!(
                        "Курсова різниця при погашенні заборгованості в {code} на дату розрахунку"
                    ),
                },
            )?));
        }
        if advance.uah.is_positive() {
            // The advance at its historical value (П(С)БО 21 п. 6); its currency amount is implied
            // by the register (the advance accounts keep none).
            let before = register.before(tx, org, filter, from, moved_before)?;
            let open = ledger
                .debt_cur
                .checked_sub(CurAmount::new(before.1, currency))?;
            let Some(d) = settlements::fx::advance_refund_difference(
                side,
                &accounts.advance,
                ledger.advance_uah,
                open,
                Valued::new(advance.cur, advance.uah).ok_or_else(|| {
                    crate::error::Error::internal(
                        "аванс у гривнях: курсова різниця не обчислюється",
                    )
                })?,
            )?
            else {
                return Ok(None);
            };
            let diff = match side {
                Side::Customer => d.amount,
                Side::Supplier => -d.amount,
            };
            return Ok(Some(Self::of_contract(
                accounts.advance.clone(),
                side,
                (cp, contract),
                currency,
                diff,
                format!(
                    "Курсова різниця при поверненні авансу в {code} (аванс — за курсом дати отримання)"
                ),
            )?));
        }
        // A return or a decrease of the price: the movement of the register settles the debt; its
        // part above the debt is an advance (a claim) at the rate of the document.
        let moved = Valued::new(CurAmount::new(-step.primary.1, currency), -step.primary.0);
        let Some(moved) = moved.filter(|t| t.cur().is_positive()) else {
            return Ok(None);
        };
        let before = register.before(tx, org, filter, from, moved_before)?;
        let date = step.recorder.moment.date;
        let rate = kernel::FxRate::entered(currency, tx.rate(code, date)?)
            .map_err(|e| crate::error::Error::validation(e.to_string()))?;
        let at_rate = Valued::new(moved.cur(), rate.convert(moved.cur())?)
            .unwrap_or_else(|| Valued::zero(currency));
        let balance = Balance {
            ledger: Some(LedgerParts {
                debt_uah: ledger.debt_uah,
                debt_cur: ledger.debt_cur,
                advance_uah: ledger.advance_uah,
                advance_cur: ledger
                    .debt_cur
                    .checked_sub(CurAmount::new(before.1, currency))?,
            }),
            ..Balance::of_register(before.0, CurAmount::new(before.1, currency))
        };
        let excess = settlements::return_excess_in(balance, at_rate)?;
        let diff = settlements::fx::return_difference(balance, moved, excess)?;
        let settled = moved.checked_sub(excess)?;
        Ok(Some(Self::of_contract(
            accounts.debt.clone(),
            side,
            (cp, contract),
            currency,
            diff,
            format!(
                "Курсова різниця погашеної документом частини боргу в {code} на дату документа: {} {code} з балансовою оцінкою {}, у документі {}",
                kernel::format_amount_ua(settled.cur().amount()),
                kernel::format_amount_ua(settled.uah() - diff),
                kernel::format_amount_ua(settled.uah()),
            ),
        )?))
    }

    /// The difference `diff` in a contract's register (the change of its hryvnias: debt − advance)
    /// on `account`.
    fn of_contract(
        account: String,
        side: Side,
        (cp, contract): (&str, &str),
        currency: Currency,
        diff: Amount,
        content: String,
    ) -> Result<Difference> {
        // For customers the register is the debit of the accounts, for suppliers their credit.
        let debit = match side {
            Side::Customer => diff,
            Side::Supplier => -diff,
        };
        Ok(Difference {
            account,
            subs: [Some(cp.to_string()), Some(contract.to_string()), None],
            contract: Some(Id::parse(contract)?),
            currency,
            debit,
            content,
        })
    }

    /// The marked recorders of a money holder in a foreign currency from `from`: what their money
    /// settles outside the settlements of a contract.
    fn holder_recorders(
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        key: &DimKey,
        span: Span,
        out: &mut BTreeMap<(Moment, Id), (Recorder, DebtValue)>,
    ) -> Result<()> {
        let kind = match key.dim(0) {
            Some("BANK") => HolderKind::Bank,
            Some("CASH") => HolderKind::Cash,
            _ => return Ok(()),
        };
        let (Some(account), Some(code)) = (key.dim(1), key.dim(2)) else {
            return Ok(());
        };
        if !super::is_foreign(code) {
            return Ok(());
        }
        let f = CashRecord::F;
        let filter = DimFilter::new()
            .eq(f.kind.name(), kind.code())
            .eq(f.account.name(), account)
            .eq(f.currency.name(), code);
        for m in tx.movements(&bounded(
            MovementQuery::new(crate::accounting::cash::REGISTER, *org)
                .filter(filter)
                .after(MomentBound::Before(span.from)),
            span,
        ))? {
            if m.source != "primary" {
                continue;
            }
            if let Some(value) = DebtValue::of(&m)? {
                out.insert((m.moment, m.recorder_id), (m.recorder(), value));
            }
        }
        Ok(())
    }

    /// Rewrites the differences of a marked money document: one per currency item its money
    /// settles. The items it settled are returned with the moment of the document.
    fn settle_items(
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        recorder: &Recorder,
        value: DebtValue,
        refs: &mut Refs,
        ledgers: &mut ItemLedgers,
    ) -> Result<Vec<Item>> {
        tx.delete_gl_entries(&recorder.id, None)?;
        tx.delete_movements(&recorder.id, None)?;
        ledgers.forget_own(&recorder.id, recorder.moment);
        let chart = refs.chart(tx)?;
        let entries: Vec<StoredGlEntry> = tx
            .recorder_entries(&recorder.id)?
            .into_iter()
            .filter(|e| e.source == "primary")
            .collect();
        // Per item: the money that settles it (hryvnias and currency, and whether the money goes
        // out, that is, a liability is settled) and the document's other entries on it.
        let mut settled: BTreeMap<Item, (Amount, Amount, bool)> = BTreeMap::new();
        for s in &entries {
            let e = &s.entry;
            for (money_dr, item, subs, cur) in [
                (true, &e.cr, &e.cr_sub, e.dr_cur),
                (false, &e.dr, &e.dr_sub, e.cr_cur),
            ] {
                let money = if money_dr { &e.dr } else { &e.cr };
                if !is_holder_money(&chart, money)
                    || super::activity::is_money(&chart, item)
                    || !chart.get(item).is_some_and(|a| a.currency)
                {
                    continue;
                }
                let Some(cur) = cur.filter(|c| c.currency().is_foreign()) else {
                    continue;
                };
                let entry = settled
                    .entry((item.to_string(), subs.clone(), cur.currency()))
                    .or_insert((Amount::ZERO, Amount::ZERO, !money_dr));
                entry.0 += e.amount;
                entry.1 += cur.amount();
            }
        }
        let mut out = Vec::new();
        for (line, (item, (paid_uah, paid_cur, expense))) in (1_i64..).zip(settled) {
            let (account, subs, currency) = &item;
            // The balance of the item just before the document ([`ItemLedgers`]).
            let (mut net_uah, mut net_cur) =
                ledgers.before(tx, org, &chart, &item, recorder.moment)?;
            // What the document itself added to the item before its money settles it (the interest
            // a repayment accrues up to its date, ЦКУ ст. 534).
            for s in &entries {
                let e = &s.entry;
                if is_holder_money(&chart, &e.dr) || is_holder_money(&chart, &e.cr) {
                    continue;
                }
                for (dr, acc, side_subs, cur) in [
                    (true, &e.dr, &e.dr_sub, e.dr_cur),
                    (false, &e.cr, &e.cr_sub, e.cr_cur),
                ] {
                    if acc != account || side_subs != subs {
                        continue;
                    }
                    // A side without the currency of the item adds hryvnias only.
                    let cur = match cur.filter(|c| c.currency() == *currency) {
                        Some(c) => c.amount(),
                        None => Amount::ZERO,
                    };
                    if dr {
                        net_uah += e.amount;
                        net_cur += cur;
                    } else {
                        net_uah -= e.amount;
                        net_cur -= cur;
                    }
                }
            }
            // The debt the money settles: a credit balance for an expense, a debit one for an
            // income.
            let (debt_uah, debt_cur) = if expense {
                (-net_uah, -net_cur)
            } else {
                (net_uah, net_cur)
            };
            let in_currency = |n: Amount| CurAmount::new(n, *currency);
            let mut diff = settlements::fx::settled_difference(
                debt_uah,
                in_currency(debt_cur),
                paid_uah,
                in_currency(paid_cur),
            )?;
            // The register of the item took its book value already (a financial contract), so the
            // item's ledger follows what the document moved the register by, the book value it
            // settled (the register is not replayed: the two stay equal even when an earlier
            // month-end revaluation is undone).
            if value == DebtValue::Book
                && let Some(target) =
                    Self::register_debit(tx, org, recorder, (account, subs), refs)?
            {
                let posted: Amount = entries
                    .iter()
                    .map(|s| {
                        let e = &s.entry;
                        let mut d = Amount::ZERO;
                        if e.dr == *account && e.dr_sub == *subs {
                            d += e.amount;
                        }
                        if e.cr == *account && e.cr_sub == *subs {
                            d -= e.amount;
                        }
                        d
                    })
                    .sum();
                let debit = target - posted;
                diff = if expense { -debit } else { debit };
            }
            out.push(item.clone());
            if diff.is_zero() {
                continue;
            }
            // The item keeps `diff` too much on the side of the money (an expense debited it, an
            // income credited it): the difference moves it back.
            let debit = if expense { -diff } else { diff };
            let contract = match chart
                .get(account)
                .and_then(|a| a.subconto.iter().position(|k| k == Contract::CODE))
                .and_then(|n| subs.get(n)?.as_deref())
                .filter(|s| !s.is_empty())
            {
                Some(s) => Some(Id::parse(s)?),
                None => None,
            };
            let code = currency.as_str();
            let partial = paid_cur < debt_cur;
            let d = Difference {
                account: account.clone(),
                subs: subs.clone(),
                contract,
                currency: *currency,
                debit,
                content: format!(
                    "Курсова різниця при погашенні заборгованості в {code} на дату розрахунку (рах. {account}): погашено {} {code}{} з балансовою оцінкою {}, за курсом дня {}",
                    kernel::format_amount_ua(paid_cur.min(debt_cur)),
                    if partial {
                        format!(
                            " з {} {code} (середня оцінка {})",
                            kernel::format_amount_ua(debt_cur),
                            kernel::format_amount_ua(debt_uah)
                        )
                    } else {
                        String::new()
                    },
                    kernel::format_amount_ua(paid_uah - diff),
                    kernel::format_amount_ua(paid_uah),
                ),
            };
            let mut set = MovementSet::new();
            book_difference(tx, &mut set, org, recorder.moment.date, refs, &d, line)?;
            if value == DebtValue::Rate {
                Self::register_side(tx, org, recorder, &d, line, refs, &mut set)?;
            }
            for e in &set.gl {
                tx.insert_gl_entry(recorder, e, &chart)?;
                ledgers.add_own(&chart, &recorder.id, recorder.moment, e);
            }
            for m in &set.regs {
                tx.insert_movement(recorder, m)?;
            }
        }
        Ok(out)
    }

    /// How the document's own movements changed the register that keeps `item` (the mirror of its
    /// account), as the change of the item's debit; `None` if the item is in no register.
    fn register_debit(
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        recorder: &Recorder,
        (account, subs): (&str, &[Option<String>; 3]),
        refs: &mut Refs,
    ) -> Result<Option<Amount>> {
        if refs.registers.is_none() {
            refs.registers = Some(crate::register_side::RegisterAccounts::load(
                tx,
                org,
                recorder.moment.date,
            )?);
        }
        let Some(registers) = refs.registers.as_ref() else {
            return Ok(None);
        };
        // A debit of one hryvnia on the item: the register key, the resource of the hryvnias and
        // whether a debit raises the register.
        let one = Amount::from_int(1);
        let probe = crate::register_side::register_movement(
            tx,
            registers,
            crate::register_side::Side {
                account,
                subs,
                row: None,
                net: one,
                qty: None,
                cur: crate::platform::integrity::SideCur::Difference,
            },
            crate::register_side::OtherSide::account(
                crate::accounting::chart::acc::OPERATING_EXCHANGE_GAINS.code(),
            ),
            recorder.id,
        )?;
        let Some(p) = probe.into_iter().next() else {
            return Ok(None);
        };
        let Some(hryvnias) = p.values.iter().find_map(|(n, v)| match v {
            crate::registers::ResValue::Amount(a) if *a == one => Some(n.clone()),
            crate::registers::ResValue::Amount(_)
            | crate::registers::ResValue::Qty(_)
            | crate::registers::ResValue::Int(_) => None,
        }) else {
            return Ok(None);
        };
        let mut change = Amount::ZERO;
        for m in tx.recorder_movements(&recorder.id)? {
            if m.source != "primary"
                || m.register != p.register
                || !p.dims.iter().all(|(n, v)| m.row.dim(n) == Some(v.as_str()))
            {
                continue;
            }
            let a = m.row.amount(&hryvnias)?;
            change += if m.sign > 0 { a } else { -a };
        }
        Ok(Some(if p.sign > 0 { change } else { -change }))
    }

    /// The difference movement of the register that keeps the item (`settlements` for an account of
    /// 36, 37, 63, 68 by its subconto, `accountable` for 372), because a document moved the item
    /// there at the rate of its date ([`DebtValue::Rate`]).
    fn register_side(
        tx: &DerivedTx<'_, '_>,
        org: &Id,
        recorder: &Recorder,
        d: &Difference,
        line: i64,
        refs: &mut Refs,
        set: &mut MovementSet,
    ) -> Result<()> {
        if refs.registers.is_none() {
            refs.registers = Some(crate::register_side::RegisterAccounts::load(
                tx,
                org,
                recorder.moment.date,
            )?);
        }
        let Some(registers) = refs.registers.as_ref() else {
            return Ok(());
        };
        let side = crate::register_side::Side {
            account: &d.account,
            subs: &d.subs,
            row: None,
            net: d.debit,
            qty: None,
            cur: crate::platform::integrity::SideCur::Difference,
        };
        for m in crate::register_side::register_movement(
            tx,
            registers,
            side,
            crate::register_side::OtherSide::account(
                crate::accounting::chart::acc::OPERATING_EXCHANGE_GAINS.code(),
            ),
            recorder.id,
        )? {
            if !REGISTERS.contains(&m.register.as_str()) {
                return Err(crate::error::Error::business(format!(
                    "Рахунок {} веде регістр «{}» модуля: курсову різницю за ним рахує документ модуля, а не «Інша операція» — проведіть розрахунок документом модуля",
                    d.account, m.register
                )));
            }
            set.movement(m.line(line));
        }
        Ok(())
    }
}

/// Whether an account holds a money holder's money: cash (30) or bank accounts (31).
fn is_holder_money(chart: &crate::Chart, account: &str) -> bool {
    [
        crate::accounting::chart::acc::CASH.code(),
        crate::accounting::chart::acc::BANK_ACCOUNTS.code(),
    ]
    .iter()
    .any(|m| chart.is_under(account, m))
}

impl Calculator for DebtDifference {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> crate::calc::Reads {
        crate::calc::Reads {
            info: &[
                "accounting_policy",
                "exchange_rate",
                crate::accounting::rule_start::RULE_START,
            ],
            cards: &["contract", "counterparty"],
            posted_cards: &["currency", "expense_item", "income_item"],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some(super::money::SOURCE_LABEL)
    }

    fn watches(&self) -> &[&str] {
        &[SettlementRecord::CODE, crate::accounting::cash::REGISTER]
    }

    /// `settlement_split` splits a payment into the debt and the advance: it rewrites the entries
    /// of the document in the same round, and the difference reads them.
    fn after(&self) -> &[&'static str] {
        &[settlements::split::CODE]
    }

    /// The difference on the item against 714 / 945 (744 / 974) and the hryvnia-only movement of
    /// the item's register (`settlements`, `accountable`).
    fn writes(&self) -> Writes {
        Writes {
            registers: REGISTERS,
            accounts: ACCOUNTS,
            ..Writes::NOTHING
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let keys: Vec<(DimKey, Span)> = keys
            .iter()
            .map(|k| {
                (
                    k.clone(),
                    Span {
                        from,
                        through: None,
                    },
                )
            })
            .collect();
        self.recalc_spans(tx, org, &keys)
    }

    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        let keys: Vec<(DimKey, Span)> = keys
            .iter()
            .map(|(k, from)| {
                (
                    k.clone(),
                    Span {
                        from: *from,
                        through: None,
                    },
                )
            })
            .collect();
        self.recalc_spans(tx, org, &keys)
    }

    /// The documents of a key are replayed in moment order, each against the books before it, so a
    /// span reads the documents of its key up to its last moment (an item they settle still brings
    /// its later settlements from other holders).
    fn replays_spans(&self) -> bool {
        true
    }

    /// Keys are independent: each is replayed from its own moment; the items outside contracts
    /// follow the moment order of the documents that settle them.
    fn recalc_spans(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Span)],
    ) -> Result<()> {
        let mut refs = Refs::default();
        let mut items: BTreeMap<Item, Moment> = BTreeMap::new();
        let mut recorders: BTreeMap<(Moment, Id), (Recorder, DebtValue)> = BTreeMap::new();
        for (key, span) in keys {
            if key.register == SettlementRecord::CODE {
                let (Some(cp), Some(contract), Some(side)) = (
                    crate::stored_id(key.dim(0), "вимір «Контрагент» регістра")?,
                    crate::stored_id(key.dim(1), "вимір «Договір» регістра")?,
                    key.dim(2).and_then(Side::parse),
                ) else {
                    continue;
                };
                Self::rebuild_contract(
                    tx,
                    org,
                    crate::typed::Ref::new(cp),
                    crate::typed::Ref::new(contract),
                    side,
                    *span,
                    &mut refs,
                    &mut items,
                )?;
            } else {
                Self::holder_recorders(tx, org, key, *span, &mut recorders)?;
            }
        }
        let mut ledgers = ItemLedgers::default();
        if !items.is_empty() {
            let chart = refs.chart(tx)?;
            for (item, from) in &items {
                ledgers.later(tx, org, &chart, item, *from, &mut recorders)?;
            }
        }
        // In moment order; a settled item brings the later settlements of it from other holders.
        let mut done: BTreeSet<(Moment, Id)> = BTreeSet::new();
        while let Some((at, (recorder, value))) = recorders.pop_first() {
            if !done.insert(at) {
                continue;
            }
            for item in Self::settle_items(tx, org, &recorder, value, &mut refs, &mut ledgers)? {
                let mut later = BTreeMap::new();
                let chart = refs.chart(tx)?;
                ledgers.later(tx, org, &chart, &item, at.0, &mut later)?;
                for (k, v) in later {
                    if k > at && !done.contains(&k) {
                        recorders.entry(k).or_insert(v);
                    }
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::chart::acc;

    fn chart() -> crate::Chart {
        crate::Chart::from_accounts(crate::accounts::chart_291())
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    fn item(account: &str, cp: &str) -> Item {
        (
            account.to_string(),
            [Some(cp.to_string()), None, None],
            Currency::USD,
        )
    }

    fn subs(cp: &str, contract: &str) -> [Option<String>; 3] {
        [Some(cp.to_string()), Some(contract.to_string()), None]
    }

    #[test]
    fn an_entry_moves_the_item_by_its_side_in_the_currency() {
        let chart = chart();
        let x = item(acc::OTHER_CREDITORS.code(), "cp");
        // Дт 685 Кт 312: the money settles a credit balance, the item's debit.
        let mut e = GlEntry::new(
            acc::OTHER_CREDITORS.code(),
            acc::BANK_FOREIGN.code(),
            a("4150"),
        )
        .dr_cur(usd("100"));
        e.dr_sub = subs("cp", "c1");
        assert_eq!(item_move(&chart, &x, &e), Some((a("4150"), usd("100"))));
        // Дт 945 Кт 685: the difference, in hryvnias only, with the currency named without an
        // amount.
        let mut e = GlEntry::new(
            acc::OPERATING_EXCHANGE_LOSSES.code(),
            acc::OTHER_CREDITORS.code(),
            a("30"),
        )
        .cr_cur(CurAmount::zero(Currency::USD));
        e.cr_sub = subs("cp", "c2");
        assert_eq!(
            item_move(&chart, &x, &e),
            Some((a("-30"), CurAmount::zero(Currency::USD)))
        );
        // An item's account also covers its sub-accounts.
        let mut e = GlEntry::new(
            acc::OTHER_CREDITORS.code(),
            acc::BANK_FOREIGN.code(),
            a("10"),
        )
        .dr_cur(usd("1"));
        e.dr_sub = subs("cp", "c1");
        assert_eq!(
            item_move(&chart, &item(acc::OTHER_SETTLEMENTS.code(), "cp"), &e),
            Some((a("10"), usd("1")))
        );
    }

    #[test]
    fn what_is_not_in_the_balance_of_the_item_does_not_move_it() {
        let chart = chart();
        let x = item(acc::OTHER_CREDITORS.code(), "cp");
        // another counterparty
        let mut e = GlEntry::new(
            acc::OTHER_CREDITORS.code(),
            acc::BANK_FOREIGN.code(),
            a("4150"),
        )
        .dr_cur(usd("100"));
        e.dr_sub = subs("other", "c1");
        assert_eq!(item_move(&chart, &x, &e), None);
        // Another currency, or none: not in the balance by the item currency.
        let mut e = GlEntry::new(
            acc::OTHER_CREDITORS.code(),
            acc::BANK_FOREIGN.code(),
            a("4500"),
        )
        .dr_cur(CurAmount::new(a("100"), Currency::EUR));
        e.dr_sub = subs("cp", "c1");
        assert_eq!(item_move(&chart, &x, &e), None);
        let mut e = GlEntry::new(acc::OTHER_CREDITORS.code(), acc::BANK_UAH.code(), a("15"));
        e.dr_sub = subs("cp", "c1");
        assert_eq!(item_move(&chart, &x, &e), None);
        // But the side is on the item: a candidate for a later settlement.
        assert!(on_item(&chart, &x, &e.dr, &e.dr_sub));
        assert!(!on_item(&chart, &x, &e.cr, &e.cr_sub));
    }
}
