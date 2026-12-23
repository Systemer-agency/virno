//! Reads shared by the payroll reports and their forms: the posted monthly payrolls of a period
//! and the drill-down to the payslip of an employee.

use chrono::NaiveDate;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::report::params_object;
use engine::typed::{Ref, ReportParams, ReportRow};

use crate::payroll::reports::stat::StatValue;
use serde::Serialize;

use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::interim::INTERIM_TYPES;

/// Posted accrual documents of a date range: monthly payrolls and the separate accrual
/// documents (first half of the month, vacations, dismissals) that accrue income themselves.
pub(crate) fn posted_payrolls(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<Document>> {
    let mut types = vec![ACCRUAL_DOC.to_string()];
    types.extend(
        INTERIM_TYPES
            .iter()
            .chain([&crate::payroll::documents::gph_act::GPH_ACT])
            .filter(|t| ctx.app().document_meta(t).is_some())
            .map(|t| t.to_string()),
    );
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(types),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    Ok(docs)
}

/// The parameters of the drill to an employee's payslip.
#[derive(Serialize)]
struct PayslipDrill<'a> {
    org: &'a Id,
    period: Period,
    employee: &'a str,
}

pub(crate) fn payslip_drill(org: &Id, period: Period, employee: &str) -> Drill {
    Drill::report(
        "payroll.payslip",
        serde_json::to_value(PayslipDrill {
            org,
            period,
            employee,
        })
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        .unwrap_or_default(),
    )
}

/// The parameter `employee` of a drill to another report (the payroll sheet of the employee).
#[derive(Serialize)]
struct EmployeeParam<'a> {
    employee: &'a str,
}

pub(crate) fn employee_param(employee: &str) -> Value {
    // saturate: the JSON of a plain struct of strings, numbers and ids: serializing it cannot fail
    serde_json::to_value(EmployeeParam { employee }).unwrap_or_default()
}

/// The parameters of a drill to «Картка рахунку»: the account and its first subconto.
#[derive(Serialize)]
struct CardParams<'a> {
    account: &'a str,
    sub1: &'a str,
}

pub(crate) fn card_params(account: &str, sub1: &str) -> Value {
    // saturate: the JSON of a plain struct of strings, numbers and ids: serializing it cannot fail
    serde_json::to_value(CardParams { account, sub1 }).unwrap_or_default()
}

/// The parameter `account` of a drill to «Картка рахунку».
#[derive(Serialize)]
struct AccountParam<'a> {
    account: &'a str,
}

pub(crate) fn account_param(account: &str) -> Value {
    // saturate: the JSON of a plain struct of strings, numbers and ids: serializing it cannot fail
    serde_json::to_value(AccountParam { account }).unwrap_or_default()
}

/// No parameters besides the standard ones.
pub(crate) fn no_params() -> Value {
    Value::Object(Default::default())
}

/// Reads a report's parameters into their structure and returns all field errors at once: «Місяць
/// має формат РРРР-ММ» (field `period`) for a malformed month, «Дата має формат РРРР-ММ-ДД» (field
/// `date`) for a malformed date, and «Не заповнено поле «…»» with its label for a blank required
/// field.
pub(crate) fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    read_params_as(params, &[("period", MONTH_FORMAT), ("date", DATE_FORMAT)])
}

/// The error text for a malformed month parameter.
const MONTH_FORMAT: &str = "Місяць має формат РРРР-ММ";
/// The error text for a malformed date parameter.
const DATE_FORMAT: &str = "Дата має формат РРРР-ММ-ДД";

/// [`read_params`] with `dates` as the date parameters (they get the malformed date text).
pub(crate) fn read_params_dates<P: ReportParams>(params: &Value, dates: &[&str]) -> Result<P> {
    let texts: Vec<(&str, &str)> = dates.iter().map(|d| (*d, DATE_FORMAT)).collect();
    read_params_as(params, &texts)
}

/// The parameters as their structure, the message of a malformed value of the field `key` of
/// `texts` replaced by its text.
fn read_params_as<P: ReportParams>(params: &Value, texts: &[(&str, &str)]) -> Result<P> {
    P::read(&params_object(params)?).map_err(|mut e| {
        if let Error::Validation { messages } = &mut e {
            for m in messages {
                if m.message.starts_with("Не заповнено") {
                    continue;
                }
                if let Some((_, text)) = texts.iter().find(|(k, _)| *k == m.field) {
                    m.message = (*text).to_string();
                }
            }
        }
        e
    })
}

/// The parameters of a monthly form of Держстат (№ 1-ПВ місячна, № 3-борг): the organization
/// and the reporting month.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StatMonthParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Звітний місяць")]
    pub period: Period,
}

/// A row of a Держстат form report: the form's line code, its name, the column value and the detail
/// in hryvnias (the label of `value` is the form's column, [`stat_columns`]).
#[derive(ReportRow, Debug, Clone, Default, PartialEq)]
pub struct StatRow {
    #[column(label = "Код рядка")]
    pub line: Option<String>,
    #[column(label = "Назва показника")]
    pub label: Option<String>,
    #[column(label = "Значення")]
    pub value: Option<StatValue>,
    #[column(label = "Розшифровка, грн")]
    pub amount: Option<Amount>,
}

/// The [`StatRow`] columns, with the value column labelled as in the form.
pub(crate) fn stat_columns(value_label: &str) -> Vec<Column> {
    use engine::typed::ReportRowValues;
    StatRow::columns()
        .into_iter()
        .map(|mut c| {
            if c.key == StatRow::F.value.name() {
                c.label = value_label.to_string();
            }
            c
        })
        .collect()
}
