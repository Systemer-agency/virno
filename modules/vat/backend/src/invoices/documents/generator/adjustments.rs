//! The generator's adjustments: decreases of the first event (returns, refunds) distributed over
//! the tax invoices of the contract, and price increases of invoiced sales.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};

use super::lookup::{
    contract_name, existing_for, invoices_for_decrease, reason_of, source_of, total_of,
};
use super::rows::{
    build_rows, finish_rows, finish_rows_share, generic_rows, plan_rows, reconcile_plans,
};
use super::templates::{
    Template, invoice_templates, supply_templates, templates_of, templates_of_table, without_codes,
};
use super::{Generator, Skipped};

use crate::invoices::documents::rows::{self as doc_rows, AdjustmentRow, InvoiceRow, ROWS};
use crate::invoices::documents::tax_adjustment::TaxAdjustmentHeader;
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::documents::{TAX_ADJUSTMENT, TAX_INVOICE, open_amount};
use crate::invoices::queries::first_event::{ContractKey, EventKind, Step};
use crate::model::codes::{AdjustmentKind, AdjustmentReason, FirstEvent, RowReason};
use crate::model::rates::{money, ua_date, vat_in_gross};
use crate::model::reasons::ReasonType;
use crate::model::sources::is_retail_report;

impl Generator<'_, '_> {
    pub(super) fn adjustments(&mut self, key: ContractKey, step: &Step) -> Result<()> {
        let source_id = step.group.recorder;
        let amount = -step.delta();
        let existing = existing_for(self.ctx, &self.org, TAX_ADJUSTMENT, &AnyDocRef(source_id))?;
        if !existing.is_empty() {
            let issued: Amount = existing.iter().map(total_of).sum::<Result<Amount>>()?;
            let numbers: Vec<String> = existing.iter().map(|d| d.number.clone()).collect();
            self.result.skipped.push(Skipped {
                reason: if issued == amount {
                    format!(
                        "Розрахунок коригування {} уже складено на {}",
                        numbers.join(", "),
                        money(issued)
                    )
                } else {
                    format!(
                        "Розрахунок коригування {} уже складено на {}, а зменшення першої події тепер становить {}",
                        numbers.join(", "),
                        money(issued),
                        money(amount)
                    )
                },
                source_document: source_id,
                doc_id: existing.first().map(|d| d.id),
            });
            return Ok(());
        }
        let (docs, skipped) =
            adjustment_drafts(&self.ctx.read(), &self.org, key, step, &self.invoices)?;
        for doc in docs {
            self.save(doc)?;
        }
        self.result.skipped.extend(skipped);
        Ok(())
    }

