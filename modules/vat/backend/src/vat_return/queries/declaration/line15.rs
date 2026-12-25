//! Line 15 of the VAT return: the decrease of the tax credit of the buyer in the period of the
//! return of goods to the supplier, of the decrease of the price by the supplier or of the refund
//! of a prepayment by the supplier, while the supplier's decreasing adjustment is not registered
//! in ЄРПН.
//!
//! **Basis.** ПКУ пп. «б» пп. 192.1.1: «отримувач відповідно зменшує суму податкового кредиту за
//! результатами такого податкового періоду», that is, of the period «протягом якого був проведений
//! такий перерахунок»; the prohibition «лише після реєстрації» binds the supplier only. Порядок
//! № 21 розд. V п. 4 пп. 4: «у рядку 15 відображається коригування податкового кредиту згідно з
//! підпунктом 192.1.1 … у випадку повернення товару / послуги або суми попередньої оплати за
//! відсутності реєстрації розрахунку коригування в Єдиному реєстрі податкових накладних», with
//! table 2.2 of Д1 (графа 3.4 — the other document: the accountant's statement; ЗІР 101.13
//! № 43615 — about an adjustment on a decrease of the compensation whose registration is
//! suspended). Порядок № 21 names the returns and the refunds only; a decrease of the price goes
//! the same way by the expert's answer (the month by пп. «б» пп. 192.1.1 — «наступний за
//! постачанням перегляд цін», п. 192.1 абз. 1).
//!
//! **Line 14 or line 15 — the day of the filing.** «За відсутності реєстрації розрахунку
//! коригування» is judged on the day the return is filed (Порядок № 21 розд. V п. 4 пп. 3, 4): an
//! adjustment of the supplier drawn up in the month of the decrease and registered after its end,
//! but by the filing of its return, is line 14 of that month with the adjustment in графа 3.3 of
//! table 2.2 of Д1 ([`ReturnCredit::registered`]); the return of the month of the registration
//! does not show it again. The day of the filing — [`filed_through`].
//!
//! **After the registration**: the adjustment registered later is not shown again, neither in line
//! 14 nor in Д1: line 15 already reduced the credit once, and the return for the period of the
//! goods return needs no clarification.
//!
//! **How it is computed**, per contract of purchases with a supplier that is a VAT payer: the
//! registered tax credit above the first event at the end of a month (a return or a refund that the
//! supplier has not adjusted yet; the same excess as in `vat.credit_adjustment_expected`) is the
//! credit that must be reduced. Of it, what an earlier line 15 has not reduced yet goes to line 15
//! of the month, at most the returns and refunds of the month; a decreasing adjustment registered
//! later first takes up the amount line 15 reduced — that part is left out of line 14 of the month
//! of its registration. The walk closes the month by its last day: the books reduce the credit on
//! it by the accountant's statement whatever is registered later (the calculator `vat.line15`), so
//! the ledger of a month does not depend on the day of the filing; the return then shows the
//! decrease in line 14 or 15 (above).
//!
//! **A refund of a prepayment past the term**: the part of a refund that falls on the supplier's
//! tax invoice on the advance whose adjustment can no longer be registered on the day of the refund
//! (п. 192.1 абз. 2 ПКУ) leaves line 15 under the policy option `vat.refundPastAdjustmentTerm` =
//! `SELF_INVOICE` (the default). It goes to the liabilities by the mechanism of п. 198.5 ПКУ
//! ([`SelfInvoiced`]): the buyer's consolidated «на себе» tax invoice of type 13 on the last day of
//! the month (the generator), line 4.1 of the return, and the entry Дт 644 Кт 641 of the
//! `vat.line15` calculator on the refund. The monthly walk is the same: it takes up what the part
//! reduces, so the part never waits for an adjustment.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use engine::prelude::*;
use engine::typed::AnyDocRef;

use crate::domain::sign::Sign;
use crate::invoices::documents::incoming_tax_invoice::Unadjusted;
use crate::invoices::queries::first_event::{self, ContractKey, Direction, EventKind};
use crate::registers::vat_invoices::REGISTER;

mod corrected;
mod terms;

pub use corrected::{CorrectedPart, corrected_invoices};
pub use terms::{InvoiceTerm, invoice_terms, late_invoice_notes, outstanding_terms};

/// A contract's line 15 in a period, and the registered adjustments it leaves out of line 14.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ReturnCredit {
    pub key: ContractKey,
    /// The decrease of the period's tax credit by line 15 (positive; the line shows it with «−»),
    /// base and VAT.
    pub base: Amount,
    pub vat: Amount,
    /// The day of the last return or refund the decrease covers (table 2.2 of Д1, графа 3.4).
    pub date: Option<Date>,
    /// The returns and refunds of the period that the decrease covers; they determine which tax
    /// invoices it corrects ([`corrected_invoices`]).
    pub moves: Vec<Move>,
    /// The part of the decrease the supplier's adjustments drawn up in the period and registered
    /// after it, but by the filing of its return, make: `(adjustment, base, vat)` positive — line
    /// 14 of the period, not line 15 ([`Self::line15`]). Only [`return_credit`] fills it.
    pub registered: Vec<(Id, Amount, Amount)>,
    /// What line 15 of earlier periods reduced and no registered adjustment has taken up yet
    /// (gross, by the period of that line 15, oldest first): the tax invoices it corrects have that
    /// much less left for this period.
    pub pending: Vec<(Period, Amount)>,
    /// The decreasing adjustments registered in the period whose decrease line 15 of an earlier
    /// period already made: `(adjustment, base, vat)` positive, left out of line 14.
    pub excluded: Vec<(Id, Amount, Amount)>,
    /// Of [`Self::excluded`], the ones line 14 of the return of the earlier period shows
    /// ([`Self::registered`] of that period).
    pub in_line14: Vec<Id>,
    /// The period of the line 15 that reduced the credit the excluded adjustments repeat.
    pub reduced_in: Option<Period>,
    /// The parts of the period's refunds whose credit is compensated by liabilities under the
    /// mechanism of п. 198.5 ПКУ instead of line 15 (`SELF_INVOICE`); the line's `base` and `vat`
    /// exclude them.
    pub self_invoice: Vec<SelfInvoiced>,
    /// The credit decreases from receipts that took an advance at a rate other than that of their
    /// goods, while the supplier's code 104 adjustment is not registered by the end of the month
    /// ([`super::nomenclature`]): line 15, column Б only, not included in [`Self::base`] and
    /// [`Self::vat`].
    pub nomenclature: Vec<super::nomenclature::NomenclatureDecrease>,
}

