//! `payroll.min_wage_floor` (template Т4 `Bounded`): the wage of a month compared with the minimum
//! wage (the salary with the top-up and the accrual kinds the policy compares, without the excluded
//! payments of ст. 3¹; overtime, night work, the bonuses for dates and the like are kinds without
//! `minWageCompare`) is at least the month's minimum wage in proportion to the time worked:
//! `МЗП × ставка × відпрацьовані / норма днів` (a month worked in full at the full rate: the whole
//! minimum wage), or, for hourly pay, the hourly minimum wage × the hours worked (Закон № 108/95-ВР
//! ст. 3¹, the redaction **(unverified)**; the laws on the State Budget, ст. 8, set the sizes:
//! dated norms `min_wage`, `payroll.min_wage_hourly`).
//!
//! `Cl·Warn`: the calculation tops the wage up itself (`Доплата до мінімальної заробітної плати`),
//! so the rule warns when the minimum wage, the time worked or the salary changed after posting. It
//! checks the months with a posted monthly payroll; the step «Перевірка зарплати» asks the registry
//! for the month.

use std::collections::BTreeMap;

use engine::invariants::templates::bounded::{Key, Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::hr::Timeline;
use crate::payroll::calc::salary::{hourly_hours, salary_calc};
use crate::payroll::calc::{Env, PayrollDocs};
use crate::payroll::model::catalogs::accrual_kind::{Method, kind_codes};
use crate::payroll::model::rates;
use crate::payroll::registers::payroll_accruals::{ACCRUALS, accrual_moves};
use crate::payroll::rules::{SINCE, far_future, in_area};

/// Code of the rule.
pub const MIN_WAGE_FLOOR_CODE: &str = "payroll.min_wage_floor";

/// Both sides of the bound, `(compared wage, required minimum)`, for every (employee, month of a
/// posted monthly payroll) that has salary rows.
fn sides(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, (Decimal, Decimal)>> {
    let Scope::Moment { org, area, .. } = scope else {
        return Ok(BTreeMap::new());
    };
    let key_of = format!("payroll.min_wage_floor:{org}:{:?}:{:?}", area.from, area.to);
    let value = ctx.shared(&key_of, || {
        let docs = PayrollDocs::load(&ctx.read, org, None)?;
        let months: Vec<Period> = docs
            .by_period
            .keys()
            .copied()
            .filter(|p| in_area(area, *p))
            .collect();
        let mut out: Vec<serde_json::Value> = Vec::new();
        if months.is_empty() {
            return Ok(json!(out));
        }
        let env = Env::load(&ctx.read, **org)?;
        let salary_kind = env.kinds.by_code(kind_codes::SALARY)?;
        let facts = accrual_moves(&ctx.read, org, None, far_future(), None)?;
        for emp in Employee::list(&ctx.read, org)? {
            if emp.employment.is_contractor() {
                continue;
            }
            let tl = Timeline::load(&ctx.read, org, &emp)?;
            for m in &months {
                if !tl.employed_any(m.first_day(), m.last_day()) {
                    continue;
                }
                let calc = salary_calc(&env, salary_kind.id, &emp, &tl, *m)?;
                if calc.rows.is_empty() {
                    continue;
                }
                let required = match hourly_hours(&calc.rows) {
                    Some(h) => {
                        Amount::new(rates::min_wage_hourly(&ctx.read, m.first_day())?.decimal() * h)
                    }
                    None => Amount::new(
                        rates::min_wage(&ctx.read, m.first_day())?.decimal() * calc.share.decimal(),
                    ),
                };
                let compared: Amount = facts
                    .iter()
                    .filter(|f| f.employee == emp.id && f.action == *m)
                    .filter(|f| docs.ids.contains(&f.recorder))
                    .filter(|f| {
                        env.kinds.get(&f.kind).is_some_and(|k| {
                            k.min_wage_compare
                                || matches!(
                                    k.method,
                                    Method::Topup | Method::Retro | Method::AdvanceOffset
                                )
                        })
                    })
                    .map(|f| f.amount)
                    .sum();
                out.push(json!([
                    emp.id,
                    m,
                    compared.decimal().to_string(),
                    required.decimal().to_string()
                ]));
            }
        }
        Ok(json!(out))
    })?;
    let mut out = BTreeMap::new();
    for row in value.as_array().into_iter().flatten() {
        let (Some(e), Some(m)) = (row[0].as_str(), row[1].as_str()) else {
            continue;
        };
        let num = |v: &serde_json::Value| {
            v.as_str()
                // saturate: a figure from the list the rule keeps in its own JSON (written as a
                // decimal above): one that does not parse counts as 0
                .and_then(|s| s.parse::<Decimal>().ok())
                // saturate: a figure from the list the rule keeps in its own JSON (written as a
                // decimal above): one that does not parse counts as 0
                .unwrap_or_default()
        };
        out.insert(
            vec![e.to_string(), m.to_string()],
            (num(&row[2]), num(&row[3])),
        );
    }
    Ok(out)
}

fn compared(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(sides(ctx, scope)?
        .into_iter()
        .map(|(k, (c, _))| (k, c))
        .collect())
}

fn required(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(sides(ctx, scope)?
        .into_iter()
        .map(|(k, (_, r))| (k, r))
        .collect())
}

fn message(b: &BoundBreach<'_>) -> String {
    // saturate: the person's name in the message is empty if the key has no person
    let who = b.key.first().map(|k| k.name.clone()).unwrap_or_default();
    let month = b
        .key
        .get(1)
        // saturate: the month of the key in the message is empty if the key has no month
        .and_then(|k| k.value.parse::<Period>().ok())
        .map_or_else(String::new, |p| p.label_ua());
    format!(
        "{who}: зарплата за {month} {} грн менша за мінімальну {} грн (з урахуванням відпрацьованого часу) на {}",
        fmt_amount(Amount::new(b.subject.decimal())),
        fmt_amount(Amount::new(b.limit.decimal())),
        fmt_amount(Amount::new(b.excess.decimal())),
    )
}

fn finish(f: Finding, b: &BoundBreach<'_>) -> Finding {
    // saturate: the employee from the finding's key: a key without one gives an empty value
    let employee = b.key.first().map(|k| k.value.clone()).unwrap_or_default();
    // saturate: the month from the finding's key: a key without one gives an empty value
    let month = b.key.get(1).map(|k| k.value.clone()).unwrap_or_default();
    let mut f = f
        .key(json!({"employee": employee, "month": month}))
        .details(json!({
            "register": ACCRUALS,
            "employee": employee,
            "month": month,
            "accrued": b.subject,
            "minimum": b.limit,
            "shortfall": b.excess,
        }));
    if let Ok(p) = month.parse::<Period>() {
        f = f.at(p.last_day());
    }
    if let Ok(id) = Id::parse(&employee) {
        f = f.link(Link::Catalog {
            catalog_type: "employee".into(),
            id,
        });
    }
    f
}

/// `payroll.min_wage_floor`.
pub const MIN_WAGE_FLOOR: Bounded = Bounded::state(
    MIN_WAGE_FLOOR_CODE,
    "Зарплата за відпрацьований час не менша за мінімальну заробітну плату",
    "Закон № 108/95-ВР «Про оплату праці» ст. 3¹ (за повністю виконану місячну норму праці — не нижче мінімальної; погодинно — мінімальна погодинна; виключені виплати не враховуються; перевірити редакцію); розмір — закон про Держбюджет, ст. 8",
    area_end,
)
.bounds(&[Bound::at_least(Aggregate::Custom(compared), Aggregate::Custom(required))
    .named("зарплата", "мінімальна зарплата")])
.message(message)
.cause("Після розрахунку зарплати змінилися мінімальна зарплата, табель чи оклад, і доплату до мінімальної не перераховано")
.fix("Повторіть розрахунок зарплати за місяць: доплата до мінімальної заробітної плати нарахується")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::new("Закон № 108/95-ВР", "ст. 3¹ (норму ще звіряємо)"))
        .area("payroll")
        .level(Level::L3)
        // A closing warning: the calculation adds the top-up itself; the findings on every
        // accounting scenario and the 5 demo templates were triaged.
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .registers(&[ACCRUALS])
});
