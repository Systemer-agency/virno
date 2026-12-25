//! The units of a shipment the advances paid for: the VIN codes and IMEI of пп. «е» п. 201.1 ПКУ
//! (from 01.01.2027) between the tax invoice on the advance and the tax invoice on the rest
//! of the shipment (варіант (в) — the expert's answer).
//!
//! The tax invoice on an advance is drawn up on the day of the money (п. 187.1, 201.1 ПКУ), when
//! the units are not known: it names none. On the day of the shipment the seller draws up an
//! adjustment to it that changes no sum — the row of the invoice with «−» and the same row with
//! the codes of the units the advance paid for (код причини 104, п. 21, 23 Порядку № 1307); the
//! tax invoice on the rest names the units no adjustment names. Which unit an advance paid for no
//! norm says: the program takes them in the order of the row of the shipment, the accountant may
//! change them (`control::rules::unit_codes` then compares the documents together with the sale).
//! A unit the advance paid for in part is in both: every tax invoice names the units of its
//! goods (a conclusion from пп. «е» п. 201.1 ПКУ, (unverified)).
//!
//! **Not confirmed by the ДПС** (no explanation names this adjustment, the
//! form has no column of the codes): the adjustment carries a notice that says so
//! ([`crate::rules::VatNotice::UnitCodesAdjustmentUnconfirmed`]). (unverified) on every new
//! redaction of z0137-16 and the first explanation of the ДПС.
//!
//! No adjustment for a tax invoice dated before the list of the core is in force (an advance of
//! 2026): the law asked no codes of it — its units stay in the tax invoice on the rest.

use engine::core_docs::OpeningBalance;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Kind, TypedRow};
use engine::vat::VatRate;
use kernel::values::unit_codes::{CodedUnit, UnitCodes};
use kernel::{Exact, GrossAmount, NetAmount};

use super::lookup::existing_for;
use super::rate_change::rest_currency_share;
use super::rows::{Plan, finish_rows_share};
use super::templates::{Template, supply_templates};
use super::{Generator, Skipped};

use crate::domain::rows::tolerance;
use crate::invoices::documents::rows::{self as doc_rows, AdjustmentRow, InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::{TaxAdjustmentHeader, groups};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::unit_codes::{codes_of, list_on, requirement_of};
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE};
use crate::invoices::queries::first_event::{ContractKey, EventKind, Step};
use crate::model::codes::{AdjustmentKind, AdjustmentReason, FirstEvent, RowReason};
use crate::model::rates::{money, ua_date};
use crate::model::sources::is_retail_report;
use crate::rules::VatRunNotice;

/// The units of a shipment between the tax invoices of its advances and of its rest.
pub(super) struct UnitSplit {
    /// The codes of the tax invoice on the rest, by the index of the template of the shipment.
    rest: Vec<UnitCodes>,
    /// The adjustments to the tax invoices on the advances.
    parts: Vec<Part>,
    /// The tax invoices on advances whose units the program cannot name, and why.
    gaps: Vec<String>,
}

/// The adjustment that names the units of one advance.
struct Part {
    invoice: Document,
    rows: Vec<PartRow>,
    /// The adjustment that names them already.
    drawn: Option<Document>,
}

/// A row of the tax invoice on an advance and the units it paid for.
struct PartRow {
    /// The current row of the tax invoice ([`groups::current_lines`]).
    line: Row,
    template: Template,
    /// The part of the row: the volume without VAT and the VAT.
    base: Amount,
    vat: Amount,
    /// The part of the quantity of the template.
    share: Exact,
}

/// The rest of every unit of a row of the shipment no document names yet, `1`: the whole unit.
struct Units {
    codes: Vec<CodedUnit>,
    left: Vec<Exact>,
    /// The price of a unit with VAT: a part of a unit under a kopeck is a rounding.
    price: Exact,
}

impl Units {
    /// Whether a part of a unit is worth a kopeck: a smaller one is a rounding of the shares.
    fn worth(&self, part: Exact) -> bool {
        part * self.price >= Exact::from(tolerance())
    }

