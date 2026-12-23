//! `production.divisionSettings.get {org, date?}` returns the production settings of every division
//! of an organization in force on a date (default: today): closing level, WIP method, allocation
//! bases, normal capacity.

use engine::access::ProcAction;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;

use super::DIVISION_SETTINGS;
use crate::model::divisions::{DivisionSettings, all_settings};

engine::input! {
    #[derive(Debug)]
    pub struct DivisionSettingsInput {
        org: ["required", "uuid"],
        date: "date",
    }
}

pub struct DivisionSettingsGet;

impl Query for DivisionSettingsGet {
    const NAME: &'static str = DIVISION_SETTINGS;
    /// A method of the «Налаштування виробничих підрозділів» processor.
    const ACCESS: Access = Access::processor("production.divisionSettings.get", ProcAction::View);
    const DESCRIPTION: &'static str = "Налаштування виробничих підрозділів на дату";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DivisionSettingsInput;
    type Output = Vec<DivisionSettings>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DivisionSettingsInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<DivisionSettings>> {
        ctx.catalog_item_of(Organization::CODE, &input.org)?;
        let date = input
            .date
            .map(Valid::into_inner)
            .unwrap_or_else(|| ctx.today());
        all_settings(ctx, &input.org, date)
    }
}
