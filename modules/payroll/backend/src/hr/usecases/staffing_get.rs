//! `hr.staffing.get {org, date, division?, position?}`: the staffing table in force on a date, with
//! the occupancy of every position: units, salary, occupied, temporarily absent, vacant. Used by
//! the hiring form («вільно 0,5») and the «Штатний розпис і розстановка» screen.

use chrono::NaiveDate;
use engine::access::ProcAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::Access;
use schemars::JsonSchema;
use serde::Serialize;

use crate::hr::queries::staffing::{Holder, vacancies};

engine::input! {
    #[derive(Debug)]
    pub struct VacanciesInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
        division: "uuid",
        position: "uuid",
    }
}

/// The staffing table in force on a date with the occupancy of its positions.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "HrStaffing")]
pub struct Staffing {
    /// The staffing table in force; `null` if there is none on the date.
    pub schedule: Option<StaffingSchedule>,
    pub rows: Vec<StaffingRow>,
    pub totals: StaffingTotals,
}

/// The document of the staffing table in force.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrStaffingSchedule")]
pub struct StaffingSchedule {
    pub doc: Id,
    pub number: String,
    pub effective_date: Option<NaiveDate>,
}

/// One position: the units of the table and who occupies them (units as decimal text).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrStaffingRow")]
pub struct StaffingRow {
    pub division: Option<Id>,
    /// The name of the division (the client does not list the divisions).
    #[serde(rename = "division$", skip_serializing_if = "Option::is_none")]
    pub division_name: Option<String>,
    pub position: Option<Id>,
    /// The name of the position.
    #[serde(rename = "position$", skip_serializing_if = "Option::is_none")]
    pub position_name: Option<String>,
    pub classifier_code: String,
    pub units: String,
    pub salary: Amount,
    pub monthly_fund: Amount,
    pub occupied: String,
    pub temporarily_absent: String,
    /// `units − occupied`: negative if more units are occupied than the table has; zero outside the
    /// table.
    pub vacant: String,
    /// The position is not in the staffing table (occupied outside it).
    pub outside: bool,
    pub employees: Vec<Holder>,
}

/// The totals of the rows (a vacancy is never negative in the totals).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "HrStaffingTotals")]
pub struct StaffingTotals {
    pub units: String,
    pub occupied: String,
    pub temporarily_absent: String,
    pub vacant: String,
    pub monthly_fund: Amount,
}

pub struct StaffingGet;

fn dec(d: Decimal) -> String {
    d.normalize().to_string()
}

impl Query for StaffingGet {
    const NAME: &'static str = "hr.staffing.get";
    /// A method of the «Штатний розпис і розстановка» processor.
    const ACCESS: Access = Access::processor("hr.staffing", ProcAction::View);
    const DESCRIPTION: &'static str = "Чинний штатний розпис на дату і зайнятість посад: одиниць, оклад, зайнято, тимчасово відсутні, вакантно";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("date", "Дата"),
        ("division", "Підрозділ"),
        ("position", "Посада"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = VacanciesInput;
    type Output = Staffing;
    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: VacanciesInput, ctx: &engine::ReadCtx<'_>) -> Result<Staffing> {
        let (doc, rows) = vacancies(ctx, &input.org, *input.date)?;
        let division = input.division.map(|d| *d);
        let position = input.position.map(|p| *p);
        let names = ctx.names();
        let name = |id: Option<Id>| id.map(|i| names.get(&i.to_string()));
        let mut out = Vec::new();
        let (mut units, mut occupied, mut absent, mut vacant, mut fund) = (
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Decimal::ZERO,
            Amount::ZERO,
        );
        for r in rows {
            if division.is_some() && r.division != division
                || position.is_some() && r.position != position
            {
                continue;
            }
            units += r.units.value();
            occupied += r.occupied.value();
            absent += r.temporarily_absent.value();
            vacant += crate::hr::queries::staffing::free_units(&r);
            fund += r.monthly_fund;
            out.push(StaffingRow {
                division: r.division,
                division_name: name(r.division),
                position: r.position,
                position_name: name(r.position),
                classifier_code: r.classifier_code,
                units: dec(r.units.value()),
                salary: r.salary,
                monthly_fund: r.monthly_fund,
                occupied: dec(r.occupied.value()),
                temporarily_absent: dec(r.temporarily_absent.value()),
                vacant: dec(r.vacant.value()),
                outside: r.outside,
                employees: r.holders,
            });
        }
        let schedule = doc
            .map(|d| -> Result<StaffingSchedule> {
                Ok(StaffingSchedule {
                    doc: d.id,
                    number: d.number.clone(),
                    effective_date: d.header.read(
                        crate::hr::documents::staff_schedule::StaffScheduleHeader::F.effective_date,
                    )?,
                })
            })
            .transpose()?;
        Ok(Staffing {
            schedule,
            rows: out,
            totals: StaffingTotals {
                units: dec(units),
                occupied: dec(occupied),
                temporarily_absent: dec(absent),
                vacant: dec(vacant),
                monthly_fund: fund,
            },
        })
    }
}
