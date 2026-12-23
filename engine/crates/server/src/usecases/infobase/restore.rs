//! `infobase.restore {id, backup, confirm}` → `{backup, restored}`: replaces a database with one of
//! its backups. The current state is backed up first (`…_before-restore.db`), so the restore itself
//! can be undone. A backup made by an older version is upgraded when the database is opened (with
//! its own `before-upgrade` copy); if the restored file cannot be opened, the previous state is put
//! back. The database is closed in the pool for the whole restore: its requests wait and then open
//! the restored file, so no connection ever sees the file replaced under it. All sessions in the
//! restored copy are ended except the restorer's. The database's users keep the rights they have
//! today: a revoked agent token stays revoked, a disabled user stays disabled, and the roles are as
//! they are now (`engine::users::keep_withdrawn`).

use std::path::Path;

use engine::Error;
use engine::usecase::{Consent, Irreversibility};
use serde::Serialize;
use serde_json::json;

use super::check_confirm;
use crate::backups::{self, Reason};
use crate::directory::io_error;
use crate::pool::close;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct RestoreInput {
        id: ["trim", "required", "string"],
        backup: ["trim", "required", "string"],
        confirm: ["required", "string"],
        force: "boolean",
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RestoreOutput {
    /// The backup of the state before the restore.
    pub backup: String,
    /// The backup the database was restored from.
    pub restored: String,
}

#[derive(Default)]
pub struct Restore;

impl ServerUseCase for Restore {
    const NAME: &'static str = "infobase.restore";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Refused("OTHER_SESSIONS"),
    ];
    const CONSENT: Consent = Consent::Irreversible(
        "Відновити базу з резервної копії: поточні дані бази буде замінено",
        Irreversibility::ReplacesBase,
    );
    const DESCRIPTION: &'static str =
        "Відновлює базу з резервної копії після копії поточного стану";
    const TITLE: Option<&'static str> = Some("Відновлення бази з резервної копії");
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["infobase.backup.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = RestoreInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = RestoreOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RestoreInput, ctx: &mut Ctx<'_>) -> Result<RestoreOutput, Error> {
        let app = ctx.app();
        let services = ctx.services();
        ctx.require_session_in(&input.id)?;
        let dir = services.bases()?;
        check_confirm(&dir.entry(&input.id)?, &input.confirm)?;
        let force = input.force == Some(true);
        let me = ctx.who().cloned();
        let actor = ctx.actor();
        let layout = dir.layout().clone();
        let Some(source) = backups::path_of(&layout, &input.id, &input.backup) else {
            return Err(Error::field(
                "backup",
                format!("Резервну копію «{}» не знайдено", input.backup),
            ));
        };
        let failed = |e: Error| {
            Error::business(format!(
                "Базу не відновлено: копію «{}» не вдалося відкрити ({e}). Попередній стан повернуто",
                input.backup
            ))
        };
        let ctx_ref = &*ctx;
        let before = services.pool.with_closed(&input.id, || {
            let entry = dir.entry(&input.id)?;
            let target = layout.resolve(&entry.file);
            // The state before the restore, read from the closed (checkpointed) file without
            // migrating it: check that the restorer's session is still open, reject or end other
            // users' sessions (nobody can log in meanwhile), export its users (the restorer stays a
            // user of the restored copy) and back it up.
            let (mut conn, current) = dir.open_closed(app, &input.id)?;
            let checked = (|| {
                if let Some(s) = &me {
                    services
                        .auth
                        .resolve_hash(&mut conn, &input.id, &s.token_hash, false)?;
                }
                super::end_others_on(
                    ctx_ref,
                    &mut conn,
                    &input.id,
                    force,
                    "BASE_RESTORE",
                    current,
                )
            })();
            if let Err(e) = checked {
                close(conn);
                return Err(e);
            }
            let users = engine::users::export_users(&conn).unwrap_or_else(|e| {
                tracing::warn!(base = %input.id, "користувачів бази не прочитано: {e}");
                Vec::new()
            });
            // Restore exists for damaged databases: if the roles cannot be read, those of the copy
            // are used, and the log says so.
            let access = match engine::platform::access::store::export(&conn) {
                Ok(access) => Some(access),
                Err(e) => {
                    tracing::warn!(base = %input.id, "ролей бази не прочитано, лишаються ролі з копії: {e}");
                    None
                }
            };
            let made = backups::create(&target, &layout, &input.id, &Reason::BeforeRestore);
            close(conn);
            let before = made.map_err(|e| {
                Error::business(format!(
                    "Резервну копію поточного стану не створено ({e}); базу не відновлено"
                ))
            })?;
            let previous = layout.backups_dir(&input.id).join(&before);
            replace_database(&source, &target)?;
            // Opening the copy now checks its schema (and upgrades an older one).
            let mut conn = match dir.open_base(app, &input.id) {
                Ok(conn) => conn,
                Err(e) => {
                    replace_database(&previous, &target)?;
                    return Err(failed(e));
                }
            };
            let me_user = me.as_ref().map(|s| s.user_id);
            let event = json!({"backup": input.backup, "before": before});
            // Writes the users, the sessions and their presence marks, the journal, and the new
            // generation with «*» for the clients polling the database in one transaction.
            let done = services.auth.write(&mut conn, |tx| {
                let mine: Vec<_> = users
                    .iter()
                    .filter(|u| Some(u.id) == me_user)
                    .cloned()
                    .collect();
                engine::users::import_users(tx.conn(), &mine)?;
                tx.end_all("BASE_RESTORE")?;
                if let Some(s) = &me {
                    tx.reinsert(s)?;
                }
                let conn = tx.conn();
                let withdrawn = engine::users::keep_withdrawn(
                    app,
                    conn,
                    &users,
                    access.as_ref(),
                    &actor.user_id,
                )?;
                engine::platform::presence::remove_ended(conn)?;
                app.write_base_event(conn, &actor, "infobase.restore", "RESTORE", event)?;
                app.record_base_replaced(conn, &actor, "RESTORED")?;
                Ok::<_, Error>(withdrawn)
            });
            close(conn);
            let withdrawn = match done {
                Ok(withdrawn) => withdrawn,
                // The copy without these writes would serve its old sessions.
                Err(e) => {
                    replace_database(&previous, &target)?;
                    return Err(failed(e));
                }
            };
            Ok::<_, Error>((before, withdrawn))
        })?;
        let (before, withdrawn) = before;
        tracing::info!(
            base = %input.id,
            from = %input.backup,
            tokens = withdrawn.tokens,
            people = withdrawn.people,
            roles = withdrawn.roles,
            "базу відновлено з резервної копії; ролі людей, вимкнені користувачі й відкликані токени агентів лишилися сьогоднішні"
        );
        if let Ok(entry) = dir.entry(&input.id) {
            dir.record(&super::event(
                ctx,
                crate::catalog::journal::Action::BaseRestored,
                &input.id,
                &entry.name,
                serde_json::json!({"backup": input.backup, "before": before}),
            ));
        }
        Ok(RestoreOutput {
            backup: before,
            restored: input.backup,
        })
    }
}

