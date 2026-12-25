//! `vat.invoice_unit_codes_match_source` (a hand-written rule over the state): the VIN codes and
//! IMEI of the units sold are the codes in the sale's tax invoice, and the other way round (пп. «е»
//! п. 201.1 ПКУ as amended by Закон № 5064-IX від 11.11.2026, from 01.01.2027: the tax invoice on a
//! supply names the VIN code / the IMEI of every unit supplied). The generator copies the codes of
//! the sale rows (`unitCodes`) into the tax invoice rows; the rule breaks if a code is later typed
//! over in the tax invoice, or if the codes of a sale change after its tax invoice.
//!
//! Judged: a posted tax invoice of the organization whose date has the list of the core
//! `vat_unit_code_goods` in force and whose document of the first event (`sourceDocument`) states
//! codes in its rows. Its codes match those of the sale as drawn up, or after its posted
//! adjustments (a decrease takes out the codes of its rows, an increase adds them): a return
//! leaves the sale as it was, a changed sale changes it too. The units the advances of the sale
//! paid for are named by the adjustments of the tax invoices on those advances (code 104,
//! `sourceDocument` — the sale): they count with those of its tax invoice, and such an adjustment
//! names units of the sale only. A tax invoice on a prepayment (its source is a payment, without
//! codes) is not judged against a source. A tax invoice under the daily totals names the units of
//! all its Z-reports less those returned the same day. A decrease of any tax invoice names only codes the
//! invoice has (after the adjustments before it).

use std::collections::BTreeSet;