    /// Takes `want` units in the order `order`: the codes of the units taken.
    fn take(&mut self, order: &[usize], mut want: Exact) -> Vec<CodedUnit> {
        let mut out = Vec::new();
        for &i in order {
            if !self.worth(want) {
                break;
            }
            let part = want.min_of(self.left[i]);
            if !self.worth(part) {
                continue;
            }
            self.left[i] -= part;
            want -= part;
            out.push(self.codes[i].clone());
        }
        out
    }

    /// The codes of the units no document names in full.
    fn rest(&self) -> Vec<CodedUnit> {
        self.codes
            .iter()
            .zip(&self.left)
            .filter(|(_, left)| self.worth(**left))
            .map(|(c, _)| c.clone())
            .collect()
    }
}

fn unit_codes(codes: Vec<CodedUnit>) -> Result<UnitCodes> {
    UnitCodes::of(codes).map_err(|e| Error::internal(e.to_string()))
}

/// The part of the shipment `step` the earlier payments covered: `(shipped, covered)`; `None`: no
/// shipment, or nothing of it is covered.
fn covered_of(step: &Step) -> Option<(Amount, Amount)> {
    if step.delta().is_negative() || !step.group.has(EventKind::Shipment) {
        return None;
    }
    let shipped: Amount = shipped_of(step);
    let covered = shipped - step.delta().max_of(Amount::ZERO);
    (shipped.is_positive() && covered.is_positive()).then_some((shipped, covered))
}

fn shipped_of(step: &Step) -> Amount {
    step.group
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Shipment && e.gross.is_positive())
        .map(|e| e.gross)
        .sum()
}

/// The advances the shipment `step` takes, the oldest first: the payments whose rise of the first
/// event no earlier shipment took — of its invoice for payment, then without an invoice; a
/// shipment without an invoice takes any (the keys of the first event,
/// `engine::settlements::DealKey::reach`). `(payment, the part with VAT)`.
fn taken_advances(steps: &[Step], step: &Step) -> Vec<(Id, Amount)> {
    struct Lot {
        recorder: Id,
        invoice: Option<Id>,
        gross: Amount,
    }
    fn take(lots: &mut Vec<Lot>, invoice: Option<Id>, mut want: Amount) -> Vec<(Id, Amount)> {
        let mut out: Vec<(Id, Amount)> = Vec::new();
        // A shipment of an invoice for payment takes its own advance first, then the one without an
        // invoice; a shipment without an invoice — the one without, then any.
        let passes: [&dyn Fn(&Lot) -> bool; 3] = [
            &|l: &Lot| l.invoice == invoice,
            &|l: &Lot| l.invoice.is_none(),
            &|_: &Lot| invoice.is_none(),
        ];
        for of_pass in passes {
            for l in lots.iter_mut().filter(|l| of_pass(l)) {
                let part = want.min_of(l.gross);
                if !part.is_positive() {
                    continue;
                }
                l.gross -= part;
                want -= part;
                out.push((l.recorder, part));
            }
        }
        lots.retain(|l| l.gross.is_positive());
        out
    }
    let mut lots: Vec<Lot> = Vec::new();
    for s in steps {
        let invoice = s.group.events.iter().find_map(|e| e.invoice);
        let covered = covered_of(s);
        if s.group.recorder == step.group.recorder && s.group.moment == step.group.moment {
            // saturate: a shipment no advance covers names no units of an advance
            return covered.map_or(Vec::new(), |(_, c)| take(&mut lots, invoice, c));
        }
        if let Some((_, c)) = covered {
            take(&mut lots, invoice, c);
        } else if s.delta().is_positive() && s.basis() == EventKind::Payment {
            lots.push(Lot {
                recorder: s.group.recorder,
                invoice,
                gross: s.delta(),
            });
        } else if s.delta().is_negative() {
            take(&mut lots, invoice, -s.delta());
        }
    }
    Vec::new()
}

/// The tax invoice on the advance of `payment`: of the two on taxed and exempt goods (п. 17
/// Порядку № 1307) — the one with goods whose units the list of the core names.
fn invoice_on_advance(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    payment: AnyDocRef,
) -> Result<Option<Document>> {
    let mut first = None;
    for d in existing_for(ctx, org, TAX_INVOICE, &payment)? {
        if d.header.read(TaxInvoiceHeader::F.first_event)? != Some(FirstEvent::Payment) {
            continue;
        }
        let list = list_on(ctx, d.date)?;
        for row in d.rows(ROWS) {
            if requirement_of(ctx, &list, row)?.0.required().is_some() {
                return Ok(Some(d));
            }
        }
        first.get_or_insert(d);
    }
    Ok(first)
}

