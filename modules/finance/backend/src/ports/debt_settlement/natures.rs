//! The money nature of the parts of a payment under a financial contract
//! ([`engine::ports::PartNatures`]), read by the income and expense books of a ФОП and of a single
//! tax payer. The finance module, which knows the contract, names both parts, and the money module
//! writes them as given.
//!
//! * The principal takes the nature of the operation (the money module's table of operations). But
//!   a lessee's payment under a finance lease repays a liability for an asset, whose price is never
//!   an expense of a ФОП (пп. 177.4.5 абз. 3 ПКУ: the purchase of a depreciated fixed asset). So it
//!   has the nature of a liability, like a loan principal.
//! * Interest is passive income when received and an expense when paid; the reward of a finance
//!   lessor follows the variant the program uses ([`LESSOR_REWARD`]).

use engine::cash::MoneyNature;
use engine::ports::PartNatures;

use super::FinanceOp;
use crate::model::fin_kind::FinKind;

/// How a ФОП on the general system treats a finance lessor's reward (an open question of the
/// method: пп. 177.4.4 ПКУ «на оплату оренди»; пп. 14.1.97: a finance lease is finance rent; ЗІР
/// № 28316: loan interest is not an expense of a ФОП).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum LessorReward {
    /// (б) an expense on the date it is paid, as the payment of a rent.
    Expense,
    /// (а), (в): no expense. (а) is the cautious variant, provisional (unverified).
    NotExpense,
}

impl LessorReward {
    /// The reward under variant `variant`: an expense for (б), not for (а) and (в). (г), the whole
    /// payment as rent, contradicts пп. 177.4.5 ПКУ and is not an option: [`LESSOR_REWARD_VARIANT`]
    /// must be one of а–в, or the crate does not compile.
    pub(crate) const fn of_variant(variant: char) -> LessorReward {
        match variant {
            'б' => LessorReward::Expense,
            _ => LessorReward::NotExpense,
        }
    }
}

// The variant the program follows is a variant of the record that can be chosen.
const _: () = assert!(matches!(LESSOR_REWARD_VARIANT, 'а' | 'б' | 'в'));

/// The variant the program follows: provisionally (а), the cautious one (net income is not
/// understated); choosing another changes only this letter.
pub(crate) const LESSOR_REWARD_VARIANT: char = 'а';

/// The reward of the lessor of a finance lease the program follows ([`LESSOR_REWARD_VARIANT`]).
pub(crate) const LESSOR_REWARD: LessorReward = LessorReward::of_variant(LESSOR_REWARD_VARIANT);

/// The natures of the parts of a payment for operation `op` under a contract of kind `kind`.
/// `operation` is the nature of the operation itself, `incoming` means money comes in, and `reward`
/// is the variant the program follows.
pub(crate) fn part_natures(
    op: FinanceOp,
    kind: FinKind,
    operation: MoneyNature,
    incoming: bool,
    reward: LessorReward,
) -> PartNatures {
    let interest = if incoming {
        MoneyNature::PassiveIncome
    } else {
        MoneyNature::OtherExpense
    };
    match (op, kind) {
        // A lessee repays a finance lease: the liability for an asset (as a loan) and the reward.
        (FinanceOp::LeasePayment, FinKind::LeaseInFinance) => PartNatures {
            principal: MoneyNature::Loan,
            interest: match reward {
                LessorReward::Expense => interest,
                LessorReward::NotExpense => MoneyNature::Loan,
            },
        },
        _ => PartNatures {
            principal: operation,
            interest,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Under the variant (а) that the program follows, no part of a lessee's payment under a
    /// finance lease is an expense.
    #[test]
    fn the_cautious_variant_makes_no_expense_of_a_finance_lease() {
        let n = part_natures(
            FinanceOp::LeasePayment,
            FinKind::LeaseInFinance,
            MoneyNature::OtherExpense,
            false,
            LESSOR_REWARD,
        );
        assert_eq!(
            n,
            PartNatures {
                principal: MoneyNature::Loan,
                interest: MoneyNature::Loan
            }
        );
    }

    /// Variant (б) is only the other choice of the variant and does not change the port: the
    /// principal stays a liability and the lessor's reward becomes an expense.
    #[test]
    fn variant_b_is_a_choice_of_the_variant_only() {
        let n = part_natures(
            FinanceOp::LeasePayment,
            FinKind::LeaseInFinance,
            MoneyNature::OtherExpense,
            false,
            LessorReward::of_variant('б'),
        );
        assert_eq!(
            n,
            PartNatures {
                principal: MoneyNature::Loan,
                interest: MoneyNature::OtherExpense
            }
        );
    }

    /// Other contracts keep the nature of the operation, and the interest takes the nature of its
    /// direction (a loan repaid, an operating lease rent, interest received).
    #[test]
    fn the_other_contracts_keep_the_nature_of_the_operation() {
        let loan = part_natures(
            FinanceOp::LoanRepayment,
            FinKind::LoanReceived,
            MoneyNature::Loan,
            false,
            LessorReward::NotExpense,
        );
        assert_eq!(
            loan,
            PartNatures {
                principal: MoneyNature::Loan,
                interest: MoneyNature::OtherExpense
            }
        );
        let rent = part_natures(
            FinanceOp::LeasePayment,
            FinKind::LeaseInOperating,
            MoneyNature::OtherExpense,
            false,
            LessorReward::NotExpense,
        );
        assert_eq!(rent.principal, MoneyNature::OtherExpense);
        let received = part_natures(
            FinanceOp::InterestReceived,
            FinKind::LoanIssued,
            MoneyNature::PassiveIncome,
            true,
            LessorReward::NotExpense,
        );
        assert_eq!(received.interest, MoneyNature::PassiveIncome);
    }
}
