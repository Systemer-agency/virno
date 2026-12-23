//! Algorithm R (moved from `mod-statements`) is the only rule for a presented value. It rounds the
//! values of a form to its presentation step (100 грн = 0,1 тис. грн for 1-м, 2-м, 1-мс, 2-мс;
//! 1 000 грн = 1 тис. грн for forms 1–5) from the top down, so that every total equals the sum of
//! its printed lines and the assets equal the equity and liabilities. The priority of the lines:
//! «Ключові підсумкові та аналітично важливі рядки фінзвітності … завжди округлюються арифметично
//! від своїх фактичних значень. Якщо через округлення не сходиться арифметика форми, різниця
//! переноситься на один із рядків-складових, бажано на рядок «інших» доходів або витрат відповідної
//! формули».
//!
//! 1. `R(x)` is `x / step` rounded half away from zero (`61,5 → 62`, `−61,5 → −62`).
//! 2. Key lines ([`RoundSpec::protected`]: 2000, 2090, 2190, 2290, 2350 of form 2; 1165, 1195,
//!    1300, 1495, 1900 of the balance sheet; 3405 of form 3 …), roots and preset lines (values
//!    fixed elsewhere: the balance sheet in form 4, a comparative of a filed statement) are
//!    assigned first: a key line and a root get `R(exact)`.
//! 3. A total `T = Σ kᵢ·Cᵢ` with an assigned value is apportioned to its components. The components
//!    not assigned yet get `rᵢ = R(kᵢ·exactᵢ)`; the difference `d = T − Σ` is spread one unit per
//!    line ([`apportion`]): first to the «інші» lines of the formula ([`RoundSpec::others`]: 2190 →
//!    2120, 2180; 1195 → 1190 …), then to the other components, then to the components the form
//!    names last ([`RoundSpec::last`]: 1400 in 1495). Within a tier the unit goes to the line whose
//!    new value is closest to its exact one (the largest `(xᵢ − rᵢ)·sign(d)`; ties go to the first
//!    in form order). A zero line takes nothing and a line never changes its sign, so
//!    `|presented − R(exact)| ≤ 1` for every line.
//! 4. This repeats recursively for every component that has a formula.
//! 5. Totals outside the roots are the sums of their rounded components; other lines are
//!    `R(exact)`.
//! 6. The «у тому числі» lines of one parent are its breakdown (1165 ≥ 1166 + 1167, 3115 ≥ 3116 +
//!    3117 + 3118, 2120 ≥ 2121 + 2122 — контрольні співвідношення, наказ Мінфіну від 11.04.2013
//!    № 476). A breakdown that covers the parent exactly (Σ exact = exact parent) is apportioned
//!    like a total with the presented parent as the target, so that the printed lines add up
//!    (1 120 389,94 = 21 600,00 + 1 098 789,94 → 1 120 = 21 + 1 099, not 22 + 1 099). A breakdown
//!    within its parent (Σ exact ≤ exact parent) is rounded line by line, and when the rounded
//!    lines exceed the presented parent the excess is taken from the lines with the smallest
//!    remainders. A breakdown that exceeds its parent in exact values (the cash 1166 + 1167 above
//!    1165 when 333 has a credit balance) is rounded line by line, each line on its own.
//! 7. A difference that cannot be apportioned (every candidate is protected, adjusted or zero) is a
//!    residual: the caller reports `rounding_residual`, and the accountant may adjust ±1 manually.
//!
//! Pure functions over kopecks; no floating point.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::ops::{Add, Neg, Sub};

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::{Amount, Exact};

pub use presented::Thousands;

/// [`Thousands`] has its own module so that only algorithm R ([`Rounded::presented`]) and a value
/// as filed ([`Thousands::as_filed`]) can create it.
mod presented {
    use super::*;

    /// A presented value of a form: thousands of hryvnias in the step of the form (0,1 тис. грн for
    /// 1-м, 2-м, 1-мс, 2-мс, 1 тис. грн for forms 1–5). It is not an amount: a value in thousands
    /// cannot be added to hryvnias. Only algorithm R makes a computed value
    /// ([`Rounded::presented`]), so a line rounded on its own, outside the apportionment, does not
    /// compile where the statements expect a presented value. JSON: the decimal as a string
    /// (`"120.5"`).
    ///
    /// ```compile_fail,E0423
    /// let _ = kernel::Thousands(rust_decimal::Decimal::ONE);
    /// ```
    ///
    /// ```compile_fail,E0599
    /// let _ = kernel::Thousands::new(rust_decimal::Decimal::ONE);
    /// ```
    ///
    /// Units rounded on their own do not become a presented value either: only algorithm R turns
    /// units into thousands.
    ///
    /// ```compile_fail,E0624
    /// let _ = kernel::Thousands::of_units(kernel::thousands::r(kernel::Amount::ZERO, 1000), 1000);
    /// ```
    #[must_use]
    #[derive(
        Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
    )]
    #[serde(transparent)]
    #[repr(transparent)]
    pub struct Thousands(Decimal);

    impl Thousands {
        pub const ZERO: Thousands = Thousands(Decimal::ZERO);

        /// Converts units of a step to thousands. Only for the presented values of a [`Rounded`]
        /// column (algorithm R, a filed statement, a manual ±1 with a reason): outside the kernel a
        /// number of units cannot become a presented value.
        pub(crate) fn of_units(units: i64, step: u32) -> Self {
            Thousands(units_decimal(units, step))
        }

        /// A value as the accountant filed or entered it (a comparative of a filed statement, an
        /// imported form): not computed here, so not rounded here.
        pub fn as_filed(value: Decimal) -> Self {
            Thousands(value)
        }

        /// The value in hryvnias (× 1000, exact).
        pub fn hryvnias(self) -> Exact {
            Exact::new(self.0 * Decimal::from(1000))
        }

        /// The value as a decimal (the XML, the views).
        #[must_use]
        pub fn decimal(self) -> Decimal {
            self.0
        }

        pub fn abs(self) -> Self {
            Thousands(self.0.abs())
        }

        #[must_use]
        pub fn is_zero(self) -> bool {
            self.0.is_zero()
        }

        /// Negative (not zero).
        #[must_use]
        pub fn is_negative(self) -> bool {
            self.0.is_sign_negative() && !self.0.is_zero()
        }

        /// The two values differ by not more than one thousand (the tolerance of the presented
        /// controls).
        #[must_use]
        pub fn within_one(self, other: Thousands) -> bool {
            (self.0 - other.0).abs() <= Decimal::ONE
        }
    }

    impl Add for Thousands {
        type Output = Thousands;
        fn add(self, o: Thousands) -> Thousands {
            Thousands(self.0 + o.0)
        }
    }

    impl Sub for Thousands {
        type Output = Thousands;
        fn sub(self, o: Thousands) -> Thousands {
            Thousands(self.0 - o.0)
        }
    }

    impl Neg for Thousands {
        type Output = Thousands;
        fn neg(self) -> Thousands {
            Thousands(-self.0)
        }
    }
}

/// How `units` units of a step print in thousands: one decimal for step 100 (`1200.5`), whole
/// thousands for step 1 000. This is a number for text (a message, a printed cell), not a presented
/// value: only algorithm R makes [`Thousands`] ([`Rounded::presented`]).
#[must_use]
pub fn units_decimal(units: i64, step: u32) -> Decimal {
    match step {
        100 => Decimal::new(units, 1),
        _ => Decimal::from(units) * Decimal::from(step / 1000),
    }
}

impl fmt::Display for Thousands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.decimal(), f)
    }
}

impl fmt::Debug for Thousands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Thousands({})", self.decimal())
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Thousands {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Thousands".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::Thousands".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({
            "type": "string",
            "pattern": "^-?\\d+(\\.\\d+)?$",
        })
    }
}

