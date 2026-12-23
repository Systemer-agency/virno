//! `assets.tax_cost_threshold` (Т4 `Bounded` + Т11 `NormPresent`): the tax group of a tangible
//! asset put into use must fit its tax cost against the tax cost threshold in force on the date of
//! commissioning, and that threshold must be defined on that date.
//!
//! **Basis.** ПКУ пп. 14.1.138: основні засоби — матеріальні активи вартістю понад 20 000 гривень
//! (the threshold changed: 2 500 грн до 31.12.2014, 6 000 грн до 22.05.2020; it is the dated
//! parameter `assets.tax_threshold`); пп. 138.3.3 (група 11 — малоцінні необоротні матеріальні
//! активи). Above the threshold the asset is a fixed asset for tax purposes (groups 2–9, 12–16)
//! whatever its account; otherwise it is a low-value asset of group 11. Library funds (111) and
//! intangible assets have no threshold.
//!
//! **What is checked.** Every recorder that puts an asset into use ([`super::commissioned`]):
//! * Т4: for group 11, tax cost ≤ the threshold; for groups 2–9, 12–16, tax cost > the threshold (≥
//!   the threshold + 0,01 грн, because the amounts are in kopecks);
//! * Т11: the threshold is defined on the date of commissioning: a value of the parameter is in
//!   force, or the date is before its first value (before розд. III ПКУ, 01.04.2011, the Code had
//!   no threshold and the posting checks none). A hole in the dated series is a finding.
//!
//! The documents reject such a commissioning themselves (1001 at the row): the rule guarantees the
//! books whatever writes them. It also finds a posted document whose threshold was entered later
//! with a date in the past (`integrity.start`; a repost then rejects it).

use std::collections::BTreeMap;

use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{
    Absent, Aggregate, Bound, BoundBreach, Bounded, Demand, Demands, NormPresent, Presence,
};
use engine::prelude::*;
use engine::{Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome};
use engine::{RecorderData, RuleMeta};

use super::commissioned::{Commissioned, commissioned};
use crate::documents::common::tax_threshold;
use crate::documents::{COMMISSIONING, OPENING};
use crate::model::groups::{
    GroupKind, TAX_THRESHOLD, TAX_THRESHOLD_NORM, asset_class, tax_group, tax_threshold_problem,
};
use crate::registers::REG_IN_USE;

/// Code of the rule.
pub const CODE: &str = "assets.tax_cost_threshold";

const NORM: &str = "ПКУ пп. 14.1.138 (основні засоби — вартістю понад 20 000 гривень; межа на дату введення в експлуатацію), пп. 138.3.3 (група 11 — малоцінні необоротні матеріальні активи)";

/// One kopeck: «more than the threshold» is «at least the threshold + 0,01».
// not-a-norm: algorithm: the unit of rounding, one kopeck («понад межу» = «не менше межі + 0,01»);
// the threshold itself is the norm assets.tax_threshold
const KOPECK: Decimal = Decimal::from_parts(1, 0, 0, false, 2);

/// Which side of the threshold the tax group of an asset needs.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Side {
    /// Group 11: not more than the threshold.
    NotAbove,
    /// Groups 2–9, 12–16: more than the threshold.
    Above,
}

/// The side of an asset (`None` if the threshold does not apply: library funds, intangible assets,
/// groups without it).
fn side(c: &Commissioned) -> Option<Side> {
    let class = asset_class(c.card.account.code())?;
    if engine::acc::LIBRARY_FUNDS.is(c.card.account.code())
        || class.group_kind == GroupKind::Intangible
    {
        return None;
    }
    match c.card.tax_group {
        g if g.code == "11" => Some(Side::NotAbove),
        g if g.kind == GroupKind::Tangible => Some(Side::Above),
        _ => None,
    }
}

/// The assets of a recorder on a side with the threshold on their date: key [asset, group,
/// account, date] → (tax cost, threshold).
fn on_side(
    ctx: &ReadCtx<'_>,
    doc: &RecorderData,
    wanted: Side,
) -> Result<Vec<(Key, Decimal, Decimal)>> {
    let mut out = Vec::new();
    for c in commissioned(ctx, doc)? {
        if side(&c) != Some(wanted) {
            continue;
        }
        let Some(threshold) = tax_threshold(ctx, c.on)? else {
            continue;
        };
        let key = vec![
            c.card.id.to_string(),
            c.card.tax_group.code.to_string(),
            c.card.account.code().to_string(),
            c.on.to_string(),
        ];
        out.push((key, c.tax_cost.decimal(), threshold.decimal()));
    }
    Ok(out)
}

fn aggregate(
    ctx: &CheckCtx<'_>,
    scope: &Scope<'_>,
    wanted: Side,
    value: fn(Decimal, Decimal) -> Decimal,
) -> Result<BTreeMap<Key, Decimal>> {
    let Scope::Document { doc } = scope else {
        return Ok(BTreeMap::new());
    };
    Ok(on_side(&ctx.read, doc, wanted)?
        .into_iter()
        .map(|(k, cost, threshold)| (k, value(cost, threshold)))
        .collect())
}

fn low_value_cost(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    aggregate(ctx, scope, Side::NotAbove, |cost, _| cost)
}

fn low_value_limit(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    aggregate(ctx, scope, Side::NotAbove, |_, threshold| threshold)
}

fn fixed_cost(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    aggregate(ctx, scope, Side::Above, |cost, _| cost)
}

fn fixed_limit(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    aggregate(ctx, scope, Side::Above, |_, threshold| threshold + KOPECK)
}

