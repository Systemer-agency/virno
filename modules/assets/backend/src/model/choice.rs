//! Choice predicate `@assetState`: the fixed assets of the organization that are in one of the
//! given usage states.
//!
//! States (from the registers `assets.in_use` / `assets.held_for_sale`, [`state::usage`]):
//! * `new`: not put into use yet (received or still to be received: capital investments);
//! * `in_use`: in use (П(С)БО 7 п. 22: depreciated from the month after commissioning);
//! * `held`: held for sale (П(С)БО 27): out of use, still on the balance sheet;
//! * `disposed`: disposed of.
//!
//! The argument is the list of states, or `{"states": [..], "on": "YYYY-MM-DD"}`. The state is
//! taken at the start of the day (`on`, else the date of the form), so a document reposted later
//! still sees the state before its own movements. Without a date the current state is used.

use std::collections::HashSet;

use engine::app::{ChoicePredicateLabels, ChoicePredicates, PredicateLabels};
use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{FieldEnum, Ref};

use crate::model::catalogs::fixed_asset::CATALOG;
use crate::queries::state::{self, Usage};

/// The usage state of an asset (the values of [`ASSET_STATE`], with the labels of the chips
/// «Відбір: …» and the messages).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AssetState {
    #[value(code = "new", label = "не введений в експлуатацію")]
    New,
    #[value(code = "in_use", label = "в експлуатації")]
    InUse,
    #[value(code = "held", label = "утримується для продажу")]
    Held,
    #[value(code = "disposed", label = "вибув")]
    Disposed,
}

/// Usage states of [`ASSET_STATE`].
pub const STATES: &[AssetState] = AssetState::ALL;

/// `@assetState ∈ [states]`.
pub const ASSET_STATE: ChoicePredicate = ChoicePredicate {
    code: "assetState",
    target: CATALOG,
    label: "Стан необоротного активу",
    eval: assets_in_state,
    holds: asset_in_state,
};

/// State of a usage.
pub fn state_of(u: &Usage) -> AssetState {
    if u.in_use {
        AssetState::InUse
    } else if u.held_for_sale.is_some() {
        AssetState::Held
    } else if u.disposed.is_some() {
        AssetState::Disposed
    } else {
        AssetState::New
    }
}

fn parse_arg(arg: &Value) -> (Vec<String>, Option<Date>) {
    let list = |v: &Value| -> Vec<String> {
        match v {
            Value::String(s) => vec![s.clone()],
            Value::Array(a) => a
                .iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect(),
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::Object(_) => Vec::new(),
        }
    };
    match arg {
        Value::Object(o) => (
            // saturate: a choice without states lists none
            o.get("states").map(list).unwrap_or_default(),
            o.get("on")
                .and_then(Value::as_str)
                // saturate: a choice without a date (or with a malformed one) is not limited by a date
                .and_then(|s| kernel::parse_date(s).ok()),
        ),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Array(_) => {
            (list(arg), None)
        }
    }
}

/// The assets of `org` whose state at the start of `on` (now, if there is no date) is one of
/// `states`.
pub fn assets_in_states(
    ctx: &ReadCtx<'_>,
    org: &Id,
    states: &[String],
    on: Option<Date>,
) -> Result<HashSet<Id>> {
    let at = on.map_or_else(state::far_future, MomentBound::start_of_day);
    let mut out = HashSet::new();
    for card in ctx.catalog_items(CATALOG, Some(org))? {
        if card.is_group {
            continue;
        }
        let u = state::usage(ctx, org, Ref::<FixedAsset>::new(card.id), at)?;
        if states.iter().any(|s| s == state_of(&u).code()) {
            out.insert(card.id);
        }
    }
    Ok(out)
}

/// [`ASSET_STATE`] of one card: the usage of that asset at the moment (its movements read by its
/// key, a bounded read), not the state of every card of the catalog.
fn asset_in_state(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds { org, arg, on, id } = *q;
    let (states, at) = parse_arg(arg);
    let Some(card) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    // The set: cards of the organization in the catalog that are not marked for deletion and are
    // not groups.
    if card.catalog_type != CATALOG || card.org != Some(*org) || card.is_group || card.deletion_mark
    {
        return Ok(false);
    }
    let at = at
        .or(on)
        .map_or_else(state::far_future, MomentBound::start_of_day);
    let u = state::usage(ctx, org, Ref::<FixedAsset>::new(card.id), at)?;
    Ok(states.iter().any(|s| s == state_of(&u).code()))
}

fn assets_in_state(
    ctx: &ReadCtx<'_>,
    org: &Id,
    arg: &Value,
    on: Option<Date>,
) -> Result<HashSet<Id>> {
    let (states, at) = parse_arg(arg);
    assets_in_states(ctx, org, &states, at.or(on))
}

/// The choice of the asset field in a row of an assets document (`meta` of the field
/// `asset: Ref<FixedAsset>`): an asset of the organization, by default one in `states`.
///
/// The state condition is soft: the picker offers only fitting assets («Показати всі» lifts it),
/// and a misfit is a warning. Posting the document rejects it with the exact state and date
/// (`state::usage` at the document moment), which a generic condition could not say.
pub fn asset_choices(f: FieldMeta, states: &[AssetState], message: &str) -> FieldMeta {
    let codes: Vec<&str> = states.iter().map(|s| s.code()).collect();
    f.choice(
        ChoiceParam::context("$org", ChoiceContextKey::Org)
            .message("Необоротний актив «{value}» належить іншій організації"),
    )
    .choice(
        ChoiceParam::values(&predicate_param(), &codes)
            .soft()
            .message(message),
    )
}

/// The parameter of the predicate in a choice condition (`@assetState`).
fn predicate_param() -> String {
    format!("@{}", ASSET_STATE.code)
}

/// The state labels for the chips «Відбір: …» and the messages.
pub const STATE_LABELS: &[(&str, &str)] = AssetState::OPTIONS;

/// Registers the predicate.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<ChoicePredicates>(ASSET_STATE)
        .contribute::<ChoicePredicateLabels>(PredicateLabels {
            code: ASSET_STATE.code.to_string(),
            labels: STATE_LABELS,
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_follows_the_usage() {
        let d = kernel::parse_date("2026-01-31").unwrap();
        let id = Id::new();
        assert_eq!(state_of(&Usage::default()), AssetState::New);
        let in_use = Usage {
            in_use: true,
            commissioned_on: Some(d),
            ..Usage::default()
        };
        assert_eq!(state_of(&in_use), AssetState::InUse);
        let held = Usage {
            held_for_sale: Some((d, id)),
            ..Usage::default()
        };
        assert_eq!(state_of(&held), AssetState::Held);
        let disposed = Usage {
            disposed: Some((d, id)),
            ..Usage::default()
        };
        assert_eq!(state_of(&disposed), AssetState::Disposed);
    }

    #[test]
    fn the_argument_is_a_list_or_states_with_a_date() {
        assert_eq!(parse_arg(&json!("new")), (vec!["new".to_string()], None));
        assert_eq!(
            parse_arg(&json!(["in_use", "held"])),
            (vec!["in_use".to_string(), "held".to_string()], None)
        );
        assert_eq!(
            parse_arg(&json!({"states": ["new"], "on": "2026-03-01"})),
            (
                vec!["new".to_string()],
                kernel::parse_date("2026-03-01").ok()
            )
        );
    }
}
