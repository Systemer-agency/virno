//! The tax invoice draft of a step that raised the first-event cover of a contract, the tax//! invoice «на підставі» a first-event document and the rows of a whole document.

use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use engine::vat::VatRate;

use super::lookup::{
    contract_name, exempt_part_pending, first_event_invoices, reason_type_for, total_of,
};
use super::rows::{build_rows, build_rows_share, generic_rows};
use super::templates::{TemplateSource, templates_for, templates_of};
use super::{GenerateResult, Skipped};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{self as doc_rows, InvoiceRow, ROWS};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::queries::first_event::{self, ContractKey, Direction, EventKind, Step};
use crate::model::codes::FirstEvent;
use crate::model::rates::money;
use crate::model::reasons::ReasonType;
use crate::rules::VatRunNotice;

/// The tax invoice draft for a step that raised the first-event cover of a contract. `None`
/// when an invoice for the source document already exists (the reason is added to
/// `result.skipped`); warnings go to `result.warnings`.
pub(crate) fn invoice_draft(
    ctx: &ReadCtx<'_>,
    org: &Id,
    key: ContractKey,
    step: &Step,
    steps: &[Step],
    result: &mut GenerateResult,
) -> Result<Option<Document>> {
    invoice_draft_with(ctx, org, key, step, steps, result, true)
}

