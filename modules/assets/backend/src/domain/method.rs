//! Depreciation methods as pure functions (П(С)БО 7 «Основні засоби», п. 26; ПКУ п. 138.3.1).
//!
//! Every method is expressed as a *planned accumulated depreciation* after `k` months of use
//! (or after a cumulative output for the production method). The amount of a month is the
//! difference between the plan and what has actually been accrued so far:
//!
//! ```text
//! monthly(k) = max(0, planned(k) − accumulated_before)
//! ```
//!
//! This makes the calculation self-correcting: rounding never drifts (cumulative amounts are
//! rounded, not monthly ones), the last month of the useful life always brings the book value
//! exactly to the residual value, and depreciation never goes below the residual value.
//!
//! Year-based methods (reducing balance, accelerated reducing, cumulative) compute an annual
//! amount per *year of use* (12-month blocks counted from the first month of depreciation) and
//! spread it evenly over the 12 months of that year.
//!
//! The two reducing-balance methods can instead work by **reporting (calendar) years**
//! ([`YearBasis::Reporting`]): П(С)БО 7 п. 26 defines their annual amount as the
//! product of the annual rate and «залишкова вартість об'єкта на початок звітного року або
//! первісна вартість на дату початку нарахування амортизації». The first, incomplete reporting
//! year takes 1/12 of `cost × rate` per month; from 1 January the base is the book value on
//! that date; the last reporting year of the useful life spreads what is left down to the
//! residual value evenly over its months.
//!
//! The arithmetic keeps every digit ([`Exact`]) and rounds a planned accumulated amount to the
//! kopeck ([`Rounding::Kopeck`], the general rule of the amounts of the program): the monthly
//! amounts are differences of rounded cumulative amounts.

use engine::typed::FieldEnum;
use kernel::{Amount, Exact, Qty, Rounding};

use super::term::Months;

/// Depreciation method (the codes of the field «Метод амортизації» of the card).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Method {
    /// Прямолінійний: (cost − residual) / useful life.
    #[value(code = "STRAIGHT_LINE", label = "Прямолінійний")]
    StraightLine,
    /// Зменшення залишкової вартості: annual rate `1 − (residual / cost)^(1/n)` applied to the
    /// book value at the start of each year.
    #[value(code = "REDUCING_BALANCE", label = "Зменшення залишкової вартості")]
    ReducingBalance,
    /// Прискореного зменшення залишкової вартості: annual rate `2 / n` applied to the book value
    /// at the start of each year; the last year brings the book value to the residual value.
    #[value(
        code = "ACCELERATED_REDUCING",
        label = "Прискореного зменшення залишкової вартості"
    )]
    AcceleratedReducing,
    /// Кумулятивний: (cost − residual) × remaining years / sum of the years' numbers.
    #[value(code = "CUMULATIVE", label = "Кумулятивний")]
    Cumulative,
    /// Виробничий: (cost − residual) × actual output / expected total output.
    #[value(code = "PRODUCTION", label = "Виробничий")]
    Production,
}

/// Method codes and Ukrainian labels (catalog enumeration).
pub const METHODS: &[(&str, &str)] = Method::OPTIONS;

/// Methods of tax accounting (ПКУ пп. 138.3.1 абз. 1: the methods of the national standards). The
/// production method is one of them only for a depreciation that starts on 23.05.2020 or later
/// (Закон № 466-IX; the switch `assets.tax_production_method`). The card and the documents check
/// that on the date ([`crate::model::norms::tax_production_allowed`]), not the list.
pub const TAX_METHODS: &[(&str, &str)] = Method::OPTIONS;

impl Method {
    /// Methods that work with annual amounts and therefore need a useful life in whole years.
    pub fn is_yearly(self) -> bool {
        match self {
            Method::ReducingBalance | Method::AcceleratedReducing | Method::Cumulative => true,
            Method::StraightLine | Method::Production => false,
        }
    }
}

