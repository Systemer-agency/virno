//! Checking one filled value of a choice predicate (`ChoicePredicate::holds`) is a bounded read,
//! which the form of a document (`doc.get`) runs. It gets `&dyn InteractiveReads` (the card, the
//! document, the movements of a key, a page with a limit), so a check that walks every card of a
//! catalog or every document of a type does not compile. The set of candidates of a picker comes
//! from `eval` (`&ReadCtx`), for the list only.
use std::collections::HashSet;

use engine::prelude::*;

fn assets(_: &ReadCtx<'_>, _: &Id, _: &Value, _: Option<Date>) -> Result<HashSet<Id>> {
    Ok(HashSet::new())
}

/// Reads the state of every card to judge one: a scan of the catalog.
fn asset_holds(ctx: &dyn engine::InteractiveReads, q: &engine::ChoiceHolds<'_>) -> Result<bool> {
    let engine::ChoiceHolds { org, arg: _, on: _, id } = *q;
    let cards = ctx.catalog_items("shop.asset", Some(org))?;
    let docs = ctx.all_documents(&engine::DocFilter::default())?;
    Ok(cards.iter().any(|c| c.id == *id) || docs.iter().any(|d| d.id == *id))
}

const ASSET_STATE: ChoicePredicate = ChoicePredicate {
    code: "shopAssetState",
    target: "shop.asset",
    label: "Стан",
    eval: assets,
    holds: asset_holds,
};

fn main() {
    let _ = ASSET_STATE;
}
