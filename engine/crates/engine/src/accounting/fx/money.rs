//! The exchange difference of currency money written off: one rule for every document that credits
//! a bank account or a cash desk in a foreign currency (a payment, a refund, a bank fee, an own
//! transfer, a cash withdrawal, a cash expense order, a sale of currency).
//!
//! Law: НП(С)БО 21 «Вплив змін валютних курсів» (наказ Мінфіну № 193, ред. від 05.11.2024,
//! https://zakon.rada.gov.ua/laws/show/z0515-00), п. 4: money is a monetary item; п. 8: «Визначення
//! курсових різниць за монетарними статтями в іноземній валюті проводиться на дату балансу, а також
//! на дату здійснення господарської операції в її межах або за всією статтею (відповідно до
//! облікової політики)… При визначенні курсових різниць на дату здійснення господарської операції
//! застосовується валютний курс на початок дня»; абз. 2: the differences from the recalculation of
//! money are other operating income (expenses): 714 / 945 (Інструкція № 291).
//!
//! The program recalculates **within the operation** («в її межах»): the written-off part of the
//! balance, valued at its proportional share of the holder's hryvnia balance (the same average
//! valuation as for a settled part of a debt), is brought to the NBU rate of the operation date and
//! then leaves the account at that rate:
//!
//! * the hryvnias at the rate of the day are more than the book value: a gain, Дт 312 Кт 714;
//! * less: a loss, Дт 945 Кт 312.
//!
//! The rest of the balance keeps its valuation. The month-end revaluation (`fx_revaluation`)
//! revalues the balance it finds, so it recognizes only the change of the rate after the last
//! operation and never repeats a difference that a document has booked. A write-off of the whole
//! balance leaves the account at 0 in the currency and 0 in hryvnias.
//!
//! **A calculator, not the posting**: the difference of a write-off depends on every operation of
//! the holder before it, so a document entered or changed back-dated changes the differences of
//! later write-offs. The calculator [`MoneyDifference`] (source [`CODE`], «Курсова різниця»)
//! watches the register `cash` and, for every changed holder in a foreign currency, replays its
//! write-offs in moment order from the moment of the change, each against the balance of the holder
//! just before it, so the differences booked by later documents are rewritten by the final
//! chronology (a receipt of 03.12 entered after the payment of 08.12 changes its difference from
//! 600,00 to 517,95). The balance comes from the register `cash`, which equals the ledger of the
//! holder (`engine.cash_matches_ledger`, `engine.cash_currency_matches_ledger`); it is read once at
//! the moment of the change and carried on in memory with every movement of the holder and every
//! difference just computed, so the reads do not grow with the later write-offs. The rule
//! `fx_money.incremental_equals_full`, which the engine derives for every calculator, checks that
//! the incremental result equals a full recalculation. A document does not write the difference
//! itself: [`book_difference`] is private to the core, so no module books it in a posting.
//!
//! The entry carries the cash-flow item «Вплив зміни валютних курсів» (`fx_revaluation`, kind `FX`)
//! on the money account: it is not a cash flow, and the cash flow statement shows it in line 3410.
//! The register `cash` receives the same hryvnia difference (currency amount 0), so «register =
//! ledger» holds. Documents taken as entered («Введення залишків», «Ручна операція») get no
//! difference: the month-end revaluation brings their balance to the rate.

use std::collections::BTreeMap;

use kernel::{Amount, CurAmount, Currency, Exact, Id, Moment, MomentBound, Rounding, Valued};

use crate::accounting::cash::{CashRecord, Holder, HolderKind};
use crate::document::MovementSet;
use crate::error::{Error, Result};
use crate::gl::GlEntry;
use crate::platform::ledger::calc::{Calculator, DimKey, Writes};
use crate::platform::ledger::derived::DerivedTx;
use crate::posting::PostingReads;
use crate::registers::{DimFilter, MovementQuery, Recorder, StoredMovement};

/// The «Джерело» of entries from the exchange difference calculators ([`CODE`] and
/// [`super::debt::CODE`]) in the panels of a document ([`Calculator::label`]).
pub const SOURCE_LABEL: &str = "Курсова різниця";

