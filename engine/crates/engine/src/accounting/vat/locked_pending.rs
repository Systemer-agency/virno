//! The compensating liabilities of п. 198.5 ПКУ that waited for the tax invoice of a purchase, when
//! the document of the use can no longer be reposted.
//!
//! **Basis.** `CREDIT_RIGHT` is the default of `vat.compensatingLiabilityTiming`: goods bought with
//! VAT and used untaxed before the supplier's tax invoice was registered incur the liabilities of
//! п. 198.5 ПКУ «в тому періоді, коли виникає право на податковий кредит (після реєстрації
//! податкової накладної)» (the position of the tax service, ЗІР 101.06 № 41102). The document of
//! the use stores the part that waits (`conditional::Covered::pending`); once the document is
//! reposted, the calculator of the conditional supply charges it on the date of the registration
//! ([`super::conditional`]).
//!
//! **The gap.** The registration is often entered after the month of the use (and the month of the
//! registration) is closed. The document of the use is then in the locked period and cannot be
//! reposted (1002), so the liabilities would be charged nowhere, understating them by the whole VAT
//! on the goods (2 000,00 in the example of the limitations). So the registration itself
//! ([`parts`], the incoming tax invoice of `mod-vat`) charges the liabilities for the waiting parts
//! of uses dated in the locked period, on the first open day, not earlier than the registration
//! (the first open month; the accountant files the uточнюючий розрахунок for the month of the
//! registration or reopens that month, see the warning [`warning`]). A use reposted later (its
//! period reopened) stores the date of the credit and charges the part itself. After the
//! registration is reposted, it no longer counts that part ([`parts`] takes only the parts stored
//! without a credit).
//!
//! **Base.** The purchase cost of the batch units (the purchase is the batch of the goods): the
//! cost that the costing wrote off for the batch in the row (п. 189.1 ПКУ: «вартості їх
//! придбання»), or else a share of the row's cost by quantity.

use kernel::{Amount, Date, Id, Moment, Qty};

use super::conditional::{ConditionalTarget, Use, event_of, mark_of};
use crate::accounting::chart::acc;
use crate::accounting::ports::{CompensatingTiming, PurchaseTaxInvoices};
use crate::accounting::stock::{COSTING, ValuedLayout};
use crate::error::Result;
use crate::gl::GlEntry;
use crate::platform::document::MovementSet;
use crate::posting::PostingReads;

/// A part of an untaxed use of the goods of a purchase that waited for its tax invoice, in a
/// document that the lock date prevents from being reposted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LockedPart {
    /// The document of the use.
    pub recorder: Id,
    pub moment: Moment,
    pub target: ConditionalTarget,
    /// The VAT rate of the row.
    pub rate: super::VatRate,
    /// The debit of the liabilities: the one of the mark, or else that of the request.
    pub debit: String,
    pub debit_sub: Vec<String>,
    pub qty: Qty,
    /// The base: the purchase cost of the units.
    pub cost: Amount,
}

