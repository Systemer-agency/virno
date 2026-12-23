//! Documents of the module: one folder per document type with everything about it (the metadata,
//! the recalculation, the checks, the posting and its print forms in `print/`).
//!
//! * money documents: «Надходження на банківський рахунок» [`cash.bank_receipt`], «Списання з
//!   банківського рахунку» [`cash.bank_payment`], «Прибутковий касовий ордер» [`cash.receipt`],
//!   «Видатковий касовий ордер» [`cash.expense`], with one implementation, [`money_common`],
//!   parameterized by the spec in the folder of each type;
//! * «Авансовий звіт» [`cash.advance_report`];
//! * «Купівля валюти» [`cash.currency_purchase`] and «Продаж валюти» [`cash.currency_sale`], which
//!   share [`currency_exchange`].
//!
//! [`common`] holds the helpers that several documents share: the check of the money available
//! before posting, balance previews and the subconto of a payment's accounts. The print form of
//! every primary document has the mandatory details of Art. 9 of Law 996-XIV.

pub mod advance_report;
pub mod bank_payment;
pub mod bank_receipt;
pub mod cash_expense;
pub mod cash_receipt;
pub mod common;
pub mod currency_exchange;
pub mod currency_purchase;
pub mod currency_sale;
pub mod money_common;

pub use advance_report::AdvanceReport;
pub use bank_payment::BANK_PAYMENT;
pub use bank_receipt::BANK_RECEIPT;
pub use cash_expense::CASH_EXPENSE;
pub use cash_receipt::CASH_RECEIPT;
pub use currency_purchase::CurrencyPurchase;
pub use currency_sale::CurrencySale;
pub use money_common::{MoneyDocSpec, MoneyDocument};

use engine::ModuleBuilder;
use engine::app::DocDecl;
use engine::stock::MovesStock;

use advance_report::AdvanceReportKind;
use bank_payment::model::BankPayment;
use bank_receipt::model::BankReceipt;
use cash_expense::model::CashExpense;
use cash_receipt::model::CashReceipt;
use money_common::based_on_other_modules as other_bases;

/// All money document specs, in the order of the section page.
pub const MONEY_DOCS: [&MoneyDocSpec; 4] =
    [&BANK_RECEIPT, &BANK_PAYMENT, &CASH_RECEIPT, &CASH_EXPENSE];

/// Spec of a money document type by code.
pub fn money_spec(doc_type: &str) -> Option<&'static MoneyDocSpec> {
    MONEY_DOCS.iter().copied().find(|s| s.code == doc_type)
}

/// The mirror rule of the core whose legal operations are an advance to an accountable person, its
/// return and the advance report (372, Положення НБУ № 148 п. 41–46). The mirror rules of other
/// modules name the money documents by their capabilities themselves (`legal_path_of`): the payment
/// of a local tax (localtax, 641), a loan received and repaid (finance, 50, 60, 684), the payment
/// of wages (payroll, 661, 663).
const ACCOUNTABLE_RULE: &str = "engine.accountable_matches_ledger";

/// A money document built from the spec, with what the four types share:
/// * «Інша операція» lets the user enter the corresponding account of an entry, so the registers of
///   the mirrors that allow such a side join the `related` of the type (`DocDecl::typed_side`);
/// * the legal operations of the core mirrors: settlements with counterparties for a payment or a
///   receipt, and the money of the cash desks and the bank accounts (Закон № 996-XIV ст. 8 ч. 5;
///   Положення НБУ № 148).
fn money_document<'m>(m: &'m mut ModuleBuilder<'_>, spec: &'static MoneyDocSpec) -> DocDecl<'m> {
    m.document(MoneyDocument(spec))
        .typed_side(engine::Place::MoneyDoc)
        .legal_paths(engine::settlements::register::RULES)
        .legal_paths(engine::cash::register::RULES)
        // A payment, a refund, «Інша операція» and a payment under a financial contract in a
        // currency settle currency items: the difference is the calculator's.
        .legal_path(engine::fx::by_calculator::FX_DIFFERENCE_BY_CALCULATOR)
}

