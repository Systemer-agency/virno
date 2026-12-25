//! Reads of the generator: the documents already made for a source, the tax invoices a decrease
//! is distributed over, the reason type of a generated invoice.

use chrono::NaiveDate;
use engine::caps::Cap;
use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Kind, TypedRow};
use engine::vat::VatRate;

use super::templates::templates_of;

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{InvoiceRow, InvoiceTotals, ROWS};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::queries::first_event::{ContractKey, SpecialKind};
use crate::model::codes::Consolidated;
use crate::model::reasons::ReasonType;

/// The header of a tax invoice.
const H: <TaxInvoiceHeader as engine::typed::FieldSet>::Ids = TaxInvoiceHeader::F;

/// The non-deleted documents of a type created for a source document (through `sourceDocument`, or
/// one of the `sourceDocuments` of a grouped invoice), posted or not, in book order. They are read
/// through the link index (`documents_referring`), so the number of the organization's tax
/// documents does not matter.
pub(crate) fn existing_for(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    doc_type: &str,
    source: &AnyDocRef,
) -> Result<Vec<Document>> {
    let source = &source.id();
    let mut out = ctx.documents_referring(source, doc_type, H.source_document.name())?;
    for d in ctx.documents_referring(source, doc_type, H.source_documents.name())? {
        if !out.iter().any(|o| o.id == d.id) {
            out.push(d);
        }
    }
    out.retain(|d| d.org == *org);
    out.sort_by_key(|d| (d.date, d.seq));
    Ok(out)
}

/// The tax invoices of the daily totals of `day` that are not posted yet: a run keeps one as a
/// draft while the codes of its units are missing. A return of that day's goods adjusts this
/// invoice, not the posted one of another day (п. 192.1 ПКУ). Found through the Z-reports with the
/// checks of the day: of the day itself, and of the next one for a night shift.
pub(super) fn daily_drafts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    day: NaiveDate,
) -> Result<Vec<Id>> {
    let mut out = Vec::new();
    for report in ctx.app().documents_with(Cap::RetailDailyReport) {
        for z in ctx.documents_of_period(org, &report, day, kernel::dates::next_day(day))? {
            for d in existing_for(ctx, org, TAX_INVOICE, &AnyDocRef(z.id))? {
                if d.date == day && !d.is_posted() && !out.contains(&d.id) {
                    out.push(d.id);
                }
            }
        }
    }
    Ok(out)
}

/// The source documents of all non-deleted tax invoices (the `sourceDocument` and `sourceDocuments`
/// of each): a source is in the set exactly when [`existing_for`] finds tax invoices for it. A
/// check over many sources can thus read the tax invoices once; otherwise
/// `vat.retail_daily_invoice` would read every tax invoice twice per Z-report: 150 readings when a
/// retail database is re-closed.
pub(crate) fn tax_invoice_sources(
    ctx: &dyn PostingReads,
    org: &Id,
) -> Result<std::collections::HashSet<Id>> {
    let mut out = std::collections::HashSet::new();
    for d in ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![TAX_INVOICE.into()]),
        include_deleted: Some(false),
        ..Default::default()
    })? {
        let h = <TaxInvoiceHeader as engine::typed::FieldSet>::read_draft(&d.header).strict()?;
        out.extend(h.source_document.map(|r| r.id()));
        out.extend(h.source_documents.iter().flatten().map(|r| r.id()));
    }
    Ok(out)
}

/// Reason type of the tax invoice made for an event of a special kind (Порядок № 1307,
/// `DGPNtypr`): 15 for the minimum base of п. 188.1 ПКУ, 13 for the conditional supply of
/// пп. «г» п. 198.5 ПКУ, 08 for the use in supplies that are not an object (пп. «а»), 09 for the
/// use in exempt supplies (пп. «б»). The partial use of ст. 199 has two — 08 and 09, by the kind of
/// the untaxed supplies ([`super::partial::parts_of`]); here is the one of its part that is not of
/// exempt supplies.
pub(crate) fn special_reason(kind: SpecialKind) -> ReasonType {
    match kind {
        SpecialKind::MinBase => ReasonType::MinBase,
        SpecialKind::Conditional => ReasonType::NonBusinessUse,
        SpecialKind::ExemptUse => ReasonType::ExemptSupplies,
        SpecialKind::AssetLiquidation => ReasonType::AssetLiquidation,
        SpecialKind::NotObjectUse | SpecialKind::PartialUse => ReasonType::NotObjectSupplies,
    }
}

