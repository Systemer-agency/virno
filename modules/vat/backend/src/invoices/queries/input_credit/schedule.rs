//! The schedule of the tax credit of the incoming tax invoices of one contract: on which dates, and
//! in which parts, the credit of each invoice is recognized (ПКУ п. 198.2: the date of the tax
//! credit is the date of the first event of the buyer, the payment or the receipt of the goods and
//! services; п. 198.6: only by a registered tax invoice and within 365 calendar days from the date
//! it is drawn up).
//!
//! The invoices of a contract take the first event of purchases in the order the supplier drew them
//! up on its first events (п. 201.7, 201.10 ПКУ). First come the invoices drawn up on a first event
//! the document names (its field «Надходження» or the document it was entered «на підставі»), from
//! the moment of that event or from the start of the day they were drawn up, whichever is earlier.
//! Then come the others by the date they were drawn up, from the start of that day, and only then
//! by the dates of their documents (FIFO). The credit of a part is never dated before the document
//! itself, and an invoice takes no place before the month of its document ([`month_claim`]): a
//! document entered later does not move the credit of the earlier months.
//!
//! At every moment the credit already taken by all of them, together with the credit of the other
//! incoming documents of the contract (the adjustments, the fixed credits), stays within the limit
//! of the first event. The limit is the cover of purchases plus the falls of the cover whose
//! decreasing adjustments are not registered yet (the supplier issued its invoices against the
//! higher cover, пп. 192.1.1 ПКУ, останній абзац). The part of an invoice that the limit does not
//! reach on its own date waits for the next first event: it is recognized on the date of that event
//! (the payment or the receipt registered later), never after the last day of the right to the
//! credit.
//!
//! [`allocate`] is pure; [`load`] reads the contract.

use engine::accounting::registers::vat_events::{
    VatDirection, VatEventKind, VatEventRecord, VatEventRecordFields,
};
use engine::typed::{Ref, TypedRow};

use crate::registers::vat_invoices::{
    InvoiceBasis, InvoiceKind, VatInvoiceRecord, VatInvoiceRecordFields,
};

const R: VatInvoiceRecordFields = VatInvoiceRecord::F;
const E: VatEventRecordFields = VatEventRecord::F;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;

use crate::domain::rows::{RateSums, sums_by_rate};
use crate::invoices::documents::INCOMING;
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoiceHeader;
use crate::invoices::documents::rows::ROWS;
use crate::invoices::queries::first_event::{self, ContractKey, Direction};
use crate::registers::vat_invoices::REGISTER;

/// An incoming tax invoice of a contract as the schedule sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invoice {
    pub doc: Id,
    pub moment: Moment,
    /// Base + VAT of its rows.
    pub gross: Amount,
    /// The last day of the right to the credit (п. 198.6 ПКУ).
    pub final_day: NaiveDate,
    /// The date the supplier drew the invoice up (`supplierDate`): the supplier draws its invoices
    /// up on its first events in their order (п. 201.10 ПКУ).
    pub drawn_up: NaiveDate,
    /// The invoice names the first event of the contract it was drawn up on (its field
    /// «Надходження» or its base): that event covers it before the others.
    pub linked: bool,
    /// From when the invoice takes its place in the first event: the start of the day it was drawn
    /// up, or the moment of the event it names if that is earlier; never after [`Self::moment`].
    /// The credit of a part taken before the document is dated with the document.
    pub claim: Moment,
}

impl Invoice {
    /// The invoice `doc` of `moment` and `gross` with its place in the first event; `firsts` holds
    /// the moment of the first event of every recorder of the contract ([`Booked::firsts`]).
    pub fn of(
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        moment: Moment,
        gross: Amount,
        firsts: &BTreeMap<Id, Moment>,
    ) -> Result<Self> {
        let h = IncomingTaxInvoiceHeader::F;
        let drawn_up = crate::invoices::documents::incoming_tax_invoice::drawn_on(doc)?;
        // Takes the purchase of the field, else the base document
        // (`incoming_tax_invoice::source_of`), only if it is a first event of the contract.
        let source = match doc.header.read(h.purchase)? {
            Some(p) => Some(p.id()),
            None => doc.based_on,
        };
        let event = source.and_then(|s| firsts.get(&s).copied());
        let drawn = Moment::start_of(drawn_up);
        // saturate: an invoice without a first event of its own (no link, or the linked document
        // is not an event) claims a limit from the day it is drawn up
        let claim = event.map_or(drawn, |e| e.min(drawn)).min(moment);
        let claim = month_claim(moment, claim);
        Ok(Self {
            doc: doc.id,
            moment,
            gross,
            final_day: final_day_of(ctx, doc)?,
            drawn_up,
            linked: event.is_some(),
            claim,
        })
    }

