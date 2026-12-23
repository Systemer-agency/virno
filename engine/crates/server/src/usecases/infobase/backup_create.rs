//! `infobase.backup.create {id}` → `{file}`: a backup on demand (`…_manual.db`).

use engine::Error;
use serde::Serialize;

use crate::backups::{self, Reason};
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct BackupInput {
        id: ["trim", "required", "string"],
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct BackupOutput {
    pub file: String,
}

#[derive(Default)]
pub struct InfobaseBackupCreate;

impl ServerUseCase for InfobaseBackupCreate {
    const NAME: &'static str = "infobase.backup.create";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const DESCRIPTION: &'static str = "Створює резервну копію бази";
    const TITLE: Option<&'static str> = Some("Резервне копіювання бази");
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["infobase.backup.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = BackupInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = BackupOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: BackupInput, ctx: &mut Ctx<'_>) -> Result<BackupOutput, Error> {
        let dir = ctx.services().bases()?;
        dir.entry(&input.id)?;
        ctx.require_session_in(&input.id)?;
        // The backup takes the database's copy turn and uses its own copy connection: no read
        // connection and no place in the write queue, so the database's users keep working.
        let path = dir.file_of(&input.id)?;
        let file = ctx
            .services()
            .pool
            .with_copy_turn(&input.id, || {
                backups::create(&path, dir.layout(), &input.id, &Reason::Manual)
            })
            .ok_or_else(|| Error::busy(engine::error::BusyKind::Busy))?
            .map_err(|e| Error::business(format!("Резервну копію не створено: {e}")))?;
        Ok(BackupOutput { file })
    }
}
