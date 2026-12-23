//! Rules of wage indexation (Закон № 1282-XII, Порядок № 1078): the increments of the coefficient
//! by the cumulative CPI, the growth from several increments and the amount.
//!
//! Every rule has one implementation that builds its trace (`*_t`, `kernel::trace::Calc`); the
//! plain function calls it with recording off.

use engine::prelude::*;
use kernel::Percent;
use kernel::trace::{Calc, Cell, Source, TraceTable, Unit, Val};
use rust_decimal_macros::dec;

use super::Hundred;

/// Reason codes of the indexation (`payroll.indexation`). They sit next to the rules that give
/// them, so that the calculation and the registration ([`crate::payroll::explain::indexation`]) do
/// not drift apart.
pub mod index_reasons {
    /// The base month is the month the law on the State Budget sets (ст. 41 Закону
    /// № 4695-IX for 2026; ч. 1 ст. 4 Закону № 1282-XII, п. 1-1 Порядку № 1078).
    pub const INDEX_BASE_BUDGET_LAW: &str = "INDEX_BASE_BUDGET_LAW";
    /// A newly hired employee: the month of the last raise of the position's salary (the staffing
    /// table, the new-workplace date of the hire order; п. 10-2 Порядку № 1078).
    pub const INDEX_BASE_POSITION: &str = "INDEX_BASE_POSITION";
    /// A newly hired employee: the month of the position's salary from the position card
    /// (`salaryMonth`).
    pub const INDEX_BASE_POSITION_CARD: &str = "INDEX_BASE_POSITION_CARD";
    /// A newly hired employee on a position that nobody has held in this database, without a
    /// staffing table: the month of hire, when the position was created (the rule for recognizing a
    /// new position is a provisional decision).
    pub const INDEX_BASE_NEW_POSITION: &str = "INDEX_BASE_NEW_POSITION";
    /// The base month from the employee card (`indexationBaseMonth`).
    pub const INDEX_BASE_CARD: &str = "INDEX_BASE_CARD";
    /// The base month set by the document `payroll.indexation_base`.
    pub const INDEX_BASE_DOCUMENT: &str = "INDEX_BASE_DOCUMENT";
    /// The month of a raise of the salary (п. 5 Порядку № 1078).
    pub const INDEX_BASE_RAISE: &str = "INDEX_BASE_RAISE";
    /// The month of the budget law supersedes an earlier individual base month.
    pub const INDEX_BASE_LAW_SUPERSEDES: &str = "INDEX_BASE_LAW_SUPERSEDES";
    /// The cumulative CPI exceeded the threshold: an increment from two months later.
    pub const INDEX_THRESHOLD_EXCEEDED: &str = "INDEX_THRESHOLD_EXCEEDED";
    /// The CPI of a month is not published: the count stops there.
    pub const INDEX_CPI_MISSING: &str = "INDEX_CPI_MISSING";
    /// The indexed income is capped by the subsistence minimum (п. 4 Порядку № 1078).
    pub const INDEX_INCOME_CAPPED: &str = "INDEX_INCOME_CAPPED";
    /// An internal combined job: the subsistence minimum less the wages of the main place
    /// (п. 7 Порядку № 1078).
    pub const INDEX_COMBO_MAIN_INCOME: &str = "INDEX_COMBO_MAIN_INCOME";
    /// An incomplete month under the policy `indexationPartialMonth = ACTUAL`.
    pub const INDEX_PARTIAL_ACTUAL: &str = "INDEX_PARTIAL_ACTUAL";
    /// An incomplete month under the policy `indexationPartialMonth = PROPORTIONAL`:
    /// the subsistence minimum proportional to the worked time.
    pub const INDEX_PARTIAL_PROPORTIONAL: &str = "INDEX_PARTIAL_PROPORTIONAL";
    /// The days of a business trip paid by the terms of the contract are worked time in the
    /// share of the month (ч. 5 ст. 121 КЗпП).
    pub const INDEX_TRIP_CONTRACT_WORKED: &str = "INDEX_TRIP_CONTRACT_WORKED";
    /// Part-time work: the amount for the full time, paid in proportion (п. 4 абз. 6 Порядку
    /// № 1078).
    pub const INDEX_PART_TIME: &str = "INDEX_PART_TIME";
    /// The fixed amount of a raise smaller than the indexation (п. 5 Порядку № 1078).
    pub const INDEX_FIXED_AMOUNT: &str = "INDEX_FIXED_AMOUNT";
    /// A raise not smaller than the indexation: no fixed amount (п. 5 Порядку № 1078).
    pub const INDEX_RAISE_COVERS: &str = "INDEX_RAISE_COVERS";
    /// A Дія Сіті resident indexes the wages: a resident under ч. 3 ст. 5 Закону
    /// № 1667-IX in its transition period, or the parameter `payroll.diia_indexation = ALL`.
    pub const INDEX_DIIA_CITY_INDEXED: &str = "INDEX_DIIA_CITY_INDEXED";
    /// Indexation of a past month, recalculated from the current personnel data.
    pub const INDEX_RECALC_PAST_MONTH: &str = "INDEX_RECALC_PAST_MONTH";
    /// The policy continues the sum of indexation formed before a suspension by a law on the
    /// State Budget (`indexationAfterSuspension = CONTINUE`).
    pub const INDEX_CONTINUED_AFTER_SUSPENSION: &str = "INDEX_CONTINUED_AFTER_SUSPENSION";
}

