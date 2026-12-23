//! `system.reset {seedDemo?, template?, year?, volume?, through?, months?}` — re-creates the
//! database (demo only). With `seedDemo`, the demo data are seeded in the same savepoint as the
//! re-initialization, so a failed seed keeps the previous database. `template` names the demo
//! template (`demo_trade` by default; others are passed to `demo.seed {template, year}`). `volume`
//! (`SMOKE` / `FULL`), `through` and `months` are passed to `demo.seed` as they are: `months: 0`
//! resets to the setup of a volume database, which `demo.extend` then fills month by month; the
//! answer carries the seeding summary in `demo`.
//!
//! The dispatcher runs it itself (`App::call`) because re-initialization needs the connection
//! outside the request transaction. It validates the params with [`SystemResetInput`]; the use case
//! is registered for `rpc.discover` and never executes.

use serde::Serialize;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::demo::Volume;
use crate::usecase::{Command, Consent, Irreversibility};

crate::input! {
    #[derive(Debug)]
    pub struct SystemResetInput {
        seedDemo: "boolean",
        template: "string",
        year: "integer",
        volume: ["trim", {"one_of": Volume}],
        through: ["trim", "string"],
        months: ["integer", {"min_number": 0}],
    }
}

/// The database was recreated.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
pub struct SystemResetOutput {
    pub ok: bool,
    /// The answer of `demo.seed` (`DemoSeedSummary`) of a volume reset (`volume: SMOKE | FULL`);
    /// absent otherwise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub demo: Option<serde_json::Value>,
}

pub struct SystemReset;

/// An `ADMIN`-effect command whose handler never runs: registration marks it `Runs::ResetBase` and
/// the dispatcher recreates the database itself (its answer is [`SystemResetOutput`]), so the
/// receipt is empty.
impl Command for SystemReset {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Admin;
    const NAME: &'static str = "system.reset";
    /// Resetting this database (`admin_bases`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::ADMIN_BASES);
    const DESCRIPTION: &'static str = "Перестворює базу (лише для демо)";
    /// The reset is refused (the demo module is missing, other users work).
    const ERRORS: &'static [crate::usecase::ErrorCode] = &[crate::usecase::ErrorCode::Business];
    const TITLE: Option<&'static str> = Some("Скидання бази");
    const CONSENT: Consent = Consent::Irreversible(
        "Скинути базу до початкового стану: усі облікові дані буде видалено",
        Irreversibility::WipesBase,
    );
    type Input = SystemResetInput;
    type Output = ();

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<SystemResetOutput>()
    }

    fn execute(&self, _input: SystemResetInput, _ctx: &mut WriteCtx<'_>) -> Result<()> {
        Err(Error::internal("system.reset обробляється диспетчером"))
    }
}
