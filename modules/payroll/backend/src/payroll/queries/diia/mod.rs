//! Payroll of a Дія Сіті resident.
//!
//! * A specialist of a resident (ПКУ пп. 14.1.283) is an employee under a labour contract (main job
//!   or a combined one) or a gig specialist of the resident ([`is_specialist`]). A civil-law
//!   contractor (ЦПХ) is not a specialist.
//! * From the month **after** the month of acquiring the status (ПКУ пп. 170.14¹.2, Закон № 4113-IX
//!   — unverified) a specialist's preferential income
//!   ([`crate::payroll::model::catalogs::accrual_kind::AccrualKind::diia_preferential`]: wages of
//!   the wage fund and the gig fee) is taxed by PDFO at `payroll.diia_pdfo_rate` (5 %, п. 167.2)
//!   instead of 18 %. The military levy stays 5 % (п. 16¹ підрозд. 10 розд. XX). [`month_regime`]
//!   gives the regime of a month, and [`crate::payroll::model::rates::Rates::with_diia`] its rates.
//! * In a month with preferential income, a specialist's ESV is the minimum contribution
//!   `min_wage × esv_rate`, whatever the amount (ч. 14¹ ст. 8 Закону № 2464-VI;
//!   [`crate::payroll::calc::esv::diia_esv_person_month`]). The other ESV-able income (sick pay)
//!   follows the ordinary rules.
//! * The closing step `payroll.diia_city_check` computes the register
//!   `payroll.diia_city_compliance`. Its order is 28: it posts the ESV surcharge to 23 / 91 too, so
//!   it runs before the cost calculation (32–40). It checks Закон № 1667-IX ст. 5 ч. 1 п. 2, 3 (the
//!   average monthly pay of the specialists is at least the equivalent of 1 200 €, and there are at
//!   least 9 specialists), with the transition period of пп. 170.14¹.6. For a month that does not
//!   comply, it accrues the PDFO difference (18 % − 5 %) by itself (пп. 170.14¹.5): Дт 949 Кт 641.
//!   It also warns about the annual limit of 240 000 € (пп. 170.14¹.3), which the report
//!   `payroll.diia_city_limit` shows.
//! * The average pay is assessed by the accruals of the month (`decisions::AVG_PAY_RULE`), and the
//!   number of specialists is the daily average. The surcharge is charged after the social tax
//!   benefit. Only a status under ч. 3 ст. 5 Закону № 1667-IX has a transition period, and it ends
//!   with the surcharges of its last three months. A resident of Дефенс Сіті has no preferential
//!   rates (Закон № 4577-IX).
//!
//! * The accepted method: sick pay is taxed at 18 %. The minimum contribution of an employee with a
//!   disability is 8,41 % × МЗП. The minimum contribution is due for every person, a combined job
//!   and a month of hiring included, but not for a month with sick pay only. There are no
//!   preferential rates in the month of losing the status. The social tax benefit is split
//!   proportionally between the parts at 5 % and 18 %, and the surcharge is charged after the
//!   benefit.
//!
//! Where the law leaves a choice of method, the accepted methods and the provisional ones are the
//! constants of [`decisions`] and the flags of the accrual kinds. Nothing else in the code depends
//! on them.

pub mod annual;
pub mod compliance;
pub mod limit;
#[cfg(test)]
mod number_texts;
pub mod preview;
pub mod qualified;
pub mod surcharge;

use std::collections::{BTreeMap, HashMap};

use crate::payroll::model::norms as keys;
use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::typed::AnyDocRef;
use kernel::{CurAmount, Currency, Percent};

use crate::hr::{Employee, EmploymentType};
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::accrual_moves;

/// Legislation norms (`engine::norms::keys`): the codes of the keys that the payroll rates read by
/// code. The limit and the threshold in euro are read through their typed keys
/// (`keys::DIIA_PDFO_LIMIT_EUR`, `keys::DIIA_MIN_AVG_PAY_EUR`, each a [`CurAmount`] in euro).
pub const PDFO_RATE_NORM: &str = keys::DIIA_PDFO_RATE.code();
pub const MIN_SPECIALISTS_NORM: &str = keys::DIIA_MIN_SPECIALISTS.code();
/// Currency of the requirements and the limit (НБУ rate of the register `exchange_rate`).
pub const EUR: Currency = Currency::EUR;
/// Note of an ESV line with the minimum contribution of a specialist.
pub const ESV_NOTE: &str =
    "Резидент Дія Сіті: мінімальний страховий внесок (ч. 14¹ ст. 8 Закону № 2464-VI)";

/// Whether an employee record is a specialist of a resident (ПКУ пп. 14.1.283): a labour
/// contract (main job, combined job) or a gig contract; not a civil-law contract.
pub fn is_specialist(emp: &Employee) -> bool {
    emp.employment != EmploymentType::Gph
}

/// Whether an employee record is a gig specialist of a resident (a gig contract, ПКУ пп.
/// 14.1.283).
pub fn is_gig(emp: &Employee) -> bool {
    emp.employment == EmploymentType::Gig
}