/// How to round a value exactly halfway between two units of the step.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Half {
    /// Away from zero (`61,5 → 62`, `−61,5 → −62`): the financial statements and the
    /// forms of money of the ДПС.
    #[default]
    AwayFromZero,
    /// To the even unit (`12,35 → 12,4`, `12,25 → 12,2`): the labour forms of Держстат (Інструкція
    /// зі статистики кількості працівників № 286, додаток, п. 3), the rule of
    /// [`crate::Rounding::even_digit`].
    ToEven,
}

/// What the algorithm needs to know about a form column.
#[derive(Debug, Clone, Default)]
pub struct RoundSpec {
    /// How `R(x)` rounds halves.
    pub half: Half,
    /// Formulas of the totals: line → `[(±1, component)]`.
    pub formulas: BTreeMap<String, Vec<(i64, String)>>,
    /// Lines in form order (ties go to the earlier line).
    pub order: Vec<String>,
    pub roots: Vec<String>,
    /// The key lines: rounded arithmetically from their exact values, never a receiver of a
    /// difference.
    pub protected: BTreeSet<String>,
    /// The «інші» lines of a formula: total → the components that take its difference first
    /// («бажано на рядок "інших" доходів або витрат відповідної формули»), in order of preference
    /// when their new values are equally close to the exact ones.
    pub others: BTreeMap<String, Vec<String>>,
    /// The components of a formula that take its difference only after all others (the registered
    /// capital 1400 in 1495).
    pub last: BTreeMap<String, Vec<String>>,
    /// «у тому числі» lines and their parents.
    pub memos: Vec<(String, Option<String>)>,
    /// Values fixed in advance (in units of the step).
    pub preset: BTreeMap<String, i64>,
}

/// A difference that could not be apportioned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Residual {
    /// The total whose components do not add up.
    pub line: String,
    /// Units the components miss (total − sum of components).
    pub missing: i64,
}

/// A line that absorbed the rounding difference of a total, so that the program can show the
/// accountant where the difference went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Moved {
    /// The line whose presented value differs from `R(exact)`.
    pub line: String,
    /// The total whose difference it absorbed.
    pub total: String,
    /// `presented − R(exact)` in units of the step (±1).
    pub units: i64,
}

/// Presented values in units of the step: the result of algorithm R, the only maker of a
/// computed [`Thousands`] ([`Rounded::presented`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rounded {
    units: BTreeMap<String, i64>,
    residuals: Vec<Residual>,
    moved: Vec<Moved>,
    step: u32,
}

impl Rounded {
    /// The presented value of a line in units of the step; 0 for a line that the column does not
    /// have (it is blank on the form).
    pub fn get(&self, line: &str) -> i64 {
        // saturate: a line the column does not have is blank on the form, that is zero
        self.units.get(line).copied().unwrap_or(0)
    }

    /// The presented value of a line in thousands of hryvnias.
    pub fn presented(&self, line: &str) -> Thousands {
        Thousands::of_units(self.get(line), self.step)
    }

    /// The presented values of the lines in units of the step.
    pub fn units(&self) -> &BTreeMap<String, i64> {
        &self.units
    }

    /// The differences that could not be apportioned (step 7).
    pub fn residuals(&self) -> &[Residual] {
        &self.residuals
    }

    /// The lines that took a difference of a total (step 3), in the order they took it.
    pub fn moved(&self) -> &[Moved] {
        &self.moved
    }

    /// The presentation step in hryvnias (100 or 1 000).
    pub fn step(&self) -> u32 {
        self.step
    }

    /// The values in units of the step and the residuals.
    pub fn into_parts(self) -> (BTreeMap<String, i64>, Vec<Residual>) {
        (self.units, self.residuals)
    }

    /// A column that has not been rounded yet: every line is blank.
    pub fn empty(step: u32) -> Self {
        Rounded {
            units: BTreeMap::new(),
            residuals: Vec::new(),
            moved: Vec::new(),
            step,
        }
    }

    /// The presented values of a statement as it was filed (a snapshot of an approved
    /// statement): rounded when it was filed, not here.
    pub fn filed(units: BTreeMap<String, i64>, step: u32) -> Self {
        Rounded {
            units,
            ..Rounded::empty(step)
        }
    }

    /// Corrects the rounding of `line` manually by one unit up or down, for a difference algorithm
    /// R could not apportion; the caller keeps the reason. Only one unit is allowed: a presented
    /// value stays within one unit of `R(exact)`.
    pub fn adjust(&mut self, line: &str, up: bool) {
        *self.units.entry(line.to_string()).or_default() += if up { 1 } else { -1 };
    }

    /// A column that is the line-by-line sum of rounded columns `Σ k·column` (for example «Разом»
    /// of form 4 is the sum of its rounded cells, [`crate::SumOfRounded`]). All columns have the
    /// same step.
    pub fn sum_of(terms: &[(i64, &Rounded)], step: u32) -> Self {
        let mut units: BTreeMap<String, i64> = BTreeMap::new();
        for (k, column) in terms {
            debug_assert_eq!(column.step, step, "the columns of a sum have one step");
            for (line, v) in &column.units {
                *units.entry(line.clone()).or_default() += k * v;
            }
        }
        Rounded::filed(units, step)
    }
}

/// `kopecks / step_kopecks` rounded half away from zero.
pub fn r_units(kopecks: i64, step_kopecks: i64) -> i64 {
    r_units_by(kopecks, step_kopecks, Half::AwayFromZero)
}

/// `kopecks / step_kopecks` rounded by the rule of the halves `half`.
pub fn r_units_by(kopecks: i64, step_kopecks: i64, half: Half) -> i64 {
    let q = kopecks / step_kopecks;
    let rem = kopecks % step_kopecks;
    let twice = rem.abs() * 2;
    let up = match half {
        Half::AwayFromZero => twice >= step_kopecks,
        Half::ToEven => twice > step_kopecks || (twice == step_kopecks && q % 2 != 0),
    };
    if up { q + rem.signum() } else { q }
}

/// `R(exact)` in units of `step` hryvnias.
pub fn r(exact: Amount, step: u32) -> i64 {
    r_units(exact.to_scaled(), i64::from(step) * 100)
}

/// A component that may take a unit of a difference.
struct Candidate {
    /// 0: an «інші» line of the formula, 1: any other component, 2: a component that takes a
    /// difference last.
    tier: u8,
    /// The place among the «інші» lines (ties within the tier 0).
    rank: usize,
    /// The position in the order of the form (ties).
    position: usize,
    /// The presented value so far, in units of the step.
    units: i64,
    /// How close to their exact values the lines moved by a unit given to this one stay
    /// ([`State::reach`]); `None` if no line can take it.
    score: Option<Reach>,
}

/// The lines that a unit moves away from `R(exact)` ([`State::reach`]): the worst closeness among
/// them, `(x − r)·s` in kopecks (larger is closer), and their number. `Ord` puts the best first:
/// the closer, then the one with fewer lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Reach {
    score: i64,
    rows: usize,
}

impl PartialOrd for Reach {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Reach {
    /// Greater is better: a larger score, then fewer lines.
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.score
            .cmp(&other.score)
            .then(other.rows.cmp(&self.rows))
    }
}

struct State<'a> {
    spec: &'a RoundSpec,
    exact: &'a BTreeMap<String, Amount>,
    step: i64,
    assigned: BTreeMap<String, i64>,
    distributed: BTreeSet<String>,
    residuals: Vec<Residual>,
    moved: Vec<Moved>,
    position: BTreeMap<&'a str, usize>,
}