impl ReturnCredit {
    /// Line 15 of the return, `(base, VAT)` positive: the decrease of the period less the part
    /// line 14 shows ([`Self::registered`]).
    pub fn line15(&self) -> (Amount, Amount) {
        self.registered
            .iter()
            .fold((self.base, self.vat), |(base, vat), (_, b, v)| {
                (
                    (base - *b).max_of(Amount::ZERO),
                    (vat - *v).max_of(Amount::ZERO),
                )
            })
    }

    /// The number of the line of the earlier return that shows the decrease the adjustment `id`
    /// of [`Self::excluded`] repeats.
    pub fn line_of(&self, id: &Id) -> &'static str {
        if self.in_line14.contains(id) {
            "14"
        } else {
            "15"
        }
    }

    /// The VAT of [`Self::nomenclature`].
    pub fn nomenclature_vat(&self) -> Amount {
        self.nomenclature.iter().map(|d| d.vat).sum()
    }

    /// Merges month `m` of the walk over nomenclature changes into the line.
    fn merge(&mut self, m: super::nomenclature::NomenclatureMonth) {
        self.nomenclature.extend(m.decreases);
        self.excluded.extend(m.excluded);
        if self.reduced_in.is_none() {
            self.reduced_in = m.reduced_in;
        }
    }

    /// The decrease of the month with the parts of [`Self::self_invoice`]: what the walk reduced.
    fn full_gross(&self) -> Amount {
        self.base
            + self.vat
            + self
                .self_invoice
                .iter()
                .map(|p| p.base + p.vat)
                .sum::<Amount>()
    }

    /// The VAT of the parts of [`Self::self_invoice`].
    pub fn self_vat(&self) -> Amount {
        self.self_invoice.iter().map(|p| p.vat).sum()
    }
}

/// A part of a prepayment refund whose credit is compensated by liabilities under the mechanism of
/// п. 198.5 ПКУ: the refund falls on the supplier's tax invoice on the advance whose adjustment can
/// no longer be registered on the day of the refund (п. 192.1 абз. 2 ПКУ; ЗІР 101.15 № 41571:
/// «покупець зобов’язаний визначити податкові зобов’язання на суму податку, яка була включена до
/// податкового кредиту на підставі такої податкової накладної, з використанням механізму,
/// визначеного п. 198.5 ст. 198 ПКУ, та скласти і зареєструвати в ЄРПН відповідну податкову
/// накладну»).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelfInvoiced {
    /// The registration of the supplier's tax invoice on the advance.
    pub registration: Id,
    /// The refund (the document the part of the move stands for).
    pub recorder: Id,
    /// The day of the refund.
    pub on: Date,
    /// Positive: the base and the VAT of the liabilities.
    pub base: Amount,
    pub vat: Amount,
    /// Not a refund but a write-off of the payable of the purchase of the invoice
    /// ([`super::write_off`]).
    pub written_off: bool,
}

/// A return or a refund of a month that lowered the first event of the contract.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Move {
    pub recorder: Id,
    /// The day of the return or the refund.
    pub date: Date,
    /// The drop in the first event, with VAT, and its VAT; both positive.
    pub gross: Amount,
    pub vat: Amount,
    /// The returns of goods and the decreases of the price the fall stands for, `(document,
    /// gross)`: the document itself, or — for a refund of money — the returns and the decreases of
    /// the price of paid goods it pays back (their own step did not lower the first event: the
    /// payment still covered it). The rest of a refund is a refund of a prepayment. The money paid
    /// back for returned goods is the same recalculation of п. 192.1 ПКУ as the return, not a
    /// second ground: it corrects the tax invoices of the returned goods.
    pub returns: Vec<(Id, Amount)>,
}

/// The returns of goods and the decreases of the price of a step, gross positive. A decrease held
/// until the settlement at the new price (`DecreaseDate::UntilSettled`) counts in the step that
/// releases it, not in the one of its own date.
fn returned_goods(step: &first_event::Step) -> Amount {
    step.group
        .events
        .iter()
        .filter(|e| {
            e.kind == EventKind::Return
                && (step.released || e.decrease_date != first_event::DecreaseDate::UntilSettled)
        })
        .map(|e| e.gross.abs())
        .sum()
}

/// The money refunds of a step, as a positive amount.
fn refunded(step: &first_event::Step) -> Amount {
    step.group
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Payment && e.gross.is_negative())
        .map(|e| e.gross.abs())
        .sum()
}

/// The [`Move`]s of the steps `of` of a contract. The returns of paid goods that a refund pays back
/// are taken from all the steps before it, the latest return first (unverified: no norm ties a
/// refund to a return; a refund entered «на підставі» a return belongs to that return anyway).
fn moves_of(steps: &[first_event::Step], of: &[&first_event::Step]) -> Vec<Move> {
    // Returns whose own step did not lower the first event by the full value of their goods:
    // (return, the part not yet paid back).
    let mut unpaid: Vec<(Id, Amount)> = Vec::new();
    let mut out = Vec::new();
    for s in steps {
        let goods = returned_goods(s);
        let fall = (-s.delta()).max_of(Amount::ZERO);
        let mut returns = Vec::new();
        if goods.is_positive() {
            if fall.is_positive() {
                returns.push((s.group.recorder, fall.min_of(goods)));
            }
            let rest = goods - fall.min_of(goods);
            if rest.is_positive() {
                unpaid.push((s.group.recorder, rest));
            }
        } else {
            let mut money = refunded(s);
            let mut fall_left = fall;
            while money.is_positive() && !unpaid.is_empty() {
                let last = unpaid.len() - 1;
                let take = money.min_of(unpaid[last].1);
                let of_fall = take.min_of(fall_left);
                if of_fall.is_positive() {
                    returns.push((unpaid[last].0, of_fall));
                    fall_left -= of_fall;
                }
                unpaid[last].1 -= take;
                money -= take;
                if unpaid[last].1.is_zero() {
                    unpaid.pop();
                }
            }
        }
        if of.iter().any(|m| std::ptr::eq(*m, s)) {
            out.push(Move {
                recorder: s.group.recorder,
                date: s.group.moment.date,
                gross: fall,
                vat: s.delta_vat().abs(),
                returns,
            });
        }
    }
    out
}

/// A registered movement of the tax credit of a contract (`vat.invoices`, `IN`).
struct Registered {
    date: Date,
    recorder: Id,
    /// Signed gross (base + VAT), base and VAT.
    gross: Amount,
    base: Amount,
    vat: Amount,
    decrease: bool,
    /// The month the supplier drew the decreasing adjustment up in, if it was registered in time
    /// for the return of that month ([`in_time`]): it takes up the decrease of its own month before
    /// the older ones.
    own_month: Option<Period>,
}

