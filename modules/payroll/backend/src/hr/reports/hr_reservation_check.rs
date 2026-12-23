//! Report `hr.reservation_check` «Контроль критеріїв бронювання»: checks the employees reserved on
//! a date against the salary criteria of reservation (Порядок бронювання, постанова КМУ від
//! 27.01.2023 № 76, абз. 3 п. 8: the accrued monthly salary is at least the dated multiple of the
//! minimum wage; Критерії, абз. 3 пп. 6 п. 2: the average salary of the enterprise for the last
//! calendar month).

use crate::hr::model::work_rate::WorkRate;
use chrono::NaiveDate;
use engine::Severity;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, Ref, ReportParams, ReportRowValues};
use kernel::OnDate;

use crate::domain::text::fmt_date;
use crate::hr::documents::reservation::RESERVATION_STATUSES;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::model::catalogs::person::{MilitaryCategory, military_row_on};
use crate::hr::model::norms::keys as norms;
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::military::{
    comma, exemption_of, label, month_salary, person_item, reservation_on, salary_threshold,
};
use crate::hr::reports::common::{OrgParams, read_params};
use crate::model::settings::EXPIRING_SOON_DAYS;

/// The parameters of «Контроль критеріїв бронювання»: the month.
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct ReservationCheckParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "Місяць")]
    pub period: Period,
    /// The date on which the enterprise criterion is checked: the multiple, the minimum wage and
    /// the period of the average are taken as of this date (Критерії, абз. 3 пп. 6 п. 2: «за
    /// останній календарний місяць» / квартал before it).
    #[field(
        label = "Станом на",
        hint = "Типово — перше число місяця, наступного за місяцем звіту: тоді місяць звіту і є «останній календарний місяць» Критеріїв. Коефіцієнт, мінімальна зарплата і період середньої зарплати підприємства — на цю дату"
    )]
    pub as_of: Option<NaiveDate>,
}

/// A report row: a reserved employee checked against the criteria, or an enterprise total (its
/// average salary, the quota). A zero amount is left blank.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct ReservationCheckRow {
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Стан бронювання")]
    pub status: Option<String>,
    #[column(label = "Рішення про критичність")]
    pub decision: Option<String>,
    #[column(label = "Відстрочка до")]
    pub valid_to: Option<NaiveDate>,
    #[column(label = "Нараховано за місяць")]
    pub salary: Option<Amount>,
    #[column(label = "Поріг")]
    pub threshold: Option<Amount>,
    /// The result in words ([`result_word`]); its code is the cell `state` without a column.
    #[column(label = "Результат")]
    pub state_name: String,
    #[column(label = "Пояснення")]
    pub state_label: String,
}

/// The result code of a row (`ok`, `low`, `expiring`, `expired`, `exempt`). It is a cell without a
/// column, for the cases, the API and the «Критерії бронювання» indicator; the «Результат» column
/// says it in words.
pub const STATE: ColumnKey<String> = ColumnKey::flow("state");

/// The tone of a result code, the same as on the tiles (worded by [`Severity::state_word`]); `ok`
/// has none.
fn result_tone(code: &str) -> Option<Severity> {
    match code {
        "expired" => Some(Severity::Error),
        "low" | "expiring" => Some(Severity::Warning),
        "exempt" => Some(Severity::Info),
        _ => None,
    }
}

/// The word shown in the «Результат» column: the tone in words, or «Відповідає» when the criteria
/// are met.
fn result_word(code: &str) -> String {
    match result_tone(code) {
        Some(t) => t.state_word(),
        // `ok`: the criteria are met, no tone
        None => "Відповідає",
    }
    .to_string()
}

/// The row of the report with the code of its result and the colour of the word.
fn result_row(cells: &ReservationCheckRow, code: &str) -> ReportRow {
    let row = ReportRow::of(0, cells).put(&STATE, &code.to_string());
    match result_tone(code) {
        Some(t) => row.tone(ReservationCheckRow::F.state_name.name(), t),
        None => row,
    }
}

/// A money cell of a flow column: a zero is left blank (`ReportRow::amount`).
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

fn pct(n: Decimal) -> String {
    format!("{} %", comma(n.round_dp_with_strategy(1, kernel::ROUNDING)))
}

/// `hr.reservation_check` «Контроль критеріїв бронювання».
pub struct ReservationCheck;

