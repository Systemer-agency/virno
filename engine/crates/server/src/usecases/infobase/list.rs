//! `infobase.list` → `{dataDir?, bases:[…]}`: the databases of the data directory with
//! `lastOpenedAt` (the last login). The server has no current database; the client remembers the
//! one it works in. `needsFirstUser` is not included because it would mean opening every database;
//! `auth.user.list {baseId}` tells it for the chosen one.
//!
//! Anyone can see the database names before login, but the data directory and the database files
//! (`dataDir`, `bases[].file`) are shown only to this computer (`Ctx::is_this_computer`): not to
//! another computer on the network or a client of `serve --data-dir`, with or without a session.
//!
//! A server with `OBLIK_LOGIN_BY_NAME` shows no names before login
//! ([`crate::usecases::auth::lists_hidden`]): there the list needs a session and holds only the
//! database of that session, and the server administrator reads all of them with
//! `infobase.listAll` ([`super::list_all`]).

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
        let only = match ctx.who() {
            _ if !crate::usecases::auth::lists_hidden(ctx.services())? => None,
            Some(session) => Some(session.base.clone()),
            None => return Err(crate::usecases::auth::hidden_before_login(Self::NAME)),
        };
        listed(ctx, only.as_deref())
    }
}

/// The databases of the data directory, or `only` this one of them.
pub(super) fn listed(ctx: &Ctx<'_>, only: Option<&str>) -> Result<ListOutput, Error> {
    let dir = ctx.services().bases()?;
    let paths = ctx.is_this_computer();
    let bases = dir
        .registry()?
        .bases
        .iter()
        .filter(|e| only.is_none_or(|id| id == e.id))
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
