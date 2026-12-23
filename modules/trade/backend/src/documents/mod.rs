//! Trade documents: one folder per document type with everything about it (the metadata, the
//! recalculation, the checks, the posting and its print forms in `print/`). [`common`] holds the
//! rules that several documents share, and [`fields`] the field metadata they share.
//!
//! Every primary document carries the mandatory details of Art. 9 of Law 996-XIV in its print form;
//! `crate::print` registers the forms in the order of the menu.

pub mod additional_costs;
pub mod claim_assignment;
pub mod common;
pub mod customer_invoice;
pub mod customer_return;
pub mod customs_declaration;
pub mod debt_offset;
pub mod debt_transfer;
pub mod fields;
pub mod model;
pub mod purchase_adjustment;
pub mod purchase_receipt;
pub mod refund_demand;
pub mod sales_adjustment;
pub mod sales_invoice;
pub mod succession;
pub mod supplier_return;
pub mod transport_note;

pub use additional_costs::AdditionalCosts;
pub use claim_assignment::ClaimAssignment;
pub use customer_invoice::CustomerInvoice;
pub use customer_return::CustomerReturn;
pub use customs_declaration::CustomsDeclaration;
pub use debt_offset::DebtOffset;
pub use debt_transfer::DebtTransfer;
pub use purchase_adjustment::PurchaseAdjustment;
pub use purchase_receipt::PurchaseReceipt;
pub use refund_demand::RefundDemand;
pub use sales_adjustment::SalesAdjustment;
pub use sales_invoice::SalesInvoice;
pub use succession::Succession;
pub use supplier_return::SupplierReturn;
pub use transport_note::TransportNote;

use engine::ModuleBuilder;

/// Document type codes.
pub mod codes {
    pub const CUSTOMER_INVOICE: &str = "trade.customer_invoice";
    pub const SALES_INVOICE: &str = "trade.sales_invoice";
    pub const CUSTOMER_RETURN: &str = "trade.customer_return";
    pub const SALES_ADJUSTMENT: &str = "trade.sales_adjustment";
    pub const PURCHASE_RECEIPT: &str = "trade.purchase_receipt";
    pub const PURCHASE_ADJUSTMENT: &str = "trade.purchase_adjustment";
    pub const ADDITIONAL_COSTS: &str = "trade.additional_costs";
    pub const SUPPLIER_RETURN: &str = "trade.supplier_return";
    pub const DEBT_OFFSET: &str = "trade.debt_offset";
    pub const REFUND_DEMAND: &str = "trade.refund_demand";
    pub const DEBT_TRANSFER: &str = "trade.debt_transfer";
    pub const CLAIM_ASSIGNMENT: &str = "trade.claim_assignment";
    pub const SUCCESSION: &str = "trade.succession";
    pub const CUSTOMS_DECLARATION: &str = "trade.customs_declaration";
    pub const TRANSPORT_NOTE: &str = "trade.transport_note";
}

/// Registers the document types in the order of the menu.
///
/// Trade documents are the legal operations of core rules («операція → документ»), and each type
/// declares them on its handle ([`legal`]): the rules of the VAT base over `vat_events`; the
/// mirrors of the settlements with customers and suppliers (36, 63, 37, 68 — Інструкція № 291) and
/// of the stock (the accounts of class 2 per warehouse and item, МР № 2 п. 5.3,
/// `engine::stock::MovesStock`). The core names only its own documents and does not spell out the
/// codes of the modules. For a customer return at the cost of its sale
/// (`inventory.return_cost_from_sale`) and a purchase into a store at sale prices
/// (`retail.stock_matches_ledger`), the owners of the rules themselves name these documents by
/// their capabilities.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The derived «Ціни» of the trade documents.
    m.derive_rule(
        common::vat::VAT_MODE_RULE,
        engine::meta::derived::or_gone(common::vat::derive_vat_mode),
    );
    m.derive_force(
        common::vat::VAT_MODE_RULE,
        std::sync::Arc::new(common::vat::force_vat_mode),
    );
    m.derive_rule(
        common::rows::ITEM_PRICE_RULE,
        engine::meta::derived::offers(common::rows::derive_item_price),
    );
    m.derive_rule(
        common::returns::WAREHOUSE_RULE,
        engine::meta::derived::offers(common::returns::derive_warehouse),
    );
    m.derive_rule(
        fields::ADJUSTMENT_RECEIVING_ACCOUNT,
        engine::meta::derived::offers(sales_adjustment::derive_receiving_account),
    );
    customer_invoice::register(m);
    sales_invoice::register(m);
    customer_return::register(m);
    sales_adjustment::register(m);
    purchase_receipt::register(m);
    supplier_return::register(m);
    purchase_adjustment::register(m);
    additional_costs::register(m);
    debt_offset::register(m);
    refund_demand::register(m);
    debt_transfer::register(m);
    claim_assignment::register(m);
    succession::register(m);
    customs_declaration::register(m);
    transport_note::register(m);
}

/// The codes of the core rules (and of the VAT module's rules) for which the trade documents are
/// legal operations.
pub(crate) mod legal {
    /// An exchange difference on the document date is the calculator's: a return and a decrease of
    /// the price under a currency contract settle the debt.
    pub use engine::fx::by_calculator::FX_DIFFERENCE_BY_CALCULATOR as FX_DIFFERENCE;
    /// The VAT of the settlements matches the VAT events.
    pub use engine::settlements::invariants::SETTLEMENTS_VAT_MATCHES_EVENTS as SETTLEMENTS_VAT;
    /// The VAT events of a document match its totals (the VAT base over `vat_events`).
    pub use engine::vat::invariants::VAT_EVENTS_MATCH_DOCUMENT_TOTALS as VAT_EVENTS;
    /// The VAT rate of a row is valid on the document date.
    pub use engine::vat::invariants::VAT_RATE_VALID_ON_DATE as VAT_RATE;
    /// The ledger mirror of the settlements: the amount.
    pub const SETTLEMENTS: &str = engine::settlements::register::AMOUNT_RULE.code;
    /// The ledger mirror of the settlements: the amount in the currency.
    pub const SETTLEMENTS_CURRENCY: &str = engine::settlements::register::CURRENCY_RULE.code;
    /// The rules of a deal with VAT (a sale, a purchase and their returns): its VAT events, the VAT
    /// of its settlements, the rates of its rows and its settlements, in hryvnias and in the
    /// currency.
    pub const DEAL: &[&str] = &[
        VAT_EVENTS,
        SETTLEMENTS_VAT,
        VAT_RATE,
        SETTLEMENTS,
        SETTLEMENTS_CURRENCY,
    ];
    /// The rules of an adjustment of a sale: the rates of its rows and its settlements.
    pub const ADJUSTMENT: &[&str] = &[VAT_RATE, SETTLEMENTS, SETTLEMENTS_CURRENCY];
}
