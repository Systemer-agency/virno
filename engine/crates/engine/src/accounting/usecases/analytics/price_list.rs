//! `analytics.price.list {org, costObject}` returns «Ціна об'єкта витрат» with its dates: the price
//! without VAT from each date, or `null` if there is no price from that date.

use chrono::NaiveDate;
use kernel::{Amount, Id};
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::kinds::Organization;
use crate::platform::analytics::prices;
use crate::typed::{AnyItemRef, Kind};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct PriceListInput {
        org: ["required", "uuid"],
        costObject: ["required", "uuid"],
    }
}

/// The price of the object from a date.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PriceView {
    pub valid_from: NaiveDate,
    /// Without VAT; `null` if the object has no price from the date.
    #[schemars(with = "Option<String>")]
    pub price: Option<Amount>,
}

/// The prices of a cost object in an organization, by date.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct PriceListOutput {
    #[schemars(with = "String")]
    pub org: Id,
    #[schemars(with = "String")]
    pub cost_object: Id,
    pub records: Vec<PriceView>,
}

/// The prices of `object` in `org`, as the API returns them.
pub(crate) fn prices_of(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    object: AnyItemRef,
) -> Result<PriceListOutput> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let records = prices::history(ctx, org, object)?
        .into_iter()
        .map(|p| PriceView {
            valid_from: p.from,
            price: p.price,
        })
        .collect();
    Ok(PriceListOutput {
        org: *org,
        cost_object: object.id(),
        records,
    })
}

pub struct PriceList;

impl Query for PriceList {
    const NAME: &'static str = "analytics.price.list";
    /// `READ` of «Об'єкти аналітики», as the card of the object (the group «Об'єкт витрат»).
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Read,
        crate::usecase::Target::Id("costObject"),
    );
    const DESCRIPTION: &'static str = "Ціна об'єкта витрат з дати";
    const DETAILS: &'static str = "Ціна об'єкта витрат без ПДВ (загальний дохід за договором, ціна етапу), кожна — з датою, з якої діє; без ціни — з дати ціни немає.";
    type Speed = crate::usecase::Fast;
    type Input = PriceListInput;
    type Output = PriceListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<PriceListOutput>()
    }

    fn execute(
        &self,
        input: PriceListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<PriceListOutput> {
        prices_of(ctx, &input.org, AnyItemRef(*input.cost_object))
    }
}