    /// The order the invoices take the room of a moment in: those drawn up on the event they
    /// name, then by the date they were drawn up, then by their documents.
    fn order_key(&self) -> (bool, NaiveDate, Moment, Id) {
        (!self.linked, self.drawn_up, self.moment, self.doc)
    }
}

/// Keeps the `claim` of an invoice of `moment` within the month of its document. An invoice takes
/// its place in the first event not before the first day of that month, so a document entered later
/// never moves the credit that the earlier months recognized (their declarations, a month closed by
/// the lock date: the calculator never rewrites a locked month, `engine.derived_write_scope`; Закон
/// № 996-XIV ст. 9 ч. 5; Положення № 88 п. 4.11). The allocation of a month depends only on the
/// documents of that month and of the months before, whatever the lock date is now.
fn month_claim(moment: Moment, claim: Moment) -> Moment {
    claim.max(Moment::start_of(Period::of(moment.date).first_day()))
}

/// A part of the credit of an invoice recognized at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Piece {
    pub moment: Moment,
    /// The gross part (base + VAT).
    pub gross: Amount,
}

/// What the credit of the invoices depends on, in moment order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Timeline {
    /// The limit of the first event after each moment it changes.
    pub limit: Vec<(Moment, Amount)>,
    /// The credit of the other incoming documents of the contract (signed, gross).
    pub fixed: Vec<(Moment, Amount)>,
}

/// The moment of a part recognized at `at` for an invoice of `moment`: the invoice's own moment on
/// its own day, otherwise the day of the first event with the place of the invoice in the order of
/// the day (the rows of the registration of the ЄРПН documents are dated the same way).
pub fn credit_moment(invoice: Moment, at: Moment) -> Moment {
    if at.date == invoice.date {
        invoice
    } else {
        Moment::new(at.date, invoice.seq)
    }
}

/// The parts of the credit of every invoice (`invoices` in any order). At every moment the room of
/// the limit goes to the invoices whose [`Invoice::claim`] has come, in [`Invoice::order_key`]
/// order. An invoice the limit never reaches has fewer parts than its gross (possibly none).
pub fn allocate(invoices: &[Invoice], timeline: &Timeline) -> BTreeMap<Id, Vec<Piece>> {
    let mut order: Vec<&Invoice> = invoices.iter().collect();
    order.sort_by_key(|i| i.order_key());
    let mut points: Vec<Moment> = order.iter().map(|i| i.moment).collect();
    points.extend(order.iter().map(|i| i.claim));
    points.extend(timeline.limit.iter().map(|(m, _)| *m));
    points.extend(timeline.fixed.iter().map(|(m, _)| *m));
    points.sort();
    points.dedup();
    let mut remaining: Vec<Amount> = order.iter().map(|i| i.gross).collect();
    let mut out: BTreeMap<Id, Vec<Piece>> = BTreeMap::new();
    let mut credited = Amount::ZERO;
    for t in points {
        let limit = timeline
            .limit
            .iter()
            .take_while(|(m, _)| *m <= t)
            .last()
            .map(|(_, l)| *l)
            // saturate: no first event of purchases up to this point: nothing covered yet
            .unwrap_or(Amount::ZERO);
        let fixed: Amount = timeline
            .fixed
            .iter()
            .filter(|(m, _)| *m <= t)
            .map(|(_, a)| *a)
            .sum();
        let mut room = (limit - fixed - credited).max_of(Amount::ZERO);
        for (i, inv) in order.iter().enumerate() {
            if room.is_zero() {
                break;
            }
            if inv.claim > t || !remaining[i].is_positive() || t.date > inv.final_day {
                continue;
            }
            let take = remaining[i].min_of(room);
            remaining[i] -= take;
            room -= take;
            credited += take;
            // A part taken before the document gets the credit of the document's own date.
            let moment = credit_moment(inv.moment, t.max(inv.moment));
            let pieces = out.entry(inv.doc).or_default();
            match pieces.last_mut() {
                Some(p) if p.moment == moment => p.gross += take,
                _ => pieces.push(Piece {
                    moment,
                    gross: take,
                }),
            }
        }
    }
    out
}

