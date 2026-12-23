//! Choice parameters of the inventory module: the predicate `@lossNormOfItem` for the norms of
//! natural loss. The shop write-off names it by
//! [`engine::ports::natural_loss::LOSS_NORM_OF_ITEM_PARAM`].

use std::collections::HashSet;

use engine::prelude::*;
use engine::typed::Kind;

use crate::model::catalogs::{NATURAL_LOSS_NORM, NaturalLossNorm, NaturalLossNormData};

/// `@lossNormOfItem ← item`: the natural loss norms whose item group is the item or one of its
/// ancestors (Наказ Мінторгу СРСР № 88: a norm is set for a group of goods).
pub const LOSS_NORM_OF_ITEM: ChoicePredicate = ChoicePredicate {
    // The name belongs to the port of the core: the write-off of a shop chooses by it.
    code: engine::ports::natural_loss::LOSS_NORM_OF_ITEM,
    target: NATURAL_LOSS_NORM,
    label: "Норма для групи товару",
    eval: loss_norms_of_item,
    holds: loss_norm_of_item,
};

/// Ids of the item and its ancestor groups.
fn ancestors(ctx: &dyn engine::BoundedReads, item: Id) -> Result<HashSet<Id>> {
    let mut out = HashSet::new();
    let mut next = Some(item);
    while let Some(id) = next {
        if !out.insert(id) {
            break;
        }
        next = ctx.catalog_item_opt(&id)?.and_then(|i| i.parent);
    }
    Ok(out)
}

/// [`LOSS_NORM_OF_ITEM`] of one norm: its card and the groups of the item (by their keys).
fn loss_norm_of_item(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org: _org,
        arg,
        on: _on,
        id,
    } = *q;
    // saturate(input): the argument of a choice is the item of the row being typed. If none is
    // chosen yet, or text is still being typed, it chooses nothing; on save, the error names a
    // malformed field
    let Some(Ok(item)) = arg.as_str().map(str::parse::<Id>) else {
        return Ok(false);
    };
    let Some(norm) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    // The set: the norms of the catalog, not marked, not groups.
    if norm.catalog_type != NaturalLossNorm::CODE || norm.is_group || norm.deletion_mark {
        return Ok(false);
    }
    let groups = ancestors(ctx, item)?;
    Ok(norm
        .data_draft::<NaturalLossNormData>()
        .strict()?
        .item_group
        .is_some_and(|g| groups.contains(&g.id())))
}

fn loss_norms_of_item(
    ctx: &ReadCtx<'_>,
    _org: &Id,
    arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    // saturate(input): the argument of a choice is the item of the row being typed. If none is
    // chosen yet, or text is still being typed, it chooses nothing; on save, the error names a
    // malformed field
    let Some(Ok(item)) = arg.as_str().map(str::parse::<Id>) else {
        return Ok(HashSet::new());
    };
    let groups = ancestors(ctx, item)?;
    let mut out = HashSet::new();
    for norm in ctx.catalog_items(NaturalLossNorm::CODE, None)? {
        if norm
            .data_draft::<NaturalLossNormData>()
            .strict()?
            .item_group
            .is_some_and(|g| groups.contains(&g.id()))
        {
            out.insert(norm.id);
        }
    }
    Ok(out)
}

/// Registers the predicates of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<engine::app::ChoicePredicates>(LOSS_NORM_OF_ITEM);
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::TestApp;

    #[test]
    fn the_parameter_of_the_port_names_this_predicate() {
        assert_eq!(
            engine::ports::natural_loss::LOSS_NORM_OF_ITEM_PARAM,
            format!("@{}", LOSS_NORM_OF_ITEM.code)
        );
    }

    #[test]
    fn a_norm_of_a_group_applies_to_the_items_of_its_subgroups() {
        // Only the catalog of norms (in the standard section «Склад» of the core).
        let mut t = TestApp::builder()
            .configure(|m| {
                m.catalog(crate::model::catalogs::NaturalLossNormCatalog);
            })
            .build();
        let id = |v: Value| -> Id { v["id"].as_str().unwrap().parse::<Id>().unwrap() };
        let food = id(t.ok(
            "catalog.save",
            json!({"type": "item", "item": {"name": "Продукти", "isGroup": true, "data": {}}}),
        ));
        let sweets = id(t.ok(
            "catalog.save",
            json!({"type": "item", "item": {"name": "Солодощі", "isGroup": true, "parent": food, "data": {}}}),
        ));
        let other = id(t.ok(
            "catalog.save",
            json!({"type": "item", "item": {"name": "Побутова хімія", "isGroup": true, "data": {}}}),
        ));
        let candy = id(t.ok(
            "catalog.save",
            json!({"type": "item", "item": {"name": "Цукерки", "parent": sweets, "data": {"kind": "GOODS"}}}),
        ));
        let norm = |t: &mut TestApp, name: &str, group: Id| {
            t.catalog(
                NATURAL_LOSS_NORM,
                name,
                json!({"itemGroup": group, "percent": "0.1", "validFrom": "2026-01-01"}),
            )
        };
        let n_food = norm(&mut t, "Продукти 0,1 %", food);
        let n_sweets = norm(&mut t, "Солодощі 0,1 %", sweets);
        let n_other = norm(&mut t, "Хімія 0,1 %", other);
        let org = Id::new();
        let found = t.read(|ctx| loss_norms_of_item(ctx, &org, &json!(candy.to_string()), None));
        assert!(found.contains(&n_food) && found.contains(&n_sweets));
        assert!(!found.contains(&n_other));
        assert!(
            t.read(|ctx| loss_norms_of_item(ctx, &org, &Value::Null, None))
                .is_empty()
        );
    }
}
