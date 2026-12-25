//! Report `hr.turnover` «Рух і плинність кадрів» (Інструкція зі статистики кількості працівників
//! № 286, п. 5.4, 5.7.2): hires and dismissals by groups of reasons, and the turnover rate by
//! period.

use chrono::NaiveDate;
use engine::kinds::Division;
use engine::prelude::*;
use engine::typed::{FieldEnum, FieldSet, Ref, ReportParams, ReportRowValues, TypedRow};
use kernel::OnDate;
use rust_decimal::RoundingStrategy;

use crate::domain::count::Tally;
use crate::domain::text::fmt_date;
use crate::hr::documents::dismissal::model::{DismissalBasis, DismissalHeader};
use crate::hr::model::calendar::Calendar;
use crate::hr::model::catalogs::employee::{Employee, EmploymentType};
use crate::hr::queries::employment::Timeline;
use crate::hr::queries::headcount::leaves_list_on;
use crate::hr::registers::payroll_hr::{HR_REGISTER, HrTermsRecord, TermsEvent};
use crate::hr::reports::common::{OrgParams, check_range, read_params};

fn pct(part: i64, whole: Decimal) -> Option<String> {
    if whole <= Decimal::ZERO {
        return None;
    }
    let v = (Decimal::from(part) * Decimal::from(100) / whole)
        .round_dp_with_strategy(1, RoundingStrategy::MidpointAwayFromZero);
    Some(format!("{v:.1}"))
}

/// The periodicity of the report rows.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TurnoverPeriodicity {
    #[value(code = "MONTH", label = "Місяць")]
    Month,
    #[value(code = "QUARTER", label = "Квартал")]
    Quarter,
    #[value(code = "YEAR", label = "Рік")]
    Year,
}

/// The parameters of «Рух і плинність кадрів».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct TurnoverParams {
    #[field(flatten)]
    pub org: OrgParams,
    #[field(label = "З")]
    pub from: NaiveDate,
    #[field(label = "По")]
    pub to: NaiveDate,
    #[field(
        label = "Періодичність",
        default_value(json!(TurnoverPeriodicity::Month.code()))
    )]
    pub periodicity: Option<TurnoverPeriodicity>,
    #[field(label = "Підрозділ")]
    pub division: Option<Ref<Division>>,
}

/// A report row: a period, or the totals. The average headcount is a whole number written as a
/// decimal («12»); the rates are percentages with one decimal digit («8.3»), blank without an
/// average headcount.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq, Default)]
pub struct TurnoverRow {
    #[column(label = "Період")]
    pub period: Option<String>,
    #[column(label = "Середньооблікова кількість", kind = "int")]
    pub avg_headcount: String,
    #[column(label = "Прийнято")]
    pub hired: i64,
    #[column(label = "Звільнено")]
    pub left: i64,
    #[column(label = "У т. ч. за власним бажанням")]
    pub left_voluntary: i64,
    #[column(label = "З них з поважних причин (п. 5.4)")]
    pub left_voluntary_good: i64,
    #[column(label = "У т. ч. за порушення дисципліни, невідповідність посаді")]
    pub left_discipline: i64,
    #[column(label = "У т. ч. з інших причин")]
    pub left_other: i64,
    #[column(label = "Коефіцієнт обороту з прийому, %", kind = "decimal")]
    pub hire_rate: Option<String>,
    #[column(label = "Коефіцієнт обороту з вибуття, %", kind = "decimal")]
    pub leave_rate: Option<String>,
    #[column(label = "Коефіцієнт загального обороту, %", kind = "decimal")]
    pub total_rate: Option<String>,
    #[column(label = "Коефіцієнт плинності, %", kind = "decimal")]
    pub turnover_rate: Option<String>,
}

impl TurnoverRow {
    /// The counts and rates of a period (or of the whole range) from its average headcount. Per
    /// п. 5.7.1, the turnover rates for hiring, leaving and in total (обороту з прийому, з вибуття,
    /// загального обороту); per п. 5.7.2, the staff turnover rate (плинності), which counts leaving
    /// за власним бажанням (крім поважних причин п. 5.4) і за порушення дисципліни, невідповідність
    /// посаді.
    fn of(
        period: Option<String>,
        avg: &str,
        rate: impl Fn(i64) -> Option<String>,
        c: Counts,
    ) -> Self {
        TurnoverRow {
            period,
            avg_headcount: avg.to_string(),
            hired: c.hired,
            left: c.left,
            left_voluntary: c.voluntary,
            left_voluntary_good: c.good,
            left_discipline: c.discipline,
            left_other: c.other,
            hire_rate: rate(c.hired),
            leave_rate: rate(c.left),
            total_rate: rate(c.hired + c.left),
            turnover_rate: rate(c.voluntary - c.good + c.discipline),
        }
    }
}