/// The contracts that line 15 concerns through `through`, read in one pass over the tax credit
/// events: `decreases` holds those with a decrease of the first event (a return to the supplier or
/// a refund of a prepayment); `advances`, those with a receipt that may change the nomenclature of
/// the tax invoice on an advance ([`super::nomenclature`]), with the months of those receipts.
pub(crate) struct Line15Contracts {
    pub decreases: BTreeSet<ContractKey>,
    pub advances: BTreeMap<ContractKey, BTreeSet<Period>>,
}

/// The rate of a `vat_events` event, as lots of advances carry it and receipts take it
/// (`engine::vat::advance_lots::AdvanceRate::of_event`). A taxed rate is given by its basis points
/// (its code in `attrs.vatRate` is written only by some documents and names the same rate); a rate
/// without VAT by the code in `attrs.vatRate`. `None` means no rate is known: an advance from the
/// opening balances without one, whose lot changes no nomenclature.
pub(crate) type EventRate = (i64, Option<String>);

/// [`EventRate`] of a movement of `vat_events`.
pub(crate) fn event_rate(m: &StoredMovement) -> Result<EventRate> {
    use engine::accounting::registers::vat_events::VatEventRecord;
    use engine::typed::RegisterRecord;
    let bp = VatEventRecord::from_movement(m)?.rate_bp;
    if bp != 0 {
        return Ok((bp, None));
    }
    let code = m
        .attrs_as::<engine::vat::attrs::VatEventAttrs>()?
        .vat_rate
        .map(|r| r.code().to_string());
    Ok((0, code))
}

/// Returns the [`Line15Contracts`] of the organization through `through`. A receipt takes the lots
/// of the advances paid before it (a netting creates no lot with a rate), so it can change the
/// nomenclature only if an earlier payment of the contract had a different rate from the receipt;
/// its month is then one of [`Line15Contracts::advances`]. A contract paid and supplied at one rate
/// changes nothing, so it needs no walk.
pub(crate) fn line15_contracts(
    ctx: &dyn PostingReads,
    org: &Id,
    through: MomentBound,
) -> Result<Line15Contracts> {
    use engine::accounting::registers::vat_events::{VatEventKind, VatEventRecord};
    use engine::typed::RegisterRecord;
    let mut decreases = BTreeSet::new();
    // The rates of each contract's payments so far.
    let mut paid: BTreeMap<ContractKey, BTreeSet<EventRate>> = BTreeMap::new();
    let mut advances: BTreeMap<ContractKey, BTreeSet<Period>> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(first_event::EVENTS, *org)
            .filter(DimFilter::new().eq("direction", Direction::In.code()))
            .through(through),
    )? {
        let rec = VatEventRecord::from_movement(&m)?;
        let key = ContractKey {
            counterparty: rec.counterparty.map(|c| c.id()),
            contract: rec.contract.map(|c| c.id()),
        };
        let payment = rec.event == VatEventKind::Payment;
        if rec.event == VatEventKind::Return || (payment && m.sign < 0) {
            decreases.insert(key);
        }
        // An increase of the price is a receipt of the increase (`first_event::EventKind::of`).
        let receipt = matches!(
            rec.event,
            VatEventKind::Shipment | VatEventKind::PriceIncrease
        );
        if m.sign < 0 || !(payment || receipt) {
            continue;
        }
        let rate = event_rate(&m)?;
        if payment {
            // An advance without a known rate creates a lot that changes nothing.
            if rate != (0, None) {
                paid.entry(key).or_default().insert(rate);
            }
        } else if paid.get(&key).is_some_and(|p| p.iter().any(|r| *r != rate)) {
            advances
                .entry(key)
                .or_default()
                .insert(Period::of(m.moment.date));
        }
    }
    Ok(Line15Contracts {
        decreases,
        advances,
    })
}

/// The contracts with an incoming adjustment registered in `period` (the month's movements of
/// `vat.invoices`). For a contract in [`Line15Contracts::advances`] with no receipt in the month,
/// such an adjustment, repeating a decrease of an earlier month, is the only thing line 15 of the
/// month can show ([`super::nomenclature::months`]).
fn adjusted_in(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<BTreeSet<ContractKey>> {
    use crate::registers::vat_invoices::{InvoiceDirection, InvoiceKind};
    ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(
                DimFilter::new()
                    .eq("direction", InvoiceDirection::In.code())
                    .eq("kind", InvoiceKind::Adjustment.code()),
            )
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )?
    .iter()
    .map(|m| ContractKey::stored(m.row.dim("counterparty"), m.row.dim("contract")))
    .collect()
}

/// Whether the supplier of a contract is a VAT payer resident on `date`: its tax invoices give
/// the credit line 15 reduces (a nonresident's services are lines 13.x).
fn supplier_vat_payer(
    ctx: &dyn engine::BoundedReads,
    key: ContractKey,
    date: Date,
) -> Result<bool> {
    let Some(cp) = key.counterparty else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(&cp)? {
        Some(c) => {
            !engine::core_catalogs::CounterpartyKind::nonresident(&c)?
                && engine::vat::counterparty_vat_payer_on(&c.data, date)?
        }
        None => false,
    })
}

