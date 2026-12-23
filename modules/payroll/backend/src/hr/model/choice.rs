//! Choice predicates of the payroll module: who works in the organization on a date or in a month
//! (the employment timeline from HR orders and the card, [`Timeline`]) and which civil-law
//! contracts are in force on a date.
//!
//! HR documents filter strictly. Settlement documents and reports filter softly, because
//! retroactive recalculations and payments after a dismissal are legal.

use std::collections::HashSet;

use chrono::NaiveDate;
use engine::app::ChoicePredicates;
use engine::prelude::*;
use engine::typed::{DocFields, Ref, TypedRow};

use crate::hr::model::catalogs::employee::{EMPLOYEE, Employee, EmploymentType};
use crate::hr::queries::employment::Timeline;
use crate::payroll::GPH_CONTRACT;

/// `@employedOn ← date`: employees working in the organization on the date. The core declares it
/// for its own card (`engine::people::EMPLOYED_ON`: the code, the target, the label), so the forms
/// of other modules use it without naming this module; this module evaluates it.
pub const EMPLOYED_ON: ChoicePredicate =
    engine::people::EMPLOYED_ON.provide(employed_on, employed_on_holds);

/// `@mvoOn ← date`: employees who may be the materially responsible person on the date, that is,
/// working in the organization then under a labour contract or a gig contract, not a ЦПХ contractor
/// (КЗпП ст. 135¹). The core declares it for its own card (`engine::people::MVO_ON`).
pub const MVO_ON: ChoicePredicate = engine::people::MVO_ON.provide(mvo_on, mvo_on_holds);

/// `@employedIn ← period`: employees who worked at least one day of the month.
pub const EMPLOYED_IN: ChoicePredicate = ChoicePredicate {
    code: "employedIn",
    target: EMPLOYEE,
    label: "Працює в місяці",
    eval: employed_in,
    holds: employed_in_holds,
};

/// `@paidIn ← period`: the individuals the organization pays for the month: employees who worked at
/// least one day of it, and contractors (ЦПХ, gig specialists) whose contract was in force on at
/// least one day of it. A contractor has no hire order and no employment timeline: the
/// `payroll.gph_contract` contract is the relationship.
pub const PAID_IN: ChoicePredicate = ChoicePredicate {
    code: "paidIn",
    target: EMPLOYEE,
    label: "Працює або має чинний цивільно-правовий договір у місяці",
    eval: paid_in,
    holds: paid_in_holds,
};

/// `@employedFrom ← from`: employees who worked at least one day between the argument date and the
/// date of the form, which is the end `to` of a report period (`payroll.sheet`, any date range).
pub const EMPLOYED_FROM: ChoicePredicate = ChoicePredicate {
    code: "employedFrom",
    target: EMPLOYEE,
    label: "Працює в періоді, починаючи з",
    eval: employed_from,
    holds: employed_from_holds,
};

/// `@notEmployedOn ← date`: employees not working in the organization on the date (a hire).
pub const NOT_EMPLOYED_ON: ChoicePredicate = ChoicePredicate {
    code: "notEmployedOn",
    target: EMPLOYEE,
    label: "Не працює на дату",
    eval: not_employed_on,
    holds: not_employed_on_holds,
};

/// `@contractActiveOn ← date`: civil-law contracts in force on the date (`from ≤ d ≤ to`).
pub const CONTRACT_ACTIVE_ON: ChoicePredicate = ChoicePredicate {
    code: "contractActiveOn",
    target: GPH_CONTRACT,
    label: "Діє на дату",
    eval: contracts_active_on,
    holds: contract_active_on,
};

fn arg_date(arg: &Value) -> Option<Date> {
    // saturate: the program wrote this value itself (an id, a date, a code in its own JSON); an
    // unreadable one is treated as missing
    arg.as_str().and_then(|s| kernel::parse_date(s).ok())
}

fn arg_period(arg: &Value) -> Option<Period> {
    let s = arg.as_str()?;
    // saturate: the program wrote this value itself (a period «YYYY-MM» in its own JSON); an
    // unreadable one is treated as missing
    s.get(..7).and_then(|p| p.parse().ok())
}

