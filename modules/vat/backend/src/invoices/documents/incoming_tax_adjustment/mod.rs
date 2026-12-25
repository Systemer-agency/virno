//! «Вхідний розрахунок коригування» (`vat.incoming_tax_adjustment`): an adjustment of
//! a supplier's tax invoice registered in ЄРПН.

mod deadline;
mod invariants;
mod model;

pub use model::{IncomingTaxAdjustment, IncomingTaxAdjustmentHeader};

pub use deadline::{IncomingDeadline, incoming_deadline};

use engine::ModuleBuilder;
use engine::acc;
use engine::accounting::registers::vat_events::{VatEventKind, VatEventRecord};
use engine::caps::refs::{SupplyPriceChangeSupplierDeal, SupplyReturnSupplierDeal};
use engine::cash::DealView;
use engine::core_catalogs::{ContractData, SUPPLIER_SIDE};
use engine::document::{BasedOnCheck, Phase};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, ByCap, CapSource, DocDraft, FieldSet, FromBasis, RegisterRecord, Remainder, Taken,
    TypedRow,
};

use crate::invoices::documents::common::{
    adjusted_invoice, adjustment_contract, number_notices, vat_tax_ref,
};
use crate::invoices::documents::incoming_tax_invoice::IncomingTaxInvoice;
use crate::invoices::documents::rows::{self, InvoiceRow, InvoiceTables, InvoiceTotals, ROWS};
use crate::invoices::documents::tax_adjustment::{self, Effect};
use crate::invoices::documents::{INCOMING, INCOMING_ADJUSTMENT};
use crate::model::codes::{AdjustmentKind, AdjustmentReason};
use crate::model::rates::ua_date;
use crate::model::sources::{PRICE_CHANGE, SUPPLIER_RETURN};
use crate::registers::vat_invoices::{
    self as register, InvoiceBasis, InvoiceDirection, InvoiceKind, InvoiceMovement,
};
use crate::rules::VatNotice;

/// Registers the document.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(IncomingTaxAdjustment)
        .typed::<IncomingTaxAdjustment>()
        .invariants()
        .based_on::<IncomingTaxInvoice>()
        .based_on::<ByCap<SupplyReturnSupplierDeal>>()
        .based_on::<ByCap<SupplyPriceChangeSupplierDeal>>();
}

const H: <IncomingTaxAdjustmentHeader as FieldSet>::Ids = IncomingTaxAdjustmentHeader::F;

/// What an incoming adjustment does to the tax credit, by the same rule as the issued adjustment
/// ([`tax_adjustment::effect_with`]). Its kind decides (a blank kind is a decrease, as the form's
/// default; a kind that is not on the list is an error, not a decrease). For a change of the
/// nomenclature (код 104), the sign of its total VAT decides: the supplier's adjustment of the
/// advance 20 % → 7 % (ПДВ −607,48) decreases the credit of the buyer, who registers it (п. 192.1
/// ПКУ), and 7 % → 20 % (ПДВ +607,48) increases it (a provisional decision).
pub fn effect(doc: &Document) -> Result<Effect> {
    tax_adjustment::effect_with(doc.header.read(H.kind)?, doc)
}

/// The sign with which the rows of an incoming adjustment enter the change of the tax credit
/// ([`tax_adjustment::row_sign`]): −1 for a decrease (its rows hold what it decreases by), 1 for an
/// increase or a change of the nomenclature (its rows hold their own signs).
pub fn row_sign(doc: &Document) -> Result<i32> {
    Ok(tax_adjustment::row_sign(doc.header.read(H.kind)?))
}

/// Whether an incoming adjustment increases the tax credit ([`effect`]).
pub fn is_increase(doc: &Document) -> Result<bool> {
    Ok(effect(doc)? == Effect::Increase)
}