pub(super) fn invoice_draft_with(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    key: ContractKey,
    step: &Step,
    steps: &[Step],
    result: &mut GenerateResult,
    check_existing: bool,
) -> Result<Option<Document>> {
    let source_id = step.group.recorder;
    let delta = step.delta();
    let rates = engine::vat::VatRates::on(ctx, step.group.moment.date)?;
    // Tax invoices of type 15 on the same sale (п. 188.1 ПКУ) are not part of its first event.
    let existing: Vec<Document> = if check_existing {
        first_event_invoices(ctx, org, &AnyDocRef(source_id))?
    } else {
        Vec::new()
    };
    if !existing.is_empty() {
        let issued: Amount = existing.iter().map(total_of).sum::<Result<Amount>>()?;
        let numbers: Vec<String> = existing.iter().map(|d| d.number.clone()).collect();
        let reason = if issued == delta {
            format!(
                "Податкову накладну {} уже складено на {}",
                numbers.join(", "),
                money(issued)
            )
        } else {
            format!(
                "Податкову накладну {} уже складено на {}, а перша подія тепер становить {}: скоригуйте накладну розрахунком коригування",
                numbers.join(", "),
                money(issued),
                money(delta)
            )
        };
        result.skipped.push(Skipped {
            reason,
            source_document: source_id,
            doc_id: existing.first().map(|d| d.id),
        });
        return Ok(None);
    }
    let source = ctx.document(&source_id)?;
    let basis = step.basis();
    let (mut templates, origin) = templates_for(ctx, step, steps, &source)?;
    let from_source = origin == TemplateSource::Own;
    // The units the advances paid for are named by the adjustments of their tax invoices, the rest
    // — here (пп. «е» п. 201.1 ПКУ, [`super::advance_units`]).
    if from_source
        && basis == EventKind::Shipment
        && let Some(split) =
            super::advance_units::split(ctx, org, key, steps, step, &source, &templates)?
    {
        templates = split.of_rest(templates);
    }
    // Export of goods: type 07 and the zero rate, code 901 (пп. 195.1.1 ПКУ); services sold to a
    // nonresident are not «вивезення товарів» and keep their rate.
    let export = first_event::is_export(ctx, key)?
        && (templates.is_empty() || templates.iter().any(|t| !t.service));
    let services_too = templates.iter().any(|t| t.service);
    if export {
        for t in templates.iter_mut().filter(|t| !t.service) {
            t.rate = VatRate::ZeroExport.code().to_string();
        }
    }
    let shipment_gross: Amount = step
        .group
        .events
        .iter()
        .filter(|e| e.kind == EventKind::Shipment)
        .map(|e| e.gross)
        .sum();
    // For an advance without an invoice for payment, the goods are those of the nearest shipment of
    // the contract. This is a guess that the accountant checks against the contract or the order
    // before the registration (п. 201.1 «є» ПКУ: the description of the supply).
    let guessed =
        origin == TemplateSource::Other && basis == EventKind::Payment && !templates.is_empty();
    let rows = if templates.is_empty() {
        let description = match basis {
            EventKind::Payment => format!("Попередня оплата за {}", contract_name(ctx, key)?),
            // `Step::basis` is a payment or a shipment
            EventKind::Shipment
            | EventKind::Return
            | EventKind::Offset
            | EventKind::Netting
            | EventKind::NettingAdvance
            | EventKind::Transfer
            | EventKind::Held
            | EventKind::Credit => {
                format!("Постачання за {}", contract_name(ctx, key)?)
            }
        };
        result.warnings.put(Notice::new(VatRunNotice::GeneratedWithoutGoods, format!(
            "ПН на {} за документом «{}» складено без номенклатури: заповніть коди УКТ ЗЕД перед реєстрацією",
            money(delta),
            ctx.repr(&source_id.to_string())?
        )));
        let mut rows = generic_rows(&rates, step, &description);
        if export {
            for r in rows.iter_mut() {
                doc_rows::set_taken(r, InvoiceRow::F.vat_rate, VatRate::ZeroExport);
                doc_rows::set(r, InvoiceRow::F.vat, Amount::ZERO);
            }
        }
        rows
    } else {
        // The tax invoice of a shipment shows the quantity and the price of what it covers
        // (п. 201.1 «е», «є» ПКУ): the whole shipment, or the remaining part of the quantity when
        // an advance has covered a part of it (2 000 кг, half paid in advance → 1 000 кг × 40,00).
        let qty_share = if from_source && basis == EventKind::Shipment {
            if shipment_gross == delta || export {
                Some(Decimal::ONE)
            } else if shipment_gross.is_positive() && delta < shipment_gross {
                // Under a contract in a foreign currency, the share is taken in the currency, not
                // in hryvnias, because the hryvnias of the advance and of the rest are at two
                // different rates.
                match super::rate_change::rest_currency_share(ctx, key, step, &source)? {
                    Some(share) => Some(share.value()),
                    None => Some(delta.decimal() / shipment_gross.decimal()),
                }
            } else {
                None
            }
        } else if origin == TemplateSource::Base && basis == EventKind::Payment {
            // For an advance paid against an invoice for payment, that invoice names the goods,
            // their quantity and price, so the tax invoice states the part of the future supply the
            // advance pays for (п. 201.1 «е», «є» ПКУ; Порядок № 1307 п. 16 пп. 4, 5). An invoice
            // for payment of 4 × 150,00 paid in full gives 4 шт × 125,00; paid half, 2 шт. An
            // advance beyond the invoice for payment has no share of it: only the volume is stated,
            // with the warning of the run.
            let invoice_gross: Decimal = templates.iter().map(|t| t.weight.decimal()).sum();
            if invoice_gross > Decimal::ZERO && delta.decimal() <= invoice_gross {
                Some(delta.decimal() / invoice_gross)
            } else {
                None
            }
        } else {
            None
        };
        let vat = if export && !services_too {
            Amount::ZERO
        } else if basis == EventKind::Payment && !from_source {
            // A payment carries no rates: the VAT of an advance is that of the goods it pays for
            // (the rows of the invoice or the shipment taken as templates), at their rates
            // (п. 193.1 ПКУ, п. 16 Порядку № 1307). So 1 070,00 for medicines at 7 % is 1 000,00 +
            // 70,00, not a share of 1 070 × 20 / 120. VAT is computed from the gross of each rate,
            // so a single rate still gives «gross × 20 / 120». The posting of the payment follows
            // the same rule (`engine::vat::payment::vat_by_rates`).
            let lines: Vec<(String, Decimal)> = templates
                .iter()
                .map(|t| (t.rate.clone(), t.weight.decimal()))
                .collect();
            engine::vat::payment::vat_by_rates(&rates, &lines, delta)
                .iter()
                .map(|p| p.vat)
                .sum()
        } else {
            step.delta_vat()
        };
        build_rows_share(&rates, templates, delta, vat, qty_share)?
    };
    if guessed {
        result.warnings.put(Notice::new(VatRunNotice::GeneratedGoodsGuessed, format!(
            "ПН на передоплату {} за документом «{}»: рахунку на оплату немає, номенклатуру підставлено умовно — з найближчої реалізації за договором. Перевірте товари за договором чи замовленням покупця і виправте рядки до реєстрації",
            money(delta),
            ctx.repr(&source_id.to_string())?
        )));
    }
    let h = TaxInvoiceHeader::F;
    let mut doc = Document::new(TAX_INVOICE, *org, step.group.moment.date);
    if let Some(cp) = key.counterparty {
        doc_rows::set(&mut doc.header, h.counterparty, Ref::new(cp));
    }
    if let Some(c) = key.contract {
        doc_rows::set(&mut doc.header, h.contract, Ref::new(c));
    }
    doc_rows::set(
        &mut doc.header,
        h.first_event,
        if basis == EventKind::Payment {
            FirstEvent::Payment
        } else {
            FirstEvent::Shipment
        },
    );
    if export {
        doc_rows::set_taken(&mut doc.header, h.reason_type, ReasonType::Export);
        // Copies the customs declaration fields of the export document as they are (its header uses
        // the same names).
        for field in [
            h.customs_declaration_number.erased(),
            h.customs_declaration_date.erased(),
        ] {
            if !source.header.is_blank(field.as_ref()) {
                doc_rows::copy_field(&source.header, &mut doc.header, field);
            }
        }
    } else if let Some(rt) = reason_type_for(ctx, key.counterparty, doc.date)? {
        doc_rows::set_taken(&mut doc.header, h.reason_type, rt);
    }
    doc_rows::set(
        &mut doc.header,
        h.source_document,
        engine::typed::Link::new(source_id),
    );
    doc.based_on = Some(source_id);
    doc.comment = if step.group.has(EventKind::Offset) {
        format!(
            "Оплату повернутого товару зараховано в аванс наступних поставок (п. 187.1 «а» ПКУ): {}",
            ctx.repr(&source_id.to_string())?
        )
    } else {
        format!(
            "Сформовано за першою подією: {}",
            ctx.repr(&source_id.to_string())?
        )
    };
    *doc.rows_mut(ROWS) = rows;
    Ok(Some(doc))
}