/// The counts of a period: the hired, the dismissed and the dismissed by group (`voluntary`
/// includes `good`).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Counts {
    hired: i64,
    left: i64,
    voluntary: i64,
    good: i64,
    discipline: i64,
    other: i64,
}

impl std::ops::AddAssign for Counts {
    fn add_assign(&mut self, o: Counts) {
        self.hired += o.hired;
        self.left += o.left;
        self.voluntary += o.voluntary;
        self.good += o.good;
        self.discipline += o.discipline;
        self.other += o.other;
    }
}

/// The turnover group of a dismissal ([`leaving_group`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LeavingGroup {
    /// За власним бажанням.
    Voluntary,
    /// За власним бажанням з поважних причин п. 5.4 (not in the turnover).
    Good,
    /// За прогул та інші порушення трудової дисципліни, невідповідність займаній посаді.
    Discipline,
    /// The rest.
    Other,
}

/// A personnel move of a main record counted by the report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Move {
    Hire,
    Dismissal(LeavingGroup),
}

/// Group of a dismissal for the turnover (Інструкція зі статистики кількості працівників, наказ
/// Держкомстату від 28.09.2005 № 286, п. 5.7.2): `voluntary` is за власним бажанням; `good` is за
/// власним бажанням з поважних причин п. 5.4 (not in the turnover), among them the agreement of the
/// parties (п. 5.4 names it a good reason, so it is never in the turnover); `discipline` is «за
/// прогул та інші порушення трудової дисципліни, невідповідність займаній посаді»; `other` is the
/// rest, among them the transfers to another employer (п. 5.6).
///
/// `good_reason` means the dismissal is marked «з поважної причини» (`goodReason`). Ст. 41 КЗпП has
/// a value per point: the guilty acts (пп. 1, 1-1, 1-2, 2, 3 ч. 1) are discipline, the rest of it
/// is «other» (the point is not read from the text of the order).
pub fn leaving_group(basis: Option<DismissalBasis>, good_reason: bool) -> LeavingGroup {
    use DismissalBasis as B;
    let Some(basis) = basis else {
        return LeavingGroup::Other;
    };
    match basis {
        // п. 1 ст. 36 КЗпП is the agreement of the parties (угода сторін). П. 5.4 Інструкції № 286
        // counts among those who left voluntarily «усі працівники, що вибули у зв'язку з
        // розірванням трудового договору з ініціативи працівника, а також у випадках: угоди сторін;
        // …», listing it among the good reasons, so it does not count in the turnover (п. 5.7.2).
        B::Art36P1 => LeavingGroup::Good,
        B::Art38 | B::Law2136Art4 if good_reason => LeavingGroup::Good,
        B::Art38 | B::Law2136Art4 => LeavingGroup::Voluntary,
        // ч. 3 ст. 38 і ст. 39 КЗпП — the employee leaves because the employer breaks the law or
        // the contract. П. 5.4 Інструкції № 286 does not name them, but its list is open («інших
        // поважних причин»): they are good reasons, not in the turnover, whatever the mark says.
        B::Art38Violation | B::Art39Violation => LeavingGroup::Good,
        // «за прогул та інші порушення трудової дисципліни, невідповідність займаній посаді»:
        // unfitness found during the probation (п. 11 ст. 40) is also unfitness, and mobbing
        // established by a court (п. 12 ст. 40, п. 1-2 ст. 41) is a breach of discipline.
        B::Art40P2
        | B::Art40P3
        | B::Art40P4
        | B::Art40P7
        | B::Art40P8
        | B::Art40P11
        | B::Art40P12
        | B::Art41P1
        | B::Art41P1_1
        | B::Art41P1_2
        | B::Art41P2
        | B::Art41P3 => LeavingGroup::Discipline,
        // The grounds not named above are «other».
        B::Art36P2
        | B::Art36P3
        | B::Art36P5
        | B::Art36P6
        | B::Art36P7
        | B::Art36P8
        | B::Art36P8_2
        | B::Art36P8_3
        | B::Art40P1
        | B::Art40P1Liquidation
        | B::Art40P5
        | B::Art40P6
        | B::Art41P4
        | B::Art41P4_1
        | B::Art41P5
        | B::Art41P6
        | B::Art45
        | B::Other => LeavingGroup::Other,
    }
}