/// The sums by rate of an incoming adjustment for `vat.invoices`, as the movement of its direction
/// (`increase`) holds them. The rows of a decrease or an increase are taken as they are. The signed
/// rows of a change of the nomenclature are negated when it decreases the credit. The register then
/// holds one decrease (20 % −5 000,00 / −1 000,00 and 7 % +5 607,48 / +392,52 as an expense of the
/// credit: −607,48), as for the supplier's issued adjustment
/// (`tax_adjustment::posting::adjustment_sums`).
fn credit_sums(
    doc: &Document,
    kind: AdjustmentKind,
    increase: bool,
) -> Result<Vec<(engine::vat::VatRate, crate::domain::rows::RateSums)>> {
    let mut sums = rows::rate_sums(doc.rows(ROWS))?;
    if kind.signed_rows() && !increase {
        for (_, s) in sums.iter_mut() {
            s.base = -s.base;
            s.vat = -s.vat;
        }
    }
    Ok(sums)
}

/// The adjusted incoming tax invoice: only a registered (posted) one of the supplier.
fn adjusted_invoice_choices(f: FieldMeta) -> FieldMeta {
    adjusted_invoice(
        f,
        "Вхідна податкова накладна «{value}» не проведена: коригувати можна лише зареєстровану ПН",
        "Вхідну податкову накладну «{value}» отримано від іншого постачальника: оберіть ПН постачальника цього розрахунку коригування",
    )
}

/// Kinds of an incoming adjustment (the tax credit is adjusted).
pub use crate::model::codes::ADJUSTMENT_KINDS_IN;

/// The contract of an incoming adjustment: as [`adjustment_contract`], and always a purchase
/// contract (the supplier's adjustment of a purchase, п. 192.1, 198.6 ПКУ).
fn incoming_adjustment_contract(f: FieldMeta) -> FieldMeta {
    adjustment_contract(f).choice(
        ChoiceParam::values(ContractData::F.kind.name(), SUPPLIER_SIDE)
            .message(&engine::core_catalogs::contract_kind_message(SUPPLIER_SIDE)),
    )
}

// «Вхідний розрахунок коригування»: an adjustment of a supplier's tax invoice registered in ЄРПН. A
// decrease (return of goods, price reduction, refund of a prepayment — ПКУ п. 192.1) reduces the
// tax credit in the period of its registration: Dt 644 Ct 641. If line 15 of an earlier month has
// already made that decrease, the calculator `vat.line15` reverses this entry with a red storno,
// because the statement of line 15 has already booked it. An increase adds to the credit: Dt 641 Ct
// 644. `vat.invoices` (in, adjustment) gets an expense for a decrease and a receipt for an
// increase. After the document, the registered tax credit of the contract is checked against the
// first event of purchases (`vat_events` in): a decrease may not take it below the first event, an
// increase may not take it above.

/// The purchases a return to the supplier (`crate::model::sources::SUPPLIER_RETURN`) returns
/// goods of: its field «Надходження» and the document it was entered «на підставі».
pub fn returned_purchases(src: &Document) -> Result<Vec<Id>> {
    let mut sources: Vec<Id> = Vec::new();
    if let Some(r) = src.header.get_id("receipt")? {
        sources.push(r);
    }
    if let Some(b) = src.based_on
        && !sources.contains(&b)
    {
        sources.push(b);
    }
    Ok(sources)
}

/// The rows that a return to the supplier returns, by item with VAT, in the hryvnias `gross` (with
/// `vat`) of its event. These are the item rows of the return, taken as its incoming adjustment «на
/// підставі» takes them (`crate::invoices::documents::generator::rows_for_document`). A return
/// without item rows gives one part without an item. Line 15 of the VAT return matches them with
/// the rows of the tax invoices it corrects (Порядок № 1307 п. 21, 23: the adjustment of the tax
/// invoice row with the returned goods).
pub fn returned_rows(
    ctx: &dyn engine::BoundedReads,
    ret: &Document,
    gross: Amount,
    vat: Amount,
) -> Result<Vec<(Option<Id>, Amount)>> {
    let mut out: Vec<(Option<Id>, Amount)> = Vec::new();
    for r in crate::invoices::documents::generator::rows_for_document(ctx, ret, gross, vat)? {
        let item = r.read(InvoiceRow::F.item)?.map(|i| i.id());
        let part = r
            .read(InvoiceRow::F.amount)?
            .map(kernel::NetAmount::amount)
            // saturate: a blank amount in a row is zero, as the form shows it
            .unwrap_or_default()
            // saturate: a row without VAT (exempt, not an object) is zero
            + r.read(InvoiceRow::F.vat)?.unwrap_or_default();
        match out.iter_mut().find(|(i, _)| *i == item) {
            Some((_, a)) => *a += part,
            None => out.push((item, part)),
        }
    }
    // The rows of the event are reconciled with its VAT: the parts sum up to `gross`.
    let rows: Amount = out.iter().map(|(_, a)| *a).sum();
    if out.is_empty() || !rows.is_positive() {
        return Ok(vec![(None, gross)]);
    }
    if rows != gross {
        let weights: Vec<Amount> = out.iter().map(|(_, a)| *a).collect();
        for ((_, a), part) in out
            .iter_mut()
            .zip(crate::domain::sign::allocate(gross, &weights)?)
        {
            *a = part;
        }
    }
    Ok(out)
}

