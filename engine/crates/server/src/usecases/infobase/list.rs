//! `infobase.list` → `{dataDir?, bases:[…]}`: the databases of the data directory with
//! `lastOpenedAt` (the last login). The server has no current database; the client remembers the
//! one it works in. `needsFirstUser` is not included because it would mean opening every database;
//! `auth.user.list {baseId}` tells it for the chosen one.
//!
//! Anyone can see the database names before login, but the data directory and the database files
//! (`dataDir`, `bases[].file`) are shown only to this computer (`Ctx::is_this_computer`): not to
//! another computer on the network or a client of `serve --data-dir`, with or without a session.

use engine::Error;
use serde::Serialize;

use super::BaseView;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct ListInput {}
}

#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ListOutput {
    /// The data directory with the home directory shown as `~`; only for this computer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data_dir: Option<String>,
    pub bases: Vec<BaseView>,
}

#[derive(Default)]
pub struct List;

impl ServerUseCase for List {
    const NAME: &'static str = "infobase.list";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str = "Список баз теки даних";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const READ_ONLY: bool = true;
    type Input = ListInput;
    type Output = ListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: ListInput, ctx: &mut Ctx<'_>) -> Result<ListOutput, Error> {
        let dir = ctx.services().bases()?;
        let paths = ctx.is_this_computer();
        let bases = dir
            .registry()?
            .bases
            .iter()
            .map(|e| BaseView {
                upgrade: ctx.services().upgrades.of(&e.id),
                ..BaseView::of(dir, e, paths)
            })
            .collect();
        Ok(ListOutput {
            data_dir: paths.then(|| crate::paths::display_path(dir.layout().root())),
            bases,
        })
    }
}
