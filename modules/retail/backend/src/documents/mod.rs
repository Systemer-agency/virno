//! Documents of the module: one folder per document type with everything about it (the metadata,
//! the recalculation, the checks, the posting, its form commands and its print forms in `print/`).
//! [`common`] holds the rules that several documents share, [`fields`] their shared field metadata.
//!
//! The print forms are registered after all the types, in the order of the print samples (the
//! movement documents, the Z-report, the count, the offset of a regrading, the write-off and the
//! surplus); the forms of the reports follow (`reports::register`).

pub mod common;
pub(crate) mod derived;
pub mod fields;
pub mod retail_agent_payment;
pub mod retail_agent_settlement;
pub mod retail_delivery_handover;
pub mod retail_delivery_report;
pub mod retail_delivery_return;
pub mod retail_inventory;
pub mod retail_opening;
pub mod retail_price_setting;
pub mod retail_regrading_offset;
pub mod retail_sales_report;
pub mod retail_surplus;
pub mod retail_transfer_in;
pub mod retail_transfer_out;
pub mod retail_writeoff;

use engine::ModuleBuilder;

/// Codes of the document types.
pub mod codes {
    pub use super::retail_agent_payment::RETAIL_AGENT_PAYMENT;
    pub use super::retail_agent_settlement::RETAIL_AGENT_SETTLEMENT;
    pub use super::retail_delivery_handover::RETAIL_DELIVERY_HANDOVER;
    pub use super::retail_delivery_report::RETAIL_DELIVERY_REPORT;
    pub use super::retail_delivery_return::RETAIL_DELIVERY_RETURN;
    pub use super::retail_inventory::RETAIL_INVENTORY;
    pub use super::retail_opening::RETAIL_OPENING;
    pub use super::retail_price_setting::RETAIL_PRICE_SETTING;
    pub use super::retail_regrading_offset::RETAIL_REGRADING_OFFSET;
    pub use super::retail_sales_report::RETAIL_SALES_REPORT;
    pub use super::retail_surplus::RETAIL_SURPLUS;
    pub use super::retail_transfer_in::RETAIL_TRANSFER_IN;
    pub use super::retail_transfer_out::RETAIL_TRANSFER_OUT;
    pub use super::retail_writeoff::RETAIL_WRITEOFF;

    /// Every document type of the module that moves a store's goods (the legal paths of
    /// `retail.stock`); the documents of the payment agents move settlements and money.
    pub const ALL: &[&str] = &[
        RETAIL_OPENING,
        RETAIL_PRICE_SETTING,
        RETAIL_TRANSFER_IN,
        RETAIL_TRANSFER_OUT,
        RETAIL_SALES_REPORT,
        RETAIL_INVENTORY,
        RETAIL_REGRADING_OFFSET,
        RETAIL_WRITEOFF,
        RETAIL_SURPLUS,
    ];

    /// Documents whose amounts use the average percentage K(t) of their moment.
    pub const RATE_DEPENDENT: &[&str] = &[
        RETAIL_PRICE_SETTING,
        RETAIL_TRANSFER_IN,
        RETAIL_TRANSFER_OUT,
        RETAIL_REGRADING_OFFSET,
        RETAIL_WRITEOFF,
        RETAIL_SURPLUS,
    ];
}

/// Registers the document types in the order of the section page, then their print forms.
///
/// The module's documents are legal operations of the core's mirrors, and each type declares them
/// on its handle: the transfer into a store and the return from it move the warehouse's stock at
/// cost; a Z-report moves the stock of a store at cost and the cash of its cash desk (the revenue
/// in cash, Положення НБУ № 148); «Введення залишків роздрібу» is an opening (the auxiliary account
/// 00).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    derived::register(m);
    retail_opening::register(m);
    retail_transfer_in::register(m);
    retail_sales_report::register(m);
    retail_price_setting::register(m);
    retail_transfer_out::register(m);
    retail_inventory::register(m);
    retail_regrading_offset::register(m);
    retail_writeoff::register(m);
    retail_surplus::register(m);
    retail_agent_payment::register(m);
    retail_agent_settlement::register(m);
    retail_delivery_handover::register(m);
    retail_delivery_report::register(m);
    retail_delivery_return::register(m);

    retail_opening::register_print_forms(m);
    retail_price_setting::register_print_forms(m);
    retail_transfer_in::register_print_forms(m);
    retail_transfer_out::register_print_forms(m);
    retail_sales_report::register_print_forms(m);
    retail_inventory::register_print_forms(m);
    retail_regrading_offset::register_print_forms(m);
    retail_writeoff::register_print_forms(m);
    retail_surplus::register_print_forms(m);
    retail_agent_payment::register_print_forms(m);
    retail_agent_settlement::register_print_forms(m);
    retail_delivery_handover::register_print_forms(m);
    retail_delivery_report::register_print_forms(m);
    retail_delivery_return::register_print_forms(m);
}