/// Registers the document types in the order of the section page, and the sequence of the cash
/// orders. The bank documents are described by their structures: the rule «тіло відповідає
/// структурі» reads every stored body. For the invariants of the bank documents' structures (the
/// purpose of a payment instruction, the amounts of the acquiring) and the typed factories «на
/// підставі» (a refund of a bank receipt, the money of an advance report, the documents of other
/// modules, [`money_common::based_on_other_modules`]), see `engine::typed::aggregate`.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    // The derived «Ставка ПДВ» of the money documents.
    m.derive_rule(
        money_common::PAYMENT_VAT_RATE_RULE,
        engine::meta::derived::or_gone(money_common::derive_payment_vat_rate),
    );
    // «Договір» of a payment of an invoice for payment
    m.derive_rule(
        money_common::INVOICE_CONTRACT_RULE,
        engine::meta::derived::or_gone(money_common::derive_invoice_contract),
    );
    // «Видати» of «Видатковий касовий ордер»
    m.derive_rule(
        money_common::ISSUED_TO_RULE,
        engine::meta::derived::or_gone(money_common::derive_issued_to),
    );
    // «Валюта добових» and «Днів добових» of «Авансовий звіт»
    m.derive_rule(
        advance_report::PER_DIEM_CURRENCY_RULE,
        engine::meta::derived::or_undecided(advance_report::derive_per_diem_currency),
    );
    m.derive_rule(
        advance_report::PER_DIEM_DAYS_RULE,
        engine::meta::derived::or_gone(advance_report::derive_per_diem_days),
    );
    m.derive_rule(
        advance_report::PER_DIEM_ITEM_RULE,
        engine::meta::derived::or_gone(advance_report::derive_per_diem_item),
    );
    // «Надходження на банківський рахунок»
    other_bases(
        money_document(m, &BANK_RECEIPT)
            .typed::<BankReceipt>()
            .invariants()
            .based_on::<AdvanceReportKind>(),
    );
    // «Списання з банківського рахунку»: a refund of a bank receipt; an advance to an accountable person
    other_bases(
        money_document(m, &BANK_PAYMENT)
            .legal_path(ACCOUNTABLE_RULE)
            .typed::<BankPayment>()
            .invariants()
            .based_on::<BankReceipt>()
            .based_on::<AdvanceReportKind>(),
    );
    // «Прибутковий касовий ордер»: the return of an advance
    other_bases(
        money_document(m, &CASH_RECEIPT)
            .legal_path(ACCOUNTABLE_RULE)
            .typed::<CashReceipt>()
            .based_on::<AdvanceReportKind>(),
    );
    // «Видатковий касовий ордер»: an advance to an accountable person
    other_bases(
        money_document(m, &CASH_EXPENSE)
            .legal_path(ACCOUNTABLE_RULE)
            .typed::<CashExpense>()
            .based_on::<AdvanceReportKind>(),
    );
    // The hryvnia equivalent of a currency amount: «100,00 USD × 41,25 = 4 125,00 грн».
    money_common::explain::register(m);
    // «Авансовий звіт»: settlements with a supplier paid by an accountable person and the goods
    // they bought (the mirrors of the core); for an expense paid to a seller who is not a VAT payer
    // (п. 198.6 ПКУ), mod-vat refers to the report by its capability `ADVANCE_REPORT`.
    m.document(AdvanceReport)
        .legal_path(ACCOUNTABLE_RULE)
        .legal_paths(engine::settlements::register::RULES)
        .moves_stock()
        .typed::<AdvanceReportKind>()
        .invariants()
        .based_on::<CashExpense>()
        .based_on::<BankPayment>();
    // «Купівля / Продаж валюти»: the money of the bank accounts; the exchange books its result
    // only (`engine.currency_exchange_net`, НП(С)БО 15 п. 6.8, НП(С)БО 16 п. 9.6)
    m.document(CurrencyPurchase)
        .legal_paths(engine::cash::register::RULES)
        .legal_path(engine::fx::exchange::CURRENCY_EXCHANGE_NET)
        .typed::<currency_purchase::model::CurrencyPurchase>()
        .invariants();
    m.document(CurrencySale)
        .legal_paths(engine::cash::register::RULES)
        .legal_path(engine::fx::exchange::CURRENCY_EXCHANGE_NET)
        .typed::<currency_sale::model::CurrencySale>()
        .invariants();
    // The receipt and expense cash orders are the sequence of the cash orders of the core.
    m.contribute::<engine::cash::CashOrderSeries>(engine::cash::OrderSeries {
        receipt: CASH_RECEIPT.code,
        expense: CASH_EXPENSE.code,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ops::Op;

    #[test]
    fn codes_are_unique_per_document() {
        for spec in MONEY_DOCS {
            let ops = spec.ops;
            let mut codes: Vec<&str> = ops.iter().map(|o| o.code()).collect();
            codes.sort();
            codes.dedup();
            assert_eq!(codes.len(), ops.len());
            let dir = ops[0].direction();
            assert!(ops.iter().all(|o| o.direction() == dir));
        }
    }

    #[test]
    fn parse_respects_allowed_list() {
        assert_eq!(Op::parse("OTHER", bank_receipt::OPS), Some(Op::OtherIncome));
        assert_eq!(
            Op::parse("OTHER", bank_payment::OPS),
            Some(Op::OtherExpense)
        );
        assert_eq!(Op::parse("TAX_PAYMENT", cash_expense::OPS), None);
        assert_eq!(Op::parse("nonsense", bank_payment::OPS), None);
    }
}
