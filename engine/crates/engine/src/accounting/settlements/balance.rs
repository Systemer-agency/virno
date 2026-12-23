//! The settlement balances of the organization per contract at the end of a day (the register
//! `settlements`): the read model of `settlements.balance.list` and of the debt offset of the
//! trade module (`trade.debtOffset.calculate`).

use schemars::JsonSchema;
use serde::Serialize;

use super::Side;
use super::register::SettlementRecord;
use crate::kinds::Organization;
use crate::prelude::*;
use crate::typed::{CurrencyOf, Kind};
use kernel::CurAmount;

/// Filter of [`settlements_balance`].
#[derive(Debug, Clone)]
pub struct BalanceParams {
    pub org: Id,
    /// The balance is taken at the end of this day (default: today).
    pub date: Option<Date>,
    pub counterparty: Option<Id>,
    pub contract: Option<Id>,
    /// One side of the settlements, or both if `None`.
    pub side: Option<Side>,
}

/// A settlements balance of one contract.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettlementsBalanceItem")]
pub struct BalanceItem {
    pub counterparty: Option<Id>,
    #[serde(rename = "counterparty$")]
    pub counterparty_name: String,
    pub contract: Option<Id>,
    #[serde(rename = "contract$")]
    pub contract_name: String,
    pub side: String,
    /// Net balance in UAH: positive for a debt, negative for an advance.
    pub amount: Amount,
    /// In the currency of the contract (the number; the hryvnias themselves for a hryvnia
    /// contract).
    pub cur_amount: CurAmount,
    pub vat_amount: Amount,
    /// Positive part of `amount`.
    pub debt: Amount,
    /// Negative part of `amount`, as a positive number.
    pub advance: Amount,
}

/// Result of `settlements.balance.list`.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "SettlementsBalance")]
pub struct BalanceResult {
    pub date: Date,
    pub items: Vec<BalanceItem>,
    pub receivable: Amount,
    pub advances_received: Amount,
    pub payable: Amount,
    pub advances_issued: Amount,
}

/// Settlements balances per contract at the end of a date.
pub fn settlements_balance(ctx: &ReadCtx<'_>, p: BalanceParams) -> Result<BalanceResult> {
    ctx.catalog_item_of(Organization::CODE, &p.org)?;
    // now: a reading method (`settlements.balance`) called without a date shows today's balance
    let date = p.date.unwrap_or_else(|| ctx.today());
    let f = SettlementRecord::F;
    let mut filter = DimFilter::new()
        .eq_opt(f.counterparty.name(), p.counterparty)
        .eq_opt(f.contract.name(), p.contract);
    if let Some(side) = p.side {
        filter = filter.eq(f.side.name(), side.code());
    }
    let rows = ctx.balance(
        SettlementRecord::CODE,
        &p.org,
        MomentBound::end_of_day(date),
        &filter,
        &[f.counterparty.name(), f.contract.name(), f.side.name()],
    )?;
    let names = ctx.names();
    let currencies = ctx.currencies();
    let contract_currency = f.contract.currency_source();
    let mut out = BalanceResult {
        date,
        items: Vec::new(),
        receivable: Amount::ZERO,
        advances_received: Amount::ZERO,
        payable: Amount::ZERO,
        advances_issued: Amount::ZERO,
    };
    for r in rows {
        let amount = r.amount(f.amount.name())?;
        // saturate: a row of the register without a side is a key without one
        let side = r.dim(f.side.name()).unwrap_or_default().to_string();
        let debt = amount.max_of(Amount::ZERO);
        let advance = (-amount).max_of(Amount::ZERO);
        if Side::parse(&side) == Some(Side::Supplier) {
            out.payable += debt;
            out.advances_issued += advance;
        } else {
            out.receivable += debt;
            out.advances_received += advance;
        }
        out.items.push(BalanceItem {
            counterparty: r.ref_id(f.counterparty)?,
            counterparty_name: names.opt(r.dim(f.counterparty.name())),
            contract: r.ref_id(f.contract)?,
            contract_name: names.opt(r.dim(f.contract.name())),
            side,
            amount,
            cur_amount: CurAmount::new(
                r.amount(f.cur_amount.name())?,
                currencies.of_dim(contract_currency, r.dim(f.contract.name()))?,
            ),
            vat_amount: r.amount(f.vat_amount.name())?,
            debt,
            advance,
        });
    }
    out.items.sort_by_cached_key(|r| {
        (
            r.side.clone(),
            crate::catalog::uk_sort_key(&r.counterparty_name),
            crate::catalog::uk_sort_key(&r.contract_name),
        )
    });
    Ok(out)
}
