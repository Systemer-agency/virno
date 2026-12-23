//! A narrow query layer over the core tables for modules: typed `ReadCtx` methods named after what
//! they answer, instead of modules running raw SQL against `pri_core_documents`,
//! `led_core_reg_movements`, `led_core_gl_entries`, … The SQL stays here, in standard form, so
//! moving to PostgreSQL touches only the platform. The richer queries are
//! [`ReadCtx::all_documents`] (`DocFilter`), [`ReadCtx::catalog_list`] (`CatalogFilter`),
//! [`ReadCtx::gl_entries`] (`EntryQuery`) and the register queries of
//! [`crate::platform::ledger::registers`].

use chrono::NaiveDate;
use kernel::Id;
use rusqlite::OptionalExtension;

use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::document::posting::PostingReads;
use crate::platform::sql;

impl ReadCtx<'_> {
    /// The type code of a stored document (`None` if there is no such document).
    pub fn document_type_of(&self, id: &Id) -> Result<Option<String>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "document_type_of");
        let row: Option<(String, Id)> = self
            .conn()
            .prepare_cached("SELECT type, org_id FROM pri_core_documents WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((t, org)) = &row {
            self.documents_read(t, org);
        }
        Ok(row.map(|(t, _)| t))
    }

    /// The judgement of the stored version of `doc` (its id; `platform::verdict::document`): the
    /// kept verdict while none of its input classes has changed, otherwise one trial run now. For a
    /// type that does not judge, or an unsaved document, there is nothing to warn about.
    pub fn document_judgement(
        &self,
        doc: &crate::document::Document,
    ) -> Result<crate::platform::verdict::document::DocJudgement> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "document_judgement");
        crate::platform::verdict::document::judgement(self, doc)
    }

    /// When a stored document was last saved (`updated_at`, UTC; `None` if there is no such
    /// document).
    pub fn document_saved_at(&self, id: &Id) -> Result<Option<String>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "document_saved_at");
        let row: Option<(String, String, Id)> = self
            .conn()
            .query_row(
                "SELECT updated_at, type, org_id FROM pri_core_documents WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .optional()?;
        if let Some((_, t, org)) = &row {
            self.documents_read(t, org);
        }
        Ok(row.map(|(at, _, _)| at))
    }

    /// The earliest date of an organization's posted documents of a type (`None` if there are
    /// none).
    pub fn first_posted_document_date(
        &self,
        doc_type: &str,
        org: &Id,
    ) -> Result<Option<NaiveDate>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "first_posted_document_date",
        );
        self.documents_read(doc_type, org);
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MIN(date) FROM pri_core_documents
             WHERE type = ?1 AND org_id = ?2 AND status = ?3 AND deletion_mark = 0",
            )?
            .query_row(
                rusqlite::params![doc_type, org, crate::DocStatus::Posted.sql()],
                |r| r.get(0),
            )?)
    }

    /// The latest date of an organization's documents of a type that are not marked for deletion,
    /// drafts included (`None` if there are none). A bounded read from the end of the index
    /// `(type, org_id, date)`. Tells whether the organization still has data of a type that no
    /// longer applies to it (`meta.sections`, `pastData`).
    pub fn last_document_date(&self, doc_type: &str, org: &Id) -> Result<Option<NaiveDate>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "last_document_date");
        self.documents_read(doc_type, org);
        Ok(self
            .conn()
            .prepare_cached(
                // Walks the index `pri_core_documents__ix_type (type, org_id, date, seq)` from its
                // end to the first unmarked document, usually one row; `MAX(date)` filtered by the
                // mark would read every document of that type in the organization.
                "SELECT date FROM pri_core_documents INDEXED BY pri_core_documents__ix_type
             WHERE type = ?1 AND org_id = ?2 AND deletion_mark = 0
             ORDER BY date DESC, seq DESC LIMIT 1",
            )?
            .query_row(rusqlite::params![doc_type, org], |r| r.get(0))
            .optional()?)
    }

    /// How many register movements a recorder has from one source (`primary`, a calculator,
    /// a closing step).
    pub fn movement_count(&self, recorder: &Id, source: &str) -> Result<i64> {
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT COUNT(*) FROM led_core_reg_movements WHERE recorder_id = ?1 AND source = ?2",
            )?
            .query_row(rusqlite::params![recorder, source], |r| r.get(0))?)
    }

    /// The date of an organization's first movement in a register (`None` if there is none).
    pub fn first_movement_date(&self, register: &str, org: &Id) -> Result<Option<NaiveDate>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "first_movement_date");
        crate::platform::verdict::capture::note_movements(self.capture_key(), register, org);
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MIN(date) FROM led_core_reg_movements WHERE register = ?1 AND org_id = ?2",
            )?
            .query_row(rusqlite::params![register, org], |r| r.get(0))?)
    }

    /// The dates of an organization's first and last entries (`None` if it has none).
    pub fn entries_span(&self, org: &Id) -> Result<(Option<NaiveDate>, Option<NaiveDate>)> {
        // The debit index holds the organization and date of every entry (a covering read); the
        // credit index is just as good, and SQLite would break the tie by creation order
        // (`golden_tests::plans`), so the query names the index.
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT MIN(date), MAX(date) FROM led_core_gl_entries
                   INDEXED BY led_core_gl_entries__ix_dr WHERE org_id = ?1",
            )?
            .query_row([org], |r| Ok((r.get(0)?, r.get(1)?)))?)
    }

    /// The date of an organization's first entry with exactly these accounts (`Дт dr Кт cr`, no
    /// sub-accounts; `None` if there is none).
    pub fn first_entry_date(&self, org: &Id, dr: &str, cr: &str) -> Result<Option<NaiveDate>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "first_entry_date");
        // Search by the debit index (`led_core_gl_entries__ix_dr`: the date follows the account)
        // and use the credit only as a filter (`+`): SQLite estimates the indexes of both sides
        // equally and would break the tie by creation order.
        Ok(self.conn().prepare_cached("SELECT MIN(date) FROM led_core_gl_entries WHERE org_id = ?1 AND dr_account = ?2 AND +cr_account = ?3")?
            .query_row(rusqlite::params![org, dr, cr],
            |r| r.get(0),
        )?)
    }

    /// Whether any movement of these registers (of any organization) has `value` in the
    /// dimension number `dim` (1-based, `d1`…`d6`): e.g. a warehouse that already has goods.
    pub fn has_movements_with_dim(
        &self,
        registers: &[&str],
        dim: usize,
        value: &str,
    ) -> Result<bool> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "has_movements_with_dim");
        crate::platform::verdict::capture::note_movements_of_every_org(
            self.capture_key(),
            registers,
        );
        if registers.is_empty() || !(1..=6).contains(&dim) {
            return Ok(false);
        }
        let marks: Vec<String> = (0..registers.len())
            .map(|i| sql::ph(i + 2).to_string())
            .collect();
        let sql = format!(
            "SELECT EXISTS(SELECT 1 FROM led_core_reg_movements WHERE {} = ?1 AND register IN ({}))",
            sql::dim(dim),
            marks.join(", ")
        );
        let mut params: Vec<&dyn rusqlite::ToSql> = vec![&value];
        for r in registers {
            params.push(r);
        }
        Ok(self
            .conn()
            .prepare_cached(&sql)?
            .query_row(params.as_slice(), |r| r.get(0))?)
    }

    /// The organization's documents of type `exclude_type` whose rows are excluded from the ledger
    /// part of each of `months` ([`Self::project_ledger`]): those dated on or after the month's
    /// first day that have a GL entry or a movement of the organization dated up to its last day.
    /// Passes the id and date of each, sorted by id, to `sink` with the month's index. This is part
    /// of the rest of the inputs (`accounting::closing::fingerprint`): these rows stay as they were
    /// while a document changes its type, organization or date.
    pub fn feed_excluded_of_months(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        exclude_type: &str,
        sink: &mut dyn FnMut(usize, &[u8]),
    ) -> Result<()> {
        let bounds = bounds_of(months)?;
        let mut stmt = self.conn().prepare_cached(
            "SELECT d.id, d.date,
                    (SELECT min(date) FROM led_core_gl_entries WHERE recorder_id = d.id AND org_id = ?2),
                    (SELECT min(date) FROM led_core_reg_movements WHERE recorder_id = d.id AND org_id = ?2)
               FROM pri_core_documents d
              WHERE d.type = ?1 AND d.org_id = ?2
              ORDER BY d.id",
        )?;
        let mut rows = stmt.query(rusqlite::params![exclude_type, org])?;
        while let Some(row) = rows.next()? {
            // A document always has its id and its date (`NOT NULL`, as `excluded_documents`).
            let (Some(id), Some(date)) = (date_text(row, 0)?, date_text(row, 1)?) else {
                return Err(crate::error::Error::internal(
                    "a document without an id or a date",
                ));
            };
            let earliest = [date_text(row, 2)?, date_text(row, 3)?]
                .into_iter()
                .flatten()
                .min();
            for (i, (first, last)) in bounds.iter().enumerate() {
                if date >= first.as_slice() && earliest.is_some_and(|e| e <= last.as_slice()) {
                    sink(i, id);
                    sink(i, &[0]);
                    sink(i, date);
                    sink(i, &[0]);
                }
            }
        }
        Ok(())
    }
}