/// The rows of `sums` for a cumulative credit of `upto` out of `gross`: each rate takes its share
/// `x × upto / gross` rounded to the kopeck, and the whole of it once `upto` reaches `gross`. A
/// part between two cumulative credits is the difference of their rows, so the parts of an invoice
/// add up to its rows exactly.
pub fn rows_upto(
    sums: &BTreeMap<String, RateSums>,
    gross: Amount,
    upto: Amount,
) -> BTreeMap<String, RateSums> {
    sums.iter()
        .map(|(rate, s)| {
            let part = if upto >= gross || gross.is_zero() {
                *s
            } else if !upto.is_positive() {
                RateSums::default()
            } else {
                let share = |x: Amount| Amount::new(x.decimal() * upto.decimal() / gross.decimal());
                RateSums {
                    base: share(s.base),
                    vat: share(s.vat),
                }
            };
            (rate.clone(), part)
        })
        .collect()
}

/// The rows of the part from the cumulative credit `from` to `to` (see [`rows_upto`]).
pub fn rows_between(
    sums: &BTreeMap<String, RateSums>,
    gross: Amount,
    from: Amount,
    to: Amount,
) -> BTreeMap<String, RateSums> {
    let a = rows_upto(sums, gross, from);
    let b = rows_upto(sums, gross, to);
    b.into_iter()
        .map(|(rate, s)| {
            // saturate: a rate the earlier state did not have: zero before
            let before = a.get(&rate).copied().unwrap_or_default();
            (
                rate,
                RateSums {
                    base: s.base - before.base,
                    vat: s.vat - before.vat,
                },
            )
        })
        .collect()
}

/// The gross of the rows of an invoice.
pub fn gross_of(sums: &BTreeMap<String, RateSums>) -> Amount {
    sums.values().map(RateSums::gross).sum()
}

/// The contract of a document.
pub fn key_of(doc: &Document) -> Result<ContractKey> {
    crate::invoices::documents::contract_key(doc)
}

/// The schedule of a contract: its invoices and the parts of their credit.
#[derive(Debug, Clone, Default)]
pub struct Schedule {
    pub invoices: Vec<Invoice>,
    pub pieces: BTreeMap<Id, Vec<Piece>>,
}

impl Schedule {
    /// The parts of one invoice.
    pub fn of(&self, doc: &Id) -> &[Piece] {
        // saturate: an invoice with no parts of credit scheduled: none
        self.pieces.get(doc).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The invoice `doc` of the schedule.
    pub fn invoice(&self, doc: &Id) -> Option<&Invoice> {
        self.invoices.iter().find(|i| i.doc == *doc)
    }
}

/// The incoming tax invoices of a contract as the register holds them, with the timeline of the
/// contract. An invoice is the document's own credit rows (`vat.invoices` `IN` / `INVOICE` /
/// `OTHER`, source `primary`) of a recorder of type `vat.incoming_tax_invoice`, with its rows by
/// rate. The calculator reads only the register: while a document is being posted, unposted or
/// changed, the rows are not built from its stored version.
#[derive(Debug, Clone, Default)]
pub struct Booked {
    pub invoices: Vec<Invoice>,
    pub sums: BTreeMap<Id, BTreeMap<String, RateSums>>,
    pub timeline: Timeline,
    /// The moment of the first event of every recorder of the contract (a receipt, a payment):
    /// where an invoice drawn up on it takes its place ([`Invoice::claim`]).
    pub firsts: BTreeMap<Id, Moment>,
}

fn all_time() -> MomentBound {
    MomentBound::end_of_day(
        // saturate: the end of all data is the last day of the last year the program supports
        kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX),
    )
}

/// The last day of the right to the credit of a document drawn up by the supplier on
/// `supplierDate` (its own date without it).
fn final_day_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<NaiveDate> {
    // The incoming tax invoice and adjustment: one name in both headers; with the days of a
    // suspension of the registration (п. 198.6 ПКУ).
    crate::invoices::documents::incoming_tax_invoice::final_credit_day(ctx, doc)
}

