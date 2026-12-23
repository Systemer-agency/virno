//! The projections of the books that the closing fingerprint hashes
//! (`accounting::closing::fingerprint`): what month closing reads, as canonical lines of
//! [`super::canonical`], sparse and named, so that adding something new and empty does not change a
//! closed month.
//!
//! * **the ledger** ([`ReadCtx::project_ledger`]): the organization's GL entries and register
//!   movements up to the latest of the last days, read **by recorder** (`ORDER BY recorder_id`, the
//!   index `(org_id, recorder_id)`). The recorders come in the byte order of their canonical text
//!   in SQLite and of the 16 bytes of a `uuid` in PostgreSQL alike; within a recorder, Rust sorts
//!   the lines as bytes. Every row has two projections:
//!   * **regulated**: an aggregate within the recorder. The rows are grouped by every
//!     `closing_input` column except the sums (the columns of the logical types `money`,
//!     `quantity`, `resource`: `amount`, `dr_qty`, `cr_qty`, `dr_cur_amount`, `cr_cur_amount`;
//!     `r1..r4`) and by the virtual pairs `dr_regulated_dims`, `cr_regulated_dims`,
//!     `origin_regulated_dims` (the canonical JSON of those pairs in the side's set whose analytic
//!     type is `regulated`, written only when not empty). The sums are added up, and a group whose
//!     sums are all zero is not written (a reversal within a recorder and no group have the same
//!     regulated meaning). «Дт 903 Кт 23 [А] 1 000,00» and «600,00 [Напрям = Веб] + 400,00
//!     [Напрям = Мобільні]» give the same bytes;
//!   * **full**: every row separately, with the columns `closing_input` and `analytic`.
//!
//!   A row counts in a month when it is dated up to the month's last day and its recorder is not a
//!   closing document of this or a later month (`exclude_type` dated on or after the first day).
//!   The group key holds the date, so a group is wholly in a month or out of it.
//! * **card references**: the items that a month's GL entries refer to (the `cards:` section is
//!   frozen with epoch 9): `analytic_object` from `dr_carrier`, `cr_carrier`, `origin_carrier`;
//!   `contract` from the subconto slots of the kind `contract` on the side's account (an account's
//!   kinds are frozen once it has entries, `engine.chart_attributes_frozen`, so the position is
//!   stable);
//! * **the records** ([`ReadCtx::project_records`]): the records of the information registers, by
//!   register (the organization's and the shared ones; a record written by a document counts only
//!   when the document is dated up to the last day and is not an excluded one), as the canonical
//!   line of the `closing_input` columns except the recorder; the accounting policy without the
//!   details of the order that approves it (its section `engine`);
//! * **the cards** ([`ReadCtx::project_card`]): the `closing_input` fields of a card that have a
//!   value, in the byte order of their keys (a field that the card does not have, or that is
//!   `null`, is not written).

use crate::platform::sql;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use kernel::Id;
use sha2::{Digest as _, Sha256};

use super::canonical::{CanonValue, canon_of, canonical_line};
use super::columns::{
    BookColumn, BookColumns, DataClass, GlEntryRow, InfoRecordRow, RegMovementRow,
};
use crate::ctx::ReadCtx;
use crate::error::{Error, Result};
use crate::platform::analytics::regulated::RegulatedTypes;

/// The catalog of the cost objects in the section `cards:`.
pub const CARDS_OF_CARRIERS: &str = "analytic_object";

/// The catalog of contracts in the `cards:` section: the subconto of this kind.
pub const CARDS_OF_CONTRACTS: &str = "contract";

/// The digests of the ledger part of one month, per section (`gl`, `reg`) of each projection;
/// `None` means no rows (the section is not written).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LedgerProjection {
    /// The regulated projection: `gl` and `reg`.
    pub regulated: BTreeMap<&'static str, String>,
    /// The full projection: `gl` and `reg`.
    pub full: BTreeMap<&'static str, String>,
    /// The cards the GL entries of the month refer to: (catalog, item).
    pub card_refs: BTreeSet<(String, Id)>,
}

/// What the books tables share in [`ReadCtx::project_ledger`]: the closing documents whose rows are
/// left out, the regulated analytic types and the chart.
struct Shared {
    excluded: HashMap<String, NaiveDate>,
    regulated: RegulatedTypes,
    chart: super::accounts::Chart,
}

