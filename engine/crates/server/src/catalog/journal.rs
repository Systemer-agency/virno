//! The journal of server actions: a database created, copied, deleted, reset, restored or adopted
//! from a copy, and its first user; the catalog built from the files of the databases or moved from
//! `bases.json`; the network access and the bug report tokens changed; the server administrator
//! password set, a user's password set from the console; the server signing keys replaced from the
//! console (never a key, only the kids); the journal read. A refused action (a wrong or missing
//! server administrator password, a pause, another computer) is a row too, `REFUSED` with the
//! reason. A server action has no database user (the journal of a database does not fit it): the
//! row records the address and, if the caller had a session, the database and the user of that
//! session. A password is never written here.

use engine::Error;
use rusqlite::{Connection, params};
use serde_json::Value;

/// What the server did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    BaseCreated,
    BaseCopied,
    BaseDeleted,
    BaseRestored,
    /// A copy of a database put into the catalog (`ledgerd bases adopt`).
    BaseAdopted,
    /// The catalog built from the files of the databases (a data directory without one).
    CatalogRebuilt,
    /// `bases.json` of an older version moved into the catalog.
    CatalogTransferred,
    NetworkChanged,
    BaseReset,
    /// The first user of a database with no users (`auth.firstUser.create`).
    FirstUserCreated,
    /// The server administrator password set (in the program or from the console).
    AdminPasswordSet,
    /// A user's password set by `ledgerd user set-password`.
    UserPasswordSet,
    /// The tokens of the bug reports changed (`bug.token.set`, `bug.token.reset`).
    BugTokensChanged,
    /// The journal of the server read (`server.journal.list`): only its refusals are rows.
    JournalRead,
    /// Every database listed for the server administrator (`infobase.listAll`): only its refusals
    /// are rows.
    BasesListed,
    /// A database upgraded to this build in the background after the start (`crate::upgrade`).
    BaseUpgraded,
    /// A database's months closed again after a program upgrade (`crate::upgrade`). `REFUSED` means
    /// they are left as they are, with the reason.
    BaseReclosed,
    /// The server signing keys replaced by `ledgerd server rotate-signing-keys`. `details` holds
    /// `dropOld` (an emergency) and the kids (`kid`, `retired`, `dropped`), never a key; `REFUSED`
    /// with `reason: ENVIRONMENT` means the keys are the orchestrator's.
    SigningKeysRotated,
    /// A reference data pack uploaded into the packs folder, or its sets sent to every database
    /// (`server.referenceData.upload`, `server.referenceData.applyAll`). `details` holds the pack,
    /// its version and the sets, or whether the queue started.
    ReferenceDataChanged,
}

impl Action {
    pub const ALL: [Action; 19] = [
        Action::BaseCreated,
        Action::BaseCopied,
        Action::BaseDeleted,
        Action::BaseRestored,
        Action::BaseAdopted,
        Action::CatalogRebuilt,
        Action::CatalogTransferred,
        Action::NetworkChanged,
        Action::BaseReset,
        Action::FirstUserCreated,
        Action::AdminPasswordSet,
        Action::UserPasswordSet,
        Action::BugTokensChanged,
        Action::JournalRead,
        Action::BasesListed,
        Action::BaseUpgraded,
        Action::BaseReclosed,
        Action::SigningKeysRotated,
        Action::ReferenceDataChanged,
    ];

    pub fn code(self) -> &'static str {
        match self {
            Action::BaseCreated => "BASE_CREATED",
            Action::BaseCopied => "BASE_COPIED",
            Action::BaseDeleted => "BASE_DELETED",
            Action::BaseRestored => "BASE_RESTORED",
            Action::BaseAdopted => "BASE_ADOPTED",
            Action::CatalogRebuilt => "CATALOG_REBUILT",
            Action::CatalogTransferred => "CATALOG_TRANSFERRED",
            Action::NetworkChanged => "NETWORK_CHANGED",
            Action::BaseReset => "BASE_RESET",
            Action::FirstUserCreated => "FIRST_USER_CREATED",
            Action::AdminPasswordSet => "ADMIN_PASSWORD_SET",
            Action::UserPasswordSet => "USER_PASSWORD_SET",
            Action::BugTokensChanged => "BUG_TOKENS_CHANGED",
            Action::JournalRead => "JOURNAL_READ",
            Action::BasesListed => "BASES_LISTED",
            Action::BaseUpgraded => "BASE_UPGRADED",
            Action::BaseReclosed => "BASE_RECLOSED",
            Action::SigningKeysRotated => "SIGNING_KEYS_ROTATED",
            Action::ReferenceDataChanged => "REFERENCE_DATA_CHANGED",
        }
    }

    pub fn parse(code: &str) -> Option<Action> {
        Action::ALL.into_iter().find(|a| a.code() == code)
    }
}

/// Whether the action was done or refused (a refusal is journaled too).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum Outcome {
    #[value(code = "DONE")]
    Done,
    #[value(code = "REFUSED")]
    Refused,
}

/// How the action came.
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
pub enum Via {
    /// An API call.
    #[value(code = "RPC")]
    Rpc,
    /// A `ledgerd` command run on the machine.
    #[value(code = "CONSOLE")]
    Console,
    /// The start of the server.
    #[value(code = "START")]
    Start,
}

/// The user of the caller's session, as the database of that session knows them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionUser {
    pub base: String,
    pub user_id: String,
    pub user_name: String,
}

/// One row of the journal.
#[derive(Debug, Clone, PartialEq)]
pub struct Event {
    pub action: Action,
    pub outcome: Outcome,
    pub via: Via,
    /// `local` for this computer, else the address of the caller.
    pub peer: Option<String>,
    pub base_id: Option<String>,
    pub base_name: Option<String>,
    pub user: Option<SessionUser>,
    pub details: Option<Value>,
}

