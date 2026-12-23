//! Kind of a financial contract (`contract.finKind`): what the organization owes or is owed,
//! whether interest is charged, the default settlement account.

use engine::acc;
use engine::core_catalogs::CashFlowActivity;
use engine::typed::FieldEnum;

/// Kind of a financial contract (`contract.finKind`). The hints of the values: the
/// meaning, the accounts of Інструкція № 291 and the norm.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FinKind {
    #[value(
        code = "LOAN_RECEIVED",
        label = "Кредит (позика) отримана",
        hint = "Кредит банку чи позика, отримані організацією (ЦКУ ст. 1046, 1054): тіло — 601/602 (до 12 місяців) або 501/502, відсотки — 684"
    )]
    LoanReceived,
    #[value(
        code = "AID_RECEIVED",
        label = "Поворотна фінансова допомога отримана",
        hint = "Поворотна фінансова допомога без процентів (пп. 14.1.257 ПКУ): заборгованість — 685, понад 12 місяців — 55"
    )]
    AidReceived,
    #[value(
        code = "LOAN_ISSUED",
        label = "Позика видана",
        hint = "Позика, видана організацією (ЦКУ ст. 1046): заборгованість позичальника — 377, понад 12 місяців — 183"
    )]
    LoanIssued,
    #[value(
        code = "AID_ISSUED",
        label = "Поворотна фінансова допомога видана",
        hint = "Поворотна фінансова допомога, видана без процентів (пп. 14.1.257 ПКУ): 377, понад 12 місяців — 183"
    )]
    AidIssued,
    #[value(
        code = "DEPOSIT",
        label = "Депозит (банківський вклад)",
        hint = "Банківський вклад (ЦКУ ст. 1058): 352, понад 12 місяців — 143; строком до 3 місяців — еквівалент грошових коштів, 313 (НП(С)БО 1, розд. I п. 3)"
    )]
    Deposit,
    #[value(
        code = "LEASE_IN_FINANCE",
        label = "Фінансова оренда (лізинг) — орендар",
        hint = "Лізинг, де організація — лізингоодержувач (ЦКУ ст. 806, НП(С)БО 14): об'єкт — на балансі, зобов'язання — 531. Вид договору — «З постачальником»"
    )]
    LeaseInFinance,
    #[value(
        code = "LEASE_IN_OPERATING",
        label = "Операційна оренда — орендар",
        hint = "Оренда, де організація — орендар (ЦКУ ст. 759, НП(С)БО 14): об'єкт — за балансом на рахунку 01, орендна плата — витрати і 685. Вид договору — «З постачальником»"
    )]
    LeaseInOperating,
    #[value(
        code = "LEASE_OUT_OPERATING",
        label = "Операційна оренда — орендодавець",
        hint = "Оренда, де організація — орендодавець (ЦКУ ст. 759, НП(С)БО 14): об'єкт лишається на балансі, орендна плата — дохід 713 і 377. Вид договору — «З покупцем»"
    )]
    LeaseOutOperating,
}

/// The codes of all financial contract kinds (`finKind`), in value order.
pub fn contract_kind_codes() -> &'static [&'static str] {
    const CODES: [&str; 8] = [
        FinKind::LoanReceived.code(),
        FinKind::AidReceived.code(),
        FinKind::LoanIssued.code(),
        FinKind::AidIssued.code(),
        FinKind::Deposit.code(),
        FinKind::LeaseInFinance.code(),
        FinKind::LeaseInOperating.code(),
        FinKind::LeaseOutOperating.code(),
    ];
    &CODES
}

impl FinKind {
    /// The label with a lowercase first letter, for texts.
    pub fn label_lower(self) -> String {
        let l = self.label();
        let mut c = l.chars();
        match c.next() {
            Some(f) => f.to_lowercase().collect::<String>() + c.as_str(),
            None => String::new(),
        }
    }

    /// The organization owes (a liability): received loans and aid, the finance lease.
    pub fn is_liability(self) -> bool {
        match self {
            FinKind::LoanReceived | FinKind::AidReceived | FinKind::LeaseInFinance => true,
            FinKind::LoanIssued
            | FinKind::AidIssued
            | FinKind::Deposit
            | FinKind::LeaseInOperating
            | FinKind::LeaseOutOperating => false,
        }
    }

    /// Returnable aid: no interest by definition (пп. 14.1.257 ПКУ).
    pub fn is_aid(self) -> bool {
        matches!(self, FinKind::AidReceived | FinKind::AidIssued)
    }