/// A group of a person's records that share one minimum contribution in a month
/// ([`crate::payroll::domain::diia_decisions::SEPARATE_GIG_MINIMUM`]): the wages (labour contracts,
/// and the civil-law contracts whose ordinary ESV is added to them) and the gig fee.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EsvPool {
    Wage,
    Gig,
}

/// The pool of a record ([`EsvPool`]).
pub fn esv_pool(emp: &Employee) -> EsvPool {
    if crate::payroll::domain::diia_decisions::SEPARATE_GIG_MINIMUM
        && emp.employment == EmploymentType::Gig
    {
        EsvPool::Gig
    } else {
        EsvPool::Wage
    }
}

/// Where a month stands relative to the transition period of a resident that acquired the status
/// under ч. 3 ст. 5 Закону № 1667-IX: the year of acquiring it and the next one (ПКУ пп. 170.14¹.6,
/// абз. 4 ч. 14¹ ст. 8 Закону № 2464-VI). A resident under ч. 1 ст. 5 has no transition period.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transition {
    /// Not in the transition period, and not the first month after it.
    Outside,
    /// In the transition period: the requirement of 9 specialists has no consequences in the
    /// month.
    During,
    /// The last month of the transition period (December of the year after acquiring the status).
    /// It belongs to the period, and the closing warns about those of the period's last three
    /// months that did not meet the requirement of 9 specialists.
    LastMonth,
    /// The first month after the transition period (January of the second year after acquiring the
    /// status). If in it the resident «продовжує не відповідати» the requirement of 9 specialists,
    /// the closing adds the surcharges for those of the last three months of the transition period
    /// that did not meet it (абз. 2 пп. 170.14¹.6 ПКУ, абз. 5 ч. 14¹ ст. 8 Закону № 2464-VI). The
    /// state is checked in January, so the entries are dated in January. If January already has 9
    /// specialists, there is no surcharge.
    FirstAfter,
}

impl Transition {
    /// The month is in the transition period (its last month too).
    pub fn within(self) -> bool {
        matches!(self, Transition::During | Transition::LastMonth)
    }
}

/// The Дія Сіті regime of an organization in a month.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiiaMonth {
    /// Date of the entry in the register of residents.
    pub status_date: NaiveDate,
    /// The month is later than the month of acquiring the status, and the resident is not excluded
    /// by `defence_city`: the preferential rates apply (ПКУ пп. 170.14¹.2). In the month of
    /// acquiring the status, 18 % and the ordinary ESV apply.
    pub preferential: bool,
    /// Where the month stands relative to the transition period of a resident that acquired the
    /// status under ч. 3 ст. 5 Закону № 1667-IX ([`Transition`]).
    pub transition: Transition,
    /// The resident is also a resident of Дефенс Сіті and the exclusion of Закон № 4577-IX is in
    /// force in the month (`payroll.diia_defence_city_exclusion`): no preferential rates.
    pub defence_city: bool,
}

