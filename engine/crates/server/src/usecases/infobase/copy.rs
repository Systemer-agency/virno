//! `infobase.copy {id, name}` → `{id}`: creates a new database with a consistent copy of the source
//! (`VACUUM INTO`). Requires a session in the source (1007 `WRONG_BASE` otherwise). The source is
//! closed in the pool while it is copied (its requests wait, then reopen it); the copy is not
//! opened.

use engine::Error;

use super::{IdOutput, check_unique_name};
use crate::directory::io_error;
use crate::paths::Layout;
use crate::registry::{BaseEntry, now_rfc3339};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct CopyInput {
        id: ["trim", "required", "string"],
        name: ["trim", "required", {"max_length": 100}],
    }
}

#[derive(Default)]
pub struct Copy;

impl ServerUseCase for Copy {
    const NAME: &'static str = "infobase.copy";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const DESCRIPTION: &'static str = "Копіює базу в нову базу";
    const TITLE: Option<&'static str> = Some("Копіювання бази[ {name:quoted}]");
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = CopyInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = IdOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: CopyInput, ctx: &mut Ctx<'_>) -> Result<IdOutput, Error> {
        // The copy holds every document and user of the source, so a session in the source is
        // required.
        ctx.require_session_in(&input.id)?;
        let dir = ctx.services().bases()?;
        let source = dir.entry(&input.id)?;
        let id = dir.with_registry(|r| {
            check_unique_name(r, &input.name, None)?;
            let id = r.fresh_id(dir.layout(), &input.name);
            std::fs::create_dir_all(dir.layout().base_dir(&id))
                .map_err(|e| io_error("створення теки бази", &e))?;
            Ok(id)
        })?;
        let target_dir = dir.layout().base_dir(&id);
        let target = dir.layout().base_file(&id);
        // Checks for free space first, as a backup does, because a full disk stops every database
        // on the server.
        let size = crate::backups::base_size(&dir.layout().resolve(&source.file));
        if let Err(e) = crate::jobs::check_space(&target_dir, size) {
            crate::paths::discard_dir(&target_dir);
            return Err(Error::business(format!(
                "Копію бази «{}» не створено: {e}",
                source.name
            )));
        }
        // The source is closed in the pool (checkpointed, so the file holds the whole database) and
        // copied without migrating it.
        let copied = ctx.services().pool.with_closed(&source.id, || {
            store::open(dir.layout().resolve(&source.file)).and_then(|conn| {
                let r = store::backup_into(&conn, &target);
                if let Err((_, e)) = conn.close() {
                    tracing::warn!(base = %source.id, "з'єднання з базою-джерелом не закрито: {e}");
                }
                r
            })
        });
        let actor = ctx.actor();
        let entry = BaseEntry {
            id: id.clone(),
            name: input.name.clone(),
            file: Layout::base_file_relative(&id),
            template: source.template.clone(),
            template_year: source.template_year,
            created_at: now_rfc3339(),
            last_opened_at: None,
            app_version_created: env!("CARGO_PKG_VERSION").into(),
            schema_version: source.schema_version.clone(),
            seeding: source.seeding.clone(),
        };
        let registered = copied
            .map_err(|e| Error::business(format!("Копію бази «{}» не створено: {e}", source.name)))
            .and_then(|()| super::renew_copy(ctx.app(), &target, &actor, "copied", &entry))
            .and_then(|()| {
                let event = super::event(
                    ctx,
                    crate::catalog::journal::Action::BaseCopied,
                    &id,
                    &input.name,
                    serde_json::json!({"from": source.id}),
                );
                dir.update_recording(&event, |r| {
                    check_unique_name(r, &input.name, None)?;
                    r.remove(&id);
                    r.bases.push(entry.clone());
                    Ok(())
                })
            });
        if let Err(e) = registered {
            crate::paths::discard_dir(&target_dir);
            return Err(e);
        }
        tracing::info!(from = %source.id, base = %id, "копію бази створено");
        Ok(IdOutput { id })
    }
}