/// Code of the consolidated tax invoice of a special kind (Порядок № 1307, п. 11): 2 for the
/// partial use of ст. 199 ПКУ, 1 for п. 198.5 ПКУ.
pub(super) fn special_consolidated(kind: SpecialKind) -> Consolidated {
    match kind {
        SpecialKind::PartialUse => Consolidated::PartialUse,
        SpecialKind::MinBase
        | SpecialKind::Conditional
        | SpecialKind::ExemptUse
        | SpecialKind::AssetLiquidation
        | SpecialKind::NotObjectUse => Consolidated::NonBusiness,
    }
}

/// The `items` that `keep` accepts, in order. If the predicate cannot read a stored value (a
/// damaged database), the result is that error; the item is not silently dropped.
pub(crate) fn kept<T>(
    items: impl IntoIterator<Item = T>,
    mut keep: impl FnMut(&T) -> Result<bool>,
) -> Result<Vec<T>> {
    let mut out = Vec::new();
    for item in items {
        if keep(&item)? {
            out.push(item);
        }
    }
    Ok(out)
}

/// The total with VAT of a tax document of the module (zero if blank; a malformed stored total is
/// an error naming the field).
pub(super) fn total_of(d: &Document) -> Result<Amount> {
    Ok(d.totals
        .read(InvoiceTotals::F.total)?
        // saturate: a blank document total is zero, as the form shows it
        .unwrap_or(Amount::ZERO))
}

/// The reason type of a tax invoice (`None` if blank; a malformed stored type is an error naming
/// the field).
pub(super) fn reason_of(d: &Document) -> Result<Option<ReasonType>> {
    d.header.read(H.reason_type)
}

/// The source document of a tax invoice or an adjustment of the generator (a malformed stored
/// reference is an error naming the field).
pub(super) fn source_of(d: &Document) -> Result<Option<Id>> {
    Ok(d.header.read(H.source_document)?.map(|s| s.id()))
}

/// Tax invoices of the special reason already made for a source document; for the partial use of
/// ст. 199 ПКУ — of both its types, 08 and 09 with the code 2.
pub(crate) fn special_invoices_for(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    kind: SpecialKind,
    source: &AnyDocRef,
) -> Result<Vec<Document>> {
    let reason = special_reason(kind);
    let consolidated = special_consolidated(kind);
    kept(existing_for(ctx, org, TAX_INVOICE, source)?, |d| {
        let of = reason_of(d)?;
        let code = d.header.read(H.consolidated)?;
        Ok(match kind {
            SpecialKind::PartialUse => {
                code == Some(consolidated)
                    && matches!(
                        of,
                        Some(ReasonType::NotObjectSupplies | ReasonType::ExemptSupplies)
                    )
            }
            SpecialKind::NotObjectUse => of == Some(reason) && code == Some(consolidated),
            // The type 09 of ст. 199 (code 2) is not the one of пп. «б» п. 198.5.
            SpecialKind::ExemptUse => of == Some(reason) && code != Some(Consolidated::PartialUse),
            SpecialKind::MinBase | SpecialKind::Conditional | SpecialKind::AssetLiquidation => {
                of == Some(reason)
            }
        })
    })
}

/// Those of [`special_invoices_for`] that cover the liabilities of `period`. The liabilities of one
/// document may fall in several months: the parts of the credit of an incoming tax invoice on the
/// dates of the first event, the goods of one use whose credit was pending, the
/// price of goods issued beyond the stock, known from a later receipt. Each month has a
/// tax invoice of its own; a consolidated one is drawn up not later than the last day of the month
/// (п. 198.5, 199.1 ПКУ, Порядок № 1307 п. 11). A liquidation is one event.
pub(crate) fn special_invoices_of_month(
    ctx: &dyn engine::PostingReads,
    org: &Id,
    kind: SpecialKind,
    source: &AnyDocRef,
    period: Period,
) -> Result<Vec<Document>> {
    kept(special_invoices_for(ctx, org, kind, source)?, |d| {
        Ok(match kind {
            SpecialKind::MinBase
            | SpecialKind::Conditional
            | SpecialKind::NotObjectUse
            | SpecialKind::PartialUse
            | SpecialKind::ExemptUse => period.contains(d.date),
            SpecialKind::AssetLiquidation => true,
        })
    })
}

