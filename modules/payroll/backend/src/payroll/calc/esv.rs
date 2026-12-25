//! The ESV of a natural person in a month, by months of action (Закон № 2464-VI, ст. 7, 8): the
//! base within the minimum and the maximum, shared by the records of one person; the minimum
//! contribution of a Дія Сіті specialist (ч. 14¹ ст. 8); and the parts already charged by the
//! earlier documents of the month.

use std::collections::BTreeSet;

use engine::explain::Explain;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref};
use kernel::trace::{Calc, Reason, Source, Trace, Val};
use kernel::{KernelError, Percent};

use crate::hr::Employee;
use crate::payroll::calc::{Env, T_ACCRUALS};
use crate::payroll::domain::rules;
use crate::payroll::domain::rules::taxes::{non_negative_t, reasons, zero_t};
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::{AccrualFact, employee_action_facts};
use crate::payroll::registers::payroll_taxes::employee_esv_facts;

/// ESV of one employee for one month of action.
#[derive(Debug, Clone, PartialEq)]
pub struct EsvLine {
    pub employee: Id,
    pub action: Period,
    /// ESV-able accruals of this document for the month.
    pub base: Amount,
    /// Effective base of the month after this document (all documents, min/max applied).
    pub total_base: Amount,
    /// Increment of the effective base made by this document.
    pub base_delta: Amount,
    /// The line's ЄСВ rate (22 %, 8,41 %).
    pub rate: Percent,
    pub esv: Amount,
    /// The minimum base was applied.
    pub min_applied: bool,
    /// The maximum base was applied.
    pub max_applied: bool,
    /// ESV-able accruals of all documents for the month of action (Д1 графа 16).
    pub accrued: Amount,
    /// Addition up to the minimum wage (Д1 графа 18).
    pub min_add: Amount,
    /// The minimum contribution of a specialist of a Дія Сіті resident (ч. 14¹ ст. 8 Закону
    /// № 2464-VI) was charged.
    pub diia: bool,
    /// The trace of `esv` (only while recording is on).
    pub trace: Option<Trace>,
}

/// ESV state of one record for one month of action before a document.
#[derive(Debug, Clone, Default)]
pub(crate) struct EsvPrev {
    /// ESV-able accruals by other documents.
    pub base: Amount,
    /// Effective base charged by other documents.
    pub eff: Amount,
    pub esv: Amount,
    /// Дія Сіті preferential ESV-able accruals by other documents.
    pub pref_base: Amount,
}

impl EsvPrev {
    /// Adds the state of another record (the person's records outside a computation).
    pub fn add(&mut self, other: &EsvPrev) {
        self.base += other.base;
        self.eff += other.eff;
        self.esv += other.esv;
        self.pref_base += other.pref_base;
    }
}

/// The ESV state of a person's records that a computation does not touch: their sums and the record
/// with the largest preferential income (it sets the rate of the minimum contribution).
#[derive(Debug, Clone, Default)]
pub(crate) struct EsvFixed<'e> {
    pub sums: EsvPrev,
    pub pref_record: Option<(&'e Employee, Amount)>,
}

impl<'e> EsvFixed<'e> {
    pub fn add(&mut self, emp: &'e Employee, prev: &EsvPrev) {
        self.sums.add(prev);
        if prev.pref_base.is_positive() && self.pref_record.is_none_or(|(_, p)| prev.pref_base > p)
        {
            self.pref_record = Some((emp, prev.pref_base));
        }
    }
}

/// The previous ESV state of a record for a month of action: accruals and charges of other
/// documents (the separate accrual documents in `charged_here` are charged by this one).
pub(crate) fn esv_prev(
    env: &Env<'_>,
    employee: Ref<engine::kinds::Employee>,
    action: Period,
    bound: MomentBound,
    exclude: Option<AnyDocRef>,
    charged_here: &BTreeSet<Id>,
) -> Result<EsvPrev> {
    // Reads the accruals whose month of ESV is `action` (`AccrualFact::esv_period`) by their keys,
    // not from the employee's history. They are the accruals of month of action `action` (the kinds
    // with ESV), and those whose month of ESV is set to `action` while their month of action is
    // different. The attribute is the month of the date of their document (the payroll of the
    // month, `assign_esv_months`; a separate accrual document, `interim::month_of`), so they are
    // the movements dated in `action`.
    let esv_kinds = env.kinds.ids_where(|k| k.esv);
    let mut facts = employee_action_facts(
        env.ctx, &env.org, employee, action, &esv_kinds, bound, exclude,
    )?;
    facts.extend(
        env.month_facts(action, bound, exclude)?
            .iter()
            .filter(|f| f.employee == employee.id() && f.action != action)
            .cloned(),
    );
    let taxes = employee_esv_facts(env.ctx, &env.org, employee, action, bound, exclude)?;
    let counted = |f: &&AccrualFact| {
        f.esv_period() == action
            && !charged_here.contains(&f.recorder)
            && env.kinds.get(&f.kind).is_some_and(|k| k.esv)
    };
    Ok(EsvPrev {
        base: facts.iter().filter(counted).map(|f| f.amount).sum(),
        pref_base: facts
            .iter()
            .filter(counted)
            .filter(|f| env.kinds.get(&f.kind).is_some_and(|k| k.diia_preferential))
            .map(|f| f.amount)
            .sum(),
        eff: taxes.iter().map(|t| t.base).sum(),
        esv: taxes.iter().map(|t| t.amount).sum(),
    })
}

