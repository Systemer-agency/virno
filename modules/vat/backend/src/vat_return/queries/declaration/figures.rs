//! The sums of a month's leaf lines read from the books: `vat.invoices`, adjustments by their
//! registration dates, customs VAT, supplies that are not an object of VAT, type 14 tax credit; the
//! payables of the earlier months and the filing day.

use std::collections::{BTreeMap, HashMap};

use engine::notice::Notice;
use engine::prelude::*;

use crate::invoices::registers::erpn::{self, Submitted};
use crate::model::rates::ua_date;
use crate::queries::customs;
use crate::registers::vat_invoices::{
    InvoiceBasis, InvoiceDirection, InvoiceKind, REGISTER, VatInvoiceRecord,
};
use crate::rules::{VatNotice, VatReturnNotice};
use crate::vat_return::domain::lines::{
    Export, Figures, L2_1, L2_2, L2_3_1, L3, L5, L5_1, L10_4, L13_1, L13_2, L14, L15, Line,
    adjustment_in_line, adjustment_lines, adjustment_out_line, customs_line, export_line, in_line,
    out_line,
};
use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::typed::{DimValue, FieldId, RegisterRecord};
use engine::vat::VatRate;

/// A dimension of a turnover row grouped by it (a blank one is a register error).
fn dim_of<T: DimValue>(r: &TurnoverRow, f: FieldId<T, impl Sized>) -> Result<T> {
    T::from_dim(f.name(), r.dim(f.name()))?.ok_or_else(|| {
        Error::internal(format!(
            "рух регістру «{REGISTER}» без виміру «{}»",
            f.name()
        ))
    })
}

/// The movements of `vat.invoices` of a direction and a kind.
fn filter(direction: InvoiceDirection, kind: InvoiceKind) -> DimFilter {
    let r = VatInvoiceRecord::F;
    DimFilter::new()
        .dim(r.direction, &direction)
        .dim(r.kind, &kind)
}

/// Turnovers of `vat.invoices` for a period, grouped by rate and basis: `(rate, basis, base, vat)`.
fn turnovers(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
    direction: InvoiceDirection,
) -> Result<Vec<(VatRate, InvoiceBasis, Amount, Amount)>> {
    let r = VatInvoiceRecord::F;
    let rows = ctx.turnovers(
        REGISTER,
        org,
        period.first_day(),
        period.last_day(),
        &filter(direction, InvoiceKind::Invoice),
        &[r.rate.name(), r.basis.name()],
        Periodicity::None,
    )?;
    rows.into_iter()
        .map(|t| {
            Ok((
                dim_of(&t, r.rate)?,
                dim_of(&t, r.basis)?,
                t.net_amount(r.base.name())?,
                t.net_amount(r.vat.name())?,
            ))
        })
        .collect()
}

