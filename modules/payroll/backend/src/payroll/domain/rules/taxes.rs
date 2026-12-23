//! Rules of the taxes and the contribution: the social tax benefit and its size, the personal
//! income tax (also that of a specialist of a Дія Сіті resident), the military levy, the natural
//! coefficient of non-cash income and the monthly base of the unified social contribution.
//!
//! Every rule has one implementation, `<rule>_t(&mut Calc, …)`, that computes the number and, when
//! recording is on, its trace; the plain function calls it with recording off. The reason codes of
//! the rules are in [`reasons`], and the calculation rules that declare them are in
//! [`crate::payroll::explain::taxes`].

use engine::norms::Multiple;
use engine::people::person::PspKind;
use engine::prelude::*;
use kernel::Exact;
use kernel::trace::{Calc, Reason, Source, Unit, Val};
use rust_decimal::prelude::ToPrimitive;

/// Reason codes of the branches of this file's rules (declared by the rules of
/// [`crate::payroll::explain::taxes`]).
pub mod reasons {
    /// The benefit applied: the income is within the limit.
    pub const PSP_APPLIED: &str = "PSP_APPLIED";
    /// No benefit: the income of the month is above the limit (пп. 169.4.1 ПКУ).
    pub const PSP_INCOME_OVER_LIMIT: &str = "PSP_INCOME_OVER_LIMIT";
    /// No benefit: no wage income in the month.
    pub const PSP_NO_INCOME: &str = "PSP_NO_INCOME";
    /// No benefit: no application of the employee choosing the place of the benefit
    /// (пп. 169.2.2 ПКУ).
    pub const PSP_NO_APPLICATION: &str = "PSP_NO_APPLICATION";
    /// No benefit on this record: the benefit from the employer is applied on another record of the
    /// individual (one benefit from one employer, п. 169.1, пп. 169.2.1 ПКУ).
    pub const PSP_OTHER_RECORD: &str = "PSP_OTHER_RECORD";
    /// On an internal part-time job, the rest of the benefit from the same employer after the
    /// record that applied it (п. 169.1 ПКУ: the monthly wage income from one employer).
    pub const PSP_EMPLOYER_REMAINDER: &str = "PSP_EMPLOYER_REMAINDER";
    /// No benefit: the income is not a wage but a civil-law or gig fee (абз. 2 пп. 169.2.3 ПКУ).
    pub const PSP_NOT_WAGE: &str = "PSP_NOT_WAGE";
    /// The benefit is limited by the PDFO income of the record.
    pub const PSP_LIMITED_BY_INCOME: &str = "PSP_LIMITED_BY_INCOME";
    /// The size of the benefit by its kind and the number of children (п. 169.1 ПКУ).
    pub const PSP_SIZE: &str = "PSP_SIZE";
    /// The minimum ESV base applied (ч. 5 ст. 8 Закону № 2464-VI).
    pub const ESV_MIN_BASE_APPLIED: &str = "ESV_MIN_BASE_APPLIED";
    /// The maximum ESV base applied (ч. 3 ст. 7 Закону № 2464-VI «в межах максимальної
    /// величини»; the size for 2026 — ст. 32 Закону № 4695-IX).
    pub const ESV_MAX_BASE_APPLIED: &str = "ESV_MAX_BASE_APPLIED";
    /// Nothing in the ESV base.
    pub const ESV_NO_BASE: &str = "ESV_NO_BASE";
    /// The natural coefficient of п. 164.5 ПКУ.
    pub const NATURAL_COEFFICIENT: &str = "NATURAL_COEFFICIENT";
    /// The part within the annual limit is not taxed (пп. 170.7.3 ПКУ).
    pub const ANNUAL_EXEMPT: &str = "ANNUAL_EXEMPT";
    /// The military levy base of a non-cash income has no natural coefficient.
    pub const MILITARY_LEVY_NO_COEFFICIENT: &str = "MILITARY_LEVY_NO_COEFFICIENT";
    /// A separate accrual document does not apply the benefit: the payroll of the month does
    /// (пп. 169.2.1, абз. 1, 3 пп. 169.4.1 ПКУ).
    pub const INTERIM_NO_PSP: &str = "INTERIM_NO_PSP";
    /// The minimum ESV base does not apply: not the main place of work (абз. 3 ч. 5 ст. 8 Закону
    /// № 2464-VI; a civil-law contract is never one — п. 12 ч. 1 ст. 1).
    pub const ESV_MIN_NOT_MAIN_PLACE: &str = "ESV_MIN_NOT_MAIN_PLACE";
    /// … not a full month in employment (Інструкція № 449 розд. III п. 2 пп. 6).
    pub const ESV_MIN_INCOMPLETE_MONTH: &str = "ESV_MIN_INCOMPLETE_MONTH";
    /// … a person with a disability (ч. 13 ст. 8; Інструкція № 449 розд. III п. 2 пп. 6).
    pub const ESV_MIN_DISABLED: &str = "ESV_MIN_DISABLED";
    /// … a contract with non-fixed working hours (абз. 4 ч. 5 ст. 8).
    pub const ESV_MIN_NONFIXED_HOURS: &str = "ESV_MIN_NONFIXED_HOURS";
    /// … the employee card exempts the record from the minimum base.
    pub const ESV_MIN_EXEMPT: &str = "ESV_MIN_EXEMPT";
    /// … the month of action is later than the month of the payroll.
    pub const ESV_MIN_LATER_MONTH: &str = "ESV_MIN_LATER_MONTH";
    /// The rate of a working person with a disability (ч. 13 ст. 8).
    pub const ESV_DISABLED_RATE: &str = "ESV_DISABLED_RATE";
    /// The minimum of the individual's month applies to the wages and the civil-law fee together
    /// (`payroll.gph_act::decisions::GPH_IN_PERSON_MINIMUM`).
    pub const ESV_IN_PERSON_MINIMUM: &str = "ESV_IN_PERSON_MINIMUM";
    /// The minimum contribution of a Дія Сіті specialist (ч. 14¹ ст. 8 Закону № 2464-VI).
    pub const ESV_DIIA_MIN_CONTRIBUTION: &str = "ESV_DIIA_MIN_CONTRIBUTION";
}

