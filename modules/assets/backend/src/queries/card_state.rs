//! `assets.card.get`: the state of a fixed or intangible asset at the end of a day: its status, the
//! cost, the accumulated depreciation and the carrying amount in accounting and tax accounting, and
//! the estimates of the card.

use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use super::{card_org, load_card, state};
use crate::domain::accrual::months_used;
use crate::domain::method::Method;
use crate::model::groups;
use crate::model::policy::AssetsPolicy;

/// The status of an asset on a day ([`CardState::status`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum AssetStatus {
    #[value(code = "IN_USE", label = "В експлуатації")]
    InUse,
    /// Held for sale (П(С)БО 27).
    #[value(code = "HELD_FOR_SALE", label = "Утримується для продажу")]
    HeldForSale,
    #[value(code = "DISPOSED", label = "Вибув")]
    Disposed,
    #[value(code = "NOT_COMMISSIONED", label = "Не введений в експлуатацію")]
    NotCommissioned,
}

/// The state of an asset at the end of a day (`assets.card.get`).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsCardState")]
pub struct CardState {
    pub asset: Id,
    #[serde(rename = "asset$")]
    pub asset_name: String,
    pub inventory_number: String,
    /// In use, held for sale (П(С)БО 27), disposed or not commissioned yet.
    #[schemars(extend("enum" = <AssetStatus as engine::codes::CodeEnum>::CODES))]
    pub status: &'static str,
    #[serde(rename = "status$")]
    pub status_label: &'static str,
    pub commissioned_on: Option<Date>,
    /// The document that put the asset into use (commissioning or opening balances).
    pub commissioned_by: Option<Id>,
    pub held_for_sale_on: Option<Date>,
    pub held_for_sale_by: Option<Id>,
    pub disposed_on: Option<Date>,
    pub disposed_by: Option<Id>,
    pub account: String,
    pub depreciation_account: &'static str,
    pub expense_account: String,
    /// Depreciated at once in accounting (111, 112: 100 % or 50/50).
    pub one_off: bool,
    /// Depreciated at once for tax (groups 10, 11).
    pub tax_one_off: bool,
    pub division: Option<Id>,
    /// Whether the card has its own accounting estimates (`groups::has_accounting_estimates`),
    /// which library funds, low-value assets (111, 112) and land (101) do not. Without them
    /// `method`, `usefulLife` and `residualValue` mean nothing, and `method$` says how the cost is
    /// written off: by the method of the accounting policy (111, 112) or «Не амортизується» (101).
    pub estimates: bool,
    #[schemars(extend("enum" = <Method as engine::codes::CodeEnum>::CODES))]
    pub method: &'static str,
    #[serde(rename = "method$")]
    pub method_label: &'static str,
    /// Useful life, months.
    pub useful_life: u32,
    /// Months of depreciation through the day (0 when not in use).
    pub months_used: u32,
    pub residual_value: Amount,
    pub cost: Amount,
    pub accumulated: Amount,
    /// Carrying amount: cost − accumulated depreciation + held for sale (286).
    pub book_value: Amount,
    pub held_for_sale: Amount,
    /// Capital investments not commissioned yet (152 / 153 / 154).
    pub capital_investments: Amount,
    pub tax: CardTax,
}

/// The tax part of [`CardState`] (ПКУ п. 138.3).
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "AssetsCardTax")]
pub struct CardTax {
    /// Tax group of ПКУ пп. 138.3.3, п. 138.3.4 (the codes of the field `taxGroup` of the card).
    #[schemars(extend("enum" = groups::TAX_GROUPS.iter().map(|g| g.code).collect::<Vec<_>>()))]
    pub group: &'static str,
    #[serde(rename = "group$")]
    pub group_label: &'static str,
    #[schemars(extend("enum" = <Method as engine::codes::CodeEnum>::CODES))]
    pub method: &'static str,
    #[serde(rename = "method$")]
    pub method_label: &'static str,
    pub useful_life: u32,
    pub residual_value: Amount,
    pub cost: Amount,
    pub accumulated: Amount,
    pub book_value: Amount,
    /// For an asset held for sale, its book residual value on the day of the reclassification, kept
    /// for row 1.1.2 of its disposal from 286; `null` otherwise. The tax residual value
    /// (`bookValue`) has been frozen since then.
    pub held_book_value: Option<Amount>,
}