/// The posted documents of the type `doc_type` for a contract key, found by the key of the register
/// `vat.invoices` (its first dimension is the counterparty), in book order. A key without a
/// counterparty has none.
pub(crate) fn posted_of_contract(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: ContractKey,
    doc_type: &str,
) -> Result<Vec<Document>> {
    let Some(cp) = key.counterparty else {
        return Ok(Vec::new());
    };
    let k = match key.contract {
        Some(c) => RegKey::of(cp).eq("contract", c),
        None => RegKey::of(cp).is_null("contract"),
    };
    let mut seen: Vec<Id> = Vec::new();
    let mut out = Vec::new();
    for m in ctx.key_movements("vat.invoices", org, &k, None, None)? {
        if seen.contains(&m.recorder_id) {
            continue;
        }
        seen.push(m.recorder_id);
        if let Some(d) = ctx.document_opt(&m.recorder_id)?
            && d.doc_type == doc_type
            && d.is_posted()
            && !d.deletion_mark
        {
            out.push(d);
        }
    }
    out.sort_by_key(|d| (d.date, d.seq));
    Ok(out)
}

/// Documents a return or refund refers to: its `sale` (customer return), `basedOn`, and the
/// documents those were based on.
pub(super) fn related_sources(
    ctx: &dyn engine::BoundedReads,
    source: &Document,
) -> Result<Vec<Id>> {
    let mut direct: Vec<Id> = Vec::new();
    if let Some(sale) = source.header.get_id("sale")? {
        direct.push(sale);
    }
    if let Some(b) = source.based_on {
        direct.push(b);
    }
    let mut out = direct.clone();
    for id in direct {
        if let Some(doc) = ctx.document_opt(&id)?
            && let Some(b) = doc.based_on
        {
            out.push(b);
        }
    }
    out.dedup();
    Ok(out)
}

/// Tax invoices a decrease is distributed over, in order: the invoices of the original supply
/// (see [`related_sources`]), then the other invoices of the contract, latest first. Posted
/// invoices take part, and so do drafts created in the same generation run (`drafts`) and
/// drafts issued for the original supply: the adjustment is posted after them.
pub(super) fn invoices_for_decrease(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: ContractKey,
    source: &Document,
    date: NaiveDate,
    drafts: &[Id],
) -> Result<Vec<Document>> {
    let related = related_sources(ctx, source)?;
    let is_related_doc = |ti: &Document| -> Result<bool> {
        Ok(source_of(ti)?.is_some_and(|s| related.contains(&s))
            || ti.based_on.is_some_and(|b| related.contains(&b)))
    };
    // Collects the invoices of the contract that a decrease may adjust (posted, drafts of this
    // pass, or made for a related source), each read by a key: the posted ones by the key of
    // `vat.invoices`, the drafts by their ids, the related ones by the link index.
    let mut found: Vec<Document> = posted_of_contract(ctx, org, key, TAX_INVOICE)?;
    for id in drafts {
        if let Some(d) = ctx.document_opt(id)? {
            found.push(d);
        }
    }
    for r in &related {
        found.extend(existing_for(ctx, org, TAX_INVOICE, &AnyDocRef(*r))?);
    }
    let mut of_contract: Vec<Document> = Vec::new();
    for d in found {
        let same_key = d.header.read(H.counterparty)?.map(|r| r.id()) == key.counterparty
            && d.header.read(H.contract)?.map(|r| r.id()) == key.contract;
        if d.doc_type == TAX_INVOICE
            && !d.deletion_mark
            && d.org == *org
            && d.date <= date
            && same_key
            && !of_contract.iter().any(|o| o.id == d.id)
        {
            of_contract.push(d);
        }
    }
    let mut related_ids: Vec<Id> = Vec::new();
    for ti in &of_contract {
        if is_related_doc(ti)? {
            related_ids.push(ti.id);
        }
    }
    let is_related = |ti: &Document| related_ids.contains(&ti.id);
    let mut invoices: Vec<Document> = kept(of_contract, |ti| {
        Ok(
            (ti.is_posted() || drafts.contains(&ti.id) || is_related(ti))
            // An invoice of type 15 is not a first-event invoice: a decrease of the supply does not
            // adjust the minimum base difference (п. 188.1 ПКУ).
            && reason_of(ti)? != Some(ReasonType::MinBase),
        )
    })?;
    decrease_order(&mut invoices, is_related, Document::moment);
    Ok(invoices)
}