/// A zero amount as an operand (a branch that gives nothing).
pub fn zero_t(c: &mut Calc) -> Val {
    c.constant("zero", Amount::ZERO.decimal(), Unit::Money)
}

/// `v`, or 0 when `v` is negative — `max(v, 0)` with a node only when it changes the value.
pub fn non_negative_t(c: &mut Calc, v: &Val) -> Val {
    if v.is_negative() {
        let zero = zero_t(c);
        c.max(v, &zero)
    } else {
        v.clone()
    }
}

/// Social tax benefit (ПКУ п. 169.1.1, пп. 169.4.1): granted on application when the monthly
/// income does not exceed the limit; never more than the income itself.
pub fn psp(income: Amount, applied: bool, benefit: Amount, limit: Amount) -> Amount {
    let mut c = Calc::off();
    let income = c.amount("income", income, Source::Input);
    let benefit = c.amount("benefit", benefit, Source::Input);
    let limit = c.amount("limit", limit, Source::Input);
    psp_t(&mut c, &income, applied, &benefit, &limit).amount()
}

/// [`psp`] with its trace: `min(benefit, income)` marked [`reasons::PSP_APPLIED`], or zero with
/// the reason of the refusal ([`reasons::PSP_NO_INCOME`], [`reasons::PSP_INCOME_OVER_LIMIT`]; the
/// caller names why `applied` is false).
pub fn psp_t(c: &mut Calc, income: &Val, applied: bool, benefit: &Val, limit: &Val) -> Val {
    if !applied {
        return zero_t(c);
    }
    // No wage income or the income above the limit.
    if let Some(refusal) = psp_refusal(income, limit) {
        c.note(refusal);
        return zero_t(c);
    }
    let v = c.min(benefit, income);
    c.because(v, || {
        Reason::new(reasons::PSP_APPLIED)
            .param("income", income)
            .param("limit", limit)
    })
}

/// Why the benefit of an applied right is not granted: there is no wage income in the month
/// ([`reasons::PSP_NO_INCOME`]) or the income is above the limit
/// ([`reasons::PSP_INCOME_OVER_LIMIT`], пп. 169.4.1 ПКУ). `None` if it is granted.
pub fn psp_refusal(income: &Val, limit: &Val) -> Option<Reason> {
    if !income.is_positive() {
        Some(Reason::new(reasons::PSP_NO_INCOME).param("income", income))
    } else if income.decimal() > limit.decimal() {
        Some(
            Reason::new(reasons::PSP_INCOME_OVER_LIMIT)
                .param("income", income)
                .param("limit", limit),
        )
    } else {
        None
    }
}

/// The reason for a benefit that the record has no right to (`code` is the decision of the record,
/// `PersonInfo::psp_decision`), in the order of the conditions of ст. 169 ПКУ (ред. 01.11.2026):
///
/// 1. the record itself: a civil-law or gig fee is not a wage ([`reasons::PSP_NOT_WAGE`], абз. 2
///    пп. 169.2.3), or the employer's benefit is applied on another record
///    ([`reasons::PSP_OTHER_RECORD`], п. 169.1, пп. 169.2.1). The wage income limit does not apply
///    to them, so `code` stays;
/// 2. the income of the month (пп. 169.4.1: the benefit «застосовується до доходу … якщо його
///    розмір не перевищує» the limit): no wage income ([`reasons::PSP_NO_INCOME`]) or income above
///    the limit ([`reasons::PSP_INCOME_OVER_LIMIT`]);
/// 3. the application under пп. 169.2.2 ([`reasons::PSP_NO_APPLICATION`]).
///
/// So a missing application is named only when an application would have given the benefit: with
/// the income above the limit, the benefit is impossible even with one, and «немає заяви» would
/// mislead (for the 18 % and the 5 % of a Дія Сіті specialist alike). `limit` is the highest limit
/// that a ground of the individual could give ([`psp_highest_limit_t`]), since no ground is known
/// without an application.
pub fn psp_refusal_ordered(code: &'static str, income: &Val, limit: &Val) -> Reason {
    if code == reasons::PSP_NO_APPLICATION
        && let Some(by_income) = psp_refusal(income, limit)
    {
        return by_income;
    }
    Reason::new(code)
}