impl Event {
    /// A done action with no other details yet.
    pub fn new(action: Action, via: Via) -> Event {
        Event {
            action,
            outcome: Outcome::Done,
            via,
            peer: None,
            base_id: None,
            base_name: None,
            user: None,
            details: None,
        }
    }

    /// An action of a call: the address of the caller and the user of its session.
    pub fn of_call(
        action: Action,
        caller: &crate::auth::Caller,
        who: Option<&crate::auth::SessionInfo>,
    ) -> Event {
        Event {
            peer: Some(caller.peer.clone()),
            user: who.map(|s| SessionUser {
                base: s.base.clone(),
                user_id: s.user_id.to_string(),
                user_name: s.user_name.clone(),
            }),
            ..Event::new(action, Via::Rpc)
        }
    }

    pub fn base(mut self, id: &str, name: &str) -> Event {
        self.base_id = Some(id.to_string());
        self.base_name = Some(name.to_string());
        self
    }

    pub fn details(mut self, details: Value) -> Event {
        self.details = Some(details);
        self
    }

    /// The action was refused (its `details` say why).
    pub fn refused(mut self) -> Event {
        self.outcome = Outcome::Refused;
        self
    }
}

/// Adds `event` to the journal, at the current time (UTC).
pub fn record(conn: &Connection, event: &Event) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO sys_server_journal(at, action, outcome, via, peer, base_id, base_name,
                                    session_base, user_id, user_name, details)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![
            engine::Stamp::now(),
            event.action.code(),
            event.outcome.code(),
            event.via.code(),
            event.peer,
            event.base_id,
            event.base_name,
            event.user.as_ref().map(|u| u.base.as_str()),
            event.user.as_ref().map(|u| u.user_id.as_str()),
            event.user.as_ref().map(|u| u.user_name.as_str()),
            event.details.as_ref().map(Value::to_string),
        ],
    )?;
    Ok(())
}

/// A row of the journal as it is read back.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    /// The row number, which orders the journal.
    pub id: i64,
    pub at: String,
    pub event: Event,
}

/// The journal, oldest first.
pub fn list(conn: &Connection) -> Result<Vec<Row>, Error> {
    let mut rows = page(conn, i64::MAX, None)?;
    rows.reverse();
    Ok(rows)
}

/// Up to `limit` journal rows, newest first; if `before` is given, only rows older than it (the
/// next page of `server.journal.list`).
pub fn page(conn: &Connection, limit: i64, before: Option<i64>) -> Result<Vec<Row>, Error> {
    let mut stmt = conn.prepare_cached(
        "SELECT at, action, outcome, via, peer, base_id, base_name, session_base, user_id,
                user_name, details, id
         FROM sys_server_journal WHERE ?1 IS NULL OR id < ?1 ORDER BY id DESC LIMIT ?2",
    )?;
    let rows = stmt.query_map(params![before, limit], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, Option<String>>(4)?,
            r.get::<_, Option<String>>(5)?,
            r.get::<_, Option<String>>(6)?,
            (
                r.get::<_, Option<String>>(7)?,
                r.get::<_, Option<String>>(8)?,
                r.get::<_, Option<String>>(9)?,
            ),
            (r.get::<_, Option<String>>(10)?, r.get::<_, i64>(11)?),
        ))
    })?;
    let mut out = Vec::new();
    for row in rows {
        let (at, action, outcome, via, peer, base_id, base_name, user, (details, id)) = row?;
        let unknown = |what: &str, code: &str| {
            Error::internal(format!(
                "журнал серверних дій: невідоме значення {what} «{code}»"
            ))
        };
        let action = Action::parse(&action).ok_or_else(|| unknown("дії", &action))?;
        let outcome = Outcome::parse(&outcome).ok_or_else(|| unknown("наслідку", &outcome))?;
        let via = Via::parse(&via).ok_or_else(|| unknown("каналу", &via))?;
        let user = match user {
            (Some(base), Some(user_id), Some(user_name)) => Some(SessionUser {
                base,
                user_id,
                user_name,
            }),
            _ => None,
        };
        let details = details
            .map(|d| serde_json::from_str(&d))
            .transpose()
            .map_err(|e| Error::internal(format!("журнал серверних дій: {e}")))?;
        out.push(Row {
            id,
            at,
            event: Event {
                action,
                outcome,
                via,
                peer,
                base_id,
                base_name,
                user,
                details,
            },
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_unique_and_parse_back() {
        let codes: std::collections::HashSet<_> = Action::ALL.iter().map(|a| a.code()).collect();
        assert_eq!(codes.len(), Action::ALL.len());
        for a in Action::ALL {
            assert_eq!(Action::parse(a.code()), Some(a));
        }
    }

    #[test]
    fn an_event_is_written_and_read_back() {
        let mut c = store::open_in_memory().unwrap();
        super::super::schema::migrate(&mut c).unwrap();
        let event = Event {
            peer: Some("192.0.2.1".into()),
            user: Some(SessionUser {
                base: "a-0001".into(),
                user_id: "u1".into(),
                user_name: "Іван Петренко".into(),
            }),
            ..Event::new(Action::BaseCopied, Via::Rpc)
        }
        .base("b-0002", "Копія")
        .details(serde_json::json!({"from": "a-0001"}));
        record(&c, &event).unwrap();
        record(&c, &Event::new(Action::CatalogRebuilt, Via::Start)).unwrap();
        let rows = list(&c).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].event, event);
        assert_eq!(rows[1].event.action, Action::CatalogRebuilt);
        assert!(rows[1].event.user.is_none());
    }
}
