//! The write-off of a payable to a supplier (Дт 631 Кт 717, the limitation period has passed) whose
//! VAT was in the tax credit: what becomes of the credit of the part never paid for.
//!
//! **Basis.** The law names no rule: п. 198.5 ПКУ does not list a write-off, п. 192.1 speaks of «будь-яка
//! зміна суми компенсації» without naming it. The ДПС (ЗІР 101.24 № 43482, an auxiliary source)
//! wants the liabilities «з використанням механізму, визначеного п. 198.5» in the period of the
//! write-off and a tax invoice; the Supreme Court (the panel of КАС, 11.09.2018, № 804/4180/17) — a
//! correction of the credit by п. 192.1. The option `vat.payableWriteOffLiability` of the policy on
//! the date of the write-off chooses ([`PayableWriteOff`]):
//!
//! | option | entry (the calculator `vat.line15`) | return |
//! |---|---|---|
//! | `SELF_INVOICE` (the default) | Дт 949 Кт 641 | line 4.1 by the consolidated tax invoice «на себе» of type 13 (the generator, `refund_self`) |
//! | `LINE_15` | Дт 949 Кт 641 | line 15 with the accountant's statement, table 2.2 of Д1, графа 3.4 |
//! | `NONE` | — | — (the closing control warns) |
//!
//! **What was not paid for.** The event `PAYABLE_WRITE_OFF` of `vat_events` («Ручна операція»)
//! names the contract and the amount. The payments settle the oldest tax invoices of the
//! contract, so the debt before the write-off is of its latest ones; the write-off takes the oldest
//! of them — their limitation period passes first (unverified: the norm names no order). Of
//! the VAT of the part of an invoice the liabilities of п. 198.5, 199.1 ПКУ charged on it at the
//! purchase are left out: the credit was compensated already (Порядок № 1307 п. 11 — goods «за
//! якими не були нараховані податкові зобов'язання»; unverified). A part of the debt without a
//! registered tax invoice bore no credit.

use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::{AnyDocRef, Ref, RegisterRecord};

use super::line15::SelfInvoiced;
use crate::domain::rows::sums_by_rate;
use crate::invoices::documents::incoming_tax_invoice::{
    acquires_assets, drawn_on, registrations_of_contract, unadjusted,
};
use crate::invoices::documents::rows::ROWS;
use crate::invoices::queries::first_event::{ContractKey, EVENTS};
use crate::model::policy::{PayableWriteOff, VatPolicy};
use crate::vat_return::documents::share_recalc;

/// A write-off of the payable of a contract by a document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WrittenOff {
    pub key: ContractKey,
    /// The document that wrote the debt off.
    pub recorder: Id,
    pub on: Date,
    /// The amount written off, with VAT.
    pub gross: Amount,
    /// The option of the policy on the date.
    pub mode: PayableWriteOff,
    /// The credit of the tax invoices of the supplier the write-off falls on.
    pub parts: Vec<SelfInvoiced>,
}

impl WrittenOff {
    /// The base and the VAT of the credit written off.
    pub fn sums(&self) -> (Amount, Amount) {
        self.parts
            .iter()
            .fold((Amount::ZERO, Amount::ZERO), |(b, v), p| {
                (b + p.base, v + p.vat)
            })
    }
}