/// The invoices and the timeline of a contract from the register.
pub fn booked(ctx: &dyn PostingReads, org: &Id, key: ContractKey) -> Result<Booked> {
    let mut out = Booked::default();
    let mut decreases: Vec<(Moment, Amount)> = Vec::new();
    let mut types: BTreeMap<Id, Option<Document>> = BTreeMap::new();
    let mut moments: BTreeMap<Id, Moment> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(crate::registers::vat_invoices::credit_filter(
                key.counterparty.map(Ref::new),
                key.contract.map(Ref::new),
            ))
            .through(all_time()),
    )? {
        if m.row.ref_id(R.contract)? != key.contract {
            continue;
        }
        if let std::collections::btree_map::Entry::Vacant(e) = types.entry(m.recorder_id) {
            e.insert(
                ctx.document_opt(&m.recorder_id)?
                    .filter(|d| d.doc_type == INCOMING),
            );
        }
        let gross = crate::registers::vat_invoices::gross_of(&m.row)?;
        let signed = if m.sign < 0 { -gross } else { gross };
        if types.get(&m.recorder_id).is_some_and(Option::is_some) {
            // For an invoice, its own rows are what is scheduled; the calculator's rows are the
            // result.
            let own = m.source == "primary"
                && m.row.dim(R.kind.name()) == Some(InvoiceKind::Invoice.code())
                && m.row.dim(R.basis.name()) == Some(InvoiceBasis::Other.code());
            if own {
                moments.entry(m.recorder_id).or_insert(m.moment);
                let e = out
                    .sums
                    .entry(m.recorder_id)
                    .or_default()
                    // saturate: a movement without the rate dimension keys under blank (the rate is always written)
                    .entry(m.row.dim(R.rate.name()).unwrap_or_default().to_string())
                    .or_default();
                let (base, vat) = (m.row.amount(R.base.name())?, m.row.amount(R.vat.name())?);
                if m.sign < 0 {
                    e.base -= base;
                    e.vat -= vat;
                } else {
                    e.base += base;
                    e.vat += vat;
                }
            }
            continue;
        }
        out.timeline.fixed.push((m.moment, signed));
        if m.sign < 0 && m.row.dim(R.kind.name()) == Some(InvoiceKind::Adjustment.code()) {
            decreases.push((m.moment, gross));
        }
    }
    if let Some(prior) = opening_credit(ctx, org, key)? {
        out.timeline.fixed.push(prior);
    }
    out.timeline.fixed.sort_by_key(|(m, _)| *m);
    let events = first_event::load(ctx, org, Direction::In, all_time(), Some(key))?
        .remove(&key)
        // saturate: a contract with no events of purchases: none
        .unwrap_or_default();
    for e in events.iter().filter(|e| e.gross.is_positive()) {
        out.firsts
            .entry(e.recorder)
            .and_modify(|m| *m = (*m).min(e.moment))
            .or_insert(e.moment);
    }
    for (id, moment) in moments {
        let Some(Some(doc)) = types.get(&id) else {
            continue;
        };
        // saturate: an invoice booked nothing yet: zero gross booked
        let gross = out.sums.get(&id).map(gross_of).unwrap_or_default();
        out.invoices
            .push(Invoice::of(ctx, doc, moment, gross, &out.firsts)?);
    }
    out.timeline.limit = limit_of(events, &decreases);
    Ok(out)
}

