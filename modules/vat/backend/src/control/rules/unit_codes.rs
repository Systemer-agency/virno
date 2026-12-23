//! `vat.invoice_unit_codes_match_source` (a hand-written rule over the state): the VIN codes and
//! IMEI of the units sold are the codes in the sale's tax invoice, and the other way round (пп. «е»
//! п. 201.1 ПКУ as amended by Закон № 5064-IX від 11.11.2026, from 01.01.2027: the tax invoice on a
//! supply names the VIN code / the IMEI of every unit supplied). The generator copies the codes of
//! the sale rows (`unitCodes`) into the tax invoice rows; the rule breaks if a code is later typed
//! over in the tax invoice, or if the codes of a sale change after its tax invoice.
//!
//! Judged: a posted tax invoice of the organization whose date has the core list
//! `vat_unit_code_goods` in force and whose first-event document (`sourceDocument`) states codes in
//! its rows. Its codes match those of the sale either as drawn up or after its posted adjustments
//! (a decrease takes out the codes of its rows, an increase adds them): a return leaves the sale as
//! it was, while a change to the sale changes both. A tax invoice on a prepayment (its source is a
//! payment, without codes) is not judged against a source. A decrease of any tax invoice names only
//! codes the invoice has (after the adjustments before it).

use std::collections::BTreeSet;

use engine::prelude::*;
use engine::typed::TypedRow;
use engine::{
    Area, Basis, CheckCtx, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use kernel::values::unit_codes::UnitCode;

use super::state::bounds_of;
use crate::invoices::documents::rows::{InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::unit_codes::{codes_of, list_of};
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE, adjustments_of};
use crate::invoices::registers::erpn::simulator::issued_documents;
use crate::model::codes::AdjustmentKind;
use crate::model::rates::ua_date;

pub const CODE: &str = "vat.invoice_unit_codes_match_source";

const PKU: &str = "Податковий кодекс України";

/// The codes from the rows of every table of a document (the field `unitCodes`; a malformed value
/// counts as none, since it is reported as an error of its field).
fn source_codes(doc: &Document) -> Result<BTreeSet<UnitCode>> {
    let mut out = BTreeSet::new();
    for row in doc.tables.values().flatten() {
        if let Some(codes) = row.read(InvoiceRow::F.unit_codes)? {
            out.extend(codes.iter().cloned());
        }
    }
    Ok(out)
}

/// The codes of the rows of a tax invoice.
fn invoice_codes(doc: &Document) -> Result<BTreeSet<UnitCode>> {
    let mut out = BTreeSet::new();
    for row in doc.rows(ROWS) {
        out.extend(codes_of(row)?.iter().cloned());
    }
    Ok(out)
}

/// A decrease that names codes the invoice does not have (after the adjustments before it): the
/// adjustment and those codes.
type Stray = (Document, Vec<UnitCode>);

/// The codes of the tax invoice after its posted adjustments: a decrease takes out the codes of its
/// rows (the units returned or gone), an increase adds them, and a correction without a change of
/// the sum names no other units. Also returns the decreases that name codes the invoice does not
/// have: a unit the invoice never named cannot leave it.
fn codes_after_adjustments(
    ctx: &CheckCtx<'_>,
    invoice: &Document,
    mut codes: BTreeSet<UnitCode>,
) -> Result<(BTreeSet<UnitCode>, Vec<Stray>)> {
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
            for c in codes_of(row)?.iter() {
                if sign < 0 {
                    if !codes.remove(c) {
                        foreign.push(c.clone());
                    }
                } else if sign > 0 {
                    codes.insert(c.clone());
                }
            }
        }
        if !foreign.is_empty() {
            stray.push((adj, foreign));
        }
    }
    Ok((codes, stray))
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
            if d.doc_type != TAX_INVOICE || !d.is_posted() {
                continue;
            }
            if list_of(&ctx.read, &d)?.is_empty() {
                continue;
            }
            let actual = invoice_codes(&d)?;
            let (after, stray) = codes_after_adjustments(ctx, &d, actual.clone())?;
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
            let expected = source_codes(&source)?;
            if expected.is_empty() {
                continue;
            }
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
                .cause("VIN-код чи IMEI у ПН виправлено вручну або змінено в реалізації після складання ПН: ПН не описує ті одиниці, які постачено (пп. «е» п. 201.1 ПКУ)")
                .fix("Виправте VIN-коди / IMEI у рядку реалізації або ПН так, щоб вони збігалися; ПН, зареєстровану в ЄРПН, виправляє розрахунок коригування")
                .link(Link::Document { id: d.id }),
            );
        }
        Ok(())
    }
}
