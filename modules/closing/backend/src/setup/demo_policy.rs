//! The parts of the demo templates' policy that go into the module's section (registered by
//! `super::contributions`): the production company's quarterly profit tax period and the volume
//! databases' decision not to apply the tax differences. The date of the order is demo data, not a
//! norm.

use engine::demo::Demo;
use engine::prelude::*;
use engine::typed::Body;
use serde::Serialize;

use crate::model::policy::{ClosingPolicy, POLICY_KEY, ProfitTaxPeriod};

/// The policy section of the production company: it files the profit tax quarterly (ПКУ п. 137.4),
/// an option of this module.
pub(super) fn quarterly_profit_tax(demo: &mut Demo<'_, '_>) -> Result<()> {
    let value = Body::new().set(ClosingPolicy::F.profit_tax_period, ProfitTaxPeriod::Quarter);
    demo.push(
        "policy.sections",
        PolicyOrderSection {
            section: POLICY_KEY,
            value: value.into(),
        },
    )
}

/// A section of the policy left for the policy part of the application crate
/// (`policy.sections`, `[{section, value}]`).
#[derive(Serialize)]
struct PolicyOrderSection {
    section: &'static str,
    value: Value,
}

/// The policy section of a volume database whose company does not apply the tax differences (ПКУ
/// пп. 134.1.1 абз. 8: «Про прийняте рішення платник податку зазначає у податковій звітності … за
/// перший рік такої безперервної сукупності років»). The decision applies from the first year of
/// the database, by an order of the first working days of that year, so the return of that year
/// fills «Наявність рішення» and carries no warning.
pub(super) fn no_differences_decision(demo: &mut Demo<'_, '_>) -> Result<()> {
    let year = demo.year;
    let f = ClosingPolicy::F;
    let order_date = Date::from_ymd_opt(year, 1, 2)
        .ok_or_else(|| Error::internal("рішення без різниць: некоректна дата"))?;
    let value = Body::new()
        .set(f.no_differences_from_year, i64::from(year))
        .set(f.no_differences_order_number, "1-ОП".to_string())
        .set(f.no_differences_order_date, order_date);
    demo.push(
        "policy.sections",
        PolicyOrderSection {
            section: POLICY_KEY,
            value: value.into(),
        },
    )
}
