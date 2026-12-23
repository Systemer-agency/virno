//! `infobase.derived.rebuild {id}`: rebuilds every derived table of a database (`drv_*`) from the
//! books in one transaction under the database's exclusive lock, like
//! `ledgerd bases derived rebuild`. Primary data and entries are not changed.

use engine::Error;
use serde::Serialize;

use super::derived_check::{ACCESS, DerivedInput};
use crate::usecases::{Ctx, ServerUseCase};

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DerivedRebuildOutput {
    /// The declarations rebuilt (their tables).
    pub rebuilt: Vec<String>,
    /// How long the rebuild held the database, in milliseconds (named like the durations in other
    /// responses; API examples omit it because it differs from run to run).
    pub duration_ms: u64,
}

#[derive(Default)]
pub struct InfobaseDerivedRebuild;

impl ServerUseCase for InfobaseDerivedRebuild {
    const NAME: &'static str = "infobase.derived.rebuild";
    const ACCESS: crate::usecases::ServerAccess = ACCESS;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    /// Why there is no screen for it (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Службова перебудова похідних даних після оновлення програми чи відновлення бази — для адміністратора програми через API",
    );
    const DESCRIPTION: &'static str = "Перебудовує всі похідні дані бази з книги однією транзакцією; первинних даних і проводок не змінює";
    const TITLE: Option<&'static str> = Some("Перебудова похідних даних бази");
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["infobase.derived.check"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = DerivedInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = DerivedRebuildOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: DerivedInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<DerivedRebuildOutput, Error> {
        let dir = ctx.services().bases()?;
        dir.entry(&input.id)?;
        ctx.require_session_in(&input.id)?;
        let app = ctx.app();
        let started = std::time::Instant::now();
        let rebuilt = ctx.with_base_write(&input.id, |conn| {
            engine::storage::tiers::rebuild_all(app, conn)
        })?;
        Ok(DerivedRebuildOutput {
            rebuilt: rebuilt.into_iter().map(String::from).collect(),
            // saturate: a rebuild does not last 584 million years
            duration_ms: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
        })
    }
}
