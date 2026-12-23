//! Warnings of «Коригування реалізації»: no basis for the change, a price below the purchase price
//! (п. 188.1 ПКУ), a manual tax adjustment of the contract.

use engine::prelude::*;
use engine::typed::TypedRow;

use super::lines::{doc_changes, item_at, qty_at, sale_of};
use super::model::{AdjustmentGoodsRow, SalesAdjustmentHeader};
use super::{BASIS, SALE};
use crate::documents::common::{GOODS, doc_vat_mode, row_label};
use crate::documents::sales_invoice::costs::sale_costs;
use crate::rules::TradeNotice;
use engine::notice::Notice;

pub(super) fn warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if doc
        .header
        .text_at(SalesAdjustmentHeader::F.basis)?
        .trim()
        .is_empty()
    {
        out.push(Notice::on(TradeNotice::AdjustmentBasisMissing, FieldError::new(
            BASIS,
            "Вкажіть підставу зміни ціни — домовленість сторін (додаткову угоду, протокол): вона потрібна для первинного документа (ст. 9 Закону № 996-XIV) і для розрахунку коригування (п. 192.1 ПКУ)",
        )));
    }
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(out);
    }
    if !super::is_increase(doc)? && !super::decrease_lowers_liabilities(ctx, doc)? {
        out.push(Notice::on(TradeNotice::AdjustmentNonPayerNoDecrease, FieldError::new(
            super::QUALITY,
            "Покупець не був платником ПДВ на дату реалізації: податкові зобов'язання не зменшуються — п. 192.2 ПКУ дозволяє зменшення неплатнику лише в разі повернення товару з повною грошовою компенсацією його вартості, і через низьку якість теж. ПДВ лишається у вирахуванні з доходу, розрахунок коригування не складається. Якщо товар повертають — оформіть «Повернення товарів від покупця»",
        )));
    }
    if let Some(sale) = sale_of(ctx, doc)? {
        min_base_warnings(ctx, doc, &sale, &mut out)?;
    }
    Ok(out)
}

/// Posting warnings (they read other documents): a manual tax adjustment of the contract
/// ([`manual_adjustment_warning`]).
pub(super) fn posting_warnings(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut out = Vec::new();
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(out);
    }
    if let Some(sale) = sale_of(ctx, doc)? {
        manual_adjustment_warning(ctx, doc, &sale, &mut out)?;
    }
    Ok(out)
}

/// Warns about a goods price lowered below cost: the base of the supply may not be lower than the
/// purchase price (п. 188.1 ПКУ), and the difference is a liability of a tax invoice of type 15.
/// Posting books it (`super::min_base`), and the warning says so.
fn min_base_warnings(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    sale: &Document,
    out: &mut Vec<Notice>,
) -> Result<()> {
    // The accounting policy cannot switch off the minimum base (п. 188.1 абз. 2 ПКУ).
    if doc.rows(GOODS).is_empty() {
        return Ok(());
    }
    let costs = sale_costs(ctx, sale)?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mode = doc_vat_mode(ctx, doc)?;
    let changes = doc_changes(&rates, doc, mode)?;
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        let Some(item) = item_at(row)? else {
            continue;
        };
        let Some((qty, cost)) = costs.get(&item).copied() else {
            continue;
        };
        if !qty.is_positive() {
            continue;
        }
        let Some((_, after, _)) = changes.get(&(GOODS, i)).copied() else {
            continue;
        };
        let row_qty = qty_at(row, AdjustmentGoodsRow::F.qty)?;
        let row_cost = row_qty.share_of(qty, cost);
        if after.net() < row_cost {
            out.push(Notice::on(TradeNotice::AdjustmentBelowPurchasePrice, FieldError::new(
                format!("{GOODS}[{i}].{}", AdjustmentGoodsRow::F.price.name()),
                format!(
                    "{}: вартість без ПДВ після коригування ({}) нижча за ціну придбання ({}). База оподаткування не може бути нижчою за ціну придбання (п. 188.1 ПКУ): на різницю програма нараховує податкові зобов'язання (Дт 949 Кт 641), податкову накладну типу 15 складе «Сформувати ПН»",
                    row_label("Товари", i),
                    after.net(),
                    row_cost
                ),
            )));
        }
    }
    Ok(())
}

/// Warns about a manual decrease of liabilities under the contract: the generator of tax documents
/// does not see it and issues its own adjustment for this document.
fn manual_adjustment_warning(
    ctx: &dyn PostingReads,
    doc: &Document,
    sale: &Document,
    out: &mut Vec<Notice>,
) -> Result<()> {
    // The calculations of adjustment of the seller (`mod-vat`, read for a warning only).
    let adjustments = ctx
        .app()
        .documents_with(Cap::VatAdjustment(engine::settlements::Side::Customer));
    if adjustments.is_empty() {
        return Ok(());
    }
    let Some(contract) = doc.header.read(SalesAdjustmentHeader::F.contract)? else {
        return Ok(());
    };
    let contract = contract.id();
    let mut filter = DocFilter {
        org: Some(doc.org),
        types: Some(adjustments),
        from: Some(sale.date),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    };
    // The contract of an adjustment of the seller (`mod-vat`): the key «contract» of its types.
    filter.where_.push(engine::typed::KeyFilter::named(
        SalesAdjustmentHeader::F.contract.name(),
        engine::typed::KeyCond::Eq(json!(contract)),
    ));
    for rk in ctx.all_documents(&filter)? {
        let kind_label = ctx.app().doc_field_label(&rk.doc_type, None, "kind");
        if rk.header.text_of("kind", &kind_label)? == "INCREASE"
            || !rk.header.is_blank("sourceDocument")
        {
            continue;
        }
        let title = ctx
            .document_title(&rk.id)?
            .unwrap_or_else(|| rk.number.clone());
        out.push(Notice::on(TradeNotice::AdjustmentManualTaxAdjustment, FieldError::new(
            SALE,
            format!(
                "За договором є {title}, складений вручну, без документа-підстави. Генератор податкових документів складе розрахунок коригування і за цим коригуванням реалізації — якщо ручний РК зменшує ту саму суму, видаліть новий РК, щоб зменшення не задвоїлося"
            ),
        )));
        break;
    }
    Ok(())
}