    /// Handles a price increase of an already invoiced sale (event `PRICE_INCREASE`, п. 192.1 ПКУ;
    /// Порядок № 1307, п. 21, 23) with an increasing adjustment of the sale's tax invoice: reason
    /// 101 (102 for the volume of services), registered by the supplier. Returns `false` if the
    /// sale has no tax invoice: the increase then gets its own tax invoice.
    pub(super) fn increase_adjustment(
        &mut self,
        key: ContractKey,
        step: &Step,
        sale: Id,
    ) -> Result<bool> {
        let source_id = step.group.recorder;
        let Some(invoice) = super::lookup::kept(
            existing_for(self.ctx, &self.org, TAX_INVOICE, &AnyDocRef(sale))?,
            |d| Ok(reason_of(d)? != Some(ReasonType::MinBase)),
        )?
        .into_iter()
        .next() else {
            return Ok(false);
        };
        let existing = existing_for(self.ctx, &self.org, TAX_ADJUSTMENT, &AnyDocRef(source_id))?;
        if let Some(first) = existing.first() {
            self.result.skipped.push(Skipped {
                reason: format!(
                    "Розрахунок коригування {} на збільшення уже складено",
                    first.number
                ),
                source_document: source_id,
                doc_id: Some(first.id),
            });
            return Ok(true);
        }
        let source = self.ctx.document(&source_id)?;
        let mut qty_changed = false;
        // The rows of an adjustment of another module, named by the labels of its form.
        let app = self.ctx.app();
        for t in ["goods", "services"] {
            let qty = app.doc_field_label(&source.doc_type, Some(t), "qty");
            let before = app.doc_field_label(&source.doc_type, Some(t), "qtyBefore");
            for r in source.rows(t) {
                qty_changed =
                    qty_changed || r.text_of("qty", &qty)? != r.text_of("qtyBefore", &before)?;
            }
        }
        let reason = if qty_changed {
            AdjustmentReason::Qty
        } else {
            AdjustmentReason::Price
        };
        let code = match reason {
            AdjustmentReason::Qty => RowReason::Qty,
            // An increase is of the price or of the quantity only.
            AdjustmentReason::Price
            | AdjustmentReason::Return
            | AdjustmentReason::AdvanceRefund
            | AdjustmentReason::Nomenclature
            | AdjustmentReason::Error
            | AdjustmentReason::HeaderError
            | AdjustmentReason::Other => RowReason::Price,
        };
        let rates = engine::vat::VatRates::on(self.ctx, step.group.moment.date)?;
        let standard = rates.standard()?.code();
        // Uses the rate of the change, else the basic rate on the date.
        let rate = match step.delta_by_rate().first() {
            Some((r, _, _)) => r.to_string(),
            None => standard.to_string(),
        };
        // The unit codes of the source name all its units, not the ones the increase adds. The
        // accountant states them, otherwise the adjustment warns.
        let templates = without_codes(match supply_templates(self.ctx, self.ctx.app(), &source)? {
            Some(lines) => lines,
            None => templates_of(self.ctx, &source, &rate)?,
        });
        let mut rows = if templates.is_empty() {
            generic_rows(&rates, step, "Збільшення ціни постачання")
        } else {
            build_rows(&rates, templates, step.delta(), step.delta_vat(), true)?
        };
        for r in rows.iter_mut() {
            doc_rows::set(r, AdjustmentRow::F.reason_code, code);
        }
        let mut doc = Document::new(TAX_ADJUSTMENT, self.org, step.group.moment.date);
        adjustment_header(
            &mut doc,
            &invoice,
            AdjustmentKind::Increase,
            reason,
            key,
            source_id,
        );
        doc.based_on = Some(invoice.id);
        doc.comment = format!(
            "Сформовано за документом {} (збільшення ціни до ПН {} від {}, п. 192.1 ПКУ)",
            self.ctx.repr(&source_id.to_string())?,
            invoice.number,
            ua_date(invoice.date)
        );
        *doc.rows_mut(ROWS) = rows;
        self.save(doc)?;
        Ok(true)
    }
}

/// Row templates of a tax invoice in its current state: its rows after the correction groups of its
/// adjustments (п. 23 Порядку № 1307: a later adjustment corrects the new rows).
fn current_templates(ctx: &dyn engine::BoundedReads, invoice: &Document) -> Result<Vec<Template>> {
    let (lines, _) =
        crate::invoices::documents::tax_adjustment::groups::current_lines(ctx, invoice, None)?;
    let mut now = invoice.clone();
    *now.rows_mut(ROWS) = lines;
    invoice_templates(&now)
}

