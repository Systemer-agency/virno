//! `infobase.backup.list {id}` → `{id, backups:[{file, createdAt, reason, sizeBytes}], offsite?}`, newest
//! first; `offsite` is the copy of the database outside this server (`crate::offsite`); for a session in database `id` only (1007 `WRONG_BASE` otherwise).

use engine::Error;
use serde::Serialize;

use crate::backups::{self, BackupInfo};
use crate::directory::io_error;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct BackupsInput {
        id: ["trim", "required", "string"],
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct BackupsOutput {
    pub id: String,
    pub backups: Vec<BackupInfo>,
    /// The copies outside this server; absent where the server knows of none.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offsite: Option<crate::offsite::BaseOffsite>,
}

#[derive(Default)]
pub struct InfobaseBackupList;

impl ServerUseCase for InfobaseBackupList {
    const NAME: &'static str = "infobase.backup.list";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const DESCRIPTION: &'static str = "Резервні копії бази, від найновішої";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const READ_ONLY: bool = true;
    type Input = BackupsInput;
    type Output = BackupsOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: BackupsInput, ctx: &mut Ctx<'_>) -> Result<BackupsOutput, Error> {
        // Backups are the database's data, so a session in it is required.
        ctx.require_session_in(&input.id)?;
        let dir = ctx.services().bases()?;
        dir.entry(&input.id)?;
        let backups = backups::list(dir.layout(), &input.id)
            .map_err(|e| io_error("читання теки резервних копій", &e))?;
        let offsite = ctx
            .services()
            .server()
            .offsite_status
            .as_deref()
            .map(|path| crate::offsite::copies_of(path, &input.id, crate::clock::now()));
        Ok(BackupsOutput {
            id: input.id,
            backups,
            offsite,
        })
    }
}
