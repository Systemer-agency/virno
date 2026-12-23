//! The bounds of a person's ESV base in a month of action (template Т4 `Bounded`):
//!
//! * `payroll.esv_base_max`: a person's base over **all** documents and records of the organization
//!   for a month of action is at most the maximum base: the month's minimum wage ×
//!   `esv_max_base_mult` (Закон № 2464-VI ст. 1 ч. 1 п. 4: 15 МЗП; for 2025 and 2026 the laws on
//!   the State Budget, № 4059-IX and № 4695-IX, set the size to 20 МЗП, a dated norm). Retroactive
//!   accruals and vacation pay of later months are bases of their months of action (ст. 7), so the
//!   key is (person, month of action); the bound of a key is the template's multiplier on its month
//!   (`Bound::at_key`: МЗП × кратність of the month of action). `In·Bug`: the calculation keeps the
//!   bound.
//! * `payroll.esv_minimum`: for a fully worked month at the main place of work the base is at least
//!   the minimum wage (ст. 8 ч. 5 абз. 2; the exceptions of абз. 3–4 and ч. 13: not the main place,
//!   non-fixed working hours, a person with a disability, an exempted record, a month not worked in
//!   full; Інструкція № 449 розд. III п. 2 пп. 6 **(unverified)**; the exceptions are those of the
//!   calculation, [`crate::payroll::calc::taxes::esv_minimum_applies`]). A month without ESV-able
//!   accruals has no base (the calculation adds nothing). `Cl·Warn`: the months with a posted
//!   monthly payroll; the step «Перевірка зарплати» asks the registry.
//!
//! The key of a breach is the person (by their first record in the organization) and the month.

use std::collections::{BTreeMap, HashMap};

use engine::invariants::templates::bounded::{Key, Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, Factor};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::hr::PersonInfo;
use crate::hr::Timeline;
use crate::payroll::calc::Env;
use crate::payroll::registers::payroll_accruals::accrual_moves;
use crate::payroll::registers::payroll_taxes::{TAXES, tax, tax_facts};
use crate::payroll::rules::{SINCE, accrued_months, far_future, in_area};

/// Code of `payroll.esv_base_max`.
pub const ESV_BASE_MAX_CODE: &str = "payroll.esv_base_max";
/// Code of `payroll.esv_minimum`.
pub const ESV_MINIMUM_CODE: &str = "payroll.esv_minimum";

fn area_of<'a>(scope: &'a Scope<'a>) -> Option<(&'a Id, &'a engine::Area)> {
    match scope {
        Scope::Moment { org, area, .. } => Some((org, area)),
        Scope::Document { .. } => None,
    }
}

/// An organization's records by person key, and for each person the record that names them (the
/// main one, otherwise the first).
fn persons(ctx: &CheckCtx<'_>, org: &Id) -> Result<(HashMap<Id, String>, HashMap<String, Id>)> {
    let mut of: HashMap<Id, String> = HashMap::new();
    let mut named: HashMap<String, (bool, Id)> = HashMap::new();
    for e in Employee::list(&ctx.read, org)? {
        let key = e.person_key();
        of.insert(e.id, key.clone());
        let main = e.is_main();
        match named.get(&key) {
            Some((true, _)) => {}
            Some((false, _)) if !main => {}
            _ => {
                named.insert(key, (main, e.id));
            }
        }
    }
    Ok((of, named.into_iter().map(|(k, (_, id))| (k, id)).collect()))
}

fn key(employee: &Id, month: Period) -> Key {
    vec![employee.to_string(), month.to_string()]
}

/// The ESV base (`payroll.taxes`, tax `esv`, resource `base`: the effective base) of every
/// person by month of action in the area, at the moment of the check.
fn esv_base_by_person_month(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
) -> Result<BTreeMap<Key, Decimal>> {
    let Some((org, area)) = area_of(scope) else {
        return Ok(BTreeMap::new());
    };
    let (of, named) = persons(ctx, org)?;
    let bound = area.to.map_or_else(far_future, MomentBound::end_of_day);
    let mut out: BTreeMap<Key, Decimal> = BTreeMap::new();
    for t in tax_facts(&ctx.read, org, None, bound, None)? {
        if t.tax != tax::ESV || !in_area(area, t.action) {
            continue;
        }
        let person = of.get(&t.employee).and_then(|k| named.get(k)).copied();
        // saturate: a person with no separately named record: the employee of the record
        let who = person.unwrap_or(t.employee);
        *out.entry(key(&who, t.action)).or_default() += t.base.decimal();
    }
    Ok(out)
}