/// Returns the waiting parts of the untaxed uses of `items` bought by `purchase` that were stored
/// without the credit (posted before the registration), in documents dated not later than the lock
/// date of `org`. The result is empty under `USE_DATE` (nothing waits), without a lock date or
/// without the VAT module.
pub fn parts(
    ctx: &dyn PostingReads,
    org: &Id,
    purchase: crate::typed::AnyDocRef,
    items: &[Id],
    on: Date,
) -> Result<Vec<LockedPart>> {
    let purchase = &purchase.id();
    let Some(port) = ctx.port::<dyn PurchaseTaxInvoices>() else {
        return Ok(Vec::new());
    };
    if port.compensating_timing(ctx, org, on)? != CompensatingTiming::CreditRight {
        return Ok(Vec::new());
    }
    let Some(lock) = lock_date(ctx, org)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut seen: Vec<(Id, i64)> = Vec::new();
    for item in items {
        for r in ctx.costing_requests(org, None, Some(crate::typed::AnyItemRef(*item)), None)? {
            if r.moment.date > lock {
                break;
            }
            if seen.contains(&(r.recorder_id, r.request.line_no)) {
                continue;
            }
            let Some(mark) = mark_of(&r.request)? else {
                continue;
            };
            if !mark.line.rate.is_taxed() {
                continue;
            }
            let waiting: Qty = mark
                .pending
                .iter()
                .filter(|p| p.purchase == *purchase && p.credit.is_none())
                .fold(Qty::ZERO, |acc, p| acc + p.qty);
            if !waiting.is_positive() {
                continue;
            }
            seen.push((r.recorder_id, r.request.line_no));
            let cost = cost_of(
                ctx,
                &r.recorder_id,
                &r.request,
                crate::typed::AnyDocRef(*purchase),
                waiting,
            )?;
            let (debit, debit_sub) = match &mark.debit {
                Some((account, subs)) => (account.clone(), subs.clone()),
                None => (
                    r.request.dr_account.clone(),
                    r.request.dr_sub.iter().flatten().cloned().collect(),
                ),
            };
            out.push(LockedPart {
                recorder: r.recorder_id,
                moment: r.moment,
                target: mark.target,
                rate: mark.line.rate,
                debit,
                debit_sub,
                qty: waiting,
                cost,
            });
        }
    }
    Ok(out)
}

/// The lock date of `org` (documents dated on or before it are read-only).
/// The lock date of `org` (the last day no document may change), `None` without one.
pub fn lock_date(ctx: &dyn PostingReads, org: &Id) -> Result<Option<Date>> {
    crate::posting::read_ctx(ctx).lock_date(org)
}

/// The first open day for the liabilities of a registration on `registered`: the day after the
/// lock date when the registration is in the locked period, else the registration.
pub fn charge_date(ctx: &dyn PostingReads, org: &Id, registered: Date) -> Result<Date> {
    Ok(match lock_date(ctx, org)? {
        Some(lock) if registered <= lock => match lock.succ_opt() {
            Some(next) => next,
            // The last representable day is never a lock date of the books.
            None => registered,
        },
        Some(_) | None => registered,
    })
}

/// Returns the purchase cost of `qty` units of the batch `purchase` that the costing wrote off for
/// the row of `req` of `recorder`, or a share of the row's cost if the batch is not in it.
fn cost_of(
    ctx: &dyn PostingReads,
    recorder: &Id,
    req: &crate::platform::document::CostingRequest,
    purchase: crate::typed::AnyDocRef,
    qty: Qty,
) -> Result<Amount> {
    let purchase = &purchase.id();
    let layout = ValuedLayout::of(ctx.app(), &req.register)?;
    let (mut row_qty, mut row_cost) = (Qty::ZERO, Amount::ZERO);
    let (mut batch_qty, mut batch_cost) = (Qty::ZERO, Amount::ZERO);
    for m in ctx.recorder_movements(recorder)? {
        if m.sign >= 0
            || m.source != COSTING
            || m.register != req.register
            || m.line_no != req.line_no
        {
            continue;
        }
        let (q, a) = (
            m.row.qty(layout.qty_name)?,
            m.row.amount(layout.amount_name)?,
        );
        row_qty += q;
        row_cost += a;
        if m.row.dim(layout.batch_name) == Some(purchase.to_string().as_str()) {
            batch_qty += q;
            batch_cost += a;
        }
    }
    if batch_qty.is_positive() {
        return Ok(qty.min_of(batch_qty).share_of(batch_qty, batch_cost));
    }
    if row_qty.is_positive() {
        return Ok(qty.min_of(row_qty).share_of(row_qty, row_cost));
    }
    Ok(Amount::ZERO)
}