/// The state of an asset at the end of a day (`assets.card.get`). An interactive read: it reads the
/// card, the movements of the asset by its key and the balances of its accounts by the first
/// subconto from the folds of the ledger.
pub fn card_state(
    read: &dyn engine::InteractiveReads,
    asset: &Id,
    date: Option<Date>,
) -> Result<CardState> {
    let card = load_card(read, asset)?;
    let org = card_org(&card)?;
    let date = date.unwrap_or_else(|| read.today());
    let at = MomentBound::end_of_day(date);
    let usage = state::usage(read, &org, card.id, at)?;
    let b = state::balances(read, &org, &card, at)?;
    let status = match (&usage.commissioned_on, usage.in_use) {
        (_, true) => AssetStatus::InUse,
        _ if usage.held_for_sale.is_some() => AssetStatus::HeldForSale,
        (Some(_), false) => AssetStatus::Disposed,
        (None, false) => AssetStatus::NotCommissioned,
    };
    let months = usage
        .commissioned_on
        .filter(|_| usage.in_use)
        .map(|d| months_used(d, Period::of(date)))
        // saturate: a card not in use has no months of use
        .unwrap_or(0);
    // The method the card shows (`DepreciationFields::mnma_method`) is that of the policy on the
    // day of the commissioning or, for an asset not in use yet, on the date of the state.
    let estimates = groups::has_accounting_estimates(card.account.code());
    let method_label = if estimates {
        card.method.label()
    } else if card.class.one_off {
        // saturate: an asset not in use yet shows the policy on the date of the state
        AssetsPolicy::for_org(read, &org, usage.commissioned_on.unwrap_or(date))?
            .mnma_method
            .label()
    } else {
        "Не амортизується"
    };
    // The cost address in effect on the date.
    let expense = card.for_period(Period::of(date)).expense;
    Ok(CardState {
        asset: card.id.id(),
        asset_name: card.name.clone(),
        inventory_number: card.inventory_number.clone(),
        status: status.code(),
        status_label: status.label(),
        commissioned_on: usage.commissioned_on,
        commissioned_by: usage.commissioned_by,
        held_for_sale_on: usage.held_for_sale.map(|d| d.0),
        held_for_sale_by: usage.held_for_sale.map(|d| d.1),
        disposed_on: usage.disposed.map(|d| d.0),
        disposed_by: usage.disposed.map(|d| d.1),
        account: card.account.code().to_string(),
        depreciation_account: card.class.depreciation_account.code(),
        expense_account: expense.account.code().to_string(),
        one_off: card.class.one_off,
        tax_one_off: card.tax_one_off(),
        division: expense
            .analytics
            .get(<engine::kinds::Division as engine::typed::Kind>::CODE),
        estimates,
        method: card.method.code(),
        method_label,
        useful_life: card.life.get(),
        months_used: months,
        residual_value: card.residual,
        cost: b.cost,
        accumulated: b.accumulated,
        book_value: b.carrying_amount(),
        held_for_sale: b.held_for_sale,
        capital_investments: b.capital,
        tax: CardTax {
            group: card.tax_group.code,
            group_label: card.tax_group.label,
            method: card.tax_method.code(),
            method_label: card.tax_method.label(),
            useful_life: card.tax_life.get(),
            residual_value: card.tax_residual,
            cost: b.tax_cost,
            accumulated: b.tax_accumulated,
            book_value: b.tax_book_value(),
            held_book_value: usage.held_for_sale.map(|_| b.held_sums().book.amount()),
        },
    })
}
