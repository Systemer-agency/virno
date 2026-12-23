//! «Надходження товарів і послуг»:
//! * goods Dt 281 Ct 631 (net), VAT Dt 644 Ct 631; services Dt 23/91/92/93 (expense item) Ct 631;
//! * advance offset Dt 631 Ct 371 on `min(advance issued, total)`;
//! * `stock` (+, batch = this document), `settlements` (+, supplier), `vat_events` (in, shipment).
//!
//! The metadata is in `meta.rs`, the checks in `invariants.rs`, the posting in `posting.rs`, and
//! the handling of goods received into a shop at sale prices in `shop_receipt.rs`.

mod invariants;
mod meta;
pub mod model;
pub(crate) mod posting;
mod shop_receipt;

pub mod print {
    pub mod goods_receipt;
}

use engine::analytics::DraftAddress;
use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};

use super::common::{
    GOODS, SERVICES, forced_vat_mode_states, non_payer_supplier_warning, recalc_tables,
    single_tax_nonresident_services_warning,
};
use super::customs_declaration::declarations_of_receipt;
use crate::model::choice::is_foreign_receipt;
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptGoodsRow};
use shop_receipt::recalc_retail;

/// Default expense account of purchased services.
pub const DEFAULT_SERVICE_ACCOUNT: &str = engine::acc::ADMINISTRATIVE_EXPENSES.code();

/// Hidden field of a service row: the account the rule gave it (`fill`). While the row's
/// account equals it, the account follows the expense item and the division; an account the
/// accountant chose stays.
pub(crate) const ACCOUNT_AUTO: &str = model::ReceiptServiceRow::F.account_auto.name();

/// Accounts acceptable for purchased services (with sub-accounts).
const SERVICE_ACCOUNTS: &[&str] = &[
    engine::acc::PRODUCTION.code(),
    engine::acc::OVERHEADS.code(),
    engine::acc::ADMINISTRATIVE_EXPENSES.code(),
    engine::acc::SELLING_EXPENSES.code(),
    engine::acc::OTHER_OPERATING_EXPENSES.code(),
];

/// Row flag of a receipt: the warehouse is a shop at sale prices. Filled by `fill`; the
/// columns of the sale price are shown only on such rows (a wholesale organization does not see
/// retail columns).
pub const SALE_STORE_FLAG: &str = model::ReceiptGoodsRow::F.sale_store.name();

/// Whether an account suits purchased services.
pub fn is_service_account(account: &str) -> bool {
    SERVICE_ACCOUNTS.iter().any(|p| account.starts_with(p)) && !account.is_empty()
}

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(PurchaseReceiptType)
        .legal_paths(legal::DEAL)
        .moves_stock()
        // A purchase from a supplier who is not a VAT payer, «Без ПДВ» (п. 198.6 ПКУ): mod-vat
        // names the receipt by its capability `GOODS_RECEIPT`.
        .typed::<PurchaseReceipt>()
        .invariants();
    // The derived «Роздрібна ціна» of a row into a shop at sale prices.
    m.derive_rule(
        shop_receipt::RETAIL_PRICE_RULE,
        engine::meta::derived::offers(shop_receipt::derive_retail_price),
    );
    m.derive_force(
        shop_receipt::RETAIL_PRICE_RULE,
        std::sync::Arc::new(shop_receipt::force_retail_price),
    );
}

/// «Надходження товарів і послуг» — see the module documentation.
pub struct PurchaseReceiptType;