use index_reasons as r;

/// `x` rounded to one decimal place, half away from zero (cumulative CPI, Порядок № 1078 п. 1-1).
pub fn round1(x: Decimal) -> Decimal {
    x.round_dp_with_strategy(1, rust_decimal::RoundingStrategy::MidpointAwayFromZero)
}

/// An increment of the indexation coefficient: `delta` per cent for the threshold that the
/// cumulative CPI ending in `exceeded_in` exceeded, accrued from `from` (two months later: the CPI
/// of a month is published in the next month, and the indexation is accrued for the month after the
/// publication).
#[derive(Debug, Clone, PartialEq)]
pub struct IndexationStep {
    pub exceeded_in: Period,
    pub delta: Percent,
    pub from: Period,
}

/// A month of the CPI count ([`cpi_count`]): its index and the cumulative index since the base
/// month or since the threshold was last exceeded, rounded to one decimal place.
#[derive(Debug, Clone, PartialEq)]
pub struct CpiMonth {
    pub period: Period,
    pub index: Percent,
    pub cumulative: Percent,
    /// The increment, when the cumulative index exceeded the threshold in this month.
    pub step: Option<IndexationStep>,
}

/// The CPI count from a base month ([`cpi_count`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CpiCount {
    /// The months counted, in order.
    pub months: Vec<CpiMonth>,
    pub steps: Vec<IndexationStep>,
    /// The first month whose index is not published: the count stops there.
    pub missing: Option<Period>,
}

/// The norms of the CPI count in force for a month: the threshold of the cumulative index (ч. 1
/// ст. 4 Закону № 1282-XII, `payroll.indexation_threshold`: 103 % from 01.01.2016, 101 % before)
/// and the lag. The lag is how many months after the month of the index that exceeded the threshold
/// the increment starts to apply; the last published index is the same number of months back (ч. 4
/// ст. 4 Закону № 1282-XII, п. 1-1 Порядку № 1078; `payroll.indexation_lag_months`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CpiRule {
    pub threshold: Percent,
    pub lag: i32,
}

