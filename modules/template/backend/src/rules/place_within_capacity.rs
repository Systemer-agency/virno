//! `template.place_within_capacity` (template Т4 `Bounded`): the values held at a storage place do
//! not exceed its capacity («Місткість» on the card; a place without one is not judged). ЦКУ
//! ст. 942 ч. 1: the custodian takes every measure to keep the thing safe, and a place over
//! capacity does not keep the values safe **(unverified)**. It is a warning of the full check: the
//! custodian sets the capacity itself, so operations are still posted.
//!
//! The rule's owner computes both sides as aggregates ([`Aggregate::Custom`]): the register has no
//! place, so the quantity at a place is the sum of the posted acts with that place in their header,
//! and the bound is an attribute of the catalog. This is the pattern of every bound «resource ≤ an
//! attribute of a card» (a tank and its volume, a cash desk and its limit). It is judged at the end
//! of the check's area ([`area_end`]).

use std::collections::BTreeMap;

use engine::invariants::templates::bounded::{Key, Scope, area_end};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, CheckCtx};
use engine::prelude::*;
use engine::{Basis, Cost, Gate, Level, Outcome, RuleMeta};

use super::{SINCE, posted_operations};
use engine::typed::{FieldSet, TypedRow};

use crate::documents::template_operation::{OperationHeader, OperationTables, TEMPLATE_OPERATION};
use crate::model::MODULE;
use crate::model::catalogs::{TEMPLATE_ITEM, TemplateItemData};
use crate::reports::TEMPLATE_STATEMENT;

/// Code of the rule.
pub const CODE: &str = "template.place_within_capacity";

/// The capacity of each of the organization's places that has one.
fn capacities(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let mut out = BTreeMap::new();
    for place in ctx.read.catalog_items(TEMPLATE_ITEM, Some(&scope.org()))? {
        if let Some(capacity) = place.data.read(TemplateItemData::F.capacity)? {
            out.insert(vec![place.id.to_string()], capacity.decimal());
        }
    }
    Ok(out)
}

/// The quantity held at each place with a capacity, at the end of the scope's day.
fn held(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    let bounded = capacities(ctx, scope)?;
    let mut out: BTreeMap<Key, Decimal> = BTreeMap::new();
    for doc in posted_operations(&ctx.read, &scope.org(), Some(scope.date()))? {
        // A posted act: read strictly.
        let h = OperationHeader::read(&doc.header)?;
        let Some(place) = h.place else {
            continue;
        };
        let key = vec![place.id().to_string()];
        if !bounded.contains_key(&key) {
            continue;
        }
        let qty: Decimal = doc
            .table(OperationTables::F.goods)?
            .iter()
            .map(|l| l.qty.decimal())
            .sum();
        *out.entry(key).or_default() += Decimal::from(h.kind.sign()) * qty;
    }
    Ok(out)
}

fn message(b: &BoundBreach<'_>) -> String {
    // The key of a bound is the place alone (`capacities`, `held`): its one part is named.
    let place: Vec<&str> = b.key.iter().map(|k| k.name.as_str()).collect();
    let place = place.join(", ");
    format!(
        "Місце зберігання «{place}»: на зберіганні {} од. цінностей — більше за місткість {} од. (перевищення {})",
        b.subject.decimal().normalize(),
        b.limit.decimal().normalize(),
        b.excess.decimal().normalize()
    )
}

fn link(b: &BoundBreach<'_>) -> Link {
    // saturate(reported): the breach is reported as a finding with its key either way; a key that
    // is not an id just links the finding to the organization's statement for that day instead of
    // the card
    match b.key.first().and_then(|k| Id::parse(&k.value).ok()) {
        Some(id) => Link::Catalog {
            catalog_type: TEMPLATE_ITEM.into(),
            id,
        },
        None => Link::Report {
            code: TEMPLATE_STATEMENT.into(),
            params: json!({"org": b.scope.org(), "date": b.scope.date()}),
        },
    }
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::new("ЦКУ", "ст. 942 ч. 1"))
        .area(MODULE)
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Warn)
        .since(SINCE)
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[TEMPLATE_OPERATION])
}

/// The rule declaration (see the module documentation).
pub const RULE: Bounded = Bounded::state(
    CODE,
    "Цінності на місці зберігання не перевищують його місткості",
    "ЦКУ ст. 942 ч. 1 (зберігач вживає заходів для схоронності речі) (норму ще звіряємо)",
    area_end,
)
.bounds(&[
    Bound::at_most(Aggregate::Custom(held), Aggregate::Custom(capacities))
        .named("цінності", "місткість"),
])
.message(message)
.cause(
    "На місце прийнято більше цінностей, ніж воно вміщує (місткість — у картці місця зберігання)",
)
.fix(
    "Розмістіть частину цінностей на іншому місці зберігання або виправте місткість у картці місця",
)
.link(link)
.meta(meta);