/// The code of the calculator [`MoneyDifference`]: the source of the exchange differences of
/// currency money written off.
pub const CODE: &str = "fx_money";

/// Document types whose write-offs get no difference: the opening balances and «Ручна операція» are
/// what the accountant entered (Закон № 996-XIV ст. 9; the same list as `settlement_split`), and
/// the month-end revaluation brings their balance to the rate.
const AS_ENTERED: &[&str] = &["opening_balance", "manual_operation"];

/// The accounts of the calculator's entries: money (30, 31) and the operating and non-operating
/// exchange differences (714, 945, 744, 974; НП(С)БО 21 п. 8 абз. 2).
const ACCOUNTS: &[&str] = &[
    crate::acc::CASH.code(),
    crate::acc::BANK_ACCOUNTS.code(),
    crate::acc::OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::OPERATING_EXCHANGE_LOSSES.code(),
    crate::acc::NON_OPERATING_EXCHANGE_GAINS.code(),
    crate::acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
];

/// Cash-flow item of the exchange differences of money (line 3410 of the cash flow statement).
const FX_CASH_FLOW_ITEM: &str = "fx_revaluation";

/// The hryvnia difference of writing `out` off a currency balance `balance` (both are amounts in
/// the currency of the holder with their hryvnias): the hryvnias of the write-off minus the book
/// value of the written-off part. The book value of a part is its proportional share of the hryvnia
/// balance. A write-off of the whole balance takes all of its hryvnias, and the part above the
/// balance (an overdraft) is a new item at the rate of the day, without a difference. Zero when
/// there is nothing in the currency to write off. It is an error if the two are in different
/// currencies.
///
/// ```
/// use kernel::{Amount, CurAmount, Currency, Valued};
/// use engine::fx::money::written_off_difference;
/// let a = |s: &str| s.parse::<Amount>().unwrap();
/// let m = |cur: &str, uah: &str| {
///     Valued::new(CurAmount::parse_in(cur, Currency::USD).unwrap(), a(uah)).unwrap()
/// };
/// // 50 000 USD booked at 2 093 000,00 (41,86); 10 000 USD sold at 41,92 = 419 200,00
/// assert_eq!(written_off_difference(m("50000", "2093000"), m("10000", "419200")).unwrap(), a("600"));
/// // the rest 600 USD (25 080,00) paid at 41,75 = 25 050,00
/// assert_eq!(written_off_difference(m("600", "25080"), m("600", "25050")).unwrap(), a("-30"));
/// ```
pub fn written_off_difference(balance: Valued, out: Valued) -> Result<Amount> {
    let (bal_cur, out_cur) = (balance.cur(), out.cur());
    bal_cur.checked_cmp(out_cur)?;
    if !bal_cur.is_positive() || !out_cur.is_positive() {
        return Ok(Amount::ZERO);
    }
    // `a × b / c` in this order (the digits of the rule before the types)
    let share = |a: Amount, b: Amount, c: Amount| {
        (Exact::from(a) * Exact::from(b))
            .checked_div(Exact::from(c))
            // saturate: no turnover to compare: zero
            .unwrap_or(Exact::ZERO)
            .round(Rounding::Kopeck)
    };
    if out_cur.checked_cmp(bal_cur)?.is_ge() {
        // The part above the balance (an overdraft) leaves at the rate of the day.
        let excess_cur = out_cur.checked_sub(bal_cur)?;
        let excess_uah = share(out.uah(), excess_cur.amount(), out_cur.amount());
        return Ok(out.uah() - excess_uah - balance.uah());
    }
    let book = share(balance.uah(), out_cur.amount(), bal_cur.amount());
    Ok(out.uah() - book)
}

/// The currency of a holder; a catalog code that is not in ISO 4217 is an error.
fn holder_currency(holder: &Holder) -> Result<Currency> {
    Currency::parse(holder.currency.trim()).map_err(|e| Error::validation(e.to_string()))
}

