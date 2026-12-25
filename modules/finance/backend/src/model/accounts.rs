//! The module's accounts (Інструкція № 291): loan accounts by currency, long-term accounts whose
//! current part is kept on 611/612, and interest accrual accounts.

use engine::acc;

use super::contract::FinContract;
use super::fin_kind::FinKind;

/// Loan accounts in the national currency and in a foreign currency (Інструкція 291: 501, 503,
/// 505, 601, 603 — у національній валюті; 502, 504, 506, 602, 604 — в іноземній).
pub const LOAN_ACCOUNTS_UAH: &[&str] = &[
    engine::acc::LONG_TERM_BANK_LOANS_UAH.code(),
    engine::acc::DEFERRED_LONG_TERM_BANK_LOANS_UAH.code(),
    engine::acc::OTHER_LONG_TERM_LOANS_UAH.code(),
    engine::acc::SHORT_TERM_BANK_LOANS_UAH.code(),
    engine::acc::DEFERRED_SHORT_TERM_BANK_LOANS_UAH.code(),
];
pub const LOAN_ACCOUNTS_FX: &[&str] = &[
    engine::acc::LONG_TERM_BANK_LOANS_FOREIGN.code(),
    engine::acc::DEFERRED_LONG_TERM_BANK_LOANS_FOREIGN.code(),
    engine::acc::OTHER_LONG_TERM_LOANS_FOREIGN.code(),
    engine::acc::SHORT_TERM_BANK_LOANS_FOREIGN.code(),
    engine::acc::DEFERRED_SHORT_TERM_BANK_LOANS_FOREIGN.code(),
];

/// Long-term liability and asset accounts (their current part is kept on 611/612).
pub fn is_long_term_account(account: &str) -> bool {
    account.starts_with(engine::acc::LONG_TERM_LOANS.code())
        || account.starts_with(engine::acc::LONG_TERM_LEASE_LIABILITIES.code())
        || account == engine::acc::OTHER_LONG_TERM_LIABILITIES.code()
}

/// Other, non-bank loans (Інструкція 291, рахунок 50: 505 «Інші довгострокові позики в національній
/// валюті», 506 — «в іноземній валюті»). The remaining loan accounts of a received loan (501–504,
/// 601–604) are for bank credits.
const NON_BANK_LOAN_ACCOUNTS: &[&str] = &[
    engine::acc::OTHER_LONG_TERM_LOANS_UAH.code(),
    engine::acc::OTHER_LONG_TERM_LOANS_FOREIGN.code(),
];

/// The ledger accounts a contract's accrual goes to, as (debit, credit): Дт 951 Кт 684 for interest
/// on a bank credit, Дт 952 Кт 684 for interest on a finance lease or a non-bank loan, Дт 373 Кт
/// 732 for interest receivable on a loan issued, and Дт 373 Кт 733 for interest on a bank deposit.
/// Інструкція № 291: рахунок 73, 733 — «відсотки, отримані за строковими депозитними вкладами»;
/// рахунок 95, 951 — «відсотків ... за користування кредитами банків»; 952 — «нарахуванням
/// відсотків за договорами кредитування (крім банківських кредитів), фінансової оренди тощо».
pub fn accrual_accounts(c: &FinContract) -> (&'static str, &'static str) {
    if c.kind.is_liability() {
        (interest_expense_account(c), acc::ACCRUED_INTEREST.code())
    } else {
        let income = if c.kind == FinKind::Deposit {
            acc::OTHER_FINANCIAL_OPERATIONS_INCOME.code()
        } else {
            acc::INTEREST_RECEIVED.code()
        };
        (acc::ACCRUED_INCOME.code(), income)
    }
}

/// The expense sub-account for interest on a liability: 951 only for a bank credit.
fn interest_expense_account(c: &FinContract) -> &'static str {
    let bank_credit =
        c.kind == FinKind::LoanReceived && !NON_BANK_LOAN_ACCOUNTS.contains(&c.account().as_str());
    if bank_credit {
        acc::INTEREST_EXPENSE.code()
    } else {
        acc::OTHER_FINANCIAL_EXPENSES.code()
    }
}
