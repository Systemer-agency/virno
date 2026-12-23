//! The employees of an organization with their HR state on a date: the read model of
//! `payroll.employee.list`.

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::Kind as _;
use kernel::OnDate;
use schemars::JsonSchema;
use serde::Serialize;

/// An employee record with its HR state on a date (`payroll.employee.list`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "PayrollEmployee")]
pub struct EmployeeState {
    pub id: Id,
    /// The tab number.
    pub code: String,
    pub name: String,
    pub rnokpp: String,
    /// Employed on the date.
    pub employed: bool,
    /// The start of the employment in force on the date (or of the last one).
    pub hire_date: Option<NaiveDate>,
    pub dismissal_date: Option<NaiveDate>,
    pub salary: Option<Amount>,
    /// The rate of the position (`1`, `0.5`).
    pub work_rate: Option<String>,
    pub position: Option<Id>,
    #[serde(rename = "position$")]
    pub position_name: Option<String>,
}

/// The employees of an organization with their employment status on a date
/// (`payroll.employee.list`), built from HR orders, or from the card when there are no orders.
pub fn employees(read: &ReadCtx<'_>, org: &Id, date: Option<Date>) -> Result<Vec<EmployeeState>> {
    read.catalog_item_of(engine::kinds::Organization::CODE, org)
        .map_err(|_| Error::field("org", "Організацію не знайдено"))?;
    let on = date.unwrap_or_else(|| read.today());
    let mut out = Vec::new();
    for emp in crate::hr::Employee::list(read, org)? {
        let tl = crate::hr::Timeline::load(read, org, &emp)?;
        let terms = tl
            .terms_on(on)
            .map(OnDate::into_value)
            .or_else(|| tl.last_terms(on).map(OnDate::into_value))
            .cloned();
        let start = tl.employment_start(on);
        let end = tl.employment_end(on);
        let position = terms.as_ref().and_then(|t| t.position);
        out.push(EmployeeState {
            id: emp.id,
            code: emp.code.clone(),
            name: emp.name.clone(),
            rnokpp: emp.rnokpp.clone(),
            employed: tl.is_employed_on(on),
            hire_date: start,
            dismissal_date: end,
            salary: terms.as_ref().map(|t| t.salary),
            work_rate: terms
                .as_ref()
                .map(|t| t.rate.value().normalize().to_string()),
            position,
            position_name: match position {
                Some(id) => Some(read.repr(&id.to_string())?),
                None => None,
            },
        });
    }
    Ok(out)
}
