//! Invariants of «Надходження з переробки» on its structure (`engine::typed::DocInvariants`): every
//! product has its materials, the lines that the materials, the services and the waste name exist,
//! the products and the waste are inventories, the services are services, the materials are
//! production stock. The pipeline runs them on posting together with the generic checks and reports
//! every error at once (1001).

use engine::acc;
use engine::prelude::*;
use engine::stock::StockAccounts;
use engine::typed::{DocDraft, DocInvariants, FieldId, TableId};

use super::{
    MaterialLine, ProcessingReceipt, ProcessingReceiptHeader, ProcessingReceiptTables, ProductLine,
    ServiceLine, WasteLine, line_or_first,
};
use crate::documents::common::{
    DealDraft, check_agent, is_service, item_refusal, line_no, path, row_msg,
};
use crate::model::AgentKind;

/// The row count of a table as a line number (the last line).
fn last_line<R>(rows: &[R]) -> i64 {
    // saturate: a table holds at most `isize::MAX` rows, the bound is not reached
    i64::try_from(rows.len()).unwrap_or(i64::MAX)
}

/// Checks that the quantity of row `i` of a table is positive.
fn positive<R>(
    (table, field): (TableId<R, impl Sized>, FieldId<Qty, R>),
    label: &str,
    i: usize,
    qty: Option<Qty>,
    errors: &mut Vec<FieldError>,
) {
    if !qty.is_some_and(Qty::is_positive) {
        errors.push(FieldError::new(
            path(table, i, field),
            row_msg(label, i, "кількість має бути більшою за нуль"),
        ));
    }
}

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for ProcessingReceipt {
    type Reading = DocDraft<ProcessingReceipt>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let h = ProcessingReceiptHeader::F;
        let deal = DealDraft {
            contract: doc.header.contract,
            counterparty: doc.header.counterparty,
        };
        let kinds = [AgentKind::Processing];
        check_agent(ctx, doc.doc.date, deal, h.contract, &kinds, errors)?;
        let stock = StockAccounts::new(ctx.policy(&doc.doc.org, doc.doc.date)?);
        let t = ProcessingReceiptTables::F;
        let (p, m, s, w) = (
            ProductLine::F,
            MaterialLine::F,
            ServiceLine::F,
            WasteLine::F,
        );
        let tables = &doc.tables;
        let (products, materials) = (&tables.products, &tables.materials);
        if products.is_empty() {
            errors.push(FieldError::new(
                t.products.name(),
                "Додайте продукцію, отриману з переробки",
            ));
        }
        for (i, row) in products.iter().enumerate() {
            positive((t.products, p.qty), "Продукція", i, row.qty, errors);
            let Some(item) = row.item else {
                continue;
            };
            if let Some(it) = ctx.catalog_item_opt(&item.id())?
                && is_service(&it)?
            {
                errors.push(FieldError::new(
                    path(t.products, i, p.item),
                    row_msg(
                        "Продукція",
                        i,
                        "продукція з переробки має бути запасом (не послугою)",
                    ),
                ));
                continue;
            }
            let line = line_no(i);
            if !materials
                .iter()
                .any(|mat| line_or_first(mat.product_line) == line)
            {
                errors.push(FieldError::new(
                    path(t.products, i, p.item),
                    row_msg(
                        "Продукція",
                        i,
                        "вкажіть витрачену сировину — вартість продукції з переробки складається з вартості сировини (Інструкція № 291, субрахунок 206)",
                    ),
                ));
            }
        }
        let product_lines = last_line(products);
        for (i, row) in materials.iter().enumerate() {
            positive((t.materials, m.qty), "Сировина", i, row.qty, errors);
            let k = line_or_first(row.product_line);
            if k < 1 || k > product_lines {
                errors.push(FieldError::new(
                    path(t.materials, i, m.product_line),
                    row_msg("Сировина", i, &format!("немає рядка продукції {k}")),
                ));
            }
            if let Some(item) = row.item
                && let Some(text) = item_refusal(ctx, &stock, AgentKind::Processing, item)?
            {
                errors.push(FieldError::new(path(t.materials, i, m.item), text));
            }
        }
        for (i, row) in tables.services.iter().enumerate() {
            let k = line_or_first(row.product_line);
            if k < 1 || k > product_lines {
                errors.push(FieldError::new(
                    path(t.services, i, s.product_line),
                    row_msg("Послуги", i, &format!("немає рядка продукції {k}")),
                ));
            }
            if let Some(item) = row.item
                && let Some(it) = ctx.catalog_item_opt(&item.id())?
                && !is_service(&it)?
            {
                errors.push(FieldError::new(
                    path(t.services, i, s.item),
                    "У таблиці «Послуги переробника» — лише послуги",
                ));
            }
        }
        let material_lines = last_line(materials);
        for (i, row) in tables.waste.iter().enumerate() {
            positive((t.waste, w.qty), "Відходи", i, row.qty, errors);
            let k = line_or_first(row.material_line);
            if k < 1 || k > material_lines {
                errors.push(FieldError::new(
                    path(t.waste, i, w.material_line),
                    row_msg("Відходи", i, &format!("немає рядка сировини {k}")),
                ));
            }
            if let Some(item) = row.item {
                let account = stock.of(ctx, &item.id())?;
                if !account.starts_with(acc::MATERIALS.code())
                    || account.starts_with(acc::MATERIALS_IN_PROCESSING.code())
                {
                    errors.push(FieldError::new(
                        path(t.waste, i, w.item),
                        row_msg(
                            "Відходи",
                            i,
                            "зворотні відходи обліковуються на рахунку 20 (Інструкція № 291, субрахунок 209)",
                        ),
                    ));
                }
            }
        }
        Ok(())
    }
}