use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{
    Area, Basis, CheckCtx, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use kernel::values::unit_codes::{CodedUnit, UnitCode};

use super::state::bounds_of;
use crate::invoices::documents::rows::{InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::unit_codes::{codes_of, list_of, names_units};
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE, adjustments_of};
use crate::invoices::registers::erpn::simulator::issued_documents;
use crate::model::codes::AdjustmentKind;
use crate::model::rates::ua_date;
use crate::model::reasons::ReasonType;

pub const CODE: &str = "vat.invoice_unit_codes_match_source";

const PKU: &str = "Податковий кодекс України";

/// The codes from the rows of every table of a document (the field `unitCodes`; a malformed value
/// counts as none, since it is reported as an error of its field).
fn source_codes(doc: &Document) -> Result<BTreeSet<UnitCode>> {
    let mut out = BTreeSet::new();
    for row in doc.tables.values().flatten() {
        if let Some(codes) = row.read(InvoiceRow::F.unit_codes)? {
            out.extend(codes.codes().cloned());
        }
    }
    Ok(out)
}

/// The codes a tax invoice under the daily totals names (type 11, п. 14 Порядку № 1307): of the
/// units its Z-reports sold on its day and did not take back the same day — the lines the generator
/// draws it up from (`engine::vat::supply`).
fn day_codes(ctx: &CheckCtx<'_>, invoice: &Document) -> Result<BTreeSet<UnitCode>> {
    use engine::vat::supply::{LineChange, supply_lines};
    let mut units = Vec::new();
    let reports = invoice.header.read(TaxInvoiceHeader::F.source_documents)?;
    for link in reports.into_iter().flatten() {
        let Some(report) = ctx.read.document_opt(&link.id())? else {
            continue;
        };
        let Some(lines) = supply_lines(ctx.read.app(), &ctx.read, &report) else {
            continue;
        };
        for l in lines? {
            // saturate: a line without its own date is of the date of its document
            if l.change == LineChange::Supply && l.date.unwrap_or(report.date) == invoice.date {
                units.push((l.unit_codes, l.returned_codes));
            }
        }
    }
    let sold =
        engine::vat::supply::units_of_day(units.iter().map(|(sold, returned)| (sold, returned)));
    Ok(sold.codes().cloned().collect())
}

/// The codes of the rows of a tax invoice.
fn invoice_codes(doc: &Document) -> Result<BTreeSet<UnitCode>> {
    let mut out = BTreeSet::new();
    for row in doc.rows(ROWS) {
        out.extend(codes_of(row)?.codes().cloned());
    }
    Ok(out)
}

/// A decrease that names codes the invoice does not have (after the adjustments before it): the
/// adjustment and those codes.
type Stray = (Document, Vec<UnitCode>);

/// The codes of the tax invoice after its posted adjustments: a decrease takes out the codes of its
/// rows (the units returned or gone), an increase adds them, and a correction without a change of
/// the sum names no other units. A phone named by one of its IMEI leaves with all of them. Also
/// returns the decreases that name codes the invoice does not have: a unit the invoice never named
/// cannot leave it.
fn codes_after_adjustments(
    ctx: &CheckCtx<'_>,
    invoice: &Document,
) -> Result<(BTreeSet<UnitCode>, Vec<Stray>)> {
    let mut units: Vec<CodedUnit> = Vec::new();
    for row in invoice.rows(ROWS) {
        units.extend(codes_of(row)?.iter().cloned());
    }
    let mut stray = Vec::new();
    for adj in adjustments_of(&ctx.read, &invoice.id, None)? {
        if adj.doc_type != TAX_ADJUSTMENT || !adj.is_posted() {
            continue;
        }
        let kind = adj.header.read(TaxAdjustmentHeader::F.kind)?;
        let mut foreign = Vec::new();
        for row in adj.rows(ROWS) {
            // Which units a row takes out or adds depends on the adjustment kind and, for a change
            // of nomenclature, on the sign of the row (the row of the invoice with «−», the new
            // rows with «+»).
            let sign = match kind {
                Some(AdjustmentKind::Nomenclature) => {
                    if crate::invoices::documents::rows::row_amount(row)?.is_negative() {
                        -1
                    } else {
                        1
                    }
                }
                Some(AdjustmentKind::Decrease) => -1,
                Some(AdjustmentKind::Increase) => 1,
                Some(AdjustmentKind::NoChange) | None => 0,
            };
            for u in codes_of(row)?.iter() {
                if sign < 0 {
                    let named = units.iter().position(|x| x.shares_code(u));
                    let gone = named.map(|at| units.remove(at));
                    foreign.extend(
                        u.codes()
                            .filter(|c| !gone.iter().any(|g| g.codes().any(|x| x == *c)))
                            .cloned(),
                    );
                } else if sign > 0 {
                    units.push(u.clone());
                }
            }
        }
        if !foreign.is_empty() {
            stray.push((adj, foreign));
        }
    }
    let codes = units.iter().flat_map(CodedUnit::codes).cloned().collect();
    Ok((codes, stray))
}

/// The codes the posted adjustments of the tax invoices on the advances of `source` name.
fn named_on_advances(ctx: &CheckCtx<'_>, source: &Document) -> Result<BTreeSet<UnitCode>> {
    let mut out = BTreeSet::new();
    for adj in ctx.read.documents_referring(
        &source.id,
        TAX_ADJUSTMENT,
        TaxAdjustmentHeader::F.source_document.name(),
    )? {
        if adj.is_posted() && names_units(&adj)? {
            out.extend(invoice_codes(&adj)?);
        }
    }
    Ok(out)
}

/// An adjustment that names units of an advance the shipment it is drawn up for does not state.
fn foreign_units(ctx: &CheckCtx<'_>, org: &Id, adj: &Document) -> Result<Option<Finding>> {
    if !names_units(adj)? {
        return Ok(None);
    }
    let Some(source) = adj.header.read(TaxAdjustmentHeader::F.source_document)? else {
        return Ok(None);
    };
    let Some(source) = ctx.read.document_opt(&source.id())? else {
        return Ok(None);
    };
    let expected = source_codes(&source)?;
    let named = invoice_codes(adj)?;
    let extra: Vec<&UnitCode> = named.difference(&expected).collect();
    if expected.is_empty() || extra.is_empty() {
        return Ok(None);
    }
    let source_title = ctx
        .read
        .document_title(&source.id)?
        .unwrap_or_else(|| source.number.clone());
    Ok(Some(
        Finding::new(format!(
            "Розрахунок коригування {} від {}: є коди, яких у документі «{source_title}» немає: {}",
            adj.number,
            ua_date(adj.date),
            joined(extra.into_iter())
        ))
        .org(*org)
        .document(adj.id)
        .at(adj.date)
        .field(InvoiceRow::F.unit_codes.name())
        .cause("Розрахунок коригування дописує до ПН на аванс одиницю, якої за цим відвантаженням не постачали (пп. «е» п. 201.1 ПКУ)")
        .fix("Зазначте в розрахунку коригування VIN-коди / IMEI одиниць з рядка відвантаження")
        .link(Link::Document { id: adj.id }),
    ))
}

fn joined<'a>(codes: impl Iterator<Item = &'a UnitCode>) -> String {
    codes.map(UnitCode::as_str).collect::<Vec<_>>().join(", ")
}

pub struct InvoiceUnitCodesMatchSource;

