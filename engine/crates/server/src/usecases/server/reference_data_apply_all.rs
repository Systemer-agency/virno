//! `server.referenceData.applyAll {serverPassword?}` («Застосувати до всіх баз»): a database for
//! which the store has a newer set of reference data is not current (`App::is_current`), so the
//! server queue brings every such database in the catalog up to date one at a time, as after a
//! program upgrade (`crate::upgrade`). Progress shows as database states in the list; a call to a
//! database being updated gets 1009 `UPGRADING`.

use engine::Error;
use engine::usecase::NoInput;

use crate::usecases::{Ctx, ServerUseCase};

/// What was started.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ApplyAllStarted {
    /// At least one database is waiting for the sets, and the queue applies them.
    pub started: bool,
}

#[derive(Default)]
pub struct ReferenceDataApplyAll;

impl ServerUseCase for ReferenceDataApplyAll {
    const NAME: &'static str = "server.referenceData.applyAll";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str = "Застосувати довідкові дані до всіх баз";
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    type Input = NoInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = ApplyAllStarted;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<ApplyAllStarted, Error> {
        let services = ctx.services();
        let started = match services.job_server() {
            Some(server) => crate::upgrade::start_on(services, ctx.app(), server, false),
            None => false,
        };
        // Writes to the server journal, since this is a server action, not a database one.
        services.bases()?.record(
            &crate::catalog::journal::Event::of_call(
                crate::catalog::journal::Action::ReferenceDataChanged,
                ctx.caller(),
                ctx.who(),
            )
            .details(serde_json::json!({"applyAll": true, "started": started})),
        );
        Ok(ApplyAllStarted { started })
    }
}