/// Line 15 of `period` by contract (see the module documentation).
pub fn return_credit(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<ReturnCredit>> {
    credit_by(ctx, org, period, TakeUp::OwnMonthFirst)
}

/// [`return_credit`] by the order `take_up`. [`TakeUp::Oldest`] leaves out what depends on the day
/// the return was filed: the adjustments of line 14 ([`ReturnCredit::registered`],
/// [`ReturnCredit::in_line14`]).
fn credit_by(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    take_up: TakeUp,
) -> Result<Vec<ReturnCredit>> {
    let end = MomentBound::end_of_day(period.last_day());
    let Line15Contracts {
        decreases: with_decreases,
        advances,
    } = line15_contracts(ctx, org, end)?;
    let mut keys = with_decreases.clone();
    // A change of the nomenclature goes to the line of the month of its receipt, an adjustment that
    // repeats it to the line of the month of its registration, so a contract of advances with
    // neither in the month is not walked.
    if !advances.is_empty() {
        let adjusted = adjusted_in(ctx, org, period)?;
        keys.extend(
            advances
                .into_iter()
                .filter(|(key, months)| months.contains(&period) || adjusted.contains(key))
                .map(|(key, _)| key),
        );
    }
    let former = former_rule_through(ctx, org)?;
    let mut out = Vec::new();
    for key in keys {
        if !supplier_vat_payer(ctx, key, period.last_day())? {
            continue;
        }
        let Some(events) = first_event::load(ctx, org, Direction::In, end, Some(key))?.remove(&key)
        else {
            continue;
        };
        if events.iter().all(|e| e.vat.is_zero()) {
            continue;
        }
        let steps = first_event::walk(events);
        let mut credit = None;
        if with_decreases.contains(&key) {
            let registered = registered_of(ctx, org, key, end, take_up, former)?;
            if let Some(mut r) = contract_credit(key, &steps, &registered, period, former).credit {
                split_self_invoice(ctx, org, &mut r, period.last_day(), take_up)?;
                let by_filing = take_up == TakeUp::OwnMonthFirst;
                if by_filing && (r.base + r.vat).is_positive() {
                    r.registered = registered_in_time(ctx, org, key, period)?;
                }
                if let Some(reduced_in) = r.reduced_in.filter(|_| by_filing) {
                    let by_former_rule = former.is_some_and(|last| reduced_in.last_day() <= last);
                    for (id, _, _) in &r.excluded {
                        if !by_former_rule && in_time(ctx, org, AnyDocRef(*id), reduced_in)? {
                            r.in_line14.push(*id);
                        }
                    }
                }
                credit = Some(r);
            }
        }
        // Adds the nomenclature changes of the contract's advances.
        if let Some((_, m)) = super::nomenclature::months(ctx, org, key, &steps, period)?
            .into_iter()
            .find(|(p, _)| *p == period)
        {
            credit
                .get_or_insert_with(|| ReturnCredit {
                    key,
                    ..Default::default()
                })
                .merge(m);
        }
        if let Some(r) = credit {
            out.push(r);
        }
    }
    Ok(out)
}

/// Removes from a month's line 15 `r` the parts of refunds that liabilities under the mechanism of
/// п. 198.5 ПКУ compensate ([`ReturnCredit::self_invoice`]): under the option `SELF_INVOICE`, the
/// shares of prepayment refunds that fall on a tax invoice on the advance past the term
/// ([`shares`]). Their VAT comes from the same allocation of the line's VAT over the shares as in
/// table 2.2 of Д1.
fn split_self_invoice(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    r: &mut ReturnCredit,
    through: Date,
    take_up: TakeUp,
) -> Result<()> {
    if !r.self_invoice.is_empty() || !(r.base + r.vat).is_positive() {
        return Ok(());
    }
    let all = shares_by(ctx, org, r, through, take_up)?;
    if !all.iter().any(|s| s.self_invoice) {
        return Ok(());
    }
    let by: Vec<Amount> = all.iter().map(|s| s.gross).collect();
    let vats = crate::domain::sign::allocate(r.vat, &by)?;
    let mut parts: Vec<SelfInvoiced> = Vec::new();
    for (s, vat) in all.iter().zip(vats) {
        let (true, Some(registration)) = (s.self_invoice, s.invoice) else {
            continue;
        };
        match parts
            .iter_mut()
            .find(|p| p.registration == registration && p.recorder == s.recorder)
        {
            Some(p) => {
                p.base += s.gross - vat;
                p.vat += vat;
            }
            None => parts.push(SelfInvoiced {
                registration,
                recorder: s.recorder,
                on: s.on,
                base: s.gross - vat,
                vat,
                written_off: false,
            }),
        }
    }
    for p in &parts {
        r.base -= p.base;
        r.vat -= p.vat;
    }
    r.self_invoice = parts;
    Ok(())
}

/// The parts of the refunds and of the payables written off of `period` compensated by the
/// liabilities by the mechanism of п. 198.5 ПКУ, by contract ([`SelfInvoiced`]): what the
/// consolidated tax invoice of the buyer «на себе» of the month holds.
pub fn self_invoice_parts(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<(ContractKey, SelfInvoiced)>> {
    Ok(return_credit(ctx, org, period)?
        .into_iter()
        .flat_map(|r| {
            let key = r.key;
            r.self_invoice.into_iter().map(move |p| (key, p))
        })
        .chain(super::write_off::parts_under(
            ctx,
            org,
            period,
            crate::model::policy::PayableWriteOff::SelfInvoice,
        )?)
        .collect())
}

/// The amounts that line 15 of a contract has reduced through `period` (its own line included) and
/// that no registered adjustment has taken up yet, gross, by the period of the line 15, oldest
/// first. These decreases still await the supplier's adjustment (`vat.credit_adjustment_expected`).
pub fn outstanding(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    period: Period,
) -> Result<Vec<(Period, Amount)>> {
    let end = MomentBound::end_of_day(period.last_day());
    if !supplier_vat_payer(ctx, key, period.last_day())? {
        return Ok(Vec::new());
    }
    let Some(events) = first_event::load(ctx, org, Direction::In, end, Some(key))?.remove(&key)
    else {
        return Ok(Vec::new());
    };
    let steps = first_event::walk(events);
    let former = former_rule_through(ctx, org)?;
    let registered = registered_of(ctx, org, key, end, TakeUp::OwnMonthFirst, former)?;
    Ok(contract_credit(key, &steps, &registered, period, former).outstanding)
}

/// The last day a registration of the supplier's adjustment counts on for the return of the month
/// `period`: the day the return was filed, not later than its deadline (п. 203.1 ПКУ — 20 days
/// after the month, пп. 49.18.2 — 40 after the quarter of a ФОП, moved from a day off by п. 49.20).
/// While the return may still be drawn up again — an exported file is not a filed one — it is the
/// deadline itself ([`regforms::filing::drawn_up_as_filed`]); a return filed late keeps line 15 of
/// its deadline (unverified). It depends on the business date, so a calculator does not read it.
pub fn filed_through(ctx: &dyn engine::BoundedReads, org: &Id, period: Period) -> Result<Date> {
    use crate::vat_return::queries::filed::DECLARATION_FORMS;
    use engine::tax_profile::ReturnOfMonth;
    let (ReturnOfMonth::Return(span) | ReturnOfMonth::InsideOf(span)) =
        engine::tax_profile::vat_return_of_month(ctx, org, period)?;
    let deadline = span.filing_deadline(&engine::calendar::NormCalendar::load(ctx)?)?;
    if !regforms::in_app(ctx.app()) {
        return Ok(deadline);
    }
    let filed = regforms::filing::drawn_up_as_filed(
        ctx,
        org,
        DECLARATION_FORMS,
        span.key_month(),
        (deadline, ctx.app().today()),
    )?;
    // saturate: no return of the period filed yet — the day is its deadline
    Ok(filed.map_or(deadline, |day| day.min(deadline)))
}

/// Whether the supplier's adjustment `id` was drawn up by the end of `period` and registered by
/// the filing of its return ([`filed_through`]): its decrease is line 14 of that return.
fn in_time(
    ctx: &dyn PostingReads,
    org: &Id,
    adjustment: AnyDocRef,
    period: Period,
) -> Result<bool> {
    use crate::invoices::documents::incoming_tax_adjustment::registered_on;
    use crate::invoices::documents::incoming_tax_invoice::drawn_on;
    let Some(doc) = ctx.document_opt(&adjustment.id())? else {
        return Ok(false);
    };
    Ok(drawn_on(&doc)? <= period.last_day()
        && registered_on(&doc)? <= filed_through(ctx, org, period)?)
}

/// The part of the decrease of `period` of a contract its adjustments registered in time make
/// ([`ReturnCredit::registered`]): the walk goes on through their registrations, as they take up
/// the decreases of the earlier months.
fn registered_in_time(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    period: Period,
) -> Result<Vec<(Id, Amount, Amount)>> {
    let former = former_rule_through(ctx, org)?;
    if former.is_some_and(|last| period.last_day() <= last) {
        return Ok(Vec::new());
    }
    let end = MomentBound::end_of_day(kernel::dates::OPEN_END);
    let registered = registered_of(ctx, org, key, end, TakeUp::OwnMonthFirst, former)?;
    let mut until = period;
    let mut candidates: Vec<Id> = Vec::new();
    for r in registered
        .iter()
        .filter(|r| r.decrease && r.date > period.last_day())
    {
        if !candidates.contains(&r.recorder) && in_time(ctx, org, AnyDocRef(r.recorder), period)? {
            candidates.push(r.recorder);
            until = until.max(Period::of(r.date));
        }
    }
    let mut out: Vec<(Id, Amount, Amount)> = Vec::new();
    if candidates.is_empty() {
        return Ok(out);
    }
    let Some(events) = first_event::load(ctx, org, Direction::In, end, Some(key))?.remove(&key)
    else {
        return Ok(out);
    };
    let steps = first_event::walk(events);
    for (_, walk) in contract_months(key, &steps, &registered, until, former) {
        for t in walk.taken {
            if t.period == period && candidates.contains(&t.adjustment) {
                out.push((t.adjustment, t.base, t.vat));
            }
        }
    }
    Ok(out)
}

/// [`Registered::own_month`] of the supplier's adjustment `id`; not in the months of the former
/// rule, whose returns are filed.
fn own_month(
    ctx: &dyn PostingReads,
    org: &Id,
    id: AnyDocRef,
    former: Option<Date>,
) -> Result<Option<Period>> {
    use crate::invoices::documents::incoming_tax_invoice::drawn_on;
    let Some(doc) = ctx.document_opt(&id.id())? else {
        return Ok(None);
    };
    let month = Period::of(drawn_on(&doc)?);
    if former.is_some_and(|last| month.last_day() <= last) {
        return Ok(None);
    }
    Ok(in_time(ctx, org, id, month)?.then_some(month))
}

/// Which decrease a registered adjustment of the supplier takes up first.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TakeUp {
    /// The oldest one: the calculator, which does not read the day the return was filed.
    Oldest,
    /// The one of its own month ([`Registered::own_month`]).
    OwnMonthFirst,
}

/// The registered movements of the tax credit of a contract through `through`; `former` — the last
/// day of the former rule ([`former_rule_through`]).
fn registered_of(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    through: MomentBound,
    take_up: TakeUp,
    former: Option<Date>,
) -> Result<Vec<Registered>> {
    let mut own_months: Vec<(Id, Option<Period>)> = Vec::new();
    let mut out = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(
                DimFilter::new()
                    .eq("direction", "IN")
                    .eq_opt("counterparty", key.counterparty)
                    .eq_opt("contract", key.contract),
            )
            .through(through),
    )? {
        // Skips the tax invoices of type 14: they are the recipient's own (lines 13.x).
        if m.row.dim("basis") == Some("REVERSE_CHARGE") {
            continue;
        }
        let sign = Sign::of(m.sign >= 0);
        let decrease = m.sign < 0 && m.row.dim("kind") == Some("ADJUSTMENT");
        let own_month = if decrease && take_up == TakeUp::OwnMonthFirst {
            let known = own_months.iter().find(|(id, _)| *id == m.recorder_id);
            match known {
                Some((_, p)) => *p,
                None => {
                    let p = own_month(ctx, org, AnyDocRef(m.recorder_id), former)?;
                    own_months.push((m.recorder_id, p));
                    p
                }
            }
        } else {
            None
        };
        let (base, vat) = (
            m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .base
                    .name(),
            )?,
            m.row.amount(
                crate::registers::vat_invoices::VatInvoiceRecord::F
                    .vat
                    .name(),
            )?,
        );
        out.push(Registered {
            date: m.moment.date,
            recorder: m.recorder_id,
            gross: sign.apply(base + vat),
            base: sign.apply(base),
            vat: sign.apply(vat),
            decrease,
            own_month,
        });
    }
    Ok(out)
}