impl Shared {
    fn read(ctx: &ReadCtx<'_>, org: &Id, exclude_type: &str) -> Result<Self> {
        Ok(Shared {
            excluded: ctx.excluded_documents(org, exclude_type)?,
            regulated: RegulatedTypes::read(ctx)?,
            chart: ctx.chart()?,
        })
    }
}

/// The projections of one books table for one month ([`ReadCtx::project_table`]).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TableProjection {
    /// The digest of the regulated projection (`None` if there are no lines).
    pub regulated: Option<String>,
    /// The digest of the full projection (`None` if there are no rows).
    pub full: Option<String>,
    /// The cards the rows refer to.
    pub card_refs: BTreeSet<(String, Id)>,
}

/// The record lines of one register in one month, sorted as bytes: over the `closing_input` columns
/// (the regulated projection) and over `closing_input` and `analytic` (the full one).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RecordLines {
    pub regulated: Vec<Vec<u8>>,
    pub full: Vec<Vec<u8>>,
}

/// A value of a column kept past its row (a group of the regulated projection).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owned {
    Int(i64),
    Text(String),
    Date(NaiveDate),
    Json(String),
}

impl Owned {
    fn of(v: &CanonValue<'_>) -> Self {
        match v {
            CanonValue::Int(i) => Owned::Int(*i),
            CanonValue::Text(t) => Owned::Text((*t).to_string()),
            CanonValue::Date(d) => Owned::Date(*d),
            CanonValue::Json(j) => Owned::Json((*j).to_string()),
        }
    }

    fn canon(&self) -> CanonValue<'_> {
        match self {
            Owned::Int(i) => CanonValue::Int(*i),
            Owned::Text(t) => CanonValue::Text(t),
            Owned::Date(d) => CanonValue::Date(*d),
            Owned::Json(j) => CanonValue::Json(j),
        }
    }
}