/// One record of a person in a month's ESV computation.
pub(crate) struct EsvPart<'e> {
    pub emp: &'e Employee,
    /// The computing document's ESV-able accruals for the month: `own + interim`.
    pub base: Amount,
    /// The part of `base` in the computing document's rows.
    pub base_own: Amount,
    /// The number of those rows.
    pub own_rows: usize,
    /// The part of `base` accrued by the separate documents the computing document charges.
    pub base_interim: Amount,
    /// The row of the computing document whose amount is the base, if the base comes from one row
    /// (an act split by months).
    pub row: Option<usize>,
    pub prev: EsvPrev,
    pub min_applies: bool,
    /// Why the minimum base does not apply (`rules::taxes::reasons::ESV_MIN_*`).
    pub min_refusal: Option<&'static str>,
    pub disabled: bool,
    /// Дія Сіті preferential part of `base`.
    pub pref_base: Amount,
}

impl EsvPart<'_> {
    /// `prev.base + base` as a trace value: the document's rows, the separate documents charged
    /// here and the accruals of other documents for the month of action.
    fn accrued_t(&self, c: &mut Calc, action: Period) -> Val {
        let emp = self.emp.id;
        let own = match self.row {
            Some(k) => c.amount("base", self.base_own, || {
                Source::field(format!("{T_ACCRUALS}/{k}/amount"))
            }),
            None => c.amount("base", self.base_own, || {
                Source::rows(T_ACCRUALS, self.own_rows)
                    .filter("employee", emp)
                    .filter("esvPeriod", action)
            }),
        };
        let mut terms = vec![own];
        if !self.base_interim.is_zero() {
            terms.push(c.amount("interimBase", self.base_interim, || {
                Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                    .filter("employee", emp)
                    .filter("esvPeriod", action)
            }));
        }
        if !self.prev.base.is_zero() {
            terms.push(c.amount("prevBase", self.prev.base, || {
                Source::register(crate::payroll::registers::payroll_accruals::ACCRUALS)
                    .filter("employee", emp)
                    .filter("esvPeriod", action)
            }));
        }
        if terms.len() == 1 {
            terms.remove(0)
        } else {
            c.sum(&terms)
        }
    }

    /// The ESV that other documents charged on the record for the month.
    fn prev_esv_t(&self, c: &mut Calc, action: Period) -> Val {
        let emp = self.emp.id;
        c.amount("prevEsv", self.prev.esv, || {
            Source::register(crate::payroll::registers::payroll_taxes::TAXES)
                .filter("employee", emp)
                .filter("tax", "esv")
                .filter("actionPeriod", action)
        })
    }

    /// The ESV rate of the record.
    fn rate_t(&self, c: &mut Calc, rates: &Rates) -> Val {
        let rate = rates.esv_rate_t(c, "rate", self.disabled);
        if self.disabled {
            c.because(rate, reasons::ESV_DISABLED_RATE)
        } else {
            rate
        }
    }
}

/// An operand for the ESV of a person's other records, which a computation does not touch.
fn other_records_t(
    c: &mut Calc,
    code: &'static str,
    v: Amount,
    emp: &Employee,
    action: Period,
) -> Val {
    let person = emp.person_key();
    c.amount(code, v, || {
        Source::register(crate::payroll::registers::payroll_taxes::TAXES)
            .filter("person", person)
            .filter("tax", "esv")
            .filter("actionPeriod", action)
    })
}

/// The values [`person_month_t`] computes for one record: the effective base and the ESV.
struct LineVals {
    eff: Val,
    esv: Val,
}