/// The highest income limit of the social tax benefit that an individual with `children` could have
/// on any ground (the children the program knows: from the person card, else the employee card). It
/// is the limit times the number of children for the benefits per child (абз. 2 пп. 169.4.1 ПКУ;
/// with one child, a single parent, «а» пп. 169.1.3), otherwise the limit itself (абз. 1).
pub fn psp_highest_limit_t(c: &mut Calc, children: &Val, limit: &Val) -> Val {
    if children.decimal() > Decimal::ONE {
        let l = c.mul(limit, children);
        c.money(&l)
    } else {
        limit.clone()
    }
}

/// Personal income tax: `(income − PSP) × rate` (ПКУ п. 167.1, пп. 164.6).
pub fn pdfo(income: Amount, psp: Amount, rate: Decimal) -> Amount {
    let mut c = Calc::off();
    let income = c.amount("income", income, Source::Input);
    let psp = c.amount("psp", psp, Source::Input);
    let rate = c.rate("rate", rate, Source::Input);
    pdfo_t(&mut c, &income, &psp, &rate).amount()
}

/// [`pdfo`] with its trace: `round2((income − psp) × rate)`, the benefit left out when zero.
pub fn pdfo_t(c: &mut Calc, income: &Val, psp: &Val, rate: &Val) -> Val {
    let base = c.sub_nonzero(income, psp);
    let tax = c.mul(&base, rate);
    c.money(&tax)
}

/// PDFO of a specialist of a Дія Сіті resident: the preferential income at `diia_rate` (5 %,
/// ПКУ пп. 170.14¹.2), the rest at `rate` (18 %). The social tax benefit is split between the
/// parts proportionally ([`psp_on_general`]; option (в) —
/// `crate::payroll::domain::diia_decisions::PSP_SPLIT`). Each part is rounded to the kopeck.
pub fn pdfo_diia(
    general: Amount,
    preferential: Amount,
    psp: Amount,
    rate: Decimal,
    diia_rate: Decimal,
) -> Amount {
    let mut c = Calc::off();
    let general = c.amount("general", general, Source::Input);
    let preferential = c.amount("preferential", preferential, Source::Input);
    let psp = c.amount("psp", psp, Source::Input);
    let rate = c.rate("rate", rate, Source::Input);
    let diia_rate = c.rate("diiaRate", diia_rate, Source::Input);
    pdfo_diia_t(&mut c, &general, &preferential, &psp, &rate, &diia_rate).amount()
}

/// [`pdfo_diia`] with its trace: `round2((general − pspGeneral) × rate) +
/// round2((preferential − (psp − pspGeneral)) × diiaRate)`.
pub fn pdfo_diia_t(
    c: &mut Calc,
    general: &Val,
    preferential: &Val,
    psp: &Val,
    rate: &Val,
    diia_rate: &Val,
) -> Val {
    let psp_general = psp_on_general_t(c, general, preferential, psp);
    let on_general = pdfo_t(c, general, &psp_general, rate);
    let psp_preferential = c.sub_nonzero(psp, &psp_general);
    let on_preferential = pdfo_t(c, preferential, &psp_preferential, diia_rate);
    c.add(&on_general, &on_preferential)
}

/// The part of the social tax benefit that reduces the general (18 %) income of a specialist of a
/// Дія Сіті resident; the rest reduces the preferential (5 %) income. ПКУ п. 169.1 reduces the
/// monthly income «у вигляді заробітної плати» by one amount (sick pay is part of it, абз. 3
/// пп. 169.4.1) and sets no order of the parts. Under the accepted option (в) the split is
/// proportional: `round(ПСП × general⁺ / (general⁺ + preferential⁺))` to the kopeck, half up
/// (ROUND_HALF_UP; the amounts are positive, so `Amount::new`'s away-from-zero is the same), and
/// the preferential part takes the rest (so the parts are exactly the ПСП). With no income the
/// result is 0. Wages 3 000 + sick 1 000, ПСП 1 664 → 416,00 on the sick pay, 1 248,00 on the
/// wages: 5 % × 1 752 + 18 % × 584 = 87,60 + 105,12 = 192,72. The rejected options stay in
/// [`crate::payroll::domain::diia_decisions::PspSplit`].
pub fn psp_on_general(general: Amount, preferential: Amount, psp: Amount) -> Amount {
    let mut c = Calc::off();
    let general = c.amount("general", general, Source::Input);
    let preferential = c.amount("preferential", preferential, Source::Input);
    let psp = c.amount("psp", psp, Source::Input);
    psp_on_general_t(&mut c, &general, &preferential, &psp).amount()
}

/// [`psp_on_general`] with its trace.
pub fn psp_on_general_t(c: &mut Calc, general: &Val, preferential: &Val, psp: &Val) -> Val {
    use crate::payroll::domain::diia_decisions::{PSP_SPLIT, PspSplit};
    let general = non_negative_t(c, general);
    let preferential = non_negative_t(c, preferential);
    match PSP_SPLIT {
        PspSplit::GeneralFirst => c.min(psp, &general),
        PspSplit::PreferentialOnly => {
            let rest = c.sub(psp, &preferential);
            non_negative_t(c, &rest)
        }
        PspSplit::Proportional => {
            let total = c.add(&general, &preferential);
            if !total.is_positive() || !psp.is_positive() {
                return zero_t(c);
            }
            let product = c.mul(psp, &general);
            match c.div(&product, &total) {
                Some(share) => c.money(&share),
                None => zero_t(c),
            }
        }
    }
}