/// Which years the annual amount of the reducing-balance methods is computed for
/// (accounting policy `assets.yearBasis`).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum YearBasis {
    /// Reporting (calendar) years: the base is the book value on 1 January (П(С)БО 7 п. 26).
    #[value(code = "REPORTING", label = "Звітні (календарні) роки")]
    Reporting,
    /// Years of use: 12-month blocks from the first month of depreciation.
    #[value(code = "USAGE", label = "Роки корисного використання")]
    Usage,
}

/// The depreciation method of low-value non-current tangible assets (МНМА; accounting policy
/// `assets.mnmaMethod`, НП(С)БО 7 п. 27): the whole cost in the first month of use, or a half at
/// commissioning and the other half at disposal. The tax depreciation register of the groups 10,
/// 11 follows it too. The codes are those the policy has always stored.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq)]
pub enum MnmaMethod {
    /// 100 % in the first month of use.
    #[value(code = "100", label = "100 % у першому місяці використання")]
    Full,
    /// 50 % at commissioning, 50 % at disposal.
    #[value(code = "50_50", label = "50 % при введенні, 50 % при вибутті")]
    Half,
}

/// Parameters of a depreciation calculation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Initial (depreciable base) cost.
    pub cost: Amount,
    /// Residual (salvage) value.
    pub residual: Amount,
    /// Useful life.
    pub life: Months,
    pub method: Method,
    /// Expected total output for the production method.
    pub expected_output: Qty,
    /// With reducing-balance methods by reporting years ([`YearBasis::Reporting`]), the calendar
    /// month of the first month of depreciation; `None` for years of use.
    pub reporting_from: Option<kernel::Month>,
}

/// A whole number as an exact value.
fn int(n: u32) -> Exact {
    Months::new(n).exact()
}

/// `a / b`; zero for a zero divisor (the callers divide by a positive count).
fn div(a: Exact, b: Exact) -> Exact {
    // saturate: the callers divide by a positive count (the doc comment above)
    a.checked_div(b).unwrap_or(Exact::ZERO)
}

/// A planned amount rounded to the kopeck.
fn kopecks(x: Exact) -> Amount {
    x.round(Rounding::Kopeck)
}

impl Plan {
    /// The plan by `basis` for an asset whose first month of depreciation is `first`.
    pub fn with_year_basis(mut self, basis: YearBasis, first: kernel::Period) -> Plan {
        self.reporting_from = match basis {
            YearBasis::Reporting => Some(kernel::Month::of(first.first_day())),
            YearBasis::Usage => None,
        };
        self
    }

    /// The useful life in months.
    fn n(&self) -> u32 {
        self.life.get()
    }

    /// Depreciable amount: cost − residual (never negative).
    pub fn depreciable(&self) -> Amount {
        (self.cost - self.residual).max_of(Amount::ZERO)
    }

    /// Planned accumulated depreciation after `months` months of use (time-based methods).
    /// For the production method it returns zero: its plan depends on output, not on time.
    pub fn planned_after_months(&self, months: u32) -> Amount {
        let total = self.depreciable();
        if total.is_zero() || months == 0 || self.method == Method::Production {
            return Amount::ZERO;
        }
        let n = self.n();
        if n == 0 || months >= n {
            return total;
        }
        let d = total.exact();
        let planned = match (self.method, self.reporting_from) {
            (Method::StraightLine, _) => kopecks(div(d * int(months), int(n))),
            (Method::Production, _) => Amount::ZERO,
            (Method::ReducingBalance | Method::AcceleratedReducing, Some(first)) => {
                kopecks(self.reporting_planned(months, first))
            }
            (Method::ReducingBalance | Method::AcceleratedReducing | Method::Cumulative, _) => {
                let year = (months - 1) / 12; // 0-based year of use
                let month_in_year = months - 12 * year; // 1..=12
                let (before, annual) = self.year_split(year);
                kopecks(before + div(annual * int(month_in_year), int(12)))
            }
        };
        planned.min_of(total).max_of(Amount::ZERO)
    }

