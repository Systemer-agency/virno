//! `finance.contractState.get`: a financial contract's state at the end of a day, that is the
//! principal (current, long-term, overdue), the accrued interest, the next payment and the schedule
//! in force. The «Реєстр кредитів, позик, депозитів і оренди» report shows the same for each
//! contract.

use chrono::NaiveDate;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::accrual;
use super::balances::{debt, gl_net};
use super::timeline::Timeline;
use crate::model::accounts::is_long_term_account;
use crate::model::at::At;
use crate::model::contract::FinContract;
use crate::registers::DebtPart;

/// The next payment of the schedule in force.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceNextPayment")]
pub struct NextPayment {
    pub date: NaiveDate,
    pub principal: Amount,
    pub interest: Amount,
    pub total: Amount,
}

/// The schedule in force: a posted «Графік платежів» (`docId`) or the schedule by the terms
/// (`docId` null) and the date it is in force from.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceScheduleRef")]
pub struct ScheduleRef {
    pub doc_id: Option<Id>,
    pub date: NaiveDate,
}

/// The state of a financial contract at the end of a day, amounts in the contract currency.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceContractState")]
pub struct ContractState {
    pub contract: Id,
    /// The kind of the financial contract (`finKind`).
    #[schemars(extend("enum" = <crate::model::fin_kind::FinKind as engine::codes::CodeEnum>::CODES))]
    pub kind: &'static str,
    /// Currency code of the contract (`UAH` for the hryvnia).
    pub currency: String,
    pub date: NaiveDate,
    /// Principal outstanding (with the overdue part), in the contract currency.
    pub principal: Amount,
    pub principal_current: Amount,
    pub principal_long_term: Amount,
    pub overdue: Amount,
    pub overdue_since: Option<NaiveDate>,
    /// Interest accrued and not paid.
    pub interest_accrued: Amount,
    /// The accrued interest plus the interest of the days not accrued yet.
    pub interest_to_date: Amount,
    pub next: Option<NextPayment>,
    pub schedule: Option<ScheduleRef>,
}

/// `finance.contractState.get` on the end of a day.
pub fn contract_state(
    ctx: &engine::ReadCtx<'_>,
    c: &FinContract,
    date: NaiveDate,
) -> Result<ContractState> {
    let at = At::end_of(date);
    let tl = Timeline::load(ctx, c, at)?;
    let principal = if c.deposit_account().is_some() {
        tl.balance_at(date)
    } else {
        let p = debt(ctx, c, DebtPart::Principal, at)?.owed();
        let o = debt(ctx, c, DebtPart::Overdue, at)?.owed();
        p.checked_add(o)?.amount()
    };
    let overdue = tl.overdue_at(date);
    let account = c.account();
    let long = if is_long_term_account(&account)
        || account == engine::acc::OTHER_LONG_TERM_RECEIVABLES.code()
        || account == engine::acc::UNRELATED_INVESTMENTS.code()
    {
        let net = gl_net(ctx, c, &account, at.bound)?.owed().amount();
        if c.kind.is_liability() { -net } else { net }
    } else {
        Amount::ZERO
    };
    let interest = debt(ctx, c, DebtPart::Interest, at)?.owed().amount();
    let pending = accrual::pending(ctx, c, &tl, date, at)?;
    let unaccrued: Amount = pending.iter().map(|p| p.amount).sum();
    let next = tl.next_row(date).map(|r| NextPayment {
        date: r.date,
        principal: r.principal,
        interest: r.interest,
        total: r.total,
    });
    let schedule = tl.versions.last().map(|v| ScheduleRef {
        doc_id: v.doc,
        date: v.date,
    });
    Ok(ContractState {
        contract: c.id,
        kind: c.kind.code(),
        currency: c.currency().to_string(),
        date,
        principal,
        principal_current: (principal - overdue - long).max_of(Amount::ZERO),
        principal_long_term: long,
        overdue,
        overdue_since: tl.overdue_since(date),
        interest_accrued: interest,
        interest_to_date: interest + unaccrued,
        next,
        schedule,
    })
}
