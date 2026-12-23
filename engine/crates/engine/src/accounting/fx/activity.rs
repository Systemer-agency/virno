//! The exchange difference accounts of a monetary item: one rule for the balance sheet date (the
//! closing step `fx_revaluation`) and for the date of an operation (a payment, a return, an offset,
//! a refund of an overpayment, money written off), so the difference of one item always goes to the
//! same account (a temporary decision).
//!
//! Law: НП(С)БО 21 п. 8 абз. 2: «Курсові різниці від перерахунку грошових коштів в іноземній валюті
//! та інших монетарних статей про операційну діяльність відображаються у складі інших операційних
//! доходів (витрат)» (714 / 945); абз. 3: «Курсові різниці від перерахунку монетарних статей про
//! інвестиційну і фінансову діяльність відображаються у складі інших доходів (витрат)» (744 / 974);
//! the kinds of activity are in НП(С)БО 1 розд. I п. 3 (operating is everything that is neither
//! investing nor financing); the accounts are in Інструкція № 291 (714, 744, 945, 974).
//!
//! The rule ([`item_activity`]), in order:
//! 1. money (30, 31, 33) is always operating: п. 8 абз. 2 names it without conditions, so neither
//!    the contract nor the list of the policy changes it;
//! 2. an account on the policy list «Рахунки неопераційних монетарних статей»
//!    (`fxNonOperatingAccounts`, by default 14, 35, 50, 51, 53, 60, 61, 684) is non-operating
//!    whatever its subconto: the account itself names the activity;
//! 3. an account with a contract in its subconto (361, 362, 631, 632, 377, 685, …) takes the
//!    activity of the contract ([`contract_activity`]): the «Вид діяльності» field of the contract
//!    or, if blank, of its kind of financial contract (a loan, aid, a deposit, a lease); investing
//!    or financing means non-operating, operating or none means operating;
//! 4. an account without a contract (372, 66x) is operating.
//!
//! The advances (371, 681, the debit of 685, the credit of 377) are non-monetary and have no
//! difference (п. 6, 7 «б»), so callers do not ask about them.

use kernel::{Date, Id};

use super::revaluation::non_operating_prefixes;
use crate::accounting::catalogs::{CashFlowActivity, ContractData};
use crate::accounting::chart::acc;
use crate::accounting::policy::PolicyReadExt;
use crate::accounting::ports::DebtSettlement;
use crate::error::Result;
use crate::posting::PostingReads;
use crate::typed::TypedRow;

/// Activity of a monetary item for its exchange difference.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FxActivity {
    /// 714 / 945 — інші операційні доходи і витрати (п. 8 абз. 2).
    Operating,
    /// 744 / 974 — інші доходи і витрати (п. 8 абз. 3).
    NonOperating,
}

/// The accounts and the catalog items (income and expense items) of a gain and a loss.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FxTargets {
    pub gain: &'static str,
    pub gain_item: &'static str,
    pub loss: &'static str,
    pub loss_item: &'static str,
}

/// Income item of operating exchange gains (714).
pub const GAIN_ITEM: &str = "fx_gain";
/// Expense item of operating exchange losses (945).
pub const LOSS_ITEM: &str = "fx_loss";
/// Income item of non-operating exchange gains (744).
pub const GAIN_NON_OPERATING_ITEM: &str = "fx_gain_non_operating";
/// Expense item of non-operating exchange losses (974).
pub const LOSS_NON_OPERATING_ITEM: &str = "fx_loss_non_operating";

impl FxActivity {
    /// The accounts and the catalog items of the gain and the loss (Інструкція № 291: 714 —
    /// дохід від операційної курсової різниці, 945 — втрати від операційної курсової різниці,
    /// 744 / 974 — від неопераційної).
    pub fn targets(self) -> FxTargets {
        match self {
            FxActivity::Operating => FxTargets {
                gain: acc::OPERATING_EXCHANGE_GAINS.code(),
                gain_item: GAIN_ITEM,
                loss: acc::OPERATING_EXCHANGE_LOSSES.code(),
                loss_item: LOSS_ITEM,
            },
            FxActivity::NonOperating => FxTargets {
                gain: acc::NON_OPERATING_EXCHANGE_GAINS.code(),
                gain_item: GAIN_NON_OPERATING_ITEM,
                loss: acc::NON_OPERATING_EXCHANGE_LOSSES.code(),
                loss_item: LOSS_NON_OPERATING_ITEM,
            },
        }
    }
}

/// Whether an account is money: cash (30), bank accounts (31), other funds (33).
pub fn is_money(chart: &crate::Chart, account: &str) -> bool {
    [
        acc::CASH.code(),
        acc::BANK_ACCOUNTS.code(),
        acc::OTHER_FUNDS.code(),
    ]
    .iter()
    .any(|m| chart.is_under(account, m))
}

/// Whether an account is in the policy list of non-operating items (a code or a group of codes).
pub fn fx_activity(account: &str, non_operating: &[String]) -> FxActivity {
    if non_operating
        .iter()
        .any(|p| account.starts_with(p.as_str()))
    {
        FxActivity::NonOperating
    } else {
        FxActivity::Operating
    }
}