    /// Planned accumulated depreciation for a cumulative output (production method).
    pub fn planned_after_output(&self, output: Qty) -> Amount {
        let total = self.depreciable();
        if total.is_zero() || !output.is_positive() || !self.expected_output.is_positive() {
            return Amount::ZERO;
        }
        if output >= self.expected_output {
            return total;
        }
        kopecks(div(
            total.exact() * Exact::from(output),
            Exact::from(self.expected_output),
        ))
        .min_of(total)
    }

    /// Planned accumulated depreciation for the method: by months of use or by cumulative output.
    pub fn planned(&self, months: u32, cumulative_output: Qty) -> Amount {
        match self.method {
            Method::Production => self.planned_after_output(cumulative_output),
            Method::StraightLine
            | Method::ReducingBalance
            | Method::AcceleratedReducing
            | Method::Cumulative => self.planned_after_months(months),
        }
    }

    /// Depreciation of the current month given what has already been accrued.
    pub fn monthly(&self, months: u32, cumulative_output: Qty, accumulated: Amount) -> Amount {
        (self.planned(months, cumulative_output) - accumulated).max_of(Amount::ZERO)
    }

    /// Planned monthly amounts over the whole useful life (time-based methods).
    pub fn schedule(&self) -> Vec<Amount> {
        let mut out = Vec::new();
        let mut prev = Amount::ZERO;
        for k in 1..=self.n() {
            let c = self.planned_after_months(k);
            out.push(c - prev);
            prev = c;
        }
        out
    }

    /// The annual rate of a reducing-balance method (П(С)БО 7 п. 26 пп. 2, 3): «різниця між
    /// одиницею та результатом кореня ступеня кількості років корисного використання об'єкта з
    /// результату від ділення ліквідаційної вартості об'єкта на його первісну вартість» for the
    /// reducing balance, `2 / years` for the accelerated one; `None` for the other methods and a
    /// zero cost. It is the rate of the initial estimates: the base it applies to changes every
    /// reporting year, the rate does not.
    pub fn reducing_rate(&self) -> Option<Exact> {
        let years = self.n().div_ceil(12).max(1);
        let cost = self.cost.exact();
        match self.method {
            Method::ReducingBalance => {
                if cost <= Exact::ZERO {
                    return None;
                }
                Some(int(1) - nth_root(div(self.residual.exact(), cost), years))
            }
            Method::AcceleratedReducing => Some(div(int(2), int(years))),
            Method::StraightLine | Method::Cumulative | Method::Production => None,
        }
    }

    /// The unrounded planned accumulated depreciation after `k` months (`1 ≤ k < life`) of a
    /// reducing-balance method by reporting years whose first month of depreciation is `first`.
    fn reporting_planned(&self, k: u32, first: kernel::Month) -> Exact {
        let n = self.n();
        let first = first.get();
        let cost = self.cost.exact();
        let residual = self.residual.exact();
        let twelve = int(12);
        let Some(rate) = self.reducing_rate() else {
            return Exact::ZERO;
        };
        let mut book = cost;
        let mut before = Exact::ZERO;
        let mut start = 0u32; // months of depreciation before this reporting year
        let mut len = 13 - first; // months of the first reporting year
        loop {
            let end = start + len;
            let m = int(k.saturating_sub(start));
            let left = (book - residual).max_of(Exact::ZERO);
            if end >= n {
                // The last reporting year: the rest down to the residual value, evenly.
                let months_in = int((n - start).max(1));
                return before + div(left * m, months_in);
            }
            let annual = book * rate;
            let year_amount = div(annual * int(len), twelve).min_of(left);
            if k <= end {
                return before + div(annual * m, twelve).min_of(year_amount);
            }
            before += year_amount;
            book -= year_amount;
            start = end;
            len = 12;
        }
    }

