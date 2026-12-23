//! The tables of a module are written only inside [`WriteCtx::write_own`], which generalizes
//! `write_dated` to every table of a module in the tiers `pri`, `led` and `sys`. The guard of the
//! tables rejects any other statement that writes one (its rule covers every such table). The
//! opening applies the period lock to a dated table and notes the change `Module(<owner>)` of the
//! organization from its date, so an input table of a module cannot be written without its mark:
//! there is no separate call to forget.
//!
//! **No connection in a module** (the types enforce it, the lints are the second line). A module
//! gets no [`rusqlite::Connection`]: it reads its tables through `own_tables()` (read-only
//! statements, `PostingReads::own_tables`) and writes them through the [`OwnConn`] of
//! [`WriteCtx::write_own`]: `execute`, `prepare` and `query_row`, with no transaction, savepoint,
//! statement cache, pragma or hook. Every statement of either is prepared as a statement over the
//! module's own tables (`write_guard::own_statement_reading`): it reads no table of the core. The
//! books, the derived data `drv_core_*` and the cards are read through the core API.

use kernel::Id;
use rusqlite::Connection;

use super::changes::{ChangeFrom, InputClass, Scope};
use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::platform::storage::{Table, Tier};
use crate::platform::write_guard::own_statement_reading;

/// The handle of [`WriteCtx::write_own`]: statements over the module's own tables, prepared while
/// the table it was opened for accepts writes. It is not a connection: nothing from it outlives the
/// closure (a statement borrows the handle), and it has no transaction, savepoint, cached statement
/// (a write cached inside the opening would be handed back outside it), pragma or hook.
pub struct OwnConn<'c> {
    conn: &'c Connection,
}

impl<'c> OwnConn<'c> {
    /// The handle over the connection of a writer of the core (`write_own`, the derived writer).
    pub(in crate::platform::ledger) fn new(conn: &'c Connection) -> Self {
        OwnConn { conn }
    }
}

impl OwnConn<'_> {
    /// Prepares through `f` a statement over the module's own tables
    /// (`write_guard::own_statement_reading`) and records the module input tables it read in the
    /// judgement being captured on the connection (`verdict::capture::note_tables_read`). So a
    /// calculator that reads a table of a module inside the opening of its derived table
    /// (`DerivedTx::write_own_derived`) is checked against its declaration, as it is through
    /// `own_tables()` (`Calculator::reads`, `platform::ledger::calc_reads`).
    fn own<R>(&self, f: impl FnOnce() -> R) -> R {
        let (out, read) = own_statement_reading(f);
        crate::platform::verdict::capture::note_tables_read(self.conn, read);
        out
    }

    /// `Connection::execute`: prepares, runs and drops one statement.
    pub fn execute<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize> {
        self.own(|| self.conn.execute(sql, params))
    }

    /// `Connection::prepare`: a statement to run for several rows inside the closure.
    pub fn prepare(&self, sql: &str) -> rusqlite::Result<rusqlite::Statement<'_>> {
        self.own(|| self.conn.prepare(sql))
    }

    /// `Connection::query_row`: the first row of a query mapped by `f`.
    pub fn query_row<T, P, F>(&self, sql: &str, params: P, f: F) -> rusqlite::Result<T>
    where
        P: rusqlite::Params,
        F: FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    {
        self.own(|| self.conn.query_row(sql, params, f))
    }
}