/// The fields of a civil-law contract (`payroll.gph_contract` of the payroll) the predicates read: the
/// performer and the term. Read by their names, not a form (the card is the payroll's).
#[derive(DocFields, Debug, Clone, PartialEq)]
struct ContractTerm {
    #[field(label = "Виконавець")]
    employee: Option<Ref<engine::kinds::Employee>>,
    #[field(label = "Діє з")]
    from: Option<NaiveDate>,
    #[field(label = "Діє по")]
    to: Option<NaiveDate>,
}

/// Whether the employee `id` of `org` (a card of that organization, not marked for deletion) has a
/// timeline that satisfies `pred`. It reads only that employee's card and timeline, by their keys
/// (a bounded read), to check a filled field.
fn employee_holds(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    id: Ref<engine::kinds::Employee>,
    pred: impl Fn(&Timeline) -> bool,
) -> Result<bool> {
    let Some(item) = ctx.catalog_item_opt(&id.id())? else {
        return Ok(false);
    };
    // The set: the employees of the organization, not marked, not groups (`Employee::list`).
    if item.catalog_type != EMPLOYEE
        || item.org != Some(*org)
        || item.is_group
        || item.deletion_mark
    {
        return Ok(false);
    }
    let emp = Employee::from_item(&item)?;
    Ok(pred(&Timeline::load(ctx, org, &emp)?))
}

/// Whether a card with this kind of employment can make the employee materially responsible: a
/// labour contract (a main or a combined job) or a gig contract can; a civil-law contract (ЦПХ)
/// cannot.
fn may_be_mvo(kind: EmploymentType) -> bool {
    match kind {
        EmploymentType::Main
        | EmploymentType::InternalCombo
        | EmploymentType::ExternalCombo
        | EmploymentType::Gig => true,
        EmploymentType::Gph => false,
    }
}

fn mvo_on(ctx: &ReadCtx<'_>, org: &Id, arg: &Value, _on: Option<Date>) -> Result<HashSet<Id>> {
    let Some(d) = arg_date(arg) else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    for emp in Employee::list(ctx, org)? {
        if may_be_mvo(emp.employment) && Timeline::load(ctx, org, &emp)?.is_employed_on(d) {
            out.insert(emp.id);
        }
    }
    Ok(out)
}

fn mvo_on_holds(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    let Some(d) = arg_date(arg) else {
        return Ok(false);
    };
    let Some(item) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    if item.catalog_type != EMPLOYEE
        || item.org != Some(*org)
        || item.is_group
        || item.deletion_mark
    {
        return Ok(false);
    }
    let emp = Employee::from_item(&item)?;
    Ok(may_be_mvo(emp.employment) && Timeline::load(ctx, org, &emp)?.is_employed_on(d))
}

fn employed_on_holds(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    match arg_date(arg) {
        Some(d) => employee_holds(ctx, org, Ref::new(*id), |tl| tl.is_employed_on(d)),
        None => Ok(false),
    }
}

fn not_employed_on_holds(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    match arg_date(arg) {
        Some(d) => employee_holds(ctx, org, Ref::new(*id), |tl| {
            !tl.is_employed_on(d) || tl.employment_start(d) == Some(d)
        }),
        None => Ok(false),
    }
}

fn employed_in_holds(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    match arg_period(arg) {
        Some(p) => employee_holds(ctx, org, Ref::new(*id), |tl| {
            tl.employed_any(p.first_day(), p.last_day())
        }),
        None => Ok(false),
    }
}

/// The most civil-law contracts of one contractor that a [`PAID_IN`] check reads: one page of the
/// catalog by the contractor (a bounded read; a contractor has only a handful of contracts).
const CONTRACTS_OF_PERFORMER: i64 = 1000;