/// The day an incoming adjustment was registered in ЄРПН: its «Дата реєстрації», else the date of
/// the document (the default of the field, `fill`).
pub fn registered_on(doc: &Document) -> Result<Date> {
    // saturate: a blank date of the registration is the date of the document (`fill`)
    Ok(doc.header.read(H.registration_date)?.unwrap_or(doc.date))
}

/// The posted incoming adjustments of the supplier's tax invoice `invoice` dated through
/// `through`, in the order of their dates.
pub fn adjustments_of(
    ctx: &dyn PostingReads,
    invoice: &Document,
    through: Date,
) -> Result<Vec<Document>> {
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(invoice.org),
            types: Some(vec![INCOMING_ADJUSTMENT.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            to: Some(through),
            where_: vec![IncomingTaxAdjustmentHeader::K.tax_invoice.is(invoice.id)],
            ascending: true,
            ..Default::default()
        })?
        .into_iter()
        .filter(|d| !d.deletion_mark)
        .collect())
}

/// Whether there is a posted decreasing incoming adjustment dated through `through` that was drawn
/// up «на підставі» the document `source` (its «Документ-підстава коригування», a return to the
/// supplier). If so, the decrease of that return belongs to the adjustment (line 14), not to line
/// 15.
pub fn adjusted_source(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    source: &AnyDocRef,
    through: Date,
) -> Result<bool> {
    Ok(ctx
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![INCOMING_ADJUSTMENT.into()]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            to: Some(through),
            where_: vec![
                IncomingTaxAdjustmentHeader::K
                    .source_document
                    .is(source.id()),
            ],
            ..Default::default()
        })?
        .iter()
        .filter(|d| !d.deletion_mark)
        .map(is_increase)
        .collect::<Result<Vec<bool>>>()?
        .contains(&false))
}

impl IncomingTaxAdjustment {
    /// Incoming tax invoice of the purchase a supplier return refers to.
    fn invoice_for_return(
        ctx: &dyn engine::BoundedReads,
        src: &Document,
    ) -> Result<Option<Document>> {
        for source in returned_purchases(src)? {
            // Reads the registrations «на підставі» the purchase through the index of the base and
            // takes the latest one.
            for d in ctx.documents_based_on(&source)?.into_iter().rev() {
                if d.doc_type == INCOMING
                    && d.org == src.org
                    && d.status == DocStatus::Posted
                    && !d.deletion_mark
                    && !crate::invoices::documents::incoming_tax_invoice::awaits(&d)?
                {
                    return Ok(Some(d));
                }
            }
        }
        Ok(None)
    }
}

/// Fills a received decreasing adjustment «на підставі» a return to the supplier
/// (`Cap::SupplyReturn(Supplier)`, п. 192.1 ПКУ): the deal party and the contract of the return,
/// read through the core's view ([`DealView`]), the tax invoice of the purchase whose goods it
/// returns, and the amounts of its event.
impl FromBasis<ByCap<SupplyReturnSupplierDeal>> for IncomingTaxAdjustment {
    fn from_basis(
        basis: &CapSource<DealView>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let src = &basis.doc;
        let invoice = Self::invoice_for_return(ctx, src)?;
        // Copies the deal party and the contract of the base (`counterparty`, `contract`).
        if let Some(cp) = basis.view.counterparty {
            rows::set(&mut doc.header, H.counterparty, cp);
        }
        if let Some(c) = basis.view.contract {
            rows::set(&mut doc.header, H.contract, c);
        }
        rows::set(&mut doc.header, H.kind, AdjustmentKind::Decrease);
        // The date stays that of the draft: without a date, `doc.new` already gives one not earlier
        // than the base, and a date the caller gives is kept.
        rows::set(&mut doc.header, H.reason, AdjustmentReason::Return);
        rows::set(
            &mut doc.header,
            H.source_document,
            engine::typed::Link::new(src.id),
        );
        // A return under a contract in a foreign currency: the hryvnias of its event, not its
        // totals in the currency (п. 188.1, 192.1 ПКУ).
        let (gross, vat) = crate::invoices::queries::first_event::supply_in_uah(
            ctx,
            src,
            crate::invoices::queries::first_event::Direction::In,
        )?;
        *doc.rows_mut(ROWS) =
            crate::invoices::documents::generator::rows_for_document(ctx, src, gross, vat)?;
        doc.comment = format!("За документом {}", ctx.repr(&src.id.to_string())?);
        if let Some(ti) = invoice {
            rows::set(
                &mut doc.header,
                H.tax_invoice,
                engine::typed::Link::new(ti.id),
            );
        }
        Ok(taken.whole())
    }
}