impl WriteCtx<'_> {
    /// Writes the rows of the table `table` of the module whose code runs, for the organization
    /// `org` (`None`: rows of no organization), from the date `from`: the earliest date of a row it
    /// writes or deletes, including the day before a change of a value that holds from a date
    /// ([`ChangeFrom::Start`] for a table without a date). For a dated table
    /// (`storage::DatedTable`) the day must be open (the lock date, the explicit operation of a
    /// re-closing). Then `f` runs with the table open to its statements, and for an input table
    /// (`pri`, `led`) the change `Module(<owner>)` is noted in the scope of `org` (`None`: of the
    /// database). A judgement reads the rows of a module for its organization only through
    /// `own_tables_of(org)` (the core binds `:org`, `posting::reads::OrgTables`); a read through
    /// `own_tables()`, which no organization bounds, covers every organization (`What::OtherOrgs`,
    /// `platform::verdict::capture`), so a write for one organization leaves the verdicts of the
    /// others as they are, and none misses it. A module table of the tier `sys` (its service state:
    /// the session of a demo database) is not an input: no lock, no mark. The keys of the
    /// calculators that declare they read an input table (`Reads::tables`) are dirty from `from`
    /// (`WriteCtx::dirty_table_readers`): the module calls nothing for them. A write that changed
    /// no row notes nothing.
    pub fn write_own<R>(
        &mut self,
        table: Table,
        org: Option<&Id>,
        from: ChangeFrom,
        f: impl FnOnce(&OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        self.write_own_rows(table, org, from, Rows::Table, f)
    }

    /// [`WriteCtx::write_own`] for the rows of a table keyed by a document (its primary key
    /// references `pri_core_documents`: the state of a tax invoice in ЄРПН, the manual
    /// classification of a receipt), for the document `doc`, from `from` (the earliest day whose
    /// reads it changes: the date of the document, or the first day of the month in which an
    /// aggregate of the table counts it). A calculator that reads the rows only as facts of the
    /// document of its step (`Reads::document_tables`) replays the keys that the document moves; in
    /// the transaction that posts the document they are already dirty. One that reads the table
    /// across the documents of the organization (`Reads::tables`: the decreasing adjustments
    /// registered in a month, in the share of ст. 199 ПКУ) replays every key of the organization
    /// from `from` (`WriteCtx::dirty_document_table_readers`).
    pub fn write_own_of<R>(
        &mut self,
        table: Table,
        doc: &crate::document::Document,
        from: ChangeFrom,
        f: impl FnOnce(&OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        self.write_document_rows(table, doc, from, true, f)
    }

    /// [`WriteCtx::write_own_of`] for a document state that **no reader across the documents
    /// sees**: the state «не подано» that a posting of a tax invoice keeps in step with its
    /// posting. The submission (`status <> 'NOT_SUBMITTED'`) and the registrations of a period
    /// (`status = 'REGISTERED'`) skip it, and no row reads as that state. Only the readers of the
    /// rows as facts of the document (`Reads::document_tables`) replay the keys that the document
    /// moves; the readers of `Reads::tables` replay nothing. Otherwise every posting of a tax
    /// invoice would replay every key of the organization (the seeding of the demo bases would
    /// exceed its SQL budget by 9 %). The premise is the module's: a full recalculation in the
    /// cases (`<calculator>.incremental_equals_full`) checks it on every case that posts a tax
    /// invoice after a reading calculator has run.
    pub fn keep_own_of<R>(
        &mut self,
        table: Table,
        doc: &crate::document::Document,
        from: ChangeFrom,
        f: impl FnOnce(&OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        self.write_document_rows(table, doc, from, false, f)
    }

    /// [`WriteCtx::write_own_of`] (`seen`) and [`WriteCtx::keep_own_of`].
    fn write_document_rows<R>(
        &mut self,
        table: Table,
        doc: &crate::document::Document,
        from: ChangeFrom,
        seen: bool,
        f: impl FnOnce(&OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        if !keyed_by_documents(table) {
            return Err(Error::internal(format!(
                "запис рядків документа: ключ таблиці «{}» не посилається на документи",
                table.name()
            )));
        }
        let rows = Rows::Document {
            org: &doc.org,
            doc: &doc.id,
            seen,
        };
        self.write_own_rows(table, Some(&doc.org), from, rows, f)
    }

    /// The rows of `table` for a document moved to another organization have left organization
    /// `left` (`mod-vat`: the state of a tax invoice moves with it, `SET org_id`). The write that
    /// moved them is noted only in the scope of the document's new organization, and a write that
    /// changed no row notes nothing, so the class of the module is noted in the scope of `left`
    /// too, from the start, for the verdicts of `left` (the date the document had there is not
    /// known: dearer, never wrong). Like [`WriteCtx::keep_own_of`], it replays no reader of the
    /// table: no reader across the documents sees the state, and the posting of the document
    /// replays its keys in `left`.
    pub fn note_own_left(&mut self, table: Table, left: &Id) -> Result<()> {
        if !matches!(table.tier(), Tier::Primary | Tier::Ledger)
            || table.owner() == store::table::CORE
        {
            return Err(Error::internal(format!(
                "позначка зміни таблиці модуля: «{}» — не вхідна таблиця модуля",
                table.name()
            )));
        }
        self.tx_changes_mut().note(
            Scope::of(Some(left)),
            InputClass::Module(table.owner().to_string()),
            ChangeFrom::Start,
        );
        Ok(())
    }

    /// [`WriteCtx::write_own`] of the rows `rows`.
    fn write_own_rows<R>(
        &mut self,
        table: Table,
        org: Option<&Id>,
        from: ChangeFrom,
        rows: Rows<'_>,
        f: impl FnOnce(&OwnConn<'_>) -> rusqlite::Result<R>,
    ) -> Result<R> {
        let input = matches!(table.tier(), Tier::Primary | Tier::Ledger);
        if !(input || table.tier() == Tier::System) || table.owner() == store::table::CORE {
            return Err(Error::internal(format!(
                "запис таблиць модуля: «{}» — не таблиця модуля шару pri, led чи sys",
                table.name()
            )));
        }
        if self.app().table_owners.is_dated(table.name()) {
            match (org, from) {
                (Some(org), ChangeFrom::Date(day)) => self.check_period_open(org, day)?,
                _ => {
                    return Err(Error::internal(format!(
                        "запис у таблицю «{}» без організації чи дати, яку читає закриття",
                        table.name()
                    )));
                }
            }
        }
        let conn = self.conn();
        let before = conn.total_changes();
        let out = crate::platform::write_guard::dated_write(table.name(), || f(&OwnConn { conn }))?;
        // A write that changed no row (an upsert that kept the row, a deletion of nothing, such as
        // the state of a tax invoice kept in step on every posting) changes no input.
        if !input || conn.total_changes() == before {
            return Ok(out);
        }
        self.tx_changes_mut().note(
            Scope::of(org),
            InputClass::Module(table.owner().to_string()),
            from,
        );
        // The calculators that read the table replay their keys from `from` (`Calculator::reads`,
        // `platform::ledger::calc_reads`): of the document, or all.
        match rows {
            Rows::Document { org, doc, seen } => {
                self.dirty_document_table_readers(table.name(), org, doc, from, seen)?;
            }
            Rows::Table => self.dirty_table_readers(table.name(), org, from)?,
        }
        Ok(out)
    }
}

/// Which rows a write of a table of a module writes (`write_own_rows`).
#[derive(Clone, Copy)]
enum Rows<'a> {
    /// Any rows ([`WriteCtx::write_own`]).
    Table,
    /// The rows of the document `doc` of `org`; `seen` says whether the readers across the
    /// documents see them ([`WriteCtx::write_own_of`], [`WriteCtx::keep_own_of`]).
    Document {
        org: &'a Id,
        doc: &'a Id,
        seen: bool,
    },
}

/// Whether `table` is keyed by a document: a column of its primary key references
/// `pri_core_documents` (its rows are written by [`WriteCtx::write_own_of`];
/// `Reads::document_tables`).
pub(crate) fn keyed_by_documents(table: Table) -> bool {
    let documents = crate::platform::storage::tables::DOCUMENTS.name();
    table
        .columns()
        .iter()
        .any(|c| c.is_pk() && c.reference().is_some_and(|r| r.table == documents))
}