/// The order in which a decrease of a supply (a return of goods, a refund) takes the tax invoices
/// of its contract, each up to what is left of it: first the invoices of the returned supply
/// (`related`), then the other invoices of the contract; within each group the latest first
/// (`recency`: larger is later). Both sides follow this one rule, the seller's adjustments of the
/// generator ([`invoices_for_decrease`]) and line 15 of the buyer's VAT return, графа 3.1 of table
/// 2.2 of Д1 (`vat_return::queries::declaration::line15::corrected_invoices`), so that a seller and
/// a buyer who both keep their books in the program name the same tax invoice.
///
/// Тимчасово — (unverified). Порядок № 1307 п. 21, 23 require adjusting the invoice whose rows hold
/// the returned goods, within its rows; no norm gives the order between two invoices that both hold
/// them (розд. 3 п. 3).
pub(crate) fn decrease_order<T, K: Ord>(
    items: &mut [T],
    related: impl Fn(&T) -> bool,
    recency: impl Fn(&T) -> K,
) {
    items.sort_by(|a, b| {
        related(b)
            .cmp(&related(a))
            .then_with(|| recency(b).cmp(&recency(a)))
    });
}

/// The reason type of a generated tax invoice that is not an export of goods: none for a VAT payer,
/// 02 for a resident non-payer (п. 8 Порядку № 1307). A nonresident gets none here, because the tax
/// invoice fills its type from its rows: 02 for goods handed over in Ukraine, 21 for services with
/// the place of supply in Ukraine (`based_on::auto_reason_type`, the split of `nonresident`).
///
/// The counterparty's status is the one on `date`, the date of the tax invoice.
pub(super) fn reason_type_for(
    ctx: &dyn engine::BoundedReads,
    counterparty: Option<Id>,
    date: chrono::NaiveDate,
) -> Result<Option<ReasonType>> {
    let Some(cp) = counterparty else {
        return Ok(Some(ReasonType::NonPayer));
    };
    let item = ctx.catalog_item_of(Counterparty::CODE, &cp)?;
    if engine::vat::counterparty_vat_payer_on(&item.data, date)?
        || item.data.read(CounterpartyData::F.kind)? == Some(CounterpartyKind::Nonresident)
    {
        Ok(None)
    } else {
        Ok(Some(ReasonType::NonPayer))
    }
}

pub(super) fn contract_name(ctx: &dyn engine::BoundedReads, key: ContractKey) -> Result<String> {
    Ok(match key.contract {
        Some(c) => format!("договором «{}»", ctx.repr(&c.to_string())?),
        None => match key.counterparty {
            Some(cp) => format!("контрагентом «{}»", ctx.repr(&cp.to_string())?),
            None => "контрагентом без договору".to_string(),
        },
    })
}

/// The first-event tax invoices of a source document, excluding the type 15 invoices of the minimum
/// base (п. 188.1 ПКУ).
pub(super) fn first_event_invoices(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    source: &AnyDocRef,
) -> Result<Vec<Document>> {
    kept(existing_for(ctx, org, TAX_INVOICE, source)?, |d| {
        Ok(reason_of(d)? != Some(ReasonType::MinBase))
    })
}

/// Whether a document has rows exempt from VAT and rows taxed: its supplies need two tax
/// invoices (п. 17 Порядку № 1307).
pub(crate) fn has_mixed_exempt_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<bool> {
    let t = templates_of(ctx, doc, "20")?;
    Ok(t.iter().any(|t| t.rate == "EXEMPT") && t.iter().any(|t| t.rate != "EXEMPT"))
}

/// Whether the exempt part of a mixed document still has no tax invoice: its invoices exist
/// and none of them has exempt rows.
pub(crate) fn exempt_part_pending(ctx: &dyn engine::BoundedReads, src: &Document) -> Result<bool> {
    let existing = first_event_invoices(ctx, &src.org, &AnyDocRef(src.id))?;
    let mut none_exempt = true;
    for r in existing.iter().flat_map(|d| d.rows(ROWS)) {
        if r.read(InvoiceRow::F.vat_rate)? == Some(VatRate::Exempt) {
            none_exempt = false;
            break;
        }
    }
    Ok(!existing.is_empty() && none_exempt && has_mixed_exempt_rows(ctx, src)?)
}