/// The exchange difference activity of a monetary item on `account` (the module's rule): money is
/// operating, the accounts of the policy list `non_operating` are non-operating, otherwise the
/// activity of the item's contract (`None` if there is no contract or the field is not set).
pub fn item_activity(
    chart: &crate::Chart,
    account: &str,
    non_operating: &[String],
    contract: Option<CashFlowActivity>,
) -> FxActivity {
    if is_money(chart, account) {
        return FxActivity::Operating;
    }
    if fx_activity(account, non_operating) == FxActivity::NonOperating {
        return FxActivity::NonOperating;
    }
    match contract {
        Some(CashFlowActivity::Investing | CashFlowActivity::Financing) => FxActivity::NonOperating,
        Some(CashFlowActivity::Operating) | None => FxActivity::Operating,
    }
}

/// The activity of a contract for the exchange differences of its items: the «Вид діяльності» field
/// of the card (an explicit choice of the accountant always takes precedence), and if it is blank,
/// the activity of its kind of financial contract (`contract.finKind`, the port
/// [`DebtSettlement::kind_activity`] of the finance module: a loan or aid received and a finance
/// lease are financing, a loan or aid issued and a deposit are investing, an operating lease is
/// operating). `None` if the contract is not in the catalog or neither is set (a trade contract «З
/// покупцем», «З постачальником», «Інший» without financial terms), which means operating, the
/// remainder of НП(С)БО 1 розд. I п. 3: «Операційна діяльність — основна діяльність підприємства, а
/// також інші види діяльності, які не є інвестиційною чи фінансовою діяльністю».
pub fn contract_activity(
    ctx: &dyn crate::posting::BoundedReads,
    contract: &Id,
) -> Result<Option<CashFlowActivity>> {
    let Some(item) = ctx.catalog_item_opt(contract)? else {
        return Ok(None);
    };
    if let Some(set) = TypedRow::read(&item.data, ContractData::F.activity)? {
        return Ok(Some(set));
    }
    match ctx.port::<dyn DebtSettlement>() {
        Some(finance) => finance.kind_activity(&item),
        // A build without the finance module has no financial contracts.
        None => Ok(None),
    }
}

/// The exchange difference accounts of an item on `account` with `contract` in its subconto, for
/// the organization `org` on `date` (the policy list of the date): the form of [`item_activity`]
/// that reads the data, for a posting and a calculator.
pub fn difference_targets(
    ctx: &dyn PostingReads,
    org: &Id,
    date: Date,
    account: &str,
    contract: Option<crate::typed::Ref<crate::kinds::Contract>>,
) -> Result<FxTargets> {
    let chart = ctx.chart()?;
    if is_money(&chart, account) {
        return Ok(FxActivity::Operating.targets());
    }
    let non_operating = non_operating_prefixes(&ctx.policy(org, date)?)?;
    let activity = match contract {
        Some(c) => contract_activity(ctx, &c.id())?,
        None => None,
    };
    Ok(item_activity(&chart, account, &non_operating, activity).targets())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::policy::AccountingPolicy;

    fn chart() -> crate::Chart {
        crate::Chart::from_accounts(crate::accounts::chart_291())
    }

    #[test]
    fn money_is_operating_whatever_the_list_and_the_contract() {
        let chart = chart();
        let list: Vec<String> = ["30", "31", "33", "14"].map(String::from).to_vec();
        for a in ["302", "312", "314", "334"] {
            assert_eq!(
                item_activity(&chart, a, &list, Some(CashFlowActivity::Financing)),
                FxActivity::Operating,
                "{a}"
            );
        }
    }

    #[test]
    fn the_policy_list_wins_over_the_contract() {
        let chart = chart();
        let policy = AccountingPolicy::default();
        let list = non_operating_prefixes(&policy).unwrap();
        for a in ["502", "602", "612", "684"] {
            assert_eq!(
                item_activity(&chart, a, &list, Some(CashFlowActivity::Operating)),
                FxActivity::NonOperating,
                "{a}"
            );
        }
    }

    #[test]
    fn settlements_follow_the_activity_of_the_contract() {
        let chart = chart();
        let list = non_operating_prefixes(&AccountingPolicy::default()).unwrap();
        for a in ["361", "362", "631", "632", "377", "685"] {
            assert_eq!(
                item_activity(&chart, a, &list, Some(CashFlowActivity::Investing)),
                FxActivity::NonOperating,
                "{a}"
            );
            assert_eq!(
                item_activity(&chart, a, &list, Some(CashFlowActivity::Financing)),
                FxActivity::NonOperating,
                "{a}"
            );
            assert_eq!(
                item_activity(&chart, a, &list, Some(CashFlowActivity::Operating)),
                FxActivity::Operating,
                "{a}"
            );
            assert_eq!(
                item_activity(&chart, a, &list, None),
                FxActivity::Operating,
                "{a}"
            );
        }
        // No contract in the subconto (372, 66x) means operating.
        assert_eq!(
            item_activity(&chart, "372", &list, None),
            FxActivity::Operating
        );
    }

    #[test]
    fn targets_by_activity() {
        let t = FxActivity::NonOperating.targets();
        assert_eq!(
            (t.gain, t.gain_item, t.loss, t.loss_item),
            (
                "744",
                GAIN_NON_OPERATING_ITEM,
                "974",
                LOSS_NON_OPERATING_ITEM
            )
        );
        let t = FxActivity::Operating.targets();
        assert_eq!(
            (t.gain, t.gain_item, t.loss, t.loss_item),
            ("714", GAIN_ITEM, "945", LOSS_ITEM)
        );
    }
}