/// A period's supplies that are not an object of VAT, `(recorder, base)` signed (a return or a
/// decrease is negative): the `NOT_OBJECT` events of `vat_events` on the sales side.
///
/// Services whose place of supply is outside the customs territory of Ukraine (п. 186.2–186.3 ПКУ)
/// are not an object of VAT (пп. «б» п. 185.1 ПКУ). No tax invoice is drawn up (п. 201.1 ПКУ), so
/// their source is the sales document itself, not `vat.invoices`. The return shows them in line 5
/// «операції, звільнені від оподаткування, та операції, що не є об'єктом оподаткування», not in
/// line 5.1 (exempt only): наказ Мінфіну № 21 у ред. наказу № 400 (unverified: check the wording of
/// the lines against the primary source).
pub fn not_object_supplies(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<(Id, Amount)>> {
    Ok(not_object_operations(ctx, org, period)?
        .into_iter()
        .map(|o| (o.recorder, o.amount))
        .collect())
}

/// A supply that is not an object of VAT of a period, by its document
/// ([`not_object_operations`]).
#[derive(Debug, Clone, PartialEq)]
pub struct NotObjectOperation {
    /// The document that wrote the events.
    pub recorder: Id,
    /// The volume, signed (a return or a decrease negative).
    pub amount: Amount,
    /// The operation name that the event itself gives (`attrs.notObjectOperation`) for a document
    /// without rows to name it (the assignment of a claim); otherwise the rows name it.
    pub operation: Option<String>,
    /// The norm of the Code that the event itself gives (`attrs.notObjectNorm`: пп. 196.1.5 ПКУ for
    /// the assignment of a claim); otherwise the general one for its kind.
    pub norm: Option<String>,
}

/// [`not_object_supplies`] with the name and the norm the events give themselves (графи 2, 3 of
/// table 1 of Д4).
pub fn not_object_operations(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<NotObjectOperation>> {
    let mut out: Vec<NotObjectOperation> = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(crate::invoices::queries::first_event::EVENTS, *org)
            .filter(
                DimFilter::new()
                    .dim(VatEventRecord::F.direction, &VatDirection::Out)
                    // A supply that is not an object of VAT, written by `mod-trade` (and the sales
                    // of `mod-assets`) for the rows at the `NOT_OBJECT` rate (a return or a
                    // decrease is its expense movement) and for the price of a claim it assigns.
                    .dim(VatEventRecord::F.event, &VatEventKind::NotObject),
            )
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        let amount = VatEventRecord::from_movement(&m)?.amount_with_vat;
        let amount = if m.sign < 0 { -amount } else { amount };
        let named = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?;
        let clean = |s: Option<String>| s.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let (operation, norm) = (
            clean(named.not_object_operation),
            clean(named.not_object_norm),
        );
        match out.iter_mut().find(|o| o.recorder == m.recorder_id) {
            Some(e) => {
                e.amount += amount;
                e.operation = e.operation.take().or(operation);
                e.norm = e.norm.take().or(norm);
            }
            None => out.push(NotObjectOperation {
                recorder: m.recorder_id,
                amount,
                operation,
                norm,
            }),
        }
    }
    Ok(out)
}

/// A period's purchases on the customs territory of Ukraine from suppliers that are not VAT payers,
/// `(recorder, volume)`: line 10.4 of the VAT return, column A.
///
/// Порядок № 21, розд. V п. 4 пп. 1: «до розділу II … включаються обсяги придбання … з податком на
/// додану вартість (рядки 10.1, 10.2 та 10.3) або без податку на додану вартість (рядок 10.4)
/// товарів/послуг, необоротних активів на митній території України»; the line of the form reads «з
/// нульовою ставкою та/або без податку на додану вартість». A non-payer issues no tax invoice
/// (п. 201.1 ПКУ), so the source is the purchase itself (`Cap::Supply(Supplier)`, found by its
/// capability, not by another module's type). It is a posted purchase whose supplier (the deal
/// party by the role of its field, not a field named `counterparty`) is not a VAT payer on its
/// date; its volume is the debt to the supplier that it raised (`settlements`, side `SUPPLIER`). A
/// nonresident is left out: imported goods go to line 11 (ЗІР 101.24 № 42594: ввезені без ПДВ — р.
/// 11.4), and its services in Ukraine go to the type 14 tax invoice (lines 13.x). Returns and
/// adjustments of such purchases are not shown (ЗІР 101.24 № 42456). Purchases from VAT payers
/// without VAT (exempt, 0 %) come from the registered incoming tax invoices ([`in_line`]).
pub fn untaxed_purchases(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<(Id, Amount)>> {
    let types = ctx.app().documents_with(crate::model::sources::PURCHASE);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    // The header is enough (the counterparty); the volume comes from the movements.
    for d in ctx.all_document_heads(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })? {
        if engine::vat::treatment::counterparty_vat_payer(ctx, &d)? != Some(false) {
            continue;
        }
        // The supplier is taken by the role of its field (`party(…, settles)`), as
        // `counterparty_vat_payer` above reads it, not from another module's literal field
        // `counterparty`: its blank would read as a nonresident and drop the purchase from line
        // 10.4. A non-payer was found above, so the deal party exists.
        let Some(cp) = engine::document::party::deal_party_id(ctx.app(), &d)? else {
            continue;
        };
        if engine::settlements::is_nonresident(ctx, &cp)? {
            continue;
        }
        let volume: Amount = ctx
            .recorder_movements(&d.id)?
            .iter()
            .filter(|m| {
                m.register == engine::settlements::REGISTER
                    && m.row.dim("side") == Some("SUPPLIER")
                    && m.sign > 0
            })
            .map(|m| {
                m.row
                    .amount(engine::settlements::SettlementRecord::F.amount.name())
            })
            .sum::<Result<Amount>>()?;
        if volume.is_positive() {
            out.push((d.id, volume));
        }
    }
    Ok(out)
}

/// Credit movements (`IN`, `REVERSE_CHARGE`) of type 14 tax invoices that belong to the tax credit
/// of `period`, each with the moment it is counted at.
///
/// П. 198.2 ПКУ: for a nonresident's services the tax credit is dated the day the tax invoice is
/// drawn up, provided it is registered in ЄРПН. A tax invoice registered within the п. 201.10 ПКУ
/// term is counted, once registered, in the month it is drawn up (with its own moment). The credit
/// entries (Dt 641 Ct 644, Dt 644 Ct 643) and the register movement stay dated with the
/// registration, so a closed month is not reopened. A tax invoice registered after the term gives
/// the credit in the month of registration (п. 198.6 ПКУ; scenario
/// `vat/reverse-charge-late-registration-next-month`) (unverified).
pub fn reverse_charge_credit(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<StoredMovement>> {
    // Per recorder: the moment of the invoice and its deadline of registration.
    let mut docs: BTreeMap<Id, Option<(Moment, Date)>> = BTreeMap::new();
    let mut out = Vec::new();
    for mut m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(
                filter(InvoiceDirection::In, InvoiceKind::Invoice)
                    .dim(VatInvoiceRecord::F.basis, &InvoiceBasis::ReverseCharge),
            )
            .after(MomentBound::start_of_day(period.first_day())),
    )? {
        let invoice = match docs.get(&m.recorder_id) {
            Some(d) => *d,
            None => {
                let d = match ctx.document_opt(&m.recorder_id)? {
                    Some(d) => Some((
                        d.moment(),
                        crate::domain::rules::DeadlineRules::load(ctx, d.date)?.deadline(d.date),
                    )),
                    None => None,
                };
                docs.insert(m.recorder_id, d);
                d
            }
        };
        let Some((drawn, deadline)) = invoice else {
            continue;
        };
        // Registered in time: the month of the invoice; late: the month of the registration.
        let moment = if m.moment.date <= deadline {
            drawn
        } else {
            m.moment
        };
        if period.contains(moment.date) {
            m.moment = moment;
            out.push(m);
        }
    }
    Ok(out)
}

/// The last day on which a decreasing adjustment `doc` is registered in time. When the buyer
/// registers it, this is 15 (18 under martial law) days from the day the buyer received it, that
/// is, the day it was sent (`submitted_at` of ЄРПН, else its date) (п. 192.1 абз. 5, п. 201.10 ПКУ,
/// п. 89 підрозд. 2 розд. XX). When the supplier registers it, it is the supplier's п. 201.10
/// deadline for its date (п. 192.1 абз. 6).
pub fn decrease_deadline(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Date> {
    let rules = crate::invoices::registers::erpn::simulator::rules_of(ctx, doc)?;
    Ok(
        if crate::invoices::registers::erpn::simulator::buyer_registers(ctx, doc)? {
            let received = erpn::submission_in(ctx, &doc.org, engine::typed::AnyDocRef(doc.id))?
                .map(|r| r.submitted_at)
                // saturate: a document not submitted to ЄРПН yet is dated by itself
                .unwrap_or(doc.date);
            rules.buyer_deadline(received)
        } else {
            rules.deadline(doc.date)
        },
    )
}

/// The date whose period in the VAT return takes the decrease of the liabilities from a decreasing
/// adjustment `doc` registered on `registered`. Registered in time, it is the period the adjustment
/// is drawn up in (пп. «а» пп. 192.1.1 ПКУ: «за результатами податкового періоду, протягом якого
/// був проведений такий перерахунок»; ЗІР 101.15 № 42264). Registered late, it is the period of
/// registration (the last paragraph of пп. 192.1.1: «лише після реєстрації»; the same ЗІР). The
/// entry Дт 641 Кт 643 stays dated with the registration, so a closed month is not reopened; the
/// rule `vat.declaration_matches_ledger` dates it the same way.
pub fn decrease_declared_on(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    registered: Date,
) -> Result<Date> {
    Ok(if registered <= decrease_deadline(ctx, doc)? {
        doc.date
    } else {
        registered
    })
}

/// What an issued decreasing adjustment is for the return.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Special {
    Ordinary,
    /// The annual recalculation of the share (п. 199.4, 199.5 ПКУ).
    Recalc,
    /// To a redundant tax invoice, тип причини 20.
    Redundant,
}

/// Issued adjustments counted in a period: increases dated in the period, and decreases whose
/// period is this one ([`decrease_declared_on`]: registered in time, the period of the adjustment;
/// late, that of the registration), `(recorder, line, base, vat)` signed ([`adjustment_out_line`]).
/// Also the decreases dated in the period that wait for registration or are registered late after
/// it.
#[expect(
    clippy::type_complexity,
    reason = "the tuple is the documented result (recorder, line, base, vat), kept from before X1"
)]
pub fn issued_adjustments(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<(Vec<(Id, Line, Amount, Amount)>, Vec<(Id, Option<Date>)>)> {
    // Reads what a return of the period counts or notes (below): the adjustments dated in the
    // period and those registered in it, not every adjustment of the history. Decreases of an
    // earlier month registered in this one are found by their registration date.
    let mut adjustments = ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(filter(InvoiceDirection::Out, InvoiceKind::Adjustment))
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )?;
    for id in erpn::registered_between(ctx, org, period.first_day(), period.last_day())? {
        if adjustments.iter().any(|m| m.recorder_id == id) {
            continue;
        }
        let mut earlier = ctx.movements(
            &MovementQuery::new(REGISTER, *org)
                .filter(filter(InvoiceDirection::Out, InvoiceKind::Adjustment))
                .recorder(id)
                .through(MomentBound::start_of_day(period.first_day())),
        )?;
        adjustments.append(&mut earlier);
    }
    adjustments.sort_by_key(|a| (a.moment, a.id));
    let mut counted = Vec::new();
    let mut pending: Vec<(Id, Option<Date>)> = Vec::new();
    // Per adjustment (a document has a movement per row): whether it is the annual recalculation of
    // the share, the date of its registration in ЄРПН.
    let mut recalc: HashMap<Id, Special> = HashMap::new();
    let mut registration: HashMap<Id, Option<Date>> = HashMap::new();
    let mut declared: HashMap<Id, Option<Date>> = HashMap::new();
    for m in adjustments {
        let rec = VatInvoiceRecord::from_movement(&m)?;
        let (base, vat) = (rec.base, rec.vat);
        let line = adjustment_out_line(rec.basis, rec.rate);
        if m.sign > 0 {
            if period.contains(m.moment.date) {
                counted.push((m.recorder_id, line.clone(), base, vat));
            }
            continue;
        }
        let registered = match registration.get(&m.recorder_id) {
            Some(r) => *r,
            None => {
                // The record of a movement's recorder is looked up in the movement's own
                // organization.
                let r = erpn::submission_in(ctx, &m.org, engine::typed::AnyDocRef(m.recorder_id))?
                    .filter(|r| r.status == Submitted::Registered)
                    .and_then(|r| r.registered_at);
                registration.insert(m.recorder_id, r);
                r
            }
        };
        // An adjustment of another month registered outside this one does not count here (below, a
        // recalculation counts only in its own month, the others by the registration or as pending
        // of their own month), so its document is not read.
        if !period.contains(m.moment.date) && !registered.is_some_and(|on| period.contains(on)) {
            continue;
        }
        // п. 199.5 ПКУ: the decrease from the annual recalculation of the share belongs to the
        // return of the last period of the year (the month of the adjustment), regardless of its
        // registration date. An adjustment of type 20 to a redundant tax invoice is not shown in
        // the return (`Skip::Redundant`).
        let kind = match recalc.get(&m.recorder_id) {
            Some(r) => *r,
            None => {
                let r = match ctx.document_opt(&m.recorder_id)? {
                    Some(d) if crate::invoices::documents::tax_adjustment::is_redundant(&d)? => {
                        Special::Redundant
                    }
                    Some(d) if crate::vat_return::share_recalc::is_recalc_adjustment(ctx, &d)? => {
                        Special::Recalc
                    }
                    Some(_) | None => Special::Ordinary,
                };
                recalc.insert(m.recorder_id, r);
                r
            }
        };
        if kind == Special::Redundant {
            continue;
        }
        if kind == Special::Recalc {
            if period.contains(m.moment.date) {
                counted.push((m.recorder_id, line, -base, -vat));
            }
            continue;
        }
        // A decrease registered in time counts in the period of the adjustment; one registered
        // late, in the period of the registration.
        let on = match (registered, declared.get(&m.recorder_id)) {
            (None, _) => None,
            (Some(_), Some(d)) => *d,
            (Some(r), None) => {
                let d = match ctx.document_opt(&m.recorder_id)? {
                    Some(doc) => Some(decrease_declared_on(ctx, &doc, r)?),
                    None => Some(r),
                };
                declared.insert(m.recorder_id, d);
                d
            }
        };
        match on {
            Some(on) if period.contains(on) => counted.push((m.recorder_id, line, -base, -vat)),
            Some(on) if on < period.first_day() => {}
            _ if period.contains(m.moment.date)
                && !pending.iter().any(|(id, _)| *id == m.recorder_id) =>
            {
                pending.push((m.recorder_id, registered));
            }
            _ => {}
        }
    }
    Ok((counted, pending))
}