impl State<'_> {
    fn exact(&self, line: &str) -> i64 {
        // saturate: a line without an exact value is a line of zero (the column has no amount for it)
        self.exact.get(line).map(|a| a.to_scaled()).unwrap_or(0)
    }

    fn pos(&self, line: &str) -> usize {
        // saturate: a line outside the form order loses ties to every ordered line
        self.position.get(line).copied().unwrap_or(usize::MAX)
    }

    /// Apportions the assigned value of `total` to its components (step 3), then recurses.
    fn distribute(&mut self, total: &str) {
        if !self.distributed.insert(total.to_string()) {
            return;
        }
        let Some(terms) = self.spec.formulas.get(total) else {
            return;
        };
        // saturate: a total not assigned yet is apportioned as zero, because the roots are assigned
        // first
        let target = self.assigned.get(total).copied().unwrap_or(0);
        // (form position, component, k, k·exact in kopecks, r)
        let mut candidates: Vec<(usize, String, i64, i64, i64)> = Vec::new();
        let mut fixed = 0;
        for (k, c) in terms {
            if let Some(v) = self.assigned.get(c) {
                fixed += k * v;
            } else {
                let y = k * self.exact(c);
                candidates.push((
                    self.pos(c),
                    c.clone(),
                    *k,
                    y,
                    r_units_by(y, self.step, self.spec.half),
                ));
            }
        }
        let d = target - fixed - candidates.iter().map(|c| c.4).sum::<i64>();
        let s = d.signum();
        let mut flat: Vec<Candidate> = candidates
            .iter()
            .map(|(p, c, k, _, r)| {
                let (tier, rank) = self.tier(total, c);
                Candidate {
                    tier,
                    rank,
                    position: *p,
                    units: *r,
                    // The line itself moves by `k·s`.
                    score: self.reach(c, k * s, 0),
                }
            })
            .collect();
        let rest = self.apportion(&mut flat, d);
        if rest != 0 {
            self.residuals.push(Residual {
                line: total.to_string(),
                missing: rest,
            });
        }
        for ((_, c, k, _, r), rv) in candidates.iter().zip(&flat) {
            if rv.units != *r {
                self.moved.push(Moved {
                    line: c.clone(),
                    total: total.to_string(),
                    units: k * (rv.units - r),
                });
            }
            self.assigned.insert(c.clone(), k * rv.units);
        }
        let components: Vec<String> = terms.iter().map(|(_, c)| c.clone()).collect();
        for c in components {
            if self.spec.formulas.contains_key(&c) {
                self.distribute(&c);
            }
        }
    }

    /// The tier of `line` among the components of `total` and its rank among the «інші» lines.
    fn tier(&self, total: &str, line: &str) -> (u8, usize) {
        match (
            self.spec
                .others
                .get(total)
                .and_then(|o| o.iter().position(|x| x == line)),
            self.spec
                .last
                .get(total)
                .is_some_and(|l| l.iter().any(|x| x == line)),
        ) {
            (Some(rank), _) => (0, rank),
            (None, false) => (1, 0),
            (None, true) => (2, 0),
        }
    }

    /// Tells what a unit `s` (±1, in the sign of the line) given to `line` would do: how close the
    /// lines it moves away from `R(exact)` stay to their exact values ([`Reach`]). A total that is
    /// not a key line passes the unit down to the component that its formula would choose by the
    /// same rule (after the units its own difference already gives), so the unit moves both the
    /// total and the line beneath it (2-мс: 2290 → 2285 → 2165). The measure is the worst closeness
    /// among all of them («рядок «інших» … той, який округлення спотворює менше», measured on the
    /// «інші» line and on the total it passes through); among equally close candidates the one that
    /// moves fewer lines wins (1125 before 1100 → 1104). Returns `None` if no line can take the
    /// unit: an assigned line, a zero line, a line that would cross zero, a total with no receiver
    /// beneath.
    fn reach(&self, line: &str, s: i64, depth: usize) -> Option<Reach> {
        if self.assigned.contains_key(line) || depth > 64 {
            return None;
        }
        let x = self.exact(line);
        let r = r_units_by(x, self.step, self.spec.half);
        let next = r + s;
        if x == 0 || !((x > 0 && next >= 0) || (x < 0 && next <= 0)) {
            return None;
        }
        let own = Reach {
            score: (x - r * self.step) * s,
            rows: 1,
        };
        let Some(terms) = self.spec.formulas.get(line) else {
            return Some(own);
        };
        // The difference the total has of itself: R(total) − Σ fixed − Σ R(components).
        let mut d0 = r;
        let mut receivers: Vec<(u8, Reach, usize, usize)> = Vec::new();
        for (k, c) in terms {
            match self.assigned.get(c) {
                Some(v) => d0 -= k * v,
                None => {
                    // k·R(c) = R(k·c): R is symmetric about zero
                    d0 -= r_units_by(k * self.exact(c), self.step, self.spec.half);
                    let (tier, rank) = self.tier(line, c);
                    if let Some(reach) = self.reach(c, k * s, depth + 1) {
                        receivers.push((tier, reach, rank, self.pos(c)));
                    }
                }
            }
        }
        let d1 = d0 + s;
        if d1 == 0 || d1.signum() != s {
            // The unit closes a difference of the total itself: no component moves for it.
            return Some(own);
        }
        // Best receivers first: lower tier, closer, fewer lines, earlier «інші», then first in
        // order.
        receivers.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then(b.1.cmp(&a.1))
                .then(a.2.cmp(&b.2))
                .then(a.3.cmp(&b.3))
        });
        // The total's own difference takes the first receivers; this unit goes to the next one.
        let index = usize::try_from(d1.abs() - 1).ok()?;
        receivers.get(index).map(|r| Reach {
            score: r.1.score.min(own.score),
            rows: r.1.rows + 1,
        })
    }

    /// Apportions `d` units among `candidates`, one unit per line (step 3). Lower tiers go first
    /// (the «інші» lines of the formula, then the other components, then the components that take a
    /// difference last). Within a tier the unit goes to the line whose receiver stays closest to
    /// its exact value ([`Candidate::score`]; ties go to the earlier «інші» line, then to the first
    /// in form order). A zero line takes nothing, a line does not cross zero, and a total takes a
    /// unit only when a line beneath it can. Returns the units that could not be apportioned.
    fn apportion(&self, candidates: &mut [Candidate], mut d: i64) -> i64 {
        let mut used = vec![false; candidates.len()];
        while d != 0 {
            let s = d.signum();
            let best = candidates
                .iter()
                .enumerate()
                .filter(|(i, c)| !used[*i] && c.score.is_some())
                .max_by(|(_, a), (_, b)| {
                    b.tier
                        .cmp(&a.tier)
                        .then(a.score.cmp(&b.score))
                        .then(b.rank.cmp(&a.rank))
                        .then(b.position.cmp(&a.position))
                })
                .map(|(i, _)| i);
            let Some(i) = best else {
                break;
            };
            used[i] = true;
            candidates[i].units += s;
            d -= s;
        }
        d
    }

    /// Step 6: the «у тому числі» lines, grouped by their parent in the order of the form.
    fn breakdowns(&mut self) {
        let mut groups: Vec<(Option<String>, Vec<String>)> = Vec::new();
        for (memo, parent) in &self.spec.memos {
            match groups.iter_mut().find(|(p, _)| p.is_some() && p == parent) {
                Some((_, members)) => members.push(memo.clone()),
                None => groups.push((parent.clone(), vec![memo.clone()])),
            }
        }
        for (parent, members) in groups {
            let mut fixed = 0;
            let mut candidates: Vec<Candidate> = Vec::new();
            let mut lines: Vec<String> = Vec::new();
            for m in &members {
                if let Some(v) = self.assigned.get(m) {
                    fixed += v;
                } else {
                    let y = self.exact(m);
                    candidates.push(Candidate {
                        tier: 0,
                        rank: 0,
                        position: self.pos(m),
                        units: r_units_by(y, self.step, self.spec.half),
                        score: None,
                    });
                    lines.push(m.clone());
                }
            }
            if let Some(p) = &parent {
                // saturate: a parent that is not assigned is a zero total, and its breakdown does
                // not exceed it
                let pv = self.assigned.get(p).copied().unwrap_or(0);
                let sum_exact: i64 = members.iter().map(|m| self.exact(m)).sum();
                let parent_exact = self.exact(p);
                let rounded = fixed + candidates.iter().map(|c| c.units).sum::<i64>();
                // The breakdown is within the parent in exact values: a credit balance of 333 makes
                // the cash 1166 + 1167 exceed 1165, and then each line is a separate amount.
                let within = (sum_exact >= 0 && sum_exact <= parent_exact)
                    || (sum_exact <= 0 && sum_exact >= parent_exact);
                let target = if sum_exact != 0 && sum_exact == parent_exact {
                    // The breakdown covers the parent: the printed lines add up to it.
                    Some(pv)
                } else if within
                    && ((rounded > 0 && pv >= 0 && rounded > pv)
                        || (rounded < 0 && pv <= 0 && rounded < pv))
                {
                    // Rounding made the lines of a breakdown more than the parent.
                    Some(pv)
                } else {
                    None
                };
                if let Some(target) = target {
                    let d = target - rounded;
                    // Each line of a breakdown is a separate line, so it is ranked by its own
                    // remainder.
                    for (c, m) in candidates.iter_mut().zip(&lines) {
                        c.score = self.reach(m, d.signum(), 0);
                    }
                    let rest = self.apportion(&mut candidates, d);
                    if rest != 0 && sum_exact == self.exact(p) {
                        self.residuals.push(Residual {
                            line: p.clone(),
                            missing: rest,
                        });
                    }
                }
            }
            for (line, c) in lines.into_iter().zip(candidates) {
                self.assigned.insert(line, c.units);
            }
        }
    }

    /// Bottom-up value of a line outside the roots (step 5).
    fn settle(&mut self, line: &str, depth: usize) -> i64 {
        if let Some(v) = self.assigned.get(line) {
            return *v;
        }
        let v = match self.spec.formulas.get(line) {
            Some(terms) if depth < 64 => {
                let terms = terms.clone();
                terms
                    .iter()
                    .map(|(k, c)| k * self.settle(c, depth + 1))
                    .sum()
            }
            _ => r_units_by(self.exact(line), self.step, self.spec.half),
        };
        self.assigned.insert(line.to_string(), v);
        v
    }
}