/// Military levy: `income × rate`.
pub fn military_levy(income: Amount, rate: Decimal) -> Amount {
    let mut c = Calc::off();
    let income = c.amount("base", income, Source::Input);
    let rate = c.rate("rate", rate, Source::Input);
    military_levy_t(&mut c, &income, &rate).amount()
}

/// The PDFO and the military levy on an income paid out as `net` in hand (an advance of a civil-law
/// fee, ПКУ пп. 168.1.2): the income is `net / (1 − pdfo_rate − levy_rate)` to the kopeck, and the
/// taxes are `round2(income × rate)` without the social tax benefit. The income taken is the one
/// nearest to the quotient, within two kopecks, for which `income − PDFO − levy = net` exactly, so
/// the taxes are those of the income that the payment shows (`net + PDFO + levy`).
pub fn grossed_up_taxes(net: Amount, pdfo_rate: Decimal, levy_rate: Decimal) -> (Amount, Amount) {
    let share = Decimal::ONE - pdfo_rate - levy_rate;
    if !net.is_positive() || share <= Decimal::ZERO {
        return (Amount::ZERO, Amount::ZERO);
    }
    let taxes = |income: Amount| {
        (
            pdfo(income, Amount::ZERO, pdfo_rate),
            military_levy(income, levy_rate),
        )
    };
    let exact = net.decimal() / share;
    let first = Amount::new(exact);
    // The candidates nearest to the quotient first.
    let mut candidates: Vec<Amount> = (-2i64..=2)
        .map(|k| Amount::new(first.decimal() + Decimal::new(k, 2)))
        .collect();
    candidates.sort_by_key(|c| (c.decimal() - exact).abs());
    let income = candidates
        .into_iter()
        .find(|c| {
            let (p, m) = taxes(*c);
            *c - p - m == net
        })
        // saturate: an open end (no «по» date) is treated as the date it is compared with
        .unwrap_or(first);
    taxes(income)
}

/// [`military_levy`] with its trace: `round2(base × rate)`.
pub fn military_levy_t(c: &mut Calc, base: &Val, rate: &Val) -> Val {
    let levy = c.mul(base, rate);
    c.money(&levy)
}

/// Base of a non-cash (additional benefit) income grossed up by the natural coefficient
/// `K = 100 / (100 − PDFO rate)` (ПКУ п. 164.5): `amount / (1 − rate)`.
pub fn natural_base(amount: Amount, pdfo_rate: Decimal) -> Amount {
    let mut c = Calc::off();
    let amount = c.amount("accrued", amount, Source::Input);
    let rate = c.rate("pdfoRate", pdfo_rate, Source::Input);
    natural_base_t(&mut c, &amount, &rate).amount()
}

/// [`natural_base`] with its trace: `round2(amount / (1 − pdfoRate))`, marked
/// [`reasons::NATURAL_COEFFICIENT`].
pub fn natural_base_t(c: &mut Calc, amount: &Val, pdfo_rate: &Val) -> Val {
    let one = c.constant("one", Decimal::ONE, Unit::Coef);
    let k = c.sub(&one, pdfo_rate);
    if k.decimal() <= Decimal::ZERO {
        return amount.clone();
    }
    let Some(grossed) = c.div(amount, &k) else {
        return amount.clone();
    };
    let grossed = c.money(&grossed);
    c.because(grossed, || {
        Reason::new(reasons::NATURAL_COEFFICIENT).param("pdfoRate", pdfo_rate)
    })
}

/// Monthly base of the unified social contribution (Закон №2464-VI, ст. 8): not lower than the
/// minimum wage for a fully worked month and not higher than the maximum base. A non-positive
/// accrued base gives zero.
pub fn esv_base(accrued: Amount, full_month: bool, min_wage: Amount, max_base: Amount) -> Amount {
    let mut c = Calc::off();
    let accrued = c.amount("accrued", accrued, Source::Input);
    let min_wage = c.amount("minWage", min_wage, Source::Input);
    let max_base = c.amount("maxBase", max_base, Source::Input);
    esv_base_t(&mut c, &accrued, full_month, &min_wage, &max_base).amount()
}

/// [`esv_base`] with its trace: `accrued`, or `minWage` with [`reasons::ESV_MIN_BASE_APPLIED`];
/// `min(…, maxBase)` with [`reasons::ESV_MAX_BASE_APPLIED`] only when the maximum cuts the base
/// (below the maximum `min` gives the base itself — the same number without a node); zero with
/// [`reasons::ESV_NO_BASE`] for nothing accrued.
pub fn esv_base_t(
    c: &mut Calc,
    accrued: &Val,
    full_month: bool,
    min_wage: &Val,
    max_base: &Val,
) -> Val {
    if !accrued.is_positive() {
        c.note(|| Reason::new(reasons::ESV_NO_BASE).param("accrued", accrued));
        return zero_t(c);
    }
    let base = if full_month && accrued.decimal() < min_wage.decimal() {
        c.because(min_wage.clone(), || {
            Reason::new(reasons::ESV_MIN_BASE_APPLIED)
                .param("accrued", accrued)
                .param("minWage", min_wage)
                .param(
                    "minAdd",
                    kernel::trace::Value::money(min_wage.amount() - accrued.amount()),
                )
        })
    } else {
        accrued.clone()
    };
    if max_base.decimal() < base.decimal() {
        let capped = c.min(&base, max_base);
        c.because(capped, || {
            Reason::new(reasons::ESV_MAX_BASE_APPLIED)
                .param("accrued", &base)
                .param("maxBase", max_base)
        })
    } else {
        base
    }
}

