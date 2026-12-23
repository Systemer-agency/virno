//! Report `hr.employees_list` «Списки працівників»: the employees on a date by a filter with the
//! tenure.

use chrono::{Datelike, NaiveDate};
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{FieldEnum, FieldSet, Ref, ReportParams, ReportRowValues};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::{ContractKind, Employee, EmployeeTerms};
use crate::hr::model::person::{PersonInfo, age_on, younger_than};
use crate::hr::queries::employment::Timeline;
use crate::hr::registers::payroll_hr::HrTermsRecord;
use crate::hr::reports::common::{OrgParams, latest_hr, read_params};
use crate::hr::reports::hr_personnel_history;

/// The lists of «Списки працівників» (persons whom the КЗпП specially protects).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ListFilter {
    #[value(code = "ALL", label = "Усі працівники")]
    All,
    #[value(code = "UNDER18", label = "Особи до 18 років (ст. 187–198 КЗпП)")]
    Under18,
    #[value(code = "DISABLED", label = "Особи з інвалідністю (ст. 172 КЗпП)")]
    Disabled,
    #[value(
        code = "WOMEN_CHILDREN_UNDER3",
        label = "Жінки, які мають дітей до трьох років (ст. 176, 177 КЗпП)"
    )]
    WomenChildrenUnder3,
    #[value(code = "FIXED_TERM", label = "Строкові трудові договори (ст. 23 КЗпП)")]
    FixedTerm,
}

/// The parameters of «Списки працівників».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct EmployeesListParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "На дату")]
    pub date: NaiveDate,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[field(label = "Список", default_value(json!(ListFilter::All.code())))]
    pub filter: Option<ListFilter>,
}

/// A row of «Списки працівників»: an employee on the date.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct EmployeesListRow {
    #[column(label = "Табельний номер")]
    pub tab_number: String,
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Дата народження")]
    pub birth_date: Option<NaiveDate>,
    /// Full years on the date.
    #[column(label = "Вік")]
    pub age: Option<i64>,
    /// «ж», «ч», or blank when there is no person card.
    #[column(label = "Стать")]
    pub gender: String,
    #[column(label = "Підрозділ")]
    pub division: String,
    #[column(label = "Посада")]
    pub position: String,
    /// The rate of the position («0.5», «1»).
    #[column(label = "Ставка", kind = "decimal")]
    pub rate: String,
    #[column(label = "Вид договору")]
    pub contract_kind: String,
    #[column(label = "Працює з")]
    pub hire_date: Option<NaiveDate>,
    #[column(label = "Стаж у нас")]
    pub tenure: Option<String>,
}

/// The totals of «Списки працівників»: the number of employees.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
struct EmployeesListTotal {
    #[column(label = "Працівник")]
    name: String,
}

pub(crate) fn years_months(from: NaiveDate, to: NaiveDate) -> String {
    let mut months = Period::of(from).months_until(Period::of(to));
    if to.day() + 1 < from.day() {
        months -= 1;
    }
    let months = months.max(0);
    format!("{} р. {} міс.", months / 12, months % 12)
}

/// `hr.employees_list` «Списки працівників».
pub struct EmployeesList;