/// Fills a received adjustment «на підставі» a change of the price of a receipt («Коригування
/// надходження», `Cap::SupplyPriceChange(Supplier)`, п. 192.1 ПКУ): its deal party and contract,
/// the kind according to the change (a discount is a decrease), the reason «зміна ціни», the tax
/// invoice of the receipt (its field `receipt`) and the rows of the change in hryvnias.
impl FromBasis<ByCap<SupplyPriceChangeSupplierDeal>> for IncomingTaxAdjustment {
    fn from_basis(
        basis: &CapSource<DealView>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let src = &basis.doc;
        let invoice = Self::invoice_for_return(ctx, src)?;
        if let Some(cp) = basis.view.counterparty {
            rows::set(&mut doc.header, H.counterparty, cp);
        }
        if let Some(c) = basis.view.contract {
            rows::set(&mut doc.header, H.contract, c);
        }
        // The VAT event of the change decides the kind: `PRICE_INCREASE` gives an increase,
        // anything else a decrease.
        let mut kind = AdjustmentKind::Decrease;
        for m in ctx.recorder_movements(&src.id)? {
            if m.register == VatEventRecord::CODE
                && VatEventRecord::from_movement(&m)?.event == VatEventKind::PriceIncrease
            {
                kind = AdjustmentKind::Increase;
            }
        }
        rows::set(&mut doc.header, H.kind, kind);
        rows::set(&mut doc.header, H.reason, AdjustmentReason::Price);
        rows::set(
            &mut doc.header,
            H.source_document,
            engine::typed::Link::new(src.id),
        );
        // The totals of the change are its sizes (a decrease is shown with «−» by its kind).
        let totals = engine::vat::supply::SupplyTotalsView::of(src)?;
        let (gross, vat) = (totals.total.abs(), totals.vat.abs());
        *doc.rows_mut(ROWS) =
            crate::invoices::documents::generator::rows_for_document(ctx, src, gross, vat)?;
        doc.comment = format!("За документом {}", ctx.repr(&src.id.to_string())?);
        if let Some(ti) = invoice {
            rows::set(
                &mut doc.header,
                H.tax_invoice,
                engine::typed::Link::new(ti.id),
            );
        }
        Ok(taken.whole())
    }
}

/// Fills «Вхідний розрахунок коригування» на підставі «Реєстрація вхідної податкової накладної» as
/// a decrease of its price: the supplier and the contract of the invoice, the invoice itself and
/// its rows (without the VAT and the amount with it), to be cut down to the adjusted part.
impl FromBasis<IncomingTaxInvoice> for IncomingTaxAdjustment {
    fn from_basis(
        basis: &DocDraft<IncomingTaxInvoice>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // Copies the deal party and the contract of the invoice (the same keys).
        if let Some(cp) = basis.header.counterparty {
            doc.header.write(H.counterparty, cp);
        }
        if let Some(contract) = basis.header.contract {
            doc.header.write(H.contract, contract);
        }
        doc.header.write(H.kind, AdjustmentKind::Decrease);
        // The date stays that of the draft: without a date, `doc.new` already gives one not earlier
        // than the base, and a date the caller gives is kept.
        doc.header.write(H.reason, AdjustmentReason::Price);
        // Turns each invoice row into an adjustment row, keeping only the fields of `InvoiceRow`.
        // The mark of non-current assets of the registration (`IncomingInvoiceRow`) is not a field
        // of the adjustment (its Д1 takes it from the adjusted invoice); if a marked row were
        // copied whole, `doc.new` would reject it with «невідоме поле». The VAT and the amount with
        // it are recalculated.
        let mut keys = Vec::new();
        InvoiceRow::keys(&mut keys);
        let rows: Vec<Row> = basis
            .doc
            .rows(ROWS)
            .iter()
            .map(|r| {
                let mut row = r.clone();
                row.retain(|k, _| keys.contains(&k.as_str()));
                row.unset(InvoiceRow::F.vat);
                row.unset(InvoiceRow::F.total);
                row
            })
            .collect();
        *doc.rows_mut(ROWS) = rows;
        doc.header
            .write(H.tax_invoice, engine::typed::Link::new(basis.doc.id));
        Ok(taken.whole())
    }
}

