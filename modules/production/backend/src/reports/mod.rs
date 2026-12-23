//! The module's reports, with drill-down to the account cards and the documents. A report with a
//! print form is a folder that keeps the form in `print/`:
//!
//! | code | report |
//! |---|---|
//! | `production.cost_sheet` | Калькуляція фактичної собівартості продукції |
//! | `production.overhead_allocation_sheet` | Відомість розподілу загальновиробничих витрат |
//! | `production.wip_statement` | Оборотна відомість незавершеного виробництва (рах. 23) |
//! | `production.output_report` | Випуск продукції |
//! | `production.material_norms_report` | Витрати матеріалів проти норм |
//! | `production.aux_services_report` | Розподіл послуг допоміжних виробництв |
//! | `production.defects_report` | Втрати від браку |
//! | `production.orders_progress` | Виконання виробничих замовлень |

mod aux_services_report;
mod defects_report;
mod material_norms_report;
pub(crate) mod orders_progress;
mod overhead_allocation_sheet;
mod production_cost_sheet;
mod production_output_report;
mod wip_statement;

pub use aux_services_report::AuxServicesReport;
pub use defects_report::DefectsReport;
pub use material_norms_report::MaterialNormsReport;
pub use orders_progress::OrdersProgress;
pub use overhead_allocation_sheet::{OVERHEAD_SHEET, OverheadSheet};
pub use production_cost_sheet::{COST_SHEET, CostSheet};
pub use production_output_report::OutputReport;
pub use wip_statement::WipStatement;

use chrono::NaiveDate;
use engine::kinds::{Division, Item, Organization};
use engine::prelude::*;
use engine::typed::{Ref, ReportParams};
use serde::Serialize;

use crate::domain::calc::Sub;
use crate::model::fields;

/// Registers the reports with their print forms.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    production_cost_sheet::register(m);
    overhead_allocation_sheet::register(m);
    m.report(WipStatement).place(crate::model::SECTION, 30);
    m.report(OutputReport).place(crate::model::SECTION, 40);
    m.report(MaterialNormsReport)
        .place(crate::model::SECTION, 50);
    m.report(AuxServicesReport).place(crate::model::SECTION, 60);
    m.report(DefectsReport).place(crate::model::SECTION, 70);
    m.report(OrdersProgress).place(crate::model::SECTION, 80);
}

/// The parameters `{org, period}` of the monthly reports.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct MonthParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Місяць")]
    pub period: Period,
}

/// The `{org, from, to}` parameters of period reports (`engine::report::period_params`).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct RangeParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "Початок періоду")]
    pub from: NaiveDate,
    #[field(label = "Кінець періоду")]
    pub to: NaiveDate,
}

impl RangeParams {
    /// `from`–`to`: an error when the period starts after it ends (`engine::report::Params::range`).
    pub fn range(&self) -> Result<(NaiveDate, NaiveDate)> {
        if self.from > self.to {
            return Err(Error::field(
                Self::F.from.name(),
                "Початок періоду пізніший за кінець",
            ));
        }
        Ok((self.from, self.to))
    }
}

/// A report filter by production division.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct DivisionFilter {
    #[field(label = "Підрозділ", meta = fields::division_choices)]
    pub division: Option<Ref<Division>>,
}

/// A report filter by division and product of production.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct DivisionProductFilter {
    #[field(label = "Підрозділ", meta = fields::division_choices)]
    pub division: Option<Ref<Division>>,
    #[field(label = "Продукт", meta = fields::output_product_soft)]
    pub product: Option<Ref<Item>>,
}

/// Reads a report's parameters as the structure `P`; the input is an object or nothing.
pub(crate) fn read_params<P: ReportParams>(params: &Value) -> Result<P> {
    P::from_params(params)
}

/// The organization and the dates from the parameters of a period.
pub(crate) fn org_range(p: &RangeParams) -> Result<(Id, Date, Date)> {
    let (from, to) = p.range()?;
    Ok((p.org.id(), from, to))
}

/// A filter by an optional reference parameter: `true` when the value matches or no filter.
pub(crate) fn matches<T>(filter: &Option<Ref<T>>, value: &Sub) -> bool {
    match filter {
        Some(f) => value.as_deref() == Some(f.to_string().as_str()),
        None => true,
    }
}

/// The parameters of the account card (`account_card`) that a drill-down opens: the range and the
/// subconto filters `sub1…3`.
#[derive(Serialize)]
struct CardParams<'a> {
    org: &'a Id,
    from: Date,
    to: Date,
    account: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub1: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub2: Option<&'a str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sub3: Option<&'a str>,
}

/// Drill to the card of an account with subconto filters for a range.
pub(crate) fn card(org: &Id, from: Date, to: Date, account: &str, subs: &[&Sub]) -> Drill {
    let sub = |i: usize| subs.get(i).and_then(|s| s.as_deref());
    let params = CardParams {
        org,
        from,
        to,
        account,
        sub1: sub(0),
        sub2: sub(1),
        sub3: sub(2),
    };
    Drill::report(
        "account_card",
        // saturate: a structure of ids, dates and texts always serializes
        serde_json::to_value(params).unwrap_or(Value::Null),
    )
}

/// The name of a subconto value, or the given placeholder if the value is empty.
pub(crate) fn name_of(names: &engine::Names<'_>, v: &Sub, empty: &str) -> String {
    match v {
        Some(s) => names.get(s),
        None => empty.to_string(),
    }
}
