//! `infobase.derived.check {id}`: compares the derived data of a database
//! (`engine::storage::tiers`) with a fresh computation from the books, like
//! `ledgerd bases derived check`. The derived data are the `drv_*` tables the program computes from
//! the books: the monthly turnovers of accounts and registers, the closed-month fingerprint checks
//! and the costing checkpoints. `infobase.derived.rebuild` rebuilds them. There is no `clear`
//! method: a cleared database is rebuilt at its next opening, so one the server keeps open would
//! read empty totals until then.

use engine::Error;
use serde::Serialize;

use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct DerivedInput {
        id: ["trim", "required", "string"],
    }
}

/// The state of one derived data declaration.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DerivedRow {
    /// The table that names the declaration (`drv_core_gl_totals`).
    pub name: String,
    /// What it is («Обороти рахунків за місяцями»).
    pub title: String,
    /// The declaration's version in this build.
    pub version: u32,
    /// The version the database holds; absent if not built.
    pub built: Option<u32>,
    /// When it was built (UTC).
    pub built_at: Option<String>,
    /// Whether the database holds it at this version and it matches the books.
    pub ok: bool,
    /// The differences from a fresh computation from the books, described in words.
    pub problems: Vec<String>,
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct DerivedCheckOutput {
    /// Whether every declaration is built at its current version and matches the books.
    pub ok: bool,
    pub derived: Vec<DerivedRow>,
}

/// The access for both methods: database administration, in the database itself.
pub(super) const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
    &engine::access::ADMIN_BASES,
    crate::usecases::Origin::Any,
);

#[derive(Default)]
pub struct InfobaseDerivedCheck;

impl ServerUseCase for InfobaseDerivedCheck {
    const NAME: &'static str = "infobase.derived.check";
    const ACCESS: crate::usecases::ServerAccess = ACCESS;
    const READ_ONLY: bool = true;
    /// The books of the whole database are computed again.
    const SPEED: engine::usecase::Speed = engine::usecase::Speed::SlowOnLargeData;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const DESCRIPTION: &'static str = "Звіряє похідні дані бази (обороти рахунків і регістрів за місяцями та інші таблиці drv_*) з перерахунком з книги";
    const TITLE: Option<&'static str> = Some("Перевірка похідних даних бази");
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["infobase.derived.rebuild"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = DerivedInput;
    type Output = DerivedCheckOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: DerivedInput, ctx: &mut Ctx<'_>) -> Result<DerivedCheckOutput, Error> {
        let dir = ctx.services().bases()?;
        dir.entry(&input.id)?;
        ctx.require_session_in(&input.id)?;
        let app = ctx.app();
        let states = ctx.with_base_read(&input.id, |conn| {
            engine::storage::tiers::check_base(app, conn)
        })?;
        let derived: Vec<DerivedRow> = states
            .into_iter()
            .map(|s| DerivedRow {
                ok: s.is_sound(),
                name: s.name.to_string(),
                title: s.title.to_string(),
                version: s.version,
                built: s.built,
                built_at: s.built_at,
                problems: s.problems,
            })
            .collect();
        Ok(DerivedCheckOutput {
            ok: derived.iter().all(|d| d.ok),
            derived,
        })
    }
}