/// What the entries of the differences read once per run of the calculator, not once per write-off:
/// the chart of accounts; the accounts and the catalog items of a gain and a loss
/// (`difference_targets` of a money account); and the cash-flow item «Вплив зміни валютних курсів».
#[derive(Default)]
pub(crate) struct Refs {
    chart: Option<crate::Chart>,
    /// The accounts and items of a gain and a loss by the money account.
    targets: BTreeMap<String, super::FxTargets>,
    /// Catalog items by (catalog, code); `None` if not in the catalog.
    items: BTreeMap<(&'static str, &'static str), Option<Id>>,
}

impl Refs {
    fn chart(&mut self, ctx: &dyn PostingReads) -> Result<&crate::Chart> {
        if self.chart.is_none() {
            self.chart = Some(ctx.chart()?);
        }
        self.chart
            .as_ref()
            .ok_or_else(|| Error::internal("план рахунків не прочитано"))
    }

    fn targets(
        &mut self,
        ctx: &dyn PostingReads,
        org: &Id,
        date: kernel::Date,
        account: &str,
    ) -> Result<super::FxTargets> {
        if let Some(t) = self.targets.get(account) {
            return Ok(*t);
        }
        let t = super::difference_targets(ctx, org, date, account, None)?;
        self.targets.insert(account.to_string(), t);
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

/// The difference of one write-off to book ([`book_difference`]).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Booking {
    /// The date of the operation (the rate of the day).
    pub date: kernel::Date,
    /// The line of the calculator's own rows on the recorder: the entry and the movements of
    /// the difference share it.
    pub line: i64,
    /// [`written_off_difference`] of the balance just before the write-off.
    pub diff: Amount,
}

/// Books the exchange difference `booking.diff` of `out` (a currency amount and its hryvnias at the
/// NBU rate of the operation date) written off a currency `holder`: adds to `set` the entry Дт
/// <money> Кт 714 / Дт 945 Кт <money> and the movement of `cash`, both on the line of the booking.
/// Does nothing for a hryvnia holder or a zero difference. Private to the core: the calculator
/// [`MoneyDifference`] is the only writer (a module that books it in a posting does not compile:
/// `engine-seal`, `money_difference_outside_calculator`).
pub(crate) fn book_difference(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    org: &Id,
    refs: &mut Refs,
    holder: &Holder,
    booking: Booking,
    out: Valued,
) -> Result<()> {
    let Booking { date, line, diff } = booking;
    if !holder.is_foreign() || !out.cur().is_positive() || diff.is_zero() {
        return Ok(());
    }
    let currency = holder_currency(holder)?;
    // НП(С)БО 21 п. 8 абз. 2: the differences of money are always operating (714 / 945), whatever
    // the policy list of non-operating items says (the one rule of the core).
    let super::FxTargets {
        gain: gain_acc,
        gain_item,
        loss: loss_acc,
        loss_item,
    } = refs.targets(ctx, org, date, &holder.gl)?;
    let cfi = refs.item(ctx, "cash_flow_item", FX_CASH_FLOW_ITEM)?;
    let item = if diff.is_positive() {
        refs.item(ctx, "income_item", gain_item)?
    } else {
        refs.item(ctx, "expense_item", loss_item)?
    };
    let chart = refs.chart(ctx)?.clone();
    let money_subs = [
        (holder.kind.catalog(), Some(holder.id)),
        ("cash_flow_item", cfi),
    ];
    let content = format!(
        "Курсова різниця валютних коштів на дату операції: {} {} (балансова {} → {} за курсом дня)",
        crate::accounting::format::amount(out.cur().amount()),
        holder.currency,
        crate::accounting::format::money(out.uah() - diff),
        crate::accounting::format::money(out.uah()),
    );
    let entry = if diff.is_positive() {
        let mut e = GlEntry::between(
            crate::typed::Account::stored(&holder.gl),
            crate::typed::Account::stored(gain_acc),
            diff,
        )
        .dr_by_kind(&chart, money_subs)
        .dr_cur(CurAmount::zero(currency));
        if let Some(item) = item {
            e = e.cr_by_kind(&chart, [("income_item", item)]);
        }
        e
    } else {
        let mut e = GlEntry::between(
            crate::typed::Account::stored(loss_acc),
            crate::typed::Account::stored(&holder.gl),
            -diff,
        )
        .cr_by_kind(&chart, money_subs)
        .cr_cur(CurAmount::zero(currency));
        if let Some(item) = item {
            e = e.dr_by_kind(&chart, [("expense_item", item)]);
        }
        e
    };
    set.entry(entry.content(content).line(line));
    // The exchange difference is in hryvnias only, with nothing in the currency (НП(С)БО 21 п. 8).
    let difference = Valued::new(CurAmount::zero(currency), diff.abs())
        .unwrap_or_else(|| Valued::zero(currency));
    // An exchange difference is no income of a single tax payer (ПКУ п. 292.5).
    set.regs.extend(
        holder
            .valued_movement(
                if diff.is_positive() { 1 } else { -1 },
                difference,
                crate::accounting::cash::MoneyNature::FxDifference,
            )?
            .into_iter()
            .map(|m| m.line(line)),
    );
    Ok(())
}

/// The calculator «Курсова різниця коштів» (`fx_money`): see the module documentation.
pub struct MoneyDifference;

/// What one recorder did to a holder since a change moment: its write-off (the primary movements of
/// `cash` that take currency away), all its movements of the holder except the calculator's own
/// (what the balance of the holder moves by) and the lines of the calculator's own movements on the
/// holder.
#[derive(Debug)]
struct Step {
    /// The currency written off with its hryvnias (`None` if nothing is written off).
    out: Option<Valued>,
    /// The movements of the holder except the calculator's own, signed: a receipt adds, a write-off
    /// subtracts.
    moved: Valued,
    own_lines: Vec<i64>,
}

impl MoneyDifference {
    /// Replays the write-offs of the holder of `key` from `from` (inclusive).
    ///
    /// The reads do not grow with the write-offs (a back-dated document before N later write-offs
    /// does not cause N reads of the ledger): the `cash` movements of the holder from `from` and
    /// its balance just before `from` are read once, and then the balance is carried on in memory,
    /// with every movement of a recorder (primary and from other sources) and the difference just
    /// computed in place of the stored one. A key with nothing to replay (a receipt after the last
    /// write-off, the month-end revaluation) reads only its movements. The chart and the catalog
    /// items of the entries are read once per run ([`Refs`]).
    fn rebuild_key(
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        key: &DimKey,
        from: Moment,
        refs: &mut Refs,
    ) -> Result<()> {
        let kind = match key.dim(0) {
            Some("BANK") => HolderKind::Bank,
            Some("CASH") => HolderKind::Cash,
            _ => return Ok(()),
        };
        // The dimension `currency` of the key is the currency of the holder: a hryvnia holder has
        // no difference, so there is nothing to read; a code that is not in ISO 4217 is not valued.
        let Some(code) = key.dim(2).filter(|c| super::is_foreign(c)) else {
            return Ok(());
        };
        let Ok(currency) = Currency::parse(code.trim()) else {
            return Ok(());
        };
        let Some(account) = key.dim(1) else {
            return Ok(());
        };
        // The dimension `account` of `cash` keeps the id of a holder. A holder stored as text
        // (written by an older version of the program) is not a catalog holder, so there is nothing
        // to value.
        let Ok(id) = Id::parse(account) else {
            return Ok(());
        };
        let f = CashRecord::F;
        // The key itself (`Holder::cash_filter` of the key's holder).
        let filter = DimFilter::new()
            .eq(f.kind.name(), kind.code())
            .eq(f.account.name(), id)
            .eq(f.currency.name(), code);
        // The movements of the key from `from` on.
        let movements = tx.movements(
            &MovementQuery::new(super::super::cash::REGISTER, *org)
                .filter(filter.clone())
                .after(MomentBound::Before(from)),
        )?;
        let own = tx.code().to_string();
        let signed = |m: &StoredMovement| -> Result<Option<Valued>> {
            let cur = m.row.amount(f.cur_amount.name())?;
            let uah = m.row.amount(f.amount.name())?;
            Ok(Valued::new(CurAmount::new(cur, currency), uah)
                .map(|v| if m.sign < 0 { v.negated() } else { v }))
        };
        // Every movement at the moment `from` itself, the calculator's own included: the balance
        // through `from` minus them is the balance just before it.
        let mut at_from = Valued::zero(currency);
        let mut steps: BTreeMap<(Moment, Id), (Recorder, Step)> = BTreeMap::new();
        for m in movements {
            let part = signed(&m)?;
            if m.moment == from
                && let Some(part) = part
            {
                at_from = at_from.checked_add(part)?;
            }
            let entry = steps.entry((m.moment, m.recorder_id)).or_insert_with(|| {
                (
                    m.recorder(),
                    Step {
                        out: None,
                        moved: Valued::zero(currency),
                        own_lines: Vec::new(),
                    },
                )
            });
            if m.source == own {
                entry.1.own_lines.push(m.line_no);
                continue;
            }
            let Some(part) = part else {
                continue;
            };
            entry.1.moved = entry.1.moved.checked_add(part)?;
            // A primary movement that takes currency away is a write-off.
            if m.source == "primary" && m.sign < 0 && part.cur().is_negative() {
                let out = part.negated();
                entry.1.out = Some(match entry.1.out {
                    Some(sum) => sum.checked_add(out)?,
                    None => out,
                });
            }
        }
        // With nothing written off and no difference stored, there is nothing to replay, so the
        // holder is not read.
        if steps
            .values()
            .all(|(_, s)| s.out.is_none() && s.own_lines.is_empty())
        {
            return Ok(());
        }
        // A holder of another organization, or one removed from the catalog, has nothing to value.
        let Some(holder) = crate::unless_refused(Holder::load(
            tx,
            kind,
            org,
            crate::accounting::cash::HolderRef::new(id),
        ))?
        else {
            return Ok(());
        };
        // saturate: a holder whose currency cannot be read is not of this currency, so there is no
        // difference
        if !holder.is_foreign() || holder_currency(&holder).ok() != Some(currency) {
            return Ok(());
        }
        // The balance of the holder just before `from`, read once, before the rows of the
        // calculator change. It is the register `cash` (equal to the ledger of the holder in
        // hryvnias and in the currency, `engine.cash_matches_ledger`,
        // `engine.cash_currency_matches_ledger`) through `from`, read with the statement that the
        // negative balance check runs for the write-off just posted (`WriteCtx::check_negative`),
        // minus the movements at `from` read above.
        let through = tx.balance_total(
            super::super::cash::REGISTER,
            org,
            MomentBound::Through(from),
            &filter,
        )?;
        let start = Valued::new(
            CurAmount::new(through.amount(f.cur_amount.name())?, currency),
            through.amount(f.amount.name())?,
        )
        .unwrap_or_else(|| Valued::zero(currency))
        .checked_sub(at_from)?;
        // The balance just before the step being replayed: `start` and what the steps before it
        // moved the holder by, with the differences just computed.
        let mut moved = Valued::zero(currency);
        for (recorder, step) in steps.into_values() {
            let moved_before = moved;
            moved = moved.checked_add(step.moved)?;
            // The rows of this holder only: a recorder may write off another holder too; the entry
            // and the movements of a difference share its line.
            for line in &step.own_lines {
                tx.delete_movements(&recorder.id, Some(*line))?;
                tx.delete_gl_entries(&recorder.id, Some(*line))?;
            }
            let Some(out) = step.out.filter(|o| o.cur().is_positive()) else {
                continue;
            };
            let kind = tx.recorder_type(&recorder.id)?;
            if kind.as_deref().is_some_and(|k| AS_ENTERED.contains(&k)) {
                continue;
            }
            let diff = written_off_difference(start.checked_add(moved_before)?, out)?;
            if diff.is_zero() {
                continue;
            }
            // The line of the stored difference, or a new line of the calculator's own on the
            // recorder (after the lines of the other holders it writes off).
            let line = match step.own_lines.first() {
                Some(line) => *line,
                None => {
                    tx.recorder_movements(&recorder.id)?
                        .iter()
                        .filter(|m| m.source == own)
                        .map(|m| m.line_no)
                        .fold(0, i64::max)
                        + 1
                }
            };
            let mut set = MovementSet::new();
            book_difference(
                tx,
                &mut set,
                org,
                refs,
                &holder,
                Booking {
                    date: recorder.moment.date,
                    line,
                    diff,
                },
                out,
            )?;
            let chart = refs.chart(tx)?;
            for e in &set.gl {
                tx.insert_gl_entry(&recorder, e, chart)?;
            }
            for m in set.regs {
                tx.insert_movement(&recorder, &m)?;
            }
            // The difference moves the balance of the holder: hryvnias only.
            let signed = Valued::new(CurAmount::zero(currency), diff)
                .unwrap_or_else(|| Valued::zero(currency));
            moved = moved.checked_add(signed)?;
        }
        Ok(())
    }
}

impl Calculator for MoneyDifference {
    fn code(&self) -> &str {
        CODE
    }

