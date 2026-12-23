//! Determines the category of an enterprise from the books ([`crate::domain::category`] makes the
//! decision). The inputs are the thresholds of the year from the regulated parameters
//! (`category_*`, the average annual NBU rate `statements.eur_avg_rate_<рік>`), the indicators of
//! the previous year (line 1300 on 31.12, line 2000, the average number of employees) and the
//! record in the register `org_category`.

use chrono::NaiveDate;
use engine::kinds::Organization;
use engine::notice::{Notice, Notices};
use engine::typed::Kind;
use rust_decimal::Decimal;
use serde::Serialize;

use crate::domain::category::*;
use crate::rules::notices::category::CategoryNotice;

/// Reads the thresholds valid on a date from the legal norms (`statements.category_*`; new values
/// from draft law № 15538 are added as data with a `valid_from`). Returns `None` if the thresholds
/// are not in force on the date: before 01.01.2018 the law had no categories (ч. 2 ст. 2 Закону
/// № 996-XIV у ред. Закону № 2164-VIII, C2, see [`crate::model::norms::CATEGORY_BEFORE_2018`]). The
/// numbers never come from the code.
pub fn thresholds(
    ctx: &dyn engine::PostingReads,
    date: NaiveDate,
) -> engine::Result<Option<Thresholds>> {
    use crate::model::norms::*;
    use engine::norms::keys::{Norm, NotInForce};
    let th = |[assets, revenue]: [Norm<kernel::Exact, NotInForce>; 2],
              employees: Norm<u32, NotInForce>|
     -> engine::Result<Option<Threshold>> {
        Ok(
            match (
                assets.on(ctx, date)?,
                revenue.on(ctx, date)?,
                employees.on(ctx, date)?,
            ) {
                (Some(a), Some(r), Some(n)) => Some(Threshold {
                    assets_eur: Eur::new(a.decimal()),
                    revenue_eur: Eur::new(r.decimal()),
                    employees: i64::from(n),
                }),
                _ => None,
            },
        )
    };
    Ok(
        match (
            th(
                [CATEGORY_MICRO_ASSETS_EUR, CATEGORY_MICRO_REVENUE_EUR],
                CATEGORY_MICRO_EMPLOYEES,
            )?,
            th(
                [CATEGORY_SMALL_ASSETS_EUR, CATEGORY_SMALL_REVENUE_EUR],
                CATEGORY_SMALL_EMPLOYEES,
            )?,
            th(
                [CATEGORY_MEDIUM_ASSETS_EUR, CATEGORY_MEDIUM_REVENUE_EUR],
                CATEGORY_MEDIUM_EMPLOYEES,
            )?,
        ) {
            (Some(micro), Some(small), Some(medium)) => Some(Thresholds {
                micro,
                small,
                medium,
            }),
            _ => None,
        },
    )
}

/// Where an indicator comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsIndicatorSource")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IndicatorSource {
    /// The general ledger of the previous year.
    Ledger,
    /// The comparatives of the statements (entered or imported).
    Comparatives,
    /// The payroll module (average number of employees, Інструкція № 286).
    Payroll,
    /// The organization card.
    Organization,
    /// Entered with the request.
    Entered,
    /// Not available.
    Missing,
}

/// The computation of the category for a year with its inputs.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsCategoryComputation")]
#[serde(rename_all = "camelCase")]
pub struct CategoryComputation {
    pub year: i32,
    pub indicators: Indicators,
    pub assets_source: IndicatorSource,
    pub revenue_source: IndicatorSource,
    pub employees_source: IndicatorSource,
    pub assets_eur: Eur,
    pub revenue_eur: Eur,
    pub result: Categorized,
    /// The category to apply, after the rule «двох років поспіль» (Закон № 996-XIV ст. 2 ч. 2).
    pub category: Category,
    pub thresholds: Thresholds,
    /// Notes of the computation: notices from the category notice catalog ([`CategoryNotice`]).
    pub notes: Notices,
}

impl IndicatorSource {
    /// The source of a previous-year value ([`kernel::PriorYearSource`]).
    pub fn of(source: kernel::PriorYearSource) -> IndicatorSource {
        match source {
            kernel::PriorYearSource::Ledger => IndicatorSource::Ledger,
            kernel::PriorYearSource::Comparatives => IndicatorSource::Comparatives,
            kernel::PriorYearSource::Entered => IndicatorSource::Entered,
        }
    }
}

/// Inputs entered with the request (they win over the ledger).
#[derive(Debug, Clone, Copy, Default)]
pub struct Entered {
    pub assets: Option<Hryvnias>,
    pub revenue: Option<Hryvnias>,
    pub employees: Option<i64>,
}