/// Books the liabilities of `parts` on `date` into `set` of the tax invoice's registration
/// (`doc_type`, `number`, used in the text): per part Dt <its debit> Ct 641, and per use and rate
/// the event of its consolidated tax invoice. Returns the VAT booked.
pub fn post(
    ctx: &dyn PostingReads,
    set: &mut MovementSet,
    parts: &[LockedPart],
    date: Date,
    (doc_type, number): (&str, &str),
) -> Result<Amount> {
    let rates = super::VatRates::on(ctx, date)?;
    let tax = super::liability::vat_tax_id(ctx)?;
    let at = Moment::end_of(date);
    let mut total = Amount::ZERO;
    let mut by_rate: std::collections::BTreeMap<
        (ConditionalTarget, super::VatRate),
        (Amount, Amount),
    > = Default::default();
    for p in parts {
        let line = super::conditional::ConditionalLine {
            rate: p.rate,
            min_base: None,
        };
        let Some((base, vat)) = super::conditional::liability(&rates, &line, p.cost) else {
            continue;
        };
        if vat.is_zero() {
            continue;
        }
        let norm = match p.target {
            ConditionalTarget::Use(Use::NonBusiness) | ConditionalTarget::FreeSupply(_) => {
                Use::NonBusiness.norm()
            }
            ConditionalTarget::Use(u) => u.norm(),
        };
        let used = match ctx.document_title(&p.recorder)? {
            Some(t) => t,
            None => p.recorder.to_string(),
        };
        set.entry(super::liability::direct(
            GlEntry::between(crate::typed::Account::stored(&p.debit), acc::TAX_LIABILITIES.account(), vat)
                .dr_subs(p.debit_sub.iter().cloned())
                .content(format!(
                    "Податкові зобов'язання з ПДВ за {norm} за ПН № {number}: товар використано документом {used} у закритому періоді"
                ))
                .at(at),
            tax.as_deref(),
        ));
        let e = by_rate
            .entry((p.target, p.rate))
            .or_insert((Amount::ZERO, Amount::ZERO));
        e.0 += base;
        e.1 += vat;
        total += vat;
    }
    for ((target, rate), (base, vat)) in by_rate {
        set.movement(event_of(target, &rates, rate, base, vat, doc_type).at(at));
    }
    Ok(total)
}

/// Returns the warning of a registration that charged the liabilities of `parts` (`vat` in all) on
/// `date` for the registration on `registered`. The liabilities belong to the month of the
/// registration: file an uточнюючий розрахунок for it (п. 50.1 ПКУ), or reopen the period and
/// repost the uses (`engine.untaxed_uses_charged_by_registration`).
pub fn warning(
    ctx: &dyn PostingReads,
    parts: &[LockedPart],
    vat: Amount,
    registered: Date,
    date: Date,
) -> Result<Option<crate::notice::Notice>> {
    if parts.is_empty() || vat.is_zero() {
        return Ok(None);
    }
    let mut titles: Vec<String> = Vec::new();
    for p in parts {
        let t = match ctx.document_title(&p.recorder)? {
            Some(t) => t,
            None => p.recorder.to_string(),
        };
        if !titles.contains(&t) {
            titles.push(t);
        }
    }
    let month = kernel::Period::of(registered).label_ua();
    let vat = kernel::format_amount_ua(vat);
    let text = if kernel::Period::of(registered) == kernel::Period::of(date) {
        format!(
            "Товар цього придбання використано в неоподатковуваних операціях документами в закритому періоді: {}. Їх перепровести не можна, тож ПЗ за п. 198.5 ПКУ {vat} грн нараховує цей документ — {} (місяць реєстрації ПН: тоді виникає право на податковий кредит)",
            titles.join("; "),
            kernel::format_date_ua(date)
        )
    } else {
        format!(
            "Товар цього придбання використано в неоподатковуваних операціях документами в закритому періоді: {}. ПЗ за п. 198.5 ПКУ {vat} грн належать місяцю реєстрації ПН ({month}: тоді виникає право на податковий кредит), але {month} закрито: цей документ нараховує їх першим відкритим днем, {}. Покажіть їх уточнюючим розрахунком за {month} (п. 50.1 ПКУ) або відкрийте {month}, перепроведіть ці документи, а потім — цю ПН",
            titles.join("; "),
            kernel::format_date_ua(date)
        )
    };
    Ok(Some(crate::notice::Notice::new(
        crate::notice::EngineVatNotice::UntaxedUsesChargedByRegistration,
        text,
    )))
}
