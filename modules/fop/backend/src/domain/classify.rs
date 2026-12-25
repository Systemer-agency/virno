//! Classifies a money movement for the books of a single tax payer as income, a refund, passive
//! income, not income or a paid expense. It goes by the nature of the money that its module
//! declared (the core register `money_nature`), the policy and a manual override. It is pure: the
//! facts come from `queries::income::fact`. The match over [`MoneyNature`] is complete, without `_`
//! and without the operation codes of another module, so a new nature does not compile here without
//! its branch.
//!
//! * Income is the money received (п. 292.1 ПКУ). It is not loans, refunds from a supplier, own
//!   funds, internal transfers (пп. 1 п. 292.1), currency exchange, an exchange difference
//!   (п. 292.5), or the return of a loan or a deposit. Passive income of a ФОП is not income either
//!   (п. 292.1, the paragraphs about a ФОП; п. 292.11 ПКУ); that of a legal entity is, except
//!   dividends from other taxpayers (пп. 10 п. 292.11).
//! * Money of the Pension Fund and other social insurance funds is not income (пп. 4 п. 292.11).
//! * The income date of a sale paid by card with a fiscal check is the date of the check (option
//!   `cardPaymentIncomeDate`, `CHECK_DATE` by default; ЗІР 107.01.03 № 44181) or the date the
//!   acquirer credits the money (`ACCOUNT_CREDIT_DATE`, the letter of п. 292.6). The income is the
//!   whole amount of the sale, the commission included.
//! * An unknown movement of money is «Потребує класифікації», not a silent «Інший дохід»: the
//!   closing of the month (`fop.income_check`) asks to classify it.
//! * For a VAT payer (3 %) the income is without VAT (п. 292.1 ПКУ).
//! * A prepayment refunded to a buyer reduces the income (ЗІР 107.01); its period is decided by the
//!   calculator of the income book.

use engine::cash::MoneyNature;
use engine::core_catalogs::OrgKind;
use engine::kinds::{Counterparty, Employee, Kved, Tax};
use engine::prelude::*;
use engine::typed::Ref;

use crate::model::overrides::OverrideKind;
use crate::model::policy::{CardPaymentIncomeDate, FopPolicy};
use crate::model::taxes::FopTax;
use crate::registers::fop_expense::ExpenseKind;
use crate::registers::fop_income::IncomeKind;

/// How a money movement shows in the books.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Class {
    /// Income of a kind (`sale`, `other`, `violation`).
    Income(IncomeKind),
    /// Refund to a customer: reduces income on its date.
    Refund,
    /// Passive income of an individual: shown in the book for reference only.
    Passive,
    /// Not income (own funds, loans, transfers, currency exchange…), with the reason.
    NotIncome(&'static str),
    /// Paid expense (income and expense book).
    Expense(ExpenseKind),
    /// Outflow without a meaning for the books.
    Ignore,
    /// A receipt of an unknown nature (a manual entry against an account without a role): not
    /// income of the book until the accountant classifies it (`fop.receipt.classify`); the month
    /// closing does not pass it.
    NeedsDecision,
}

impl Class {
    pub fn label(&self) -> String {
        match self {
            Class::Income(k) => k.label().to_string(),
            Class::Refund => IncomeKind::Refund.label().to_string(),
            Class::Passive => IncomeKind::Passive.label().to_string(),
            Class::NotIncome(reason) => format!("не дохід ({reason})"),
            Class::Expense(k) => k.label().to_string(),
            Class::Ignore => "не впливає на облік доходів".to_string(),
            Class::NeedsDecision => MoneyNature::NeedsDecision.label().to_string(),
        }
    }
}

