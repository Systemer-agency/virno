//! `infobase.reset {id, confirm, mode, template?, year?, serverPassword?}` → `{backup}`. Requires a
//! session in this database, or the server administrator with their password (for a database nobody
//! can enter; the reset then runs as «Система»).
//!
//! The reset holds the database mutex in the pool for its whole run (that database's requests wait,
//! other databases are not affected) and closes the connection at the end, so the next request
//! opens the rebuilt database afresh.
//!
//! This is the only way to wipe a database. `confirm` must equal the database name (case and
//! surrounding spaces ignored), otherwise error 1001 and nothing changes. A backup
//! `…_before-reset.db` is made first, and if it fails, there is no reset. The engine reset
//! (`system.reset`, atomic: re-initialization and demo data commit together or not at all) then
//! leaves the chart of accounts, the reference data and the regulated parameters, plus the demo
//! company when `mode = template`. The event is recorded in `pri_core_audit_entries` of the new
//! database with the backup name.
//!
//! `volume: "SMOKE" | "FULL"` (with `through`) resets to the setup of a demo database with volume
//! (`system.reset {volume, months: 0}`, seeded live, since only `infobase.create` uses an image)
//! and returns `seeding`; the client continues with `infobase.demo.extend` as after creation.

use engine::usecase::{Consent, Irreversibility};
use engine::{App, Error};
use rusqlite::Connection;
use serde::Serialize;
use serde_json::json;

use super::check_confirm;
use crate::backups::{self, Reason};
use crate::templates::{self, ResetMode};
use crate::usecases::{Ctx, ServerUseCase};
use engine::demo::Volume;

