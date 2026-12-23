//! The invariants of a receipt, checked on its structure (`engine::typed::DocInvariants`): the
//! rows, the warehouse, the expense account, the item and the product of every service, and the
//! contract. The pipeline runs them on posting together with the generic checks and reports all
//! errors at once (1001).

use engine::core_catalogs::ItemKind;
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::{DocDraft, DocInvariants};

use super::is_service_account;
use super::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptGoodsRowDraft,
    ReceiptServiceRow, ReceiptServiceRowDraft,
};
use crate::documents::common::{
    Side, check_lines, collect, line_draft, load_deal, no_rows, refuse_free_rows,
};

line_draft!(ReceiptGoodsRowDraft, ReceiptServiceRowDraft);

/// The hint for a goods row of a receipt priced at 0,00.
pub const FREE_GOODS_HINT: &str = "запаси оприбутковують за первісною вартістю (НП(С)БО 9, п. 8, 9), тому надходження без ціни не проводиться: вкажіть ціну постачальника. Якщо товар отримано безоплатно, складіть документ «Безоплатне отримання запасів»: він оприбуткує товар за справедливою вартістю (НП(С)БО 9, п. 12) з доходом на субрахунку 718 (Інструкція № 291). Бонусний товар до поставки програма поки теж оформлює так, а не знижкою";

/// The hint for a services row of a receipt priced at 0,00.
pub const FREE_SERVICE_HINT: &str = "надходження послуги без ціни не проводиться: вкажіть ціну за актом постачальника. Якщо постачальник плати за послугу не бере (наприклад, доставка 0,00), цей рядок не вносьте: витрат і податкового кредиту з ПДВ за ним немає";

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for PurchaseReceipt {
    type Reading = DocDraft<PurchaseReceipt>;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, t) = (PurchaseReceiptHeader::F, PurchaseReceiptTables::F);
        let (goods, services) = (&doc.tables.goods, &doc.tables.services);
        if goods.is_empty() && services.is_empty() {
            errors.push(no_rows(t.goods, true));
        }
        check_lines(ctx, doc.doc.date, t.goods, goods, errors)?;
        check_lines(ctx, doc.doc.date, t.services, services, errors)?;
        // A row at the price 0,00 is no purchase (НП(С)БО 9 п. 8, 9, 12).
        refuse_free_rows(t.goods, goods, FREE_GOODS_HINT, errors);
        refuse_free_rows(t.services, services, FREE_SERVICE_HINT, errors);
        if !goods.is_empty() && doc.header.warehouse.is_none() {
            errors.push(h.warehouse.error("Вкажіть склад, на який надходять товари"));
        }
        let chart = ctx.chart()?;
        let s = ReceiptServiceRow::F;
        let item_part = engine::meta::address_part_name(engine::kinds::Item::CODE);
        for (i, row) in services.iter().enumerate() {
            let product = row
                .expense
                .as_ref()
                .and_then(|a| a.analytics.get(engine::kinds::Item::CODE));
            if let Some(product) = product
                && let Some(p) = ctx.catalog_item_opt(&product)?
                && (p.is_group || ItemKind::of(&p)? == ItemKind::Service)
            {
                let what = if p.is_group {
                    "група номенклатури"
                } else {
                    "послуга"
                };
                errors.push(t.services.row_part_error(
                    i,
                    s.expense,
                    &item_part,
                    format!(
                        "«{}» — {what}; оберіть продукцію, на собівартість якої віднесено послугу",
                        p.name
                    ),
                ));
            }
            match row.expense.as_ref().map(|a| a.account.code().to_string()) {
                Some(account) if is_service_account(&account) => {
                    if !chart.is_leaf(&account) {
                        errors.push(t.services.row_part_error(
                            i,
                            s.expense,
                            engine::meta::ADDRESS_ACCOUNT,
                            format!("рахунок {account} має субрахунки — оберіть субрахунок"),
                        ));
                    }
                }
                // A blank account is not a services account either.
                Some(_) | None => errors.push(t.services.row_part_error(
                    i,
                    s.expense,
                    engine::meta::ADDRESS_ACCOUNT,
                    "рахунок витрат має бути 23, 91, 92, 93 або субрахунком 94",
                )),
            }
        }
        // When a natural person sells, the check requires one object, a complete statement, the
        // РНОКПП (п. 173.2, 173.3 ПКУ) and a contract in hryvnias (the base and the taxes are in
        // hryvnias).
        errors.extend(engine::movable_sale::check(
            ctx,
            doc.doc.date,
            doc.header.counterparty.map(|r| r.id()),
            h.counterparty.name(),
            &doc.doc.header,
            goods.len() + services.len(),
            t.goods.name(),
        )?);
        if engine::movable_sale::SaleStatement::of_header(&doc.doc.header)?.is_some()
            && let Some(contract) = doc.header.contract
            && engine::fx::contract_currency(ctx, &contract.id())? != engine::info::UAH
        {
            errors.push(h.contract.error(
                "Придбання рухомого майна у фізичної особи з утриманням податків оформлюється за договором у гривні: дохід продавця і податки рахуються в гривнях (п. 173.1, 173.3 ПКУ)",
            ));
        }
        collect(
            errors,
            load_deal(
                ctx,
                &doc.doc,
                Side::Supplier,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        Ok(())
    }
}