/// Splits a price decrease of a sale over the tax invoices of that sale. The invoices issued for
/// the sale itself (the remainder above the advance) take the share of the sale they cover,
/// `D × R / G` (`R` is their totals, `G` the sale with VAT). The advance invoices of the contract
/// (first event: payment) dated no later than the sale take the rest, each within its open amount.
/// Example: an advance of 48 000,00 (ПН № 1), a supply of 96 000,00, ПН № 2 for the remaining
/// 48 000,00; the price goes 40,00 → 38,00, a decrease of 4 800,00 → 2 400,00 (2 000,00 / 400,00)
/// for each ПН. Returns `None` if the sale has no advance part (or is in a foreign currency); the
/// usual order then applies.
fn price_split(
    ctx: &dyn engine::BoundedReads,
    source: &Document,
    invoices: &[Document],
    open: &[Amount],
    decrease: Amount,
) -> Result<Option<Vec<Amount>>> {
    let Some(sale) = source.header.get_id("sale")? else {
        return Ok(None);
    };
    let mut of_sale_ids: Vec<Id> = Vec::new();
    let mut related = Amount::ZERO;
    for ti in invoices {
        if source_of(ti)? == Some(sale) || ti.based_on == Some(sale) {
            of_sale_ids.push(ti.id);
            related += total_of(ti)?;
        }
    }
    let of_sale = |ti: &Document| of_sale_ids.contains(&ti.id);
    let Some(sale_doc) = ctx.document_opt(&sale)? else {
        return Ok(None);
    };
    let currency = sale_doc.header.text_of(
        "currency",
        &ctx.app()
            .doc_field_label(&sale_doc.doc_type, None, "currency"),
    )?;
    if !(currency.is_empty() || currency == engine::info::UAH) {
        return Ok(None);
    }
    // Takes the sale with VAT. The part above the sale's own invoices was covered by the advance
    // invoices of the contract dated no later than the sale.
    let gross = engine::vat::supply::SupplyTotalsView::of(&sale_doc)?.total;
    let advances: Vec<usize> = super::lookup::kept(0..invoices.len(), |&i| {
        Ok(!of_sale(&invoices[i])
            && invoices[i].header.read(TaxInvoiceHeader::F.first_event)?
                == Some(FirstEvent::Payment)
            && invoices[i].date <= sale_doc.date)
    })?;
    let advance_open: Amount = advances.iter().map(|&i| open[i]).sum();
    if advances.is_empty()
        || !related.is_positive()
        || !advance_open.is_positive()
        || gross <= related
    {
        return Ok(None);
    }
    let to_sale = Amount::new(decrease.decimal() * related.decimal() / gross.decimal());
    let mut taken = vec![Amount::ZERO; invoices.len()];
    let mut give = |want: Amount, idx: &mut dyn Iterator<Item = usize>| {
        let mut want = want;
        for i in idx {
            if !want.is_positive() {
                break;
            }
            let t = want.min_of(open[i] - taken[i]);
            if t.is_positive() {
                taken[i] += t;
                want -= t;
            }
        }
    };
    give(
        to_sale,
        &mut (0..invoices.len()).filter(|&i| of_sale(&invoices[i])),
    );
    give(decrease - to_sale, &mut advances.clone().into_iter());
    Ok(Some(taken))
}

/// The «Причина коригування» of a decrease of the first event: a return of goods (103); a change of
/// the price (101) or of the volume of services (102) agreed after the supply, which «Коригування
/// реалізації» names in `attrs.adjustmentReason` of its events; otherwise a refund of an advance
/// (103). The reason codes for adjustments are the ДПС directory of conventional codes (п. 23
/// Порядку № 1307: ДПС sets the conventional codes, графа 2.1 of розділу Б of the РК): 101 «Зміна
/// ціни», 102 «Зміна кількості», 103 «Повернення товару або авансових платежів».
fn decrease_reason(step: &Step) -> AdjustmentReason {
    let returns: Vec<_> = step
        .group
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Return)
        .collect();
    if returns.is_empty() {
        return AdjustmentReason::AdvanceRefund;
    }
    for reason in [AdjustmentReason::Price, AdjustmentReason::Qty] {
        if returns
            .iter()
            .all(|e| e.adjustment_reason == Some(reason.code()))
        {
            return reason;
        }
    }
    AdjustmentReason::Return
}

/// The header of an adjustment of the generator to the tax invoice `invoice`, in the order the
/// generator always wrote it.
fn adjustment_header(
    doc: &mut Document,
    invoice: &Document,
    kind: AdjustmentKind,
    reason: AdjustmentReason,
    key: ContractKey,
    source: Id,
) {
    let h = TaxAdjustmentHeader::F;
    doc_rows::set(
        &mut doc.header,
        h.tax_invoice,
        engine::typed::Link::new(invoice.id),
    );
    doc_rows::set(&mut doc.header, h.kind, kind);
    doc_rows::set(&mut doc.header, h.reason, reason);
    if let Some(cp) = key.counterparty {
        doc_rows::set(&mut doc.header, h.counterparty, Ref::new(cp));
    }
    if let Some(c) = key.contract {
        doc_rows::set(&mut doc.header, h.contract, Ref::new(c));
    }
    doc_rows::set(
        &mut doc.header,
        h.source_document,
        engine::typed::Link::new(source),
    );
}