engine::input! {
    pub struct ResetInput {
        id: ["trim", "required", "string"],
        confirm: ["required", "string"],
        mode: ["required", {"one_of": ResetMode}],
        template: ["trim", "string"],
        year: "positive_integer",
        volume: ["trim", {"one_of": Volume}],
        through: ["trim", "string"],
        force: "boolean",
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct ResetOutput {
    /// The backup made before the reset (file name in `backups/<id>/`).
    pub backup: String,
    /// After a reset to a demo database with volume, how far it is seeded (setup only); continue
    /// with `infobase.demo.extend`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub seeding: Option<templates::Seeding>,
}

#[derive(Default)]
pub struct Reset;

impl ServerUseCase for Reset {
    const NAME: &'static str = "infobase.reset";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::InBaseOrServerAdmin(&engine::access::ADMIN_BASES);
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Refused("OTHER_SESSIONS"),
    ];
    const CONSENT: Consent = Consent::Irreversible(
        "Скинути базу: усі дані бази буде видалено (перед цим робиться резервна копія). Підтвердьте назвою бази",
        Irreversibility::WipesBase,
    );
    const DESCRIPTION: &'static str = "Скидає базу після резервної копії: порожня або демо-шаблон";
    const TITLE: Option<&'static str> = Some("Скидання бази");
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = ResetInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = ResetOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ResetInput, ctx: &mut Ctx<'_>) -> Result<ResetOutput, Error> {
        let dir = ctx.services().bases()?;
        let entry = dir.entry(&input.id)?;
        check_confirm(&entry, &input.confirm)?;
        ctx.require_session_in(&input.id)?;
        let force = input.force == Some(true);
        // The caller's session in this database; the server administrator resets a database without
        // one (`Ctx::server_admin`), as «Система».
        let me = ctx.who().cloned().filter(|s| s.base == input.id);
        let actor = match &me {
            Some(s) => s.actor(),
            None => engine::Actor::system().clone(),
        };
        let template = match input.mode.get() {
            ResetMode::Empty => templates::EMPTY.to_string(),
            ResetMode::Template => input
                .template
                .clone()
                .filter(|t| t != templates::EMPTY)
                .ok_or_else(|| Error::field("template", "Оберіть шаблон демо-підприємства"))?,
        };
        let available = super::templates(ctx)?;
        templates::check_reference_data(ctx.app(), &template, false)?;
        let volume = templates::parse_volume(input.volume.map(|v| v.get()))
            .filter(|_| template != templates::EMPTY);
        let through = input
            .through
            .clone()
            .filter(|t| !t.is_empty() && volume.is_some());
        let year = match volume {
            Some(_) => {
                templates::check_volume(&available, &template, input.year)?;
                templates::target(through.as_deref(), ctx.app().today())?;
                None
            }
            None => templates::resolve(&available, &template, input.year)?,
        };
        let app = ctx.app();
        let services = ctx.services();
        let ctx_ref = &*ctx;
        let backup = services.with_base_exclusive(app, &input.id, |conn| {
            // Under the same mutex as the reset: check that the caller's session is still open, and
            // reject or end other users' sessions while nobody can log in.
            if let Some(s) = &me {
                services
                    .auth
                    .resolve_hash(conn, &input.id, &s.token_hash, false)?;
            }
            super::end_others_on(ctx_ref, conn, &input.id, force, "BASE_RESET", true)?;
            let file = dir.file_of(&input.id)?;
            let backup = backups::create(&file, dir.layout(), &input.id, &Reason::BeforeReset)
                .map_err(|e| {
                    Error::business(format!(
                        "Резервну копію перед скиданням не створено ({e}); базу не скинуто"
                    ))
                })?;
            let seeding = match volume {
                Some(v) => {
                    reset_volume(app, conn, &actor, &template, v, through.as_deref())?;
                    templates::seeding_of(app, conn, through.as_deref(), app.today(), false)?
                }
                None => {
                    reset_database(app, conn, &actor, &available, &template, year)?;
                    None
                }
            };
            // Write the database identity: the reset re-created `sys_core_base_meta`.
            super::write_identity(
                conn,
                &crate::registry::BaseEntry {
                    template: template.clone(),
                    ..entry.clone()
                },
            )?;
            // Whoever reset the database stays logged in (users survive the reset).
            if let Some(s) = &me {
                services.auth.write(conn, |tx| tx.reinsert(s))?;
            }
            app.write_base_event(
                conn,
                &actor,
                "infobase.reset",
                "RESET",
                json!({"fromBackup": backup, "template": template, "year": year,
                       "volume": volume.map(|v| v.code())}),
            )?;
            // Clients polling the database start over: a new generation (the reset already made
            // one; this one covers the demo data seeded after it) and «*».
            app.record_base_replaced(conn, &actor, "RESET")?;
            Ok((backup, seeding))
        })?;
        let (backup, seeding) = backup;
        dir.update(|r| {
            if let Some(e) = r.get_mut(&input.id) {
                e.template = template.clone();
                e.template_year = year;
                e.seeding = seeding.clone();
            }
            Ok(())
        })?;
        dir.record(&super::event(
            ctx,
            crate::catalog::journal::Action::BaseReset,
            &input.id,
            &entry.name,
            json!({"backup": backup, "template": template, "year": year,
                   "volume": volume.map(|v| v.code())}),
        ));
        tracing::info!(base = %input.id, %backup, "базу скинуто");
        Ok(ResetOutput { backup, seeding })
    }
}

/// Re-creates the database with the setup of the volume database of `template`
/// (`infobase.demo.extend` then adds the months).
fn reset_volume(
    app: &App,
    conn: &mut Connection,
    actor: &engine::Actor,
    template: &str,
    volume: engine::demo::Volume,
    through: Option<&str>,
) -> Result<(), Error> {
    let mut params = json!({"seedDemo": true, "template": template, "volume": volume.code(),
                            "months": 0});
    if let Some(t) = through {
        params["through"] = json!(t);
    }
    app.call_as(conn, actor, "system.reset", params)?;
    Ok(())
}

/// Re-creates the database: empty, or with the demo company of `template` for `year`.
fn reset_database(
    app: &App,
    conn: &mut Connection,
    actor: &engine::Actor,
    available: &[templates::Template],
    template: &str,
    year: Option<i32>,
) -> Result<(), Error> {
    match year {
        // For any template, the reset and `demo.seed` share one engine savepoint, so a failed seed
        // keeps the previous database (the `before-reset` backup exists anyway).
        Some(y) => {
            app.call_as(
                conn,
                actor,
                "system.reset",
                json!({"seedDemo": true, "template": template, "year": y}),
            )?;
            let t = available.iter().find(|t| t.code == template);
            templates::apply_working_period(app, conn, t, y)?;
        }
        None => {
            app.call_as(conn, actor, "system.reset", json!({}))?;
        }
    }
    Ok(())
}