/// The tax invoices of later shipments that a payment displaced: a payment entered with a date
/// before a shipment whose tax invoice exists (the bank statement loaded later). The first event is
/// the earlier of the two by date (п. 187.1 ПКУ), regardless of the order of entry. So the timeline
/// gives the cover to the payment, and the shipment no longer raises it by what its tax invoice
/// states. That invoice is drawn up on a day that is not the first event, and an adjustment cannot
/// correct its date (п. 21 Порядку № 1307). The remedy is a pair: a new tax invoice on the date of
/// the payment (the seller registers it, late) and an adjustment of type 20 to the displaced one
/// (п. 25 Порядку № 1307, the buyer registers it). Returns `(invoice, the part displaced)` for each
/// displaced tax invoice; an invoice that already has its adjustment of type 20 is not displaced
/// again.
pub(super) fn displaced_invoices(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    step: &Step,
    steps: &[Step],
) -> Result<Vec<(Document, Amount)>> {
    let mut out = Vec::new();
    let mut seen: Vec<Id> = Vec::new();
    for later in steps
        .iter()
        .filter(|s| s.group.moment > step.group.moment && s.group.recorder != step.group.recorder)
    {
        let recorder = later.group.recorder;
        // Only a shipment that the earlier payments now cover in part or in full can carry such a
        // tax invoice: it raises the cover by less than its gross.
        let gross: Amount = later
            .group
            .events
            .iter()
            .filter(|e| e.kind == EventKind::Shipment && e.gross.is_positive())
            .map(|e| e.gross)
            .sum();
        if !gross.is_positive() || seen.contains(&recorder) {
            continue;
        }
        let raised: Amount = steps
            .iter()
            .filter(|s| s.group.recorder == recorder)
            .map(|s| s.delta().max_of(Amount::ZERO))
            .sum();
        if raised >= gross {
            continue;
        }
        seen.push(recorder);
        // A consolidated tax invoice (п. 201.4 ПКУ) covers the shipments of a month by design, and
        // its advances are drawn up separately (п. 19 Порядку № 1307). An invoice already adjusted
        // by type 20 no longer counts in the books of the operation.
        let candidates: Vec<Document> = first_event_invoices(ctx, org, &AnyDocRef(recorder))?
            .into_iter()
            .filter(|d| d.header.blank_at(TaxInvoiceHeader::F.consolidated))
            .collect();
        if candidates.iter().map(total_of).sum::<Result<Amount>>()? <= raised {
            continue;
        }
        let mut existing = Vec::new();
        for d in candidates {
            let mut redundant = false;
            for a in crate::invoices::documents::common::adjustments_of(ctx, &d.id, None)? {
                redundant |= crate::invoices::documents::tax_adjustment::is_redundant(&a)?;
            }
            if !redundant {
                existing.push(d);
            }
        }
        let issued: Amount = existing.iter().map(total_of).sum::<Result<Amount>>()?;
        if issued > raised {
            let mut left = issued - raised;
            for d in existing {
                let part = total_of(&d)?.min_of(left);
                left -= part;
                if part.is_positive() {
                    out.push((d, part));
                }
            }
        }
    }
    Ok(out)
}