    /// Annual amount of depreciation of a year of use (0-based) and the accumulated amount
    /// before that year, unrounded.
    fn year_split(&self, year: u32) -> (Exact, Exact) {
        let years = self.n().div_ceil(12).max(1);
        let cost = self.cost.exact();
        let residual = self.residual.exact();
        let depreciable = self.depreciable().exact();
        match self.method {
            Method::Cumulative => {
                // Sum of the years' numbers: n (n + 1) / 2.
                let n = int(years);
                let sum = div(n * (n + int(1)), int(2));
                let y = int(year);
                // Σ_{i<year} (n − i) = year·n − year·(year − 1)/2
                let before_weight = y * n - div(y * (y - int(1)), int(2));
                let before = div(depreciable * before_weight, sum);
                let annual = div(depreciable * (n - y), sum);
                (before, annual)
            }
            Method::ReducingBalance => {
                if cost <= Exact::ZERO {
                    return (Exact::ZERO, Exact::ZERO);
                }
                // Remaining share per year q = (residual / cost)^(1/n); rate = 1 − q.
                let q = nth_root(div(residual, cost), years);
                let book_at_start = cost * pow(q, year);
                let annual = book_at_start * (int(1) - q);
                (cost - book_at_start, annual)
            }
            Method::AcceleratedReducing => {
                let rate = div(int(2), int(years));
                let mut book = cost;
                let mut annual = Exact::ZERO;
                for i in 0..=year {
                    let left = (book - residual).max_of(Exact::ZERO);
                    annual = if i + 1 >= years {
                        left
                    } else {
                        (book * rate).min_of(left)
                    };
                    if i < year {
                        book -= annual;
                    }
                }
                (cost - book, annual)
            }
            Method::StraightLine | Method::Production => (Exact::ZERO, Exact::ZERO),
        }
    }
}

/// `base^exp` by repeated multiplication (bases in `0..=1`, so no overflow).
fn pow(base: Exact, exp: u32) -> Exact {
    let mut r = int(1);
    for _ in 0..exp {
        // saturate: the base is a rate below one, so the power does not overflow
        r = r.checked_mul(base).unwrap_or(Exact::ZERO);
    }
    r
}