/// The facts of one movement of money needed to classify it: a record of the core register
/// `money_nature`.
#[derive(Debug, Clone)]
pub struct CashFact {
    pub recorder: Id,
    pub moment: Moment,
    /// +1 надходження, −1 видаток.
    pub sign: i8,
    /// The hryvnias of the book: the whole sale an acquirer or an agent credits less its
    /// commission (the gross amount of the record), else the hryvnias of the movement.
    pub amount: Amount,
    /// What the money is, declared by the module that moved it.
    pub nature: MoneyNature,
    /// The VAT the amount contains by its document.
    pub vat: Amount,
    pub counterparty: Option<Ref<Counterparty>>,
    /// The employee paid (wages, accountable sums): the payee that is no counterparty.
    pub employee: Option<Ref<Employee>>,
    /// The tax of a payment to the budget and its code.
    pub tax: Option<Ref<Tax>>,
    pub tax_code: String,
    /// The activity (КВЕД) of the income named in the receipt; `None` means the main activity of
    /// the status.
    pub kved: Option<Ref<Kved>>,
}

/// The class of the accountant's stored override (`pri_fop_receipt_overrides.kind`); a code outside
/// the list (`AUTO` is never stored) gives none, so the nature classifies.
fn parse_override(code: &str) -> Option<Class> {
    match OverrideKind::parse(code)? {
        OverrideKind::Auto => None,
        OverrideKind::Sale => Some(Class::Income(IncomeKind::Sale)),
        OverrideKind::Other => Some(Class::Income(IncomeKind::Other)),
        OverrideKind::Violation => Some(Class::Income(IncomeKind::Violation)),
        OverrideKind::Passive => Some(Class::Passive),
        OverrideKind::None => Some(Class::NotIncome("за рішенням бухгалтера")),
        OverrideKind::Refund => Some(Class::Refund),
    }
}

