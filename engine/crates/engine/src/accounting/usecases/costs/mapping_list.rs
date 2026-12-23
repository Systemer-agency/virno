//! `costs.mapping.list {org, date?}` returns the rows of an organization's «Відповідність витрат
//! класу 8»: those in force on `date`, or, without a date, every change of every row by its date.

use chrono::NaiveDate;
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::access::ProcAction;
use crate::accounting::costs::{MAPPING_PROCESSOR, MappingRow, history, in_force};
use crate::error::Result;
use crate::kinds::Organization;
use crate::typed::Kind;
use crate::usecase::{Access, Query};

crate::input! {
    #[derive(Debug)]
    pub struct MappingListInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

/// The table rows.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct MappingListOutput {
    #[schemars(with = "String")]
    pub org: Id,
    /// The date the rows are in force on; none means every change.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub date: Option<NaiveDate>,
    pub rows: Vec<MappingRow>,
}

pub struct MappingList;

impl Query for MappingList {
    const NAME: &'static str = "costs.mapping.list";
    const ACCESS: Access = Access::processor(MAPPING_PROCESSOR, ProcAction::View);
    const DESCRIPTION: &'static str = "Відповідність витрат класу 8: рядки на дату чи всі зміни";
    type Speed = crate::usecase::Fast;
    type Input = MappingListInput;
    type Output = MappingListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<MappingListOutput>()
    }

    fn execute(
        &self,
        input: MappingListInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<MappingListOutput> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        let date = input.date.map(|d| d.into_inner());
        let rows = match date {
            Some(d) => in_force(ctx, &input.org, d)?,
            None => history(ctx, &input.org)?,
        };
        Ok(MappingListOutput {
            org: *input.org,
            date,
            rows,
        })
    }
}
