//! `statements.shareEvents.get {org, year?}` — the share capital events of a joint-stock company
//! (register `share_capital_events`) and the inputs of section IV of form 2 for `year`
//! (П(С)БО 24 «Прибуток на акцію»).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::queries::store::{self, ShareEventRow, ShareSettings};

engine::input! {
    #[derive(Debug)]
    pub struct ShareEventsInput {
        org: ["required", "uuid"],
        year: ["integer"],
    }
}

/// The share capital events of the organization and the settings of a year.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsShareEvents")]
pub struct ShareEventsOutput {
    pub events: Vec<ShareEventRow>,
    /// Potential ordinary shares and preferred dividends of `year` (`null` without `year`).
    pub settings: Option<ShareSettings>,
}

pub struct ShareEventsGet;

impl Query for ShareEventsGet {
    const NAME: &'static str = "statements.shareEvents.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Події акціонерного капіталу і дані розділу IV форми № 2 (НП(С)БО 24)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("year", "Рік")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ShareEventsInput;
    type Output = ShareEventsOutput;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ShareEventsInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ShareEventsOutput> {
        super::require_legal_org(ctx, &input.org)?;
        let events = store::share_events(ctx, &input.org)?;
        let settings = match input.year {
            Some(y) => Some(store::share_settings(
                ctx,
                &input.org,
                super::check_year(y)?,
            )?),
            None => None,
        };
        Ok(ShareEventsOutput { events, settings })
    }
}
