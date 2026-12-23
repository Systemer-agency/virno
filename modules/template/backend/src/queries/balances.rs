//! The values on safekeeping at the end of a day: the balances of the register `template.balance`
//! by owner and item (a virtual table of the core, `ReadCtx::balance`), with the names of the
//! objects. This is the typed read model of the report «Відомість цінностей на відповідальному
//! зберіганні» and of `template.balance.get`.

use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::Ref;
use schemars::JsonSchema;
use serde::Serialize;

use crate::registers::TemplateBalanceRecord;
use crate::registers::template_balance::F;

/// The values of one owner and one item.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "TemplateBalanceRow")]
pub struct BalanceRow {
    /// The owner (поклажодавець), a `counterparty`.
    pub counterparty: Id,
    /// The name of the owner.
    #[serde(rename = "counterparty$")]
    pub counterparty_name: String,
    /// The item, an `item` of the core catalog.
    pub item: Id,
    /// The item name.
    #[serde(rename = "item$")]
    pub item_name: String,
    pub qty: Qty,
    /// The value at the prices of the acts.
    pub amount: Amount,
}

/// The values on safekeeping of an organization at the end of a day.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "TemplateBalance")]
pub struct Balance {
    pub org: Id,
    pub date: Date,
    /// By owner, then by item (names in alphabetical order); rows with nothing left are omitted.
    pub rows: Vec<BalanceRow>,
    /// The value of all rows (the quantities of different items are not added up).
    pub total: Amount,
}

/// The balances of `org` at the end of `date`, for one owner or all of them.
pub fn balances(
    ctx: &ReadCtx<'_>,
    org: &Id,
    date: Date,
    counterparty: Option<Ref<Counterparty>>,
) -> Result<Balance> {
    // The register is its record type, the filter names its dimension by `F`.
    let filter = DimFilter::new().dim_opt(F.counterparty, counterparty.as_ref());
    let names = ctx.names();
    let mut rows = Vec::new();
    for r in ctx.balance_of::<TemplateBalanceRecord>(org, MomentBound::end_of_day(date), &filter)? {
        let (Some(counterparty), Some(item)) = (r.counterparty, r.item) else {
            continue;
        };
        let (counterparty, item) = (counterparty.id(), item.id());
        rows.push(BalanceRow {
            counterparty,
            counterparty_name: names.get(&counterparty.to_string()),
            item,
            item_name: names.get(&item.to_string()),
            qty: r.qty,
            amount: r.amount,
        });
    }
    // Sorted in Ukrainian alphabetical order, like every list that people read by name.
    rows.sort_by_cached_key(|r| {
        (
            engine::catalog::uk_sort_key(&r.counterparty_name),
            engine::catalog::uk_sort_key(&r.item_name),
        )
    });
    let total = rows.iter().map(|r| r.amount).sum();
    Ok(Balance {
        org: *org,
        date,
        rows,
        total,
    })
}