fn indicators_of(
    ctx: &dyn engine::PostingReads,
    org: &kernel::Id,
    year: i32,
    entered: Entered,
    notes: &mut Vec<Notice>,
) -> engine::Result<(
    Indicators,
    IndicatorSource,
    IndicatorSource,
    IndicatorSource,
)> {
    let prev = year - 1;
    let prev_year =
        kernel::Year::new(prev).map_err(|e| engine::Error::field("year", e.to_string()))?;
    let end = prev_year.last_day();
    let rate_code = crate::model::norms::EUR_AVG_RATE.code(&prev.to_string());
    let rate = crate::model::norms::EUR_AVG_RATE
        .on(ctx, &prev.to_string(), end)
        .map(|e| EurRate::new(e.decimal()))
        .map_err(|_| {
        engine::Error::business(format!(
            "Не задано середньорічний курс НБУ євро за {prev} рік (норма {rate_code}): додайте її версію в «Нормах законодавства»"
        ))
    })?;
    // Assets (line 1300 on 31.12 of the previous year) and net revenue (line 2000 of the previous
    // year) come from the single provider of previous-year values: the ledger when the program has
    // the period, the comparatives otherwise, each with its source.
    let frame = engine::year_frame::YearFrame::of(
        ctx,
        org,
        kernel::Year::new(year).map_err(|e| engine::Error::field("year", e.to_string()))?,
    )?;
    let prior = |form: &str, column, line: &str| -> engine::Result<(Hryvnias, IndicatorSource)> {
        Ok(
            match crate::ports::prior_year::prior_year_figure(
                ctx,
                &frame,
                form,
                column,
                line,
                frame.year().last_day(),
            )? {
                Some(f) => (
                    Hryvnias::new(f.value().decimal()),
                    IndicatorSource::of(f.source()),
                ),
                None => (Hryvnias::ZERO, IndicatorSource::Missing),
            },
        )
    };
    use engine::year_frame::PriorColumn;
    let (assets, a_src) = match entered.assets {
        Some(a) => (a, IndicatorSource::Entered),
        None => prior("1-м", PriorColumn::YearStart, "1300")?,
    };
    let (revenue, r_src) = match entered.revenue {
        Some(r) => (r, IndicatorSource::Entered),
        None => prior("2-м", PriorColumn::PreviousYear, "2000")?,
    };
    // Average number of employees (Інструкція № 286 п. 3.1: the staff + the external combined
    // jobs + the civil-law contracts): entered, payroll (the port `Staffing`), organization card.
    let (employees, n_src) = if let Some(n) = entered.employees {
        (n, IndicatorSource::Entered)
    } else if let Some(n) = annual_average_employees(ctx, org, prev_year, notes)? {
        (n, IndicatorSource::Payroll)
    } else {
        let item = ctx.catalog_item_of(Organization::CODE, org)?;
        match item
            .data
            .get("employees")
            .and_then(serde_json::Value::as_i64)
        {
            Some(n) => {
                notes.push(Notice::new(
                    CategoryNotice::EmployeesFromCard,
                    format!(
                        "Середню кількість працівників за {prev} рік взято з картки організації ({n}); модуль зарплати її не надав"
                    ),
                ));
                (n, IndicatorSource::Organization)
            }
            None => (0, IndicatorSource::Missing),
        }
    };
    for (src, what) in [
        (a_src, "балансова вартість активів"),
        (r_src, "чистий дохід від реалізації"),
        (n_src, "середня кількість працівників"),
    ] {
        if src == IndicatorSource::Missing {
            notes.push(Notice::new(
                CategoryNotice::IndicatorUnknown,
                format!(
                    "Показник «{what}» за {prev} рік невідомий: облік за {prev} рік у програмі не ведеться, порівняльних показників немає. Введіть порівняльні показники форм № 1 і № 2 («Фінансова звітність» → «Порівняльні показники») або значення вручну, інакше показник вважається нулем"
                ),
            ));
        }
    }
    Ok((
        Indicators {
            assets,
            revenue,
            employees,
            rate,
        },
        a_src,
        r_src,
        n_src,
    ))
}