/// The reason «на підставі» a payment draws up no tax invoice when the payment displaced the tax
/// invoices of later shipments ([`displaced_invoices`]): «Сформувати ПН» draws up the pair.
fn displaced_reason(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    step: &Step,
    steps: &[Step],
) -> Result<Option<String>> {
    let displaced = displaced_invoices(ctx, org, step, steps)?;
    if displaced.is_empty() {
        return Ok(None);
    }
    let payment = ctx.repr(&step.group.recorder.to_string())?;
    let amount: Amount = displaced.iter().map(|(_, a)| *a).sum();
    let invoices: Vec<String> = displaced
        .iter()
        .map(|(d, _)| format!("{} від {}", d.number, kernel::format_date_ua(d.date)))
        .collect();
    Ok(Some(format!(
        "Податкову накладну {} складено датою відвантаження, а першою подією стала оплата «{payment}» — вона раніша за датою (п. 187.1 ПКУ), податкові зобов'язання на {} виникли датою оплати. Дату наявної ПН розрахунком коригування не виправляють (п. 21 Порядку № 1307): «Сформувати ПН» складе пару — ПН датою оплати (реєструє продавець, із запізненням) і розрахунок коригування з типом причини 20 до зайвої ПН (реєструє покупець, п. 25 Порядку № 1307)",
        invoices.join(", "),
        money(amount.min_of(step.delta()))
    )))
}

/// A tax invoice «на підставі» a first-event document (a sale, a customer payment) for the part of
/// the first event raised by the document that is not covered yet. It is built exactly as
/// `vat.taxInvoice.generate` would build it.
pub fn draft_for_source(
    ctx: &dyn engine::BoundedReads,
    source: &Document,
) -> Result<(Document, engine::notice::Notices)> {
    let name = ctx.repr(&source.id.to_string())?;
    let events = first_event::load_of_document(
        ctx,
        source,
        Direction::Out,
        MomentBound::Through(source.moment()),
    )?;
    for (key, list) in events {
        if !list.iter().any(|e| e.recorder == source.id) {
            continue;
        }
        let steps = first_event::walk(list);
        // A return credited as an advance has two steps: the tax invoice is for the rising one.
        let mine = || steps.iter().filter(|s| s.group.recorder == source.id);
        let Some(step) = mine()
            .find(|s| s.delta().is_positive())
            .or_else(|| mine().next())
        else {
            continue;
        };
        if !step.delta().is_positive() {
            return Err(Error::business(format!(
                "Документ «{name}» не збільшує першу подію з ПДВ за {}: її вже покрито попередніми відвантаженнями або оплатами, податкова накладна не потрібна",
                contract_name(ctx, key)?
            )));
        }
        // The timeline of the contract after the payment shows whether it is dated before a
        // shipment whose tax invoice exists.
        if step.basis() == EventKind::Payment {
            let far = kernel::dates::OPEN_END;
            let all = first_event::load_of_document(
                ctx,
                source,
                Direction::Out,
                MomentBound::end_of_day(far),
            )?
            .remove(&key)
            .map(first_event::walk)
            // saturate: a contract with no events: no steps of the first event
            .unwrap_or_default();
            // An increase of the price entered after the payment on its date takes the money first
            // (`first_event::price_increase`): it gets an adjustment, and the payment is no
            // advance.
            if all
                .iter()
                .find(|s| s.group.recorder == source.id)
                .is_some_and(|s| !s.delta().is_positive())
            {
                return Err(Error::business(format!(
                    "Оплата «{name}» покриває збільшення ціни того самого дня за {}: податкова накладна на аванс не потрібна, «Сформувати ПН» складе розрахунок коригування до накладної реалізації (п. 192.1 ПКУ)",
                    contract_name(ctx, key)?
                )));
            }
            if let Some(mine) = all
                .iter()
                .find(|s| s.group.recorder == source.id && s.delta() == step.delta())
                && let Some(reason) = displaced_reason(ctx, &source.org, mine, &all)?
            {
                return Err(Error::business(reason));
            }
        }
        let mut result = GenerateResult {
            created: Vec::new(),
            skipped: Vec::new(),
            warnings: engine::notice::Notices::default(),
            corrections: Vec::new(),
        };
        // A mixed sale of taxed and exempt goods gives two tax invoices (п. 17 Порядку № 1307): the
        // first one created «на підставі» takes the taxed rows, the second one the exempt rows.
        let exempt_part = exempt_part_pending(ctx, source)?;
        let draft = invoice_draft_with(
            ctx,
            &source.org,
            key,
            step,
            &steps,
            &mut result,
            !exempt_part,
        )?;
        let draft = draft.map(|mut doc| {
            let (exempt, taxed) = split_exempt(std::mem::take(doc.rows_mut(ROWS)))?;
            *doc.rows_mut(ROWS) = if exempt_part || taxed.is_empty() {
                exempt
            } else {
                taxed
            };
            Ok::<_, Error>(doc)
        });
        let draft = draft.transpose()?;
        return match draft {
            Some(doc) => Ok((doc, result.warnings)),
            None => Err(Error::business(
                result
                    .skipped
                    .into_iter()
                    .next()
                    .map(|s| s.reason)
                    .unwrap_or_else(|| format!("Податкову накладну за «{name}» уже складено")),
            )),
        };
    }
    // A document whose rows are supplied free of charge (a service of a sale marked «Безоплатно»,
    // free of charge) raises no first event itself, but it does get the recipient's tax invoice at
    // the zero price (Порядок № 1307 п. 15). The type 15 invoice on the excess is left to the
    // generator.
    let free = super::special::free_lines_of(ctx, source)?;
    if source.is_posted() && !free.is_empty() {
        let issued = super::lookup::kept(
            super::lookup::existing_for(ctx, &source.org, TAX_INVOICE, &AnyDocRef(source.id))?,
            |d| Ok(super::lookup::reason_of(d)? != Some(ReasonType::MinBase)),
        )?
        .into_iter()
        .next();
        if let Some(d) = issued {
            return Err(Error::business(format!(
                "Податкову накладну {} за «{name}» уже складено",
                d.number
            )));
        }
        // The deal of the sale, through the view of the core (`engine::cash::DealView`).
        let deal = <engine::cash::DealView as engine::typed::FieldSet>::read(&source.header)?;
        if let Some(recipient) = deal.counterparty
            && let Some(doc) = super::special::free_supply_draft(
                ctx,
                source,
                (recipient.id(), deal.contract.map(|c| c.id())),
                source.date,
                free,
            )?
        {
            return Ok((doc, engine::notice::Notices::default()));
        }
    }
    Err(Error::business(if source.is_posted() {
        crate::invoices::documents::based_on::text_c3(ctx, source)?
    } else {
        crate::invoices::documents::based_on::text_c1(&name)
    }))
}