/// A group in a recorder's regulated projection.
struct Group {
    /// The pairs of the group key (the columns `closing_input` but the sums, and the virtual
    /// pairs of the regulated analytic types).
    key: Vec<(&'static str, Owned)>,
    /// The sums by column (`None` if no row of the group had a value).
    sums: Vec<(&'static str, Option<i128>)>,
    date: NaiveDate,
}

/// The projected rows of one recorder (a row belongs to a month by its date).
#[derive(Default)]
struct RecorderRows {
    /// The full line of each row with its date.
    full: Vec<(NaiveDate, Vec<u8>)>,
    /// The groups of the regulated projection, by their key line.
    groups: BTreeMap<Vec<u8>, Group>,
    /// The card references of each row, with the row's date.
    refs: Vec<(NaiveDate, String, Id)>,
    /// The marks of the rows without a canonical line, with their dates (both projections).
    broken: Vec<(NaiveDate, Vec<u8>)>,
}

/// The mark of a row without a canonical line, `!<tag>|<why>`: a deterministic line that no
/// canonical line equals (a canonical line starts with its tag).
fn broken_mark(tag: &str, why: &str) -> Vec<u8> {
    let mut out = b"!".to_vec();
    out.extend_from_slice(tag.as_bytes());
    out.push(b'|');
    out.extend_from_slice(&super::canonical::canonical_text(why));
    out
}

/// How a table of the books is projected: its columns and the places of the conditions.
struct Plan {
    tag: &'static str,
    /// The columns `closing_input` and `analytic`, in the order of the select (after the
    /// recorder).
    columns: Vec<&'static BookColumn>,
    sql: String,
    date: usize,
    /// The places of the cost objects of the sides (`dr_`, `cr_`, `origin_carrier`).
    carriers: Vec<usize>,
    /// Per side (`dr`, `cr`, `origin`): the place of its account and of its three subconto.
    sides: Vec<(usize, [usize; 3])>,
}

impl Plan {
    fn of<C: BookColumns>() -> Plan {
        let mut columns: Vec<&'static BookColumn> = C::COLUMNS
            .iter()
            .filter(|c| matches!(c.class, DataClass::ClosingInput | DataClass::Analytic))
            .collect();
        // byte order: sorting by name gives the order of the pairs of a canonical line, so the
        // pairs are never sorted per row.
        columns.sort_by(|a, b| a.name.as_bytes().cmp(b.name.as_bytes()));
        let list: Vec<&str> = columns.iter().map(|c| sql::col(c.name)).collect();
        let sql = format!(
            "SELECT recorder_id, {} FROM {} WHERE org_id = ?1 AND date <= ?2 ORDER BY recorder_id",
            list.join(", "),
            C::TABLE
        );
        let at = |name: &str| columns.iter().position(|c| c.name == name);
        // saturate: a table without the column has no position for it (for the movements a missing
        // date is impossible, since every table of the books has that column; only the GL entries
        // have the sides)
        let date = at("date").unwrap_or(usize::MAX);
        let carriers = ["dr_carrier", "cr_carrier", "origin_carrier"]
            .iter()
            .filter_map(|n| at(n))
            .collect();
        let sides = ["dr", "cr", "origin"]
            .iter()
            .filter_map(|side| {
                let account = at(&format!("{side}_account"))?;
                // saturate: a side without the column of a subconto has no place of it, as the
                // date above
                let sub = |n: usize| at(&format!("{side}_sub{n}")).unwrap_or(usize::MAX);
                Some((account, [sub(1), sub(2), sub(3)]))
            })
            .collect();
        Plan {
            tag: C::TAG,
            columns,
            sql,
            date,
            carriers,
            sides,
        }
    }
}

/// The side of a dimension set column (`dr_dims` → `dr`).
fn side_of_dims(name: &str) -> Option<&str> {
    name.strip_suffix("_dims")
}

impl ReadCtx<'_> {
    /// The ledger part of the fingerprint of each month in `months` (`(first, last)`) for `org`, in
    /// the same order: one read of the GL entries and one of the movements (see the module doc).
    pub fn project_ledger(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        exclude_type: &str,
    ) -> Result<Vec<LedgerProjection>> {
        if months.is_empty() {
            return Ok(Vec::new());
        }
        let mut out: Vec<LedgerProjection> =
            months.iter().map(|_| LedgerProjection::default()).collect();
        // What both tables read, once.
        let shared = Shared::read(self, org, exclude_type)?;
        for (section, table) in [
            (
                "gl",
                self.project_table_with::<GlEntryRow<'static>>(org, months, &shared, true)?,
            ),
            (
                "reg",
                self.project_table_with::<RegMovementRow<'static>>(org, months, &shared, false)?,
            ),
        ] {
            for (month, t) in out.iter_mut().zip(table) {
                if let Some(d) = t.regulated {
                    month.regulated.insert(section, d);
                }
                if let Some(d) = t.full {
                    month.full.insert(section, d);
                }
                month.card_refs.extend(t.card_refs);
            }
        }
        Ok(out)
    }

    /// One books table of [`Self::project_ledger`], read by the declaration `C` (its columns
    /// `closing_input` and `analytic`): per month, the digests of both projections and, with
    /// `cards`, the cards the rows refer to. It is generic over the declaration, so the tests read
    /// the same rows by another declaration (a column added later,
    /// `engine/tests/it/book_columns.rs`).
    pub fn project_table<C: BookColumns>(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        exclude_type: &str,
        cards: bool,
    ) -> Result<Vec<TableProjection>> {
        let shared = Shared::read(self, org, exclude_type)?;
        self.project_table_with::<C>(org, months, &shared, cards)
    }

    /// [`Self::project_table`] with what the tables share, read once.
    fn project_table_with<C: BookColumns>(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        shared: &Shared,
        cards: bool,
    ) -> Result<Vec<TableProjection>> {
        let mut out: Vec<TableProjection> =
            months.iter().map(|_| TableProjection::default()).collect();
        let Some(latest) = months.iter().map(|(_, last)| *last).max() else {
            return Ok(out);
        };
        let plan = Plan::of::<C>();
        let (excluded, regulated, chart) = (&shared.excluded, &shared.regulated, &shared.chart);
        let mut reg_h: Vec<Option<Sha256>> = months.iter().map(|_| None).collect();
        let mut full_h: Vec<Option<Sha256>> = months.iter().map(|_| None).collect();
        let flush = |recorder: &str,
                     acc: RecorderRows,
                     reg_h: &mut Vec<Option<Sha256>>,
                     full_h: &mut Vec<Option<Sha256>>,
                     out: &mut Vec<TableProjection>|
         -> Result<()> {
            let excluded_from = excluded.get(recorder).copied();
            // The recorder's lines are built and sorted once; each month takes those dated up to
            // its last day, in that order.
            let mut full = acc.full;
            full.sort_unstable_by(|a, b| a.1.cmp(&b.1));
            let mut groups: Vec<(NaiveDate, Vec<u8>)> = Vec::with_capacity(acc.groups.len());
            for g in acc.groups.values() {
                if let Some(line) = group_line(plan.tag, g)? {
                    groups.push((g.date, line));
                }
            }
            groups.extend(acc.broken);
            groups.sort_unstable_by(|a, b| a.1.cmp(&b.1));
            for (i, (first, last)) in months.iter().enumerate() {
                if excluded_from.is_some_and(|x| x >= *first) {
                    continue;
                }
                for (_, l) in full.iter().filter(|(d, _)| d <= last) {
                    let h = full_h[i].get_or_insert_with(Sha256::new);
                    h.update(l);
                    h.update([0x1e]);
                }
                for (_, l) in groups.iter().filter(|(d, _)| d <= last) {
                    let h = reg_h[i].get_or_insert_with(Sha256::new);
                    h.update(l);
                    h.update([0x1e]);
                }
                for (d, catalog, id) in &acc.refs {
                    if d <= last {
                        out[i].card_refs.insert((catalog.clone(), *id));
                    }
                }
            }
            Ok(())
        };
        let mut stmt = self.conn().prepare(&plan.sql)?;
        let mut rows = stmt.query(rusqlite::params![org, latest])?;
        let mut current: Option<String> = None;
        let mut acc = RecorderRows::default();
        while let Some(row) = rows.next()? {
            let recorder: String = row.get(0)?;
            if current.as_deref() != Some(recorder.as_str()) {
                if let Some(prev) = current.take() {
                    flush(
                        &prev,
                        std::mem::take(&mut acc),
                        &mut reg_h,
                        &mut full_h,
                        &mut out,
                    )?;
                }
                current = Some(recorder);
            }
            project_row(
                self,
                &plan,
                row,
                regulated,
                cards.then_some(chart),
                &mut acc,
            )?;
        }
        if let Some(prev) = current.take() {
            flush(&prev, acc, &mut reg_h, &mut full_h, &mut out)?;
        }
        for (i, (r, f)) in reg_h.into_iter().zip(full_h).enumerate() {
            out[i].regulated = r.map(|h| hex::encode(h.finalize()));
            out[i].full = f.map(|h| hex::encode(h.finalize()));
        }
        Ok(out)
    }

    /// The documents of the type `exclude_type` of the organization: id (text) → date.
    fn excluded_documents(
        &self,
        org: &Id,
        exclude_type: &str,
    ) -> Result<HashMap<String, NaiveDate>> {
        let mut stmt = self.conn().prepare_cached(
            "SELECT id, date FROM pri_core_documents WHERE type = ?1 AND org_id = ?2",
        )?;
        let rows = stmt.query_map(rusqlite::params![exclude_type, org], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, NaiveDate>(1)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The information register records that go into the fingerprint of each month of `months`: for
    /// each month and register, the canonical lines sorted as bytes (see the module doc).
    pub fn project_records(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        exclude_type: &str,
    ) -> Result<Vec<BTreeMap<String, RecordLines>>> {
        self.project_records_of::<InfoRecordRow<'static>>(org, months, exclude_type)
    }

    /// [`Self::project_records`] with the declaration `I` of the records (tests read the same rows
    /// with another declaration, `engine/tests/it/book_columns.rs`).
    pub fn project_records_of<I: BookColumns>(
        &self,
        org: &Id,
        months: &[(NaiveDate, NaiveDate)],
        exclude_type: &str,
    ) -> Result<Vec<BTreeMap<String, RecordLines>>> {
        let mut out: Vec<BTreeMap<String, RecordLines>> =
            months.iter().map(|_| BTreeMap::new()).collect();
        let Some(latest) = months.iter().map(|(_, last)| *last).max() else {
            return Ok(out);
        };
        // The columns `closing_input` and `analytic` but the recorder, which the conditions read.
        let columns: Vec<&'static BookColumn> = I::COLUMNS
            .iter()
            .filter(|c| {
                matches!(c.class, DataClass::ClosingInput | DataClass::Analytic)
                    && c.name != "recorder_id"
            })
            .collect();
        let list: Vec<&str> = columns.iter().map(|c| sql::col(c.name)).collect();
        let sql = format!(
            "SELECT {},
                    recorder_id IS NULL,
                    (SELECT d.date FROM pri_core_documents d WHERE d.id = i.recorder_id),
                    (SELECT d.date FROM pri_core_documents d
                      WHERE d.id = i.recorder_id AND d.type = ?3 AND d.org_id = ?1)
               FROM {} i
              WHERE (org_id = ?1 OR org_id IS NULL) AND period <= ?2",
            list.join(", "),
            I::TABLE
        );
        let n = columns.len();
        let place = |name: &str| {
            columns
                .iter()
                .position(|c| c.name == name)
                .ok_or_else(|| Error::internal(format!("книга відомостей без колонки «{name}»")))
        };
        let (register_at, period_at, value_at) =
            (place("register")?, place("period")?, place("value")?);
        let mut stmt = self.conn().prepare(&sql)?;
        let mut rows = stmt.query(rusqlite::params![org, latest, exclude_type])?;
        while let Some(row) = rows.next()? {
            let register: String = row.get(register_at)?;
            let period: NaiveDate = row.get(period_at)?;
            let free: bool = row.get(n)?;
            let recorded: Option<NaiveDate> = row.get(n + 1)?;
            let excluded: Option<NaiveDate> = row.get(n + 2)?;
            // The lines of the record: from the `closing_input` columns (regulated) and from the
            // `closing_input` and `analytic` columns (full). A record that has no canonical line
            // (written past the write API) puts its mark into both.
            let lines = || -> Result<(Vec<u8>, Vec<u8>)> {
                // The accounting policy goes in without the details of the order that approves it
                // (its section `engine`: number, date, place and ground of a change,
                // `accounting::policy::APPROVAL_SECTION`). No closing reads them, and they may be
                // filled in for an edition of a closed period (`policy.set`).
                let policy_value: Option<String> = if register == super::info::ACCOUNTING_POLICY {
                    let text: Option<String> = row.get(value_at)?;
                    text.map(|t| -> Result<String> {
                        let mut v: serde_json::Value = serde_json::from_str(&t)?;
                        if let Some(map) = v.as_object_mut() {
                            map.remove("engine");
                        }
                        Ok(v.to_string())
                    })
                    .transpose()?
                } else {
                    None
                };
                let mut values = Vec::with_capacity(n);
                for (i, col) in columns.iter().enumerate() {
                    let value = if i == value_at && policy_value.is_some() {
                        policy_value.as_deref().map(CanonValue::Json)
                    } else {
                        canon_of(col, row.get_ref(i)?)?
                    };
                    values.push((col.name, value));
                }
                let full = canonical_line(I::TAG, &values)?;
                let regulated_values: Vec<(&str, Option<CanonValue<'_>>)> = columns
                    .iter()
                    .zip(&values)
                    .filter(|(c, _)| c.class == DataClass::ClosingInput)
                    .map(|(_, v)| *v)
                    .collect();
                Ok((canonical_line(I::TAG, &regulated_values)?, full))
            };
            let (regulated, full) = lines().unwrap_or_else(|e| {
                let mark = broken_mark(I::TAG, &e.to_string());
                (mark.clone(), mark)
            });
            for (i, (first, last)) in months.iter().enumerate() {
                let counts = free
                    || (recorded.is_some_and(|d| d <= *last)
                        && excluded.is_none_or(|x| x < *first));
                if period <= *last && counts {
                    let lines = out[i].entry(register.clone()).or_default();
                    lines.regulated.push(regulated.clone());
                    lines.full.push(full.clone());
                }
            }
        }
        for month in &mut out {
            for lines in month.values_mut() {
                lines.regulated.sort_unstable();
                lines.full.sort_unstable();
            }
        }
        Ok(out)
    }

    /// A card's line in the fingerprint: its `closing_input` fields that have a value (classes of
    /// the catalog `catalog`, `App::card_field_classes`), in the byte order of their keys, under
    /// the tag `tag`. `None` if no such field has a value (nothing is written).
    pub fn project_card(&self, catalog: &str, item: &Id, tag: &str) -> Result<Option<Vec<u8>>> {
        let mut keys: Vec<&str> = self
            .app()
            .card_field_classes(catalog)
            .filter(|c| c.class == DataClass::ClosingInput)
            .map(|c| c.key)
            .collect();
        if catalog != "organization" {
            // Cards the books refer to (`cards:`): core fields only, so the regulated fingerprint
            // of a database does not depend on the modules in a build.
            keys = self
                .app()
                .card_field_classes(catalog)
                .filter(|c| {
                    c.class == DataClass::ClosingInput
                        && crate::platform::declare::CORE_MODULES.contains(&c.module.as_str())
                })
                .map(|c| c.key)
                .collect();
        }
        if keys.is_empty() {
            return Ok(None);
        }
        keys.sort_unstable();
        keys.dedup();
        let data: Option<String> = rusqlite::OptionalExtension::optional(
            self.conn()
                .prepare_cached("SELECT data FROM pri_core_catalog_items WHERE id = ?1")?
                .query_row([item], |r| r.get(0)),
        )?;
        let Some(data) = data else {
            return Ok(None);
        };
        let data: serde_json::Value = serde_json::from_str(&data)?;
        let mut texts: Vec<(&str, String)> = Vec::new();
        for key in keys {
            match data.get(key) {
                None | Some(serde_json::Value::Null) => {}
                Some(v) => texts.push((key, v.to_string())),
            }
        }
        if texts.is_empty() {
            return Ok(None);
        }
        let pairs: Vec<(&str, Option<CanonValue<'_>>)> = texts
            .iter()
            .map(|(key, json)| (*key, Some(CanonValue::Json(json))))
            .collect();
        // A card with a field that has no canonical JSON (a fraction written past the forms) gets
        // its mark.
        Ok(Some(
            canonical_line(tag, &pairs).unwrap_or_else(|e| broken_mark(tag, &e.to_string())),
        ))
    }
}

/// One row of a recorder into its projections.
fn project_row(
    ctx: &ReadCtx<'_>,
    plan: &Plan,
    row: &rusqlite::Row<'_>,
    regulated: &RegulatedTypes,
    chart: Option<&super::accounts::Chart>,
    acc: &mut RecorderRows,
) -> Result<()> {
    let mut values: Vec<(&'static str, Option<CanonValue<'_>>)> =
        Vec::with_capacity(plan.columns.len());
    let mut broken: Option<String> = None;
    for (i, col) in plan.columns.iter().enumerate() {
        match canon_of(col, row.get_ref(1 + i)?) {
            Ok(v) => values.push((col.name, v)),
            Err(e) => {
                broken.get_or_insert_with(|| e.to_string());
                values.push((col.name, None));
            }
        }
    }
    let date = match values.get(plan.date) {
        Some((_, Some(CanonValue::Date(d)))) => *d,
        // saturate: a row without a readable date counts from the start (every month sees it)
        _ => NaiveDate::MIN,
    };
    let full = match broken {
        None => canonical_line(plan.tag, &values),
        Some(e) => Err(Error::internal(e)),
    };
    let full = match full {
        Ok(line) => line,
        Err(e) => {
            // A row that has no canonical line (written past the write API) puts its mark into both
            // projections: the month becomes «потребує перезакриття» and the journal check names
            // the row, so the fingerprint does not fail for the whole organization.
            let mark = broken_mark(plan.tag, &e.to_string());
            acc.full.push((date, mark.clone()));
            acc.broken.push((date, mark));
            return Ok(());
        }
    };
    acc.full.push((date, full));
    // The regulated projection: the key is the `closing_input` columns except the sums, plus the
    // virtual pairs of the regulated types of the sets; the sums are kept apart.
    let mut key: Vec<(&'static str, Option<CanonValue<'_>>)> = Vec::with_capacity(values.len());
    let mut sums: Vec<(&'static str, Option<i128>)> = Vec::new();
    let mut virtual_pairs: Vec<(&'static str, String)> = Vec::new();
    for (col, (name, value)) in plan.columns.iter().zip(&values) {
        match col.class {
            DataClass::ClosingInput if col.logical.summed() => {
                let v = match value {
                    Some(CanonValue::Int(i)) => Some(i128::from(*i)),
                    _ => None,
                };
                sums.push((name, v));
            }
            DataClass::ClosingInput => {
                if value.is_some() {
                    key.push((name, *value));
                }
            }
            DataClass::Analytic => {
                if let (Some(side), Some(CanonValue::Text(set))) = (side_of_dims(name), value)
                    && let Some(json) = regulated.pairs_json(ctx, set)?
                {
                    virtual_pairs.push((regulated_name(side)?, json));
                }
            }
            // `posting_input` is of a card, not of a column (the macro `#[col]` refuses it)
            DataClass::PostingInput | DataClass::Protected | DataClass::Technical => {}
        }
    }
    for (name, json) in &virtual_pairs {
        key.push((name, Some(CanonValue::Json(json))));
    }
    let key_line = canonical_line(plan.tag, &key)?;
    match acc.groups.get_mut(&key_line) {
        Some(g) => {
            for ((_, total), (_, v)) in g.sums.iter_mut().zip(&sums) {
                if let Some(v) = v {
                    *total = Some(match *total {
                        Some(t) => t + v,
                        None => *v,
                    });
                }
            }
        }
        None => {
            // The values are kept only for a new group (its line is built once, at the end).
            let key = key
                .iter()
                .filter_map(|(n, v)| v.as_ref().map(|v| (*n, Owned::of(v))))
                .collect();
            acc.groups.insert(key_line, Group { key, sums, date });
        }
    }
    // The references of the cards (the GL entries only).
    if let Some(chart) = chart {
        let get = |at: usize| -> Option<&str> {
            match values.get(at) {
                Some((_, Some(CanonValue::Text(t)))) => Some(*t),
                _ => None,
            }
        };
        for &at in &plan.carriers {
            if let Some(id) = get(at) {
                acc.refs
                    .push((date, CARDS_OF_CARRIERS.to_string(), parse_id(id)?));
            }
        }
        for (account_at, subs_at) in &plan.sides {
            let Some(account) = get(*account_at) else {
                continue;
            };
            let Some(acc_def) = chart.get(account) else {
                continue;
            };
            for (i, kind) in acc_def.subconto.iter().enumerate().take(3) {
                if kind == CARDS_OF_CONTRACTS
                    && let Some(id) = get(subs_at[i])
                    && let Ok(id) = Id::parse(id)
                {
                    acc.refs.push((date, CARDS_OF_CONTRACTS.to_string(), id));
                }
            }
        }
    }
    Ok(())
}

/// The name of a side's virtual pair of regulated types.
fn regulated_name(side: &str) -> Result<&'static str> {
    match side {
        "dr" => Ok("dr_regulated_dims"),
        "cr" => Ok("cr_regulated_dims"),
        "origin" => Ok("origin_regulated_dims"),
        other => Err(Error::internal(format!(
            "невідома сторона набору «{other}»"
        ))),
    }
}

fn parse_id(text: &str) -> Result<Id> {
    Id::parse(text).map_err(|_| Error::internal(format!("не ідентифікатор: «{text}»")))
}

/// A group's line: its key and sums. `None` if every sum is zero (the group is not written).
fn group_line(tag: &str, g: &Group) -> Result<Option<Vec<u8>>> {
    if g.sums.iter().all(|(_, s)| s.is_none_or(|v| v == 0)) {
        return Ok(None);
    }
    let mut pairs: Vec<(&'static str, Option<CanonValue<'_>>)> =
        g.key.iter().map(|(n, v)| (*n, Some(v.canon()))).collect();
    for (name, sum) in &g.sums {
        let v = sum
            .map(|s| {
                i64::try_from(s)
                    .map_err(|_| Error::internal(format!("сума «{name}» поза межами i64")))
            })
            .transpose()?;
        pairs.push((name, v.map(CanonValue::Int)));
    }
    Ok(Some(canonical_line(tag, &pairs)?))
}
