//! «Реєстр кредитів, позик, депозитів і оренди» (`finance.contracts`) on a date: for every
//! financial contract except operating leases, the principal with its current and long-term parts,
//! the overdue principal, the accrued interest and the next payment, with drill-down to the account
//! card and the interest statement.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::std_params;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, ReportTotals};
use kernel::Percent;
use serde::Serialize;

use super::finance_interest_statement::INTEREST_STATEMENT;
use super::read_params;
use crate::model::contract;
use crate::queries::contract_state::contract_state;

/// Code of the report.
pub const CONTRACTS: &str = "finance.contracts";

/// The parameters of the register: an organization on a date.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct OnDateParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: Date,
}

/// The columns of the register: a contract, its amounts in the contract currency.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct ContractsRow {
    #[column(label = "Договір")]
    pub contract: String,
    #[column(label = "Вид")]
    pub kind: String,
    #[column(label = "Контрагент")]
    pub counterparty: String,
    #[column(label = "Валюта")]
    pub currency: String,
    #[column(label = "Ставка, %")]
    pub rate: Percent,
    #[column(label = "Погашення")]
    pub maturity: Date,
    #[column(label = "Тіло")]
    pub principal: Amount,
    #[column(label = "Поточна частина")]
    pub current: Amount,
    #[column(label = "Довгострокова частина")]
    pub long_term: Amount,
    #[column(label = "Прострочено")]
    pub overdue: Amount,
    #[column(label = "Нараховані відсотки")]
    pub interest: Amount,
    #[column(label = "Наступний платіж")]
    pub next_date: Date,
    #[column(label = "Сума платежу")]
    pub next_total: Amount,
}

/// The totals of the hryvnia contracts (amounts of different currencies are not added).
#[derive(ReportTotals, Debug, Clone, PartialEq, Default)]
#[totals(of = ContractsRow)]
pub struct ContractsTotals {
    pub principal: Amount,
    pub current: Amount,
    pub long_term: Amount,
    pub overdue: Amount,
    pub interest: Amount,
}

/// The drill to «Картка рахунку»: the account of the contract and its counterparty.
#[derive(Serialize)]
struct AccountCardDrill<'a> {
    account: &'a str,
    sub1: Id,
}

/// The drill to «Довідка-розрахунок відсотків»: the contract over its days up to the date.
#[derive(Serialize)]
struct StatementDrill {
    org: Id,
    contract: Id,
    from: Date,
    to: Date,
}

pub struct ContractsReport;

impl Report for ContractsReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CONTRACTS, "Реєстр кредитів, позик, депозитів і оренди")
            .params(OnDateParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: OnDateParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let mut r = ReportResult::new(
            "Реєстр кредитів, позик, депозитів і оренди",
            format!("на {}", kernel::format_date_ua(date)),
            ContractsRow::columns(),
        );
        let names = ctx.names();
        let f = ContractsRow::F;
        let mut totals = ContractsTotals::default();
        for c in contract::of_org(ctx, &org)? {
            if c.kind.is_operating_lease() {
                continue;
            }
            let s = contract_state(ctx, &c, date)?;
            if s.principal.is_zero() && s.interest_accrued.is_zero() && s.next.is_none() {
                continue;
            }
            let account = c.account();
            // saturate: a contract without its start date counts from the report date
            let from = c.terms.start.unwrap_or(date).min(date);
            let drill = Drill::report(
                "account_card",
                std_params(
                    &org,
                    from,
                    date,
                    serde_json::to_value(AccountCardDrill {
                        account: &account,
                        sub1: c.counterparty,
                    })?,
                ),
            );
            let mut row = ReportRow::new(0)
                .cell(f.contract.name(), &c.name)
                .cell(f.kind.name(), c.kind.label())
                .cell(
                    f.counterparty.name(),
                    names.get(&c.counterparty.to_string()),
                )
                .cell(f.currency.name(), c.currency())
                .cell(f.rate.name(), c.terms.rate.value().normalize().to_string())
                .amount(f.principal.name(), s.principal)
                .amount(f.current.name(), s.principal_current)
                .amount(f.long_term.name(), s.principal_long_term)
                .amount(f.overdue.name(), s.overdue)
                .amount(f.interest.name(), s.interest_accrued)
                .drill(f.principal.name(), drill)
                .drill(
                    f.interest.name(),
                    Drill::report(
                        INTEREST_STATEMENT,
                        serde_json::to_value(StatementDrill {
                            org,
                            contract: c.id,
                            from,
                            to: date,
                        })?,
                    ),
                );
            if let Some(m) = c.terms.maturity_date() {
                row = row.cell(f.maturity.name(), m);
            }
            if let Some(n) = &s.next {
                row = row
                    .cell(f.next_date.name(), n.date)
                    .amount(f.next_total.name(), n.total);
            }
            if !c.is_foreign() {
                totals.principal += s.principal;
                totals.current += s.principal_current;
                totals.long_term += s.principal_long_term;
                totals.overdue += s.overdue;
                totals.interest += s.interest_accrued;
            }
            r.rows.push(row);
        }
        r.set_totals(&totals);
        Ok(r)
    }
}