/// The credit of a contract taken before the books of the program (signed gross, at the moment of
/// the opening balances); `None` if the contract has no opening balances.
///
/// The opening balances record the history of the first event (`vat_events` of the document
/// «Введення залишків»): a debt to the supplier is a receipt of the previous period, and an advance
/// paid is a payment. Their VAT was credited in the previous accounting system as far as the
/// supplier's tax invoices were registered. What was not credited yet is the debit balance of 644
/// that the opening enters (the VAT waiting for a tax invoice); an advance with a registered
/// invoice enters its credit on the credit of 644 (ПКУ п. 198.2, 198.6; the scheme of 644 of
/// `control::rules::expected_644`). So the credit taken before the books is the VAT of the opening
/// receipts less the opening balance of 644 of the contract, and it takes its room in the limit as
/// the credit of an incoming document would. Without it, the history of the opening would count as
/// a first event that no invoice used: a second invoice on the same receipt would pass as
/// confirmed, and so would an invoice on the whole receipt against an advance with a registered
/// invoice.
fn opening_credit(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
) -> Result<Option<(Moment, Amount)>> {
    let mut recorders: BTreeMap<Id, Moment> = BTreeMap::new();
    let (mut gross, mut vat, mut received_vat) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
    for m in ctx.movements(
        &MovementQuery::new(first_event::EVENTS, *org)
            .filter(
                DimFilter::new()
                    .dim(E.direction, &VatDirection::In)
                    .dim_opt(E.counterparty, key.counterparty.map(Ref::new).as_ref())
                    .dim_opt(E.contract, key.contract.map(Ref::new).as_ref()),
            )
            .through(all_time()),
    )? {
        if m.row.ref_id(E.contract)? != key.contract {
            continue;
        }
        if !first_event::moved_by_opening(&m)? {
            continue;
        }
        recorders.entry(m.recorder_id).or_insert(m.moment);
        let (g, v) = (
            m.row.amount(E.amount_with_vat.name())?.abs(),
            m.row.amount(E.vat_amount.name())?.abs(),
        );
        gross += g;
        vat += v;
        if m.row.dim(E.event.name()) == Some(VatEventKind::Shipment.code()) {
            received_vat += v;
        }
    }
    let Some(moment) = recorders.values().min().copied() else {
        return Ok(None);
    };
    // Sums the balance of 644 of the contract that the opening entered (Дт − Кт).
    let mut balance = Amount::ZERO;
    for recorder in recorders.keys() {
        for e in ctx.gl_entries(&EntryQuery {
            org: Some(*org),
            account: Some(engine::acc::TAX_CREDIT.code().into()),
            recorder: Some(*recorder),
            ..Default::default()
        })? {
            let g = &e.entry;
            let of_key = |sub: &[Option<String>]| -> Result<bool> {
                let sub = |i: usize| sub.get(i).and_then(|s| s.as_deref());
                Ok(ContractKey::stored(sub(0), sub(1))? == key)
            };
            if g.dr.starts_with(engine::acc::TAX_CREDIT.code()) && of_key(&g.dr_sub)? {
                balance += g.amount;
            }
            if g.cr.starts_with(engine::acc::TAX_CREDIT.code()) && of_key(&g.cr_sub)? {
                balance -= g.amount;
            }
        }
    }
    let credited_vat = received_vat - balance;
    if !credited_vat.is_positive() {
        return Ok(None);
    }
    // Converts the credited VAT to its gross at the rates of the opening events or, if there is no
    // VAT in them, at the basic rate on the date of the opening: gross = VAT × (100 + rate) / rate.
    let credited = if vat.is_positive() {
        Amount::new(credited_vat.decimal() * gross.decimal() / vat.decimal())
    } else {
        let rate = engine::vat::VatRates::on(ctx, moment.date)?
            .standard_percent()?
            .value();
        (credited_vat.decimal() * (Decimal::ONE_HUNDRED + rate))
            .checked_div(rate)
            .map(Amount::new)
            .ok_or_else(|| Error::internal("основна ставка ПДВ дорівнює нулю"))?
    };
    Ok(Some((moment, credited)))
}

/// The limit of the first event of a contract (its `events`) after each moment it changes: the
/// cover of purchases plus its falls not taken out by the registered decreasing adjustments.
fn limit_of(
    events: Vec<first_event::Event>,
    decreases: &[(Moment, Amount)],
) -> Vec<(Moment, Amount)> {
    let steps = first_event::walk(events);
    let mut moments: Vec<Moment> = decreases.iter().map(|(m, _)| *m).collect();
    moments.extend(steps.iter().map(|s| s.group.moment));
    moments.sort();
    moments.dedup();
    let mut limit = Vec::new();
    let (mut cover, mut falls) = (Amount::ZERO, Amount::ZERO);
    let mut s = 0;
    for t in moments {
        while s < steps.len() && steps[s].group.moment <= t {
            let d = steps[s].delta();
            if d.is_negative() {
                falls -= d;
            }
            cover = steps[s].after;
            s += 1;
        }
        let decreased: Amount = decreases
            .iter()
            .filter(|(m, _)| *m <= t)
            .map(|(_, a)| *a)
            .sum();
        limit.push((t, cover + (falls - decreased).max_of(Amount::ZERO)));
    }
    limit
}