/// The CPI count for the indexation of month `m` from base month `base` (Порядок № 1078, п. 1-1, 4;
/// Закон № 1282-XII ч. 1, 3, 4 ст. 4): the CPI is multiplied cumulatively from the month after the
/// base month up to `m − lag` (the last published one). When the rounded product exceeds the
/// threshold, an increment of `product − 100` applies from `lag` months later and the count
/// restarts. `cpi(x)` is the index of month `x` in per cent (`None` if it is not published: the
/// count stops there).
pub fn cpi_count(
    base: Period,
    m: Period,
    rule: CpiRule,
    cpi: impl Fn(Period) -> Option<Decimal>,
) -> CpiCount {
    let threshold = rule.threshold;
    let mut out = CpiCount {
        months: Vec::new(),
        steps: Vec::new(),
        missing: None,
    };
    let last = m.add_months(-rule.lag);
    let mut k = dec!(100);
    let mut x = base.next();
    while x <= last {
        let Some(index) = cpi(x) else {
            out.missing = Some(x);
            return out;
        };
        k = k * index / dec!(100);
        let cumulative = round1(k);
        let step = (cumulative > threshold.value()).then(|| IndexationStep {
            exceeded_in: x,
            delta: Percent::new(cumulative - dec!(100)),
            from: x.add_months(rule.lag),
        });
        if let Some(s) = &step {
            out.steps.push(s.clone());
            k = dec!(100);
        }
        out.months.push(CpiMonth {
            period: x,
            index: Percent::new(index),
            cumulative: Percent::new(cumulative),
            step,
        });
        x = x.next();
    }
    out
}

/// Returns the indexation increments of month `m` for base month `base` and the first missing month
/// ([`cpi_count`]).
pub fn indexation_steps(
    base: Period,
    m: Period,
    rule: CpiRule,
    cpi: impl Fn(Period) -> Option<Decimal>,
) -> (Vec<IndexationStep>, Option<Period>) {
    let count = cpi_count(base, m, rule, cpi);
    (count.steps, count.missing)
}

impl CpiCount {
    /// The increments in force in month `m` (applied from a month not later than it).
    pub fn in_force(&self, m: Period) -> Vec<&IndexationStep> {
        self.steps.iter().filter(|s| s.from <= m).collect()
    }

    /// The `cpi` table of a trace: the counted months with their index (the parameter
    /// `payroll.cpi_monthly` of the month), the cumulative index and, for a month where the
    /// threshold was exceeded, the increment with the month it applies from.
    pub fn table(&self) -> TraceTable {
        let mut t = TraceTable::new("cpi")
            .column("period", Unit::Period)
            .column("index", Unit::Percent)
            .column("cumulative", Unit::Percent)
            .column("increment", Unit::Percent)
            .column("from", Unit::Period);
        for x in &self.months {
            t.push_row([
                Cell::from(x.period),
                Cell::from(x.index.value()),
                Cell::from(x.cumulative.value()),
                x.step.as_ref().map(|s| s.delta.value()).into(),
                x.step.as_ref().map(|s| s.from).into(),
            ]);
        }
        t
    }
}

/// The CPI growth for the indexation of a month, in per cent, from the increments in force (Порядок
/// № 1078, додаток 1, п. 2: «у лютому 2004 р.: 3,6 відсотка = 1,021 х 1,015 х 100 - 100»): the
/// cumulative indices of the times the threshold was exceeded (`100 + delta`) are multiplied, the
/// product is rounded to one decimal place and 100 is subtracted. With one increment the growth is
/// that increment; with two, 104.2 × 103.3 = 107.6386 → 7.6 %, not 4.2 + 3.3 = 7.5 %. The amount of
/// a later exceeding is added to the indexation accrued before (п. 5 абз. 6); that addition is this
/// growth of the product times the same income.
pub fn indexation_growth(increments: &[Decimal]) -> Decimal {
    let mut c = Calc::off();
    let vals: Vec<Val> = increments
        .iter()
        .map(|d| c.percent("increment", *d, Source::Input))
        .collect();
    indexation_growth_t(&mut c, &vals).decimal()
}

/// [`indexation_growth`] with its trace. No increment gives zero; one gives the increment itself
/// (the product of one index is that index, so there is no node); several give
/// `round1(100 × (100 + d₁) / 100 × …) − 100`.
pub fn indexation_growth_t(c: &mut Calc, increments: &[Val]) -> Val {
    match increments {
        [] => c.constant("noGrowth", Decimal::ZERO, Unit::Percent),
        [one] => one.clone(),
        many => {
            let hundred = Hundred::new(c, "hundredIndex", Unit::Percent);
            let mut k = hundred.val().clone();
            for d in many {
                let index = c.add(hundred.val(), d);
                let p = c.mul(&k, &index);
                let q = hundred.divide(c, &p);
                k = c.as_unit(q, Unit::Percent);
            }
            let k = c.round(&k, 1);
            c.sub(&k, hundred.val())
        }
    }
}