/// Rounds one column of a form.
pub fn round(exact: &BTreeMap<String, Amount>, spec: &RoundSpec, step: u32) -> Rounded {
    let mut st = State {
        spec,
        exact,
        step: i64::from(step) * 100,
        assigned: BTreeMap::new(),
        distributed: BTreeSet::new(),
        residuals: Vec::new(),
        moved: Vec::new(),
        position: spec
            .order
            .iter()
            .enumerate()
            .map(|(i, c)| (c.as_str(), i))
            .collect(),
    };
    let memo_set: BTreeSet<&str> = spec.memos.iter().map(|(m, _)| m.as_str()).collect();
    for (line, v) in &spec.preset {
        st.assigned.insert(line.clone(), *v);
    }
    for p in &spec.protected {
        if !st.assigned.contains_key(p) {
            let v = r_units_by(st.exact(p), st.step, spec.half);
            st.assigned.insert(p.clone(), v);
        }
    }
    for root in &spec.roots {
        if !st.assigned.contains_key(root) {
            let v = r_units_by(st.exact(root), st.step, spec.half);
            st.assigned.insert(root.clone(), v);
        }
    }
    for root in &spec.roots {
        st.distribute(root);
    }
    // Protected and preset totals apportion inside themselves too.
    let inner: Vec<String> = spec
        .protected
        .iter()
        .chain(spec.preset.keys())
        .filter(|l| spec.formulas.contains_key(*l))
        .cloned()
        .collect();
    for l in inner {
        st.distribute(&l);
    }
    for line in &spec.order {
        if memo_set.contains(line.as_str()) {
            continue;
        }
        st.settle(line, 0);
    }
    st.breakdowns();
    // Lines of the exact values not reached yet (no order given).
    let rest: Vec<String> = exact
        .keys()
        .filter(|k| !st.assigned.contains_key(*k))
        .cloned()
        .collect();
    for l in rest {
        st.settle(&l, 0);
    }
    Rounded {
        units: st.assigned,
        residuals: st.residuals,
        moved: st.moved,
        step,
    }
}