/// The decreasing adjustments of a step that lowered the first-event cover of a contract (a return,
/// a refund, a decrease of the price or of the volume after the supply), distributed over the tax
/// invoices of the contract as `vat.taxInvoice.generate` does. They are not saved, and the
/// adjustments already drawn up for the step are not checked. `drafts` are the tax invoices of the
/// same generator run. Creating an adjustment «на підставі» a tax invoice picks the one for that
/// invoice.
pub(crate) fn adjustment_drafts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: ContractKey,
    step: &Step,
    drafts: &[Id],
) -> Result<(Vec<Document>, Vec<Skipped>)> {
    let source_id = step.group.recorder;
    let amount = -step.delta();
    let mut out: Vec<Document> = Vec::new();
    let mut skipped: Vec<Skipped> = Vec::new();
    let source = ctx.document(&source_id)?;
    let reason = decrease_reason(step);
    let mut remaining = amount;
    let mut drafts = drafts.to_vec();
    for e in &step.group.events {
        if let (EventKind::Return, Some(day)) = (e.kind, e.sale_date) {
            drafts.extend(super::lookup::daily_drafts(ctx, org, day)?);
        }
    }
    let invoices = invoices_for_decrease(ctx, org, key, &source, step.group.moment.date, &drafts)?;
    let mut open: Vec<Amount> = Vec::with_capacity(invoices.len());
    for ti in &invoices {
        open.push(open_amount(ctx, ti, None)?.max_of(Amount::ZERO));
    }
    let mut taken: Vec<Amount> = vec![Amount::ZERO; invoices.len()];
    // A price change of a sale partly covered by an advance (provisional): every tax invoice of the
    // sale, the advance one and the remainder one, has its rows at the old price, so each is
    // adjusted by its share (п. 192.1 ПКУ; п. 23 Порядку № 1307 — коригується рядок ПН, показники
    // якого змінилися).
    let split = if reason == AdjustmentReason::Price {
        price_split(ctx, &source, &invoices, &open, amount)?
    } else {
        None
    };
    if let Some(t) = &split {
        for (i, a) in t.iter().enumerate() {
            taken[i] = *a;
            remaining -= *a;
        }
    }
    // A return of an earlier day (retail, `attrs.saleDate`) goes to the invoice of that day.
    let mut by_day: std::collections::BTreeMap<NaiveDate, Amount> = Default::default();
    for e in &step.group.events {
        if let (EventKind::Return, Some(day)) = (e.kind, e.sale_date) {
            *by_day.entry(day).or_default() += e.gross.abs();
        }
    }
    for (day, want) in by_day {
        let mut want = want.min_of(remaining);
        for (i, ti) in invoices.iter().enumerate() {
            if ti.date != day || !want.is_positive() {
                continue;
            }
            let take = want.min_of(open[i] - taken[i]);
            if take.is_positive() {
                taken[i] += take;
                want -= take;
                remaining -= take;
            }
        }
    }
    for (i, _) in invoices.iter().enumerate() {
        if !remaining.is_positive() || split.is_some() {
            break;
        }
        let take = remaining.min_of(open[i] - taken[i]);
        if take.is_positive() {
            taken[i] += take;
            remaining -= take;
        }
    }
    let chunks: Vec<(Document, Amount)> = invoices
        .into_iter()
        .zip(taken)
        .filter(|(_, t)| t.is_positive())
        .collect();
    // The VAT of the decrease is reconciled over the rows of all adjustments together.
    let covered: Amount = chunks.iter().map(|(_, c)| *c).sum();
    let rates = engine::vat::VatRates::on(ctx, step.group.moment.date)?;
    let standard = rates.standard()?.code();
    let vat_total = if covered == amount {
        step.delta_vat()
    } else {
        vat_in_gross(
            &rates,
            covered,
            match step.delta_by_rate().first() {
                Some(r) => r.0,
                None => standard,
            },
        )
    };
    let retail = is_retail_report(ctx.app(), &source.doc_type);
    // The source rows of a decrease carry no unit codes into the adjustment, because a changed sale
    // names the units that stayed, not those that went. The accountant states the codes of the
    // adjusted units, otherwise the adjustment warns.
    let own = if retail {
        // A return row of a Z-report names the very units that came back.
        templates_of_table(ctx, &source, "returns", standard)?
    } else {
        // Takes the lines that the source's module gives: for a price change, only the rows that
        // changed, each by its change.
        without_codes(match supply_templates(ctx, ctx.app(), &source)? {
            Some(lines) => lines,
            None => templates_of(ctx, &source, standard)?,
        })
    };
    let mut plans = Vec::new();
    // The share of the source rows' quantity that each adjustment of a split covers. An invoice
    // without the goods of the source (an advance invoice with a generic row) is adjusted by its
    // own rows.
    let mut shares: Vec<Option<Decimal>> = Vec::new();
    for (ti, chunk) in &chunks {
        if split.is_some() {
            let items: Vec<Option<Id>> =
                current_templates(ctx, ti)?.iter().map(|t| t.item).collect();
            let own_fits = own
                .iter()
                .any(|t| t.item.is_some() && items.contains(&t.item));
            let (templates, share) = if own_fits {
                (own.clone(), Some(chunk.decimal() / amount.decimal()))
            } else {
                (current_templates(ctx, ti)?, None)
            };
            shares.push(share);
            plans.push(plan_rows(&rates, templates, *chunk)?);
            continue;
        }
        shares.push(None);
        // The returns of the sale day of the invoice (a Z-report may return goods of several days).
        let of_day = if retail {
            let mut only = source.clone();
            only.tables.retain(|name, _| name == "returns");
            if let Some(rows) = only.tables.get_mut("returns") {
                *rows = super::lookup::kept(std::mem::take(rows), |r| {
                    Ok(r.get_date("saleDate")? == Some(ti.date))
                })?;
            }
            templates_of(ctx, &only, standard)?
        } else {
            Vec::new()
        };
        let templates = if !of_day.is_empty() {
            of_day
        } else if own.is_empty() {
            current_templates(ctx, ti)?
        } else {
            own.clone()
        };
        plans.push(plan_rows(&rates, templates, *chunk)?);
    }
    // A refund of an advance carries no rates, so the decrease takes the rows and rates of the
    // invoices it corrects (п. 192.1 ПКУ), with VAT computed from the gross of each rate.
    let vat_total = if own.is_empty() && !retail {
        let mut by_rate: std::collections::BTreeMap<&str, Amount> = Default::default();
        for p in &plans {
            for (t, share) in p.templates.iter().zip(&p.shares) {
                *by_rate.entry(t.rate.as_str()).or_default() += *share;
            }
        }
        by_rate
            .into_iter()
            .map(|(rate, gross)| vat_in_gross(&rates, gross, rate))
            .sum()
    } else {
        vat_total
    };
    reconcile_plans(&rates, &mut plans, vat_total);
    // A return of goods shows the change of the quantity and the price (графи 7–8 of the РК,
    // Порядок № 1307); a change of the price shows the change of the price and the quantity (графи
    // 9–10). Quantities are kept when the rows are the source's own and one adjustment covers the
    // whole decrease.
    let returned: Amount = -step
        .group
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Return)
        .map(|e| e.gross)
        .sum::<Amount>();
    let keep_qty = reason != AdjustmentReason::AdvanceRefund
        && !own.is_empty()
        && chunks.len() == 1
        && covered == amount
        && returned == amount;
    for (((ti, _), plan), share) in chunks.into_iter().zip(plans).zip(shares) {
        let rows = if split.is_some() {
            let mut rows = finish_rows_share(plan, share);
            if reason == AdjustmentReason::Price {
                quantities_of_invoice(ctx, &ti, &own, &mut rows)?;
            }
            rows
        } else {
            let mut rows = finish_rows(plan, keep_qty);
            // Matches the rows to those of the tax invoice being adjusted (п. 23 Порядку № 1307): a
            // price change takes the quantity of its row; a return takes the price of its row, and
            // the exchange rate of the return date changes only the revenue.
            match reason {
                AdjustmentReason::Price => quantities_of_invoice(ctx, &ti, &own, &mut rows)?,
                // Under a contract in a foreign currency, the tax invoice states the hryvnias at
                // the rate of its first event and the return those at the rate of the return date,
                // so the rows take the price of the tax invoice. With a hryvnia contract, the price
                // of the tax invoice row is the price of the sale itself (exact, up to 12
                // decimals).
                AdjustmentReason::Return | AdjustmentReason::Qty => {
                    if !own.is_empty()
                        && crate::invoices::documents::contract_currency(ctx, key.contract)?
                            != engine::fx::UAH
                    {
                        at_invoice_prices(ctx, &ti, &rates, &mut rows)?
                    }
                }
                // A refund of an advance and the corrections keep the rows the share gave.
                AdjustmentReason::AdvanceRefund
                | AdjustmentReason::Nomenclature
                | AdjustmentReason::Error
                | AdjustmentReason::HeaderError
                | AdjustmentReason::Other => {}
            }
            rows
        };
        let mut doc = Document::new(TAX_ADJUSTMENT, *org, step.group.moment.date);
        adjustment_header(
            &mut doc,
            &ti,
            AdjustmentKind::Decrease,
            reason,
            key,
            source_id,
        );
        doc.based_on = Some(ti.id);
        doc.comment = format!(
            "Сформовано за документом {} (ПН {} від {})",
            ctx.repr(&source_id.to_string())?,
            ti.number,
            ua_date(ti.date)
        );
        *doc.rows_mut(ROWS) = rows;
        out.push(doc);
    }
    if remaining.is_positive() {
        skipped.push(Skipped {
            reason: format!(
                "Зменшення першої події на {} за {} не розподілено: немає проведених податкових накладних із незакоригованим залишком",
                money(remaining),
                contract_name(ctx, key)?
            ),
            source_document: source_id,
            doc_id: None,
        });
    }
    Ok((out, skipped))
}

