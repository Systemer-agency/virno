//! The mutual debts with a counterparty in UAH contracts and the largest possible offset, the
//! read model of `trade.debtOffset.calculate` (the filling of a `trade.debt_offset`).

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::Ref;

use crate::documents::common::{UAH, contract_currency};
use engine::settlements::balance::{BalanceParams, settlements_balance};

/// A contract with a debt.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TradeContractDebt")]
pub struct ContractDebt {
    pub contract: Id,
    #[serde(rename = "contract$")]
    pub contract_name: String,
    pub debt: Amount,
}

/// Suggested filling of a debt offset.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TradeSuggestedOffset")]
pub struct OffsetSuggestion {
    pub customer_contract: Id,
    pub supplier_contract: Id,
    pub amount: Amount,
}

/// Result of `trade.debtOffset.calculate`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TradeDebtOffsetSuggestion")]
pub struct SuggestResult {
    /// Contracts where the counterparty owes us (largest debt first).
    pub customer: Vec<ContractDebt>,
    /// Contracts where we owe the counterparty (largest debt first).
    pub supplier: Vec<ContractDebt>,
    /// The largest possible offset, `null` when there is nothing to offset.
    pub suggestion: Option<OffsetSuggestion>,
}

/// Mutual debts with a counterparty in UAH contracts and the largest possible offset.
pub fn debt_offset_suggest(
    ctx: &ReadCtx<'_>,
    org: Id,
    counterparty: Ref<Counterparty>,
    date: Option<Date>,
) -> Result<SuggestResult> {
    ctx.catalog_item_of("counterparty", &counterparty.id())?;
    let balances = settlements_balance(
        ctx,
        BalanceParams {
            org,
            date,
            counterparty: Some(counterparty.id()),
            contract: None,
            side: None,
        },
    )?;
    let mut customer = Vec::new();
    let mut supplier = Vec::new();
    for item in balances.items {
        let Some(contract) = item.contract else {
            continue;
        };
        if !item.debt.is_positive() {
            continue;
        }
        let c = ctx.catalog_item_of("contract", &contract)?;
        if contract_currency(ctx, &c)? != UAH {
            continue;
        }
        let row = ContractDebt {
            contract,
            contract_name: item.contract_name,
            debt: item.debt,
        };
        if item.side == "SUPPLIER" {
            supplier.push(row);
        } else {
            customer.push(row);
        }
    }
    customer.sort_by_key(|c| std::cmp::Reverse(c.debt));
    supplier.sort_by_key(|c| std::cmp::Reverse(c.debt));
    let suggestion = match (customer.first(), supplier.first()) {
        (Some(c), Some(s)) => Some(OffsetSuggestion {
            customer_contract: c.contract,
            supplier_contract: s.contract,
            amount: c.debt.min_of(s.debt),
        }),
        _ => None,
    };
    Ok(SuggestResult {
        customer,
        supplier,
        suggestion,
    })
}
