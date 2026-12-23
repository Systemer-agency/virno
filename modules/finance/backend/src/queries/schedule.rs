//! `finance.schedule.calculate`: a payment schedule from the terms of a contract (the card's
//! «Розрахувати графік» button), or a new schedule of a contract from its state on a date. Writes
//! nothing.

use chrono::NaiveDate;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::finance_schedule::{self, SCHEDULE_DOC};
use crate::domain::interest::BaseDays;
use crate::domain::schedule::Row as SchedRow;
use crate::model::{contract, terms};

/// A row of a schedule.
#[derive(Debug, Serialize, Clone, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceScheduleRow")]
pub struct RowOut {
    /// The payment date.
    pub date: NaiveDate,
    /// Days of the interest period by the day count of the contract.
    pub days: BaseDays,
    pub principal: Amount,
    pub interest: Amount,
    pub total: Amount,
    /// Principal left after the payment.
    pub balance: Amount,
}

impl From<&SchedRow> for RowOut {
    fn from(r: &SchedRow) -> Self {
        RowOut {
            date: r.date,
            days: BaseDays(r.days),
            principal: r.principal,
            interest: r.interest,
            total: r.total,
            balance: r.balance,
        }
    }
}

/// Totals of a schedule.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceScheduleTotals")]
pub struct Totals {
    pub principal: Amount,
    pub interest: Amount,
    pub total: Amount,
}

/// A payment schedule computed without saving anything.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FinanceSchedule")]
pub struct ScheduleOut {
    pub rows: Vec<RowOut>,
    pub totals: Totals,
}

fn schedule_out(rows: &[SchedRow]) -> ScheduleOut {
    let (principal, interest, total) = finance_schedule::totals(rows);
    ScheduleOut {
        rows: rows.iter().map(RowOut::from).collect(),
        totals: Totals {
            principal,
            interest,
            total,
        },
    }
}

/// `finance.schedule.calculate`: the schedule by the terms, or by the contract on a date (a new
/// schedule from the state of the contract, `mode`).
pub fn build_schedule(
    ctx: &engine::ReadCtx<'_>,
    contract_id: Option<&Id>,
    terms_row: Option<&Row>,
    date: Option<NaiveDate>,
    mode: Option<finance_schedule::ScheduleMode>,
) -> Result<ScheduleOut> {
    match (contract_id, terms_row) {
        (Some(id), _) => {
            let c = contract::required(ctx, id)?;
            // The schedule follows the contract terms, never the day it is viewed: a blank date
            // does not mean «today».
            let date = date.or(c.terms.start).ok_or_else(|| {
                Error::field(
                    "contract",
                    "У договорі не вказано дату видачі (початку дії): графік платежів рахується від неї",
                )
            })?;
            let doc = Document::new(SCHEDULE_DOC, c.org, date);
            let rows = finance_schedule::compute(ctx, &c, &doc, None, mode)?
                .ok_or_else(|| {
                    Error::field(
                        "contract",
                        "Довільний графік не розраховується: задайте рядки в документі «Графік платежів»",
                    )
                })?;
            Ok(schedule_out(&rows))
        }
        (None, Some(row)) => {
            let t = terms::from_params(ctx, row)?;
            Ok(schedule_out(&t.schedule()))
        }
        (None, None) => Err(Error::field(
            "contract",
            "Вкажіть договір або умови (terms) для розрахунку графіка",
        )),
    }
}