/// Registered incoming adjustments of a period `(recorder, line, base, vat)`, signed
/// ([`adjustment_in_line`]).
pub fn incoming_adjustments(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<Vec<(Id, Line, Amount, Amount)>> {
    let mut out = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(filter(InvoiceDirection::In, InvoiceKind::Adjustment))
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        let rec = VatInvoiceRecord::from_movement(&m)?;
        let (base, vat) = (rec.base, rec.vat);
        let line = adjustment_in_line(rec.basis, rec.rate);
        if m.sign > 0 {
            out.push((m.recorder_id, line, base, vat));
        } else {
            out.push((m.recorder_id, line, -base, -vat));
        }
    }
    Ok(out)
}

/// The tax credit adjustments of type 14 tax invoices (a nonresident's services) registered in a
/// period, signed `(base, vat)`: `[line 13.1, line 13.2]` ([`adjustment_in_line`]). Lines 13.1 and
/// 13.2 show them «а також коригування податкового кредиту» (Порядок № 21, розд. V п. 4 пп. 1). Д1
/// table 2.2 totals them «переноситься до рядка 13.1 / 13.2 декларації» (the form of Д1, наказ
/// № 400), which makes Д1 part of the return.
pub fn reverse_charge_adjustments(
    ctx: &dyn PostingReads,
    org: &Id,
    period: Period,
) -> Result<[(Amount, Amount); 2]> {
    let mut out = [(Amount::ZERO, Amount::ZERO); 2];
    for (_, line, base, vat) in incoming_adjustments(ctx, org, period)? {
        let slot = if line == L13_1 {
            0
        } else if line == L13_2 {
            1
        } else {
            continue;
        };
        out[slot].0 += base;
        out[slot].1 += vat;
    }
    Ok(out)
}