    /// What it reads besides the books (`Calculator::reads`): the classes that its runs read; every
    /// run is checked against them.
    fn reads(&self) -> crate::calc::Reads {
        crate::calc::Reads {
            info: &["accounting_policy"],
            cards: &[],
            posted_cards: &[
                "bank_account",
                "cash_desk",
                "cash_flow_item",
                "currency",
                "expense_item",
                "income_item",
            ],
            tables: &[],
            document_tables: &[],
        }
    }

    fn label(&self) -> Option<&str> {
        Some(SOURCE_LABEL)
    }

    fn watches(&self) -> &[&str] {
        &[super::super::cash::REGISTER]
    }

    /// The difference on the money account against 714 / 945 (744 / 974), its hryvnia-only movement
    /// of `cash` and the record of its nature in `money_nature` (an exchange difference, not income
    /// of a single tax payer).
    fn writes(&self) -> Writes {
        Writes {
            registers: &[
                super::super::cash::REGISTER,
                super::super::cash::nature::REGISTER,
            ],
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
        let mut refs = Refs::default();
        for key in keys {
            Self::rebuild_key(tx, org, key, from, &mut refs)?;
        }
        Ok(())
    }

    /// Keys (holders) are independent: each is replayed from its own moment.
    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        let mut refs = Refs::default();
        for (key, from) in keys {
            Self::rebuild_key(tx, org, key, *from, &mut refs)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn m(cur: &str, uah: &str) -> Valued {
        Valued::new(CurAmount::new(a(cur), Currency::USD), a(uah)).unwrap()
    }

    fn d(balance: Valued, out: Valued) -> Amount {
        written_off_difference(balance, out).unwrap()
    }

    #[test]
    fn a_part_is_valued_at_its_share_of_the_balance() {
        // it-diia-fresh-07б: 50 000 USD at 2 093 000,00; 10 000 USD sold at 41,92
        assert_eq!(d(m("50000", "2093000"), m("10000", "419200")), a("600"));
        // The rate fell: 5 000 of 39 950 USD (1 672 307,00) at 41,70 = 208 500,00 → −800,00.
        assert_eq!(d(m("39950", "1672307"), m("5000", "208500")), a("-800"));
    }

    #[test]
    fn the_whole_balance_leaves_no_hryvnias() {
        assert_eq!(d(m("600", "25080"), m("600", "25050")), a("-30"));
        // An overdraft of 100 + 50 USD at 41,00 (6 150,00): the 100 USD of the balance get the
        // difference, and the 50 above it get none.
        assert_eq!(d(m("100", "4000"), m("150", "6150")), a("100"));
    }

    #[test]
    fn nothing_in_the_currency_nothing_to_value() {
        assert_eq!(d(m("0", "15"), m("10", "410")), Amount::ZERO);
        assert_eq!(d(m("-5", "-200"), m("10", "410")), Amount::ZERO);
        assert_eq!(
            d(m("100", "4100"), Valued::zero(Currency::USD)),
            Amount::ZERO
        );
    }

    #[test]
    fn two_currencies_are_no_write_off() {
        let eur = Valued::new(CurAmount::new(a("10"), Currency::EUR), a("450")).unwrap();
        assert!(written_off_difference(m("100", "4100"), eur).is_err());
    }
}
