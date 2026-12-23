//! The workers of № 1-підприємництво (річна): гр. 1 of section 3 and section 6 (ряд. 600, 601)
//! from the personnel records (the port `engine::ports::Staffing`), the average number by the
//! instruction of Держстат.

use std::collections::{BTreeMap, BTreeSet};

use engine::notice::Notice;
use engine::ports::{Staffing, WorkerKind, WorkerMonth};
use engine::prelude::*;
use kernel::Exact;

use super::attrs::Attrs;
use super::compute::Survey;
use crate::rules::notices::survey::SurveyNotice;

/// Гр. 1, ряд. 600 and 601 from the personnel records, by month ([`annual_workers`]).
pub(super) fn workers(
    ctx: &ReadCtx<'_>,
    org: &Id,
    year: i32,
    s: &mut Survey,
    a: &mut Attrs,
) -> Result<()> {
    let Some(staffing) = ctx.port::<dyn Staffing>() else {
        s.notices.push(Notice::new(
            SurveyNotice::Remark,
            "Немає модуля «Зарплата і кадри»: середню кількість працівників (графа 1 розділу 3) і розділ 6 заповніть вручну",
        ));
        return Ok(());
    };
    s.workers.available = true;
    let year = kernel::Year::new(year).map_err(|e| Error::field("year", e.to_string()))?;
    // The allocation base for the workers shared by several activities (Роз'яснення, розд. IV.2:
    // «пропорційно витратам»): the cost of the products and goods sold, of the products for own use
    // and of the non-current assets made by the enterprise.
    let bases: Vec<((String, String), Exact)> = s
        .activities
        .iter()
        .map(|(k, act)| {
            (
                (k.clone(), act.name.clone()),
                Exact::from(act.cost_of_sales + act.own_use + act.own_invest),
            )
        })
        .filter(|(_, b)| *b > Exact::ZERO)
        .collect();
    let base_total: Exact = bases.iter().map(|(_, b)| *b).sum();
    let mut shared_without_base = false;
    let annual = annual_workers(ctx, staffing, org, year, |w, share| {
        let employee = w.employee.to_string();
        if a.shared(ctx, &employee)? {
            if base_total.is_zero() {
                shared_without_base = true;
            } else {
                for (k, b) in &bases {
                    *s.activity(Some(k.clone()))
                        .worker_days
                        .entry(w.kind)
                        .or_default() +=
                        // saturate: with a zero base of the shares there is nothing to distribute
                        (share * *b).checked_div(base_total).unwrap_or(Exact::ZERO);
                }
                return Ok(());
            }
        }
        let kved = a.kved_of(ctx, &[&Some(employee)])?;
        *s.activity(kved).worker_days.entry(w.kind).or_default() += share;
        Ok(())
    })?;
    // The hours worked in the months before the start of the books are not in the program: the row
    // holds the months that the program keeps, not an estimate from the calendar (Роз'яснення,
    // розд. VII п. 2: «фактично відпрацьованих»).
    let frame = engine::year_frame::YearFrame::of(ctx, org, year)?;
    let start = frame.books_from();
    if frame.mid_year()
        && let Some(before) = start.pred_opt()
    {
        s.notices.push(Notice::new(SurveyNotice::Remark, format!(
            "Кількість відпрацьованих годин (ряд. 601): години штатних працівників і зовнішніх сумісників — лише з {}, з початку обліку в програмі; за {}–{} їх у програмі немає. Додайте їх до рядка з попередніх облікових даних (табелів)",
            kernel::format_date_ua(start),
            kernel::format_date_ua(year.first_day()),
            kernel::format_date_ua(before),
        )));
        // The balances «на початок року» are the opening balances of the day before the start: they
        // are the state at 1 January only when nothing moved before the start.
        s.notices.push(Notice::new(SurveyNotice::Remark, format!(
            "Показники «на початок року» (розділ III гр. 11, 13, 15; розділ VII ряд. 700 гр. 1; розділ VIII первісна й залишкова вартість на початок року) взято з вступних залишків на {} — це стан на день перед початком обліку в програмі, а не на {}. Якщо до початку обліку був рух, виправте їх за даними попередньої програми",
            kernel::format_date_ua(before),
            kernel::format_date_ua(year.first_day()),
        )));
    }
    s.workers.average = annual.averages();
    s.workers.fte = annual.ftes();
    s.workers.hours = annual.hours;
    if shared_without_base {
        s.notices.push(Notice::new(
            SurveyNotice::Remark,
            "Є працівники, позначені як зайняті в кількох видах діяльності, але в обліку року немає собівартості реалізації, продукції для власних потреб чи необоротних активів, створених власними силами: їх віднесено до виду діяльності з картки (Роз'яснення, розд. IV.2)",
        ));
    }
    Ok(())
}

/// The workers of a year by kind: the three indicators of the «середня кількість працівників»
/// (Інструкція зі статистики кількості працівників, наказ Держкомстату від 28.09.2005 № 286,
/// п. 3.1: «визначається як сума таких показників: середньооблікової кількості штатних працівників;
/// середньої кількості зовнішніх сумісників; середньої кількості працюючих за цивільно-правовими
/// договорами»), the full-time equivalent and the hours worked. One computation serves both гр. 1
/// of № 1-підприємництво and the category criterion of an enterprise (ст. 2 Закону № 996-XIV), so
/// the two numbers agree by construction.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnnualWorkers {
    /// For each kind, the sum of the 12 monthly averages, each a whole number (п. 1.9) rounded half
    /// to even (додаток, п. 3). This is the numerator of the annual average (п. 3.2.5, 3.3).
    pub month_sums: BTreeMap<WorkerKind, i64>,
    /// The same for the full-time equivalent (розд. 4, п. 4.4).
    pub fte_sums: BTreeMap<WorkerKind, i64>,
    /// The hours worked (unrounded).
    pub hours: Exact,
    /// The kinds that had an employee on the list on any day of the year.
    pub listed: BTreeSet<WorkerKind>,
    /// A gig specialist is counted among the civil-law contracts.
    pub gig: bool,
}