fn paid_in_holds(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds { org, arg, id, .. } = *q;
    let Some(p) = arg_period(arg) else {
        return Ok(false);
    };
    if employed_in_holds(ctx, q)? {
        return Ok(true);
    }
    // Reads this contractor's contracts: one page filtered by the contractor field.
    let f = ContractTerm::F;
    // The contractor field of the card, as its search key.
    let k = crate::payroll::GphContractData::K;
    let filter = engine::CatalogFilter {
        catalog_type: GPH_CONTRACT.to_string(),
        org: Some(*org),
        limit: Some(CONTRACTS_OF_PERFORMER),
        data_in: [(k.employee.name().to_string(), vec![json!(id.to_string())])]
            .into_iter()
            .collect(),
        ..Default::default()
    };
    let (contracts, _) = ctx.catalog_page(&filter)?;
    for c in contracts {
        let (cf, ct) = (c.data.read(f.from)?, c.data.read(f.to)?);
        if cf.is_none_or(|from| from <= p.last_day()) && ct.is_none_or(|to| p.first_day() <= to) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn employed_from_holds(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds { org, arg, on, id } = *q;
    match arg_date(arg) {
        Some(from) => {
            let to = range_end(from, on);
            employee_holds(ctx, org, Ref::new(*id), |tl| tl.employed_any(from, to))
        }
        None => Ok(false),
    }
}

/// [`CONTRACT_ACTIVE_ON`] of one contract: its card.
fn contract_active_on(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg,
        on: _on,
        id,
    } = *q;
    let Some(d) = arg_date(arg) else {
        return Ok(false);
    };
    let Some(c) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    if c.catalog_type != GPH_CONTRACT || c.org != Some(*org) || c.is_group || c.deletion_mark {
        return Ok(false);
    }
    let f = ContractTerm::F;
    let (from, to) = (c.data.read(f.from)?, c.data.read(f.to)?);
    Ok(from.is_none_or(|f| f <= d) && to.is_none_or(|t| d <= t))
}

/// The end of the [`EMPLOYED_FROM`] range: the date of the form, but not earlier than `from`.
fn range_end(from: Date, on: Option<Date>) -> Date {
    // saturate: an open end (no «по» date) is treated as the date it is compared with
    on.filter(|d| *d >= from).unwrap_or(from)
}

/// Employees of `org` whose timeline satisfies `pred`.
fn employees_where(
    ctx: &ReadCtx<'_>,
    org: &Id,
    pred: impl Fn(&Timeline) -> bool,
) -> Result<HashSet<Id>> {
    let mut out = HashSet::new();
    for emp in Employee::list(ctx, org)? {
        if pred(&Timeline::load(ctx, org, &emp)?) {
            out.insert(emp.id);
        }
    }
    Ok(out)
}

/// Employees of `org` working on `d`.
pub fn employed_on_date(ctx: &ReadCtx<'_>, org: &Id, d: Date) -> Result<HashSet<Id>> {
    employees_where(ctx, org, |tl| tl.is_employed_on(d))
}

fn employed_on(ctx: &ReadCtx<'_>, org: &Id, arg: &Value, _on: Option<Date>) -> Result<HashSet<Id>> {
    match arg_date(arg) {
        Some(d) => employed_on_date(ctx, org, d),
        None => Ok(HashSet::new()),
    }
}

fn not_employed_on(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    // An employment that starts on this very date is the hire being checked, because a posted hire
    // order writes its own start into the timeline. A real second hire on the same date is rejected
    // by the order's validation, which excludes only the order itself.
    match arg_date(arg) {
        Some(d) => employees_where(ctx, org, |tl| {
            !tl.is_employed_on(d) || tl.employment_start(d) == Some(d)
        }),
        None => Ok(HashSet::new()),
    }
}

fn employed_in(ctx: &ReadCtx<'_>, org: &Id, arg: &Value, _on: Option<Date>) -> Result<HashSet<Id>> {
    match arg_period(arg) {
        Some(p) => employees_where(ctx, org, |tl| tl.employed_any(p.first_day(), p.last_day())),
        None => Ok(HashSet::new()),
    }
}

fn paid_in(ctx: &ReadCtx<'_>, org: &Id, arg: &Value, on: Option<Date>) -> Result<HashSet<Id>> {
    let Some(p) = arg_period(arg) else {
        return Ok(HashSet::new());
    };
    let mut out = employed_in(ctx, org, arg, on)?;
    out.extend(contractors_in(ctx, org, p.first_day(), p.last_day())?);
    Ok(out)
}

/// Performers of the civil-law contracts of `org` in force on at least one day of `from..=to`.
pub fn contractors_in(ctx: &ReadCtx<'_>, org: &Id, from: Date, to: Date) -> Result<HashSet<Id>> {
    let mut out = HashSet::new();
    for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
        let f = ContractTerm::F;
        let (cf, ct) = (c.data.read(f.from)?, c.data.read(f.to)?);
        if cf.is_none_or(|f| f <= to)
            && ct.is_none_or(|t| from <= t)
            && let Some(emp) = c.data.read(f.employee)?
        {
            out.insert(emp.id());
        }
    }
    Ok(out)
}