/// The bounds of `months` as text ([`bound_text`]).
fn bounds_of(months: &[(NaiveDate, NaiveDate)]) -> Result<Vec<(Vec<u8>, Vec<u8>)>> {
    months
        .iter()
        .map(|(first, last)| Ok((bound_text(first)?, bound_text(last)?)))
        .collect()
}

/// A date as the text SQLite compares when it is a bound parameter (rusqlite's conversion of
/// the type).
pub(crate) fn bound_text(date: &NaiveDate) -> Result<Vec<u8>> {
    use rusqlite::ToSql as _;
    use rusqlite::types::{ToSqlOutput, Value, ValueRef};
    let out = date.to_sql()?;
    if let ToSqlOutput::Owned(Value::Text(t)) = &out {
        return Ok(t.clone().into_bytes());
    }
    if let ToSqlOutput::Borrowed(ValueRef::Text(t)) = &out {
        return Ok(t.to_vec());
    }
    Err(crate::error::Error::internal(format!(
        "a date is bound as {out:?}, not as text"
    )))
}

/// A date (or id) column of a row as text (`None` for `NULL`). These are `TEXT` columns (of
/// documents, GL entries, movements and information records): SQLite would compare a value of
/// another storage class differently, so it is rejected, not guessed.
fn date_text<'r>(row: &'r rusqlite::Row<'_>, i: usize) -> Result<Option<&'r [u8]>> {
    use rusqlite::types::ValueRef;
    match row.get_ref(i)? {
        ValueRef::Null => Ok(None),
        ValueRef::Text(t) => Ok(Some(t)),
        ValueRef::Integer(_) | ValueRef::Real(_) | ValueRef::Blob(_) => Err(
            crate::error::Error::internal("a date of the ledger inputs is not text"),
        ),
    }
}