/// The parts of the key: the asset, the group, the account, the date of commissioning.
fn parts<'a>(b: &'a BoundBreach<'_>) -> (&'a str, &'a str, &'a str, Date) {
    // saturate: a part of the key that the breakdown does not have is blank
    let value = |i: usize| b.key.get(i).map_or("", |p| p.value.as_str());
    // saturate: a key without a date is the date of the check
    let on = kernel::parse_date(value(3)).unwrap_or(b.scope.date());
    (value(0), value(1), value(2), on)
}

/// The threshold of a breach (`B` of the bound «more than» is the threshold + 0,01).
fn threshold_of(b: &BoundBreach<'_>) -> Decimal {
    if b.index == 1 {
        b.base.decimal() - KOPECK
    } else {
        b.base.decimal()
    }
}

fn breach_message(b: &BoundBreach<'_>) -> String {
    let (_, group, account, on) = parts(b);
    // saturate: a part of the key that the breakdown does not have is blank
    let name = b.key.first().map_or("", |p| p.name.as_str());
    let problem = tax_group(group)
        .and_then(|g| {
            tax_threshold_problem(
                account,
                g,
                Amount::new(b.subject.decimal()),
                Amount::new(threshold_of(b)),
            )
        })
        // saturate: a key of a breakdown of a check: a structure of ids always serializes
        .unwrap_or_default();
    format!(
        "«{name}»: на дату введення в експлуатацію {} {problem}",
        kernel::format_date_ua(on)
    )
}

fn breach_finding(f: Finding, b: &BoundBreach<'_>) -> Finding {
    let (asset, group, _, on) = parts(b);
    f.key(json!({"asset": asset, "group": group, "date": on}))
        .field("assets")
        .details(json!({"asset": asset, "group": group, "commissionedOn": on,
            "taxCost": b.subject, "threshold": threshold_of(b)}))
}

/// Т4: the cost ≤ the threshold for group 11, and > the threshold for groups 2–9, 12–16.
const THRESHOLD: Bounded = Bounded::per_document(CODE, "", NORM)
    .bounds(&[
        Bound::at_most(Aggregate::Custom(low_value_cost), Aggregate::Custom(low_value_limit))
            .named("податкова вартість МНМА", "податкова вартісна межа"),
        Bound::at_least(Aggregate::Custom(fixed_cost), Aggregate::Custom(fixed_limit))
            .named("податкова вартість основного засобу", "податкова вартісна межа"),
    ])
    .message(breach_message)
    .cause("Податкову групу визначає податкова вартість на дату введення в експлуатацію: понад вартісну межу — основний засіб (групи 2–9, 12–16), інакше — МНМА групи 11")
    .fix("Змініть податкову групу в картці активу і перепроведіть документ")
    .finish(breach_finding);

/// The threshold a recorder needs: one per asset it applies to.
fn needs(ctx: &CheckCtx<'_>, doc: &RecorderData) -> Result<Vec<Demand>> {
    let mut out = Vec::new();
    for c in commissioned(&ctx.read, doc)? {
        if side(&c).is_none() {
            continue;
        }
        out.push(
            Demand::new(TAX_THRESHOLD_NORM, c.on)
                .label(c.card.title())
                .key(json!({"asset": c.card.id, "date": c.on, "param": true}))
                .details(json!({"asset": c.card.id, "commissionedOn": c.on})),
        );
    }
    Ok(out)
}

/// The threshold is in force on the date, or the date is before its first value.
fn defined(ctx: &ReadCtx<'_>, d: &Demand) -> Result<Option<String>> {
    // The subject of the rule is the gap itself (Т11): the reading of the variant, not of the
    // posting.
    if let engine::norms::NormOn::InForce(_) = TAX_THRESHOLD.dated(ctx, d.at)? {
        return Ok(None);
    }
    let started = TAX_THRESHOLD
        .versions(ctx)?
        .iter()
        .any(|p| p.status.applies() && p.valid_from <= d.at);
    Ok(started.then(|| {
        format!(
            "на дату введення в експлуатацію {} не задано податкову вартісну межу основних засобів (норма законодавства «{TAX_THRESHOLD_NORM}», пп. 14.1.138 ПКУ): податкову групу не перевірено",
            kernel::format_date_ua(d.at)
        )
    }))
}

fn absent_message(a: &Absent<'_>) -> String {
    format!("{}: {}", a.demand.label, a.why)
}

/// Т11: the threshold is defined on the date of commissioning.
const THRESHOLD_DEFINED: NormPresent = NormPresent::new(
    CODE,
    "",
    NORM,
    Demands::Document(needs),
    Presence::Custom(defined),
)
.message(absent_message)
.cause("Податкова вартісна межа — норма законодавства з датою дії; на дату введення в експлуатацію значення немає")
.fix("Додайте версію норми на дату введення в експлуатацію в «Нормах законодавства»")
.field("assets");

/// See the module documentation.
pub struct TaxCostThreshold;

impl Invariant for TaxCostThreshold {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Податкова група матеріального активу відповідає податковій вартісній межі на дату введення в експлуатацію"
    }

    fn norm(&self) -> &str {
        NORM
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::Document
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Податковий кодекс України", "пп. 14.1.138"))
            .also(Basis::new("Податковий кодекс України", "пп. 138.3.3"))
            .area("assets")
            .level(Level::L2)
            .gate(Gate::Commit)
            .outcome(Outcome::Business)
            .since("0.8.0")
            .cost(Cost::PerRecorder)
            .registers(&[REG_IN_USE])
            .legal_paths(&[COMMISSIONING, OPENING])
    }

    fn check_document(
        &self,
        ctx: &CheckCtx<'_>,
        doc: &RecorderData,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        THRESHOLD.check_document(ctx, doc, out)?;
        THRESHOLD_DEFINED.check_document(ctx, doc, out)
    }
}