/// The line of an issued tax invoice movement outside the export lines 2.2 / 2.3.x, by basis and
/// rate ([`out_line`]); an exempt supply goes to line 5 and, within it, line 5.1.
fn add_out(f: &mut Figures, basis: InvoiceBasis, rate: VatRate, base: Amount, vat: Amount) {
    match out_line(basis, rate) {
        Some(line) if line == L5 => {
            // Exempt (ст. 197 ПКУ): line 5 and, of it, line 5.1.
            f.add(L5, base, Amount::ZERO);
            f.add(L5_1, base, Amount::ZERO);
        }
        Some(line) if line == L2_1 || line == L3 => f.add(line, base, Amount::ZERO),
        Some(line) => f.add(line, base, vat),
        None => {}
    }
}

/// The export that a tax invoice covers ([`Export`]): its reason type 07 or 22 (Порядок № 1307,
/// п. 8); `None` for another type or another document.
pub fn export_of(ctx: &dyn engine::BoundedReads, id: &Id) -> Result<Option<Export>> {
    use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
    use crate::model::reasons::ReasonType;
    use engine::typed::FieldSet;
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(None);
    };
    if doc.doc_type != crate::invoices::documents::TAX_INVOICE {
        return Ok(None);
    }
    Ok(
        match TaxInvoiceHeader::read_draft(&doc.header)
            .strict()?
            .reason_type
        {
            Some(ReasonType::Export) => Some(Export::Ordinary),
            Some(ReasonType::ExportSpecial) => Some(Export::Special),
            Some(_) | None => None,
        },
    )
}

