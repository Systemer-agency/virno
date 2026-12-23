//! Report `payroll.vacation_balances` «Залишки відпусток»: the days of the annual main vacation counted,
//! entitled, used and unused by employee on a date (ст. 6, 9 Закону «Про відпустки»).

use chrono::{Datelike, NaiveDate};
use engine::kinds::{Division, Organization};
use engine::prelude::*;
use engine::report::params_object;
use engine::typed::{FieldSet, Ref, ReportParams, TypedRow};
use engine::typed::{ReportRow, ReportRowValues};
use kernel::FractionalDays;
use kernel::OnDate;

use crate::hr::Employee as EmployeeCard;
use crate::payroll::reports::common::payslip_drill;

/// The columns of the report (`VacationRow::columns()`); the row builders write the cells with the
/// keys `C.<column>`.
#[derive(ReportRow, Debug, Clone, Default, PartialEq)]
pub struct VacationRow {
    #[column(label = "Працівник")]
    pub name: Option<String>,
    #[column(label = "Дата прийняття")]
    pub hired: Option<NaiveDate>,
    #[column(label = "Днів стажу для відпустки")]
    pub counted_days: Option<i64>,
    #[column(label = "Належить, к. дн.")]
    pub entitled: Option<i64>,
    #[column(label = "Використано, к. дн.")]
    pub used: Option<i64>,
    #[column(label = "Не використано, к. дн.")]
    pub unused: Option<i64>,
    #[column(label = "Компенсовано, к. дн.", kind = "decimal")]
    pub compensated: Option<String>,
    // The label is short so that it fits whole in two header lines; the norm goes into the hint
    // (the column tooltip).
    #[column(
        label = "Відкладено, к. дн.",
        kind = "decimal",
        hint(
            "Відкладено днів щорічної відпустки в період воєнного стану (ст. 12 Закону № 2136-IX), к. дн."
        )
    )]
    pub deferred: Option<String>,
    #[column(label = "Надано авансом", kind = "decimal")]
    pub advance: Option<String>,
}

/// The identifiers of the columns.
const C: VacationRowFields = VacationRow::F;

/// `payroll.vacation_balances`: «Залишки відпусток» on a date. For every employee it shows the days
/// counted for the annual main vacation (ст. 9 Закону «Про відпустки»), the entitled days (24
/// calendar days for a working year, ст. 6, proportionally, rounded up), and the used and unused
/// days. Drill-down: the employee's vacation documents through the payslip.
pub struct VacationBalances;

/// The parameters of the report: the date and the filters.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct VacationParams {
    #[field(label = "Організація")]
    pub org: Ref<Organization>,
    #[field(label = "На дату")]
    pub date: NaiveDate,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
    #[field(
        label = "Працівник",
        choice(ChoiceParam::field("@employedOn", "date").soft())
    )]
    pub employee: Option<Ref<engine::kinds::Employee>>,
    #[field(label = "За робочими роками і видами", default_value(json!(false)))]
    pub by_work_year: bool,
}

impl Report for VacationBalances {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("payroll.vacation_balances", "Залишки відпусток")
            .params(VacationParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let f = VacationParams::F;
        let p = params_object(params)?;
        let org = p.read_req(f.org)?.id();
        let date = p
            .read(f.date)
            .map_err(|_| Error::field(f.date.name(), "Дата має формат РРРР-ММ-ДД"))?
            .ok_or_else(|| Error::field(f.date.name(), "Не заповнено поле «На дату»"))?;
        let env = crate::payroll::calc::Env::load(ctx, org)?;
        let mut result = ReportResult::new(
            "Залишки відпусток",
            format!("на {}", kernel::format_date_ua(date)),
            VacationRow::columns(),
        );
        // A blank filter applies no filter; a damaged one is an error that names it.
        let division = p.read(f.division)?.map(|d| d.id());
        let only = p.read(f.employee)?.map(|e| e.id());
        let by_year = p.read(f.by_work_year)?.is_some_and(|b| b);
        let mut total = 0i64;
        for emp in EmployeeCard::list(ctx, &org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            if only.is_some_and(|o| o != emp.id) {
                continue;
            }
            let tl = crate::hr::Timeline::load(ctx, &org, &emp)?;
            let Some(start) = tl.employment_start(date) else {
                continue;
            };
            if tl.employment_end(date).is_some_and(|e| e < date) {
                continue;
            }
            if division.is_some()
                && tl
                    .terms_on(date)
                    .map(OnDate::into_value)
                    .and_then(|t| t.division)
                    .or(emp.division)
                    != division
            {
                continue;
            }
            let b = crate::payroll::closing::payroll_vacation_reserve::vacation_balance(
                &env, &emp, &tl, date,
            )?;
            let r = crate::hr::vacation_rights(ctx, &org, &emp, &tl, date, None)?;
            let dec = |d: FractionalDays| d.normalized().to_string();
            let compensated: FractionalDays = r
                .work_years
                .iter()
                .flat_map(|y| y.kinds.iter())
                .map(|k| k.compensated)
                .sum();
            let deferred: FractionalDays = r.totals.iter().map(|t| t.deferred_martial).sum();
            total += b.unused;
            let mut row = ReportRow::new(0)
                .cell(C.name.name(), &emp.name)
                .cell(C.hired.name(), start)
                .cell(C.counted_days.name(), b.counted_days)
                .cell(C.entitled.name(), b.entitled)
                .cell(C.used.name(), b.used)
                .cell(C.unused.name(), b.unused)
                .cell(C.compensated.name(), dec(compensated))
                .cell(C.deferred.name(), dec(deferred))
                .cell(C.advance.name(), dec(r.advance()))
                .drill(
                    C.name.name(),
                    payslip_drill(&org, Period::of(date), &emp.id.to_string()),
                );
            if by_year {
                for y in &r.work_years {
                    // The leave of ст. 19 is granted for a calendar year.
                    let yr = ReportRow::new(1).style(RowStyle::Group);
                    let mut yr = if y.calendar {
                        yr.cell(
                            C.name.name(),
                            format!(
                                "Календарний рік {} (ст. 19 Закону «Про відпустки»), з {}",
                                y.from.year(),
                                kernel::format_date_ua(y.from)
                            ),
                        )
                    } else {
                        yr.cell(
                            C.name.name(),
                            format!(
                                "Робочий рік {}–{}",
                                kernel::format_date_ua(y.from),
                                kernel::format_date_ua(y.to)
                            ),
                        )
                        .cell(C.counted_days.name(), y.counted)
                    };
                    for k in &y.kinds {
                        yr = yr.child(
                            ReportRow::new(2)
                                .cell(C.name.name(), &k.kind_label)
                                .cell(C.entitled.name(), dec(k.accrued + k.opening))
                                .cell(C.used.name(), dec(k.used))
                                .cell(C.unused.name(), dec(k.balance.positive_part()))
                                .cell(C.compensated.name(), dec(k.compensated))
                                .cell(C.deferred.name(), dec(k.deferred_martial))
                                .cell(C.advance.name(), dec((-k.balance).positive_part())),
                        );
                    }
                    row = row.child(yr);
                }
            }
            result.rows.push(row);
        }
        result.totals.write(C.unused, total);
        Ok(result)
    }
}
