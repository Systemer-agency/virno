//! `payroll.psp_conditions` (template Т4 `Bounded`): the social tax benefit of a month is applied
//! only when the person is entitled to it: at the main place of work (ПКУ пп. 169.2.2), on an
//! application or a dated benefit on the person card (пп. 169.2.1), and only while the month's wage
//! income does not exceed the entitlement limit. That income covers every record of the person with
//! the same tax agent, by the month of accrual (the pay of kept earnings by its month of action;
//! `calc::taxes::psp_month`). The limit is the subsistence minimum on 1 January × 1,4, rounded to
//! 10 UAH, × the number of children for the child benefit (пп. 169.4.1, абз. 2 пп. 169.4.1).
//!
//! The bound: for every (record, month) with a benefit in `payroll.taxes` (tax `psp`), the person's
//! wage income ≤ the month's entitlement limit (without entitlement the limit is 0, so the whole
//! income is the excess). `Cl·Warn`: the calculation grants the benefit by the same rules, and the
//! rule warns when the card or a parameter changed after posting; the step «Перевірка зарплати»
//! asks the registry for the month.

use std::collections::{BTreeMap, HashMap};

use engine::invariants::templates::bounded::{Key, Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Level, Outcome, RuleMeta};
use serde_json::json;

use crate::domain::text::fmt_amount;
use crate::hr::Employee;
use crate::hr::PersonInfo;
use crate::payroll::calc::taxes::psp_month;
use crate::payroll::model::catalogs::accrual_kind::Kinds;
use crate::payroll::model::rates::Rates;
use crate::payroll::registers::payroll_accruals::accrual_moves;
use crate::payroll::registers::payroll_taxes::{TAXES, tax, tax_facts};
use crate::payroll::rules::{SINCE, far_future, in_area};

/// Code of the rule.
pub const PSP_CONDITIONS_CODE: &str = "payroll.psp_conditions";

/// The (record, month) keys with a benefit in the area and the day of the last document that
/// granted it (the income of the limit is the income accrued by then).
fn benefit_keys(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &engine::Area,
) -> Result<Vec<(Id, Period, Date)>> {
    let bound = area.to.map_or_else(far_future, MomentBound::end_of_day);
    let mut sums: BTreeMap<(Id, Period), (Amount, Id)> = BTreeMap::new();
    for t in tax_facts(&ctx.read, org, None, bound, None)? {
        if t.tax == tax::PSP && in_area(area, t.action) {
            let s = sums
                .entry((t.employee, t.action))
                .or_insert((Amount::ZERO, t.recorder));
            s.0 += t.amount;
            s.1 = t.recorder;
        }
    }
    let mut out = Vec::new();
    for ((employee, month), (amount, recorder)) in sums {
        if amount.is_positive() {
            let date = ctx
                .read
                .document_opt(&recorder)?
                // saturate: a movement whose document is gone (deleted from the books) is dated by the last day of its month
                .map_or(month.last_day(), |d| d.date);
            out.push((employee, month, date));
        }
    }
    Ok(out)
}

fn key(employee: &Id, month: Period) -> Key {
    vec![employee.to_string(), month.to_string()]
}

/// The person's wage income for every key with a benefit, that is, the income that counts against
/// the limit of пп. 169.4.1: the accrual kinds of the PDFO base marked as income for the benefit,
/// excluding benefits already received, in the month given by [`psp_month`].
fn wage_income(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Moment { org, area, .. } = scope else {
        return Ok(BTreeMap::new());
    };
    let keys = benefit_keys(ctx, org, area)?;
    if keys.is_empty() {
        return Ok(BTreeMap::new());
    }
    let kinds = Kinds::load(&ctx.read)?;
    let records = Employee::list(&ctx.read, org)?;
    let bound = area.to.map_or_else(far_future, MomentBound::end_of_day);
    let facts = accrual_moves(&ctx.read, org, None, bound, None)?;
    let mut out = BTreeMap::new();
    for (employee, month, granted) in keys {
        let Some(emp) = records.iter().find(|e| e.id == employee) else {
            continue;
        };
        let person = emp.person_key();
        let income: Amount = facts
            .iter()
            .filter(|f| f.moment.date <= granted)
            .filter(|f| {
                records
                    .iter()
                    .any(|e| e.id == f.employee && e.person_key() == person)
            })
            .filter(|f| {
                kinds.get(&f.kind).is_some_and(|k| {
                    k.pdfo
                        && k.psp_income
                        && !k.tax_only
                        && psp_month(k, f.action, Period::of(f.moment.date)) == month
                })
            })
            .map(|f| f.amount)
            .sum();
        out.insert(key(&employee, month), income.decimal());
    }
    Ok(out)
}

/// The entitlement income limit for every key with a benefit. A key without entitlement is absent,
/// so its limit is 0.
fn right_limit(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Moment { org, area, .. } = scope else {
        return Ok(BTreeMap::new());
    };
    let mut rates: HashMap<Period, Rates> = HashMap::new();
    let mut out = BTreeMap::new();
    for (employee, month, _) in benefit_keys(ctx, org, area)? {
        if let std::collections::hash_map::Entry::Vacant(e) = rates.entry(month) {
            e.insert(Rates::of_month(&ctx.read, org, month)?);
        }
        let emp = Employee::load(&ctx.read, &employee)?;
        let person = PersonInfo::of(&ctx.read, &emp)?;
        if let Some((_, limit, _)) = person.psp_right(&emp, month, &rates[&month]) {
            out.insert(key(&employee, month), limit.decimal());
        }
    }
    Ok(out)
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
    if b.limit.is_zero() {
        format!(
            "{who}: за {month} застосовано податкову соціальну пільгу без права на неї (не основне місце роботи або немає заяви)"
        )
    } else {
        format!(
            "{who}: за {month} застосовано податкову соціальну пільгу, а дохід {} грн більший за граничний {} грн",
            fmt_amount(Amount::new(b.subject.decimal())),
            fmt_amount(Amount::new(b.limit.decimal())),
        )
    }
}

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
            "income": b.subject,
            "limit": b.limit,
            "excess": b.excess,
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

/// `payroll.psp_conditions`.
pub const PSP_CONDITIONS: Bounded = Bounded::state(
    PSP_CONDITIONS_CODE,
    "Податкову соціальну пільгу застосовано лише за правом на неї: основне місце роботи, заява, дохід у межах граничного",
    "ПКУ пп. 169.2.1 (за заявою), пп. 169.2.2 (за одним місцем нарахування), пп. 169.4.1 (дохід — не більше суми прожиткового мінімуму на 1 січня × 1,4, округленої до 10 грн; на дітей — × кількість дітей)",
    area_end,
)
.bounds(&[Bound::at_most(Aggregate::Custom(wage_income), Aggregate::Custom(right_limit))
    .named("дохід місяця", "граничний дохід пільги")])
.message(message)
.cause("Пільгу застосовано, а картка працівника чи норма законодавства після проведення вже не дає на неї права")
.fix("Перевірте заяву про застосування пільги і основне місце роботи в картці працівника, перерахуйте й проведіть повторно нарахування зарплати за місяць")
.finish(finish)
.meta(|m: RuleMeta| {
    m.norm(Basis::verified("ПКУ", "пп. 169.4.1", 2026, 11, 1))
        .also(Basis::verified("ПКУ", "пп. 169.2.1, 169.2.2", 2026, 11, 1))
        .area("payroll")
        .level(Level::L3)
        // A closing warning: the calculation grants the benefit by the same rules; the findings on
        // every accounting scenario and the 5 demo templates were triaged.
        .gate(Gate::Close)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .registers(&[TAXES])
});