/// Yields 1 for every person whose main record takes the minimum, in a month with a posted monthly
/// payroll and ESV-able accruals: the bound is the minimum wage of the key's month (the template's
/// multiplier on the month of action).
fn esv_minimum_by_person_month(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
) -> Result<BTreeMap<Key, Decimal>> {
    let Some((org, area)) = area_of(scope) else {
        return Ok(BTreeMap::new());
    };
    let months = accrued_months(ctx, org, area)?;
    if months.is_empty() {
        return Ok(BTreeMap::new());
    }
    let env = Env::load(&ctx.read, *org)?;
    let (_, named) = persons(ctx, org)?;
    let facts = accrual_moves(&ctx.read, org, None, far_future(), None)?;
    let mut out = BTreeMap::new();
    for month in months {
        for records in env.persons.values() {
            let Some(main) = records.iter().find(|e| e.is_main()) else {
                continue;
            };
            let accrued: Amount = facts
                .iter()
                .filter(|f| records.iter().any(|e| e.id == f.employee))
                .filter(|f| f.esv_period() == month)
                .filter(|f| env.kinds.get(&f.kind).is_some_and(|k| k.esv))
                .map(|f| f.amount)
                .sum();
            if !accrued.is_positive() {
                continue;
            }
            let tl = Timeline::load(&ctx.read, org, main)?;
            let person = PersonInfo::of(&ctx.read, main)?;
            if !crate::payroll::calc::taxes::esv_minimum_applies(&env, main, &person, &tl, month)? {
                continue;
            }
            // saturate: a person with no separately named record: the employee of the record
            let who = named.get(&main.person_key()).copied().unwrap_or(main.id);
            out.insert(key(&who, month), Decimal::ONE);
        }
    }
    Ok(out)
}

fn month_of(b: &BoundBreach<'_>) -> String {
    b.key
        .get(1)
        // saturate: the month of the key in the message is empty if the key has no month
        .and_then(|k| k.value.parse::<Period>().ok())
        .map_or_else(String::new, |p| p.label_ua())
}

fn person_of(b: &BoundBreach<'_>) -> String {
    // saturate: the person's name in the message is empty if the key has no person
    b.key.first().map(|k| k.name.clone()).unwrap_or_default()
}

fn max_message(b: &BoundBreach<'_>) -> String {
    format!(
        "{}: база ЄСВ за {} — {} грн, більша за максимальну {} грн на {}",
        person_of(b),
        month_of(b),
        fmt_amount(Amount::new(b.subject.decimal())),
        fmt_amount(Amount::new(b.limit.decimal())),
        fmt_amount(Amount::new(b.excess.decimal())),
    )
}

fn min_message(b: &BoundBreach<'_>) -> String {
    format!(
        "{}: база ЄСВ за {} — {} грн, менша за мінімальну зарплату {} грн на {}",
        person_of(b),
        month_of(b),
        fmt_amount(Amount::new(b.subject.decimal())),
        fmt_amount(Amount::new(b.limit.decimal())),
        fmt_amount(Amount::new(b.excess.decimal())),
    )
}

/// The key `{employee, month}` and the figures of the rules.
fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: the employee from the finding's key: a key without one gives an empty value
    let employee = b.key.first().map(|k| k.value.clone()).unwrap_or_default();
    // saturate: the month from the finding's key: a key without one gives an empty value
    let month = b.key.get(1).map(|k| k.value.clone()).unwrap_or_default();
    let mut f = f
        .key(json!({"employee": employee, "month": month}))
        .details(json!({
            "register": TAXES,
            "employee": employee,
            "month": month,
            "base": b.subject,
            "limit": b.limit,
            "excess": b.excess,
        }));
    if let Ok(p) = month.parse::<Period>() {
        f = f.at(p.last_day());
    }
    if let Ok(id) = Id::parse(&employee) {
        f = f.link(Link::Report {
            code: "payroll.payslip".into(),
            params: json!({"period": month, "employee": id}),
        });
    }
    f
}

