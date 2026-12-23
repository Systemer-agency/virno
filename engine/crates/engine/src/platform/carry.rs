//! Trial writes carried from one part of a computation to the next. Each part of a computation in
//! parts runs in a probe that is always rolled back ([`crate::usecase::Computation`]), but a chain
//! of parts (the re-closing of a month sees the months re-closed before it) needs what the earlier
//! parts wrote. A SQLite session (the session extension, <https://sqlite.org/sessionintro.html>;
//! `rusqlite` feature `session`) records the writes of a part, and the task keeps them in its
//! cursor as a changeset. The next part first applies it in its own probe, so it starts from the
//! state the earlier parts left: the state that one run of the whole chain in one probe would have
//! at that point. This is exact and linear: each part re-applies the chain's net changes so far,
//! not the work.
//!
//! * The session records every table of `main` that has a primary key, and every table of a
//!   database has one (`store::table!` rejects a declaration without one at compile time; the test
//!   `closing_module::impact::every_table_of_a_base_has_a_primary_key` checks a whole database).
//! * The changeset also holds the rows that triggers wrote, so it is applied with the triggers off:
//!   the guards (`…__trg_set_once`, `…__trg_fixed`) already passed when the rows were written, and
//!   a trigger that writes would write its rows a second time. It is applied as a platform write
//!   ([`crate::platform::write_guard::platform_write`]): the rows are the platform's and the
//!   modules' rows that the part wrote through their APIs.
//! * The database may change between parts (the writer is free between them). If a carried row no
//!   longer applies (a colleague changed or removed it), the task stops with the reason
//!   ([`Error::conflict`]): otherwise the chain would be computed on a state that no run produces.

use std::io::Read;

use base64::Engine as _;
use rusqlite::Connection;
use rusqlite::session::{ConflictAction, ConflictType, Session};
use serde::{Deserialize, Serialize};

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};

/// The net trial writes of the parts so far: a changeset of SQLite, in the cursor as base64.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Carried(Vec<u8>);

impl Carried {
    /// Nothing carried.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The tables that hold the carried rows, each once, sorted by name: what the chain of parts
    /// has written so far. A test uses it to see that the session recorded a table (it would skip
    /// one without a primary key, `store::table!`).
    pub fn tables(&self) -> Result<Vec<String>> {
        use rusqlite::fallible_streaming_iterator::FallibleStreamingIterator;
        let mut bytes: &[u8] = &self.0;
        let input: &mut dyn Read = &mut bytes;
        let mut rows = rusqlite::session::ChangesetIter::start_strm(&input)?;
        let mut out = std::collections::BTreeSet::new();
        while let Some(row) = rows.next()? {
            out.insert(row.op()?.table_name().to_string());
        }
        Ok(out.into_iter().collect())
    }
}

impl Serialize for Carried {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&base64::engine::general_purpose::STANDARD.encode(&self.0))
    }
}

impl<'de> Deserialize<'de> for Carried {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        base64::engine::general_purpose::STANDARD
            .decode(text)
            .map(Carried)
            .map_err(serde::de::Error::custom)
    }
}

/// The message for a carried row that no longer applies.
const CHANGED: &str = "Дані змінилися під час обчислення: запустіть його ще раз";

impl<'a> WriteCtx<'a> {
    /// Runs `f` in a probe on top of the writes `carried` from the earlier parts. Returns its
    /// result with the writes carried now: those plus the writes of `f`. Nothing stays in the
    /// database.
    pub fn carrying<R>(
        &mut self,
        carried: &Carried,
        f: impl FnOnce(&mut WriteCtx<'a>) -> Result<R>,
    ) -> Result<(R, Carried)> {
        let conn: &'a Connection = self.read().conn();
        self.probe(|c| {
            let mut session = Session::new(conn)?;
            session.attach::<&str>(None)?;
            apply(conn, carried)?;
            let out = f(c)?;
            let mut now = Vec::new();
            session.changeset_strm(&mut now)?;
            Ok((out, Carried(now)))
        })
    }
}

/// Applies `carried` with the triggers off, as a write of the platform (module docs).
fn apply(conn: &Connection, carried: &Carried) -> Result<()> {
    if carried.is_empty() {
        return Ok(());
    }
    let mut bytes: &[u8] = &carried.0;
    let input: &mut dyn Read = &mut bytes;
    let applied = store::profile::without_triggers(conn, || {
        crate::platform::write_guard::platform_write(|| {
            conn.apply_strm(input, None::<fn(&str) -> bool>, |_: ConflictType, _| {
                ConflictAction::SQLITE_CHANGESET_ABORT
            })
        })
    })?;
    applied.map_err(|e| match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::OperationAborted) => Error::conflict(CHANGED),
        _ => Error::from(e),
    })
}
