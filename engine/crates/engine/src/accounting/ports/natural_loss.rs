//! The port for the norms of natural loss: the norms of an item group in effect on a date, for a
//! module that writes off natural loss without owning the catalog of the norms.
//!
//! The catalog «Норма природного убутку» belongs to the stock module (`mod-inventory`), which
//! provides the port (`m.contribute::<dyn NaturalLossNorms>(…)`); the shop write-off (`mod-retail`)
//! `requires` it and reads the norms for its count through `ctx.service::<dyn NaturalLossNorms>()`
//! without depending on that crate. A field that references the catalog is a reference by the
//! capability [`Cap::NaturalLossNorms`](crate::caps::Cap::NaturalLossNorms)
//! (`CapRef<refs::NaturalLossNorm>`).
//!
//! A norm is a percentage of a base (наказ Мінторгу СРСР від 02.04.1987 № 88): of a shop's turnover
//! between two counts (дод. 1–2), or of the quantity issued from a warehouse between two counts
//! (дод. 3–4, п. 4 дод. 4). The values are the enterprise's data; natural loss is written off only
//! against a shortage that a count found, and without a norm a loss is a shortage beyond the norm
//! (Положення № 879, розд. IV п. 4).

use kernel::{Date, Id, Percent};

use crate::error::Result;
use crate::posting::PostingReads;
use crate::typed::FieldEnum;

/// The code of the choice predicate `@lossNormOfItem ← item` over the norms of natural loss: the
/// norms whose item group is the item or one of its ancestors. The name belongs to the port; the
/// provider registers the predicate under it (`mod-inventory`, `model/choice.rs`), and a consumer
/// chooses by [`LOSS_NORM_OF_ITEM_PARAM`].
pub const LOSS_NORM_OF_ITEM: &str = "lossNormOfItem";

/// The choice parameter for [`LOSS_NORM_OF_ITEM`] (`ChoiceParam::field(…, "item")`).
pub const LOSS_NORM_OF_ITEM_PARAM: &str = "@lossNormOfItem";

/// What a norm of natural loss is a percentage of (the field «Вид бази» of the card).
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LossBase {
    /// A shop: a percentage of the turnover at sale prices between two counts (наказ № 88,
    /// дод. 1–2; Інструкція п. 5, 9).
    #[value(
        code = "RETAIL_TURNOVER",
        label = "% до товарообороту (магазин, наказ № 88, дод. 1–2)"
    )]
    RetailTurnover,
    /// A warehouse: a percentage of the quantity issued between two counts, by the term of
    /// storage (наказ № 88, дод. 3–4, п. 4 дод. 4).
    #[value(
        code = "WAREHOUSE_ISSUED",
        label = "% до кількості відпущеного (склад, наказ № 88, дод. 3–4)"
    )]
    WarehouseIssued,
    /// Grain: the biological and mechanical losses by the culture, the place and the term of
    /// storage (наказ Мінагрополітики від 12.06.2019 № 316, Порядок розрахунку z0743-19).
    #[value(
        code = "GRAIN_316",
        label = "Зерно: біологічні й механічні втрати (наказ № 316)"
    )]
    Grain316,
    /// Petroleum products: a percentage of the quantity of each receipt and issue operation, plus a
    /// percentage per day of the actual daily balances of the storage, by season (постанова КМУ від
    /// 05.08.2020 № 686).
    #[value(
        code = "PETROLEUM_686",
        label = "Нафтопродукти: за операціями й зберіганням (постанова № 686)"
    )]
    Petroleum686,
}

/// A natural loss norm in effect (a card of the norms catalog). The percentage applies to the bases
/// of a shop and of a warehouse; the norms of grain and of petroleum products are computed by the
/// formulas of their acts from the fields of the card (the percentage is zero here).
#[derive(Debug, Clone, PartialEq)]
pub struct LossNorm {
    pub id: Id,
    pub name: String,
    /// The item group the norm is set for.
    pub group: Id,
    pub base: LossBase,
    /// The warehouse the norm is set for; `None` means every warehouse.
    pub warehouse: Option<Id>,
    /// The percentage of the base (4 decimals).
    pub percent: Percent,
    pub valid_from: Option<Date>,
    pub valid_to: Option<Date>,
    /// The act that sets the norm, as text on the card for the print form («Наказ … № …»), not a
    /// reference.
    pub basis: String,
}

/// The enterprise's norms of natural loss.
#[engine_macros::scoped]
pub trait NaturalLossNorms: Send + Sync {
    /// The norm on a card; an error if the card names no item group.
    fn load(&self, ctx: &dyn PostingReads, id: &Id) -> Result<LossNorm>;

    /// The `base` norms in effect on `date` for `warehouse`, one norm per item group: a card for
    /// this warehouse comes before a card without a warehouse, then the latest «Діє з» wins. A card
    /// whose «Діє по» is before the date is not in effect.
    fn in_effect(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        date: Date,
        base: LossBase,
        warehouse: Option<Id>,
    ) -> Result<Vec<LossNorm>>;

    /// The regrading offset group of an item (the field «Група заліку пересортиці» of its card,
    /// owned by the same module as the norms). The shortages and surpluses of items of one group
    /// found by one count are offset before the natural loss is applied (Положення про
    /// інвентаризацію, наказ Мінфіну від 02.09.2014 № 879, розд. IV п. 4 абз. 4, п. 5). `None` if
    /// the item has no group, so it is not offset.
    fn regrading_group(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        item: &Id,
    ) -> Result<Option<String>>;
}

/// The groups of an item from the item itself up to the root (`[item, parent, grandparent…]`).
pub fn item_ancestors(ctx: &dyn crate::posting::BoundedReads, item: &Id) -> Result<Vec<Id>> {
    let mut out = vec![*item];
    let mut current = ctx.catalog_item_opt(item)?;
    while let Some(it) = current {
        let Some(parent) = it.parent else { break };
        if out.contains(&parent) {
            break;
        }
        out.push(parent);
        current = ctx.catalog_item_opt(&parent)?;
    }
    Ok(out)
}

/// The norm that applies to an item: the norm of its deepest group (наказ № 88: a norm is set
/// for a group of goods).
pub fn norm_of_item<'n>(
    ctx: &dyn crate::posting::BoundedReads,
    norms: &'n [LossNorm],
    item: &Id,
) -> Result<Option<&'n LossNorm>> {
    for group in item_ancestors(ctx, item)?.iter().skip(1) {
        if let Some(n) = norms.iter().find(|n| n.group == *group) {
            return Ok(Some(n));
        }
    }
    Ok(None)
}