/// Replaces the closed database `target` with `source`: writes the copy next to the target and
/// renames it over the target. Stale `-wal` / `-shm` files of the old database are removed first,
/// since another database's WAL must never be applied to the copy.
fn replace_database(source: &Path, target: &Path) -> Result<(), Error> {
    let with_suffix = |s: &str| {
        let mut p = target.as_os_str().to_owned();
        p.push(s);
        std::path::PathBuf::from(p)
    };
    let tmp = with_suffix(".restore");
    std::fs::copy(source, &tmp).map_err(|e| io_error("копіювання резервної копії", &e))?;
    // Flush the copy to disk before it replaces the database: a crash after the rename must not
    // leave a database of unwritten pages.
    if let Err(e) = std::fs::File::open(&tmp).and_then(|f| f.sync_all()) {
        crate::paths::discard_file(&tmp);
        return Err(io_error("запис резервної копії на диск", &e));
    }
    for stale in [with_suffix("-wal"), with_suffix("-shm")] {
        match std::fs::remove_file(&stale) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => {
                crate::paths::discard_file(&tmp);
                return Err(io_error("видалення журналу WAL старої бази", &e));
            }
        }
    }
    std::fs::rename(&tmp, target).map_err(|e| io_error("заміна файлу бази", &e))?;
    Ok(())
}
