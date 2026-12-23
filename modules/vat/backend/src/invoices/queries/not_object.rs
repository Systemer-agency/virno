//! Supplies that are not an object of VAT.
//!
//! Only supplies on the customs territory of Ukraine are an object of VAT (пп. «а», «б» п. 185.1
//! ПКУ). The place of supply of the services of п. 186.3 ПКУ (software development, consulting,
//! engineering, data processing, …) is the place of registration of the recipient, so services to a
//! nonresident are supplied outside Ukraine and are not an object (ст. 196 ПКУ lists the operations
//! that are not; п. 186.2–186.3 ПКУ give the place of supply). Consequences:
//!
//! * no tax liabilities and no first event (п. 187.1 ПКУ), no tax invoice (п. 201.1 ПКУ);
//! * line 5 of the VAT return (base), not line 5.1 (exempt only): наказ Мінфіну № 21 у ред. наказу
//!   № 400 (`crate::vat_return::queries::declaration::not_object_supplies`);
//! * a purchase of such services from a nonresident gives no tax invoice of type 14: п. 208.2 ПКУ
//!   applies only to services supplied on the customs territory.
//!
//! These supplies are marked by data (a provisional method): the row rate `NOT_OBJECT`
//! (`engine::core_catalogs::VAT_NOT_OBJECT`) and the contract flag `supplyPlaceAbroad`
//! (`engine::core_catalogs::SUPPLY_PLACE_ABROAD`), which gives the service rows that rate
//! (`mod-trade`).

use engine::core_catalogs::ContractVatMode;
use engine::core_catalogs::{VAT_NOT_OBJECT, services_supplied_abroad};
use engine::prelude::*;
use engine::typed::TypedRow;

/// The refusal of a tax invoice on a supply that is not an object of VAT (code 1006).
pub const NO_TAX_INVOICE: &str =
    "Операція не є об'єктом оподаткування ПДВ — податкова накладна не складається (п. 201.1 ПКУ)";

/// Whether a row bears the rate «Не є об'єктом оподаткування».
pub fn is_not_object_row(row: &Row) -> Result<bool> {
    Ok(row.text_of("vatRate", "Ставка ПДВ")? == VAT_NOT_OBJECT)
}