/// The periods of `from..=to` by periodicity: `(label, first, last, months)`.
fn periods(
    from: NaiveDate,
    to: NaiveDate,
    periodicity: TurnoverPeriodicity,
) -> Vec<(String, Vec<Period>)> {
    let mut out: Vec<(String, Vec<Period>)> = Vec::new();
    let mut p = Period::of(from);
    let last = Period::of(to);
    while p <= last {
        let key = match periodicity {
            TurnoverPeriodicity::Quarter => {
                format!("{} квартал {} року", (p.month() - 1) / 3 + 1, p.year())
            }
            TurnoverPeriodicity::Year => format!("{} рік", p.year()),
            TurnoverPeriodicity::Month => p.label_ua(),
        };
        match out.last_mut() {
            Some((k, months)) if *k == key => months.push(p),
            _ => out.push((key, vec![p])),
        }
        p = p.next();
    }
    out
}

/// A number of employees in whole units (п. 1.9 Інструкції № 286), rounded by the rule of the
/// even digit like the monthly average ([`crate::hr::queries::headcount`]).
fn whole_units(v: Decimal) -> Decimal {
    kernel::Rounding::even_digit(v, 0)
}

/// `hr.turnover` «Рух і плинність кадрів».
pub struct Turnover;

impl Report for Turnover {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.turnover", "Рух і плинність кадрів")
            .params(TurnoverParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: TurnoverParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = check_range(p.from, p.to, TurnoverParams::F.to.name())?;
        // saturate: text for the user: a missing value shows as empty text
        let periodicity = p.periodicity.unwrap_or(TurnoverPeriodicity::Month);
        let division = p.division.map(|r| r.id());
        let mut result = ReportResult::new(
            "Рух і плинність кадрів",
            format!(
                "{}–{}; середньооблікова кількість і коефіцієнти — Інструкція зі статистики кількості працівників № 286 (п. 3.2, 5.7){}",
                fmt_date(from),
                fmt_date(to),
                if division.is_some() {
                    "; середньооблікова — за організацією"
                } else {
                    ""
                }
            ),
            TurnoverRow::columns(),
        );
        // Hires and dismissals of main records (external combined jobs and civil-law contracts are
        // not counted, п. 5.6): (effective date, event, leaving group).
        let mut moves: Vec<(NaiveDate, Move)> = Vec::new();
        let calendar = Calendar::load(ctx)?;
        for emp in Employee::list(ctx, &org)? {
            if emp.employment != EmploymentType::Main {
                continue;
            }
            for r in ctx.info_history(HR_REGISTER, Some(&org), &[&emp.id.to_string()])? {
                // Takes the event of the `payroll.hr` record; a transfer is not a personnel move.
                let (date, dismissal) = match HrTermsRecord::event_of(&r) {
                    Some(TermsEvent::Hire) => (r.period, false),
                    // A dismissal record is dated the day after the last working day.
                    // saturate: calendar arithmetic of a date the program accepts
                    // (kernel::MIN_YEAR…MAX_YEAR): it cannot fail; the fallback is never taken
                    Some(TermsEvent::Dismissal) => (r.period.pred_opt().unwrap_or(r.period), true),
                    Some(TermsEvent::Transfer) | None => continue,
                };
                if let Some(d) = division {
                    let tl = Timeline::load(ctx, &org, &emp)?;
                    let terms = tl
                        .terms_on(date)
                        .map(OnDate::into_value)
                        .or_else(|| tl.last_terms(date).map(OnDate::into_value));
                    if terms.and_then(|t| t.division).or(emp.division) != Some(d) {
                        continue;
                    }
                }
                let kind = if dismissal {
                    // Reads the «Звільнення» order: an unknown basis code is «other».
                    Move::Dismissal(match r.recorder.map(|id| ctx.document(&id)) {
                        Some(Ok(d)) => {
                            let f = DismissalHeader::F;
                            leaving_group(
                                d.header.read(f.basis_code)?,
                                d.header.read(f.good_reason)?.is_some_and(|b| b),
                            )
                        }
                        Some(Err(_)) | None => LeavingGroup::Other,
                    })
                } else {
                    Move::Hire
                };
                // п. 5.5: a dismissed employee is among those who left from the first working day after
                // the last day of work.
                let counted = if dismissal {
                    leaves_list_on(&calendar, date)
                } else {
                    date
                };
                moves.push((counted, kind));
            }
        }
        let mut total = Counts::default();
        let mut avg_sum = Decimal::ZERO;
        let mut avg_n = 0usize;
        for (label, months) in periods(from, to, periodicity) {
            let first = months[0].first_day().max(from);
            let last = months[months.len() - 1].last_day().min(to);
            // п. 1.9: the numbers are whole units; п. 3.2.5: the average of a quarter (a year) is
            // the sum of the monthly averages divided by the number of months
            let mut sum = Decimal::ZERO;
            for m in &months {
                sum += Decimal::from(
                    crate::hr::queries::headcount::headcount(ctx, &org, *m)?.average_rounded,
                );
            }
            avg_sum += sum;
            avg_n += months.len();
            let avg = whole_units(sum / Decimal::from(months.len()));
            let inside: Vec<Move> = moves
                .iter()
                .filter(|m| m.0 >= first && m.0 <= last)
                .map(|m| m.1)
                .collect();
            let count = |k: Move| inside.iter().filter(|m| **m == k).tally();
            let group = |g: LeavingGroup| count(Move::Dismissal(g));
            let good = group(LeavingGroup::Good);
            let c = Counts {
                hired: count(Move::Hire),
                left: inside
                    .iter()
                    .filter(|m| matches!(m, Move::Dismissal(_)))
                    .tally(),
                voluntary: group(LeavingGroup::Voluntary) + good,
                good,
                discipline: group(LeavingGroup::Discipline),
                other: group(LeavingGroup::Other),
            };
            total += c;
            result.rows.push(ReportRow::of(
                0,
                &TurnoverRow::of(
                    Some(label),
                    &avg.normalize().to_string(),
                    |n| pct(n, avg),
                    c,
                ),
            ));
        }
        let avg = if avg_n > 0 {
            whole_units(avg_sum / Decimal::from(avg_n))
        } else {
            Decimal::ZERO
        };
        result.totals =
            TurnoverRow::of(None, &avg.normalize().to_string(), |n| pct(n, avg), total).cells();
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leaving_groups() {
        // Інструкція № 286, п. 5.4, 5.7.2
        use LeavingGroup::*;
        let leaving_group =
            |code: &str, good| super::leaving_group(DismissalBasis::parse(code), good);
        assert_eq!(leaving_group("ART38", false), Voluntary);
        assert_eq!(leaving_group("ART38", true), Good);
        // ч. 3 ст. 38 і ст. 39 — поважні причини, не в плинності
        assert_eq!(leaving_group("ART38_VIOLATION", false), Good);
        assert_eq!(leaving_group("ART39_VIOLATION", false), Good);
        assert_eq!(leaving_group("LAW2136_ART4", false), Voluntary);
        // The agreement of the parties (угода сторін) is voluntary leaving for a good reason
        // (п. 5.4), never in the turnover.
        assert_eq!(leaving_group("ART36_P1", true), Good);
        assert_eq!(leaving_group("ART36_P1", false), Good);
        assert_eq!(leaving_group("ART40_P2", false), Discipline);
        assert_eq!(leaving_group("ART40_P4", false), Discipline);
        assert_eq!(leaving_group("ART40_P1", false), Other);
        // For ст. 41 the point (пункт) is part of the basis code.
        assert_eq!(leaving_group("ART41_P1_1", false), Discipline);
        assert_eq!(leaving_group("ART41_P2", false), Discipline);
        assert_eq!(leaving_group("ART41_P5", false), Other);
        assert_eq!(leaving_group("ART41_P6", false), Other);
    }

    #[test]
    fn quarters_group_months() {
        let d = |s| kernel::parse_date(s).unwrap();
        let q = periods(
            d("2026-10-01"),
            d("2026-12-31"),
            TurnoverPeriodicity::Quarter,
        );
        assert_eq!(q.len(), 1);
        assert_eq!(q[0].0, "4 квартал 2026 року");
        assert_eq!(q[0].1.len(), 3);
        assert_eq!(
            periods(d("2026-10-01"), d("2026-12-31"), TurnoverPeriodicity::Month).len(),
            3
        );
    }
}