impl DocumentType for IncomingTaxAdjustment {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            INCOMING_ADJUSTMENT,
            "Вхідний розрахунок коригування",
            "Вхідні розрахунки коригування")
.total_labels(&crate::invoices::documents::rows::InvoiceTotals::LABELS).moves(&["vat.invoices"])
        .number_prefix("ВРК-")
        .hryvnia_only()
        .based_on_optional(&[INCOMING])
        .based_on_capability(SUPPLIER_RETURN)
        .based_on_capability(PRICE_CHANGE)
        // The date of an incoming document is the date on which the tax credit is reflected (up to
        // 365 days after the registration, п. 198.6 ПКУ), not the date of the supplier's document.
        // So the adjustment is checked against its tax invoice by the supplier's dates
        // (`supplierDate`, `validate`) and the registration in ЄРПН.
        .base_date(BaseDate::may_precede("the date of an incoming adjustment is the reflection of the tax credit (п. 198.6 ПКУ), not the date of the supplier's adjustment: the adjustment is checked against its invoice by the supplier's dates (`supplierDate`) and the registration"))
        // The supplier's adjustment is made «до податкової накладної» (п. 192.1 ПКУ), so it takes
        // the supplier and contract of its base, the incoming tax invoice or the return to the
        // supplier. They are read-only while the base is there.
        .base_side(
            BaseSide::header(H.counterparty)
                .fixed()
                .message("Розрахунок коригування зареєстровано на підставі «{base}», де постачальник — «{expected}»: він коригує поставку саме цього постачальника, а не «{value}»"),
        )
        .base_side(BaseSide::header(H.contract).fixed())
        .header_of::<IncomingTaxAdjustmentHeader>()
        // Semantic groups: the adjusted invoice, the kind, the reason, the supplier and the
        // contract make up the adjustment itself; the dates of receipt and of the registration in
        // ЄРПН set the period of the tax credit.
        .facet(
            "Підстава",
            &[
                H.supplier_number.name(),
                H.supplier_date.name(),
                H.source_document.name(),
            ],
        )
        .facet(
            "Податки",
            &[H.received_date.name(), H.registration_date.name()],
        )
        .tables_of::<InvoiceTables>()
        .totals_of::<InvoiceTotals>()
    }

    /// Fills the document «на підставі» a supplier return (the rows and VAT of the return against
    /// the incoming tax invoice of the returned purchase). «На підставі» an incoming tax invoice,
    /// the typed factory fills it (`FromBasis<IncomingTaxInvoice>`).
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        if let Some(ti) = doc.header.read(H.tax_invoice)?
            && let Some(src) = ctx.document_opt(&ti.id())?
        {
            for key in [H.counterparty.erased(), H.contract.erased()] {
                rows::fill_field(&src.header, &mut doc.header, key);
            }
        }
        // The dates of the registration and of the receipt are derived
        // ([`crate::invoices::documents::derived`]).
        rows::recalc_document_rows(ctx, doc)
    }

    /// Only a registered (posted) incoming tax invoice is adjusted.
    fn based_on_check(
        &self,
        ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        crate::invoices::documents::based_on::adjustment(ctx, src)
    }

    /// A decrease shows its total with «−» in the journal, as in the registry of tax invoices and
    /// in розділ А of the form.
    fn journal_sign(&self, doc: &Document) -> Result<i32> {
        // A damaged kind is the error naming it, not a decrease.
        Ok(if is_increase(doc)? { 1 } else { -1 })
    }

    fn extra_json(&self, ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Value>> {
        Ok(incoming_deadline(ctx, doc)?.map(|d| {
            json!({"erpn": {
                "deadline": d.deadline,
                "registeredAt": d.registered,
                "daysLate": d.days_late,
                "penalty": d.penalty,
                "note": d.note,
            }})
        }))
    }

    /// A decreasing adjustment registered after line 15 of an earlier period already declared the
    /// return is not shown in the VAT return again, and the document says so. This is a posting
    /// warning (it reads line 15 of the VAT return).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        number_notices(ctx, doc, "РК", out)?;
        if !doc.is_posted() || is_increase(doc)? {
            return Ok(());
        }
        let period = Period::of(doc.date);
        for r in
            crate::vat_return::queries::declaration::line15::return_credit(ctx, &doc.org, period)?
        {
            if let Some((_, _, vat)) = r.excluded.iter().find(|(id, _, _)| *id == doc.id) {
                let vat = crate::model::rates::money(*vat);
                // saturate: a row whose credit no return has reduced yet shows blank
                let reduced_in = r.reduced_in.map(|p| p.label_ua()).unwrap_or_default();
                let of = period.label_ua();
                let entry =
                    "Проводку Дт 644 Кт 641 на цю суму вже зроблено бухгалтерською довідкою";
                out.notice(if r.in_line14.contains(&doc.id) {
                    Notice::new(
                        VatNotice::IncomingDecreaseInLine14,
                        format!(
                            "Розрахунок коригування зареєстровано до подання декларації за {reduced_in}: податковий кредит на {vat} зменшує рядок 14 тієї декларації (таблиця 2.2 додатка 1, графа 3.3; пп. «б» пп. 192.1.1 ПКУ; Порядок № 21, розд. V п. 4 пп. 3), у декларацію за {of} він не включається. {entry} останнім днем місяця зменшення, тож проводку розрахунку сторновано"
                        ),
                    )
                } else {
                    Notice::new(
                        VatNotice::IncomingDecreaseInLine15,
                        format!(
                            "Податковий кредит на {vat} уже зменшено рядком 15 декларації за {reduced_in} (пп. «б» пп. 192.1.1 ПКУ): у декларацію за {of} цей розрахунок коригування не включається — ні в рядок 14, ні в додаток 1. {entry} до рядка 15 останнім днем місяця зменшення, тож проводку розрахунку сторновано"
                        ),
                    )
                });
                return Ok(());
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = IncomingTaxAdjustmentHeader::read(&doc.header)?;
        let (cp, contract) = (Some(h.counterparty), h.contract);
        let tax = Some(vat_tax_ref(ctx)?);
        let increase = match effect(doc)? {
            Effect::Increase => true,
            Effect::Decrease => false,
            // A change of the nomenclature that leaves the VAT unchanged changes no credit.
            Effect::NoChange => return Ok(MovementSet::new()),
        };
        // Takes the VAT by which the credit changes as a positive number (a change of the
        // nomenclature holds it signed).
        let vat = tax_adjustment::signed_change_of(Some(h.kind), doc.rows(ROWS))?
            .0
            .abs();
        let content = format!(
            "ПДВ: {} податкового кредиту за РК № {} від {}",
            if increase {
                "збільшення"
            } else {
                "зменшення"
            },
            h.supplier_number,
            ua_date(h.supplier_date)
        );
        let (credit, taxes) = (acc::TAX_CREDIT.with((cp, contract)), acc::TAXES.with(tax));
        let entry = if increase {
            acc::entry(taxes, credit, vat)
        } else {
            acc::entry(credit, taxes, vat)
        };
        let mut set = MovementSet::new();
        set.entry(entry.content(content));
        for m in register::movements(
            &InvoiceMovement {
                counterparty: cp,
                contract,
                direction: InvoiceDirection::In,
                kind: InvoiceKind::Adjustment,
                basis: InvoiceBasis::Other,
                positive: increase,
            },
            &credit_sums(doc, h.kind, increase)?,
        ) {
            set.movement(m);
        }
        Ok(set)
    }
}
