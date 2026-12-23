//! The quantities of a sale or a purchase receipt left to return, the read model of
//! `trade.returnableQty.get`.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use engine::prelude::*;

use crate::documents::codes::{CUSTOMER_RETURN, PURCHASE_RECEIPT, SALES_INVOICE, SUPPLIER_RETURN};
use crate::documents::common::{GOODS, returnable_qty};

/// Returnable quantity of one item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TradeReturnableItem")]
pub struct ReturnableItem {
    pub item: Id,
    #[serde(rename = "item$")]
    pub item_name: String,
    pub qty: Qty,
    pub returned: Qty,
    pub available: Qty,
}

/// Result of `trade.returnableQty.get`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TradeReturnable")]
pub struct ReturnableResult {
    pub items: Vec<ReturnableItem>,
}

/// Quantities of a sale or a purchase receipt that are left to return.
pub fn returnable(ctx: &ReadCtx<'_>, doc_id: &Id) -> Result<ReturnableResult> {
    let doc = ctx.document(doc_id)?;
    let return_type = match doc.doc_type.as_str() {
        SALES_INVOICE => CUSTOMER_RETURN,
        PURCHASE_RECEIPT => SUPPLIER_RETURN,
        _ => {
            return Err(Error::field(
                "id",
                "Повернення оформлюється лише за реалізацією або надходженням товарів",
            ));
        }
    };
    let names = ctx.names();
    let mut order: Vec<Id> = Vec::new();
    for row in doc.rows(GOODS) {
        if let Some(item) = row.get_id("item")?
            && !order.contains(&item)
        {
            order.push(item);
        }
    }
    // Reads what the posted returns have already taken from the base document (the shared count).
    let taken = engine::typed::Taken::of(ctx, engine::typed::AnyDocRef(doc.id), &doc.id)?;
    let quantities = returnable_qty(&doc, return_type, taken.docs()?)?;
    let items = order
        .into_iter()
        .filter_map(|item| {
            quantities.get(&item).map(|(qty, returned)| ReturnableItem {
                item,
                item_name: names.get(&item.to_string()),
                qty: *qty,
                returned: *returned,
                available: (*qty - *returned).max_of(Qty::ZERO),
            })
        })
        .collect();
    Ok(ReturnableResult { items })
}