/// `x^(1/n)` for `x ∈ [0, 1]` by bisection (exact to the decimal precision).
pub fn nth_root(x: Exact, n: u32) -> Exact {
    if x <= Exact::ZERO {
        return Exact::ZERO;
    }
    if x >= int(1) {
        return int(1);
    }
    if n <= 1 {
        return x;
    }
    let two = int(2);
    let (mut lo, mut hi) = (Exact::ZERO, int(1));
    for _ in 0..110 {
        let mid = div(lo + hi, two);
        if mid == lo || mid == hi {
            break;
        }
        if pow(mid, n) > x {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    lo
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;
    use rust_decimal_macros::dec;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn plan(cost: &str, residual: &str, life: u32, method: Method) -> Plan {
        Plan {
            cost: a(cost),
            residual: a(residual),
            life: Months::new(life),
            method,
            expected_output: Qty::ZERO,
            reporting_from: None,
        }
    }

    fn sched(p: &Plan) -> Vec<String> {
        p.schedule().iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn method_codes_round_trip() {
        for (code, label) in METHODS {
            let m = Method::parse(code).unwrap();
            assert_eq!(m.code(), *code);
            assert_eq!(m.label(), *label);
        }
        assert_eq!(Method::parse("linear"), None);
        assert_eq!(TAX_METHODS, METHODS);
        assert!(Method::Cumulative.is_yearly());
        assert!(!Method::StraightLine.is_yearly());
    }

    #[test]
    fn straight_line_by_hand() {
        // 36 000 / 36 = 1 000.00 every month.
        let p = plan("36000", "0", 36, Method::StraightLine);
        assert!(p.schedule().iter().all(|m| *m == a("1000.00")));
        // (10 000 − 1 000) / 24 = 375.00
        let p = plan("10000", "1000", 24, Method::StraightLine);
        assert_eq!(p.planned_after_months(1), a("375.00"));
        assert_eq!(p.planned_after_months(24), a("9000.00"));
        assert_eq!(
            p.planned_after_months(30),
            a("9000.00"),
            "stops at residual"
        );
        // 25 000 / 36 = 694.444…: cumulative rounding 694.44, 1 388.89, 2 083.33
        let p = plan("25000", "0", 36, Method::StraightLine);
        assert_eq!(&sched(&p)[..3], &["694.44", "694.45", "694.44"]);
        let total: Amount = p.schedule().iter().copied().sum();
        assert_eq!(total, a("25000.00"));
        // 1 000 / 3: 333.33, 333.34, 333.33
        let p = plan("1000", "0", 3, Method::StraightLine);
        assert_eq!(sched(&p), vec!["333.33", "333.34", "333.33"]);
    }

    #[test]
    fn reducing_balance_by_reporting_years() {
        // Cost 100 000, residual 10 000, 5 years, commissioned in June 2026, so depreciation starts
        // in July. Rate 1 − 0.1^(1/5) = 0.36904265…; annual 36 904.27.
        let usage = plan("100000", "10000", 60, Method::ReducingBalance);
        let reporting = usage.with_year_basis(YearBasis::Reporting, "2026-07".parse().unwrap());
        assert_eq!(
            reporting.reporting_from,
            Some(kernel::Month::new(7).unwrap())
        );
        let s = reporting.schedule();
        // July 2026: 36 904.27 / 12 = 3 075.36 (cumulative rounding: 3 075.35 in some months)
        assert_eq!(s[0], a("3075.36"));
        let first_year: Amount = s[..6].iter().copied().sum();
        assert_eq!(first_year, a("18452.13"));
        // January 2027: book value on 01.01 81 547.87 × 0.36904265 / 12 = 2 507.89
        assert_eq!(s[6], a("2507.89"));
        // By years of use January 2027 is still the first year: 3 075.36.
        assert_eq!(usage.schedule()[6], a("3075.36"));
        // The useful life ends exactly at the residual value.
        let total: Amount = s.iter().copied().sum();
        assert_eq!(total, a("90000.00"));
        assert_eq!(s.len(), 60);
        // Depreciation started in January: reporting years are years of use.
        let jan = usage.with_year_basis(YearBasis::Reporting, "2026-01".parse().unwrap());
        assert_eq!(sched(&jan), sched(&usage));
        // Accelerated reducing: rate 2 / 5 = 40 %; first year 6 months × 100 000 × 0.4 / 12.
        let acc = plan("100000", "10000", 60, Method::AcceleratedReducing)
            .with_year_basis(YearBasis::Reporting, "2026-07".parse().unwrap());
        let s = acc.schedule();
        assert_eq!(s[..6].iter().copied().sum::<Amount>(), a("20000.00"));
        // January 2027: (100 000 − 20 000) × 0.4 / 12 = 2 666.67
        assert_eq!(s[6], a("2666.67"));
        assert_eq!(s.iter().copied().sum::<Amount>(), a("90000.00"));
        assert_eq!(YearBasis::parse("USAGE"), Some(YearBasis::Usage));
        assert_eq!(YearBasis::Reporting.code(), "REPORTING");
    }

    #[test]
    fn reducing_balance_by_hand() {
        // Cost 32 000, residual 2 000, 4 years: (2 000 / 32 000)^(1/4) = 0.5 → rate 50%. Year 1:
        // 32 000 × 0.5 = 16 000; year 2: 16 000 × 0.5 = 8 000; year 3: 4 000; year 4: 2 000 → book
        // value 2 000 = residual.
        let p = plan("32000", "2000", 48, Method::ReducingBalance);
        let s = p.schedule();
        let year = |y: usize| -> Amount { s[y * 12..(y + 1) * 12].iter().copied().sum() };
        assert_eq!(year(0), a("16000.00"));
        assert_eq!(year(1), a("8000.00"));
        assert_eq!(year(2), a("4000.00"));
        assert_eq!(year(3), a("2000.00"));
        // 16 000 / 12 = 1 333.333…: 1 333.33, 1 333.34, 1 333.33
        assert_eq!(&sched(&p)[..3], &["1333.33", "1333.34", "1333.33"]);
        // Year 2, month 1: 16 000 + 8 000 / 12 = 16 666.67 → 666.67.
        assert_eq!(s[12], a("666.67"));
        assert_eq!(p.planned_after_months(48), a("30000.00"));
        // Cost 9 000, residual 1 000, 2 years: (1/9)^(1/2) = 1/3 → rate 2/3: year 1: 6 000, year 2:
        // 3 000 × 2/3 = 2 000.
        let p = plan("9000", "1000", 24, Method::ReducingBalance);
        assert_eq!(p.planned_after_months(12), a("6000.00"));
        assert_eq!(p.planned_after_months(24), a("8000.00"));
        assert_eq!(p.schedule()[0], a("500.00"));
        assert_eq!(p.schedule()[12], a("166.67"));
    }

    #[test]
    fn accelerated_reducing_by_hand() {
        // Cost 50 000, residual 0, 5 years → rate 2/5 = 40%: Y1 20 000; Y2 30 000 × 0.4 = 12 000;
        // Y3 18 000 × 0.4 = 7 200; Y4 10 800 × 0.4 = 4 320; Y5 (last year) brings the book value
        // 6 480 to zero.
        let p = plan("50000", "0", 60, Method::AcceleratedReducing);
        let s = p.schedule();
        let year = |y: usize| -> Amount { s[y * 12..(y + 1) * 12].iter().copied().sum() };
        assert_eq!(year(0), a("20000.00"));
        assert_eq!(year(1), a("12000.00"));
        assert_eq!(year(2), a("7200.00"));
        assert_eq!(year(3), a("4320.00"));
        assert_eq!(year(4), a("6480.00"));
        // 20 000 / 12 = 1 666.666…
        assert_eq!(&sched(&p)[..3], &["1666.67", "1666.66", "1666.67"]);
        // 6 480 / 12 = 540.00
        assert_eq!(s[48], a("540.00"));
        assert_eq!(s[59], a("540.00"));
        // With residual: cost 40 000, residual 4 000, 2 years → rate 100%, capped by
        // book − residual: Y1 36 000, Y2 0.
        let p = plan("40000", "4000", 24, Method::AcceleratedReducing);
        assert_eq!(p.planned_after_months(12), a("36000.00"));
        assert_eq!(p.planned_after_months(13), a("36000.00"));
        assert_eq!(p.planned_after_months(24), a("36000.00"));
    }

    #[test]
    fn cumulative_by_hand() {
        // 45 000, 5 years, sum of years 15: 15 000, 12 000, 9 000, 6 000, 3 000 per year
        // → 1 250, 1 000, 750, 500, 250 per month.
        let p = plan("45000", "0", 60, Method::Cumulative);
        let s = p.schedule();
        for (y, m) in ["1250.00", "1000.00", "750.00", "500.00", "250.00"]
            .iter()
            .enumerate()
        {
            assert!(
                s[y * 12..(y + 1) * 12].iter().all(|x| *x == a(m)),
                "year {y}"
            );
        }
        // 33 000 − 3 000 = 30 000 over 3 years, sum 6: 15 000, 10 000, 5 000.
        // Year 2: 10 000 / 12 = 833.333…: C13 = 15 833.33, C14 = 16 666.67.
        let p = plan("33000", "3000", 36, Method::Cumulative);
        assert_eq!(p.planned_after_months(12), a("15000.00"));
        assert_eq!(p.planned_after_months(13), a("15833.33"));
        assert_eq!(p.planned_after_months(14), a("16666.67"));
        assert_eq!(p.planned_after_months(24), a("25000.00"));
        assert_eq!(p.planned_after_months(36), a("30000.00"));
        assert_eq!(p.schedule()[12], a("833.33"));
        assert_eq!(p.schedule()[13], a("833.34"));
    }

    #[test]
    fn production_by_hand() {
        // (100 000 − 10 000) / 90 000 units = 1.00 per unit.
        let p = Plan {
            cost: a("100000"),
            residual: a("10000"),
            life: Months::ZERO,
            method: Method::Production,
            expected_output: "90000".parse().unwrap(),
            reporting_from: None,
        };
        let q = |s: &str| -> Qty { s.parse().unwrap() };
        assert_eq!(p.planned(0, q("1500")), a("1500.00"));
        assert_eq!(p.planned(0, q("3750.5")), a("3750.50"));
        assert_eq!(p.monthly(5, q("3750.5"), a("1500.00")), a("2250.50"));
        assert_eq!(p.planned(0, q("95000")), a("90000.00"), "capped");
        assert_eq!(p.planned_after_months(12), Amount::ZERO);
        // 1/3 rate: (40 000 − 0) / 30 000 units → 1.3333…; 100 units → 133.33
        let p = Plan {
            cost: a("40000"),
            residual: Amount::ZERO,
            life: Months::ZERO,
            method: Method::Production,
            expected_output: q("30000"),
            reporting_from: None,
        };
        assert_eq!(p.planned(0, q("100")), a("133.33"));
        assert_eq!(p.planned(0, q("200")), a("266.67"));
    }

    #[test]
    fn monthly_is_self_correcting() {
        let p = plan("12000", "0", 12, Method::StraightLine);
        assert_eq!(p.monthly(3, Qty::ZERO, a("2000")), a("1000.00"));
        // Nothing accrued for two months, so they are caught up.
        assert_eq!(p.monthly(3, Qty::ZERO, a("0")), a("3000.00"));
        // The accruals are already ahead of the plan, so nothing is accrued this month.
        assert_eq!(p.monthly(3, Qty::ZERO, a("5000")), Amount::ZERO);
        // After the useful life the rest is accrued once, then nothing.
        assert_eq!(p.monthly(13, Qty::ZERO, a("11000")), a("1000.00"));
        assert_eq!(p.monthly(14, Qty::ZERO, a("12000")), Amount::ZERO);
        // Month 0 = not started.
        assert_eq!(p.monthly(0, Qty::ZERO, Amount::ZERO), Amount::ZERO);
    }

    #[test]
    fn degenerate_plans() {
        assert_eq!(
            plan("100", "200", 12, Method::StraightLine).depreciable(),
            Amount::ZERO
        );
        assert!(
            plan("100", "100", 12, Method::Cumulative)
                .schedule()
                .into_iter()
                .all(Amount::is_zero)
        );
        assert_eq!(
            plan("0", "0", 12, Method::ReducingBalance).planned_after_months(3),
            Amount::ZERO
        );
        assert_eq!(
            plan("1200", "0", 0, Method::StraightLine).planned_after_months(1),
            a("1200.00")
        );
    }

    #[test]
    fn nth_root_values() {
        let x = |d: kernel::Decimal| Exact::new(d);
        assert_eq!(
            nth_root(x(dec!(0.0625)), 4)
                .decimal()
                .round_dp_with_strategy(20, kernel::ROUNDING),
            dec!(0.5)
        );
        assert_eq!(
            (nth_root(x(dec!(1) / dec!(9)), 2) * x(dec!(3)))
                .decimal()
                .round_dp_with_strategy(20, kernel::ROUNDING),
            dec!(1)
        );
        assert_eq!(nth_root(x(dec!(0.25)), 1), x(dec!(0.25)));
        assert_eq!(nth_root(Exact::ZERO, 3), Exact::ZERO);
        assert_eq!(nth_root(x(dec!(1)), 5), x(dec!(1)));
    }

    fn method_strategy() -> impl Strategy<Value = Method> {
        prop_oneof![
            Just(Method::StraightLine),
            Just(Method::ReducingBalance),
            Just(Method::AcceleratedReducing),
            Just(Method::Cumulative),
        ]
    }

    proptest! {
        /// Over the useful life every time-based method accrues exactly cost − residual, never a
        /// negative month, and the book value never goes below the residual value.
        #[test]
        fn schedule_sums_to_depreciable(
            cost_cents in 2_000_000i64..500_000_000,
            residual_pct in 1i64..40,
            years in 1u32..12,
            method in method_strategy(),
        ) {
            let cost = Amount::from_scaled(cost_cents);
            let residual = Amount::from_scaled(cost_cents * residual_pct / 100);
            let p = Plan { cost, residual, life: Months::new(years * 12), method, expected_output: Qty::ZERO, reporting_from: None };
            let s = p.schedule();
            prop_assert_eq!(s.len() as u32, years * 12);
            let mut acc = Amount::ZERO;
            for m in &s {
                prop_assert!(!m.is_negative());
                acc += *m;
                prop_assert!(cost - acc >= residual);
            }
            prop_assert_eq!(acc, cost - residual);
        }

        /// Straight-line monthly amounts differ by at most one kopeck.
        #[test]
        fn straight_line_is_even(cost_cents in 1i64..1_000_000_000, life in 1u32..240) {
            let p = Plan { cost: Amount::from_scaled(cost_cents), residual: Amount::ZERO,
                           life: Months::new(life), method: Method::StraightLine, expected_output: Qty::ZERO, reporting_from: None };
            let s = p.schedule();
            let min = s.iter().min().copied().unwrap();
            let max = s.iter().max().copied().unwrap();
            prop_assert!(max - min <= Amount::from_scaled(1));
        }

        /// Reducing methods never increase the monthly amount from one year to the next.
        #[test]
        fn reducing_methods_decrease_by_year(
            cost_cents in 2_000_000i64..500_000_000,
            residual_pct in 1i64..30,
            years in 2u32..10,
            method in prop_oneof![Just(Method::ReducingBalance), Just(Method::Cumulative)],
        ) {
            let cost = Amount::from_scaled(cost_cents);
            let p = Plan { cost, residual: Amount::from_scaled(cost_cents * residual_pct / 100),
                           life: Months::new(years * 12), method, expected_output: Qty::ZERO, reporting_from: None };
            let s = p.schedule();
            let annual: Vec<Amount> = s.chunks(12).map(|c| c.iter().copied().sum()).collect();
            for w in annual.windows(2) {
                prop_assert!(w[1] <= w[0] + Amount::from_scaled(1));
            }
        }

        /// The monthly amount with any accumulated history keeps the book value within
        /// [residual, cost] and reaches the residual value at the end of the useful life.
        #[test]
        fn monthly_never_crosses_residual(
            cost_cents in 2_000_000i64..100_000_000,
            residual_pct in 0i64..30,
            life in 1u32..60,
            start_acc_pct in 0i64..120,
            from_month in 1u32..80,
        ) {
            let cost = Amount::from_scaled(cost_cents);
            let residual = Amount::from_scaled(cost_cents * residual_pct / 100);
            let p = Plan { cost, residual, life: Months::new(life), method: Method::StraightLine, expected_output: Qty::ZERO, reporting_from: None };
            let mut acc = Amount::from_scaled(cost_cents * start_acc_pct / 100).min_of(cost);
            let start = acc;
            for k in from_month..from_month + 80 {
                let m = p.monthly(k, Qty::ZERO, acc);
                prop_assert!(!m.is_negative());
                acc += m;
                prop_assert!(acc <= (cost - residual).max_of(start));
            }
            prop_assert_eq!(acc, (cost - residual).max_of(start));
        }

        /// Production method: monotone in output and capped by the depreciable amount.
        #[test]
        fn production_is_monotone(
            cost_cents in 1i64..100_000_000,
            expected in 1i64..10_000_000,
            o1 in 0i64..20_000_000,
            o2 in 0i64..20_000_000,
        ) {
            let p = Plan { cost: Amount::from_scaled(cost_cents), residual: Amount::ZERO, life: Months::ZERO,
                           method: Method::Production, expected_output: Qty::from_scaled(expected), reporting_from: None };
            let (lo, hi) = if o1 <= o2 { (o1, o2) } else { (o2, o1) };
            let a1 = p.planned(0, Qty::from_scaled(lo));
            let a2 = p.planned(0, Qty::from_scaled(hi));
            prop_assert!(a1 <= a2);
            prop_assert!(a2 <= p.depreciable());
        }
    }
}