/// Rounds every line on its own, to show the accountant what algorithm R avoids.
pub fn naive(exact: &BTreeMap<String, Amount>, step: u32) -> BTreeMap<String, i64> {
    exact
        .iter()
        .map(|(k, v)| (k.clone(), r(*v, step)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// `"A+B-C"` → `[(1, A), (1, B), (-1, C)]` (the formulas in the editions of the statements).
    fn f(formula: &str) -> Vec<(i64, String)> {
        let mut out = Vec::new();
        let mut sign = 1;
        let mut code = String::new();
        for ch in formula.chars().filter(|c| !c.is_whitespace()) {
            if ch == '+' || ch == '-' {
                if !code.is_empty() {
                    out.push((sign, std::mem::take(&mut code)));
                }
                sign = if ch == '-' { -1 } else { 1 };
            } else {
                code.push(ch);
            }
        }
        out.push((sign, code));
        out
    }

    fn exact(values: &[(&str, &str)]) -> BTreeMap<String, Amount> {
        values.iter().map(|(k, v)| (k.to_string(), a(v))).collect()
    }

    /// The balance sheet 1-м@2026.1 (the lines the examples below use).
    fn balance_spec() -> RoundSpec {
        let mut s = RoundSpec::default();
        for (line, formula) in [
            ("1010", "1011-1012"),
            ("1095", "1000+1005+1010+1020+1030+1090"),
            ("1195", "1100+1110+1125+1135+1155+1160+1165+1170+1190"),
            ("1300", "1095+1195+1200"),
            ("1495", "1400+1410+1415+1420-1425"),
            ("1695", "1600+1610+1615+1620+1625+1630+1665+1690"),
            ("1900", "1495+1595+1695+1700"),
        ] {
            s.formulas.insert(line.into(), f(formula));
        }
        s.order = [
            "1000", "1005", "1010", "1011", "1012", "1020", "1030", "1090", "1095", "1100", "1110",
            "1125", "1135", "1155", "1160", "1165", "1170", "1190", "1195", "1200", "1300", "1400",
            "1410", "1415", "1420", "1425", "1495", "1595", "1600", "1610", "1615", "1620", "1621",
            "1625", "1630", "1665", "1690", "1695", "1700", "1900",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        s.roots = vec!["1300".into(), "1900".into()];
        s.protected = ["1165", "1495"].iter().map(|s| s.to_string()).collect();
        s.memos = vec![("1621".into(), Some("1620".into()))];
        s
    }

    /// Example 1: 1-м на 31.12.2026 (точні значення, грн).
    fn fs1_balance_2026() -> BTreeMap<String, Amount> {
        exact(&[
            ("1011", "120000"),
            ("1012", "42000"),
            ("1010", "78000"),
            ("1095", "78000"),
            ("1100", "61500"),
            ("1125", "28000"),
            ("1165", "36250.55"),
            ("1195", "125750.55"),
            ("1300", "203750.55"),
            ("1400", "100000"),
            ("1420", "66510.25"),
            ("1495", "166510.25"),
            ("1615", "26000"),
            ("1620", "6280.30"),
            ("1621", "5380.30"),
            ("1625", "1320"),
            ("1630", "3640"),
            ("1695", "37240.30"),
            ("1900", "203750.55"),
        ])
    }

    #[test]
    fn presented_values_are_thousands_in_the_step() {
        let rd = round(
            &exact(&[("1", "120450"), ("2", "-42049.99")]),
            &RoundSpec::default(),
            100,
        );
        assert_eq!(rd.presented("1").to_string(), "120.5");
        assert_eq!(rd.presented("2").to_string(), "-42.0");
        assert_eq!(rd.presented("absent"), Thousands::ZERO);
        let whole = round(&exact(&[("1", "120450")]), &RoundSpec::default(), 1000);
        assert_eq!(whole.presented("1").to_string(), "120");
        assert_eq!(
            whole.presented("1").hryvnias().decimal(),
            rust_decimal::Decimal::from(120_000)
        );
        assert!(
            Thousands::as_filed("0.5".parse().unwrap())
                .within_one(whole.presented("1") - whole.presented("1"))
        );
        assert_eq!(
            std::mem::size_of::<Thousands>(),
            std::mem::size_of::<rust_decimal::Decimal>()
        );
    }

    #[test]
    fn r_rounds_half_away_from_zero() {
        // 61,5 → 62, −61,5 → −62
        assert_eq!(r(a("61500"), 1000), 62);
        assert_eq!(r(a("-61500"), 1000), -62);
        assert_eq!(r(a("61499.99"), 1000), 61);
        assert_eq!(r(a("36250.55"), 100), 363);
        assert_eq!(r(a("150.55"), 100), 2);
        assert_eq!(r(a("49.99"), 100), 0);
        assert_eq!(r(a("50"), 100), 1);
    }

    #[test]
    fn fs1_balance_in_whole_thousands() {
        // приклад 1 поданих значень, цілі тисячі (форма в попередній редакції)
        let rd = round(&fs1_balance_2026(), &balance_spec(), 1000);
        for (line, want) in [
            ("1011", 120),
            ("1012", 42),
            ("1010", 78),
            ("1095", 78),
            ("1100", 62),
            ("1125", 28),
            ("1165", 36),
            ("1195", 126),
            ("1300", 204),
            ("1400", 100),
            ("1420", 67),
            ("1495", 167),
            ("1615", 26),
            ("1620", 6),
            ("1621", 5),
            ("1625", 1),
            ("1630", 4),
            ("1695", 37),
            ("1900", 204),
        ] {
            assert_eq!(rd.get(line), want, "line {line}");
        }
        assert!(rd.residuals().is_empty());
    }

    #[test]
    fn fs1_prime_balance_in_tenths_of_thousands() {
        // Example 1 with a step of 0,1 thousand: 1630 = 3,7, 1695 = 37,3, 1900 = 203,8.
        let rd = round(&fs1_balance_2026(), &balance_spec(), 100);
        for (line, want) in [
            ("1011", 1200),
            ("1012", 420),
            ("1010", 780),
            ("1100", 615),
            ("1125", 280),
            ("1165", 363),
            ("1195", 1258),
            ("1300", 2038),
            ("1400", 1000),
            ("1420", 665),
            ("1495", 1665),
            ("1615", 260),
            ("1620", 63),
            ("1621", 54),
            ("1625", 13),
            ("1630", 37),
            ("1695", 373),
            ("1900", 2038),
        ] {
            assert_eq!(rd.get(line), want, "line {line}");
        }
        // Naive rounding gives 1900 = 166,5 + 37,2 = 203,7 ≠ 1300 = 203,8; algorithm R avoids this.
        let n = naive(&fs1_balance_2026(), 100);
        assert_eq!(n["1495"] + n["1695"], 2037);
        assert_ne!(n["1495"] + n["1695"], rd.get("1300"));
    }

    #[test]
    fn fs1_income_statement() {
        // Example 1: 2-м for 2026 (2000–2350) and the expense elements of section III of form № 2
        // (2500–2550, absent in 2-м). The target 2285 = 175 → 2050 = 103 (the largest r − x = 0,5).
        let mut s = RoundSpec::default();
        for (line, formula) in [
            ("2280", "2000+2120+2240"),
            ("2285", "2050+2180+2270"),
            ("2290", "2280-2285"),
            ("2350", "2290-2300"),
            ("2550", "2500+2505+2510+2515+2520"),
        ] {
            s.formulas.insert(line.into(), f(formula));
        }
        s.order = [
            "2000", "2120", "2240", "2280", "2050", "2180", "2270", "2285", "2290", "2300", "2350",
            "2500", "2505", "2510", "2515", "2520", "2550",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        s.roots = vec!["2350".into(), "2550".into()];
        let x = exact(&[
            ("2000", "205000"),
            ("2240", "150.55"),
            ("2280", "205150.55"),
            ("2050", "103500"),
            ("2180", "71760"),
            ("2285", "175260"),
            ("2290", "29890.55"),
            ("2300", "5380.30"),
            ("2350", "24510.25"),
            ("2505", "48000"),
            ("2510", "10560"),
            ("2515", "12000"),
            ("2520", "1200"),
            ("2550", "71760"),
        ]);
        let t = round(&x, &s, 1000);
        for (line, want) in [
            ("2000", 205),
            ("2240", 0),
            ("2280", 205),
            ("2050", 103),
            ("2180", 72),
            ("2285", 175),
            ("2290", 30),
            ("2300", 5),
            ("2350", 25),
            ("2505", 48),
            ("2510", 11),
            ("2515", 12),
            ("2520", 1),
            ("2550", 72),
        ] {
            assert_eq!(t.get(line), want, "line {line}");
        }
        // приклад 1 з кроком 0,1 тис.
        let t = round(&x, &s, 100);
        for (line, want) in [
            ("2000", 2050),
            ("2240", 2),
            ("2280", 2052),
            ("2050", 1035),
            ("2180", 718),
            ("2285", 1753),
            ("2290", 299),
            ("2300", 54),
            ("2350", 245),
            ("2505", 480),
            ("2510", 106),
            ("2515", 120),
            ("2520", 12),
            ("2550", 718),
        ] {
            assert_eq!(t.get(line), want, "line {line}");
        }
    }

    #[test]
    fn fs4_full_balance_apportions_the_remainder() {
        // Example 4: 104, 281, 311 at 1 400,00 each; 401 Кт 3 000,00; 441 Кт 1 200,00 (form 1,
        // whole thousands).
        let mut s = RoundSpec::default();
        for (line, formula) in [
            ("1010", "1011-1012"),
            ("1095", "1010"),
            ("1100", "1104"),
            ("1195", "1100+1165"),
            ("1300", "1095+1195"),
            ("1495", "1400+1420"),
            ("1900", "1495+1595+1695"),
        ] {
            s.formulas.insert(line.into(), f(formula));
        }
        s.order = [
            "1010", "1011", "1012", "1095", "1100", "1104", "1165", "1195", "1300", "1400", "1420",
            "1495", "1595", "1695", "1900",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        s.roots = vec!["1300".into(), "1900".into()];
        s.protected = ["1165", "1495"].iter().map(|s| s.to_string()).collect();
        let x = exact(&[
            ("1011", "1400"),
            ("1010", "1400"),
            ("1095", "1400"),
            ("1104", "1400"),
            ("1100", "1400"),
            ("1165", "1400"),
            ("1195", "2800"),
            ("1300", "4200"),
            ("1400", "3000"),
            ("1420", "1200"),
            ("1495", "4200"),
            ("1900", "4200"),
        ]);
        let t = round(&x, &s, 1000);
        for (line, want) in [
            ("1010", 1),
            ("1095", 1),
            ("1100", 2),
            ("1104", 2),
            ("1165", 1),
            ("1195", 3),
            ("1300", 4),
            ("1400", 3),
            ("1420", 1),
            ("1495", 4),
            ("1900", 4),
        ] {
            assert_eq!(t.get(line), want, "line {line}");
        }
        // naive: 1 + 1 + 1 = 3 ≠ 4
        let n = naive(&x, 1000);
        assert_eq!(n["1095"] + n["1100"] + n["1165"], 3);
    }

    #[test]
    fn residual_when_every_component_is_protected() {
        let mut s = RoundSpec::default();
        s.formulas.insert("T".into(), f("A+B"));
        s.order = vec!["A".into(), "B".into(), "T".into()];
        s.roots = vec!["T".into()];
        s.protected = ["A", "B"].iter().map(|s| s.to_string()).collect();
        let x = exact(&[("A", "1400"), ("B", "1400"), ("T", "2800")]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("T"), 3);
        assert_eq!(
            t.residuals(),
            vec![Residual {
                line: "T".into(),
                missing: 1
            }]
        );
    }

    #[test]
    fn memo_is_not_more_than_the_parent() {
        let s = RoundSpec {
            order: vec!["P".into(), "M".into()],
            memos: vec![("M".into(), Some("P".into()))],
            preset: BTreeMap::from([("P".into(), 5)]),
            ..RoundSpec::default()
        };
        let x = exact(&[("P", "5600"), ("M", "5600")]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("P"), 5);
        assert_eq!(t.get("M"), 5);
    }

    #[test]
    fn breakdown_covering_the_parent_adds_up() {
        // 1165 = 1 120 389,94 → 1 120; 1166 = 21 600,00 (21,6), 1167 = 1 098 789,94 (1 098,79).
        // Rounded independently 22 + 1 099 = 1 121 > 1 120. Target 1 120, d = −1: the largest (r −
        // x) is 1166 (0,4 > 0,21) → 21 + 1 099 = 1 120.
        let s = RoundSpec {
            order: vec!["1165".into(), "1166".into(), "1167".into()],
            protected: BTreeSet::from(["1165".to_string()]),
            memos: vec![
                ("1166".into(), Some("1165".into())),
                ("1167".into(), Some("1165".into())),
            ],
            ..RoundSpec::default()
        };
        let x = exact(&[
            ("1165", "1120389.94"),
            ("1166", "21600"),
            ("1167", "1098789.94"),
        ]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("1165"), 1120);
        assert_eq!(t.get("1166"), 21);
        assert_eq!(t.get("1167"), 1099);
        assert!(t.residuals().is_empty());
        // Form 3: 3115 = 565 700 → 566 = 35 600 + 256 600 + 273 500; independently 36 + 257 + 274 =
        // 567; d = −1 goes to 3118 (r − x = 0,5) → 36 + 257 + 273.
        let s = RoundSpec {
            order: vec!["3115".into(), "3116".into(), "3117".into(), "3118".into()],
            memos: ["3116", "3117", "3118"]
                .iter()
                .map(|m| (m.to_string(), Some("3115".to_string())))
                .collect(),
            ..RoundSpec::default()
        };
        let x = exact(&[
            ("3115", "565700"),
            ("3116", "35600"),
            ("3117", "256600"),
            ("3118", "273500"),
        ]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("3115"), 566);
        assert_eq!(
            (t.get("3116"), t.get("3117"), t.get("3118")),
            (36, 257, 273)
        );
    }

    #[test]
    fn partial_breakdown_never_exceeds_the_parent() {
        // 1165 = 1 120 450 → 1 120 (0,45); 1166 = 21 600 → 22; 1167 = 1 098 700 → 1 099:
        // 1 121 > 1 120, the excess is taken from 1166 (largest r − x = 0,4)
        let s = RoundSpec {
            order: vec!["1165".into(), "1166".into(), "1167".into()],
            memos: vec![
                ("1166".into(), Some("1165".into())),
                ("1167".into(), Some("1165".into())),
            ],
            ..RoundSpec::default()
        };
        let x = exact(&[("1165", "1120450"), ("1166", "21600"), ("1167", "1098700")]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("1165"), 1120);
        assert_eq!(t.get("1166"), 21);
        assert_eq!(t.get("1167"), 1099);
        // Within the parent: rounded independently (2,1 + 5,4 ≤ 6,3; example 1 with a step of 0,1
        // thousand, 1621).
        let s = RoundSpec {
            order: vec!["P".into(), "A".into(), "B".into()],
            memos: vec![
                ("A".into(), Some("P".into())),
                ("B".into(), Some("P".into())),
            ],
            ..RoundSpec::default()
        };
        let x = exact(&[("P", "9000"), ("A", "400"), ("B", "400")]);
        let t = round(&x, &s, 1000);
        assert_eq!((t.get("P"), t.get("A"), t.get("B")), (9, 0, 0));
    }

    /// Form 2 (lines 2000–2350) with the key lines and the «інші» lines of 2190 and
    /// 2290 (the edition 2@2013.1).
    fn income_spec() -> RoundSpec {
        let mut s = RoundSpec::default();
        for (line, formula) in [
            ("2090", "2000-2050"),
            ("2190", "2090+2120-2130-2150-2180"),
            ("2290", "2190+2220+2240-2250-2270"),
            ("2350", "2290-2300"),
        ] {
            s.formulas.insert(line.into(), f(formula));
        }
        s.others
            .insert("2190".into(), vec!["2120".into(), "2180".into()]);
        s.others
            .insert("2290".into(), vec!["2240".into(), "2270".into()]);
        s.order = [
            "2000", "2050", "2090", "2120", "2130", "2150", "2180", "2190", "2220", "2240", "2250",
            "2270", "2290", "2300", "2350",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        s.roots = vec!["2350".into()];
        s.protected = ["2000", "2090", "2190", "2290"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        s
    }

    #[test]
    fn the_other_line_takes_the_difference() {
        // Example: 2190 = 152 391,86; rounded separately 962 + 363 − 828 − 3 − 341 = 153. The −1
        // goes to 2120 (363 − 362,601 = 0,399), not to 2180 (342 − 340,93176 = 1,068) and not to
        // 2090
        let x = exact(&[
            ("2000", "4012700"),
            ("2050", "3051111.81"),
            ("2090", "961588.19"),
            ("2120", "362601"),
            ("2130", "828065.57"),
            ("2150", "2800"),
            ("2180", "340931.76"),
            ("2190", "152391.86"),
            ("2290", "152391.86"),
            ("2350", "152391.86"),
        ]);
        let t = round(&x, &income_spec(), 1000);
        for (line, want) in [
            ("2000", 4013),
            ("2050", 3051),
            ("2090", 962),
            ("2120", 362),
            ("2130", 828),
            ("2150", 3),
            ("2180", 341),
            ("2190", 152),
            ("2290", 152),
            ("2350", 152),
        ] {
            assert_eq!(t.get(line), want, "line {line}");
        }
        assert_eq!(
            t.moved(),
            [Moved {
                line: "2120".into(),
                total: "2190".into(),
                units: -1
            }]
        );
        // Without key lines and «інших» lines the non-key 2090 is transparent: a unit passed
        // through it would land on 2000 (4 013 − 4 012,7 = 0,3), less than 2120 (0,399), so 2120
        // takes it in this case too (closeness is measured on the line that takes the unit, not on
        // 2090 = 0,41181).
        let mut b = income_spec();
        b.protected.clear();
        b.others.clear();
        let t = round(&x, &b, 1000);
        assert_eq!(
            (t.get("2000"), t.get("2090"), t.get("2120")),
            (4013, 962, 362)
        );
    }

    #[test]
    fn the_tax_takes_the_difference_of_2350() {
        // 2290 = 100 600 → 101 (a key line), 2300 = 18 108 → 18, 2350 = 82 492 → 82: 101 − 18 = 83,
        // and the only unprotected component takes the difference: 2300 = 19
        let x = exact(&[
            ("2000", "100600"),
            ("2090", "100600"),
            ("2190", "100600"),
            ("2290", "100600"),
            ("2300", "18108"),
            ("2350", "82492"),
        ]);
        let t = round(&x, &income_spec(), 1000);
        assert_eq!((t.get("2290"), t.get("2300"), t.get("2350")), (101, 19, 82));
        assert_eq!(
            t.moved(),
            [Moved {
                line: "2300".into(),
                total: "2350".into(),
                units: 1
            }]
        );
    }

    /// № 2-мс: 2290 = 2280 − 2285, the «інші» lines one level below (2160 in 2280, 2165 in 2285).
    fn micro_income_spec() -> RoundSpec {
        let mut s = RoundSpec::default();
        for (line, formula) in [
            ("2280", "2000+2160"),
            ("2285", "2050+2165"),
            ("2290", "2280-2285"),
            ("2350", "2290-2300"),
        ] {
            s.formulas.insert(line.into(), f(formula));
        }
        s.order = [
            "2000", "2160", "2280", "2050", "2165", "2285", "2290", "2300", "2350",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        s.roots = vec!["2350".into()];
        s.protected = ["2000", "2290"].iter().map(|s| s.to_string()).collect();
        s.others = [
            ("2280", vec!["2160"]),
            ("2285", vec!["2165"]),
            ("2290", vec!["2285", "2280"]),
            ("2350", vec!["2300"]),
        ]
        .iter()
        .map(|(t, o)| (t.to_string(), o.iter().map(|x| x.to_string()).collect()))
        .collect();
        s
    }

    #[test]
    fn the_other_line_beneath_a_total_is_measured_itself() {
        // 2280 = 377,35 → 377,4, 2285 = 341,22 → 341,2: 36,2 ≠ 2290 = 36,1. Through 2280 the unit
        // lands on 2160 = 4,10 → 4,0 (0,10 off); through 2285 on 2165 = 125,72 → 125,8 (0,08)
        let x = exact(&[
            ("2000", "373250"),
            ("2160", "4100"),
            ("2280", "377350"),
            ("2050", "215500"),
            ("2165", "125720"),
            ("2285", "341220"),
            ("2290", "36130"),
            ("2300", "6503"),
            ("2350", "29627"),
        ]);
        let t = round(&x, &micro_income_spec(), 100);
        let got: Vec<i64> = ["2160", "2280", "2165", "2285", "2290", "2350"]
            .iter()
            .map(|l| t.get(l))
            .collect();
        assert_eq!(got, [41, 3774, 1258, 3413, 361, 296]);
        assert!(t.residuals().is_empty());
    }

    #[test]
    fn a_total_with_no_receiver_beneath_takes_nothing() {
        // There is no 2160 and 2000 is a key line, so 2280 cannot pass a unit down; 2285 takes it
        // through 2165 = 121,62 → 121,7, with no residual.
        let x = exact(&[
            ("2000", "373250"),
            ("2160", "0"),
            ("2280", "373250"),
            ("2050", "215500"),
            ("2165", "121620"),
            ("2285", "337120"),
            ("2290", "36130"),
            ("2300", "6503"),
            ("2350", "29627"),
        ]);
        let t = round(&x, &micro_income_spec(), 100);
        assert_eq!(
            (t.get("2280"), t.get("2160"), t.get("2165"), t.get("2285")),
            (3733, 0, 1217, 3372)
        );
        assert!(t.residuals().is_empty());
    }

    #[test]
    fn a_transparent_total_counts_its_own_closeness_and_its_lines() {
        // 1195 = 545 160 → 545; 96 + 440 + 2 + 9 = 547, d = −2: 1190 (8,6 → 8) takes one. Then 1100
        // → 1104 (42,5 → 42) would also move 1100 (95,56 → 95, 0,56 off), which is worse than 1125
        // (439,5 → 439, 0,5 off), so 1125 takes the other and 1100 = 96, 1104 = 43
        let mut spec = RoundSpec::default();
        for (line, formula) in [("1195", "1100+1125+1140+1190"), ("1100", "1101+1104")] {
            spec.formulas.insert(line.into(), f(formula));
        }
        spec.order = ["1100", "1101", "1104", "1125", "1140", "1190", "1195"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        spec.roots = vec!["1195".into()];
        spec.protected = ["1195".to_string()].into();
        spec.others = [("1195".to_string(), vec!["1190".to_string()])].into();
        let x = exact(&[
            ("1100", "95560"),
            ("1101", "53060"),
            ("1104", "42500"),
            ("1125", "439500"),
            ("1140", "1500"),
            ("1190", "8600"),
            ("1195", "545160"),
        ]);
        let t = round(&x, &spec, 1000);
        let got: Vec<i64> = ["1100", "1104", "1125", "1140", "1190", "1195"]
            .iter()
            .map(|l| t.get(l))
            .collect();
        assert_eq!(got, [96, 43, 439, 2, 8, 545]);
    }

    #[test]
    fn a_line_of_zero_takes_nothing_and_no_line_crosses_zero() {
        // T = 1,5 + 1,5 + 0 → R(3,0) = 3, separately 2 + 2 + 0 = 4: the first of the two lines
        // takes −1, not the zero C; a line 0,4 → 0 does not become −1
        let mut s = RoundSpec::default();
        s.formulas.insert("T".into(), f("A+B+C"));
        s.others.insert("T".into(), vec!["C".into()]);
        s.order = vec!["A".into(), "B".into(), "C".into(), "T".into()];
        s.roots = vec!["T".into()];
        let x = exact(&[("A", "1500"), ("B", "1500"), ("C", "0"), ("T", "3000")]);
        let t = round(&x, &s, 1000);
        assert_eq!((t.get("A"), t.get("B"), t.get("C")), (1, 2, 0));
        let mut s = RoundSpec::default();
        s.formulas.insert("T".into(), f("A-B"));
        s.order = vec!["A".into(), "B".into(), "T".into()];
        s.roots = vec!["T".into()];
        s.protected = BTreeSet::from(["A".to_string()]);
        // A = 2,6 → 3 (a key line), B = 0,4 → 0, T = 2,2 → 2: B would have to become 1 (−1 in T),
        // which is allowed; B = 0 exactly cannot, so there is a residual
        let x = exact(&[("A", "2600"), ("B", "0"), ("T", "2600")]);
        let mut p = s.clone();
        p.protected.insert("T".into());
        let t = round(&x, &p, 1000);
        assert_eq!(t.get("B"), 0);
        assert!(t.residuals().is_empty());
        let x = exact(&[("A", "2600"), ("B", "400"), ("T", "2200")]);
        let t = round(&x, &s, 1000);
        assert_eq!((t.get("A"), t.get("B"), t.get("T")), (3, 1, 2));
    }

    #[test]
    fn a_breakdown_above_its_parent_in_the_exact_values_is_rounded_line_by_line() {
        // 1165 = 1 306 000,00 (credit balance of 333), 1166 = 1 400,00, 1167 = 1 315 339,09: each
        // line is a separate amount, 1 and 1 315
        let s = RoundSpec {
            order: vec!["1165".into(), "1166".into(), "1167".into()],
            protected: BTreeSet::from(["1165".to_string()]),
            memos: vec![
                ("1166".into(), Some("1165".into())),
                ("1167".into(), Some("1165".into())),
            ],
            ..RoundSpec::default()
        };
        let x = exact(&[
            ("1165", "1306000"),
            ("1166", "1400"),
            ("1167", "1315339.09"),
        ]);
        let t = round(&x, &s, 1000);
        assert_eq!(
            (t.get("1165"), t.get("1166"), t.get("1167")),
            (1306, 1, 1315)
        );
        assert!(t.residuals().is_empty());
    }

    #[test]
    fn the_halves_to_the_even_unit() {
        // 12 350,00 → 12,4; 12 250,00 → 12,2; 12 351,00 → 12,4; −12 350,00 → −12,4
        for (kop, want) in [
            (1_235_000, 124),
            (1_225_000, 122),
            (1_235_100, 124),
            (1_224_900, 122),
            (-1_235_000, -124),
            (-1_225_000, -122),
        ] {
            assert_eq!(r_units_by(kop, 10_000, Half::ToEven), want, "{kop}");
        }
        assert_eq!(r_units_by(1_225_000, 10_000, Half::AwayFromZero), 123);
        // 1-ПВ (quarterly), section III: 5010 = 141 233,54 → 141,2; 5020 = 134 254,81 → 134,3, 5030
        // = 6 978,73 → 7,0, 5060 = 0: 141,3 ≠ 141,2, and 5020 takes −0,1 (134,3 − 134,25481 = 0,045
        // > 7,0 − 6,97873 = 0,021)
        let mut s = RoundSpec {
            half: Half::ToEven,
            ..RoundSpec::default()
        };
        s.formulas.insert("5010".into(), f("5020+5030+5060"));
        s.order = vec!["5010".into(), "5020".into(), "5030".into(), "5060".into()];
        s.roots = vec!["5010".into()];
        let x = exact(&[
            ("5010", "141233.54"),
            ("5020", "134254.81"),
            ("5030", "6978.73"),
            ("5060", "0"),
        ]);
        let t = round(&x, &s, 100);
        assert_eq!(
            (t.get("5010"), t.get("5020"), t.get("5030"), t.get("5060")),
            (1412, 1342, 70, 0)
        );
    }

    #[test]
    fn preset_values_are_kept() {
        let mut s = RoundSpec::default();
        s.formulas.insert("T".into(), f("A+B"));
        s.order = vec!["A".into(), "B".into(), "T".into()];
        s.roots = vec!["T".into()];
        s.preset.insert("A".into(), 10);
        let x = exact(&[("A", "9400"), ("B", "600"), ("T", "10000")]);
        let t = round(&x, &s, 1000);
        assert_eq!(t.get("A"), 10);
        assert_eq!(t.get("B"), 0);
        assert_eq!(t.get("T"), 10);
    }

    proptest! {

        /// Random formula trees: every line is within one unit of R(exact), every total is the sum
        /// of its presented components unless a residual names it, a key line is R(exact), a zero
        /// line is 0, no line crosses zero.
        #[test]
        fn random_formula_trees_keep_the_invariants(
            leaves in proptest::collection::vec(-30_000_000i64..30_000_000, 2..14),
            shape in proptest::collection::vec(0usize..100, 1..7),
            signs in proptest::collection::vec(proptest::bool::ANY, 14),
            keys in proptest::collection::vec(proptest::bool::ANY, 7),
            zeros in proptest::collection::vec(0u8..6, 14),
            half_even in proptest::bool::ANY,
            step_100 in proptest::bool::ANY,
        ) {
            // Leaves L0…Ln (some of them zero), totals T0…Tm over the leaves and the earlier
            // totals.
            let mut x: BTreeMap<String, Amount> = BTreeMap::new();
            let mut spec = RoundSpec {
                half: if half_even { Half::ToEven } else { Half::AwayFromZero },
                ..RoundSpec::default()
            };
            let mut pool: Vec<String> = Vec::new();
            for (i, v) in leaves.iter().enumerate() {
                let code = format!("L{i}");
                let v = if zeros[i] == 0 { 0 } else { *v };
                x.insert(code.clone(), Amount::from_scaled(v));
                spec.order.push(code.clone());
                pool.push(code);
            }
            let mut used: BTreeSet<String> = BTreeSet::new();
            for (t, pick) in shape.iter().enumerate() {
                let code = format!("T{t}");
                let free: Vec<&String> = pool.iter().filter(|c| !used.contains(*c)).collect();
                if free.len() < 2 {
                    break;
                }
                let n = 2 + pick % (free.len() - 1);
                let mut terms = Vec::new();
                let mut value = 0i64;
                for (k, c) in free.iter().take(n).enumerate() {
                    let sign = if signs[k % signs.len()] { 1 } else { -1 };
                    value += sign * x[*c].to_scaled();
                    terms.push((sign, (*c).clone()));
                }
                for (_, c) in &terms {
                    used.insert(c.clone());
                }
                if let Some((_, first)) = terms.first() {
                    spec.others.insert(code.clone(), vec![first.clone()]);
                }
                if keys[t % keys.len()] {
                    spec.protected.insert(code.clone());
                }
                x.insert(code.clone(), Amount::from_scaled(value));
                spec.formulas.insert(code.clone(), terms);
                spec.order.push(code.clone());
                pool.push(code);
            }
            for c in pool.iter().filter(|c| c.starts_with('T') && !used.contains(*c)) {
                spec.roots.push(c.clone());
            }
            let step = if step_100 { 100 } else { 1000 };
            let t = round(&x, &spec, step);
            let step_k = i64::from(step) * 100;
            let residual: BTreeSet<&str> = t.residuals().iter().map(|r| r.line.as_str()).collect();
            for (code, v) in &x {
                let r = r_units_by(v.to_scaled(), step_k, spec.half);
                let p = t.get(code);
                prop_assert!((p - r).abs() <= 1, "{code}: {p} vs R {r}");
                if v.is_zero() && !spec.formulas.contains_key(code) {
                    prop_assert_eq!(p, 0, "{} is zero", code);
                }
                if v.is_positive() {
                    prop_assert!(p >= 0, "{code} crossed zero");
                }
                if v.is_negative() {
                    prop_assert!(p <= 0, "{code} crossed zero");
                }
                if spec.protected.contains(code) || spec.roots.contains(code) {
                    prop_assert_eq!(p, r, "key line {}", code);
                }
            }
            for (total, terms) in &spec.formulas {
                if residual.contains(total.as_str()) {
                    continue;
                }
                let sum: i64 = terms.iter().map(|(k, c)| k * t.get(c)).sum();
                prop_assert_eq!(t.get(total), sum, "total {}", total);
            }
        }
        /// A breakdown that covers its parent adds up to the presented parent, and each of its
        /// lines differs from its exact value by less than one unit.
        #[test]
        fn covering_breakdown_adds_up(
            parts in proptest::collection::vec(0i64..500_000_000, 1..5),
            step in prop_oneof![Just(100u32), Just(1000u32)],
        ) {
            let memos: Vec<String> = (0..parts.len()).map(|i| format!("M{i}")).collect();
            let s = RoundSpec {
                order: std::iter::once("P".to_string()).chain(memos.iter().cloned()).collect(),
                memos: memos.iter().map(|m| (m.clone(), Some("P".to_string()))).collect(),
                ..RoundSpec::default()
            };
            let mut x: BTreeMap<String, Amount> = memos
                .iter()
                .zip(&parts)
                .map(|(m, v)| (m.clone(), Amount::from_scaled(*v)))
                .collect();
            x.insert("P".into(), Amount::from_scaled(parts.iter().sum()));
            let t = round(&x, &s, step);
            let sum: i64 = memos.iter().map(|m| t.get(m)).sum();
            prop_assert_eq!(sum, t.get("P"));
            let unit = i64::from(step) * 100;
            for (m, v) in memos.iter().zip(&parts) {
                prop_assert!((t.get(m) * unit - v).abs() < unit, "{} = {}", m, t.get(m));
            }
        }

        /// On any balanced balance sheet the rounded totals equal the sums of their rounded
        /// components, and the rounded assets equal the rounded equity and liabilities.
        #[test]
        fn balance_arithmetic_holds(
            parts in proptest::collection::vec(0i64..50_000_000, 9),
            step in prop_oneof![Just(100u32), Just(1000u32)],
        ) {
            let s = balance_spec();
            let k = |i: usize| Amount::from_scaled(parts[i]);
            let mut x = BTreeMap::new();
            let put = |x: &mut BTreeMap<String, Amount>, l: &str, v: Amount| { x.insert(l.to_string(), v); };
            put(&mut x, "1011", k(0) + k(1));
            put(&mut x, "1012", k(1));
            put(&mut x, "1010", k(0));
            put(&mut x, "1095", k(0));
            put(&mut x, "1100", k(2));
            put(&mut x, "1125", k(3));
            put(&mut x, "1165", k(4));
            let assets = k(0) + k(2) + k(3) + k(4);
            put(&mut x, "1195", k(2) + k(3) + k(4));
            put(&mut x, "1300", assets);
            // Equity and liabilities with the same total.
            let l1 = k(5).min_of(assets);
            let l2 = k(6).min_of(assets - l1);
            let l3 = k(7).min_of(assets - l1 - l2);
            let rest = assets - l1 - l2 - l3;
            put(&mut x, "1400", l1);
            put(&mut x, "1420", rest);
            put(&mut x, "1495", l1 + rest);
            put(&mut x, "1615", l2);
            put(&mut x, "1630", l3);
            put(&mut x, "1695", l2 + l3);
            put(&mut x, "1900", assets);
            let t = round(&x, &s, step);
            for (line, terms) in &s.formulas {
                let sum: i64 = terms.iter().map(|(kk, c)| kk * t.get(c)).sum();
                prop_assert_eq!(t.get(line), sum, "line {}", line);
            }
            prop_assert_eq!(t.get("1300"), t.get("1900"));
            prop_assert!(t.residuals().is_empty());
        }
    }
}