fn employed_from(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    on: Option<Date>,
) -> Result<HashSet<Id>> {
    match arg_date(arg) {
        Some(from) => {
            let to = range_end(from, on);
            employees_where(ctx, org, |tl| tl.employed_any(from, to))
        }
        None => Ok(HashSet::new()),
    }
}

fn contracts_active_on(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    let Some(d) = arg_date(arg) else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    for c in ctx.catalog_items(GPH_CONTRACT, Some(org))? {
        let f = ContractTerm::F;
        let from = c.data.read(f.from)?;
        let to = c.data.read(f.to)?;
        if from.is_none_or(|f| f <= d) && to.is_none_or(|t| d <= t) {
            out.insert(c.id);
        }
    }
    Ok(out)
}

/// Messages of the soft «працює» condition on employee fields in forms of the core and of other
/// modules, which cannot name `@employedOn` themselves (the extensions
/// `crate::hr::extensions::{division, money_documents}`). The condition is soft because an advance
/// holder returns the money and a dismissed employee is paid after the dismissal (ст. 116 КЗпП).
pub(crate) const EMPLOYED_NOW: &str = "Працівник «{value}» зараз не працює в організації";
pub(crate) const EMPLOYED_ON_DOC_DATE: &str =
    "Працівник «{value}» не працює в організації на дату документа";

/// Registers the module's predicates. `crate::hr::extensions::register_choices` registers the
/// conditions on the employee fields of other forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    for p in [
        EMPLOYED_ON,
        MVO_ON,
        EMPLOYED_IN,
        PAID_IN,
        EMPLOYED_FROM,
        NOT_EMPLOYED_ON,
        CONTRACT_ACTIVE_ON,
    ] {
        m.contribute::<ChoicePredicates>(p);
    }
}

/// A choice condition that applies the predicate `p` with its argument taken from the form field
/// `field` (`@code ← field`). The predicate is named by its constant and the field by its
/// identifier (`Header::F.start_date`).
pub fn by_field(p: &ChoicePredicate, field: impl AsRef<str>) -> ChoiceParam {
    ChoiceParam::field(&format!("@{}", p.code), field)
}

/// The condition of a choice by the predicate `p` with its argument from the context of the
/// form (the date, the month).
pub fn by_context(p: &ChoicePredicate, key: ChoiceContextKey) -> ChoiceParam {
    ChoiceParam::context(&format!("@{}", p.code), key)
}

/// Strict condition of an HR document: the employee works on the date in `date_field`.
pub fn works_on(date_field: &str, what: &str) -> ChoiceParam {
    by_field(&EMPLOYED_ON, date_field).message(&format!(
        "Працівник «{{value}}» не працює в організації {what}"
    ))
}

/// Soft condition of a report over a range of dates `from`…`to`: the employee worked at least one
/// day of the range.
pub fn worked_in_range() -> ChoiceParam {
    // `from` is the report parameter for the start of the period.
    by_field(&EMPLOYED_FROM, "from")
        .soft()
        .message("Працівник «{value}» не працював в організації в цьому періоді")
}

/// Soft condition of a settlement document: the employee worked in the month of the form.
pub fn worked_in_month() -> ChoiceParam {
    by_context(&EMPLOYED_IN, ChoiceContextKey::Period)
        .soft()
        .message("Працівник «{value}» не працював в організації в цьому місяці")
}

/// Soft condition of a payment: the employee worked in the month of the form or had a civil-law
/// contract (ЦПХ, gig contract) in force in it.
pub fn paid_in_month() -> ChoiceParam {
    by_context(&PAID_IN, ChoiceContextKey::Period)
        .soft()
        .message("«{value}» не працював в організації в цьому місяці й не мав чинного договору ЦПХ чи гіг-контракту")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_are_dates_and_months() {
        assert_eq!(
            arg_date(&json!("2026-03-05")),
            kernel::parse_date("2026-03-05").ok()
        );
        assert_eq!(arg_date(&Value::Null), None);
        assert_eq!(arg_period(&json!("2026-03")), "2026-03".parse().ok());
        assert_eq!(arg_period(&json!("2026-03-31")), "2026-03".parse().ok());
        assert_eq!(arg_period(&json!(1)), None);
    }
}
