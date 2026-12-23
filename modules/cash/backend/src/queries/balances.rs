//! Balances of the bank accounts and cash desks of an organization: the read model of
//! `cash.balance.list`.

use engine::cash::{CashRecord, Holder, HolderKind};
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use kernel::CurAmount;
use schemars::JsonSchema;
use serde::Serialize;

/// The kind of a money holder (`HolderKind::code`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "CashHolderKind")]
pub enum HolderKindCode {
    /// A bank account (`bank_account`).
    Bank,
    /// A cash desk (`cash_desk`).
    Cash,
}

impl From<HolderKind> for HolderKindCode {
    fn from(kind: HolderKind) -> Self {
        match kind {
            HolderKind::Bank => HolderKindCode::Bank,
            HolderKind::Cash => HolderKindCode::Cash,
        }
    }
}

/// The balance of a bank account or a cash desk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CashBalance")]
pub struct Balance {
    pub kind: HolderKindCode,
    pub id: Id,
    pub name: String,
    /// The currency code of the holder.
    pub currency: String,
    /// The account of the holder in the ledger (311, 312, 301, …).
    pub account: String,
    /// The kind of a bank account (`CURRENT`, `VAT`, …); empty for a cash desk.
    pub bank_kind: Option<String>,
    /// The balance in hryvnias.
    pub amount: Amount,
    /// The balance in the currency of the holder.
    pub cur_amount: CurAmount,
}

/// Balances of all bank accounts and cash desks of an organization at the end of a date.
pub fn balances(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Vec<Balance>> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let mut out = Vec::new();
    for kind in [HolderKind::Bank, HolderKind::Cash] {
        let mut items = ctx.catalog_items(kind.catalog(), Some(org))?;
        items.sort_by(|a, b| a.code.cmp(&b.code));
        for item in items {
            if item.deletion_mark {
                continue;
            }
            let h = Holder::from_item(ctx, kind, &item)?;
            let currency = kernel::Currency::parse(&h.currency).map_err(|e| {
                Error::internal(format!("валюта «{}» картки «{}»: {e}", h.currency, h.name))
            })?;
            let b = ctx.balance_total(
                engine::cash::REGISTER,
                org,
                MomentBound::end_of_day(date),
                &h.cash_filter(),
            )?;
            out.push(Balance {
                kind: kind.into(),
                id: h.id,
                bank_kind: (kind == HolderKind::Bank).then(|| h.bank_kind.clone()),
                name: h.name,
                currency: h.currency,
                account: h.gl,
                amount: b.amount(CashRecord::F.amount.name())?,
                cur_amount: CurAmount::new(b.amount(CashRecord::F.cur_amount.name())?, currency),
            });
        }
    }
    Ok(out)
}