/// The regime of month `p`, or `None` if the organization is not a resident on the last day of the
/// month. In the month of losing the status there are no preferential rates for the whole month,
/// including an advance taxed at 5 % before the register entry: ч. 14¹ ст. 8 Закону № 2464-VI and
/// пп. 170.14¹.2, 170.14¹.5 ПКУ speak of a resident that complied «у календарному місяці». Only the
/// profit tax keeps the special conditions until the end of the quarter (пп. 137.10.8 «б»).
pub fn month_regime(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Option<DiiaMonth>> {
    let Some(status) = ctx.tax_regime(org, p.last_day())?.diia_city else {
        return Ok(None);
    };
    let status_date = status.since;
    // ч. 3 ст. 5 Закону № 1667-IX: the transition period lasts as many calendar years after the
    // year of acquiring the status as the norm in force on that date says. The last year of the
    // period and the first one after it follow from this.
    let last_year = match keys::DIIA_STARTUP_TRANSITION_YEARS.on(ctx, status_date)? {
        Some(years) if status.startup => {
            let years = i32::try_from(years).map_err(|_| {
                Error::business(format!(
                    "Норма «{}»: забагато років ({years})",
                    keys::DIIA_STARTUP_TRANSITION_YEARS.code()
                ))
            })?;
            Some(status_date.year() + years)
        }
        Some(_) | None => None,
    };
    let transition = last_year.is_some_and(|last| p.year() <= last);
    // Закон № 4577-IX: the words «(крім резидента Дія Сіті, який одночасно має статус резидента
    // Дефенс Сіті)» in пп. 170.14¹.2 ПКУ and ч. 14¹ ст. 8 Закону № 2464-VI apply from the day the
    // law is in force (the norm switch is read on the last day of the month).
    let excluded =
        status.defence_city && keys::DIIA_DEFENCE_CITY_EXCLUSION.in_force(ctx, p.last_day())?;
    Ok(Some(DiiaMonth {
        status_date,
        preferential: p > Period::of(status_date) && !excluded,
        transition: if transition && p.month() == 12 && last_year == Some(p.year()) {
            Transition::LastMonth
        } else if transition {
            Transition::During
        } else if last_year.is_some_and(|last| p.month() == 1 && p.year() == last + 1) && !excluded
        {
            Transition::FirstAfter
        } else {
            Transition::Outside
        },
        defence_city: excluded,
    }))
}

/// The preferential PDFO rate of month `p` (`payroll.diia_pdfo_rate`) when the regime applies.
pub fn preferential_rate(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    p: Period,
) -> Result<Option<Percent>> {
    match month_regime(ctx, org, p)? {
        // A status before 01.01.2022 is impossible: the norm is not in force.
        Some(m) if m.preferential => Ok(Some(
            keys::DIIA_PDFO_RATE
                .on(ctx, p.first_day())?
                .ok_or_else(|| Error::business(keys::DIIA_BEFORE_2022))?,
        )),
        _ => Ok(None),
    }
}

/// The rate of a specialist's minimum contribution. For an employee with a disability under a
/// labour contract it is `payroll.esv_rate_disabled` (8,41 %: the minimum contribution of п. 5 ч. 1
/// ст. 1 Закону № 2464-VI is МЗП × the rate of the payer, ч. 13 ст. 8; Д1 code 2). For a gig
/// specialist with a disability and for everybody else it is `esv_rate` (22 %; for the gig
/// specialist see Порядок № 4, дод. 1 у ред. № 243, код 82). The rates are dated parameters
/// (`engine/src/norms.rs`).
pub fn min_contribution_rate(rates: &Rates, emp: &Employee, disabled: bool) -> Percent {
    if disabled && emp.employment != EmploymentType::Gig {
        rates.esv_rate_disabled
    } else {
        rates.esv_rate
    }
}

/// The preferential specialist income of one person, over all of the person's records.
#[derive(Debug, Clone, PartialEq)]
pub struct PersonPay {
    /// The first record of the person found (for links and names).
    pub employee: Id,
    pub name: String,
    pub amount: Amount,
}

/// The preferential PDFO-taxed income of the specialists recorded in months that satisfy `months`,
/// by person. The month is that of the accrual document, i.e. the month the PDFO was withheld at 5
/// %. `extra` holds the rows of a document that is not yet in the registers (`exclude`).
pub(crate) fn preferential_pay(
    ctx: &dyn PostingReads,
    org: &Id,
    through: NaiveDate,
    exclude: Option<AnyDocRef>,
    extra: &[(Id, Amount)],
    months: &mut dyn FnMut(Period) -> Result<bool>,
) -> Result<BTreeMap<String, PersonPay>> {
    let kinds = Kinds::load(ctx)?;
    let employees: HashMap<Id, Employee> = Employee::list(ctx, org)?
        .into_iter()
        .map(|e| (e.id, e))
        .collect();
    let mut out: BTreeMap<String, PersonPay> = BTreeMap::new();
    let mut add = |emp: &Employee, amount: Amount| {
        out.entry(emp.person_key())
            .or_insert_with(|| PersonPay {
                employee: emp.id,
                name: emp.name.clone(),
                amount: Amount::ZERO,
            })
            .amount += amount;
    };
    for f in accrual_moves(ctx, org, None, MomentBound::end_of_day(through), exclude)? {
        if !kinds
            .get(&f.kind)
            .is_some_and(|k| k.diia_preferential && k.pdfo)
        {
            continue;
        }
        let Some(emp) = employees.get(&f.employee).filter(|e| is_specialist(e)) else {
            continue;
        };
        if months(Period::of(f.moment.date))? {
            add(emp, f.amount);
        }
    }
    for (employee, amount) in extra {
        if let Some(emp) = employees.get(employee).filter(|e| is_specialist(e)) {
            add(emp, *amount);
        }
    }
    out.retain(|_, p| !p.amount.is_zero());
    Ok(out)
}

/// A whole number of euro with thousands separated by no-break spaces (240 000), as
/// [`fmt_amount`]: the limit and the threshold of the regime.
pub(crate) fn group(a: CurAmount) -> String {
    let s = a.amount().decimal().trunc().normalize().to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push('\u{a0}');
        }
        out.push(ch);
    }
    out
}

/// Seeder: the expense item of the surcharge (949).
pub fn seed_items(ctx: &mut WriteCtx<'_>) -> Result<()> {
    engine::seeding::ensure_catalog_item(
        ctx,
        "expense_item",
        crate::payroll::domain::diia_decisions::SURCHARGE_EXPENSE_ITEM,
        "Донарахування ПДФО спеціалістів Дія Сіті (пп. 170.14¹.5 ПКУ)",
        json!({"account": crate::payroll::domain::diia_decisions::SURCHARGE_EXPENSE_ACCOUNT, "kind": "OTHER"}),
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_are_grouped() {
        let eur = |n: i64| CurAmount::new(Amount::from_int(n), Currency::EUR);
        assert_eq!(group(eur(240000)), "240\u{a0}000");
        assert_eq!(group(eur(1200)), "1\u{a0}200");
        assert_eq!(group(eur(9)), "9");
    }
}