/// Classification of a movement of money. An override wins.
pub fn classify(f: &CashFact, kind: OrgKind, policy: &FopPolicy, over: Option<&str>) -> Class {
    let legal = kind == OrgKind::Legal;
    if let Some(c) = over.and_then(parse_override) {
        return c;
    }
    let inflow = f.sign > 0;
    // By its nature, money coming in is income or not; money going out is a refund of a sale, an
    // expense or nothing for the books.
    let not_income = |reason: &'static str| {
        if inflow {
            Class::NotIncome(reason)
        } else {
            Class::Ignore
        }
    };
    let sale = || {
        if inflow {
            Class::Income(IncomeKind::Sale)
        } else {
            Class::Refund
        }
    };
    let card = policy.card_payment_income_date;
    match f.nature {
        MoneyNature::Sale | MoneyNature::AgentCredit => sale(),
        // The fiscal check is the income (CHECK_DATE), or the crediting is.
        MoneyNature::CardSale => match card {
            CardPaymentIncomeDate::CheckDate => sale(),
            CardPaymentIncomeDate::AccountCreditDate => {
                Class::NotIncome("дохід — датою зарахування коштів від еквайра")
            }
        },
        MoneyNature::AcquirerCredit => match card {
            CardPaymentIncomeDate::CheckDate => not_income("дохід визнано датою фіскального чека"),
            CardPaymentIncomeDate::AccountCreditDate => sale(),
        },
        MoneyNature::OtherIncome => {
            if inflow {
                Class::Income(IncomeKind::Other)
            } else {
                Class::Expense(ExpenseKind::Other)
            }
        }
        // пп. 1 п. 292.1 ПКУ: пасивні доходи не включаються в дохід ФОП; пп. 2 п. 292.1: дохід
        // юрособи — будь-який дохід, зокрема пасивний
        MoneyNature::PassiveIncome => match (inflow, legal) {
            (true, true) => Class::Income(IncomeKind::Other),
            (true, false) => Class::Passive,
            (false, _) => Class::Expense(ExpenseKind::Other),
        },
        // пп. 10 п. 292.11 ПКУ: dividends a legal entity on the single tax receives from other
        // taxpayers, taxed under the Code, are not income. Dividends of a non-resident are outside
        // that rule: the accountant classifies them («Інший дохід»).
        MoneyNature::DividendsReceived => match (inflow, legal) {
            (true, true) => Class::NotIncome("дивіденди від іншого платника податків"),
            (true, false) => Class::Passive,
            (false, _) => Class::Expense(ExpenseKind::Other),
        },
        MoneyNature::OwnFunds => not_income("власні кошти"),
        MoneyNature::InternalTransfer => not_income("переміщення між власними рахунками"),
        MoneyNature::Exchange => not_income("обмін валюти"),
        MoneyNature::Loan => not_income("кредит, позика"),
        MoneyNature::Lending => not_income("повернення позики, депозиту"),
        MoneyNature::Accountable => not_income("повернення підзвітних сум"),
        MoneyNature::Dividends => not_income("повернення дивідендів"),
        // пп. 4 п. 292.11 ПКУ: earmarked money of the Pension Fund and other social insurance funds.
        // Money returned to the fund is no expense of the payer either.
        MoneyNature::StateFunds => {
            not_income("цільові кошти Пенсійного фонду чи іншого державного фонду")
        }
        // курсові різниці доходом не є (п. 292.5 ПКУ)
        MoneyNature::FxDifference => not_income("курсова різниця"),
        MoneyNature::Opening => Class::Ignore,
        MoneyNature::Purchase => {
            if inflow {
                Class::NotIncome("повернення від постачальника")
            } else {
                Class::Expense(ExpenseKind::Goods)
            }
        }
        MoneyNature::Salary => {
            if inflow {
                Class::NotIncome("повернення заробітної плати")
            } else {
                Class::Expense(ExpenseKind::Salary)
            }
        }
        MoneyNature::Tax => match (inflow, FopTax::of_code(&f.tax_code).is_some()) {
            (true, _) => Class::NotIncome("повернення податку"),
            // A single tax payer's own taxes are not an expense of the book.
            (false, true) => Class::Ignore,
            (false, false) => Class::Expense(ExpenseKind::Taxes),
        },
        MoneyNature::BankFee => {
            if inflow {
                Class::NotIncome("повернення комісії банку")
            } else {
                Class::Expense(ExpenseKind::Fees)
            }
        }
        MoneyNature::OtherExpense => {
            if inflow {
                Class::NotIncome("повернення витрат")
            } else {
                Class::Expense(ExpenseKind::Other)
            }
        }
        // Nothing tells the nature, so the accountant decides; it does not silently become «Інший
        // дохід».
        MoneyNature::NeedsDecision => {
            if inflow {
                Class::NeedsDecision
            } else {
                Class::Ignore
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The options of the section as a new organization reads them (their defaults).
    fn typical() -> FopPolicy {
        FopPolicy::from_policy(&AccountingPolicy::default()).unwrap()
    }

    fn fact(nature: MoneyNature, sign: i8) -> CashFact {
        CashFact {
            recorder: Id::new(),
            moment: Moment::start_of(Date::from_ymd_opt(2026, 1, 1).unwrap()),
            sign,
            amount: "100".parse().unwrap(),
            nature,
            vat: Amount::ZERO,
            counterparty: None,
            employee: None,
            tax: None,
            tax_code: String::new(),
            kved: None,
        }
    }

    #[test]
    fn classification_by_the_nature_of_the_money() {
        let p = typical();
        let fop = OrgKind::Fop;
        let c = |n: MoneyNature, sign: i8| classify(&fact(n, sign), fop, &p, None);
        assert_eq!(c(MoneyNature::Sale, 1), Class::Income(IncomeKind::Sale));
        assert_eq!(c(MoneyNature::Sale, -1), Class::Refund);
        // пп. 1 п. 292.1 ПКУ: a transfer between own accounts, a loan and a deposit returned
        assert_eq!(
            c(MoneyNature::InternalTransfer, 1),
            Class::NotIncome("переміщення між власними рахунками")
        );
        assert_eq!(
            c(MoneyNature::Lending, 1),
            Class::NotIncome("повернення позики, депозиту")
        );
        // Interest is passive income of an entrepreneur and income of a legal entity.
        assert_eq!(c(MoneyNature::PassiveIncome, 1), Class::Passive);
        assert_eq!(
            classify(
                &fact(MoneyNature::PassiveIncome, 1),
                OrgKind::Legal,
                &p,
                None
            ),
            Class::Income(IncomeKind::Other)
        );
        // Dividends: not income of a legal entity (пп. 10 п. 292.11), passive of an entrepreneur.
        assert_eq!(c(MoneyNature::DividendsReceived, 1), Class::Passive);
        assert_eq!(
            classify(
                &fact(MoneyNature::DividendsReceived, 1),
                OrgKind::Legal,
                &p,
                None
            ),
            Class::NotIncome("дивіденди від іншого платника податків")
        );
        // Money of the Pension Fund (пп. 4 п. 292.11).
        assert!(matches!(c(MoneyNature::StateFunds, 1), Class::NotIncome(_)));
        assert_eq!(c(MoneyNature::StateFunds, -1), Class::Ignore);
        // п. 292.5: an exchange difference
        assert_eq!(
            c(MoneyNature::FxDifference, 1),
            Class::NotIncome("курсова різниця")
        );
        // no silent «Інший дохід»
        assert_eq!(c(MoneyNature::NeedsDecision, 1), Class::NeedsDecision);
        assert_eq!(
            c(MoneyNature::Purchase, -1),
            Class::Expense(ExpenseKind::Goods)
        );
        let mut own = fact(MoneyNature::Tax, -1);
        own.tax_code = "esv_self".into();
        assert_eq!(classify(&own, fop, &p, None), Class::Ignore);
        // an override wins
        assert_eq!(
            classify(&fact(MoneyNature::Loan, 1), fop, &p, Some("OTHER")),
            Class::Income(IncomeKind::Other)
        );
    }

    /// the card sale of the check is the income (CHECK_DATE), the crediting by the
    /// acquirer is not; under ACCOUNT_CREDIT_DATE the other way round.
    #[test]
    fn the_date_of_the_income_of_a_card_sale_follows_the_policy() {
        let fop = OrgKind::Fop;
        let check = typical();
        let credit = FopPolicy {
            card_payment_income_date: CardPaymentIncomeDate::AccountCreditDate,
            ..typical()
        };
        let c = |n: MoneyNature, p: &FopPolicy| classify(&fact(n, 1), fop, p, None);
        assert_eq!(
            c(MoneyNature::CardSale, &check),
            Class::Income(IncomeKind::Sale)
        );
        assert!(matches!(
            c(MoneyNature::AcquirerCredit, &check),
            Class::NotIncome(_)
        ));
        assert!(matches!(
            c(MoneyNature::CardSale, &credit),
            Class::NotIncome(_)
        ));
        assert_eq!(
            c(MoneyNature::AcquirerCredit, &credit),
            Class::Income(IncomeKind::Sale)
        );
        // A cash on delivery is income on the crediting under either.
        assert_eq!(
            c(MoneyNature::AgentCredit, &check),
            Class::Income(IncomeKind::Sale)
        );
        assert_eq!(
            c(MoneyNature::AgentCredit, &credit),
            Class::Income(IncomeKind::Sale)
        );
    }

    /// Every nature, in and out, of an entrepreneur and a legal entity, under either policy, gets a
    /// class; an unknown movement never silently becomes «Інший дохід».
    #[test]
    fn every_nature_is_classified() {
        let policies = [
            typical(),
            FopPolicy {
                card_payment_income_date: CardPaymentIncomeDate::AccountCreditDate,
                ..typical()
            },
        ];
        for n in MoneyNature::ALL {
            for kind in [OrgKind::Fop, OrgKind::Legal] {
                for p in &policies {
                    for sign in [1, -1] {
                        let c = classify(&fact(*n, sign), kind, p, None);
                        if c == Class::Income(IncomeKind::Other) {
                            assert!(
                                matches!(n, MoneyNature::OtherIncome | MoneyNature::PassiveIncome),
                                "{n:?} {kind:?} {sign}"
                            );
                        }
                    }
                }
            }
        }
    }
}
