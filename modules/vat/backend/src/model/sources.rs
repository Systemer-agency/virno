//! The documents of other modules that the VAT module works with, found by their capabilities
//! (`engine::caps::Cap`). The module names what a source is in VAT terms (the first event of a
//! sale, a purchase, a payment, a return to the supplier, an import, a Z-report, a disposal of
//! assets) and never the type codes of the trade, cash, retail, fuel and assets modules
//! (`cargo xtask check-deps coupling`, `README.md` «Coupling»).

use std::collections::HashSet;

use engine::app::ChoicePredicates;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::settlements::Side;
use engine::typed::Ref;

/// The sources of a tax invoice of the seller: the documents that write its first event (a
/// sale, a customer payment; п. 187.1, 201.1 ПКУ).
pub const FIRST_EVENT: Cap = Cap::VatFirstEvent(Side::Customer);

/// The sources of a tax invoice of type 14: the first event of the recipient of a nonresident's
/// services, that is, the act (purchase) or the payment, whichever is first (п. 187.1, 208.2 ПКУ).
pub const REVERSE_CHARGE: Cap = Cap::VatFirstEvent(Side::Supplier);

/// A purchase of goods and services: the source of an incoming tax invoice and, for the services
/// of a nonresident, of a tax invoice of type 14 (п. 201.1, 208.2 ПКУ).
pub const PURCHASE: Cap = Cap::Supply(Side::Supplier);

/// A purchase of goods and services (`trade.purchase_receipt`): the sample purchase in the module's
/// samples.
pub const GOODS_RECEIPT: Cap = Cap::GoodsReceipt;

/// `@purchasesOf ← <counterparty field>`: the documents of the organization that are a [`PURCHASE`]
/// (any type with the capability: a receipt of goods and services or of non-current assets, an
/// advance report with a supplier, …) from that supplier (the deal party of the document), or from
/// every supplier if the counterparty is blank. The field «Документ надходження» of an incoming tax
/// invoice names any of them: until the field becomes a reference to several types, it is a
/// reference to any document narrowed by this predicate. One condition covers both the purchase and
/// its supplier, so the check of a save reads the purchases of one supplier, not every purchase in
/// the database.
pub const PURCHASES_OF: ChoicePredicate = ChoicePredicate {
    code: "purchasesOf",
    target: "document",
    label: "Закупівля від постачальника",
    eval: purchases_of,
    holds: purchase_of,
};

/// The purchases of the organization `org`, limited to the supplier `supplier` if given.
fn purchases_where(
    ctx: &ReadCtx<'_>,
    org: &Id,
    supplier: Option<Ref<Counterparty>>,
) -> Result<HashSet<Id>> {
    let types = ctx.app().documents_with(PURCHASE);
    if types.is_empty() {
        return Ok(HashSet::new());
    }
    // The heads only: the choice and the check of a save need the ids, not the rows.
    Ok(ctx
        .all_document_heads(&DocFilter {
            org: Some(*org),
            types: Some(types),
            counterparty: supplier.map(|s| s.id()),
            ..Default::default()
        })?
        .into_iter()
        .map(|d| d.id)
        .collect())
}

/// The supplier in the argument: blank means any supplier; a value that is not an id is an error.
fn supplier_of(arg: &Value) -> Result<Option<Id>> {
    Ok(
        match arg.as_str().map(str::trim).filter(|s| !s.is_empty()) {
            // The argument is the counterparty of the document being typed, so text that is not an
            // id gives an error that names the field, not the bare text of the parser.
            Some(s) => Some(s.parse::<Id>().map_err(|_| {
                Error::validation(format!(
                    "Поле «Контрагент»: некоректний ідентифікатор «{s}»"
                ))
            })?),
            None => None,
        },
    )
}

/// [`PURCHASES_OF`] for one document: it reads that document by its key (a [`PURCHASE`] of the
/// organization whose deal party is the supplier), not the supplier's purchases over the whole
/// history.
fn purchase_of(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    let supplier = supplier_of(arg)?;
    let Some(doc) = ctx.document_opt(id)? else {
        return Ok(false);
    };
    if doc.org != *org || !ctx.app().documents_with(PURCHASE).contains(&doc.doc_type) {
        return Ok(false);
    }
    Ok(match supplier {
        None => true,
        Some(s) => engine::document::party::deal_party_id(ctx.app(), &doc)? == Some(s),
    })
}

fn purchases_of(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    // A blank counterparty (none chosen yet) gives the purchases of every supplier; a value that is
    // not an id is an error, not «every supplier».
    purchases_where(ctx, org, supplier_of(arg)?.map(Ref::new))
}

/// Registers the choice predicates of the sources.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ChoicePredicates>(PURCHASES_OF);
}

/// A return of goods to the supplier: the source of an incoming decreasing adjustment
/// (п. 192.1 ПКУ).
pub const SUPPLIER_RETURN: Cap = Cap::SupplyReturn(Side::Supplier);

/// A change of the price of a receipt after the supply (a supplier's discount): the source of an
/// incoming adjustment for the price (п. 192.1 ПКУ), not a return (line 15 does not take it).
pub const PRICE_CHANGE: Cap = Cap::SupplyPriceChange(Side::Supplier);

/// A customs declaration of the import: the basis of the tax credit of imported goods (п. 187.8,
/// 198.2 ПКУ), the alternative offered instead of an incoming tax invoice.
pub const CUSTOMS_IMPORT: Cap = Cap::CustomsImport;

/// A purchase of non-current assets: its supplier's tax invoice, and an adjustment of it, get the
/// non-current asset mark «+» in Д1 (table 2.1 графа 5, table 2.2 графа 3.2 of the form, наказ
/// Мінфіну № 21 у ред. № 400).
pub const ASSET_ACQUISITION: Cap = Cap::AssetAcquisition;

/// The type is a purchase of non-current assets.
pub fn is_asset_acquisition(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, ASSET_ACQUISITION)
}

/// Whether the document type is a source of the seller's first event.
pub fn is_first_event_source(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, FIRST_EVENT)
}

/// Whether the document type is a source of a tax invoice of type 14.
pub fn is_reverse_charge_source(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, REVERSE_CHARGE)
}

/// The type is a purchase of goods and services.
pub fn is_purchase(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, PURCHASE)
}

/// Payment documents among the sources (the rest are shipments): the money documents of the
/// bank and the cash desk.
pub fn is_payment(app: &App, doc_type: &str) -> bool {
    engine::caps::is_money_document(app, doc_type)
}

/// The type is a customs declaration of the import.
pub fn is_customs_import(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, CUSTOMS_IMPORT)
}

/// The type is a Z-report of retail sales (the tax invoice of type 11 of a day).
pub fn is_retail_report(app: &App, doc_type: &str) -> bool {
    app.document_has(doc_type, Cap::RetailDailyReport)
}

/// The customs declaration of the import offered as the alternative of a refusal (the first
/// registered type, none without the trade module).
pub fn customs_import_type(app: &App) -> Option<String> {
    app.documents_with(CUSTOMS_IMPORT).into_iter().next()
}

/// The posted documents of the types with the capability of an organization in a period (none
/// when no module registers such a type).
pub fn posted_with(ctx: &ReadCtx<'_>, org: &Id, period: Period, cap: Cap) -> Result<Vec<Document>> {
    let types = ctx.app().documents_with(cap);
    if types.is_empty() {
        return Ok(Vec::new());
    }
    ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(period.first_day()),
        to: Some(period.last_day()),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })
}
