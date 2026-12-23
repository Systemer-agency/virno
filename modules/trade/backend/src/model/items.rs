//! Accounts of a document line by its item's kind.
//!
//! [`engine::core_catalogs::item_accounts`] gives the stock, cost and revenue accounts of an item
//! (Інструкція 291, рахунки 20–28, 70, 71, 90, 94):
//!
//! | Kind | Stock | Cost of sales | Revenue |
//! |---|---|---|---|
//! | goods | 281 (`item_accounts.goodsStock`) | 902 (`item_accounts.goodsCost`) | 702 (`item_accounts.goodsRevenue`) |
//! | product (готова продукція) | 26 | 901 | 701 |
//! | semi (напівфабрикати) | 25 | 901 | 701 |
//! | material (сировина й матеріали) | 201 | 943 | 712 |
//! | low_value (МШП) | 22 | 943 | 712 |
//! | service | — | 903 | 703 |
//!
//! An explicit `item.stockAccount` replaces the stock account. Revenue accounts 70x carry the item
//! as subconto; 712 «Дохід від реалізації інших оборотних активів» carries an income item and 943
//! «Собівартість реалізованих виробничих запасів» an expense item (chart of accounts), so the
//! subconto of every entry is filled by kind.

use engine::core_catalogs::{ItemKind, item_accounts};
use engine::prelude::*;

use crate::model::accounts::TradeAccounts;
use crate::setup::seed::{CURRENT_ASSETS_COST_ITEM, CURRENT_ASSETS_SALE_ITEM};

/// Accounts of one line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineAccounts {
    pub kind: ItemKind,
    /// Stock account (`None` for services).
    pub stock: Option<String>,
    /// Cost of sales.
    pub cost: String,
    /// Revenue.
    pub revenue: String,
}

impl LineAccounts {
    /// Whether sales of the item are revenue of 70 «Доходи від реалізації» (returns go to
    /// 704); otherwise it is other operating income (712), reversed directly on a return.
    pub fn sales_revenue(&self) -> bool {
        self.revenue.starts_with("70")
    }
}

/// Account resolver of a document: the policy accounts and the catalog items used as subconto
/// of 712 / 943.
pub struct Resolver {
    policy: AccountingPolicy,
    acc: TradeAccounts,
    sale_item: Option<Id>,
    cost_item: Option<Id>,
}

impl Resolver {
    pub fn new(ctx: &dyn PostingReads, policy: AccountingPolicy) -> Result<Self> {
        let acc = TradeAccounts::from_policy(&policy)?;
        Ok(Resolver {
            policy,
            acc,
            sale_item: ctx
                .catalog_by_code("income_item", CURRENT_ASSETS_SALE_ITEM)?
                .map(|i| i.id),
            cost_item: ctx
                .catalog_by_code("expense_item", CURRENT_ASSETS_COST_ITEM)?
                .map(|i| i.id),
        })
    }

    pub fn for_posting(ctx: &PostingCtx<'_>) -> Result<Self> {
        Self::new(ctx, ctx.policy()?)
    }

    /// Trade accounts of the policy (settlements, VAT).
    pub fn trade(&self) -> &TradeAccounts {
        &self.acc
    }

    /// Accounts of an item. A missing item is treated as goods (validation reports it).
    pub fn accounts(&self, ctx: &dyn PostingReads, item: &Id) -> Result<LineAccounts> {
        let Some(it) = ctx.catalog_item_opt(item)? else {
            let goods = engine::stock::goods_accounts(&self.policy)?;
            return Ok(LineAccounts {
                kind: ItemKind::Goods,
                stock: goods.stock.map(|a| a.to_string()),
                cost: goods.cost.into(),
                revenue: goods.revenue.to_string(),
            });
        };
        let a = item_accounts(&it, &self.policy)?;
        Ok(LineAccounts {
            kind: ItemKind::of(&it)?,
            stock: a.stock.map(|a| a.to_string()),
            cost: a.cost.into(),
            revenue: a.revenue.to_string(),
        })
    }

    /// Subconto values of revenue / returns / cost entries of an item: the item itself for
    /// 70x, 90x, 704; the seeded income item for 712 and expense item for 943.
    pub fn subs(&self, item: Id) -> Vec<(&'static str, Id)> {
        let mut v = vec![("item", item)];
        if let Some(i) = self.sale_item {
            v.push(("income_item", i));
        }
        if let Some(i) = self.cost_item {
            v.push(("expense_item", i));
        }
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sales_revenue_is_70x_only() {
        let l = |revenue: &str| LineAccounts {
            kind: ItemKind::Goods,
            stock: None,
            cost: "902".into(),
            revenue: revenue.into(),
        };
        assert!(l("702").sales_revenue());
        assert!(l("701").sales_revenue());
        assert!(l("703").sales_revenue());
        assert!(!l("712").sales_revenue());
    }
}