impl Report for ReservationCheck {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.reservation_check", "Контроль критеріїв бронювання")
            .params(ReservationCheckParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: ReservationCheckParams = read_params(params)?;
        let (org, period) = (p.org.id(), p.period);
        let (mult, threshold) = salary_threshold(ctx, period)?;
        let mut result = ReportResult::new(
            "Контроль критеріїв бронювання",
            format!(
                "{}; поріг зарплати заброньованого — {} МЗП = {} (абз. 3 п. 8 Порядку бронювання, постанова КМУ № 76)",
                period.label_ua(),
                crate::hr::queries::military::comma(mult),
                crate::domain::text::fmt_amount(threshold)
            ),
            ReservationCheckRow::columns(),
        );
        let salaries = month_salary(ctx, &org, period)?;
        let salary_of = |e: &Id| {
            salaries
                .iter()
                .find(|x| x.0 == *e)
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .map_or(Amount::ZERO, |x| x.1)
        };
        let end = period.last_day();
        // «відстрочка спливає»: within the setting of the horizon (30 days by default)
        let soon = kernel::dates::add_days(end, EXPIRING_SOON_DAYS.get(ctx)?.get());
        // Under абз. 3 п. 8 Порядку № 76 the threshold does not apply to exempt enterprises (a
        // resident of Дія Сіті, the kinds of `hr.reservation_salary_exemptions` marked in the
        // decision); the coefficient 2,5 of абз. 4 is the norm `hr.reservation_mult_exceptions`.
        // Only the absences of the month are loaded here, selected by the key of their end dates.
        let absences = crate::hr::queries::employment::Absences::load_window(
            ctx,
            &org,
            period.first_day(),
            Some(end),
        )?;
        let (mut reserved, mut liable_n) = (0i64, 0i64);
        let mut any_combat = false;
        // The decisions of the granted reservations: the criterion of the enterprise follows them.
        let mut decisions: Vec<Id> = Vec::new();
        for emp in Employee::list(ctx, &org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(ctx, &org, &emp)?;
            if !tl.employed_any(period.first_day(), end) {
                continue;
            }
            if military_row_on(&person_item(ctx, &emp)?, end)?
                .and_then(|m| m.category)
                .is_some_and(MilitaryCategory::is_liable)
            {
                liable_n += 1;
            }
            let Some(st) = reservation_on(ctx, &org, emp.reference(), end)? else {
                continue;
            };
            if st.status == "CANCELLED" {
                continue;
            }
            let salary = salary_of(&emp.id);
            // Under абз. 4 п. 8 Порядку № 76 (постанова № 692) the norm
            // `hr.reservation_mult_exceptions` gives the multiple for an enterprise on a territory
            // of hostilities.
            let in_combat = crate::hr::queries::military::combat_territory(ctx, st.decision)?;
            any_combat |= in_combat && st.status == "GRANTED";
            if st.status == "GRANTED"
                && let Some(d) = st.decision
                && !decisions.contains(&d)
            {
                decisions.push(d);
            }
            let exempt = exemption_of(
                ctx,
                &org,
                st.decision.map(Ref::new),
                period.first_day(),
                end,
                norms::ReservationCriterion::Salary,
            )?;
            let threshold = crate::hr::queries::military::threshold_of(ctx, period, st.decision)?;
            // The threshold stays full in a month with an absence (sick leave, vacation, unpaid
            // leave) or part-time work, because п. 8 Порядку № 76 gives no proportion.
            let full = tl.employed_throughout(period.first_day(), end)
                && tl
                    .terms_on(end)
                    .map(OnDate::into_value)
                    .is_some_and(|t| t.rate >= WorkRate::new(Decimal::ONE))
                && !absences
                    .of(&emp.id)
                    .any(|a| a.from <= end && a.to >= period.first_day());
            let (state, text) = match st.valid_to {
                Some(v) if v < period.first_day() => {
                    ("expired", format!("строк відстрочки минув {}", fmt_date(v)))
                }
                _ if let Some(kind) = exempt.as_ref().filter(|_| st.status == "GRANTED") => (
                    "exempt",
                    format!(
                        "виняток, абз. 3 п. 8 Порядку № 76: {kind} — поріг зарплати не застосовується"
                    ),
                ),
                _ if st.status == "GRANTED" && salary < threshold => (
                    "low",
                    format!(
                        "зарплата {} менша за поріг {}: ризик анулювання бронювання{}",
                        crate::domain::text::fmt_amount(salary),
                        crate::domain::text::fmt_amount(threshold),
                        if full {
                            ""
                        } else {
                            " (місяць неповний або неповна ставка: п. 8 Порядку № 76 пропорції не дає)"
                        }
                    ),
                ),
                Some(v) if v <= soon => ("expiring", format!("відстрочка спливає {}", fmt_date(v))),
                _ => ("ok", String::new()),
            };
            if st.status == "GRANTED" {
                reserved += 1;
            }
            let cells = ReservationCheckRow {
                name: emp.name.clone(),
                status: Some(label(RESERVATION_STATUSES, &st.status)),
                decision: Some(
                    st.decision
                        .map(|d| ctx.repr(&d.to_string()))
                        .transpose()?
                        // saturate: a report or a read method shows a missing value as empty (0 / blank);
                        // it writes nothing to the books
                        .unwrap_or_default(),
                ),
                valid_to: st.valid_to,
                salary: flow(salary),
                // An exempt enterprise has no threshold.
                threshold: if exempt.is_some() {
                    None
                } else {
                    flow(threshold)
                },
                state_name: result_word(state),
                state_label: text,
            };
            let mut row = result_row(&cells, state);
            if let Some(d) = st.doc {
                row = row.drill(ReservationCheckRow::F.name, Drill::document(d));
            }
            result.rows.push(row);
        }
        // The enterprise criterion is the average salary of the insured employees for the last
        // calendar month (Критерії, абз. 3 пп. 6 п. 2, постанова № 76; 3 МЗП з 02.06.2026 —
        // постанова № 692). The accepted method computes it from the data of the monthly tax
        // report, as the letter of Мінекономіки від 10.08.2026 № 2713-08/975 (known from a
        // retelling) reads the criterion: (рядок 1.1 «заробітна плата» + 1.3 «перші 5 днів
        // тимчасової непрацездатності» + 1.4 «допомога по тимчасовій непрацездатності за рахунок
        // ПФУ») / рядок 092 «кількість працівників, яким нараховано заробітну плату» (Порядок № 4 у
        // ред. наказу № 243, розд. II п. 1; the program puts the same rows into J0500111,
        // `payroll::regforms`). The criterion exists from 23.11.2024
        // (`hr.reservation_avg_salary_mult` «не діє» before that). Its period is
        // `hr.reservation_avg_salary_period`: until 04.03.2025, the last calendar quarter ended by
        // the end of the month, with the sums and counts of its three months (unverified: the
        // letter speaks of a month); from 05.03.2025, the month itself. The criterion is checked on
        // the day «Станом на» (by default the first day of the next month), which sets its
        // multiple, the minimum wage and the period of the average.
        let as_of = match p.as_of {
            Some(d) => d,
            None => period.next().first_day(),
        };
        // Before 23.11.2024 the average salary criterion did not exist (постанова КМУ № 1332). Its
        // period is not in force then, so there is no average salary row.
        if let (Some(avg_mult), Some(period)) = (
            norms::RESERVATION_AVG_SALARY_MULT.on(ctx, as_of)?,
            norms::RESERVATION_AVG_SALARY_PERIOD.on(ctx, as_of)?,
        ) {
            let avg_mult = match norms::reservation_mult_exception(
                ctx,
                as_of,
                norms::ReservationException::CombatTerritory,
                norms::ReservationCriterion::AvgSalary,
            )? {
                Some(m) if any_combat => m.decimal(),
                Some(_) | None => avg_mult.exact().decimal(),
            };
            // The last calendar month before the day, or the last calendar quarter ended by it.
            let last = Period::of(as_of).prev();
            let months: Vec<Period> = match period {
                norms::ReservationAvgSalaryPeriod::Month => vec![last],
                norms::ReservationAvgSalaryPeriod::Quarter => {
                    let end = if last.is_quarter_end() {
                        last
                    } else {
                        last.quarter_start().prev()
                    };
                    let start = end.quarter_start();
                    std::iter::successors(Some(start), |m| (*m < end).then(|| m.next())).collect()
                }
            };
            // абз. 2 пп. 6 п. 2 Критеріїв: the state-owned, energy and the like enterprises have the
            // criterion of the average salary in the region for IV quarter 2021 instead
            let mut regional = None;
            for d in &decisions {
                regional = exemption_of(
                    ctx,
                    &org,
                    Some(Ref::new(*d)),
                    as_of,
                    as_of,
                    norms::ReservationCriterion::AvgSalary,
                )?;
                if regional.is_some() {
                    break;
                }
            }
            // The rows 1.1, 1.3, 1.4 and 092 of the tax report of the months.
            let (mut wages, mut sick_employer, mut sick_pfu, mut persons) =
                (Amount::ZERO, Amount::ZERO, Amount::ZERO, 0i64);
            for m in &months {
                let calc = crate::payroll::tax_calc(ctx, &org, *m)?;
                // A row without accruals is not in the map: its sum is zero.
                let row = |code: &str| -> Amount {
                    calc.section1
                        .iter()
                        .filter(|(k, _)| k.as_str() == code)
                        .map(|(_, a)| *a)
                        .sum()
                };
                wages += row("1.1");
                sick_employer += row("1.3");
                sick_pfu += row("1.4");
                persons += calc.wage_persons;
            }
            let fund = wages + sick_employer + sick_pfu;
            let mzp = crate::hr::queries::military::min_wage_on(ctx, as_of)?;
            let avg_threshold = Amount::new(mzp.decimal() * avg_mult);
            let money = crate::domain::text::fmt_amount;
            if let Some(kind) = regional {
                let cells = ReservationCheckRow {
                    name: "Середня зарплата підприємства".into(),
                    state_name: result_word("exempt"),
                    state_label: format!(
                        "станом на {}: {kind} — критерій середньої зарплати інший: не менше середньої заробітної плати в регіоні за IV квартал 2021 р. за даними Держстату (абз. 2 пп. 6 п. 2 Критеріїв, постанова КМУ № 76); програма його не перевіряє",
                        fmt_date(as_of)
                    ),
                    ..ReservationCheckRow::default()
                };
                result
                    .rows
                    .push(result_row(&cells, "exempt").style(RowStyle::Total));
            } else if persons > 0 {
                // The average with two decimals, as shown. **(unverified)**: using the unrounded
                // average is proposed.
                let avg = Amount::new(fund.decimal() / Decimal::from(persons));
                let code = if avg < avg_threshold { "low" } else { "ok" };
                let cells = ReservationCheckRow {
                    name: "Середня зарплата підприємства".into(),
                    salary: flow(avg),
                    threshold: flow(avg_threshold),
                    state_name: result_word(code),
                    state_label: format!(
                        "станом на {}: за податковим розрахунком (рядки 1.1 + 1.3 + 1.4) / рядок 092 = ({} + {} + {}) / {persons}; поріг {} МЗП (абз. 3 пп. 6 п. 2 Критеріїв, постанова КМУ № 76; склад — лист Мінекономіки від 10.08.2026 № 2713-08/975, у переказі)",
                        fmt_date(as_of),
                        money(wages),
                        money(sick_employer),
                        money(sick_pfu),
                        comma(avg_mult)
                    ),
                    ..ReservationCheckRow::default()
                };
                result
                    .rows
                    .push(result_row(&cells, code).style(RowStyle::Total));
            }
        }
        // The quota of абз. 1 п. 8 Порядку № 76 (`hr.reservation_quota_percent`, 50 %; «не діє»
        // before the Порядок).
        let quota = norms::RESERVATION_QUOTA_PERCENT.on(ctx, period.last_day())?;
        if liable_n > 0 {
            // The percentage of reserved employees: reserved × 100 / liable.
            let share = Decimal::from(reserved * 100) / Decimal::from(liable_n);
            let code = if quota.is_some_and(|q| share > q.value()) {
                "low"
            } else {
                "ok"
            };
            let cells = ReservationCheckRow {
                name: "Квота заброньованих".into(),
                state_name: result_word(code),
                state_label: format!(
                    "заброньовано {reserved} з {liable_n} військовозобов'язаних ({}); межа {} % (абз. 1 п. 8 Порядку № 76; винятки абз. 8–23 п. 5 і рішення органу за абз. 2 п. 8 програма не застосовує). З 03.07.2026 сумісники й особи з відстрочкою з інших причин враховуються лише за місцем роботи з найбільшим строком трудових відносин (абз. 3 п. 12); перевищення — заява про анулювання протягом 10 робочих днів (п. 9-2)",
                    pct(share),
                    quota.map_or_else(|| "—".to_string(), |q| comma(q.value()))
                ),
                ..ReservationCheckRow::default()
            };
            result
                .rows
                .push(result_row(&cells, code).style(RowStyle::Total));
        }
        Ok(result)
    }
}
