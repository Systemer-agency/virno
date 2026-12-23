//! `server.journal.list {limit?, before?, serverPassword}`: the journal of server actions, newest
//! first: databases created, copied, deleted, reset, restored and adopted; first users; changes to
//! network access, bug report tokens and the server administrator password; and rejected attempts
//! with a wrong password. This is server data, not database data, so access takes the server
//! administrator password, not a role (the client shows it in the database list of the login
//! screen).

use engine::Error;
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct JournalListInput {
        limit: ["positive_integer", {"max_number": 500}],
        before: "positive_integer",
    }
}

/// The database user whose session the caller had.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JournalUser {
    pub base_id: String,
    pub id: String,
    pub name: String,
}

/// A row of the server journal.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JournalRow {
    /// The row number (pass it as `before` for the next page).
    pub id: i64,
    /// When (UTC, RFC 3339).
    pub at: String,
    /// What the server did.
    #[schemars(extend("enum" = crate::catalog::journal::Action::ALL.map(crate::catalog::journal::Action::code)))]
    pub action: String,
    /// `DONE` or `REFUSED`.
    pub outcome: String,
    /// `RPC`, `CONSOLE` or `START`.
    pub via: String,
    /// `local` for this computer, else the address of the caller.
    pub peer: Option<String>,
    pub base_id: Option<String>,
    pub base_name: Option<String>,
    pub user: Option<JournalUser>,
    pub details: Option<Value>,
}

/// A page of the journal.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct JournalPage {
    pub items: Vec<JournalRow>,
    /// `before` for the next (older) page; `null` on the last page.
    pub next_before: Option<i64>,
}

/// Rows of a page without `limit`.
const DEFAULT_LIMIT: i64 = 100;

#[derive(Default)]
pub struct JournalList;

impl ServerUseCase for JournalList {
    const NAME: &'static str = "server.journal.list";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Any);
    const DESCRIPTION: &'static str = "Журнал серверних дій, новіші першими";
    const READ_ONLY: bool = true;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("limit", "Скільки рядків"), ("before", "Старіші за рядок")];
    type Input = JournalListInput;
    type Output = JournalPage;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: JournalListInput, ctx: &mut Ctx<'_>) -> Result<JournalPage, Error> {
        let limit = match input.limit {
            Some(n) => n,
            None => DEFAULT_LIMIT,
        };
        let catalog = ctx.services().bases()?.catalog().clone();
        let rows = catalog.read(|conn| crate::catalog::journal::page(conn, limit, input.before))?;
        let full = i64::try_from(rows.len()).is_ok_and(|n| n == limit);
        let next_before = rows.last().filter(|_| full).map(|r| r.id);
        let items = rows
            .into_iter()
            .map(|r| JournalRow {
                id: r.id,
                at: r.at,
                action: r.event.action.code().to_string(),
                outcome: r.event.outcome.code().to_string(),
                via: r.event.via.code().to_string(),
                peer: r.event.peer,
                base_id: r.event.base_id,
                base_name: r.event.base_name,
                user: r.event.user.map(|u| JournalUser {
                    base_id: u.base,
                    id: u.user_id,
                    name: u.user_name,
                }),
                details: r.event.details,
            })
            .collect();
        Ok(JournalPage { items, next_before })
    }
}