/// The write-offs of `org` in `period`, by document and contract.
pub fn of_period(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Vec<WrittenOff>> {
    let moves = ctx.movements(
        &MovementQuery::new(EVENTS, *org)
            .filter(events())
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )?;
    of_events(ctx, org, moves)
}

/// The write-offs the document `recorder` makes.
pub fn of_document(
    ctx: &dyn PostingReads,
    org: &Id,
    recorder: AnyDocRef,
) -> Result<Vec<WrittenOff>> {
    let mut moves = Vec::new();
    for m in ctx.recorder_movements(&recorder.id())? {
        if m.register == EVENTS
            && m.row.dim(VatEventRecord::F.event.name())
                == Some(VatEventKind::PayableWriteOff.code())
        {
            moves.push(m);
        }
    }
    of_events(ctx, org, moves)
}

/// The parts of the credit of the write-offs of `period` under the option `mode`, by contract.
pub fn parts_under(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    mode: PayableWriteOff,
) -> Result<Vec<(ContractKey, SelfInvoiced)>> {
    Ok(of_period(ctx, org, period)?
        .into_iter()
        .filter(|w| w.mode == mode)
        .flat_map(|w| {
            let key = w.key;
            w.parts.into_iter().map(move |p| (key, p))
        })
        .collect())
}

/// A row of table 2.2 of Д1 of the option `LINE_15`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line15Part {
    pub key: ContractKey,
    /// The month the supplier drew the tax invoice up (графа 3.1) and its mark of non-current
    /// assets (графа 3.2).
    pub invoice: Period,
    pub assets: bool,
    /// The day of the write-off (графа 3.4).
    pub on: Date,
    pub base: Amount,
    pub vat: Amount,
}