/// Rows of a tax invoice for a whole document with item rows (e.g. an incoming tax invoice
/// for a purchase): the gross amount and VAT are distributed over the item rows, quantities
/// are kept.
pub fn rows_for_document(
    ctx: &dyn engine::BoundedReads,
    source: &Document,
    gross: Amount,
    vat: Amount,
) -> Result<Vec<Row>> {
    let rates = engine::vat::VatRates::on(ctx, source.date)?;
    let templates = templates_of(ctx, source, rates.standard()?.code())?;
    if templates.is_empty() || !gross.is_positive() {
        return Ok(Vec::new());
    }
    build_rows(&rates, templates, gross, vat, true)
}

/// Rows of a tax invoice for the part `gross` (with `vat`) of a document of `whole` with VAT: that
/// part of the quantity at the price of supply, as in the tax invoice for the remainder of a
/// shipment above an advance (п. 201.1 «е», «є» ПКУ; п. 16 пп. 4, 5 Порядку № 1307). It serves the
/// incoming tax invoice for the remainder of a purchase above an advance with a registered invoice.
/// For the whole document, see [`rows_for_document`].
pub fn rows_for_part(
    ctx: &dyn engine::BoundedReads,
    source: &Document,
    gross: Amount,
    vat: Amount,
    whole: Amount,
) -> Result<Vec<Row>> {
    if gross >= whole || !whole.is_positive() {
        return rows_for_document(ctx, source, gross, vat);
    }
    let rates = engine::vat::VatRates::on(ctx, source.date)?;
    let templates = templates_of(ctx, source, rates.standard()?.code())?;
    if templates.is_empty() || !gross.is_positive() {
        return Ok(Vec::new());
    }
    build_rows_share(
        &rates,
        templates,
        gross,
        vat,
        Some(gross.decimal() / whole.decimal()),
    )
}

/// Separates the rows exempt from VAT from the others and returns `(exempt, taxed)`: exempt
/// supplies go to a separate tax invoice (п. 17 Порядку № 1307). A malformed stored rate is an
/// error naming the field, not a taxed row.
pub(super) fn split_exempt(rows: Vec<Row>) -> Result<(Vec<Row>, Vec<Row>)> {
    let (mut exempt, mut taxed) = (Vec::new(), Vec::new());
    for r in rows {
        if r.read(InvoiceRow::F.vat_rate)? == Some(VatRate::Exempt) {
            exempt.push(r);
        } else {
            taxed.push(r);
        }
    }
    Ok((exempt, taxed))
}