impl Invariant for InvoiceUnitCodesMatchSource {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "VIN-коди й IMEI податкової накладної — ті самі, що в документі постачання"
    }

    fn norm(&self) -> &str {
        "ПКУ пп. «е» п. 201.1 (ред. Закону № 5064-IX, з 01.01.2027): у ПН — VIN-код транспортного засобу та IMEI кожної одиниці телефонів"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(PKU, "пп. «е» п. 201.1", 2027, 1, 1))
            .area("vat")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.22.0")
            .cost(engine::Cost::PerOrgPeriod)
            .legal_paths(&[TAX_INVOICE])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let (from, to) = bounds_of(area);
        for d in issued_documents(&ctx.read, org, from, to)? {
            if !d.is_posted() {
                continue;
            }
            if d.doc_type != TAX_INVOICE {
                out.extend(foreign_units(ctx, org, &d)?);
                continue;
            }
            if list_of(&ctx.read, &d)?.is_empty() {
                continue;
            }
            let actual = invoice_codes(&d)?;
            let (after, stray) = codes_after_adjustments(ctx, &d)?;
            for (adj, codes) in stray {
                out.push(
                    Finding::new(format!(
                        "Розрахунок коригування {} від {}: коди, яких немає в рядках податкової накладної {} від {}: {}",
                        adj.number,
                        ua_date(adj.date),
                        d.number,
                        ua_date(d.date),
                        joined(codes.iter())
                    ))
                    .org(*org)
                    .document(d.id)
                    .at(adj.date)
                    .field(InvoiceRow::F.unit_codes.name())
                    .cause("РК на зменшення називає одиницю, якої ПН не містить: коригується лише постачання, описане в ПН (п. 192.1 ПКУ, пп. «е» п. 201.1 ПКУ)")
                    .fix("Зазначте в рядку РК VIN-коди / IMEI одиниць з рядка податкової накладної, яких стосується коригування")
                    .link(Link::Document { id: adj.id }),
                );
            }
            let Some(source) = d.header.read(TaxInvoiceHeader::F.source_document)? else {
                continue;
            };
            let Some(source) = ctx.read.document_opt(&source.id())? else {
                continue;
            };
            let reason = d.header.read(TaxInvoiceHeader::F.reason_type)?;
            let expected = if reason == Some(ReasonType::DailyTotals) {
                day_codes(ctx, &d)?
            } else {
                source_codes(&source)?
            };
            if expected.is_empty() {
                continue;
            }
            // The units the advances paid for: in the adjustments of their tax invoices.
            let named = named_on_advances(ctx, &source)?;
            let actual: BTreeSet<UnitCode> = actual.union(&named).cloned().collect();
            let after: BTreeSet<UnitCode> = after.union(&named).cloned().collect();
            // A return leaves the sale as it was and adjusts the invoice, while a changed sale and
            // its adjustment change both. Either way, one of the two states matches the sale.
            if actual == expected || after == expected {
                continue;
            }
            let missing: Vec<&UnitCode> = expected.difference(&actual).collect();
            let extra: Vec<&UnitCode> = actual.difference(&expected).collect();
            if missing.is_empty() && extra.is_empty() {
                continue;
            }
            let source_title = ctx
                .read
                .document_title(&source.id)?
                .unwrap_or_else(|| source.number.clone());
            let mut parts = Vec::new();
            if !missing.is_empty() {
                parts.push(format!(
                    "немає кодів документа «{source_title}»: {}",
                    joined(missing.iter().copied())
                ));
            }
            if !extra.is_empty() {
                parts.push(format!(
                    "є коди, яких у документі «{source_title}» немає: {}",
                    joined(extra.iter().copied())
                ));
            }
            out.push(
                Finding::new(format!(
                    "Податкова накладна {} від {}: {}",
                    d.number,
                    ua_date(d.date),
                    parts.join("; ")
                ))
                .org(*org)
                .document(d.id)
                .at(d.date)
                .field(InvoiceRow::F.unit_codes.name())
                .cause("VIN-код чи IMEI у ПН виправлено вручну або змінено в реалізації після складання ПН, або одиниці, оплачені авансом, не дописано до ПН на аванс: ПН не описує ті одиниці, які постачено (пп. «е» п. 201.1 ПКУ)")
                .fix("Виправте VIN-коди / IMEI у рядку реалізації або ПН так, щоб вони збігалися; ПН, зареєстровану в ЄРПН, виправляє розрахунок коригування. Коди одиниць, оплачених авансом, дописує до ПН на аванс розрахунок коригування — «Сформувати ПН»")
                .link(Link::Document { id: d.id }),
            );
        }
        Ok(())
    }
}