/// The last day through which the organization keeps the former rule of line 15: a database of an
/// earlier release, its months closed or filed before the update
/// ([`crate::model::changed_rules::PRICE_DECREASE_LINE_15`]).
fn former_rule_through(ctx: &dyn PostingReads, org: &Id) -> Result<Option<Date>> {
    engine::rule_start::fixed_through(
        ctx,
        org,
        &crate::model::changed_rules::PRICE_DECREASE_LINE_15,
    )
}

/// Whether a step of the timeline is a decrease line 15 is about: a return of goods, a decrease of
/// the price (the expert's answer; not through `former`, the last day of the former rule: such a
/// decrease stays line 14 of the month its adjustment is registered in) or a refund of a
/// prepayment.
fn is_decrease(step: &first_event::Step, former: Option<Date>) -> bool {
    let by_former_rule = former.is_some_and(|last| step.group.moment.date <= last);
    step.delta().is_negative()
        && step.group.events.iter().any(|e| match e.kind {
            EventKind::Return => !by_former_rule || e.adjustment_reason.is_none(),
            EventKind::Payment => e.gross.is_negative(),
            EventKind::Shipment
            | EventKind::Offset
            | EventKind::Netting
            | EventKind::NettingAdvance
            | EventKind::Transfer
            | EventKind::Held
            | EventKind::Credit => false,
        })
}

/// The walk of a contract through `period` ([`contract_credit`]).
#[derive(Debug, Default)]
struct Walk {
    /// Line 15 of the period and the adjustments it leaves out of line 14.
    credit: Option<ReturnCredit>,
    /// What line 15 has reduced through the period and no adjustment has taken up yet
    /// ([`outstanding`]).
    outstanding: Vec<(Period, Amount)>,
    /// What the adjustments registered in the period took up of the line 15 of earlier periods.
    taken: Vec<TakenUp>,
}

/// The part of a registered decreasing adjustment that repeats the decrease of the period
/// `period`, positive.
#[derive(Debug, Clone, Copy)]
struct TakenUp {
    period: Period,
    adjustment: Id,
    base: Amount,
    vat: Amount,
}

fn contract_credit(
    key: ContractKey,
    steps: &[first_event::Step],
    registered: &[Registered],
    period: Period,
    former: Option<Date>,
) -> Walk {
    match contract_months(key, steps, registered, period, former).pop() {
        Some((p, walk)) if p == period => walk,
        // No movement of the contract through the period means there is nothing to reduce.
        Some(_) | None => Walk::default(),
    }
}