/// The schedule of a contract from the register.
pub fn from_register(ctx: &ReadCtx<'_>, org: &Id, key: ContractKey) -> Result<(Schedule, Booked)> {
    let b = booked(ctx, org, key)?;
    let pieces = allocate(&b.invoices, &b.timeline);
    Ok((
        Schedule {
            invoices: b.invoices.clone(),
            pieces,
        },
        b,
    ))
}

/// The schedule of the contract of `current` (an incoming tax invoice being saved) with the
/// other invoices of the register: what the document will get on its date.
pub fn load(
    ctx: &dyn PostingReads,
    org: &Id,
    key: ContractKey,
    current: Option<&Document>,
) -> Result<Schedule> {
    let mut b = booked(ctx, org, key)?;
    if let Some(doc) = current {
        b.invoices.retain(|i| i.doc != doc.id);
        let gross = gross_of(&sums_by_rate(doc.rows(ROWS))?);
        b.invoices
            .push(Invoice::of(ctx, doc, doc.moment(), gross, &b.firsts)?);
    }
    let pieces = allocate(&b.invoices, &b.timeline);
    Ok(Schedule {
        invoices: b.invoices,
        pieces,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::{amount, date};

    fn m(d: &str, seq: i64) -> Moment {
        Moment::new(date(d), seq)
    }

    fn inv(n: u128, at: Moment, gross: &str) -> Invoice {
        Invoice {
            doc: Id::from_u128(n),
            moment: at,
            gross: amount(gross),
            final_day: date("2027-12-31"),
            drawn_up: at.date,
            linked: false,
            claim: at,
        }
    }

    #[test]
    fn the_invoice_drawn_up_on_the_receipt_takes_it_before_an_earlier_document() {
        // A receipt of 60 000 (01.12); ПН № 251 of 01.12 without the receipt, document 04.12; ПН
        // № 245 of 01.12 «на підставі» the receipt, document 05.12.
        let receipt = m("2026-12-01", 5);
        let other = Invoice {
            drawn_up: date("2026-12-01"),
            claim: Moment::start_of(date("2026-12-01")),
            ..inv(1, m("2026-12-04", 20), "7200")
        };
        let linked = Invoice {
            drawn_up: date("2026-12-01"),
            linked: true,
            claim: Moment::start_of(date("2026-12-01")),
            ..inv(2, m("2026-12-05", 30), "60000")
        };
        let t = Timeline {
            limit: vec![(receipt, amount("60000"))],
            fixed: vec![],
        };
        let p = allocate(&[other, linked], &t);
        // The linked invoice — whole, on the date of its document.
        assert_eq!(
            p[&Id::from_u128(2)],
            vec![Piece {
                moment: m("2026-12-05", 30),
                gross: amount("60000")
            }]
        );
        assert!(!p.contains_key(&Id::from_u128(1)));
    }

    #[test]
    fn an_invoice_claims_no_place_before_the_month_of_its_document() {
        // A ПН «на підставі» a receipt of 01.11, document 05.12, takes its place from 01.12:
        // November, which another ПН has already taken, is not rewritten.
        let doc = m("2026-12-05", 30);
        assert_eq!(
            month_claim(doc, m("2026-11-01", 5)),
            Moment::start_of(date("2026-12-01"))
        );
        // In the same month it takes its place from the event.
        assert_eq!(month_claim(doc, m("2026-12-01", 5)), m("2026-12-01", 5));
    }

    #[test]
    fn an_invoice_drawn_up_earlier_goes_first_whatever_the_date_of_its_document() {
        // ПН-1 is drawn up on 01.03 (document 20.03), ПН-2 on 10.03 (document 12.03); a payment of
        // 6 000 on 01.03.
        let first = Invoice {
            drawn_up: date("2026-03-01"),
            claim: Moment::start_of(date("2026-03-01")),
            ..inv(1, m("2026-03-20", 20), "6000")
        };
        let second = Invoice {
            drawn_up: date("2026-03-10"),
            claim: Moment::start_of(date("2026-03-10")),
            ..inv(2, m("2026-03-12", 10), "6000")
        };
        let t = Timeline {
            limit: vec![
                (m("2026-03-01", 1), amount("6000")),
                (m("2026-04-01", 1), amount("12000")),
            ],
            fixed: vec![],
        };
        let p = allocate(&[second, first], &t);
        assert_eq!(
            p[&Id::from_u128(1)],
            vec![Piece {
                moment: m("2026-03-20", 20),
                gross: amount("6000")
            }]
        );
        assert_eq!(
            p[&Id::from_u128(2)],
            vec![Piece {
                moment: m("2026-04-01", 10),
                gross: amount("6000")
            }]
        );
    }

    #[test]
    fn an_invoice_before_the_first_event_takes_the_credit_on_the_date_of_the_event() {
        // A ПН of 6 000,00 on 05.03 and a payment of 6 000,00 on 15.03 give the tax credit on
        // 15.03.
        let invoices = [inv(1, m("2026-03-05", 10), "6000")];
        let t = Timeline {
            limit: vec![(m("2026-03-15", 20), amount("6000"))],
            fixed: vec![],
        };
        let p = allocate(&invoices, &t);
        assert_eq!(
            p[&Id::from_u128(1)],
            vec![Piece {
                moment: m("2026-03-15", 10),
                gross: amount("6000")
            }]
        );
    }

    #[test]
    fn the_parts_follow_the_cover_and_the_earlier_invoice_goes_first() {
        // надходження 2 400 (02.03), ПН-1 6 000 (05.03), ПН-2 1 200 (06.03), оплата 3 000 (20.03),
        // надходження 3 600 (06.04: разом 6 000), ще 1 200 (07.04: 7 200)
        let invoices = [
            inv(2, m("2026-03-06", 11), "1200"),
            inv(1, m("2026-03-05", 10), "6000"),
        ];
        let t = Timeline {
            limit: vec![
                (m("2026-03-02", 1), amount("2400")),
                (m("2026-03-20", 30), amount("3000")),
                (m("2026-04-06", 40), amount("6000")),
                (m("2026-04-07", 50), amount("7200")),
            ],
            fixed: vec![],
        };
        let p = allocate(&invoices, &t);
        assert_eq!(
            p[&Id::from_u128(1)],
            vec![
                Piece {
                    moment: m("2026-03-05", 10),
                    gross: amount("2400")
                },
                Piece {
                    moment: m("2026-03-20", 10),
                    gross: amount("600")
                },
                Piece {
                    moment: m("2026-04-06", 10),
                    gross: amount("3000")
                },
            ]
        );
        assert_eq!(
            p[&Id::from_u128(2)],
            vec![Piece {
                moment: m("2026-04-07", 11),
                gross: amount("1200")
            }]
        );
    }

    #[test]
    fn no_credit_after_the_last_day_of_the_right_and_the_other_credit_takes_its_room() {
        let mut late = inv(1, m("2026-03-05", 10), "1000");
        late.final_day = date("2026-03-31");
        let t = Timeline {
            limit: vec![
                (m("2026-03-01", 1), amount("300")),
                (m("2026-04-02", 2), amount("1000")),
            ],
            // An increasing adjustment of 100 registered before.
            fixed: vec![(m("2026-03-01", 2), amount("100"))],
        };
        let p = allocate(&[late], &t);
        assert_eq!(
            p[&Id::from_u128(1)],
            vec![Piece {
                moment: m("2026-03-05", 10),
                gross: amount("200")
            }]
        );
    }

    #[test]
    fn the_rows_of_the_parts_add_up_to_the_rows_of_the_invoice() {
        let mut sums = BTreeMap::new();
        sums.insert(
            "20".to_string(),
            RateSums {
                base: amount("5000"),
                vat: amount("1000"),
            },
        );
        sums.insert(
            "7".to_string(),
            RateSums {
                base: amount("100.01"),
                vat: amount("7"),
            },
        );
        let gross = gross_of(&sums);
        let cuts = [amount("0"), amount("2400"), amount("3000"), gross];
        let mut total = RateSums::default();
        for w in cuts.windows(2) {
            for s in rows_between(&sums, gross, w[0], w[1]).values() {
                total.base += s.base;
                total.vat += s.vat;
            }
        }
        assert_eq!(total.base, amount("5100.01"));
        assert_eq!(total.vat, amount("1007"));
        // The first cut of a 20 % invoice of 6 000: 2 400 / 6 000 = 0,4 → 2 000 + 400.
        let one: BTreeMap<String, RateSums> = sums
            .iter()
            .filter(|(r, _)| *r == "20")
            .map(|(r, s)| (r.clone(), *s))
            .collect();
        let first = rows_upto(&one, amount("6000"), amount("2400"));
        assert_eq!(first["20"].base, amount("2000"));
        assert_eq!(first["20"].vat, amount("400"));
    }
}
