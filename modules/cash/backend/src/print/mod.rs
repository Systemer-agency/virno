//! Print forms of the module.
//! A form lives in the folder of its document (`documents/<code>/print/`) or report
//! (`reports/<code>/print/`); this folder holds what several forms share ([`common`], and
//! [`cash_order`] for КО-1 and КО-2). Templates live in `modules/cash/backend/templates/`.
//!
//! | Form | Target | Source of the layout |
//! |---|---|---|
//! | `cash.receipt_order` | `cash.receipt` | КО-1, додаток 2 до Положення НБУ № 148 |
//! | `cash.payment_order` | `cash.expense` | КО-2, додаток 3 до Положення НБУ № 148 |
//! | `cash.payment_instruction` | `cash.bank_payment` | п. 37 розд. II і додаток до Інструкції НБУ № 163; з валютного рахунку — п. 14 Положення НБУ № 216 |
//! | `cash.advance_report` | `cash.advance_report` | Наказ Мінфіну № 841 (ред. наказу № 239) |
//! | `cash.book_sheet` | report `cash.book` | КО-4, додаток 5 до Положення НБУ № 148 |
//! | `cash.currency_application` | `cash.currency_purchase`, `cash.currency_sale` | заява клієнта банку |
//!
//! Every form is the default one of its target.

pub(crate) mod cash_order;
pub(crate) mod common;

use engine::ModuleBuilder;

use crate::documents::advance_report::print::advance_report::AdvanceReportForm;
use crate::documents::bank_payment::print::payment_instruction::PaymentInstruction;
use crate::documents::cash_expense::print::cash_payment_order::CashPaymentOrder;
use crate::documents::cash_receipt::print::cash_receipt_order::CashReceiptOrder;
use crate::documents::currency_purchase::print::currency_application::CurrencyApplication;
use crate::reports::cash_book::print::cash_book_sheet::CashBookSheet;

/// Registers the print forms, each from the folder of its document or report, in the order of the
/// table above, because the form registry keeps this order (the list of forms, the print samples).
/// The documents and reports, meanwhile, are registered earlier, in their own registries.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.print_form(CashReceiptOrder)
        .print_form(CashPaymentOrder)
        .print_form(PaymentInstruction)
        .print_form(AdvanceReportForm)
        .print_form(CashBookSheet)
        .print_form(CurrencyApplication);
}