impl AnnualWorkers {
    /// Somebody worked for the organization in the year (a staff member on maternity leave the
    /// whole year included).
    pub fn employed(&self) -> bool {
        !self.month_sums.is_empty()
    }

    /// The sum of the 12 monthly averages of a kind ([`Self::month_sums`]).
    pub fn month_sum(&self, kind: WorkerKind) -> i64 {
        // saturate: with no one of the kind in the year, the sum over no months is 0
        self.month_sums.get(&kind).copied().unwrap_or(0)
    }

    /// The annual average of a kind: the sum of the months / 12, rounded half to even (п. 3.2.5,
    /// 3.3; each kind separately).
    pub fn average(&self, kind: WorkerKind) -> i64 {
        even_of_months(self.month_sum(kind))
    }

    /// The annual averages of the kinds seen in the year.
    pub fn averages(&self) -> BTreeMap<WorkerKind, i64> {
        self.month_sums
            .iter()
            .map(|(k, sum)| (*k, even_of_months(*sum)))
            .collect()
    }

    /// The annual full-time equivalents of the kinds seen in the year.
    pub fn ftes(&self) -> BTreeMap<WorkerKind, i64> {
        self.fte_sums
            .iter()
            .map(|(k, sum)| (*k, even_of_months(*sum)))
            .collect()
    }

    /// «Середня кількість працівників» (п. 3.1): the sum of the three whole indicators, each
    /// rounded separately (додаток, п. 4: «471 + 2 + 7 = 480»).
    pub fn total(&self) -> i64 {
        self.averages().values().sum()
    }
}

/// The workers of `org` in `year` from the personnel records (the port [`Staffing`], month by
/// month). The monthly average of a kind is its person-days on the list divided by the days of the
/// month, rounded half to even to a whole number (Інструкція № 286 п. 1.9, 3.2, 3.3; додаток,
/// п. 3). `each` receives every person of every month with the share of the month that the person
/// is on the list (№ 1-підприємництво spreads it by the kind of activity).
pub fn annual_workers(
    ctx: &dyn PostingReads,
    staffing: &dyn Staffing,
    org: &Id,
    year: kernel::Year,
    mut each: impl FnMut(&WorkerMonth, Exact) -> Result<()>,
) -> Result<AnnualWorkers> {
    let mut out = AnnualWorkers::default();
    for month in kernel::Month::all() {
        let p = Period::from_parts(year, month);
        let days = Exact::new(p.days().into());
        let mut listed: BTreeMap<WorkerKind, i64> = BTreeMap::new();
        let mut fte: BTreeMap<WorkerKind, Exact> = BTreeMap::new();
        for w in staffing.month_workers(ctx, org, p)? {
            // The part of the month that the employee is on the list.
            let share = per_day(w.listed_days, days);
            *listed.entry(w.kind).or_default() += w.listed_days;
            *fte.entry(w.kind).or_default() += w.fte;
            out.hours += w.worked_hours;
            if w.listed_days > 0 {
                out.listed.insert(w.kind);
                out.gig |= w.gig;
            }
            each(&w, share)?;
        }
        // Monthly figures are whole numbers (п. 1.9): the monthly average is the person-days
        // divided by the days of the month, rounded half to even (додаток, п. 3).
        for (k, person_days) in listed {
            *out.month_sums.entry(k).or_default() += even(per_day(person_days, days));
        }
        for (k, v) in fte {
            *out.fte_sums.entry(k).or_default() += even(v);
        }
    }
    Ok(out)
}

/// Person-days divided by the days of a month.
fn per_day(person_days: i64, days: Exact) -> Exact {
    Exact::new(person_days.into())
        .checked_div(days)
        // saturate: a month has 28–31 days, the division never fails
        .unwrap_or(Exact::ZERO)
}

/// Rounds the exact value to a whole number half to even (Інструкція № 286, додаток: «Якщо остання
/// значуща цифра "5", то … збільшується на одиницю, якщо вона непарна, а парна залишається без
/// змін»; 2,5 → 2, 3,5 → 4).
pub fn even(v: Exact) -> i64 {
    kernel::Rounding::even_digit(v.decimal(), 0)
        .try_into()
        // saturate: a whole number of persons fits i64
        .unwrap_or(0)
}

/// The annual value from the sum of the twelve monthly values, rounded half to even.
pub fn even_of_months(sum: i64) -> i64 {
    even(
        Exact::new(sum.into())
            .checked_div(Exact::new(12.into()))
            // saturate: a twelfth of the year sum (the divisor is the nonzero 12)
            .unwrap_or(Exact::ZERO),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn even_rounding_of_the_instruction() {
        let x = |v: &str| Exact::from(v.parse::<Amount>().unwrap());
        assert_eq!(even(x("2.5")), 2);
        assert_eq!(even(x("3.5")), 4);
        assert_eq!(even(x("6.5")), 6);
        assert_eq!(even(x("0.25")), 0);
        assert_eq!(even(x("5.68")), 6);
        assert_eq!(even_of_months(30), 2);
    }
}