    /// The activity type of a contract of this kind when its card leaves «Вид діяльності» blank
    /// (the port `DebtSettlement::kind_activity`): the exchange differences of its items go to 744
    /// / 974 for investing and financing, and to 714 / 945 for operating (НП(С)БО 21 п. 8
    /// абз. 2–3). An explicit choice on the card always wins.
    ///
    /// НП(С)БО 1 розд. I п. 3: «Фінансова діяльність — діяльність, яка призводить до змін розміру і
    /// складу власного та позикового капіталів підприємства»: a loan or returnable aid received and
    /// a finance lease liability (НП(С)БО 14) are borrowed capital. «Інвестиційна діяльність —
    /// придбання та реалізація необоротних активів, а також фінансових інвестицій, які не є
    /// складовою частиною еквівалентів грошових коштів»: a loan or aid issued, and a deposit (a
    /// deposit of up to three months on 313 is a cash equivalent, that is money: operating whatever
    /// the contract, `engine::fx::activity`). «Операційна діяльність — основна діяльність
    /// підприємства, а також інші види діяльності, які не є інвестиційною чи фінансовою
    /// діяльністю»: an operating lease. These are the same sections as the cash flow statement uses
    /// for the movements of these contracts: `borrowings_received` (3305) and `finance_lease_paid`
    /// (3365) are financing; `loans_given` (3275), `loans_repaid_to_us` (3230) and
    /// `fin_investments_purchase` (3255) are investing.
    pub fn activity(self) -> CashFlowActivity {
        match self {
            FinKind::LoanReceived | FinKind::AidReceived | FinKind::LeaseInFinance => {
                CashFlowActivity::Financing
            }
            FinKind::LoanIssued | FinKind::AidIssued | FinKind::Deposit => {
                CashFlowActivity::Investing
            }
            FinKind::LeaseInOperating | FinKind::LeaseOutOperating => CashFlowActivity::Operating,
        }
    }

    pub fn is_operating_lease(self) -> bool {
        matches!(self, FinKind::LeaseInOperating | FinKind::LeaseOutOperating)
    }

    /// Kinds with a principal and possibly interest.
    pub fn has_principal(self) -> bool {
        !self.is_operating_lease()
    }

    /// The contract's side in the register `finance.debt`: the organization is either the borrower
    /// (a liability) or the lender (an asset).
    pub fn side(self) -> crate::registers::DebtSide {
        if self.is_liability() {
            crate::registers::DebtSide::Borrower
        } else {
            crate::registers::DebtSide::Lender
        }
    }

    /// Default settlement account by kind and currency.
    pub fn default_account(self, foreign: bool, term: Term) -> &'static str {
        let long_term = term == Term::LongTerm;
        match self {
            FinKind::LoanReceived => match (foreign, term) {
                (false, Term::Current) => acc::SHORT_TERM_BANK_LOANS_UAH.code(),
                (true, Term::Current) => acc::SHORT_TERM_BANK_LOANS_FOREIGN.code(),
                (false, Term::LongTerm) => acc::LONG_TERM_BANK_LOANS_UAH.code(),
                (true, Term::LongTerm) => acc::LONG_TERM_BANK_LOANS_FOREIGN.code(),
            },
            FinKind::AidReceived => {
                if long_term {
                    acc::OTHER_LONG_TERM_LIABILITIES.code()
                } else {
                    acc::OTHER_CREDITORS.code()
                }
            }
            FinKind::LoanIssued | FinKind::AidIssued => {
                if long_term {
                    acc::OTHER_LONG_TERM_RECEIVABLES.code()
                } else {
                    acc::OTHER_DEBTORS.code()
                }
            }
            FinKind::Deposit => {
                if long_term {
                    acc::UNRELATED_INVESTMENTS.code()
                } else {
                    acc::OTHER_CURRENT_INVESTMENTS.code()
                }
            }
            FinKind::LeaseInFinance => acc::FINANCE_LEASE_LIABILITIES.code(),
            FinKind::LeaseInOperating => acc::OTHER_CREDITORS.code(),
            FinKind::LeaseOutOperating => acc::OTHER_DEBTORS.code(),
        }
    }
}

/// A contract's term as of its start ([`super::terms::TermClass`]): current (within the bound set
/// by the norms `CURRENT_LIABILITY_MONTHS` / `CURRENT_RECEIVABLE_MONTHS`) or long-term, which uses
/// the long-term accounts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Term {
    #[default]
    Current,
    LongTerm,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The codes and the default accounts are those of the card.
    #[test]
    fn the_kinds_keep_their_codes_and_accounts() {
        assert_eq!(
            contract_kind_codes(),
            FinKind::ALL.iter().map(|k| k.code()).collect::<Vec<_>>()
        );
        assert_eq!(
            FinKind::LoanReceived.default_account(true, Term::LongTerm),
            "502"
        );
        assert_eq!(
            FinKind::Deposit.default_account(false, Term::Current),
            "352"
        );
        assert_eq!(
            FinKind::LeaseInFinance.default_account(false, Term::Current),
            "531"
        );
        assert_eq!(
            FinKind::LeaseOutOperating.label_lower(),
            "операційна оренда — орендодавець"
        );
    }

    /// НП(С)БО 1 розд. I п. 3: borrowed capital is financing, loans issued and deposits are
    /// investing, an operating lease is operating.
    #[test]
    fn the_kinds_have_their_activity() {
        use CashFlowActivity::{Financing, Investing, Operating};
        let got: Vec<_> = FinKind::ALL.iter().map(|k| (*k, k.activity())).collect();
        assert_eq!(
            got,
            vec![
                (FinKind::LoanReceived, Financing),
                (FinKind::AidReceived, Financing),
                (FinKind::LoanIssued, Investing),
                (FinKind::AidIssued, Investing),
                (FinKind::Deposit, Investing),
                (FinKind::LeaseInFinance, Financing),
                (FinKind::LeaseInOperating, Operating),
                (FinKind::LeaseOutOperating, Operating),
            ]
        );
    }
}