/// The rows of table 2.2 of Д1 of the write-offs of `period` under the option `LINE_15`.
pub fn line15_rows(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Vec<Line15Part>> {
    let mut out = Vec::new();
    for (key, p) in parts_under(ctx, org, period, PayableWriteOff::Line15)? {
        let Some(invoice) = ctx.document_opt(&p.registration)? else {
            continue;
        };
        out.push(Line15Part {
            key,
            invoice: Period::of(drawn_on(&invoice)?),
            assets: acquires_assets(ctx, &invoice)?,
            on: p.on,
            base: p.base,
            vat: p.vat,
        });
    }
    Ok(out)
}

/// The filter of the events of a write-off.
fn events() -> DimFilter {
    let f = VatEventRecord::F;
    DimFilter::new()
        .dim(f.direction, &VatDirection::In)
        .dim(f.event, &VatEventKind::PayableWriteOff)
}

/// The write-offs of the events `moves`: the rows of a document of one contract together.
fn of_events(
    ctx: &dyn PostingReads,
    org: &Id,
    moves: Vec<StoredMovement>,
) -> Result<Vec<WrittenOff>> {
    let mut sums: Vec<(Id, ContractKey, Moment, Amount)> = Vec::new();
    for m in moves {
        let e = VatEventRecord::from_movement(&m)?;
        let key = ContractKey {
            counterparty: e.counterparty.map(|r| r.id()),
            contract: e.contract.map(|r| r.id()),
        };
        let gross = if m.sign < 0 {
            -e.amount_with_vat
        } else {
            e.amount_with_vat
        };
        match sums
            .iter_mut()
            .find(|(r, k, _, _)| *r == m.recorder_id && *k == key)
        {
            Some((_, _, _, g)) => *g += gross,
            None => sums.push((m.recorder_id, key, m.moment, gross)),
        }
    }
    let mut out = Vec::new();
    for (recorder, key, moment, gross) in sums {
        if !gross.is_positive() {
            continue;
        }
        out.push(WrittenOff {
            key,
            recorder,
            on: moment.date,
            gross,
            mode: VatPolicy::load(ctx, org, moment.date)?.payable_write_off,
            parts: parts(ctx, org, key, AnyDocRef(recorder), moment, gross)?,
        });
    }
    Ok(out)
}

/// The credit of the tax invoices of the contract the write-off of `gross` at `moment` falls on
/// (the module documentation).
fn parts(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    recorder: AnyDocRef,
    moment: Moment,
    gross: Amount,
) -> Result<Vec<SelfInvoiced>> {
    let (Some(counterparty), Some(contract)) = (key.counterparty, key.contract) else {
        return Ok(Vec::new());
    };
    let debt = engine::settlements::balance_at(
        ctx,
        org,
        moment.date,
        MomentBound::Before(moment),
        &engine::registers::Exclude::none(),
        Ref::new(counterparty),
        Ref::new(contract),
        Side::Supplier,
    )?
    .debt();
    let mut invoices: Vec<(Date, Document, Amount)> = Vec::new();
    for doc in registrations_of_contract(ctx, org, key, moment.date)? {
        let left = unadjusted(ctx, &doc, moment.date)?.gross;
        if left.is_positive() {
            invoices.push((drawn_on(&doc)?, doc, left));
        }
    }
    invoices.sort_by_key(|(drawn, doc, _)| (*drawn, doc.moment()));
    let unpaid = unpaid_written_off(
        &invoices
            .iter()
            .map(|(_, _, left)| *left)
            .collect::<Vec<_>>(),
        debt,
        gross,
    );
    let mut out = Vec::new();
    for ((_, doc, _), part) in invoices.iter().zip(unpaid) {
        if !part.is_positive() {
            continue;
        }
        let (mut base, mut vat) = (Amount::ZERO, Amount::ZERO);
        for s in sums_by_rate(doc.rows(ROWS))?.values() {
            base += s.base;
            vat += s.vat;
        }
        // The year's recalculation of the share changed the liabilities charged on the purchase
        // (п. 199.4, 199.5 ПКУ), so it changed what is left in the credit.
        let change = share_recalc::change_of(ctx, doc, moment.date)?;
        let credit = vat - compensated(ctx, &doc.id)? - change;
        if !credit.is_positive() || !vat.is_positive() {
            continue;
        }
        // The VAT of the part unpaid that is still in the credit; the base — of the same part.
        let of =
            |whole: Amount| Amount::new(whole.decimal() * part.decimal() / (base + vat).decimal());
        let vat_part = of(credit);
        if !vat_part.is_positive() {
            continue;
        }
        out.push(SelfInvoiced {
            registration: doc.id,
            recorder: recorder.id(),
            on: moment.date,
            base: Amount::new(of(base).decimal() * credit.decimal() / vat.decimal()),
            vat: vat_part,
            written_off: true,
        });
    }
    Ok(out)
}

/// The liabilities of п. 198.5, 199.1 ПКУ charged on the purchase of the registration `doc`.
fn compensated(ctx: &dyn PostingReads, doc: &Id) -> Result<Amount> {
    let mut out = Amount::ZERO;
    for m in ctx.recorder_movements(doc)? {
        if m.register != EVENTS {
            continue;
        }
        let e = VatEventRecord::from_movement(&m)?;
        if matches!(
            e.event,
            VatEventKind::PartialUse | VatEventKind::NotObjectUse | VatEventKind::ExemptUse
        ) {
            out += if m.sign < 0 {
                -e.vat_amount
            } else {
                e.vat_amount
            };
        }
    }
    Ok(out)
}

/// The part of the write-off `gross` on every tax invoice of `left` (the oldest first, with VAT):
/// the debt is of the latest invoices, the write-off takes the oldest of the unpaid parts.
fn unpaid_written_off(left: &[Amount], debt: Amount, gross: Amount) -> Vec<Amount> {
    let mut unpaid = vec![Amount::ZERO; left.len()];
    let mut rest = debt;
    for (i, l) in left.iter().enumerate().rev() {
        let take = (*l).min_of(rest);
        unpaid[i] = take;
        rest -= take;
    }
    // The debt above the registered tax invoices bore no credit: it is the oldest.
    let mut want = (gross - rest).max_of(Amount::ZERO);
    for u in &mut unpaid {
        let take = (*u).min_of(want);
        want -= take;
        *u = take;
    }
    unpaid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_write_off_takes_the_oldest_of_the_unpaid() {
        let left = [a("12000"), a("5350")];
        // Nothing paid, 10 000 of 17 350 written off: the older invoice only.
        assert_eq!(
            unpaid_written_off(&left, a("17350"), a("10000")),
            [a("10000"), a("0")]
        );
        // 4 500 paid — of the older one: 7 500 left there
        assert_eq!(
            unpaid_written_off(&left, a("12850"), a("12850")),
            [a("7500"), a("5350")]
        );
        // An earlier write-off lowered the debt: the rest of the older one, then the later one.
        assert_eq!(
            unpaid_written_off(&left, a("7350"), a("7350")),
            [a("2000"), a("5350")]
        );
        // A debt of 1 000 without a tax invoice bore no credit and goes first.
        assert_eq!(
            unpaid_written_off(&left, a("18350"), a("1500")),
            [a("500"), a("0")]
        );
    }
}