/// The decreases of the first event of the contract of the tax invoice `invoice` that have no
/// adjustment yet, from its date on. A return, a refund and a «Коригування реалізації» lower the
/// first event (п. 192.1 ПКУ); each needs a decreasing adjustment, which the generator draws up
/// from that document.
pub(crate) fn pending_decreases(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
) -> Result<Vec<Step>> {
    let key = contract_key_of(invoice)?;
    let end = MomentBound::end_of_day(
        // saturate: the end of all data is the last day of the last year the program supports
        kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX),
    );
    let events = crate::invoices::queries::first_event::load_of_key(
        ctx,
        &invoice.org,
        crate::invoices::queries::first_event::Direction::Out,
        end,
        key,
    )?
    .remove(&key)
    // saturate: a contract with no events: none
    .unwrap_or_default();
    let mut out = Vec::new();
    for step in crate::invoices::queries::first_event::walk(events) {
        if !step.delta().is_negative() || step.group.moment.date < invoice.date {
            continue;
        }
        if !existing_for(
            ctx,
            &invoice.org,
            TAX_ADJUSTMENT,
            &AnyDocRef(step.group.recorder),
        )?
        .is_empty()
        {
            continue;
        }
        out.push(step);
    }
    Ok(out)
}

/// The decreasing adjustment of the tax invoice `invoice` that the generator would draw up for the
/// first decrease of the first event of its contract that has no adjustment yet (a return, a
/// refund, a decrease of the price or of the volume; with the reason and the rows of that
/// document). `None` if there is none. «Ввести на підставі» a tax invoice takes it instead of a
/// return of the whole invoice (п. 192.1 ПКУ, п. 23 Порядку № 1307).
pub(crate) fn pending_adjustment_for(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
) -> Result<Option<Document>> {
    let key = contract_key_of(invoice)?;
    for step in pending_decreases(ctx, invoice)? {
        let (docs, _) = adjustment_drafts(ctx, &invoice.org, key, &step, &[])?;
        if let Some(doc) = super::lookup::kept(docs, |d| {
            Ok(d.header
                .read(TaxAdjustmentHeader::F.tax_invoice)?
                .map(|r| r.id())
                == Some(invoice.id))
        })?
        .into_iter()
        .next()
        {
            return Ok(Some(doc));
        }
    }
    Ok(None)
}