/// Walks a contract month by month from its first movement through `until` and returns each month's
/// line 15 and what is outstanding at its end. Each month reads only the steps and registrations
/// through its own last day, so a walk with the data through `until` gives every month the same
/// result as a walk through that month.
fn contract_months(
    key: ContractKey,
    steps: &[first_event::Step],
    registered: &[Registered],
    until: Period,
    former: Option<Date>,
) -> Vec<(Period, Walk)> {
    let mut out = Vec::new();
    let Some(first) = steps
        .iter()
        .map(|s| s.group.moment.date)
        .chain(registered.iter().map(|r| r.date))
        .min()
    else {
        return out;
    };
    if Period::of(first) > until {
        return out;
    }
    let mut month = Period::of(first);
    // What line 15 has reduced and no registered adjustment has taken up yet (gross), by the period
    // of the line 15, the oldest first.
    let mut reduced: VecDeque<(Period, Amount)> = VecDeque::new();
    loop {
        let last = month.last_day();
        let cover = steps
            .iter()
            .rev()
            .find(|s| s.group.moment.date <= last)
            .map(|s| s.after)
            // saturate: no events: zero cover
            .unwrap_or(Amount::ZERO);
        let credit: Amount = registered
            .iter()
            .filter(|r| r.date <= last)
            .map(|r| r.gross)
            .sum();
        let excess = (credit - cover).max_of(Amount::ZERO);
        // The decreasing adjustments registered in the month take up what line 15 reduced.
        let decreases: Vec<&Registered> = registered
            .iter()
            .filter(|r| r.decrease && month.contains(r.date))
            .collect();
        let mut excluded = Vec::new();
        let mut reduced_in = None;
        let mut taken_up: Vec<TakenUp> = Vec::new();
        for d in &decreases {
            let mut left = d.gross.abs();
            let whole = left;
            // The part `taken` of the adjustment, of its base or VAT.
            let part = |a: Amount, taken: Amount| {
                if taken == whole {
                    a.abs()
                } else {
                    Amount::new(a.abs().decimal() * taken.decimal() / whole.decimal())
                }
            };
            while left.is_positive() && !reduced.is_empty() {
                // The decrease of the adjustment's own month if it came in time for its return,
                // else the oldest.
                let i = reduced
                    .iter()
                    .position(|(p, _)| Some(*p) == d.own_month)
                    // saturate: no decrease of its own month waits: the oldest
                    .unwrap_or(0);
                let take = reduced[i].1.min_of(left);
                reduced_in.get_or_insert(reduced[i].0);
                taken_up.push(TakenUp {
                    period: reduced[i].0,
                    adjustment: d.recorder,
                    base: part(d.base, take),
                    vat: part(d.vat, take),
                });
                reduced[i].1 -= take;
                left -= take;
                if reduced[i].1.is_zero() {
                    reduced.remove(i);
                }
            }
            let taken = whole - left;
            if taken.is_positive() {
                excluded.push((d.recorder, part(d.base, taken), part(d.vat, taken)));
            }
        }
        // The returns and refunds of the month: the most line 15 of the month may reduce.
        let moves: Vec<&first_event::Step> = steps
            .iter()
            .filter(|s| month.contains(s.group.moment.date) && is_decrease(s, former))
            .collect();
        let returned: Amount = moves.iter().map(|s| s.delta().abs()).sum();
        let returned_vat: Amount = moves.iter().map(|s| s.delta_vat()).sum();
        let pending: Amount = reduced.iter().map(|(_, a)| *a).sum();
        let line = (excess - pending).max_of(Amount::ZERO).min_of(returned);
        let earlier: Vec<(Period, Amount)> = reduced.iter().copied().collect();
        if line.is_positive() {
            reduced.push_back((month, line));
        }
        let outstanding: Vec<(Period, Amount)> = reduced.iter().copied().collect();
        let credit = if !line.is_positive() && excluded.is_empty() {
            None
        } else {
            let vat = if line.is_zero() {
                Amount::ZERO
            } else if line == returned {
                returned_vat
            } else {
                Amount::new(line.decimal() * returned_vat.decimal() / returned.decimal())
            };
            Some(ReturnCredit {
                key,
                base: line - vat,
                vat,
                date: moves.last().map(|s| s.group.moment.date),
                moves: moves_of(steps, &moves),
                pending: earlier,
                excluded,
                reduced_in,
                ..Default::default()
            })
        };
        out.push((
            month,
            Walk {
                credit,
                outstanding,
                taken: taken_up,
            },
        ));
        if month >= until {
            return out;
        }
        month = month.next();
    }
}

/// Line 15 of every month of a contract with a decrease, through the contract's last movement,
/// leaving out months with neither line 15 nor excluded adjustments. This is what each month's
/// accountant's statement books ([`crate::calculators::vat_line15`]).
pub fn contract_lines(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
) -> Result<Vec<(Period, ReturnCredit)>> {
    let through = MomentBound::end_of_day(kernel::dates::OPEN_END);
    let Some(events) = first_event::load(ctx, org, Direction::In, through, Some(key))?.remove(&key)
    else {
        return Ok(Vec::new());
    };
    if events.iter().all(|e| e.vat.is_zero()) {
        return Ok(Vec::new());
    }
    let steps = first_event::walk(events);
    let former = former_rule_through(ctx, org)?;
    // The amounts of the line do not depend on which month an adjustment takes up.
    let registered = registered_of(ctx, org, key, through, TakeUp::Oldest, former)?;
    let Some(last) = steps
        .iter()
        .map(|s| s.group.moment.date)
        .chain(registered.iter().map(|r| r.date))
        .max()
    else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut nomenclature = super::nomenclature::months(ctx, org, key, &steps, Period::of(last))?;
    for (period, walk) in contract_months(key, &steps, &registered, Period::of(last), former) {
        // Takes the month's nomenclature changes.
        let m = nomenclature
            .iter()
            .position(|(p, _)| *p == period)
            .map(|i| nomenclature.remove(i).1);
        let mut r = match (walk.credit, m) {
            (Some(mut r), Some(m)) => {
                r.merge(m);
                r
            }
            (Some(r), None) => r,
            (None, Some(m)) => {
                let mut r = ReturnCredit {
                    key,
                    ..Default::default()
                };
                r.merge(m);
                r
            }
            (None, None) => continue,
        };
        if !supplier_vat_payer(ctx, key, period.last_day())? {
            continue;
        }
        split_self_invoice(ctx, org, &mut r, period.last_day(), TakeUp::Oldest)?;
        out.push((period, r));
    }
    Ok(out)
}