/// [`esv_max_base`] with the multiplier as the parameter gives it ([`Multiple`] of the minimum
/// wage).
pub fn esv_max_base_of(min_wage: Amount, multiplier: Multiple) -> Amount {
    esv_max_base(min_wage, multiplier.exact().decimal())
}

/// Maximum ESV base: `multiplier × minimum wage`.
pub fn esv_max_base(min_wage: Amount, multiplier: Decimal) -> Amount {
    let mut c = Calc::off();
    let min_wage = c.amount("minWage", min_wage, Source::Input);
    let mult = c.coef("maxBaseMult", multiplier, Source::Input);
    esv_max_base_t(&mut c, &min_wage, &mult).amount()
}

/// [`esv_max_base`] with its trace: `round2(minWage × maxBaseMult)`.
pub fn esv_max_base_t(c: &mut Calc, min_wage: &Val, multiplier: &Val) -> Val {
    let max = c.mul(min_wage, multiplier);
    c.money(&max)
}

/// Kind of the social tax benefit by the size of the benefit (ПКУ п. 169.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PspSize {
    /// 100 % (пп. 169.1.1).
    Basic,
    /// 100 % for each child under 18 for a payer with two or more children (пп. 169.1.2).
    Children,
    /// 150 % for each child (пп. «а», «б» пп. 169.1.3: single parent, child with a disability).
    Children150,
    /// 150 % (пп. «в»–«е» пп. 169.1.3).
    P150,
    /// 200 % (пп. 169.1.4).
    P200,
}

impl PspSize {
    /// Size of a benefit kind ([`PspKind`], `engine::core_catalogs::PSP_KINDS`).
    pub fn of_kind(kind: PspKind) -> Self {
        match kind {
            PspKind::Basic => PspSize::Basic,
            PspKind::Children => PspSize::Children,
            PspKind::SingleParent | PspKind::DisabledChild => PspSize::Children150,
            PspKind::Chornobyl
            | PspKind::Student
            | PspKind::Disabled12
            | PspKind::LifeScholarship
            | PspKind::CombatAbroad => PspSize::P150,
            PspKind::Pp200 => PspSize::P200,
        }
    }

    /// Size of a stored code of a benefit kind; an empty code (the kind not chosen) is the basic
    /// benefit (100 %, пп. 169.1.1), as a code off the list.
    pub fn of_code(code: &str) -> Self {
        match PspKind::parse(code) {
            Some(kind) => Self::of_kind(kind),
            None => PspSize::Basic,
        }
    }

    /// Whether the size and the limit are per child (пп. 169.1.2, «а», «б» пп. 169.1.3 ПКУ;
    /// абз. 2 пп. 169.4.1).
    pub fn per_child(self, children: i64) -> bool {
        match self {
            PspSize::Children => children >= 2,
            PspSize::Children150 => children >= 1,
            PspSize::Basic | PspSize::P150 | PspSize::P200 => false,
        }
    }
}

/// The multiples of the benefit under пп. 169.1.3 (`raised`, 150 %) and пп. 169.1.4 (`max`, 200 %)
/// of ПКУ in force on the date of the month: the norms `payroll.psp_share_raised` and
/// `payroll.psp_share_max` with the sources for a trace.
#[derive(Debug, Clone, PartialEq)]
pub struct PspCoefs {
    pub raised: Exact,
    pub raised_src: Source,
    pub max: Exact,
    pub max_src: Source,
}

impl PspCoefs {
    /// The multiple for a size of the benefit; `None` for the basic size.
    fn of(&self, size: PspSize) -> Option<(Exact, &Source)> {
        match size {
            PspSize::Children150 | PspSize::P150 => Some((self.raised, &self.raised_src)),
            PspSize::P200 => Some((self.max, &self.max_src)),
            PspSize::Basic | PspSize::Children => None,
        }
    }
}

/// The benefit and the income limit of a month (ПКУ п. 169.1, пп. 169.4.1): the base benefit is 50
/// % of the subsistence minimum (`payroll.psp_amount`), and the limit is the subsistence minimum ×
/// 1,4 rounded to 10 UAH (`payroll.psp_income_limit`). For the benefits per child (пп. 169.1.2 and
/// пп. «а», «б» пп. 169.1.3) both are multiplied by the number of children (абз. 2 пп. 169.4.1).
/// The benefit for children requires two or more children; with fewer the basic one applies.
pub fn psp_right(
    size: PspSize,
    children: i64,
    base: Amount,
    limit: Amount,
    coefs: &PspCoefs,
) -> (Amount, Amount) {
    let mut c = Calc::off();
    let base = c.amount("benefit", base, Source::Input);
    let limit = c.amount("limit", limit, Source::Input);
    let children = c.count("children", children.max(0), Source::Input);
    let (b, l) = psp_right_t(&mut c, size, &children, &base, &limit, coefs);
    (b.amount(), l.amount())
}