/// Computes «Середня кількість працівників» of a year from the personnel records (the port
/// `engine::ports::Staffing`, [`crate::queries::survey::workers::annual_workers`], the same
/// computation as гр. 1 of № 1-підприємництво). It is the sum of the three indicators of Інструкція
/// зі статистики кількості працівників (наказ Держкомстату від 28.09.2005 № 286), п. 3.1:
/// «середньооблікової кількості штатних працівників; середньої кількості зовнішніх сумісників;
/// середньої кількості працюючих за цивільно-правовими договорами». A gig specialist counts as a
/// civil-law contract; a sole proprietor does not count (п. 3.3); a staff member who also has a
/// civil-law contract with the same employer counts once, as staff (п. 2.6.2). This is the
/// procedure of the statistics body that НП(С)БО 1 (розд. IV п. 4.4; додаток 1, примітка 2) and
/// НП(С)БО 25 (розд. I п. 3) refer to for the indicator «Середня кількість працівників» of the
/// annual statements, and Закон № 996-XIV (ст. 2 ч. 2) measures the category «за показниками річної
/// фінансової звітності».
///
/// Each indicator is a whole number (п. 1.9): the sum of its 12 monthly averages / 12 (п. 3.2.5,
/// 3.3), rounded half to even (додаток, п. 3: 2,5 → 2, 10,5 → 10). The three are then added
/// (додаток, п. 4: «471 + 2 + 7 = 480», a provisional decision). When an indicator is exactly a
/// half, the accountant gets a note (arithmetic rounding would give one more); when not only the
/// staff worked, a note with the composition. Returns `None` if the module is not installed or
/// nobody worked during the year (the organization card is then used); an error of the personnel
/// records is returned, not replaced by the card.
pub fn annual_average_employees(
    ctx: &dyn engine::PostingReads,
    org: &kernel::Id,
    year: kernel::Year,
    notes: &mut Vec<Notice>,
) -> engine::Result<Option<i64>> {
    use crate::queries::survey::workers::{annual_workers, even_of_months};
    use engine::ports::WorkerKind;
    let Some(staffing) = ctx.port::<dyn engine::ports::Staffing>() else {
        return Ok(None);
    };
    let w = annual_workers(ctx, staffing, org, year, |_, _| Ok(()))?;
    if !w.employed() {
        return Ok(None);
    }
    let kinds = [
        (
            WorkerKind::Staff,
            "Середньооблікова кількість штатних працівників",
            "штатні",
        ),
        (
            WorkerKind::ExternalCombined,
            "Середня кількість зовнішніх сумісників",
            "зовнішні сумісники",
        ),
        (
            WorkerKind::CivilContract,
            "Середня кількість працюючих за цивільно-правовими договорами",
            "за цивільно-правовими договорами",
        ),
    ];
    for (kind, label, _) in kinds {
        let sum = w.month_sum(kind);
        let n = even_of_months(sum);
        // An exact half that the even digit rounds down (k,5 with an even k): the arithmetic rule
        // would give one more.
        if sum % 12 == 6 && n * 12 < sum {
            // not-a-norm: technical: a calendar constant, 12 months in a year (the average for a
            // year = the sum of the months ÷ 12)
            let exact = kernel::Exact::new(Decimal::from(sum) / Decimal::from(12));
            notes.push(Notice::new(
                CategoryNotice::EmployeesEvenDigit,
                format!(
                    "{label} за {year} рік: {sum} / 12 = {} → {n} за правилом парної цифри (Інструкція № 286, додаток, п. 3; НП(С)БО 1, додаток 1, примітка 2). Арифметично було б {}. Кількість можна ввести вручну",
                    exact.decimal().normalize().to_string().replace('.', ","),
                    n + 1
                ),
            ));
        }
    }
    let total = w.total();
    if w.listed.iter().any(|k| *k != WorkerKind::Staff) {
        let parts: Vec<String> = kinds
            .iter()
            .map(|(kind, _, short)| format!("{short} {}", w.average(*kind)))
            .collect();
        let gig = if w.gig {
            "; гіг-спеціалістів ураховано як працюючих за цивільно-правовими договорами"
        } else {
            ""
        };
        notes.push(Notice::new(
            CategoryNotice::EmployeesComposition,
            format!(
                "Середня кількість працівників за {year} рік: {} = {total} (Інструкція № 286, п. 3.1; НП(С)БО 1, додаток 1, примітка 2){gig}",
                parts.join(" + ")
            ),
        ));
    }
    Ok(Some(total))
}

/// Returns the text of the warning that the «Середня кількість працівників» of the annual
/// statements of `year` (from the organization card) differs from the number in the personnel
/// records ([`annual_average_employees`]). The balance sheet header and the XML keep the card
/// number (the accountant may have reasons to enter another one), but it is the same indicator that
/// the category of the enterprise is measured by (ст. 2 Закону № 996-XIV: «за показниками річної
/// фінансової звітності»), so two different numbers in one set of statements contradict each other.
/// Returns `None` if the card is empty, the personnel records give nothing, or the numbers agree.
pub fn card_employees_warning(
    ctx: &dyn engine::PostingReads,
    org: &kernel::Id,
    year: kernel::Year,
) -> engine::Result<Option<String>> {
    let item = ctx.catalog_item_of(Organization::CODE, org)?;
    let Some(card) = item
        .data
        .get("employees")
        .and_then(serde_json::Value::as_i64)
    else {
        return Ok(None);
    };
    let mut notes = Vec::new();
    let Some(computed) = annual_average_employees(ctx, org, year, &mut notes)? else {
        return Ok(None);
    };
    Ok((card != computed).then(|| {
        format!(
            "Середня кількість працівників за {year} рік у картці організації — {card}, а за кадровими даними — {computed} (штатні + зовнішні сумісники + працюючі за цивільно-правовими договорами, Інструкція № 286, п. 3.1). У шапці звітності стоїть число з картки, а категорію підприємства на наступний рік визначає число з кадрових даних"
        )
    }))
}