/// Indexation of a month: `income × growth / 100` (п. 4 Порядку № 1078; for the growth see
/// [`indexation_growth`]).
pub fn indexation_amount(indexed_income: Amount, increments: Decimal) -> Amount {
    let mut c = Calc::off();
    let income = c.amount("income", indexed_income, Source::Input);
    let growth = c.percent("growth", increments, Source::Input);
    indexation_amount_t(&mut c, &income, &growth).amount()
}

/// [`indexation_amount`] with its trace: `round2(income × growth / 100)`.
pub fn indexation_amount_t(c: &mut Calc, indexed_income: &Val, growth: &Val) -> Val {
    let q = indexation_amount_exact_t(c, indexed_income, growth);
    c.money(&q)
}

/// The unrounded [`indexation_amount_t`], `indexed × growth / 100`: the amount for the full working
/// time, of which a part-time employee is paid in proportion (п. 4 абз. 6 Порядку № 1078); the
/// proportion is rounded once.
pub fn indexation_amount_exact_t(c: &mut Calc, indexed_income: &Val, growth: &Val) -> Val {
    let hundred = Hundred::new(c, "hundred", Unit::Coef);
    let p = c.mul(indexed_income, growth);
    hundred.divide(c, &p)
}

/// The value of the parameter `payroll.diia_indexation`: whether a Дія Сіті resident indexes
/// the wages of its employees.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiiaIndexation {
    /// (а), a provisional decision while the question is open: not indexed, because under Закон
    /// № 1282-XII ч. 7 ст. 2 the purchasing power of a resident's payments is kept by the
    /// requirement on the average remuneration (Закон № 1667-IX п. 2 ч. 1 ст. 5) and its periodic
    /// reviews. The exception is a resident under ч. 3 ст. 5 Закону № 1667-IX in its transition
    /// period, to which the requirement does not apply yet (`EXCEPT_STARTUP`).
    ExceptStartup,
    /// (б) as an ordinary employer (`ALL`).
    All,
    /// (в) no resident indexes, a newly created one included (`NONE`).
    None,
}

impl DiiaIndexation {
    /// Whether the wages of a resident are indexed. `transition` means that the resident acquired
    /// the status under ч. 3 ст. 5 Закону № 1667-IX and the month is in its transition period (to
    /// 31 December of the next year).
    pub fn indexed(self, transition: bool) -> bool {
        match self {
            DiiaIndexation::All => true,
            DiiaIndexation::None => false,
            DiiaIndexation::ExceptStartup => transition,
        }
    }

    /// The code of the parameter value.
    pub fn code(self) -> &'static str {
        match self {
            DiiaIndexation::ExceptStartup => "EXCEPT_STARTUP",
            DiiaIndexation::All => "ALL",
            DiiaIndexation::None => "NONE",
        }
    }
}