/// The adjustment to `invoice` drawn up for the shipment `source` that names units, and its codes.
fn drawn_adjustment(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    source: AnyDocRef,
    invoice: &Document,
) -> Result<Option<(Document, Vec<CodedUnit>)>> {
    for d in existing_for(ctx, org, TAX_ADJUSTMENT, &source)? {
        let of_invoice = d
            .header
            .read(TaxAdjustmentHeader::F.tax_invoice)?
            .is_some_and(|l| l.id() == invoice.id);
        if !of_invoice {
            continue;
        }
        let mut codes = Vec::new();
        for row in d.rows(ROWS) {
            codes.extend(codes_of(row)?.iter().cloned());
        }
        if !codes.is_empty() {
            return Ok(Some((d, codes)));
        }
    }
    Ok(None)
}

/// The rate of the row of the tax invoice `invoice` with the item of the template `t`.
fn rate_of_item(invoice: &Document, t: &Template) -> Result<Option<VatRate>> {
    for row in invoice.rows(ROWS) {
        if row.read(InvoiceRow::F.item)?.map(|i| i.id()) == t.item {
            return row.read(InvoiceRow::F.vat_rate);
        }
    }
    Ok(None)
}

/// The units of the shipment `source` (`step`) between the tax invoices on its advances and the
/// tax invoice on its rest, `templates` — its rows. `None` — nothing to split: no advance, no goods
/// the list names.
pub(super) fn split(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: ContractKey,
    steps: &[Step],
    step: &Step,
    source: &Document,
    templates: &[Template],
) -> Result<Option<UnitSplit>> {
    let Some((shipped, covered)) = covered_of(step) else {
        return Ok(None);
    };
    let list = list_on(ctx, step.group.moment.date)?;
    let needs = |t: &Template| {
        engine::vat::unit_codes::requirement_in(&list, &t.uktzed)
            .required()
            .is_some()
    };
    if list.is_empty() || !templates.iter().any(needs) {
        return Ok(None);
    }
    // The part of the quantities the advances cover: of the contract currency, else of the hryvnias
    // (the rest is that of the tax invoice on the rest, `draft::invoice_draft_with`).
    let covered_share = match rest_currency_share(ctx, key, step, source)? {
        Some(rest) => rest.complement().value(),
        None => covered.decimal() / shipped.decimal(),
    };
    let mut gaps: Vec<String> = Vec::new();
    // The rows of the shipment without the code of every unit: told once an advance needs them.
    let mut without_codes: Vec<String> = Vec::new();
    let mut units: Vec<Option<Units>> = Vec::with_capacity(templates.len());
    for t in templates {
        let qty = t.qty.decimal();
        units.push(if !needs(t) || t.qty <= Exact::ZERO {
            None
        } else if qty == t.unit_codes.len().into() {
            Some(Units {
                codes: t.unit_codes.iter().cloned().collect(),
                left: vec![Qty::from_int(1).into(); t.unit_codes.len()],
                price: Exact::new(t.weight.decimal() / qty),
            })
        } else {
            without_codes.push(format!(
                "у рядку «{}» відвантаження одиниць з кодами: {}, а кількість — {}",
                t.description,
                t.unit_codes.len(),
                qty.normalize()
            ));
            None
        });
    }
    let weights: Vec<_> = templates.iter().map(|t| t.weight.decimal()).collect();
    let mut parts: Vec<Part> = Vec::new();
    for (payment, gross) in taken_advances(steps, step) {
        let Some(paid) = ctx.document_opt(&payment)? else {
            continue;
        };
        // The tax invoice of an advance before the list is in force names no units.
        if list_on(ctx, paid.date)?.is_empty() {
            continue;
        }
        gaps.append(&mut without_codes);
        let paid_name = ctx.repr(&payment.to_string())?;
        if paid.doc_type == OpeningBalance::CODE {
            gaps.push(format!(
                "ПН на аванс «{paid_name}» складено в попередній програмі"
            ));
            continue;
        }
        let Some(invoice) = invoice_on_advance(ctx, org, AnyDocRef(payment))? else {
            gaps.push(format!(
                "податкової накладної на аванс «{paid_name}» немає — спершу складіть її (п. 187.1 ПКУ)"
            ));
            continue;
        };
        let drawn = drawn_adjustment(ctx, org, AnyDocRef(source.id), &invoice)?;
        let ti_list = list_on(ctx, invoice.date)?;
        let (lines, _) = groups::current_lines(ctx, &invoice, None)?;
        let mut free: Vec<(Row, Amount, Amount)> = Vec::new();
        for l in lines {
            if codes_of(&l)?.is_empty() && requirement_of(ctx, &ti_list, &l)?.0.required().is_some()
            {
                let (base, vat) = (groups::row_amount(&l)?, groups::row_vat(&l)?);
                free.push((l, base, vat));
            }
        }
        let shares =
            Amount::allocate(gross, &weights).map_err(|e| Error::internal(e.to_string()))?;
        let rates = engine::vat::VatRates::on(ctx, invoice.date)?;
        let mut rows: Vec<PartRow> = Vec::new();
        for ((t, unit), want) in templates.iter().zip(units.iter_mut()).zip(&shares) {
            let Some(unit) = unit else { continue };
            // The units of this row this advance paid for.
            let count = t.qty.decimal() * covered_share * gross.decimal() / covered.decimal();
            if let Some((_, codes)) = &drawn {
                let order: Vec<usize> = codes
                    .iter()
                    .filter_map(|c| unit.codes.iter().position(|u| u.shares_code(c)))
                    .collect();
                unit.take(&order, Exact::new(count));
                continue;
            }
            let rate = VatRate::parse(&t.rate);
            let mut left = *want;
            for (line, base, vat) in free.iter_mut() {
                let whole = *base + *vat;
                if !left.is_positive()
                    || !whole.is_positive()
                    || line.read(InvoiceRow::F.vat_rate)? != rate
                    || line.read(InvoiceRow::F.item)?.map(|i| i.id()) != t.item
                {
                    continue;
                }
                // The shares of the kopecks differ by a kopeck or two from the row: the whole row.
                let part = if (whole - left).abs() <= tolerance() + tolerance() {
                    whole
                } else {
                    left.min_of(whole)
                };
                let (part_base, part_vat) = if part == whole {
                    (*base, *vat)
                } else {
                    let v = match rate {
                        Some(r) => engine::vat::advance_lots::vat_in_gross(&rates, part, r)?,
                        None => Amount::ZERO,
                    };
                    (part - v, v)
                };
                let of_row = count * part.decimal() / want.decimal();
                let order: Vec<usize> = (0..unit.codes.len()).collect();
                let codes = unit.take(&order, Exact::new(of_row));
                *base -= part_base;
                *vat -= part_vat;
                left -= part;
                if codes.is_empty() {
                    continue;
                }
                rows.push(PartRow {
                    line: line.clone(),
                    template: Template {
                        unit_codes: unit_codes(codes)?,
                        ..t.clone()
                    },
                    base: part_base,
                    vat: part_vat,
                    share: Exact::new(of_row / t.qty.decimal()),
                });
            }
            // An advance at another rate: the adjustment with the code 104 of the rate names the
            // goods shipped (`super::rate_change`).
            let other_rate = rate_of_item(&invoice, t)?.is_some_and(|r| Some(r) != rate);
            if left == *want && want.is_positive() && !other_rate {
                gaps.push(format!(
                    "ПН {} від {} на аванс не має рядка «{}» без кодів одиниць",
                    invoice.number,
                    ua_date(invoice.date),
                    t.description
                ));
            }
        }
        if drawn.is_some() || !rows.is_empty() {
            parts.push(Part {
                invoice,
                rows,
                drawn: drawn.map(|(d, _)| d),
            });
        }
    }
    let rest = templates
        .iter()
        .zip(&units)
        .map(|(t, u)| match u {
            Some(u) => unit_codes(u.rest()),
            None => Ok(t.unit_codes.clone()),
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(Some(UnitSplit { rest, parts, gaps }))
}

impl UnitSplit {
    /// The templates of the tax invoice on the rest: every row with the units no adjustment of an
    /// advance names in full.
    pub(super) fn of_rest(&self, templates: Vec<Template>) -> Vec<Template> {
        templates
            .into_iter()
            .zip(&self.rest)
            .map(|(t, codes)| Template {
                unit_codes_confirmed: t.unit_codes_confirmed && !codes.is_empty(),
                unit_codes: codes.clone(),
                ..t
            })
            .collect()
    }
}

impl Generator<'_, '_> {
    /// The adjustments that name the units of the shipment `step` its advances paid for (the
    /// module doc), one per tax invoice on an advance, dated with the shipment: the row of the
    /// invoice with «−» and the same row with the codes (код 104), no change of the sums — the
    /// seller registers it (п. 192.1 абз. 4 ПКУ, п. 26 Порядку № 1307).
    pub(super) fn advance_units(
        &mut self,
        key: ContractKey,
        step: &Step,
        steps: &[Step],
    ) -> Result<()> {
        if covered_of(step).is_none() {
            return Ok(());
        }
        let source_id = step.group.recorder;
        let Some(source) = self.ctx.document_opt(&source_id)? else {
            return Ok(());
        };
        if is_retail_report(self.ctx.app(), &source.doc_type) {
            return Ok(());
        }
        let Some(templates) = supply_templates(self.ctx, self.ctx.app(), &source)? else {
            return Ok(());
        };
        let Some(split) = split(self.ctx, &self.org, key, steps, step, &source, &templates)? else {
            return Ok(());
        };
        let name = self.ctx.read().repr(&source_id.to_string())?;
        for gap in &split.gaps {
            self.result.warnings.put(Notice::new(
                VatRunNotice::UnitCodesAdjustmentNotDrawn,
                format!(
                    "Відвантаження «{name}» зараховує аванс 2027 року або пізніший за товар, для якого податкова накладна містить VIN-код чи IMEI кожної одиниці (пп. «е» п. 201.1 ПКУ), але {gap}: розрахунок коригування, що дописує коди до ПН на аванс, не складено — складіть його вручну"
                ),
            ));
        }
        for part in split.parts {
            if let Some(d) = &part.drawn {
                self.result.skipped.push(Skipped {
                    reason: format!(
                        "Розрахунок коригування {}, що дописує VIN-код чи IMEI до ПН на аванс {}, уже складено",
                        d.number, part.invoice.number
                    ),
                    source_document: source_id,
                    doc_id: Some(d.id),
                });
                continue;
            }
            self.advance_units_of(key, step, (&source, &name), part)?;
        }
        Ok(())
    }

    fn advance_units_of(
        &mut self,
        key: ContractKey,
        step: &Step,
        (source, name): (&Document, &str),
        part: Part,
    ) -> Result<()> {
        let (r, a, h) = (InvoiceRow::F, AdjustmentRow::F, TaxAdjustmentHeader::F);
        let ti = &part.invoice;
        let mut rows: Vec<Row> = Vec::new();
        let mut named: Vec<String> = Vec::new();
        let mut total = Amount::ZERO;
        for p in part.rows {
            let gross = p.base + p.vat;
            total += gross;
            named.push(p.template.unit_codes.to_string());
            // The row of the invoice with «−» in every column (п. 23 Порядку № 1307); its codes —
            // none, as the invoice has it.
            let mut minus = Row::new();
            for f in [
                r.item.erased(),
                r.description.erased(),
                r.uktzed.erased(),
                r.unit.erased(),
                r.vat_rate.erased(),
                r.benefit_code.erased(),
            ] {
                doc_rows::copy_field(&p.line, &mut minus, f);
            }
            doc_rows::mark_taken(&mut minus);
            if let Some(l) = engine::typed::LineRef::new(p.line.get_i64(groups::LINE)?) {
                doc_rows::set(&mut minus, a.invoice_line, l);
            }
            doc_rows::set(&mut minus, r.amount, NetAmount::from_amount(-p.base));
            doc_rows::set(&mut minus, r.vat, -p.vat);
            doc_rows::set(&mut minus, r.total, GrossAmount::from_amount(-gross));
            doc_rows::set(&mut minus, a.reason_code, RowReason::Nomenclature);
            rows.push(minus);
            // The same volume with the units: the quantity of the part of the shipment at the price
            // of supply.
            let rate = p.template.rate.clone();
            let plan = Plan {
                templates: vec![Template {
                    weight: Exact::from(gross),
                    ..p.template
                }],
                shares: vec![gross],
                lines: vec![(rate, p.base, p.vat)],
            };
            for mut row in finish_rows_share(plan, Some(p.share.decimal())) {
                doc_rows::set(&mut row, a.reason_code, RowReason::Nomenclature);
                rows.push(row);
            }
        }
        let mut doc = Document::new(TAX_ADJUSTMENT, self.org, step.group.moment.date);
        doc_rows::set(
            &mut doc.header,
            h.tax_invoice,
            engine::typed::Link::new(ti.id),
        );
        doc.based_on = Some(ti.id);
        doc_rows::set(&mut doc.header, h.kind, AdjustmentKind::Nomenclature);
        doc_rows::set(&mut doc.header, h.reason, AdjustmentReason::Nomenclature);
        if let Some(cp) = key.counterparty {
            doc_rows::set(&mut doc.header, h.counterparty, engine::typed::Ref::new(cp));
        }
        if let Some(c) = key.contract {
            doc_rows::set(&mut doc.header, h.contract, engine::typed::Ref::new(c));
        }
        doc_rows::set(
            &mut doc.header,
            h.source_document,
            engine::typed::Link::new(source.id),
        );
        doc.comment = format!(
            "Сформовано за документом {name}: до ПН {} від {} на аванс ({}) дописано коди одиниць {} без зміни сум (код причини 104, п. 21, 23 Порядку № 1307)",
            ti.number,
            ua_date(ti.date),
            money(total),
            named.join(", ")
        );
        *doc.rows_mut(ROWS) = rows;
        self.save(doc)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::values::unit_codes::UnitCode;
    use rust_decimal_macros::dec;

    fn units(n: usize, price: Exact) -> Units {
        let codes = [
            "350000000000014",
            "350000000000022",
            "350000000000030",
            "350000000000048",
        ];
        Units {
            codes: codes[..n]
                .iter()
                .map(|c| CodedUnit::from(UnitCode::parse(c).unwrap()))
                .collect(),
            left: vec![Qty::from_int(1).into(); n],
            price,
        }
    }

    fn tails(codes: &[CodedUnit]) -> Vec<String> {
        codes
            .iter()
            .map(|c| c.to_string()[13..].to_string())
            .collect()
    }

    #[test]
    fn the_advance_takes_the_first_units_the_rest_the_others() {
        // 3 × 12 000,00, аванс 12 000,00 — 1 шт
        let mut u = units(3, Exact::new(dec!(12000)));
        let share = dec!(12000) / dec!(36000);
        assert_eq!(
            tails(&u.take(&[0, 1, 2], Exact::new(dec!(3) * share))),
            ["14"]
        );
        assert_eq!(tails(&u.rest()), ["22", "30"]);
    }

    #[test]
    fn a_unit_paid_for_in_part_is_in_both() {
        // 3 × 12 000,00, аванс 18 000,00 — 1,5 шт: друга одиниця і в РК, і в ПН на решту
        let mut u = units(3, Exact::new(dec!(12000)));
        assert_eq!(
            tails(&u.take(&[0, 1, 2], Exact::new(dec!(1.5)))),
            ["14", "22"]
        );
        assert_eq!(tails(&u.rest()), ["22", "30"]);
    }

    #[test]
    fn a_part_of_a_unit_under_a_kopeck_is_a_rounding() {
        // 100 000,00 за 3 шт, аванс 33 333,33: не вистачає 0,0033 грн до цілої одиниці
        let mut u = units(3, Exact::new(dec!(100000) / dec!(3)));
        let one = Exact::new(dec!(3) * dec!(33333.33) / dec!(100000));
        assert_eq!(tails(&u.take(&[0, 1, 2], one)), ["14"]);
        assert_eq!(tails(&u.rest()), ["22", "30"]);
    }

    #[test]
    fn the_units_of_a_drawn_adjustment_are_the_ones_it_names() {
        // бухгалтер назвав у РК другу одиницю замість першої
        let mut u = units(3, Exact::new(dec!(12000)));
        assert_eq!(tails(&u.take(&[1], Qty::from_int(1).into())), ["22"]);
        assert_eq!(tails(&u.rest()), ["14", "30"]);
    }
}
