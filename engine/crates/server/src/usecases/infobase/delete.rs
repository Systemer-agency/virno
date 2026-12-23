//! `infobase.delete {id, confirm, serverPassword?}` → `{trashPath}`: backs the database up and
//! moves it to `trash/` (deleted permanently after 30 days). It takes a session in this database
//! (1007 `WRONG_BASE` otherwise), or the server administrator with their password and no session,
//! for a database nobody can enter (an older epoch, a damaged file, no users). The database's
//! sessions are ended first (other users' only with `force`), including the deleter's own. Its pool
//! connection is closed, and its requests wait until the database is gone, then get 1007 because it
//! no longer exists.

use engine::Error;
use engine::usecase::{Consent, Irreversibility};
use serde::Serialize;

use super::check_confirm;
use crate::backups::{self, Reason};
use crate::directory::io_error;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct DeleteInput {
        id: ["trim", "required", "string"],
        confirm: ["required", "string"],
        force: "boolean",
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DeleteOutput {
    /// Where the database is now, relative to the data directory (`trash/<id>-<time>`).
    pub trash_path: String,
    /// The backup made before the deletion.
    pub backup: Option<String>,
}

#[derive(Default)]
pub struct Delete;

impl ServerUseCase for Delete {
    const NAME: &'static str = "infobase.delete";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::InBaseOrServerAdmin(&engine::access::ADMIN_BASES);
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Refused("OTHER_SESSIONS"),
    ];
    const CONSENT: Consent = Consent::Irreversible(
        "Видалити базу з переліку й з диска (резервні копії лишаються)",
        Irreversibility::DeletesBase,
    );
    const DESCRIPTION: &'static str = "Переносить базу в кошик після резервної копії";
    const TITLE: Option<&'static str> = Some("Видалення бази");
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = DeleteInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = DeleteOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: DeleteInput, ctx: &mut Ctx<'_>) -> Result<DeleteOutput, Error> {
        // Requires a session in this very database: a session of another one gets `WRONG_BASE`,
        // regardless of what the user may do there, unless the server administrator password was
        // given (`Ctx::server_admin`).
        ctx.require_session_in(&input.id)?;
        let dir = ctx.services().bases()?;
        check_confirm(&dir.entry(&input.id)?, &input.confirm)?;
        let services = ctx.services();
        let force = input.force == Some(true);
        let me = ctx.who().cloned().filter(|s| s.base == input.id);
        // Everything happens under the database mutex, on its closed file: other users' sessions
        // are checked (and ended) while nobody can log in, and the database is not migrated for
        // this, since it is about to be deleted.
        let done = services.pool.with_closed(&input.id, || {
            let entry = dir.entry(&input.id)?;
            check_confirm(&entry, &input.confirm)?;
            let file = dir.layout().resolve(&entry.file);
            let backup = if file.is_file() {
                let (mut conn, current) = dir.open_closed(ctx.app(), &input.id)?;
                let made = (|| {
                    if let Some(me) = &me {
                        // The deleter's own session must still be open.
                        services.auth.resolve_hash(&mut conn, &input.id, &me.token_hash, false)?;
                    }
                    super::end_others_on(ctx, &mut conn, &input.id, force, "BASE_DELETE", current)?;
                    // The deleter's own session in this database ends too.
                    if let Some(me) = &me {
                        crate::usecases::session::end_on(
                            ctx.app(),
                            services,
                            &mut conn,
                            me,
                            "BASE_DELETE",
                            &me.actor(),
                            current,
                        )?;
                    }
                    backups::create(&file, dir.layout(), &input.id, &Reason::BeforeDelete).map_err(
                        |e| {
                            Error::business(format!(
                                "Резервну копію перед видаленням не створено ({e}); базу не видалено"
                            ))
                        },
                    )
                })();
                crate::pool::close(conn);
                Some(made?)
            } else {
                None
            };
            let trash_path = if dir.layout().base_dir(&input.id).exists() {
                backups::move_to_trash(dir.layout(), &input.id)
                    .map_err(|e| io_error("перенесення бази в кошик", &e))?
            } else {
                String::new()
            };
            let event = super::event(
                ctx,
                crate::catalog::journal::Action::BaseDeleted,
                &input.id,
                &entry.name,
                serde_json::json!({"trash": trash_path, "backup": backup}),
            );
            dir.update_recording(&event, |r| {
                r.remove(&input.id);
                Ok(())
            })?;
            Ok::<_, Error>((trash_path, backup))
        });
        let (trash_path, backup) = done?;
        tracing::info!(base = %input.id, %trash_path, "базу перенесено в кошик");
        Ok(DeleteOutput { trash_path, backup })
    }
}
