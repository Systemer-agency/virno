//! Tax invoices to a nonresident buyer outside an export. The mode of the contract decides, not the
//! residence of the buyer. Under a contract of an ordinary mode, goods handed over in Ukraine
//! without export are taxed as for a resident (пп. «а» п. 185.1, пп. «а», «б» п. 186.1 ПКУ), and
//! their tax invoice is of type 02 «Неплатник», ІПН 100000000000 (Порядок № 1307 п. 8, п. 12
//! абз. 1; ЗІР 101.16 № 42084). Services with the place of supply in Ukraine (п. 186.2, 186.4 ПКУ)
//! get type 21, the name of the nonresident with its country and ІПН 500000000000 (п. 8, п. 12
//! абз. 5; ЗІР 101.15 № 40031). The tax invoice fills the type itself from its rows
//! (`based_on::auto_reason_type`); a draft with both goods and services is split here into two
//! invoices, one of each type.

use engine::core_catalogs::{CounterpartyData, CounterpartyKind};
use engine::kinds::{Counterparty, Item};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use crate::invoices::documents::TAX_INVOICE;
use crate::invoices::documents::rows::{InvoiceRow, ROWS, is_service};
use crate::invoices::documents::tax_invoice::TaxInvoiceHeader;
use crate::invoices::queries::first_event::{self, ContractKey};
use crate::rules::VatRunNotice;

/// Whether the tax invoices of `key` are of a nonresident buyer outside an export: a nonresident
/// counterparty that is not a VAT payer on `date`, a contract that is not «Експорт».
pub(super) fn outside_export(
    ctx: &dyn engine::BoundedReads,
    key: ContractKey,
    date: chrono::NaiveDate,
) -> Result<bool> {
    let Some(cp) = key.counterparty else {
        return Ok(false);
    };
    let nonresident = match ctx.catalog_item_opt(&cp)? {
        Some(c) if c.catalog_type == Counterparty::CODE => {
            c.data.read(CounterpartyData::F.kind)? == Some(CounterpartyKind::Nonresident)
                && !engine::vat::counterparty_vat_payer_on(&c.data, date)?
        }
        Some(_) | None => false,
    };
    Ok(nonresident && !first_event::is_export(ctx, key)?)
}

/// Whether a row of a tax invoice is for services (according to its item card). A row without an
/// item (an advance whose goods the program does not know) is not.
fn row_is_service(ctx: &dyn engine::BoundedReads, row: &Row) -> Result<bool> {
    let Some(item) = row.read(InvoiceRow::F.item)? else {
        return Ok(false);
    };
    Ok(match ctx.catalog_item_opt(&item.id())? {
        Some(c) => c.catalog_type == Item::CODE && is_service(&c)?,
        None => false,
    })
}

/// Splits a draft to a nonresident buyer outside an export ([`outside_export`]) so that goods and
/// services go apart: two tax invoices, the goods first (type 02), then the services (type 21). A
/// draft of one kind stays as it is. A row without an item is counted with the goods, and the run
/// warns that its type 02 is a guess (`warnings`).
pub(super) fn split(
    ctx: &dyn engine::BoundedReads,
    org: Id,
    mut doc: Document,
    warnings: &mut Vec<Notice>,
) -> Result<Vec<Document>> {
    let h = TaxInvoiceHeader::F;
    let key = ContractKey {
        counterparty: doc.header.read(h.counterparty)?.map(|c| c.id()),
        contract: doc.header.read(h.contract)?.map(|c| c.id()),
    };
    if !doc.header.blank_at(h.reason_type) || !outside_export(ctx, key, doc.date)? {
        return Ok(vec![doc]);
    }
    let mut goods = Vec::new();
    let mut services = Vec::new();
    let mut unknown = false;
    for row in std::mem::take(doc.rows_mut(ROWS)) {
        if row_is_service(ctx, &row)? {
            services.push(row);
        } else {
            unknown |= row.read(InvoiceRow::F.item)?.is_none();
            goods.push(row);
        }
    }
    if unknown && services.is_empty() {
        warnings.push(Notice::new(VatRunNotice::NonresidentTypeGuessed, format!(
            "ПН нерезидентові на {} складено з типом причини 02 «Неплатник» — як на товар, переданий в Україні: що саме оплачено, програма не знає. Якщо передоплата — за послуги з місцем постачання в Україні, змініть тип причини на 21 до реєстрації (п. 8, 12 Порядку № 1307)",
            kernel::format_date_ua(doc.date)
        )));
    }
    if goods.is_empty() || services.is_empty() {
        *doc.rows_mut(ROWS) = if services.is_empty() { goods } else { services };
        return Ok(vec![doc]);
    }
    let mut second = Document::new(TAX_INVOICE, org, doc.date);
    second.header = doc.header.clone();
    second.based_on = doc.based_on;
    second.comment = doc.comment.clone();
    *doc.rows_mut(ROWS) = goods;
    *second.rows_mut(ROWS) = services;
    Ok(vec![doc, second])
}