/// Runs [`esv_person_month`] as one calculation and returns the values of every record.
fn person_month_t(
    c: &mut Calc,
    parts: &[EsvPart<'_>],
    action: Period,
    rates: &Rates,
    fixed_eff: Amount,
    fixed_base: Amount,
) -> Vec<LineVals> {
    let accrued: Vec<Val> = parts.iter().map(|x| x.accrued_t(c, action)).collect();
    let total = if accrued.len() == 1 {
        accrued[0].clone()
    } else {
        c.sum(&accrued)
    };
    let min_applies = parts.iter().any(|x| x.min_applies);
    let max_base = rates.max_base_t(c);
    let fixed = (!fixed_eff.is_zero())
        .then(|| other_records_t(c, "otherRecordsBase", fixed_eff, parts[0].emp, action));
    let max = match &fixed {
        Some(f) => {
            let left = c.sub(&max_base, f);
            non_negative_t(c, &left)
        }
        None => max_base.clone(),
    };
    let min_wage = rates.min_wage_t(c, "minWage");
    let eff_total = if min_applies
        && fixed_base.is_positive()
        && crate::payroll::documents::gph_act::decisions::GPH_IN_PERSON_MINIMUM
    {
        // Takes the minimum for the person's month minus what the other records already carry, but
        // never less than the own accruals, capped at the maximum.
        let other = other_records_t(c, "otherRecordsAccrued", fixed_base, parts[0].emp, action);
        let person = c.add(&total, &other);
        let all = rules::esv_base_t(c, &person, true, &min_wage, &max_base);
        let all = match &fixed {
            Some(f) => c.sub(&all, f),
            None => all,
        };
        let own = non_negative_t(c, &total);
        let own = c.min(&own, &max);
        let eff = c.max(&all, &own);
        let eff = c.min(&eff, &max);
        c.because(eff, reasons::ESV_IN_PERSON_MINIMUM)
    } else {
        if !min_applies
            && total.is_positive()
            && total.decimal() < min_wage.decimal()
            && let Some(code) = parts.iter().find_map(|x| x.min_refusal)
        {
            c.note(|| {
                Reason::new(code)
                    .param("accrued", &total)
                    .param("minWage", &min_wage)
            });
        }
        rules::esv_base_t(c, &total, min_applies, &min_wage, &max)
    };
    let effs: Vec<Val> = if parts.len() == 1 {
        // One record: `a⁺ + (eff − a⁺)` and the allocation of `eff` by one weight are `eff`.
        vec![eff_total]
    } else if eff_total.decimal() >= total.decimal() {
        let mut e: Vec<Val> = accrued.iter().map(|a| non_negative_t(c, a)).collect();
        let sum = c.sum(&e);
        let add = c.sub(&eff_total, &sum);
        // saturate: if no part of the employee is under the minimum ESV base, the top-up to the
        // base goes to the first part.
        let main = parts.iter().position(|x| x.min_applies).unwrap_or(0);
        e[main] = c.add(&e[main], &add);
        e
    } else {
        let weights: Vec<Val> = accrued.iter().map(|a| non_negative_t(c, a)).collect();
        match c.allocate(&eff_total, &weights) {
            Ok(shares) => shares,
            // No positive accrual to share by: the base goes to the first record.
            Err(KernelError::ZeroWeights) => {
                let zero = zero_t(c);
                let mut out = vec![zero; parts.len()];
                out[0] = eff_total;
                out
            }
            Err(e) => rules::overflow(&e),
        }
    };
    parts
        .iter()
        .zip(effs)
        .map(|(x, eff)| {
            let rate = x.rate_t(c, rates);
            let contribution = c.mul(&eff, &rate);
            let contribution = c.money(&contribution);
            let prev = x.prev_esv_t(c, action);
            let esv = c.sub_nonzero(&contribution, &prev);
            LineVals { eff, esv }
        })
        .collect()
}

/// ESV of one person's records for one month of action. The person has one maximum base. The
/// minimum base applies to the total when the main record qualifies (the top-up goes to the main
/// record), and the effective base is spread over the records by their accruals. `fixed_eff` is the
/// effective base charged for the person's records that the computation does not touch.
///
/// `fixed_base` is the ESV-able accruals of those other records (a civil-law fee of the same
/// person). The minimum base is checked on the person's whole base of the month, wages and fee
/// together (ч. 5 ст. 8 абз. 2, п. 1 ч. 1 ст. 7 Закону № 2464-VI;
/// [`crate::payroll::documents::gph_act::decisions:: GPH_IN_PERSON_MINIMUM`]), so a fee already
/// charged reduces the top-up to the minimum.
///
/// While recording of `ex` is on, every line gets the trace of its `esv` under `rule`
/// (`payroll.esv`, `payroll.gph_fee`). The person is calculated once per line, so each trace has
/// the whole calculation (the contribution on the month's base minus what other documents charged).
pub(crate) fn esv_person_month(
    parts: &[EsvPart<'_>],
    action: Period,
    rates: &Rates,
    fixed_eff: Amount,
    fixed_base: Amount,
    ex: Explain<'_>,
    rule: &'static str,
) -> Vec<EsvLine> {
    let line = |i: usize, vals: &LineVals| -> EsvLine {
        let x = &parts[i];
        let accrued = x.prev.base + x.base;
        let eff = vals.eff.amount();
        let min_add = (eff - accrued.max_of(Amount::ZERO)).max_of(Amount::ZERO);
        EsvLine {
            employee: x.emp.id,
            action,
            base: x.base,
            total_base: eff,
            base_delta: eff - x.prev.eff,
            rate: rates.esv_percent_for(x.disabled),
            esv: vals.esv.amount(),
            min_applied: accrued.is_positive() && min_add.is_positive(),
            max_applied: eff < accrued,
            accrued,
            min_add,
            diia: false,
            trace: None,
        }
    };
    if !ex.is_on() {
        let mut c = Calc::off();
        let vals = person_month_t(&mut c, parts, action, rates, fixed_eff, fixed_base);
        return vals.iter().enumerate().map(|(i, v)| line(i, v)).collect();
    }
    (0..parts.len())
        .map(|i| {
            let mut c = ex.calc();
            let mut vals = person_month_t(&mut c, parts, action, rates, fixed_eff, fixed_base);
            let v = vals.swap_remove(i);
            let mut out = line(i, &v);
            out.trace = c.finish(rule, &v.esv);
            out
        })
        .collect()
}

/// ESV of one person's records at a Дія Сіті resident for one month of action in which the person
/// has preferential income (wages, gig fee). It is the minimum contribution `min_wage × esv_rate`
/// regardless of the amount of income (ч. 14¹ ст. 8 Закону № 2464-VI; п. 5 ч. 1 ст. 1 — мінімальний
/// страховий внесок), one per person and month, plus the ordinary ESV on the other ESV-able income
/// of the month (sick pay). That other income is capped at the maximum base less the МЗП of the
/// minimum contribution (Д1 графа 17 of the minimum row is the МЗП). The amount due is for the
/// whole person: the records of the computation (`parts`) and the person's other records charged by
/// other documents (`fixed`), so the result does not depend on the posting order. The computation's
/// charge goes to the record with the largest preferential income. `None` when the person has no
/// preferential income in the month (the ordinary rules apply).
///
/// The minimum is due for every insured person, including a combined job and a month of hiring or
/// dismissal (п. 1 ч. 14¹ ст. 8 has no exceptions). A month with sick pay only has no minimum (п. 1
/// ч. 14¹ ties it to «нарахованої … заробітної плати»).
///
/// There is one minimum contribution per [`crate::payroll::queries::diia::EsvPool`] (wages and gig
/// fee separately, [`crate::payroll::domain::diia_decisions::SEPARATE_GIG_MINIMUM`]): `parts` and
/// `fixed` are the records of one pool, and `cross_eff` is the effective base charged for the
/// person's records in the other pool (it only narrows the maximum base of the other income).
///
/// While recording of `ex` is on, the line of the record that gets the charge has the trace of the
/// rule `payroll.esv_diia_city`.
pub(crate) fn diia_esv_person_month(
    parts: &[EsvPart<'_>],
    action: Period,
    rates: &Rates,
    fixed: &EsvFixed<'_>,
    cross_eff: Amount,
    ex: Explain<'_>,
) -> Option<Vec<EsvLine>> {
    let accrued: Vec<Amount> = parts.iter().map(|x| x.prev.base + x.base).collect();
    let pref: Vec<Amount> = parts
        .iter()
        .map(|x| x.prev.pref_base + x.pref_base)
        .collect();
    let pref_total = pref.iter().copied().sum::<Amount>() + fixed.sums.pref_base;
    if !pref_total.is_positive() || parts.is_empty() {
        return None;
    }
    let main = (0..parts.len()).max_by_key(|i| (pref[*i], std::cmp::Reverse(*i)))?;
    let disabled = parts[main].disabled;
    // The rate of the minimum contribution follows the record of the preferential income.
    let pref_emp = match fixed.pref_record {
        Some((emp, p)) if p > pref[main] => emp,
        _ => parts[main].emp,
    };
    let min_rate = crate::payroll::queries::diia::min_contribution_rate(rates, pref_emp, disabled);
    let main_pref = pref[main].is_positive();
    // Computes the main record's charge in one calculation (its trace).
    let mut c = ex.calc();
    let min_wage = rates.min_wage_t(&mut c, "minWage");
    let rate_src = if min_rate == rates.esv_rate {
        rates.src.esv_rate.clone()
    } else {
        rates.src.esv_rate_disabled.clone()
    };
    let min_rate_v = c.rate("minRate", min_rate.fraction(), || rate_src);
    let minimum = c.mul(&min_wage, &min_rate_v);
    let minimum = c.money(&minimum);
    let minimum = c.because(minimum, || {
        Reason::new(reasons::ESV_DIIA_MIN_CONTRIBUTION)
            .param("minWage", &min_wage)
            .param("preferential", kernel::trace::Value::money(pref_total))
    });
    // The person's other ESV-able income for the month: `Σ (accrued − preferential)⁺`.
    let mut terms: Vec<Val> = Vec::new();
    for (i, x) in parts.iter().enumerate() {
        let a = x.accrued_t(&mut c, action);
        let emp = x.emp.id;
        let p = c.amount("preferential", pref[i], || {
            Source::rows(T_ACCRUALS, x.own_rows)
                .filter("employee", emp)
                .filter("esvPeriod", action)
        });
        let d = c.sub_nonzero(&a, &p);
        terms.push(non_negative_t(&mut c, &d));
    }
    let fixed_other = (fixed.sums.base - fixed.sums.pref_base).max_of(Amount::ZERO);
    if !fixed_other.is_zero() {
        terms.push(other_records_t(
            &mut c,
            "otherRecordsAccrued",
            fixed_other,
            parts[0].emp,
            action,
        ));
    }
    let other = if terms.len() == 1 {
        terms.remove(0)
    } else {
        c.sum(&terms)
    };
    let max_base = rates.max_base_t(&mut c);
    let cap = c.sub(&max_base, &min_wage);
    let cap = if cross_eff.is_zero() {
        cap
    } else {
        let cross = other_records_t(&mut c, "otherPoolBase", cross_eff, parts[0].emp, action);
        c.sub(&cap, &cross)
    };
    let cap = non_negative_t(&mut c, &cap);
    let other_base = c.min(&other, &cap);
    let rate = rates.esv_rate_t(&mut c, "rate", disabled);
    let on_other = c.mul(&other_base, &rate);
    let on_other = c.money(&on_other);
    let due = c.add(&minimum, &on_other);
    let eff_total = rates.min_wage + other_base.amount();
    let others_eff: Amount = parts
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != main)
        .map(|(_, x)| x.prev.eff)
        .sum();
    let others_esv: Amount = fixed.sums.esv
        + parts
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != main)
            .map(|(_, x)| x.prev.esv)
            .sum::<Amount>();
    let charged = other_records_t(&mut c, "otherRecordsEsv", others_esv, parts[0].emp, action);
    let main_esv = c.sub_nonzero(&due, &charged);
    let prev = parts[main].prev_esv_t(&mut c, action);
    let main_esv = c.sub_nonzero(&main_esv, &prev);
    let mut trace = c.finish(crate::payroll::explain::taxes::ESV_DIIA_CITY, &main_esv);
    Some(
        parts
            .iter()
            .enumerate()
            .map(|(i, x)| {
                let (eff, esv) = if i == main {
                    (eff_total - fixed.sums.eff - others_eff, main_esv.amount())
                } else {
                    (x.prev.eff, Amount::ZERO)
                };
                EsvLine {
                    employee: x.emp.id,
                    action,
                    base: x.base,
                    total_base: eff,
                    base_delta: eff - x.prev.eff,
                    rate: if i == main && main_pref {
                        min_rate
                    } else {
                        rates.esv_percent_for(x.disabled)
                    },
                    esv,
                    min_applied: false,
                    max_applied: false,
                    accrued: accrued[i],
                    min_add: if i == main {
                        (eff - accrued[i].max_of(Amount::ZERO)).max_of(Amount::ZERO)
                    } else {
                        Amount::ZERO
                    },
                    diia: i == main && main_pref,
                    trace: if i == main { trace.take() } else { None },
                }
            })
            .collect(),
    )
}