impl Report for EmployeesList {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.employees_list", "Списки працівників")
            .params(EmployeesListParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: EmployeesListParams = read_params(params)?;
        let (org, date) = (p.org.id(), p.date);
        let division = p.division.map(|r| r.id());
        // saturate: a report or a read method shows a missing value as empty (0 / blank); it writes
        // nothing to the books
        let filter = p.filter.unwrap_or(ListFilter::All);
        // The guarantees of ч. 3 ст. 184, ст. 176 КЗпП: women with children under 3
        // (`hr.guarantee_child_age`).
        let guarantee_age = match filter {
            ListFilter::WomenChildrenUnder3 => {
                Some(crate::hr::model::norms::keys::GUARANTEE_CHILD_AGE.on(ctx, date)?)
            }
            ListFilter::Under18
            | ListFilter::Disabled
            | ListFilter::FixedTerm
            | ListFilter::All => None,
        };
        // The minors of ст. 187 КЗпП (`hr.minor_age` on the date of the list).
        let minor_age = match filter {
            ListFilter::Under18 => Some(
                i32::try_from(crate::hr::model::norms::keys::MINOR_AGE.on(ctx, date)?)
                    .map_err(|e| Error::internal(e.to_string()))?,
            ),
            ListFilter::WomenChildrenUnder3
            | ListFilter::Disabled
            | ListFilter::FixedTerm
            | ListFilter::All => None,
        };
        let mut result = ReportResult::new(
            "Списки працівників",
            format!("{}, на {}", filter.label(), fmt_date(date)),
            EmployeesListRow::columns(),
        );
        let mut rows = Vec::new();
        for emp in Employee::list(ctx, &org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(ctx, &org, &emp)?;
            let Some(terms) = tl.terms_on(date).map(OnDate::into_value).cloned() else {
                continue;
            };
            let div = terms.division;
            if division.is_some() && div != division {
                continue;
            }
            let info = PersonInfo::of(ctx, &emp)?;
            let age = info.birth_date.map(|b| age_on(b, date));
            // The contract kind in the last order (`payroll.hr`, else the card).
            let contract = latest_hr(
                ctx,
                &org,
                &emp,
                (
                    HrTermsRecord::F.contract_kind,
                    EmployeeTerms::F.contract_kind,
                ),
                date,
            )?;
            let keep = match filter {
                ListFilter::Under18 => age.zip(minor_age).is_some_and(|(a, m)| a < m),
                ListFilter::Disabled => info.disabled_on(&emp, date),
                ListFilter::WomenChildrenUnder3 => {
                    info.female()
                        && info.children.iter().any(|c| {
                            c.birth <= date
                                && guarantee_age.is_some_and(|g| younger_than(c.birth, date, g))
                        })
                }
                ListFilter::FixedTerm => contract.is_some_and(ContractKind::has_end),
                ListFilter::All => true,
            };
            if !keep {
                continue;
            }
            let start = tl.employment_start(date);
            let repr = |id: Option<Id>| {
                // saturate: text for the user: a missing value shows as empty text
                id.map(|i| ctx.repr(&i.to_string()).unwrap_or_default())
                    // saturate: text for the user: a missing value shows as empty text
                    .unwrap_or_default()
            };
            let row = EmployeesListRow {
                tab_number: emp.code.clone(),
                name: emp.name.clone(),
                birth_date: info.birth_date,
                age: age.map(i64::from),
                gender: match info.sex.card() {
                    Some(engine::core_catalogs::Sex::Female) => "ж",
                    Some(engine::core_catalogs::Sex::Male) => "ч",
                    None => "",
                }
                .to_string(),
                division: repr(div),
                position: repr(terms.position.or(emp.position)),
                rate: terms.rate.value().normalize().to_string(),
                // saturate: text for the user: a missing value shows as empty text
                contract_kind: contract.map(|k| k.label()).unwrap_or_default().to_string(),
                hire_date: start,
                tenure: start.map(|s| years_months(s, date)),
            };
            rows.push((
                engine::catalog::uk_sort_key(&emp.name),
                ReportRow::of(0, &row).drill(
                    EmployeesListRow::F.name,
                    hr_personnel_history::drill(org, emp.reference()),
                ),
            ));
        }
        rows.sort_by(|a, b| a.0.cmp(&b.0));
        result.totals = EmployeesListTotal {
            name: format!("Усього: {}", rows.len()),
        }
        .cells();
        result.rows = rows.into_iter().map(|r| r.1).collect();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tenure_in_years_and_months() {
        let d = |s| kernel::parse_date(s).unwrap();
        assert_eq!(
            years_months(d("2025-01-01"), d("2026-11-01")),
            "1 р. 10 міс."
        );
        assert_eq!(
            years_months(d("2026-01-15"), d("2026-02-13")),
            "0 р. 0 міс."
        );
    }
}