/// A change of the price corrects the price of the row of the tax invoice at its quantity
/// (графи 9–10 of the РК, п. 23 Порядку № 1307: the row being corrected with «−» and the new row
/// at the new price, the same quantity): the quantity of a row of an adjustment of a split
///  is the quantity of the current row of its invoice, not the share of the quantity of
/// the sale rounded again (333,335 in the РК against 333,3333 in the ПН). The
/// price is the change of the unit price the document of the change states (`own` — its rows), when
/// the new price gives the new volume of the row of the invoice: 0,125 кг × (218,37 − 18,34) =
/// 25,00, though 0,125 × 18,34 = 2,29 and the volumes differ by 27,30 − 25,00 = 2,30. Else the
/// price that gives the amount of the row to the kopeck;
/// otherwise the row keeps what the share gave.
fn quantities_of_invoice(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
    own: &[Template],
    rows: &mut [Row],
) -> Result<()> {
    let (lines, _) =
        crate::invoices::documents::tax_adjustment::groups::current_lines(ctx, invoice, None)?;
    for row in rows.iter_mut() {
        let f = InvoiceRow::F;
        let Some(item) = row.read(f.item)? else {
            continue;
        };
        let Some(line) = super::lookup::kept(lines.iter(), |l| Ok(l.read(f.item)? == Some(item)))?
            .into_iter()
            .next()
        else {
            continue;
        };
        let qty = crate::invoices::documents::rows::row_qty(line)?;
        // saturate: a blank amount in a row is zero, as the form shows it
        let amount = row.read(f.amount)?.map_or(Amount::ZERO, |a| a.amount());
        let mut stated = own
            .iter()
            .filter(|t| t.item == Some(item.id()))
            .map(|t| t.net_price.map(|p| doc_rows::InvoicePrice::of(p.decimal())));
        // Two rows of the goods of the document of the change — which of them this one is of is not
        // known.
        let stated = match (stated.next().flatten(), stated.next()) {
            (Some(change), None) if change.is_positive() => Some(change),
            _ => None,
        };
        let of_row = row.read(f.price)?.filter(|p| p.is_positive());
        let hint = stated.or(of_row);
        // The decrease of the price from the current row of the invoice to the new one.
        let agreed = match (line.read(f.price)?, line.read(f.amount)?, stated) {
            (Some(before), Some(volume), Some(change)) => {
                let after = before.value() - change.value();
                (before.value() > change.value()
                    && Amount::new(after * qty.value()) == volume.amount() - amount)
                    .then_some(change)
            }
            _ => None,
        };
        if let Some(price) =
            agreed.or_else(|| crate::invoices::documents::rows::unit_price(amount, qty, hint))
        {
            doc_rows::set(row, f.qty, qty);
            doc_rows::set(row, f.price, price);
        }
    }
    Ok(())
}

