//! Choice parameters of the retail module: the predicate `@retailContract`. The predicate
//! `@lossNormOfItem` of the norms of natural loss belongs to `mod-inventory`, the owner of the
//! catalog; its parameter is `engine::ports::natural_loss::LOSS_NORM_OF_ITEM_PARAM`.

use std::collections::HashSet;

use engine::core_catalogs::ContractData;
use engine::kinds::Contract;
use engine::prelude::*;
use engine::typed::Kind;

/// The parameter of a choice by [`RETAIL_CONTRACT`] (`ChoiceParam::value(…, true)`).
pub const RETAIL_CONTRACT_PARAM: &str = "@retailContract";

/// `@retailContract`: the contracts of the organization with the counterparty «Неплатник»
/// (the buyers of a retail shop are not identified, the tax invoices are consolidated).
pub const RETAIL_CONTRACT: ChoicePredicate = ChoicePredicate {
    code: "retailContract",
    target: Contract::CODE,
    label: "Договір роздрібної торгівлі (неплатник)",
    eval: retail_contracts,
    holds: retail_contract,
};

/// [`RETAIL_CONTRACT`] of one contract: its card and «Неплатник» (by their keys).
fn retail_contract(
    ctx: &dyn engine::InteractiveReads,
    q: &engine::ChoiceHolds<'_>,
) -> Result<bool> {
    let engine::ChoiceHolds {
        org,
        arg: _arg,
        on: _on,
        id,
    } = *q;
    let Some(cp) = crate::model::nonpayer::nonpayer_id(ctx)? else {
        return Ok(false);
    };
    let Some(c) = ctx.catalog_item_opt(id)? else {
        return Ok(false);
    };
    // The set: the contracts of the organization, not marked, not groups.
    if c.catalog_type != Contract::CODE || c.org != Some(*org) || c.is_group || c.deletion_mark {
        return Ok(false);
    }
    Ok(c.data_draft::<ContractData>()
        .strict()?
        .counterparty
        .map(|r| r.id())
        == Some(cp))
}

fn retail_contracts(
    ctx: &ReadCtx<'_>,
    org: &Id,
    _arg: &Value,
    _on: Option<Date>,
) -> Result<HashSet<Id>> {
    let Some(cp) = crate::model::nonpayer::nonpayer_id(ctx)? else {
        return Ok(HashSet::new());
    };
    let mut out = HashSet::new();
    for c in ctx.catalog_items(Contract::CODE, Some(org))? {
        if c.data_draft::<ContractData>()
            .strict()?
            .counterparty
            .map(|r| r.id())
            == Some(cp)
        {
            out.insert(c.id);
        }
    }
    Ok(out)
}

/// Registers the predicates of the module.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.contribute::<engine::app::ChoicePredicates>(RETAIL_CONTRACT);
}