impl DocumentType for PurchaseReceiptType {
    /// The withdrawal rule reads the receipt's posted customs declarations (`customs_declaration`,
    /// field `receipt`) by the reference key: «мито й акциз віднесено до собівартості цієї партії».
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    /// [`Phase::Edit`]: warnings about the supplier, the services and the contract terms.
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Edit {
            return Ok(());
        }
        out.notices(non_payer_supplier_warning(ctx, doc)?);
        out.notices(single_tax_nonresident_services_warning(ctx, doc)?);
        out.notices(disputed_recipient_rate_warning(ctx, doc)?);
        out.notices(super::common::contract_terms_warnings(ctx, doc)?);
        // A natural person who sells goods makes the buyer the tax agent (п. 173.3 ПКУ). A
        // nonresident individual and a ФОП selling a vehicle get warnings.
        // saturate(input): `check` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let goods = doc.table_draft(PurchaseReceiptTables::F.goods).value;
        let purchase = engine::movable_sale::Purchase::of_rows(&goods, |row| match row.item {
            Some(item) => engine::movable_sale::is_vehicle_item(ctx, item.id()),
            None => Ok(false),
        })?;
        out.notices(engine::movable_sale::seller_warnings(
            ctx,
            doc.header
                .read(PurchaseReceiptHeader::F.counterparty)?
                .map(|r| r.id()),
            PurchaseReceiptHeader::F.counterparty.name(),
            &doc.header,
            purchase,
        )?);
        Ok(())
    }

    /// Checks the customs declarations based on the receipt (other documents). [`Phase::Withdraw`]
    /// refuses while one is posted ([`unpost_refusal`]). Posting warns while none is
    /// ([`missing_customs_warning`]) and says whether to draw up a tax invoice of type 14 on the
    /// services of a nonresident (`common::reverse_charge_warning`).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Withdraw => unpost_refusal(ctx, doc),
            Phase::Commit if out.shows_warnings() => {
                out.notices(missing_customs_warning(ctx, doc)?);
                out.notices(super::common::reverse_charge_warning(ctx, doc)?);
                out.notices(negative_cover_warnings(ctx, doc)?);
                Ok(())
            }
            Phase::Commit | Phase::Edit => Ok(()),
        }
    }

    fn view(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        out: &mut DocView,
    ) -> Result<()> {
        out.states(forced_vat_mode_states(ctx, doc)?);
        // Under a blank «Оплатити до», shows the date that follows from the contract.
        out.states(super::common::due_date_state(ctx, doc)?);
        Ok(())
    }

    /// The hryvnia VAT base and VAT of a document in its contract's currency (`totals.baseUah`,
    /// `totals.vatUah`) come from the document's own supply events. The advance it offsets changes
    /// them, so they are derived again before every posting, including a group repost after the
    /// advance has changed (`common::put_uah_vat`).
    fn derive_totals(&self, ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
        super::common::put_uah_vat(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let (org, date) = (doc.org, doc.date);
        let address = model::ReceiptServiceRow::F.expense;
        for row in doc.rows_mut(SERVICES) {
            // Keeps an account the accountant chose. An account set by the rule follows the row's
            // item and division: the shop's «Електроенергія» must not keep 92 from the item once
            // the division is chosen.
            if let Some(account) = row.address_account(address)
                && account != row.text_at(model::ReceiptServiceRow::F.account_auto)?
            {
                continue;
            }
            let item = row
                .address_value(address, engine::kinds::ExpenseItem::CODE)
                .map(|i| i.to_string());
            let division = row
                .address_value(address, engine::kinds::Division::CODE)
                .map(|d| d.to_string());
            let by_rule = engine::costs::function_account(
                ctx,
                &org,
                date,
                item.as_deref(),
                division.as_deref(),
            )?
            .map(|m| m.account().to_string())
            .filter(|a| is_service_account(a))
            .unwrap_or_else(|| DEFAULT_SERVICE_ACCOUNT.to_string());
            row.set_address_account(address, Some(&by_rule));
            row.put(ACCOUNT_AUTO, by_rule);
        }
        recalc_tables(ctx, doc, &[GOODS, SERVICES])?;
        recalc_retail(ctx, doc)?;
        // Computes the taxes of a natural-person seller (п. 173.3 ПКУ) on the document total
        // (hryvnias only: the invariants reject a contract in a foreign currency).
        let total = crate::documents::model::TradeTotals::F.total.name();
        let price = Amount::new(doc.totals.get_decimal(total)?);
        let counterparty = doc
            .header
            .read(PurchaseReceiptHeader::F.counterparty)?
            .map(|r| r.id());
        engine::movable_sale::fill(ctx, date, counterparty, &mut doc.header, price)
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Refuses to unpost a receipt, or mark it for deletion, while a customs declaration based on it is
/// posted, because the declaration's duty and excise are in the cost of the batch.
fn unpost_refusal(ctx: &dyn PostingReads, doc: &Document) -> Result<()> {
    let declarations = declarations_of_receipt(ctx, &doc.id)?;
    if declarations.is_empty() {
        return Ok(());
    }
    let mut titles = Vec::new();
    for d in &declarations {
        titles.push(
            ctx.document_title(&d.id)?
                .unwrap_or_else(|| d.number.clone()),
        );
    }
    Err(Error::business(format!(
        "На підставі надходження проведено {}: мито й акциз віднесено до собівартості цієї партії. Спершу скасуйте проведення митної декларації.",
        titles.join(", ")
    )))
}

/// Warns about the recipient's 7 % on a nonresident's services of a kind that the core's list marks
/// as a disputed reading (`vat_nonresident_reduced_services` from 01.04.2024: the adapted films,
/// since п. 208.2 ПКУ still names «абзацами четвертим - шостим»). The document says what the
/// literal reading costs ([`engine::vat::disputed_reduced_rate_warning`]) on the volume of those
/// rows in hryvnias (at the NBU rate on the document date for a contract in a currency).
fn disputed_recipient_rate_warning(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Vec<Notice>> {
    if !super::common::charges_recipient_vat(ctx, doc)? {
        return Ok(Vec::new());
    }
    let currency = doc
        .header
        .text_at(super::model::PricesFields::F.currency_code)?;
    let currency = currency.trim();
    let mut base = Amount::ZERO;
    let mut first: Option<usize> = None;
    for (i, row) in doc.rows(SERVICES).iter().enumerate() {
        let Some(item) = row.read(model::ReceiptServiceRow::F.item)?.map(|r| r.id()) else {
            continue;
        };
        let kind = match ctx.catalog_item_opt(&item)? {
            Some(card) => card
                .data
                .read(engine::core_catalogs::ItemData::F.reduced_service)?,
            None => None,
        };
        if !engine::vat::recipient_rate_disputed(ctx, doc.date, kind)? {
            continue;
        }
        // The row amount is `price × qty` (a read-only field).
        let line = crate::documents::model::LineFields::F;
        let (Some(qty), Some(price)) = (row.read(line.qty)?, row.read(line.price)?) else {
            continue;
        };
        let amount = price * qty;
        base += if currency.is_empty() || currency == engine::info::UAH {
            amount
        } else {
            ctx.to_uah(currency, amount, doc.date)?
        };
        first.get_or_insert(i);
    }
    let Some(i) = first else {
        return Ok(Vec::new());
    };
    Ok(vec![
        engine::vat::disputed_reduced_rate_warning(ctx, doc.date, base)?
            .at(format!("{SERVICES}[{i}].item")),
    ])
}

/// The warnings under the goods rows that cover a negative balance of their item on the warehouse
/// (`engine::stock::negative_cover_warnings`).
fn negative_cover_warnings(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Vec<engine::notice::Notice>> {
    let Some(warehouse) = doc.header.read(PurchaseReceiptHeader::F.warehouse)? else {
        return Ok(Vec::new());
    };
    engine::stock::negative_cover_row_warnings(
        ctx,
        doc,
        (GOODS, model::ReceiptGoodsRow::F.item.name()),
        "Товари",
        warehouse.id(),
    )
}

/// Warns about a posted import receipt with goods (a nonresident supplier or a contract in a
/// foreign currency, [`crate::model::choice::is_foreign_receipt`]) while no posted customs
/// declaration is based on it. VAT and duty on importation are not recorded yet: the customs
/// declaration gives the tax liability and credit, and the duty in the cost of the batch (ПКУ
/// пп. «в» п. 185.1, п. 187.8, 198.2, 201.12, ст. 206; мито — у первісній вартості, П(С)БО 9 п. 9).
///
/// Not blocking; the date of the declaration is not restricted. It is a warning of the posting (it
/// reads other documents), given after the document's movements are written.
fn missing_customs_warning(ctx: &dyn PostingReads, doc: &Document) -> Result<Vec<Notice>> {
    if !doc.is_posted()
        || doc.rows(GOODS).is_empty()
        || !is_foreign_receipt(ctx, doc)?
        || !declarations_of_receipt(ctx, &doc.id)?.is_empty()
    {
        return Ok(Vec::new());
    }
    Ok(vec![Notice::new(
        TradeNotice::CustomsDeclarationMissing,
        "ПДВ і мито при ввезенні ще не відображено: створіть митну декларацію на підставі цього надходження («Митна декларація (імпорт)»)",
    )])
}
