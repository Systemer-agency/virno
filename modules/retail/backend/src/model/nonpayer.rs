//! The conditional buyer «Неплатник» and an organization's contract «Роздрібна торгівля»: a shop's
//! buyers are not identified, and the VAT of the sales goes to the consolidated tax invoices on
//! «Неплатник».

use engine::core_catalogs::{CONTRACT_KIND_SALE, ContractData};
use engine::kinds::{Contract, Counterparty};
use engine::prelude::*;
use engine::typed::Kind;

/// Code of the counterparty «Неплатник».
pub const NONPAYER: &str = "retail_nonpayer";
/// Conditional tax number of a buyer who is not a VAT payer (п. 12 Порядку заповнення ПН, наказ
/// Мінфіну від 31.12.2015 № 1307).
pub const NONPAYER_IPN: &str = "100000000000";
/// Code of the contract «Роздрібна торгівля» (one per organization).
pub const RETAIL_CONTRACT: &str = "retail.sales";

/// The counterparty «Неплатник» (created when missing).
pub fn nonpayer(ctx: &mut WriteCtx<'_>) -> Result<Id> {
    if let Some(cp) = ctx.catalog_by_code(Counterparty::CODE, NONPAYER)? {
        return Ok(cp.id);
    }
    // Uses the existing kind `person`, without ЄДРПОУ / РНОКПП: an anonymous buyer. The card is
    // written as JSON because the core's struct does not write `vatPayer: false` over a blank key,
    // and the seeded card of the demo databases keeps it.
    Ok(ctx
        .create_catalog_item(
            Counterparty::CODE,
            NONPAYER,
            "Неплатник",
            json!({"kind": "PERSON", "fullName": "Неплатник (роздрібні покупці)",
                   "vatPayer": false, "ipn": NONPAYER_IPN, "taxSystem": "UNKNOWN"}),
        )?
        .id)
}

/// The contract «Роздрібна торгівля» of an organization with «Неплатник» (created when missing).
pub fn ensure_contract(ctx: &mut WriteCtx<'_>, org: &Id) -> Result<Id> {
    if let Some(c) = retail_contract(&ctx.read(), org)? {
        return Ok(c);
    }
    let cp = nonpayer(ctx)?;
    // As JSON, like the counterparty (the keys of the seeded contract are kept).
    Ok(ctx
        .create_catalog_item(
            Contract::CODE,
            RETAIL_CONTRACT,
            "Роздрібна торгівля",
            json!({"org": org, "counterparty": cp, "kind": "SALE", "vatMode": "INCLUDED"}),
        )?
        .id)
}

/// «Неплатник», if seeded.
pub fn nonpayer_id(ctx: &dyn engine::BoundedReads) -> Result<Option<Id>> {
    Ok(ctx
        .catalog_by_code(Counterparty::CODE, NONPAYER)?
        .map(|c| c.id))
}

/// The contract «Роздрібна торгівля» of an organization, if created.
///
/// Looks among the contracts of «Неплатник» for this organization's, read through the owner index.
pub fn retail_contract(ctx: &dyn engine::BoundedReads, org: &Id) -> Result<Option<Id>> {
    let Some(cp) = nonpayer_id(ctx)? else {
        return Ok(None);
    };
    let mut fallback = None;
    for c in ctx.catalog_items_of_owner(Contract::CODE, &cp)? {
        if c.org != Some(*org) {
            continue;
        }
        let data = c.data_draft::<ContractData>().strict()?;
        if data.counterparty.map(|r| r.id()) != Some(cp) {
            continue;
        }
        if c.code == RETAIL_CONTRACT {
            return Ok(Some(c.id));
        }
        if data.kind.as_deref() == Some(CONTRACT_KIND_SALE) && fallback.is_none() {
            fallback = Some(c.id);
        }
    }
    Ok(fallback)
}