/// [`psp_right`] with its trace: for the kinds per child, the benefit
/// `round2(benefit × sizeCoef × children)` and the limit `round2(limit × children)`; for the kinds
/// of пп. 169.1.3, 169.1.4, the multiple ([`PspCoefs`]).
pub fn psp_right_t(
    c: &mut Calc,
    size: PspSize,
    children: &Val,
    base: &Val,
    limit: &Val,
    coefs: &PspCoefs,
) -> (Val, Val) {
    // saturate: the number of children for the social tax benefit is a whole count; a number past
    // i64 cannot come from a real card, and then no child counts
    let n = children.decimal().to_i64().unwrap_or(0);
    let per_child = size.per_child(n);
    match (coefs.of(size), size) {
        (None, PspSize::Children) if per_child => {
            let b = c.mul(base, children);
            let l = c.mul(limit, children);
            (c.money(&b), c.money(&l))
        }
        (None, _) => (base.clone(), limit.clone()),
        (Some((mult, src)), _) => {
            let k = c.coef("sizeCoef", mult.decimal(), || src.clone());
            let b = c.mul(base, &k);
            if per_child {
                let b = c.mul(&b, children);
                let l = c.mul(limit, children);
                (c.money(&b), c.money(&l))
            } else {
                (c.money(&b), limit.clone())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use rust_decimal_macros::dec;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn grossed_up_taxes_of_an_advance() {
        // The case `gph-act-advance-partial-and-storno`: 4 620,00 in hand at 18 % and 5 % gives an
        // income of 4 620 / 0,77 = 6 000,00, with PDFO 1 080,00 and levy 300,00.
        assert_eq!(
            grossed_up_taxes(a("4620"), dec!(0.18), dec!(0.05)),
            (a("1080"), a("300"))
        );
        // The gig fee of a Дія Сіті specialist, 5 % and 5 %: 9 000 / 0,9 = 10 000,00.
        assert_eq!(
            grossed_up_taxes(a("9000"), dec!(0.05), dec!(0.05)),
            (a("500"), a("500"))
        );
        // 1 000,00 / 0,77 = 1 298,701…: 1 298,70 gives PDFO 233,77 and levy 64,94, so 999,99 in
        // hand. The nearest income that gives 1 000,00 is 1 298,71 (233,77 + 64,94).
        assert_eq!(
            grossed_up_taxes(a("1000"), dec!(0.18), dec!(0.05)),
            (a("233.77"), a("64.94"))
        );
        assert_eq!(
            grossed_up_taxes(Amount::ZERO, dec!(0.18), dec!(0.05)),
            (Amount::ZERO, Amount::ZERO)
        );
    }

    #[test]
    fn diia_city_pdfo_by_parts() {
        // ПКУ пп. 170.14¹.2: salary 15 454.55 × 5 % = 772.73, sick pay 3 287.65 × 18 % = 591.78
        assert_eq!(
            pdfo_diia(
                a("3287.65"),
                a("15454.55"),
                Amount::ZERO,
                dec!(0.18),
                dec!(0.05)
            ),
            a("1364.51")
        );
        // Option (в): the PSP is split proportionally, 1 500 × 1 000 / 5 000 = 300,00 on the
        // general part and 1 200,00 on the preferential one: 18 % × 700 + 5 % × 2 800 = 126,00 +
        // 140,00 = 266,00 (taking the general part first would give 175,00).
        assert_eq!(
            pdfo_diia(a("1000"), a("4000"), a("1500"), dec!(0.18), dec!(0.05)),
            a("266.00")
        );
        // The example: 1 664 × 1 000 / 4 000 = 416,00 → 18 % × 584 + 5 % × 1 752 = 105,12 + 87,60 =
        // 192,72.
        assert_eq!(psp_on_general(a("1000"), a("3000"), a("1664")), a("416.00"));
        assert_eq!(
            pdfo_diia(a("1000"), a("3000"), a("1664"), dec!(0.18), dec!(0.05)),
            a("192.72")
        );
        // The rounding kopeck: 1 664 × 1 000 / 3 000 = 554,666… → 554,67 on the general part and
        // the rest, 1 109,33, on the preferential one, together exactly 1 664,00.
        assert_eq!(psp_on_general(a("1000"), a("2000"), a("1664")), a("554.67"));
        // The midpoint: 1 664 × 1 100 / 4 096 = 446,875 → 446,88 (half up), the rest 1 217,12 on
        // the preferential part (rounding both would give 1 664,01): 18 % × 653,12 + 5 % × 1 778,88
        // = 117,56 + 88,94 = 206,50.
        assert_eq!(psp_on_general(a("1100"), a("2996"), a("1664")), a("446.88"));
        assert_eq!(
            pdfo_diia(a("1100"), a("2996"), a("1664"), dec!(0.18), dec!(0.05)),
            a("206.50")
        );
        // There is nothing to split.
        assert_eq!(
            psp_on_general(Amount::ZERO, Amount::ZERO, a("1664")),
            Amount::ZERO
        );
        assert_eq!(
            psp_on_general(a("1000"), a("3000"), Amount::ZERO),
            Amount::ZERO
        );
        // With no preferential income, the ordinary PDFO applies.
        assert_eq!(
            pdfo_diia(a("20000"), Amount::ZERO, a("1514"), dec!(0.18), dec!(0.05)),
            pdfo(a("20000"), a("1514"), dec!(0.18))
        );
    }

    #[test]
    fn social_tax_benefit() {
        let (benefit, limit) = (a("1664"), a("4660"));
        // Income 4 660.00 = limit → benefit 1 664.00.
        assert_eq!(psp(a("4660"), true, benefit, limit), a("1664.00"));
        // 4 660.01 > limit → none
        assert_eq!(psp(a("4660.01"), true, benefit, limit), Amount::ZERO);
        // no application → none
        assert_eq!(psp(a("4000"), false, benefit, limit), Amount::ZERO);
        // Income smaller than the benefit → benefit limited by income.
        assert_eq!(psp(a("1000"), true, benefit, limit), a("1000.00"));
        assert_eq!(psp(a("-50"), true, benefit, limit), Amount::ZERO);
    }

    #[test]
    fn income_taxes() {
        // 20 000 × 18% = 3 600.00; × 5% = 1 000.00
        assert_eq!(pdfo(a("20000"), Amount::ZERO, dec!(0.18)), a("3600.00"));
        assert_eq!(military_levy(a("20000"), dec!(0.05)), a("1000.00"));
        // (4 500 − 1 664) × 18% = 2 836 × 0.18 = 510.48
        assert_eq!(pdfo(a("4500"), a("1664"), dec!(0.18)), a("510.48"));
        // 16 363.64 × 18% = 2 945.4552 → 2 945.46; × 5% = 818.182 → 818.18
        assert_eq!(pdfo(a("16363.64"), Amount::ZERO, dec!(0.18)), a("2945.46"));
        assert_eq!(military_levy(a("16363.64"), dec!(0.05)), a("818.18"));
        // Midpoint away from zero: 0.25 × 0.18 = 0.045 → 0.05.
        assert_eq!(pdfo(a("0.25"), Amount::ZERO, dec!(0.18)), a("0.05"));
        // Negative income (retro decrease): −1 000 × 18% = −180.00.
        assert_eq!(pdfo(a("-1000"), Amount::ZERO, dec!(0.18)), a("-180.00"));
    }

    #[test]
    fn natural_coefficient() {
        // K = 100 / 82 = 1.219512…: 1 000 → 1 219.51; 820 → 1 000.00
        assert_eq!(natural_base(a("1000"), dec!(0.18)), a("1219.51"));
        assert_eq!(natural_base(a("820"), dec!(0.18)), a("1000.00"));
        // PDFO of 1 000 of benefit: 1 219.51 × 18% = 219.5118 → 219.51
        assert_eq!(
            pdfo(
                natural_base(a("1000"), dec!(0.18)),
                Amount::ZERO,
                dec!(0.18)
            ),
            a("219.51")
        );
    }

    #[test]
    fn esv_base_limits() {
        let (mzp, max) = (a("8647"), esv_max_base(a("8647"), dec!(20)));
        // 20 × 8 647 = 172 940.00
        assert_eq!(max, a("172940.00"));
        // Full month below minimum → minimum wage.
        assert_eq!(esv_base(a("4000"), true, mzp, max), a("8647.00"));
        // incomplete month → actual
        assert_eq!(esv_base(a("4000"), false, mzp, max), a("4000.00"));
        // above maximum → maximum
        assert_eq!(esv_base(a("200000"), true, mzp, max), a("172940.00"));
        assert_eq!(esv_base(a("172940.01"), false, mzp, max), a("172940.00"));
        // Nothing accrued gives nothing.
        assert_eq!(esv_base(Amount::ZERO, true, mzp, max), Amount::ZERO);
        assert_eq!(esv_base(a("-10"), true, mzp, max), Amount::ZERO);
        // 8 647 × 22% = 1 902.34
        assert_eq!(a("8647").mul_dec(dec!(0.22)), a("1902.34"));
    }

    /// The reason for a refused benefit: the month's income (пп. 169.4.1) comes before the missing
    /// application (пп. 169.2.2); the reasons of the record itself stay.
    #[test]
    fn the_income_is_named_before_the_application() {
        let code = |income: &str, children: i64, refused: &'static str| {
            let mut c = Calc::on();
            let limit = c.amount("limit", a("4660"), Source::Input);
            let income = c.amount("income", a(income), Source::Input);
            let children = c.count("children", children, Source::Input);
            let limit = psp_highest_limit_t(&mut c, &children, &limit);
            psp_refusal_ordered(refused, &income, &limit)
                .code()
                .to_string()
        };
        let no_app = reasons::PSP_NO_APPLICATION;
        assert_eq!(code("20000", 0, no_app), reasons::PSP_INCOME_OVER_LIMIT);
        assert_eq!(code("4660", 0, no_app), no_app);
        assert_eq!(code("0", 0, no_app), reasons::PSP_NO_INCOME);
        // The limit per child: 4 660 × 2 = 9 320 < 10 000; 4 660 × 3 = 13 980 ≥ 12 000.
        assert_eq!(code("10000", 2, no_app), reasons::PSP_INCOME_OVER_LIMIT);
        assert_eq!(code("12000", 3, no_app), no_app);
        // One child: the limit itself (a single parent, «а» пп. 169.1.3, × 1).
        assert_eq!(code("4670", 1, no_app), reasons::PSP_INCOME_OVER_LIMIT);
        for record in [reasons::PSP_NOT_WAGE, reasons::PSP_OTHER_RECORD] {
            assert_eq!(code("20000", 0, record), record);
        }
    }

    /// The traced rules give the numbers of the plain ones, and their trees evaluate to them.
    #[test]
    fn the_traced_rules_give_their_numbers() {
        let mut c = Calc::on();
        let income = c.amount("income", a("4500"), Source::Input);
        let benefit = c.amount("benefit", a("1664"), Source::Input);
        let limit = c.amount("limit", a("4660"), Source::Input);
        let psp_v = psp_t(&mut c, &income, true, &benefit, &limit);
        let rate = c.rate("rate", dec!(0.18), Source::Input);
        let tax = pdfo_t(&mut c, &income, &psp_v, &rate);
        assert_eq!(tax.amount(), pdfo(a("4500"), a("1664"), dec!(0.18)));
        let trace = c.finish("payroll.pdfo", &tax).unwrap();
        assert_eq!(trace.eval().unwrap(), a("510.48").decimal());
        assert_eq!(
            trace.formula_text(),
            "round2((income − min(benefit, income)) × rate)"
        );
        assert!(trace.reason(reasons::PSP_APPLIED).is_some());
        // Over the limit: zero and the reason.
        let mut c = Calc::on();
        let income = c.amount("income", a("4670"), Source::Input);
        let v = psp_t(&mut c, &income, true, &benefit, &limit);
        assert!(v.is_zero());
        let trace = c.finish("payroll.psp", &v).unwrap();
        assert!(trace.reason(reasons::PSP_INCOME_OVER_LIMIT).is_some());
        // ESV: the minimum and the maximum base
        for (accrued, full, expected, reason) in [
            ("4000", true, "8647.00", Some(reasons::ESV_MIN_BASE_APPLIED)),
            ("4000", false, "4000.00", None),
            (
                "200000",
                true,
                "172940.00",
                Some(reasons::ESV_MAX_BASE_APPLIED),
            ),
            ("-10", true, "0.00", Some(reasons::ESV_NO_BASE)),
        ] {
            let mut c = Calc::on();
            let acc = c.amount("accrued", a(accrued), Source::Input);
            let mw = c.amount("minWage", a("8647"), Source::Input);
            let mult = c.coef("maxBaseMult", dec!(20), Source::Input);
            let max = esv_max_base_t(&mut c, &mw, &mult);
            let base = esv_base_t(&mut c, &acc, full, &mw, &max);
            assert_eq!(base.amount(), a(expected), "{accrued}");
            assert_eq!(
                base.amount(),
                esv_base(a(accrued), full, a("8647"), a("172940"))
            );
            let trace = c.finish("payroll.esv", &base).unwrap();
            assert!(trace.verify().is_ok());
            if let Some(r) = reason {
                assert!(trace.reason(r).is_some(), "{accrued}: {r}");
            }
        }
        // Дія Сіті: the parts of the benefit — the example of option (в)
        let mut c = Calc::on();
        let g = c.amount("general", a("1000"), Source::Input);
        let p = c.amount("preferential", a("3000"), Source::Input);
        let b = c.amount("psp", a("1664"), Source::Input);
        let r = c.rate("rate", dec!(0.18), Source::Input);
        let d = c.rate("diiaRate", dec!(0.05), Source::Input);
        let v = pdfo_diia_t(&mut c, &g, &p, &b, &r, &d);
        assert_eq!(v.amount(), a("192.72"));
        assert!(
            c.finish("payroll.pdfo_diia_city", &v)
                .unwrap()
                .verify()
                .is_ok()
        );
        // The natural coefficient: 1 000 / 0,82 = 1 219,51.
        let mut c = Calc::on();
        let x = c.amount("accrued", a("1000"), Source::Input);
        let r = c.rate("pdfoRate", dec!(0.18), Source::Input);
        let v = natural_base_t(&mut c, &x, &r);
        assert_eq!(v.amount(), a("1219.51"));
        let trace = c.finish("payroll.income_bases", &v).unwrap();
        assert!(trace.reason(reasons::NATURAL_COEFFICIENT).is_some());
    }

    /// The multiples of the law (пп. 169.1.3, 169.1.4 ПКУ: 150 % і 200 %) as the norms give them.
    fn coefs() -> PspCoefs {
        PspCoefs {
            raised: Exact::new(dec!(1.5)),
            raised_src: Source::Input,
            max: Exact::new(dec!(2)),
            max_src: Source::Input,
        }
    }

    #[test]
    fn psp_by_kind() {
        let (b, l) = (a("1664"), a("4660"));
        let k = &coefs();
        // Two children: benefit 3 328, limit 9 320.
        assert_eq!(
            psp_right(PspSize::Children, 2, b, l, k),
            (a("3328.00"), a("9320.00"))
        );
        // One child gives no right to the benefit per child, so the basic one applies.
        assert_eq!(psp_right(PspSize::Children, 1, b, l, k), (b, l));
        // 150 % is 2 496 and 200 % is 3 328; the limit is not multiplied.
        assert_eq!(psp_right(PspSize::P150, 0, b, l, k), (a("2496.00"), l));
        assert_eq!(psp_right(PspSize::P200, 0, b, l, k), (a("3328.00"), l));
        // Single mother with two children: 150 % × 2 = 4 992, limit 9 320.
        assert_eq!(
            psp_right(PspSize::Children150, 2, b, l, k),
            (a("4992.00"), a("9320.00"))
        );
        assert_eq!(PspSize::of_code("PP_200"), PspSize::P200);
        assert_eq!(PspSize::of_code(""), PspSize::Basic);
        // (9 000 − 3 328) × 18 % = 1 020.96
        assert_eq!(pdfo(a("9000"), a("3328"), dec!(0.18)), a("1020.96"));
    }
}