/// Whether every item row of a document (in any table) is not an object of VAT; `false` for a
/// document without item rows.
pub fn all_rows_not_object(doc: &Document) -> Result<bool> {
    let mut any = false;
    for r in doc
        .tables
        .values()
        .flatten()
        .filter(|r| !r.is_blank("item"))
    {
        if !is_not_object_row(r)? {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

/// Whether the services of a document are supplied outside Ukraine: its contract has
/// `supplyPlaceAbroad` and its counterparty is a nonresident (п. 186.3 ПКУ: the place of
/// registration of the recipient). The rule itself is
/// [`engine::core_catalogs::services_supplied_abroad`], shared with `mod-trade` (the row rate), so
/// neither module depends on the other. It concerns services only: callers ask it for documents
/// with service rows (or payments under a contract with services).
pub fn supplied_abroad(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    services_supplied_abroad(ctx, doc, "contract")
}

/// The norm of графа 3 of part 1 of table 1 of the annex Д4 for goods supplied where they lie,
/// outside the customs territory. The place of supply of goods is «фактичне місцезнаходження
/// товарів на момент їх постачання» (пп. «а» п. 186.1 ПКУ), so such a supply is not one of пп. «а»
/// п. 185.1 (not an operation of ст. 196).
pub const GOODS_ABROAD_NORM: &str = "пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ";

/// The name of the operation (графа 2 of table 1 of Д4) of goods supplied where they lie outside
/// the customs territory.
pub const GOODS_ABROAD_OPERATION: &str = "Постачання товарів (необоротних активів), місце постачання яких розташоване за межами митної території України";

/// Whether what a document supplies as «Не є об'єктом оподаткування» is goods, not services,
/// supplied where they lie outside the customs territory (пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ):
/// non-current assets, for every document that disposes of them (`Cap::AssetDisposal`), or items of
/// any kind but a service. For the other documents it is `false` without such rows.
pub fn goods_supplied_abroad(ctx: &ReadCtx<'_>, doc: &Document) -> Result<bool> {
    if engine::vat::supply::disposes_of_assets(ctx.app(), &doc.doc_type) {
        return Ok(true);
    }
    let mut any = false;
    for row in doc.tables.values().flatten() {
        if !is_not_object_row(row)? {
            continue;
        }
        // Reads the item of a row of goods or services (the same field of every trade document).
        let Some(item) = row.read(crate::invoices::documents::rows::InvoiceRow::F.item)? else {
            return Ok(false);
        };
        // Every kind but a service is a good (goods, materials, products …).
        let kind = match ctx.catalog_item_opt(&item.id())? {
            Some(i) => i.data.read(engine::core_catalogs::ItemData::F.kind)?,
            None => None,
        };
        let goods = kind.is_some_and(|k| k != engine::core_catalogs::ItemKind::Service);
        if !goods {
            return Ok(false);
        }
        any = true;
    }
    Ok(any)
}

/// The message that rejects a tax invoice of type 14 on services of a nonresident supplied outside
/// Ukraine.
pub fn no_reverse_charge_text(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<String> {
    let contract = match doc.header.get_id("contract")? {
        Some(c) => format!(" за договором «{}»", ctx.repr(&c.to_string())?),
        None => String::new(),
    };
    Ok(format!(
        "{NO_TAX_INVOICE}: місце постачання послуг{contract} — за межами України (п. 186.2–186.3 ПКУ), тож операція не є об'єктом оподаткування (пп. «б» п. 185.1 ПКУ) і ПН типу 14 отримувач не складає (п. 208.2 ПКУ — лише для послуг з місцем постачання в Україні)"
    ))
}

/// The message that rejects a tax invoice on a sale (or a payment) that is not an object of VAT.
pub fn no_invoice_text(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<String> {
    Ok(format!(
        "{NO_TAX_INVOICE}: у документі «{}» постачання не є об'єктом оподаткування — місце постачання послуг за межами митної території України (ст. 196, пп. «б» п. 185.1, п. 186.2–186.3 ПКУ). Обсяг потрапляє до рядка 5 декларації з ПДВ",
        ctx.repr(&doc.id.to_string())?
    ))
}

/// The message that rejects a tax invoice on a payment from a nonresident under a contract «місце
/// постачання послуг за межами України». Its services are not an object of VAT (пп. «б» п. 185.1,
/// п. 186.2–186.3 ПКУ). The goods of an export contract (a mixed export of goods and services) are
/// an object at 0 %, but an advance for exported goods is no event of tax liabilities: these arise
/// on the date of the customs declaration (п. 187.1 «б» ПКУ). Line 5 of the return takes the
/// supplies (acts), not the payment.
pub fn no_payment_invoice_text(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<String> {
    let name = ctx.repr(&doc.id.to_string())?;
    let contract = match doc.header.get_id("contract")? {
        Some(c) => ctx.catalog_item_opt(&c)?,
        None => None,
    };
    let export = match &contract {
        Some(c) => engine::core_catalogs::vat_mode_of(c)?.is_some_and(ContractVatMode::is_export),
        None => false,
    };
    let contract_name = contract
        .as_ref()
        .map(|c| format!(" за договором «{}»", c.name))
        // saturate: no contract: the text names none
        .unwrap_or_default();
    let head = format!(
        "Податкова накладна на оплату не складається: оплата «{name}»{contract_name} не є першою подією з ПДВ."
    );
    Ok(if export {
        format!(
            "{head} Аванс за експорт товарів не є подією ПЗ: ПЗ виникають на дату митної декларації (п. 187.1 «б» ПКУ) — ПН типу 07 складіть на підставі реалізації, вказавши номер і дату МД. Послуги за контрактом (місце постачання — за межами України, п. 186.2–186.3 ПКУ) не є об'єктом оподаткування (пп. «б» п. 185.1 ПКУ): ПН на них не складається (п. 201.1 ПКУ)"
        )
    } else {
        format!(
            "{head} Послуги за договором (місце постачання — за межами України, п. 186.2–186.3 ПКУ) не є об'єктом оподаткування (пп. «б» п. 185.1 ПКУ): ПЗ немає, ПН не складається (п. 201.1 ПКУ). Обсяг послуг потрапить до рядка 5 декларації з ПДВ за актом, а не за оплатою"
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(rows: serde_json::Value) -> Document {
        let mut d = Document::new(
            "trade.sales_invoice",
            Id::new(),
            Date::from_ymd_opt(2026, 10, 5).unwrap(),
        );
        for r in rows.as_array().unwrap() {
            d.rows_mut("services").push(r.as_object().cloned().unwrap());
        }
        d
    }

    #[test]
    fn all_rows_not_object_needs_every_item_row() {
        let item = Id::new().to_string();
        assert!(!all_rows_not_object(&doc(json!([]))).unwrap());
        assert!(
            all_rows_not_object(&doc(json!([{"item": item, "vatRate": "NOT_OBJECT"}]))).unwrap()
        );
        assert!(
            !all_rows_not_object(&doc(json!([
                {"item": item, "vatRate": "NOT_OBJECT"},
                {"item": item, "vatRate": "0_export"}
            ])))
            .unwrap()
        );
    }
}
