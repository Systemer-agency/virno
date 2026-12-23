//! The derived fields of the consignment and processing documents (`engine::meta::derived`). A
//! derived value is taken by the program from another field or object until the accountant changes
//! it by hand: the expense item of a shortage and of the fee, the fee and its withholding from the
//! contract of commission, the conditional supply flag of a shortage at a processor, the price of a
//! transferred item. The rules are declared on the fields (`derived(rule, &[from])`) and registered
//! here; the recalculation of a type never writes these fields.

use engine::ReadCtx;
use engine::core_catalogs::{ItemData, Predefined};
use engine::kinds::{Contract, ExpenseItem};
use engine::meta::derived::DeriveScope;
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use serde_json::Value;

use super::common::contract_kind;
use crate::model::contract::AgentContractData;
use crate::model::{AgentKind, COMMISSION_FEE};

/// The expense item of a shortage at a commission agent or a processor: «Нестачі і втрати»
/// (рахунок 947).
pub const SHORTAGE_EXPENSE_ITEM: &str = "consignment.shortageExpenseItem";
/// The conditional supply flag of a shortage: on for a shortage at a processor when the
/// organization is a VAT payer (пп. «г» п. 198.5 ПКУ), off at a commission agent (the goods are the
/// organization's until they are sold).
pub const SHORTAGE_CONDITIONAL_SUPPLY: &str = "consignment.shortageConditionalSupply";
/// The expense item for a commission agent's fee: «Комісійна винагорода» (рахунок 93).
pub const FEE_EXPENSE_ITEM: &str = "consignment.feeExpenseItem";
/// A commission agent's fee in %, taken from its contract of commission (ЦКУ ст. 1013 ч. 1).
pub const FEE_PERCENT: &str = "consignment.feePercent";
/// Whether the agent withholds its fee from the proceeds (ЦКУ ст. 1020): yes, unless the accountant
/// says otherwise.
pub const WITHHOLD_FEE: &str = "consignment.withholdFee";
/// The price of a transferred item under the contract of commission: the price of the item
/// (`item.defaultPrice`).
pub const ITEM_PRICE: &str = "consignment.itemPrice";

/// Returns the id of a predefined item as a field value (`None` if it is not seeded).
fn predefined<K: Kind>(ctx: &ReadCtx<'_>, p: Predefined<K>) -> Result<Option<Value>> {
    Ok(p.find(ctx)?.map(|r| Value::String(r.id().to_string())))
}

/// The card of the contract chosen in `contract`.
fn contract_card(ctx: &ReadCtx<'_>, s: &DeriveScope<'_>) -> Result<Option<CatalogItem>> {
    let Some(id) = s.id("contract") else {
        return Ok(None);
    };
    Ok(ctx
        .catalog_item_opt(&id)?
        .filter(|c| c.catalog_type == Contract::CODE))
}

/// Registers the rules for the derived fields of the module's documents.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.derive_rule(
        SHORTAGE_EXPENSE_ITEM,
        engine::meta::derived::or_undecided(|ctx: &ReadCtx<'_>, _: &DeriveScope<'_>| {
            predefined(ctx, ExpenseItem::SHORTAGE)
        }),
    );
    m.derive_rule(
        SHORTAGE_CONDITIONAL_SUPPLY,
        engine::meta::derived::or_gone(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let (Some(org), Some(date)) = (s.org, s.date) else {
                return Ok(None);
            };
            let Some(contract) = contract_card(ctx, s)? else {
                return Ok(None);
            };
            let processor = AgentKind::of_contract_kind(&contract_kind(&contract)?)
                == Some(AgentKind::Processing);
            Ok(Some(Value::Bool(processor && payer(ctx, &org, date)?)))
        }),
    );
    m.derive_rule(
        FEE_EXPENSE_ITEM,
        engine::meta::derived::or_undecided(|ctx: &ReadCtx<'_>, _: &DeriveScope<'_>| {
            predefined(ctx, COMMISSION_FEE)
        }),
    );
    m.derive_rule(
        FEE_PERCENT,
        engine::meta::derived::offers(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(contract) = contract_card(ctx, s)? else {
                return Ok(None);
            };
            Ok(Some(engine::typed::FieldValue::write_value(
                &AgentContractData::of(&contract)?.fee_percent(),
            )))
        }),
    );
    m.derive_rule(
        WITHHOLD_FEE,
        engine::meta::derived::or_gone(|_: &ReadCtx<'_>, _: &DeriveScope<'_>| {
            Ok(Some(Value::Bool(true)))
        }),
    );
    m.derive_rule(
        ITEM_PRICE,
        engine::meta::derived::offers(|ctx: &ReadCtx<'_>, s: &DeriveScope<'_>| {
            let Some(item) = s.id("item") else {
                return Ok(None);
            };
            let Some(card) = ctx.catalog_item_opt(&item)? else {
                return Ok(None);
            };
            let Some(price) = card.data.read(ItemData::F.default_price)? else {
                return Ok(None);
            };
            Ok(Some(engine::typed::FieldValue::write_value(&price)))
        }),
    );
}

/// Whether the organization is a VAT payer on the date (the tax profile of the core).
fn payer(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<bool> {
    let reads: &dyn engine::BoundedReads = ctx;
    reads.is_vat_payer(org, date)
}