/// The redundant tax invoices, those that a posted adjustment of type 20 of **any** period adjusts
/// («постачання було одне; база оподаткування була одна й та сама … у декларації за березень уже
/// задекларовано саме 200 / 14»). The return for the first event holds the supply's liabilities
/// through the correct tax invoice, so the redundant tax invoice is left out of its period's return
/// whenever the adjustment is dated (the day of discovery is usually a later month: for example,
/// the tax invoice of 20.03 and the adjustment of 25.04). The adjustment itself is left out of
/// every return ([`issued_adjustments`]). ІПК ДФС від 27.03.2018 № 1244/6/99-99-15-03-02-15/ІПК (у
/// переказі) says the same.
///
/// Only adjustments dated from the start of `period` are read: a type 20 adjustment is drawn up
/// after the tax invoice it adjusts, so only they can make a tax invoice of `period` redundant. The
/// history before `period` is not read (the monthly volumes for the share of ст. 199 ПКУ read the
/// month, not the books).
fn redundant_invoices(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Vec<Id>> {
    use crate::invoices::documents::tax_adjustment::{TaxAdjustmentHeader, is_redundant};
    let mut filter = DocFilter {
        org: Some(*org),
        from: Some(period.first_day()),
        types: Some(vec![crate::invoices::documents::TAX_ADJUSTMENT.to_string()]),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    };
    filter
        .where_
        .push(TaxAdjustmentHeader::K.redundant.eq(&true));
    let mut invoices: Vec<Id> = Vec::new();
    for d in ctx.all_documents(&filter)? {
        if is_redundant(&d)?
            && let Some(ti) =
                engine::typed::TypedRow::read(&d.header, TaxAdjustmentHeader::F.tax_invoice)?
            && !invoices.contains(&ti.id())
        {
            invoices.push(ti.id());
        }
    }
    Ok(invoices)
}

/// The supply side of a period's return (the lines of issued tax invoices, supplies that are not an
/// object of VAT and issued adjustments, with notes on adjustments awaiting registration): what the
/// share of ст. 199 ПКУ reads for a month (`invoices::queries::compensating`, columns A of the
/// supply lines) and the start of [`figures`]. It reads the month: the month's movements via the
/// date index, the type 20 adjustments from that month on, and the adjustments registered in the
/// month.
pub fn supply_figures(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Figures> {
    let mut f = Figures::default();
    // Redundant tax invoices are left out of the return of their period.
    let redundant = redundant_invoices(ctx, org, period)?;
    // The export lines 2.2 and 2.3.x are chosen by the reason type of the tax invoice (07 gives 2.2
    // for an exempt export, 22 gives 2.3.x), the other lines by the basis and the rate.
    let mut exports: HashMap<Id, Option<Export>> = HashMap::new();
    for m in ctx.movements(
        &MovementQuery::new(REGISTER, *org)
            .filter(filter(InvoiceDirection::Out, InvoiceKind::Invoice))
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        if redundant.contains(&m.recorder_id) {
            continue;
        }
        let rec = VatInvoiceRecord::from_movement(&m)?;
        let (base, vat) = if m.sign < 0 {
            (-rec.base, -rec.vat)
        } else {
            (rec.base, rec.vat)
        };
        let export = match exports.get(&m.recorder_id) {
            Some(e) => *e,
            None => {
                let e = export_of(ctx, &m.recorder_id)?;
                exports.insert(m.recorder_id, e);
                e
            }
        };
        match export.and_then(|e| export_line(e, rec.rate)) {
            // Volumes without VAT (графа Б «х» / «0»).
            Some(line) if line == L2_2 || line == L2_3_1 => f.add(line, base, Amount::ZERO),
            Some(line) => f.add(line, base, vat),
            None => add_out(&mut f, rec.basis, rec.rate, base, vat),
        }
    }
    // Not an object of VAT (ст. 196, п. 186.2–186.3 ПКУ): line 5, not 5.1.
    for (_, base) in not_object_supplies(ctx, org, period)? {
        f.add(L5, base, Amount::ZERO);
    }
    let (counted, pending) = issued_adjustments(ctx, org, period)?;
    for (_, line, base, vat) in counted {
        for l in adjustment_lines(&line) {
            f.add(l, base, vat);
        }
    }
    for (id, registered) in pending {
        let name = ctx.repr(&id.to_string())?;
        // The supplier itself registers an adjustment of a tax invoice that was not given to a
        // buyer who is a VAT payer (п. 192.1 абз. 6 ПКУ), so the note does not mention the buyer
        // then.
        let by_buyer = match ctx.document_opt(&id)? {
            Some(d) => crate::invoices::registers::erpn::simulator::buyer_registers(ctx, &d)?,
            None => true,
        };
        let who = if by_buyer {
            " покупцем"
        } else {
            " в ЄРПН"
        };
        let deadline = match ctx.document_opt(&id)? {
            Some(d) => Some(decrease_deadline(ctx, &d)?),
            None => None,
        };
        f.notes.push(match (registered, deadline) {
            (Some(on), _) => Notice::new(
                VatReturnNotice::DecreaseRegisteredLate,
                format!(
                    "{name} зареєстровано{who} {} — після граничного строку реєстрації: зменшення податкових зобов'язань відображається в декларації за {} (пп. 192.1.1 ПКУ)",
                    ua_date(on),
                    Period::of(on).label_ua()
                ),
            ),
            // Registered in time, it belongs to the return of this month.
            (None, Some(deadline)) => Notice::new(
                VatReturnNotice::DecreaseNotRegistered,
                format!(
                    "{name} не зареєстровано{who}: зменшення податкових зобов'язань не включено до декларації. Якщо його зареєструють до {} (граничний строк), воно належить до декларації за {}: подайте декларацію після реєстрації або виправте її уточнюючим розрахунком (п. 50.1 ПКУ)",
                    ua_date(deadline),
                    period.label_ua()
                ),
            ),
            (None, None) => Notice::new(
                VatReturnNotice::DecreaseNotRegistered,
                format!(
                    "{name} не зареєстровано{who}: зменшення податкових зобов'язань не включено до декларації"
                ),
            ),
        });
    }
    Ok(f)
}

/// The unrounded leaf lines of a period.
pub fn figures(ctx: &dyn PostingReads, org: &Id, period: Period) -> Result<Figures> {
    let mut f = supply_figures(ctx, org, period)?;
    let mut incoming = turnovers(ctx, org, period, InvoiceDirection::In)?;
    // The credit of type 14 belongs to the period the invoice is drawn up in, not to the period of
    // its registration (п. 198.2 ПКУ): taken by the invoice date below.
    incoming.retain(|(_, basis, _, _)| *basis != InvoiceBasis::ReverseCharge);
    let mut reverse: BTreeMap<&'static str, (VatRate, Amount, Amount)> = BTreeMap::new();
    for m in reverse_charge_credit(ctx, org, period)? {
        let rec = VatInvoiceRecord::from_movement(&m)?;
        let (base, vat) = if m.sign < 0 {
            (-rec.base, -rec.vat)
        } else {
            (rec.base, rec.vat)
        };
        let e = reverse
            .entry(rec.rate.code())
            .or_insert((rec.rate, Amount::ZERO, Amount::ZERO));
        e.1 += base;
        e.2 += vat;
    }
    for (rate, base, vat) in reverse.into_values() {
        incoming.push((rate, InvoiceBasis::ReverseCharge, base, vat));
    }
    // The tax credit without a tax invoice (п. 201.11 ПКУ): a ticket, a hotel bill, a receipt.
    for c in super::document_credit::document_credits(ctx, org, period)? {
        incoming.push((c.rate, InvoiceBasis::Other, c.base, c.vat));
    }
    for (rate, basis, base, vat) in incoming {
        match in_line(basis, rate) {
            Some(line) if line == L10_4 => f.add(L10_4, base, Amount::ZERO),
            Some(line) => f.add(line, base, vat),
            None => {}
        }
    }
    // The purchases from non-payers: line 10.4, always (Порядок № 21 розд. V п. 4 пп. 1).
    for (_, volume) in untaxed_purchases(ctx, org, period)? {
        f.add(L10_4, volume, Amount::ZERO);
    }
    for (_, line, base, vat) in incoming_adjustments(ctx, org, period)? {
        f.add(line, base, vat);
    }
    // Line 15 — the returns, the decreases of the price and the refunds of the month without the
    // supplier's decreasing adjustment registered by the filing (пп. «б» пп. 192.1.1 ПКУ); an
    // adjustment registered later repeats it and is left out of line 14.
    for r in super::line15::return_credit(ctx, org, period)? {
        let name = super::line15::supplier_label(ctx, r.key)?;
        let (base, vat) = r.line15();
        if vat.is_positive() || base.is_positive() {
            f.add(L15, -base, -vat);
            f.notes.push(Notice::new(VatReturnNotice::Line15Decrease, format!(
                "Рядок 15: {name} — повернення товару, зниження ціни чи повернення попередньої оплати без розрахунку коригування постачальника, зареєстрованого до подання декларації; податковий кредит зменшено на {} у цьому періоді на підставі бухгалтерської довідки (пп. «б» пп. 192.1.1 ПКУ; таблиця 2.2 додатка 1, графа 3.4). Розрахунок коригування, зареєстрований пізніше, у декларацію повторно не включається",
                crate::model::rates::money(vat)
            )));
        }
        // The supplier's adjustment of the period registered after it, but by the filing of the
        // return — line 14 of the period of the decrease (Порядок № 21 розд. V п. 4 пп. 3).
        for (id, base, vat) in &r.registered {
            f.add(L14, -*base, -*vat);
            f.notes.push(Notice::new(VatReturnNotice::Line14RegisteredByFiling, format!(
                "Рядок 14: {} зареєстровано після кінця періоду, але до подання декларації — податковий кредит зменшено на {} у цьому періоді (пп. «б» пп. 192.1.1 ПКУ; Порядок № 21, розд. V п. 4 пп. 3; таблиця 2.2 додатка 1, графа 3.3)",
                ctx.repr(&id.to_string())?,
                crate::model::rates::money(*vat)
            )));
        }
        // A change of the nomenclature of an advance without the supplier's registered adjustment
        // fills column Б only, since the compensation did not change.
        let nomenclature = r.nomenclature_vat();
        if nomenclature.is_positive() {
            f.add(L15, Amount::ZERO, -nomenclature);
            f.notes.push(Notice::new(VatReturnNotice::Line15Nomenclature, format!(
                "Рядок 15: {name} — зміна номенклатури після авансу (товар надійшов за іншою ставкою, ніж ПН на аванс) без зареєстрованого розрахунку коригування постачальника; податковий кредит зменшено на {} у цьому періоді на підставі бухгалтерської довідки, колонка А не заповнюється — сума компенсації не змінилась (пп. «б» пп. 192.1.1 ПКУ; ЗІР 101.13 № 36163; тимчасове рішення, правило уточнюється). Розрахунок коригування, зареєстрований пізніше, у декларацію повторно не включається",
                crate::model::rates::money(nomenclature)
            )));
        }
        for (id, base, vat) in &r.excluded {
            f.add(L14, *base, *vat);
            f.notes.push(Notice::new(VatNotice::IncomingDecreaseInLine15, format!(
                "{} у рядок 14 не включено: податковий кредит на {} уже зменшено рядком {} декларації за {} (пп. «б» пп. 192.1.1 ПКУ)",
                ctx.repr(&id.to_string())?,
                crate::model::rates::money(*vat),
                r.line_of(id),
                // saturate: a row whose credit no return has reduced yet shows blank
                r.reduced_in.map(|p| p.label_ua()).unwrap_or_default()
            )));
        }
    }
    // Line 15 of the payables written off, under the option that corrects the credit.
    for w in super::write_off::of_period(ctx, org, period)? {
        let (base, vat) = w.sums();
        if w.mode != crate::model::policy::PayableWriteOff::Line15 || !vat.is_positive() {
            continue;
        }
        f.add(L15, -base, -vat);
        f.notes.push(Notice::new(VatReturnNotice::Line15PayableWriteOff, format!(
            "Рядок 15: {} — списано кредиторську заборгованість {}; за обліковою політикою податковий кредит зменшено на {} на підставі бухгалтерської довідки (п. 192.1 ПКУ; постанова Верховного Суду від 11.09.2018 у справі № 804/4180/17; таблиця 2.2 додатка 1, графа 3.4). ДПС вимагає іншого — податкових зобов'язань за механізмом п. 198.5 ПКУ і зведеної ПН (ЗІР 101.24 № 43482)",
            super::line15::supplier_label(ctx, w.key)?,
            crate::model::rates::money(w.gross),
            crate::model::rates::money(vat)
        )));
    }
    for (rate, v) in
        customs::customs_by_rate(ctx, org, Some(period.first_day()), period.last_day())?
    {
        if let Some(line) = customs_line(rate) {
            f.add(line, v.base, v.vat);
        }
    }
    Ok(f)
}

/// First period with VAT data of an organization (register movements or customs entries).
pub fn first_period(ctx: &dyn PostingReads, org: &Id) -> Result<Option<Period>> {
    let reg: Option<Date> = ctx.first_movement_date(REGISTER, org)?;
    let customs = customs::first_date(ctx, org)?;
    Ok(match (reg, customs) {
        (Some(a), Some(b)) => Some(Period::of(a.min(b))),
        (a, b) => a.or(b).map(Period::of),
    })
}

/// Line 18 (payable) of every return period from the first one with VAT data through `last`, in
/// order, keyed by the period's last month (a month inside the quarter of a ФОП has no return).
pub fn payables(ctx: &dyn PostingReads, org: &Id, last: Period) -> Result<Vec<(Period, Amount)>> {
    let Some(first) = first_period(ctx, org)? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    let mut carry = Amount::ZERO;
    let mut p = first;
    while p <= last {
        let span = match engine::tax_profile::vat_return_of_month(ctx, org, p)? {
            engine::tax_profile::ReturnOfMonth::Return(s) => s,
            // A month inside the quarter: its events are in the return of the quarter.
            engine::tax_profile::ReturnOfMonth::InsideOf(_) => {
                p = p.next();
                continue;
            }
        };
        let f = super::month::span_figures(ctx, org, &span)?;
        let credit = f.credit_without_carry() + carry;
        let liabilities = f.liabilities();
        out.push((p, (liabilities - credit).max_of(Amount::ZERO)));
        carry = (credit - liabilities).max_of(Amount::ZERO);
        p = p.next();
    }
    Ok(out)
}

/// The day as of which the п. 200¹.3 ПКУ amount is taken: the filing day `today`, but no later than
/// the deadline of the return of `span` (a month: пп. 49.18.1; the quarter of a ФОП: пп. 49.18.2
/// ПКУ; not moved: «не пізніше граничного строку») and no earlier than the day its deadlines count
/// from ([`engine::tax_profile::VatReturnPeriod::deadline_base`]).
pub fn filing_day(
    cal: &engine::calendar::NormCalendar,
    span: &engine::tax_profile::VatReturnPeriod,
    today: Date,
) -> Result<Date> {
    let base = span.deadline_base();
    let deadline = cal.filing_deadline(span.filing(), base)?;
    Ok(today.min(deadline).max(base))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filing_day_is_within_the_month_after() {
        let cal = engine::calendar::NormCalendar::builtin();
        let filing_day = |p: Period, d| {
            let span = engine::tax_profile::VatReturnPeriod::month_for_test(p);
            filing_day(&cal, &span, d).unwrap()
        };
        let p = Period::new(2026, 10).unwrap();
        let d = |s: &str| s.parse::<Date>().unwrap();
        assert_eq!(filing_day(p, d("2026-11-10")), d("2026-11-10"));
        assert_eq!(filing_day(p, d("2027-03-01")), d("2026-11-20"));
        assert_eq!(filing_day(p, d("2026-10-15")), d("2026-10-31"));
    }
}