/// The reason [`r::INDEX_THRESHOLD_EXCEEDED`] of an increment: the month the cumulative index
/// exceeded the threshold, the index, the threshold and the month the increment applies from.
pub fn threshold_reason(s: &IndexationStep, threshold: Decimal) -> kernel::trace::Reason {
    kernel::trace::Reason::new(r::INDEX_THRESHOLD_EXCEEDED)
        .param("month", s.exceeded_in)
        .param(
            "cumulative",
            kernel::trace::Value::percent(dec!(100) + s.delta.value()),
        )
        .param("threshold", kernel::trace::Value::percent(threshold))
        .param("increment", kernel::trace::Value::percent(s.delta.value()))
        .param("from", s.from)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The norms of 2016 and later: 103 %, the increment two months after the month of the index.
    fn law() -> CpiRule {
        CpiRule {
            threshold: Percent::new(dec!(103)),
            lag: 2,
        }
    }
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn cpi_2026(p: Period) -> Option<Decimal> {
        let m = [
            ("2026-02", dec!(101.0)),
            ("2026-03", dec!(101.7)),
            ("2026-04", dec!(101.4)),
            ("2026-05", dec!(100.9)),
            ("2026-06", dec!(99.9)),
            ("2026-07", dec!(100.3)),
            ("2026-08", dec!(100.1)),
        ];
        m.iter()
            .find(|(k, _)| k.parse::<Period>().unwrap() == p)
            .map(|(_, v)| *v)
    }

    #[test]
    fn indexation_2026() {
        let p = |s: &str| s.parse::<Period>().unwrap();
        // Base January: 101.0 × 101.7 = 102.717 → 102.7; × 101.4 = 104.155 → 104.2 > 103.
        let (steps, missing) = indexation_steps(p("2026-01"), p("2026-10"), law(), cpi_2026);
        assert_eq!(missing, None);
        assert_eq!(
            steps,
            vec![IndexationStep {
                exceeded_in: p("2026-04"),
                delta: Percent::new(dec!(4.2)),
                from: p("2026-06")
            }]
        );
        // G2: 3 328 × 4.2 / 100 = 139.776 → 139.78
        assert_eq!(indexation_amount(a("3328"), dec!(4.2)), a("139.78"));
        // Base February: 101.7 × 101.4 = 103.124 → 103.1 → 3.1 %; 3 328 × 3.1 % = 103.17.
        let (steps, _) = indexation_steps(p("2026-02"), p("2026-10"), law(), cpi_2026);
        assert_eq!(steps.len(), 1);
        assert_eq!(steps[0].delta, Percent::new(dec!(3.1)));
        assert_eq!(indexation_amount(a("3328"), dec!(3.1)), a("103.17"));
        // May: the April index is published in May, so nothing is accrued yet.
        let (steps, _) = indexation_steps(p("2026-01"), p("2026-05"), law(), cpi_2026);
        assert!(steps.is_empty());
        // November needs the September index, which is not published in the test data
        let (_, missing) = indexation_steps(p("2026-01"), p("2026-11"), law(), cpi_2026);
        assert_eq!(missing, Some(p("2026-09")));
        assert_eq!(round1(dec!(104.155)), dec!(104.2));
        assert_eq!(round1(dec!(103.05)), dec!(103.1));
    }

    #[test]
    fn indexation_2026_with_the_september_cpi() {
        let p = |s: &str| s.parse::<Period>().unwrap();
        // Держстат, September 2026: 102.1 (stat.gov.ua, «Основні показники», 2026-Міс09)
        let cpi = |m: Period| {
            if m == p("2026-09") {
                Some(dec!(102.1))
            } else {
                cpi_2026(m)
            }
        };
        // Base January: 104.2 in April (from June); the count restarts in May: 100.9 × 99.9 × 100.3
        // × 100.1 × 102.1 = 103.3279… → 103.3 > 103, exceeded in September, published in October,
        // applies from November (п. 4 Порядку № 1078).
        let (steps, missing) = indexation_steps(p("2026-01"), p("2026-11"), law(), cpi);
        assert_eq!(missing, None);
        assert_eq!(
            steps,
            vec![
                IndexationStep {
                    exceeded_in: p("2026-04"),
                    delta: Percent::new(dec!(4.2)),
                    from: p("2026-06")
                },
                IndexationStep {
                    exceeded_in: p("2026-09"),
                    delta: Percent::new(dec!(3.3)),
                    from: p("2026-11")
                }
            ]
        );
        // Порядок № 1078, додаток 1: the indices of the times the threshold was exceeded are
        // multiplied: 1.042 × 1.033 × 100 − 100 = 7.6386 → 7.6 %; 3 328 × 7.6 % = 252.928 → 252.93.
        let deltas: Vec<Decimal> = steps.iter().map(|s| s.delta.value()).collect();
        assert_eq!(indexation_growth(&deltas), dec!(7.6));
        assert_eq!(indexation_amount(a("3328"), dec!(7.6)), a("252.93"));
        // October still has only the first increment: the September index is published in October
        let (steps, _) = indexation_steps(p("2026-01"), p("2026-10"), law(), cpi);
        assert_eq!(steps.len(), 1);
        // Base February: 1.031 (April) × 1.033 (September) × 100 − 100 = 6.5023 → 6.5 %; 3 328 ×
        // 6.5 % = 216.32.
        let (steps, _) = indexation_steps(p("2026-02"), p("2026-11"), law(), cpi);
        let deltas: Vec<Decimal> = steps.iter().map(|s| s.delta.value()).collect();
        assert_eq!(deltas, vec![dec!(3.1), dec!(3.3)]);
        let total = indexation_growth(&deltas);
        assert_eq!(total, dec!(6.5));
        assert_eq!(indexation_amount(a("3328"), total), a("216.32"));
        // December needs the October index, not yet published
        let (_, missing) = indexation_steps(p("2026-01"), p("2026-12"), law(), cpi);
        assert_eq!(missing, Some(p("2026-10")));
    }

    /// The traced rules give the numbers of the plain ones, and the table of the count has a row
    /// per month counted.
    #[test]
    fn the_traced_indexation_gives_its_numbers() {
        let p = |s: &str| s.parse::<Period>().unwrap();
        let cpi = |m: Period| {
            if m == p("2026-09") {
                Some(dec!(102.1))
            } else {
                cpi_2026(m)
            }
        };
        let count = cpi_count(p("2026-01"), p("2026-11"), law(), cpi);
        // February … September: 8 months, two exceedings
        assert_eq!(count.months.len(), 8);
        assert_eq!(count.months[2].cumulative, Percent::new(dec!(104.2)));
        assert_eq!(count.months[7].cumulative, Percent::new(dec!(103.3)));
        let table = count.table();
        assert_eq!(table.rows().len(), 8);
        let mut c = Calc::on();
        c.table(count.table());
        let incs: Vec<Val> = count
            .in_force(p("2026-11"))
            .iter()
            .map(|s| {
                c.percent(
                    "increment",
                    s.delta.value(),
                    Source::table("cpi", "increment"),
                )
            })
            .collect();
        let g = indexation_growth_t(&mut c, &incs);
        assert_eq!(g.decimal(), dec!(7.6));
        let income = c.amount("income", a("3328"), Source::Input);
        let amount = indexation_amount_t(&mut c, &income, &g);
        assert_eq!(amount.amount(), a("252.93"));
        let trace = c.finish("payroll.indexation", &amount).expect("on");
        assert!(trace.verify().is_ok());
        // One increment is the increment itself: no node of the product.
        let mut c = Calc::on();
        let one = c.percent("increment", dec!(4.2), Source::Input);
        let g = indexation_growth_t(&mut c, std::slice::from_ref(&one));
        assert_eq!(g.decimal(), dec!(4.2));
        assert_eq!(indexation_growth(&[]), Decimal::ZERO);
    }

    /// Variant (а): a resident does not index, except a resident under ч. 3 ст. 5 in its transition
    /// period; (б) `ALL`: every resident indexes; (в) `NONE`: no resident does.
    #[test]
    fn a_diia_city_resident_indexes_only_in_the_transition_period() {
        let a = DiiaIndexation::ExceptStartup;
        assert_eq!(a, DiiaIndexation::ExceptStartup);
        assert!(!a.indexed(false));
        assert!(a.indexed(true));
        assert!(DiiaIndexation::All.indexed(false));
        assert!(!DiiaIndexation::None.indexed(true));
        // The code of a version is one of the variants (the norm rejects any other).
        use engine::norms::keys::NormVariants;
        assert_eq!(DiiaIndexation::of_code("ALL"), Some(DiiaIndexation::All));
        assert_eq!(DiiaIndexation::of_code(""), None);
    }
}