/// A return corrects the tax invoice rows at their price (п. 23 Порядку № 1307: the tax invoice row
/// with «−» in every column, and the new row). The returned quantity is taken at the price of the
/// tax invoice row for the same goods; its amount is `quantity × price`, and the VAT is computed
/// from the amount at the rate (e.g. 200 кг × 316,8672 = 63 373,44 for an export invoiced at the
/// rate of the customs declaration, not at the 317,5315 given by the rate of the return date). A
/// row with goods that the tax invoice does not have keeps what the share gave.
fn at_invoice_prices(
    ctx: &dyn engine::BoundedReads,
    invoice: &Document,
    rates: &engine::vat::VatRates,
    rows: &mut [Row],
) -> Result<()> {
    let (lines, _) =
        crate::invoices::documents::tax_adjustment::groups::current_lines(ctx, invoice, None)?;
    let f = InvoiceRow::F;
    for row in rows.iter_mut() {
        let (Some(item), Some(qty)) = (row.read(f.item)?, row.read(f.qty)?) else {
            continue;
        };
        let mut found = None;
        for l in &lines {
            if l.read(f.item)? == Some(item) {
                found = Some(l);
                break;
            }
        }
        let Some(line) = found else {
            continue;
        };
        // If the tax invoice row has no price or rate, the row keeps what the share gave.
        let (Some(price), Some(rate)) = (
            line.read(f.price)?.filter(|p| p.is_positive()),
            line.read(f.vat_rate)?,
        ) else {
            continue;
        };
        let rate = rate.code().to_string();
        let amount = crate::invoices::documents::rows::price_times(price, qty);
        let vat = crate::model::rates::vat_on(rates, amount, &rate);
        doc_rows::set(row, f.price, price);
        super::rows::set_sums(row, &rate, amount, vat);
    }
    Ok(())
}

/// The deal party and the contract of a tax invoice of the module (the key of its contract).
fn contract_key_of(invoice: &Document) -> Result<ContractKey> {
    let h = TaxInvoiceHeader::F;
    Ok(ContractKey {
        counterparty: invoice.header.read(h.counterparty)?.map(|r| r.id()),
        contract: invoice.header.read(h.contract)?.map(|r| r.id()),
    })
}