/// The monthly change in the VAT that line 15 has reduced and no registered adjustment has taken up
/// yet, for each contract of the organization with a decrease: the month's line 15 minus the
/// month's adjustments that repeat an earlier line 15. This is the credit that the accountant's
/// statements took off 644 and that still awaits the supplier's adjustment
/// (`vat.unconfirmed_credit_matches_644`).
pub fn open_vat_by_month(
    ctx: &dyn PostingReads,
    org: &Id,
) -> Result<BTreeMap<ContractKey, Vec<(Period, Amount)>>> {
    let mut out = BTreeMap::new();
    let through = MomentBound::end_of_day(kernel::dates::OPEN_END);
    let Line15Contracts {
        decreases: mut keys,
        advances,
    } = line15_contracts(ctx, org, through)?;
    // The statements for a change of the nomenclature close 644 in the same way.
    keys.extend(advances.into_keys());
    for key in keys {
        let months: Vec<(Period, Amount)> = contract_lines(ctx, org, key)?
            .into_iter()
            .map(|(p, r)| {
                (
                    p,
                    // The liabilities of п. 198.5 ПКУ of a refund past the term close 644 as the
                    // statement does (Дт 644 Кт 641 of the calculator).
                    r.vat + r.self_vat() + r.nomenclature_vat()
                        - r.excluded.iter().map(|(_, _, vat)| *vat).sum::<Amount>(),
                )
            })
            .collect();
        if !months.is_empty() {
            out.insert(key, months);
        }
    }
    Ok(out)
}

/// What a decrease of the credit is of (п. 192.1 абз. 1 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decrease {
    /// A return of goods.
    Return,
    /// A decrease of the price of goods already received.
    Price,
    /// A refund of a prepayment (no goods returned).
    Refund,
}

/// A tax invoice's share of the line 15 decrease.
#[derive(Debug, Clone)]
struct Share {
    /// The registration of the tax invoice; `None` if no invoice is left for the share.
    invoice: Option<Id>,
    /// The period the tax invoice was drawn up in and its non-current-assets flag.
    key: (Option<Period>, bool),
    /// The item whose invoice rows the share took; `None` for rows without an item, or a share of
    /// the invoice as a whole.
    item: Option<Id>,
    /// With VAT, positive.
    gross: Amount,
    /// The day of the return or refund behind the share.
    on: Date,
    /// What the share is of.
    what: Decrease,
    /// Whether the share is compensated by liabilities under the mechanism of п. 198.5 ПКУ instead
    /// of line 15 ([`SelfInvoiced`]): a prepayment refund on an invoice past the term, with the
    /// option `SELF_INVOICE`.
    self_invoice: bool,
    /// The document of the move behind the share.
    recorder: Id,
}

/// A registration of the supplier's tax invoice a decrease of the contract may correct.
struct Candidate {
    doc: Document,
    /// The day the supplier drew up the invoice (графа 3.1), used for the order «the latest first».
    drawn: Date,
    /// The non-current-assets flag of its rows (графа 3.2).
    assets: crate::invoices::documents::incoming_tax_invoice::AssetMark,
    /// Whether it is an invoice on an advance (no purchase is its source): a refund of the
    /// prepayment corrects it first.
    advance: bool,
    left: Unadjusted,
    /// The last day an adjustment to it can be registered (п. 192.1 абз. 2 ПКУ).
    last_day: Date,
}

/// Returns the index of the registration `doc` among the candidates, adding it if new.
fn candidate(
    ctx: &dyn engine::PostingReads,
    cands: &mut Vec<Candidate>,
    doc: Document,
    through: Date,
) -> Result<usize> {
    use crate::invoices::documents::incoming_tax_invoice::{
        asset_mark, drawn_on, of_advance, unadjusted,
    };
    if let Some(i) = cands.iter().position(|c| c.doc.id == doc.id) {
        return Ok(i);
    }
    cands.push(Candidate {
        drawn: drawn_on(&doc)?,
        assets: asset_mark(ctx, &doc)?,
        advance: of_advance(ctx, &doc)?,
        left: unadjusted(ctx, &doc, through)?,
        last_day: crate::queries::buyer_supply::last_adjustment_day(ctx, &doc)?,
        doc,
    });
    Ok(cands.len() - 1)
}

/// How a contract's line 15 decrease is spread over the supplier's tax invoices.
///
/// - **By the goods** (Порядок № 1307 п. 21: the adjustment names the tax invoice it changes;
///   п. 23: the row of the invoice with «−»; ПКУ пп. «б» пп. 192.1.1: the credit «у зв'язку з
///   отриманням таких товарів»): a return to the supplier (or a refund «на підставі» it) takes from
///   the invoices whose rows hold the returned item. An invoice without the nomenclature of its
///   rows (an advance by a generic row) comes after those with the goods, and an invoice of other
///   goods is used only when nothing else is left (unverified).
/// - **Within what is left** of each invoice and of its rows for the item ([`Unadjusted`]: minus
///   the registered adjustments and minus what line 15 of earlier periods reduced and no adjustment
///   has taken up yet).
/// - **The order** among invoices that both hold the goods is
///   [`crate::invoices::documents::generator::decrease_order`], the rule of the seller's
///   adjustments: the invoices of the returned supply first, then the contract's other invoices,
///   the latest first; for a prepayment refund, invoices on an advance first, the latest first.
///   Тимчасово (unverified): the norm names no order.
///
/// A return whose decrease a registered adjustment already makes (line 14) takes nothing while
/// other returns of the month are left. The shares are scaled to the line's decrease.
fn shares(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    r: &ReturnCredit,
    through: Date,
) -> Result<Vec<Share>> {
    shares_by(ctx, org, r, through, TakeUp::OwnMonthFirst)
}

