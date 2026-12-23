//! `analytics.derived.list {org, sourceItem}` returns the values derived from a catalog item, with
//! their dates. This is «Похідна аналітика з дати» on a card («проєкт Альфа → Напрям = Мобільні з
//! 01.09.2026»).

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::error::Result;
use crate::kinds::Organization;
use crate::platform::analytics::derived;
use crate::typed::{AnyItemRef, Kind};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct DerivedListInput {
        org: ["required", "uuid"],
        sourceItem: ["required", "uuid"],
    }
}

/// A value derived from the item from a date.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DerivedView {
    pub valid_from: NaiveDate,
    pub analytic_type: String,
    /// The name of the type as shown to the accountant.
    pub name: String,
    /// `null` if the item gives no value from the date.
    #[schemars(with = "Option<String>")]
    pub value: Option<Id>,
}

/// The values derived from an item of an organization, by date then by type.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DerivedListOutput {
    #[schemars(with = "String")]
    pub org: Id,
    #[schemars(with = "String")]
    pub source_item: Id,
    pub records: Vec<DerivedView>,
}

/// The values derived from `source` in `org`, as the API returns them.
pub(crate) fn derived_of(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    source: AnyItemRef,
) -> Result<DerivedListOutput> {
    ctx.catalog_item_of(Organization::CODE, org)?;
    let mut records = Vec::new();
    for r in derived::history(ctx, org, source)? {
        let code = r.analytic_type.as_str().to_string();
        let name = crate::accounting::analytics::types::type_name(ctx, &code)?;
        records.push(DerivedView {
            valid_from: r.from,
            analytic_type: code,
            name,
            value: r.value,
        });
    }
    Ok(DerivedListOutput {
        org: *org,
        source_item: source.id(),
        records,
    })
}

pub struct DerivedList;

impl Query for DerivedList {
    const NAME: &'static str = "analytics.derived.list";
    /// Requires `READ` on the catalog of the source item, the same as its card.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::owner(
        crate::usecase::OwnerAction::Read,
        crate::usecase::Target::Id("sourceItem"),
    );
    const DESCRIPTION: &'static str = "Похідна аналітика елемента з дати";
    const DETAILS: &'static str = "Значення видів аналітики, похідні від елемента довідника (об'єкта витрат, договору), кожне — з датою, з якої діє.";
    type Speed = crate::usecase::Fast;
    type Input = DerivedListInput;
    type Output = DerivedListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<DerivedListOutput>()
    }

    fn execute(
        &self,
        input: DerivedListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<DerivedListOutput> {
        derived_of(ctx, &input.org, AnyItemRef(*input.source_item))
    }
}
