//! `infobase.rename {id, name}` → `{id, name}`: changes only the name, in the catalog and in the
//! database itself (`sys_core_base_meta`). The id and directory stay the same, so backups stay
//! where they are.

use engine::Error;
use serde::Serialize;

use super::check_unique_name;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct RenameInput {
        id: ["trim", "required", "string"],
        name: ["trim", "required", {"max_length": 100}],
    }
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
pub struct RenameOutput {
    pub id: String,
    pub name: String,
}

#[derive(Default)]
pub struct Rename;

impl ServerUseCase for Rename {
    const NAME: &'static str = "infobase.rename";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::InBase(
        &engine::access::ADMIN_BASES,
        crate::usecases::Origin::Any,
    );
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const DESCRIPTION: &'static str = "Перейменовує базу";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = RenameInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = RenameOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: RenameInput, ctx: &mut Ctx<'_>) -> Result<RenameOutput, Error> {
        ctx.require_session_in(&input.id)?;
        let dir = ctx.services().bases()?;
        let before = dir.entry(&input.id)?.name;
        check_unique_name(&dir.registry()?, &input.name, Some(&input.id))?;
        // Write the database journal and identity inside the database before the catalog, so a
        // database that cannot be opened is not renamed. If the catalog then rejects the name, the
        // next opening of the database writes the catalog name back into it.
        let renamed = crate::registry::BaseEntry {
            name: input.name.clone(),
            ..dir.entry(&input.id)?
        };
        let actor = ctx.actor();
        let journaled = ctx.who().is_some();
        let details = serde_json::json!({"from": before, "to": input.name});
        let app = ctx.app();
        ctx.with_base(&input.id, |conn| {
            if journaled {
                app.write_base_event(conn, &actor, "infobase.rename", "RENAME", details)?;
            }
            super::write_identity(conn, &renamed)
        })?;
        dir.update(|r| {
            check_unique_name(r, &input.name, Some(&input.id))?;
            if let Some(e) = r.get_mut(&input.id) {
                e.name = input.name.clone();
            }
            Ok(())
        })?;
        Ok(RenameOutput {
            id: input.id,
            name: input.name,
        })
    }
}
