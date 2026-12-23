//! Posting of «Звіт виробництва» (see the module docs of the document): the
//! output at the planned cost by articles, by-products, services, the backflush and the
//! returnable waste.

use engine::core_catalogs::ItemKind;
use engine::kinds::{Division, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::typed::RegisterRecord;
use engine::typed::{FieldSet, Kind, Ref};

use super::model::{ProductLineDraft, ProductionOutputHeader};
use super::{MATERIALS, PRODUCTS, SERVICES, WASTE, main_product, material_keys};
use crate::documents::common::{
    Issue, MaterialLine, issue_requests, item, materials_article, stock_account, stock_receipt,
};
use crate::documents::production_order::ProductionOrder;
use crate::model::plan::planned;
use crate::registers::{OutputRecord, ReleaseKind};
use engine::acc;

/// The subconto for the credit of 23: [article, division, product].
fn credit_23(
    article: Ref<ExpenseItem>,
    division: Ref<Division>,
    product: Ref<Item>,
) -> [(&'static str, String); 3] {
    [
        (ExpenseItem::CODE, article.to_string()),
        (Division::CODE, division.to_string()),
        (Item::CODE, product.to_string()),
    ]
}

/// `DocumentType::post`: the entries and the movements of the document.
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let chart = ctx.chart()?;
    let h = ProductionOutputHeader::read(&doc.header)?;
    let division = h.division;
    let warehouse = h.warehouse;
    let order = h.order.map(|o| o.r());
    let materials = materials_article(ctx)?;
    let products = doc.table(PRODUCTS)?;
    // The main product of a by-product or waste is found among the rows as they are.
    let drafts: Vec<ProductLineDraft> = doc.table_draft(PRODUCTS).strict()?;
    let content = format!("Випуск продукції за плановою собівартістю, {}", doc.number);
    let mut set = MovementSet::new();
    // One `stock` receipt per warehouse and product of the document: the document's batch is one
    // FIFO layer with one unit cost, so the closing correction of the batch reaches all its units,
    // however many rows the product has.
    let mut receipts: Vec<(Ref<Warehouse>, Ref<Item>, Qty, Amount)> = Vec::new();
    let wh_field = ProductionOutputHeader::F.warehouse.name();
    for row in &products {
        let item_id = row.item;
        let qty = row.qty;
        let wh = warehouse.ok_or_else(|| Error::field(wh_field, "Вкажіть склад продукції"))?;
        let Some(it) = item(ctx, Some(item_id))? else {
            return Err(Error::validation(
                "Продукт не знайдено в довіднику «Номенклатура»",
            ));
        };
        let dr = stock_account(ctx, &doc.org, &it, doc.date)?;
        if row.by_product {
            // saturate: the check of the row (validate.rs) refuses a by-product without a positive value before posting
            let value = row.by_product_value.unwrap_or(Amount::ZERO);
            let main = main_product(&drafts, row.main_product)
                .ok_or_else(|| Error::validation("Вкажіть основний продукт супутньої продукції"))?;
            set.entry(
                GlEntry::between(dr.clone(), acc::PRODUCTION.account(), value)
                    .dr_subs([item_id.to_string(), wh.to_string()])
                    .dr_qty(qty)
                    .cr_by_kind(
                        &chart,
                        crate::domain::calc::sub_ids(&credit_23(materials, division, main))?,
                    )
                    .content(format!(
                        "Оприбуткування супутньої продукції, {}",
                        doc.number
                    )),
            );
            set.movement(stock_receipt(wh, item_id, doc.id, qty, value));
            set.movement(output_movement(
                division,
                item_id,
                Some(wh),
                order,
                ReleaseKind::ByProduct,
                qty,
                value,
            ));
            continue;
        }
        let plan = planned(ctx, &doc.org, item_id, doc.date)?;
        // saturate: a product without a planned cost has none
        let amounts = plan.map(|p| p.amounts(qty)).unwrap_or_default();
        let total: Amount = amounts.iter().map(|(_, a)| *a).sum();
        if amounts.is_empty() {
            // Without a planned cost the output keeps its quantity at a zero amount: the entry
            // carries the quantity, so GlEntry::is_empty keeps it.
            set.entry(
                GlEntry::between(dr.clone(), acc::PRODUCTION.account(), Amount::ZERO)
                    .dr_subs([item_id.to_string(), wh.to_string()])
                    .dr_qty(qty)
                    .cr_by_kind(&chart, crate::domain::calc::sub_ids(&credit_23(materials, division, item_id))?)
                    .content(format!(
                        "Випуск продукції в кількості (оцінка — при закритті місяця за фактичною собівартістю), {}",
                        doc.number
                    )),
            );
        }
        for (n, (article, amount)) in amounts.iter().enumerate() {
            let mut e = GlEntry::between(dr.clone(), acc::PRODUCTION.account(), *amount)
                .dr_subs([item_id.to_string(), wh.to_string()])
                .cr_by_kind(
                    &chart,
                    crate::domain::calc::sub_ids(&credit_23(*article, division, item_id))?,
                )
                .content(content.clone());
            if n == 0 {
                e = e.dr_qty(qty);
            }
            set.entry(e);
        }
        let kind = match ItemKind::of(&it)? {
            ItemKind::Semi => ReleaseKind::Semi,
            // The checks admit products and semi-finished products to stock; every other kind
            // counts as a product.
            ItemKind::Product
            | ItemKind::Goods
            | ItemKind::Material
            | ItemKind::LowValue
            | ItemKind::Service => ReleaseKind::Product,
        };
        match receipts
            .iter_mut()
            .find(|(w, i, _, _)| *w == wh && *i == item_id)
        {
            Some((_, _, q, a)) => {
                *q += qty;
                *a += total;
            }
            None => receipts.push((wh, item_id, qty, total)),
        }
        set.movement(output_movement(
            division,
            item_id,
            Some(wh),
            order,
            kind,
            qty,
            total,
        ));
    }
    for (wh, item_id, qty, amount) in receipts {
        set.movement(stock_receipt(wh, item_id, doc.id, qty, amount));
    }
    for row in doc.table(SERVICES)? {
        set.movement(output_movement(
            division,
            row.item,
            None,
            order,
            ReleaseKind::Service,
            row.qty,
            Amount::ZERO,
        ));
    }
    let backflush = doc.table(MATERIALS)?;
    if !backflush.is_empty() {
        let wh = h.materials_warehouse.ok_or_else(|| {
            Error::field(
                ProductionOutputHeader::F.materials_warehouse.name(),
                "Не заповнено поле «Склад матеріалів»",
            )
        })?;
        let main = main_product(&drafts, None);
        let content = format!("Списання матеріалів за нормами, {}", doc.number);
        let lines: Vec<MaterialLine> = backflush
            .into_iter()
            .map(|l| MaterialLine {
                item: Some(l.item),
                qty: l.qty,
                product: l.product,
                expense_item: l.expense_item,
            })
            .collect();
        // The backflush debits 23 of the producing division, so it has no separate cost address.
        let issue = Issue {
            warehouse: wh,
            expense: engine::analytics::CostAddress::new(
                acc::PRODUCTION.account(),
                engine::analytics::Analytics::new(),
            ),
            division: Some(division),
            header_product: main,
            order,
            content: &content,
        };
        issue_requests(ctx, doc, &lines, material_keys(), &issue, &mut set)?;
    }
    for row in doc.table(WASTE)? {
        let item_id = row.item;
        let qty = row.qty;
        let amount = row.price * qty;
        let wh = warehouse.ok_or_else(|| Error::field(wh_field, "Вкажіть склад відходів"))?;
        let product = main_product(&drafts, row.product)
            .ok_or_else(|| Error::validation("Вкажіть продукт, від якого отримано відходи"))?;
        let Some(it) = item(ctx, Some(item_id))? else {
            return Err(Error::validation(
                "Відходи не знайдено в довіднику «Номенклатура»",
            ));
        };
        let dr = stock_account(ctx, &doc.org, &it, doc.date)?;
        set.entry(
            GlEntry::between(dr.clone(), acc::PRODUCTION.account(), amount)
                .dr_subs([item_id.to_string(), wh.to_string()])
                .dr_qty(qty)
                .cr_by_kind(
                    &chart,
                    crate::domain::calc::sub_ids(&credit_23(materials, division, product))?,
                )
                .content(format!("Оприбуткування зворотних відходів, {}", doc.number)),
        );
        set.movement(stock_receipt(wh, item_id, doc.id, qty, amount));
    }
    Ok(set)
}

fn output_movement(
    division: Ref<Division>,
    item: Ref<Item>,
    warehouse: Option<Ref<Warehouse>>,
    order: Option<Ref<ProductionOrder>>,
    kind: ReleaseKind,
    qty: Qty,
    planned: Amount,
) -> RegMovement {
    OutputRecord {
        division: Some(division),
        item: Some(item),
        warehouse,
        order,
        kind: Some(kind),
        qty,
        planned_amount: planned,
    }
    .receipt()
}