/// Determines the category of the enterprise for `year` by the indicators of `year − 1` and the
/// rule «двох років поспіль», which always applies (Закон № 996-XIV ст. 2 ч. 2, ред. від
/// 01.04.2026: «Якщо підприємство однієї з наведених категорій за показниками річної фінансової
/// звітності протягом двох років поспіль не відповідає наведеним критеріям, воно відноситься до
/// відповідної категорії підприємств»). Let P be the category recorded for `year − 1` (register
/// `org_category`), K1 the category by the indicators of `year − 1` and K2 the category by those of
/// `year − 2`:
/// * if K1 = P, the result is P;
/// * if K1 ≠ P and K2 ≠ P (the second year in a row outside the criteria of P), the result is K1;
/// * if K1 ≠ P, and K2 = P or there are no indicators of `year − 2`, the result is P: this is the
///   first year outside the criteria.
///
/// Without a record for `year − 1` (a newly formed enterprise: «Новоутворені підприємства …
/// застосовують показники на дату складання річної фінансової звітності»), the result is K1, and
/// the rule does not apply.
pub fn compute_for_year(
    ctx: &dyn engine::PostingReads,
    org: &kernel::Id,
    year: i32,
    entered: Entered,
) -> engine::Result<CategoryComputation> {
    let mut notes = Vec::new();
    // Take the thresholds of the year the category is determined for, as of its first day (the
    // indicators are those of the previous year on 31.12): the category of 2018 uses the criteria
    // of Закон № 2164-VIII in force from 01.01.2018 (a read on 31.12 of the previous year would
    // find no version).
    let year_start = |y: i32| {
        kernel::Year::new(y)
            .map(kernel::Year::first_day)
            .map_err(|e| engine::Error::field("year", e.to_string()))
    };
    let Some(th) = thresholds(ctx, year_start(year)?)? else {
        return Err(engine::Error::field(
            "year",
            crate::model::norms::CATEGORY_BEFORE_2018,
        ));
    };
    let (ind, a_src, r_src, n_src) = indicators_of(ctx, org, year, entered, &mut notes)?;
    let result = categorize(&ind, &th);
    let mut category = result.category;
    if let Some(previous) = crate::queries::store::category_record(ctx, org, year - 1)?
        && previous.category != category
    {
        let p = previous.category;
        let start2 = year_start(year - 1)?;
        // K2 uses the indicators of `year − 2`; there are none when the rate is not set or nothing
        // is known.
        let known = match indicators_of(ctx, org, year - 1, Entered::default(), &mut Vec::new()) {
            Ok(k) => Some(k),
            // saturate: there is no K2 when the rate of the year is not set or the year is outside
            // the books (`indicators_of` refuses); a failed read is an error, not «no K2»
            Err(engine::Error::Business(_) | engine::Error::Validation { .. }) => None,
            Err(e) => return Err(e),
        };
        let k2 = match known
            .filter(|(_, a, r, n)| [a, r, n].iter().any(|s| **s != IndicatorSource::Missing))
        {
            // The thresholds of the year `year − 1`. When they are not in force (before 2018), it
            // is the same as having no indicators, because the category of that year did not follow
            // these criteria (C2).
            Some((i, ..)) => thresholds(ctx, start2)?.map(|t| categorize(&i, &t).category),
            None => None,
        };
        match k2 {
            Some(k2) if k2 != p => notes.push(Notice::new(
                CategoryNotice::TwoYearsChanged,
                format!(
                    "Правило двох років поспіль: показники {} і {} років не відповідають критеріям категорії «{}» — з {year} року категорія «{}»",
                    year - 2,
                    year - 1,
                    p.label(),
                    category.label()
                ),
            )),
            _ => {
                notes.push(Notice::new(
                    CategoryNotice::TwoYearsKept,
                    format!(
                        "Правило двох років поспіль: показники {} року дають категорію «{}», але це перший рік невідповідності критеріям категорії «{}»; категорія лишається «{}»",
                        year - 1,
                        category.label(),
                        p.label(),
                        p.label()
                    ),
                ));
                category = p;
            }
        }
    }
    Ok(CategoryComputation {
        year,
        indicators: ind,
        assets_source: a_src,
        revenue_source: r_src,
        employees_source: n_src,
        assets_eur: ind.rate.euros(ind.assets),
        revenue_eur: ind.rate.euros(ind.revenue),
        result,
        category,
        thresholds: th,
        notes: notes.into_iter().collect(),
    })
}