/// Writes the rows of a query to `sink` in the format of a module table in the closing fingerprint
/// (`ClosingInput`, `accounting::closing::hooks`): the section `section` and `0x1d` before the
/// first row (nothing if there are no rows), then every row as its columns that have a value, each
/// as `name ‖ ':' ‖ value`, joined by `|` and ending with `0x1e`. A `NULL` writes nothing, so a
/// column added later with no value leaves the fingerprint unchanged. A value is an integer as
/// decimal text or text as a JSON string ([`crate::platform::ledger::canonical`]); `REAL` and
/// `BLOB` are rejected.
pub fn feed_rows(
    conn: &rusqlite::Connection,
    section: &str,
    sql: &str,
    params: &[&dyn rusqlite::ToSql],
    sink: &mut dyn FnMut(&[u8]),
) -> Result<()> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(params)?;
    let mut first = true;
    while let Some(row) = rows.next()? {
        feed_named_row(row, section, &mut first, sink)?;
    }
    Ok(())
}

/// Writes the rows of a query over the module's own tables, for organization `org`, to `sink` in
/// the format of [`feed_rows`]. A contributor of the closing reads through
/// [`PostingReads::own_tables_of`], which is read-only and sees only the rows of the closing's
/// organization; the core binds `:org`, and `params` are the other named parameters.
pub fn feed_own_rows(
    reads: &dyn PostingReads,
    org: &Id,
    section: &str,
    sql: &str,
    params: &[(&str, &dyn rusqlite::ToSql)],
    sink: &mut dyn FnMut(&[u8]),
) -> Result<()> {
    let mut stmt = reads.own_tables_of(org).prepare_cached(sql)?;
    let mut lines: Vec<Vec<u8>> = Vec::new();
    for line in stmt.query_map(params, |row| {
        named_line(row, section).map_err(|e| rusqlite::Error::ToSqlConversionFailure(e.into()))
    })? {
        lines.push(line?);
    }
    let mut first = true;
    for line in lines {
        if first {
            sink(section.as_bytes());
            sink(&[0x1d]);
            first = false;
        }
        sink(&line);
        sink(&[0x1e]);
    }
    Ok(())
}

/// One row of [`feed_rows`]: the header of the section before the first one.
fn feed_named_row(
    row: &rusqlite::Row<'_>,
    section: &str,
    first: &mut bool,
    sink: &mut dyn FnMut(&[u8]),
) -> Result<()> {
    let line = named_line(row, section)?;
    if *first {
        sink(section.as_bytes());
        sink(&[0x1d]);
        *first = false;
    }
    sink(&line);
    sink(&[0x1e]);
    Ok(())
}

/// The columns of a row with a value as `name ‖ ':' ‖ value`, joined by `|` ([`feed_rows`]).
fn named_line(row: &rusqlite::Row<'_>, section: &str) -> Result<Vec<u8>> {
    use rusqlite::types::ValueRef;
    let stmt = row.as_ref();
    let mut line = Vec::new();
    for i in 0..stmt.column_count() {
        let name = stmt.column_name(i)?;
        let value = match row.get_ref(i)? {
            ValueRef::Null => continue,
            ValueRef::Integer(v) => v.to_string().into_bytes(),
            ValueRef::Text(t) => crate::platform::ledger::canonical::canonical_text(
                std::str::from_utf8(t)
                    .map_err(|_| crate::error::Error::internal("текст не UTF-8"))?,
            ),
            ValueRef::Real(_) | ValueRef::Blob(_) => {
                return Err(crate::error::Error::internal(format!(
                    "відбиток закриття: стовпець «{name}» розділу «{section}» — REAL або BLOB"
                )));
            }
        };
        if !line.is_empty() {
            line.push(b'|');
        }
        line.extend_from_slice(name.as_bytes());
        line.push(b':');
        line.extend_from_slice(&value);
    }
    Ok(line)
}
