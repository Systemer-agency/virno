//! Drill-downs from the statement lines to the GL reports of the engine and to the reports of the
//! module. The parameters are the typed structures of those reports
//! (`engine::accounting::reports::*Params`, [`super::balance_sheet::BalanceSheetParams`]), so a
//! parameter key cannot be misspelt.

use chrono::NaiveDate;
use engine::accounting::reports::{
    AccountAnalysis, AccountAnalysisParams, AccountCard, AccountCardParams, DetailParams,
    PeriodParams, TrialBalance, TrialBalanceParams,
};
use engine::prelude::*;
use engine::typed::{Account, Ref};

use super::common::params_value;

/// The period of a GL report.
fn period(org: &Id, from: NaiveDate, to: NaiveDate) -> PeriodParams {
    PeriodParams {
        org: Ref::new(*org),
        from,
        to,
    }
}

/// The parameters of «Картка рахунку» for `account` and the period.
pub(crate) fn account_card_params(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    account: &Account,
) -> Value {
    params_value(&AccountCardParams {
        period: period(org, from, to),
        account: account.clone(),
        sub1: None,
        sub2: None,
        sub3: None,
        analytic_type: None,
        analytic_value: None,
        cost_object: None,
        show_internal: None,
    })
}

/// «Картка рахунку» of `account` for the period.
pub(crate) fn account_card(org: &Id, from: NaiveDate, to: NaiveDate, account: &Account) -> Drill {
    Drill::report(
        AccountCard::CODE,
        account_card_params(org, from, to, account),
    )
}

/// «Аналіз рахунку» of `account` for the period.
pub(crate) fn account_analysis(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    account: &Account,
) -> Drill {
    Drill::report(
        AccountAnalysis::CODE,
        params_value(&AccountAnalysisParams {
            period: period(org, from, to),
            account: account.clone(),
            show_subaccounts: None,
            show_internal: None,
            analytic_type: None,
            analytic_value: None,
            cost_object: None,
        }),
    )
}

/// «Оборотно-сальдова відомість» of `account` detailed by `kinds` («Деталізація 1–3»: the first
/// three subconto kinds of the account, in its order).
pub(crate) fn trial_balance(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    account: &Account,
    kinds: &[String],
) -> Drill {
    let kind = |i: usize| kinds.get(i).cloned();
    Drill::report(
        TrialBalance::CODE,
        params_value(&TrialBalanceParams {
            period: period(org, from, to),
            account: Some(account.clone()),
            detail: DetailParams {
                detail1: kind(0),
                detail2: kind(1),
                detail3: kind(2),
            },
            by_subconto: None,
            show_subaccounts: None,
            show_currency: None,
            show_internal: None,
        }),
    )
}