/// [`shares`] of a line computed by the order `take_up`.
fn shares_by(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    r: &ReturnCredit,
    through: Date,
    take_up: TakeUp,
) -> Result<Vec<Share>> {
    use crate::invoices::documents::incoming_tax_adjustment::{
        adjusted_source, returned_purchases, returned_rows,
    };
    use crate::invoices::documents::incoming_tax_invoice::{
        registrations_of, registrations_of_contract,
    };
    let line = r.full_gross();
    if !line.is_positive() {
        return Ok(Vec::new());
    }
    let mut cands: Vec<Candidate> = Vec::new();
    for d in registrations_of_contract(ctx, org, r.key, through)? {
        candidate(ctx, &mut cands, d, through)?;
    }
    // Subtracts what line 15 of earlier periods reduced and no adjustment has taken up yet.
    for (p, amount) in &r.pending {
        let Some(e) = credit_by(ctx, org, *p, take_up)?
            .into_iter()
            .find(|e| e.key == r.key)
        else {
            continue;
        };
        let earlier = e.full_gross();
        if !earlier.is_positive() {
            continue;
        }
        for s in shares_by(ctx, org, &e, p.last_day(), take_up)? {
            let Some(id) = s.invoice else {
                continue;
            };
            let Some(doc) = ctx.document_opt(&id)? else {
                continue;
            };
            let i = candidate(ctx, &mut cands, doc, through)?;
            cands[i].left.take(
                s.item,
                Amount::new(s.gross.decimal() * amount.decimal() / earlier.decimal()),
            );
        }
    }
    // Returns whose decrease a registered adjustment already makes take nothing, unless nothing
    // else is left.
    let mut moves = Vec::new();
    for m in &r.moves {
        if !adjusted_source(ctx, org, &AnyDocRef(m.recorder), through)? {
            moves.push(m.clone());
        }
    }
    if moves.is_empty() {
        moves = r.moves.clone();
    }
    let price_change = |d: &Document| {
        ctx.app()
            .document_has(&d.doc_type, crate::model::sources::PRICE_CHANGE)
    };
    // A document of the goods of a purchase: a return of them, a decrease of their price.
    let is_return = |d: &Document| {
        ctx.app()
            .document_has(&d.doc_type, crate::model::sources::SUPPLIER_RETURN)
            || price_change(d)
    };
    // With the buyer's-supply option, goods of a tax invoice past the term went back as a supply
    // (`crate::queries::buyer_supply`), so a return takes only from invoices that an adjustment can
    // still be registered to.
    let supply = crate::queries::buyer_supply::is_supply(ctx, org, through)?;
    let mut out: Vec<Share> = Vec::new();
    for m in moves {
        // The option on the day of the refund.
        let self_invoice = crate::model::policy::VatPolicy::load(ctx, org, m.date)?
            .refund_past_term
            == crate::model::policy::RefundPastTerm::SelfInvoice;
        // Splits the move into its parts: returns of goods (the return itself, the returns of paid
        // goods that a refund pays back, or the return that a refund is entered «на підставі») and
        // the refund of a prepayment.
        let mut parts: Vec<(Option<Document>, Amount, Amount)> = Vec::new();
        let doc = ctx.document_opt(&m.recorder)?;
        let based_return = match doc.as_ref().and_then(|d| d.based_on) {
            Some(b) => ctx.document_opt(&b)?.filter(|b| is_return(b)),
            None => None,
        };
        let vat_of = |part: Amount| {
            if part == m.gross || m.gross.is_zero() {
                m.vat
            } else {
                Amount::new(m.vat.decimal() * part.decimal() / m.gross.decimal())
            }
        };
        match (doc, based_return) {
            (Some(d), _) if is_return(&d) => parts.push((Some(d), m.gross, m.vat)),
            (_, Some(b)) => parts.push((Some(b), m.gross, m.vat)),
            _ => {
                let mut rest = m.gross;
                for (id, part) in &m.returns {
                    if let Some(ret) = ctx.document_opt(id)? {
                        parts.push((Some(ret), *part, vat_of(*part)));
                        rest -= *part;
                    }
                }
                if rest.is_positive() {
                    parts.push((None, rest, vat_of(rest)));
                }
            }
        }
        for (ret, gross, vat) in parts {
            let mut related: Vec<Id> = Vec::new();
            let wants = match &ret {
                Some(ret) => {
                    for purchase in returned_purchases(ret)? {
                        if let Some(p) = ctx.document_opt(&purchase)? {
                            for d in registrations_of(ctx, &p)? {
                                if d.date <= through {
                                    related.push(d.id);
                                    candidate(ctx, &mut cands, d, through)?;
                                }
                            }
                        }
                    }
                    returned_rows(ctx, ret, gross, vat)?
                }
                // A refund of a prepayment: no goods.
                None => vec![(None, gross)],
            };
            let what = match &ret {
                None => Decrease::Refund,
                Some(d) if price_change(d) => Decrease::Price,
                Some(_) => Decrease::Return,
            };
            let prepayment = what == Decrease::Refund;
            let mut order: Vec<usize> = (0..cands.len()).collect();
            crate::invoices::documents::generator::decrease_order(
                &mut order,
                |&i| {
                    if prepayment {
                        cands[i].advance
                    } else {
                        related.contains(&cands[i].doc.id)
                    }
                },
                |&i| (cands[i].drawn, cands[i].doc.moment()),
            );
            for (item, want) in wants {
                let mut left = want;
                // Pass 0: invoices with rows of the item (for a part without an item, any invoice
                // in order); pass 1: invoices without nomenclature; pass 2: the rest (unverified).
                for pass in 0..3 {
                    for &i in &order {
                        if !left.is_positive() {
                            break;
                        }
                        let c = &mut cands[i];
                        if supply && what == Decrease::Return && c.last_day < m.date {
                            continue;
                        }
                        let (room, of) = match (pass, item) {
                            (0, Some(_)) => (c.left.of_item(item), item),
                            (0, None) => (c.left.gross, None),
                            (1, Some(_)) if !c.left.has_items() => (c.left.gross, None),
                            (2, Some(_)) => (c.left.gross, item),
                            _ => (Amount::ZERO, None),
                        };
                        let take = left.min_of(room.max_of(Amount::ZERO));
                        if take.is_positive() {
                            c.left.take(of, take);
                            out.push(Share {
                                invoice: Some(c.doc.id),
                                key: (Some(Period::of(c.drawn)), c.assets.of_item(of)),
                                item: of,
                                gross: take,
                                on: m.date,
                                what,
                                self_invoice: self_invoice && prepayment && c.last_day < m.date,
                                recorder: m.recorder,
                            });
                            left -= take;
                        }
                    }
                }
                if left.is_positive() {
                    out.push(Share {
                        invoice: None,
                        key: (None, false),
                        item,
                        gross: left,
                        on: m.date,
                        what,
                        self_invoice: false,
                        recorder: m.recorder,
                    });
                }
            }
        }
    }
    // Scales the shares to the line's decrease; the rounding remainder goes to the largest share.
    let taken: Amount = out.iter().map(|s| s.gross).sum();
    if taken.is_positive() && taken != line {
        let by: Vec<Amount> = out.iter().map(|s| s.gross).collect();
        for (s, g) in out
            .iter_mut()
            .zip(crate::domain::sign::allocate(line, &by)?)
        {
            s.gross = g;
        }
    }
    Ok(out)
}

/// The name of the supplier of a contract for the notes of the return.
pub fn supplier_label(ctx: &dyn engine::BoundedReads, key: ContractKey) -> Result<String> {
    Ok(match key.counterparty {
        Some(cp) => ctx.repr(&cp.to_string())?.trim().to_string(),
        None => "без контрагента".to_string(),
    })
}