/// `payroll.esv_base_max` (Т4): Σ base ≤ the month's maximum base.
pub const ESV_BASE_MAX: Bounded = Bounded::state(
    ESV_BASE_MAX_CODE,
    "База ЄСВ особи за місяць не перевищує максимальної величини",
    "Закон № 2464-VI ст. 1 ч. 1 п. 4 (максимальна величина бази — 15 МЗП; на 2025 і 2026 роки дію в частині розміру зупинено законами про Держбюджет № 4059-IX і № 4695-IX — 20 МЗП), ст. 7 (база — за місяць, за який нараховано)",
    area_end,
)
// Caps at the maximum of the month of action: its minimum wage × its multiple (the template's
// multiplier on the month of the key, `Bound::at_key`).
.bounds(&[Bound::at_most(
    Aggregate::Custom(esv_base_by_person_month).by(&["employee", "month"]),
    Aggregate::Unit,
)
.times(Factor::Product(&["min_wage", "esv_max_base_mult"]))
.at_key("month")
.named("база ЄСВ", "МЗП × esv_max_base_mult")])
.message(max_message)
.cause("База ЄСВ усіх документів місяця дії перевищує максимальну: норму мінімальної зарплати чи кратності змінено після проведення або документ розраховано помилково")
.fix("Перерахуйте й проведіть повторно нарахування зарплати за місяць")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("Закон № 2464-VI", "ст. 1 ч. 1 п. 4", 2026, 11, 1))
        .also(Basis::verified("Закон № 2464-VI", "ст. 7", 2026, 11, 1))
        .also(Basis::new(
            "Закон про Державний бюджет України на 2026 рік № 4695-IX",
            "розмір максимальної бази (норму ще звіряємо)",
        ))
        .area("payroll")
        .level(Level::L3)
        // The calculation keeps the bound; the findings on every accounting scenario and the 5 demo
        // templates were triaged (run as `Warn` first).
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .registers(&[TAXES])
        .accounts(&engine::core_catalogs::tax_account_scope(&[]))
});

/// `payroll.esv_minimum` (Т4 with the exceptions of the calculation): Σ base ≥ the minimum wage.
pub const ESV_MINIMUM: Bounded = Bounded::state(
    ESV_MINIMUM_CODE,
    "База ЄСВ за повний місяць на основному місці роботи не менша за мінімальну зарплату",
    "Закон № 2464-VI ст. 8 ч. 5 абз. 2 (база не менша за мінімальну зарплату), абз. 3–4 (не основне місце, нефіксований робочий час), ч. 13 (особи з інвалідністю); Інструкція № 449 розд. III п. 2 пп. 6 (повний місяць, перевірити)",
    area_end,
)
// Bounds from below by the minimum wage of the month of action (`Bound::at_key`).
.bounds(&[Bound::at_least(
    Aggregate::Custom(esv_base_by_person_month).by(&["employee", "month"]),
    Aggregate::Custom(esv_minimum_by_person_month),
)
.times(Factor::Norm("min_wage"))
.at_key("month")
.named("база ЄСВ", "мінімальна зарплата")])
.message(min_message)
.cause("За повністю відпрацьований місяць на основному місці роботи ЄСВ нараховують щонайменше з мінімальної зарплати: доплату до мінімальної бази не нараховано")
.fix("Перерахуйте й проведіть повторно нарахування зарплати за місяць")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("Закон № 2464-VI", "ст. 8 ч. 5 абз. 2", 2026, 11, 1))
        .also(Basis::new(
            "Інструкція № 449 (наказ Мінфіну від 20.04.2015 № 449)",
            "розд. III п. 2 пп. 6 (норму ще звіряємо)",
        ))
        .area("payroll")
        .level(Level::L3)
        // A closing warning: the calculation applies the minimum itself; the findings on every
        // accounting scenario and the 5 demo templates were triaged.
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .registers(&[TAXES])
});
