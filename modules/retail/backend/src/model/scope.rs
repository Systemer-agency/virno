//! The scope of one average trade markup percentage (П(С)БО 9 п. 22): a store, or an item of a
//! store when the policy keeps 285 per item (`markupScope = ITEM`).

use engine::acc;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::Ref;

use crate::registers::RetailSalesRecord;

/// Area of one average percentage: a store, or an item of a store (`markupScope = item`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scope {
    pub warehouse: Ref<Warehouse>,
    pub item: Option<Ref<Item>>,
}

impl Scope {
    pub fn store(warehouse: Ref<Warehouse>) -> Self {
        Scope {
            warehouse,
            item: None,
        }
    }

    pub fn item(warehouse: Ref<Warehouse>, item: Ref<Item>) -> Self {
        Scope {
            warehouse,
            item: Some(item),
        }
    }

    /// Account 285 of the scope (subconto `warehouse, item`).
    pub fn markup_query(&self) -> AccountQuery {
        let q = AccountQuery::new(acc::TRADE_MARKUP.code()).sub(0, self.warehouse);
        match self.item {
            Some(i) => q.sub(1, i),
            None => q,
        }
    }

    /// Account 285 of the scope as one key: the store warehouse is its first subconto (a bounded
    /// read).
    pub fn markup_key(&self) -> SubcontoKey {
        let k = SubcontoKey::new(acc::TRADE_MARKUP.code(), self.warehouse.id());
        match self.item {
            Some(i) => k.sub2(i.id()),
            None => k,
        }
    }

    /// Account 282 of the scope (subconto `item, warehouse`).
    pub fn stock_query(&self) -> AccountQuery {
        let q = AccountQuery::new(acc::GOODS_IN_RETAIL.code()).sub(1, self.warehouse);
        match self.item {
            Some(i) => q.sub(0, i),
            None => q,
        }
    }

    /// `retail.sales` of the scope (dimensions `warehouse`, `item`).
    pub fn sales_filter(&self) -> DimFilter {
        let f = RetailSalesRecord::F;
        DimFilter::new()
            .dim(f.warehouse, &self.warehouse)
            .dim_opt(f.item, self.item.as_ref())
    }
}
