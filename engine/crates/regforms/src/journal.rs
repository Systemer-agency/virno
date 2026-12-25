//! Journal of submissions `tax_submissions`: every file given to the user, byte for byte, with its
//! counters `C_DOC_TYPE`, `C_DOC_CNT` and state.
//!
//! Rules:
//! * an exported file is never overwritten: a correction is a new document («звітний новий» before
//!   the deadline, «уточнюючий» after it — п. 50.1 ПКУ);
//! * `C_DOC_TYPE` of a new document = the maximum among the documents of the same form, period and
//!   `C_DOC_CNT` + 1 (наказ № 729);
//! * a submission the DPS rejected (marked `rejected`) does not count: the document is filed again
//!   with the same numbers;
//! * statuses: `exported` → `accepted` | `rejected` (DPS receipts are entered by hand: automatic
//!   exchange is outside the MVP).
//!
//! The journal is this crate's table: another crate reads it through [`list`], [`package_files`],
//! [`prior`], [`filed_packages`] over its reads (`&dyn engine::BoundedReads`, read-only:
//! `own_tables`) and writes it only through [`set_filled_on`] over its write context
//! (`WriteCtx::write_own`); no function of the crate takes a connection.

use engine::codes::CodeEnum;
use engine::platform::sql;
use engine::prelude::ChangeFrom;
use engine::{Migration, WriteCtx};
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};

use crate::assemble::Role;
use crate::document::DocState;
use crate::period::ReportPeriod;
use kernel::Id;

/// The journal table, part of the base schema of epoch 9 (`regforms_e9_001`, generated from the
/// declarations). It is the only place that records that a report is filed («подано»,
/// [`crate::filing`]). A row has one of three origins (`origin`):
/// * `EXPORT`: a file given to the user, byte for byte, with its receipt (`status`);
/// * `MARK`: the accountant states that the report is filed (through filing software, the
///   electronic cabinet or on paper; `doc_id` is its declaration document): no file, always
///   `ACCEPTED`;
/// * `OPENING`: a report filed before the start of accounting, written by the module's opening data
///   (`doc_id` is that document): no file, always `ACCEPTED`.
///
/// `submission_key` keeps a separate history for each of several documents of one form for the same
/// period (a land declaration per territorial community and kind of payment).
// The Держстат forms an organization does not file have their own table: only a respondent of a
// form's survey files it, and the accountant switches off the others. The «подано» mark of the
// reporting calendar is a `MARK` row of the journal, not a separate table.
pub const MIGRATIONS: &[Migration] = &[Migration::base(
    "regforms_e9_001",
    engine::platform::schema::SNAPSHOT,
    TABLES,
    "",
)];

/// Status of a submission. The labels are those of the ДПС format ([`Status::label_for`] covers the
/// other formats).
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    engine::CodeEnum,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformStatus")]
pub enum Status {
    /// Given to the user (downloaded); the result of filing is unknown.
    #[value(code = "EXPORTED", label = "вивантажено")]
    Exported,
    /// The DPS accepted the document (receipt № 2 «прийнято»).
    #[value(code = "ACCEPTED", label = "прийнято ДПС")]
    Accepted,
    /// The DPS did not accept it: the document is considered not filed.
    #[value(code = "REJECTED", label = "не прийнято ДПС")]
    Rejected,
}

impl Status {
    /// The label with the recipient of the format: «прийнято ДПС», «прийнято Держстатом».
    pub fn label_for(self, format: crate::format::XmlFormat) -> &'static str {
        use crate::format::XmlFormat;
        match (self, format) {
            (Status::Exported, _) => "вивантажено",
            (Status::Accepted, XmlFormat::Dps) => "прийнято ДПС",
            (Status::Rejected, XmlFormat::Dps) => "не прийнято ДПС",
            (Status::Accepted, XmlFormat::Derzhstat) => "прийнято Держстатом",
            (Status::Rejected, XmlFormat::Derzhstat) => "не прийнято Держстатом",
        }
    }
}

/// A row of the journal (without the file bytes).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformSubmission")]
pub struct Submission {
    pub id: Id,
    /// All files exported together share it (the id of the main file's row).
    pub package_id: Id,
    pub org: Id,
    pub form: String,
    /// Code of the package main form.
    pub package_form: String,
    pub title: String,
    pub role: Role,
    pub period: ReportPeriod,
    pub period_label: String,
    pub state: DocState,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    pub file_name: String,
    pub size: u64,
    pub sha256: String,
    pub d_fill: chrono::NaiveDate,
    pub status: Status,
    pub status_label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_note: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status_at: Option<String>,
    pub created_at: String,
    /// Key of a keyed package ([`crate::FormPackage::keyed_by`]), e.g. `<community>|land_tax`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub submission_key: Option<String>,
    /// The last day to file the form for its period (п. 49.18, 49.20 ПКУ).
    // Filled by `regforms.submission.list`; absent for a form made for a document (a tax invoice,
    // an adjustment): «звітний новий» / «уточнюючий» (п. 50.1 ПКУ) are not for it (trade-vat-c-11).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline: Option<chrono::NaiveDate>,
    /// To whom the form is filed by that deadline (a dated rule of the package,
    /// [`crate::FormPackage::deadline_note_for`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deadline_note: Option<String>,
}

/// A new row.
pub struct NewSubmission<'a> {
    pub id: Id,
    pub package_id: Id,
    pub org: Id,
    pub form: &'a str,
    pub package_form: &'a str,
    pub title: &'a str,
    pub role: Role,
    pub period: ReportPeriod,
    pub state: DocState,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub doc_id: Option<Id>,
    pub file_name: &'a str,
    pub bytes: &'a [u8],
    pub d_fill: chrono::NaiveDate,
    pub created_at: &'a str,
    pub submission_key: Option<&'a str>,
}

const COLUMNS: &str = "id, package_id, org, form, package_form, title, role, period, c_doc_stan, \
    c_doc_type, c_doc_cnt, doc_id, file_name, size, sha256, d_fill, status, status_note, \
    status_at, created_at, submission_key";

/// An error for a journal value the program cannot read (written by another program or edited by
/// hand). It names the column and the value. Nothing is substituted: a period in the year 2000 or
/// the status «вивантажено» would show the file under another period or state in the journal and
/// the deadlines.
fn unreadable(column: usize, ty: rusqlite::types::Type, message: String) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        ty,
        format!("журнал поданих звітів: {message}").into(),
    )
}

fn row_to(r: &rusqlite::Row<'_>) -> rusqlite::Result<Submission> {
    use rusqlite::types::Type;
    let period: String = r.get(7)?;
    let period =
        ReportPeriod::parse(&period).map_err(|e| unreadable(7, Type::Text, e.to_string()))?;
    let status: String = r.get(16)?;
    let status = Status::parse(&status).ok_or_else(|| {
        unreadable(
            16,
            Type::Text,
            format!("невідомий статус подання «{status}»"),
        )
    })?;
    let d_fill: String = r.get(15)?;
    let d_fill = chrono::NaiveDate::parse_from_str(&d_fill, "%Y-%m-%d").map_err(|_| {
        unreadable(
            15,
            Type::Text,
            format!("некоректна дата заповнення «{d_fill}»"),
        )
    })?;
    let role: String = r.get(6)?;
    let role = Role::parse(&role)
        .ok_or_else(|| unreadable(6, Type::Text, format!("невідома роль файлу «{role}»")))?;
    let stan: u32 = r.get(8)?;
    let state = DocState::from_code(stan).ok_or_else(|| {
        unreadable(
            8,
            Type::Integer,
            format!("невідомий стан документа C_DOC_STAN «{stan}»"),
        )
    })?;
    let size: i64 = r.get(13)?;
    let form: String = r.get(3)?;
    Ok(Submission {
        id: r.get(0)?,
        package_id: r.get(1)?,
        org: r.get(2)?,
        package_form: r.get(4)?,
        title: r.get(5)?,
        role,
        period,
        period_label: period.label(),
        state,
        c_doc_type: r.get(9)?,
        c_doc_cnt: r.get(10)?,
        doc_id: r.get(11)?,
        file_name: r.get(12)?,
        size: u64::try_from(size).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(
                13,
                rusqlite::types::Type::Integer,
                Box::new(e),
            )
        })?,
        sha256: r.get(14)?,
        d_fill,
        status,
        status_label: status
            .label_for(crate::schemas::format_of(&form))
            .to_string(),
        form,
        status_note: r.get(17)?,
        status_at: r.get(18)?,
        created_at: r.get(19)?,
        submission_key: r.get(20)?,
        deadline: None,
        deadline_note: None,
    })
}

/// This crate's scope (`CoreBuilder::table_scope`, set by `register_core`). Every function here
/// reads or writes the journal as `regforms`, whoever calls it: `payroll`, `localtax` and `vat`
/// read it, `vat` also sets a filling date in it, and the module table guard lets only the owner
/// touch the tables.
static SCOPE: std::sync::OnceLock<engine::platform::acting::ModuleScope> =
    std::sync::OnceLock::new();

/// Stores the crate's scope on the first registration (the module code is the same in every
/// application).
pub(crate) fn set_scope(scope: engine::platform::acting::ModuleScope) {
    SCOPE.get_or_init(|| scope);
}

/// Runs `f` as this crate (as is, before its registration: the unit tests of the journal).
fn own<R>(f: impl FnOnce() -> R) -> R {
    match SCOPE.get() {
        Some(s) => s.run(f),
        None => f(),
    }
}

/// The date from which a journal row for `period` affects computed results: the first day of the
/// reporting period (`WriteCtx::write_own`).
fn period_from(period: &ReportPeriod) -> ChangeFrom {
    ChangeFrom::Date(period.start().first_day())
}

/// The statements the rows of the journal are written with: the handle of
/// `WriteCtx::write_own` (and, in the unit tests of the journal, a bare connection).
trait Statements {
    fn execute<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize>;
    fn query_row<T, P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
        f: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T>;
}

impl Statements for engine::prelude::OwnConn<'_> {
    fn execute<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize> {
        engine::prelude::OwnConn::execute(self, sql, params)
    }
    fn query_row<T, P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
        f: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> rusqlite::Result<T> {
        engine::prelude::OwnConn::query_row(self, sql, params, f)
    }
}

/// Stores an exported file.
pub(crate) fn insert(ctx: &mut WriteCtx<'_>, s: &NewSubmission<'_>) -> engine::Result<()> {
    own(|| {
        ctx.write_own(
            TAX_SUBMISSIONS,
            Some(&s.org),
            period_from(&s.period),
            |conn| insert_row(conn, s),
        )
    })
}

/// The row of an exported file.
fn insert_row(conn: &impl Statements, s: &NewSubmission<'_>) -> rusqlite::Result<()> {
    use sha2::Digest;
    let sha = hex::encode(sha2::Sha256::digest(s.bytes));
    let size = i64::try_from(s.bytes.len())
        .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
    let seq: i64 = conn.query_row(
        "SELECT COALESCE(MAX(seq), 0) + 1 FROM pri_regforms_tax_submissions",
        [],
        |r| r.get(0),
    )?;
    conn.execute(
        "INSERT INTO pri_regforms_tax_submissions (id, origin, package_id, org, form,
                package_form, title, role, period, period_type, period_month, period_year,
                c_doc_stan, c_doc_type, c_doc_cnt, doc_id, file_name, xml, size, sha256, d_fill,
                status, created_at, seq, submission_key)
             VALUES (?1, ?24, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15,
                ?16, ?17, ?18, ?19, ?20, ?25, ?21, ?22, ?23)",
        params![
            s.id,
            s.package_id,
            s.org,
            s.form,
            s.package_form,
            s.title,
            s.role.code(),
            s.period.to_string(),
            s.period.kind().code(),
            s.period.end().month(),
            s.period.year_of().get(),
            s.state.code(),
            s.c_doc_type,
            s.c_doc_cnt,
            s.doc_id,
            s.file_name,
            s.bytes,
            size,
            sha,
            s.d_fill.format("%Y-%m-%d").to_string(),
            s.created_at,
            seq,
            s.submission_key,
            Origin::Export.sql(),
            Status::Exported.sql(),
        ],
    )?;
    Ok(())
}

/// Filter of [`list`].
#[derive(Debug, Clone, Default)]
pub struct Filter {
    pub org: Option<Id>,
    pub form: Option<String>,
    pub year: Option<i32>,
    pub status: Option<Status>,
    /// Only the main files of packages.
    pub main_only: bool,
    pub doc_id: Option<Id>,
}

/// The journal's exported files (`EXPORT` rows), newest first. Only [`crate::filing`] reads the
/// «подано» facts that have no file (an accountant's mark, a report filed before the start of
/// accounting).
pub fn list(reads: &dyn engine::BoundedReads, f: &Filter) -> engine::Result<Vec<Submission>> {
    own(|| {
        let mut sql =
            format!("SELECT {COLUMNS} FROM pri_regforms_tax_submissions WHERE origin = :origin");
        let mut args: Vec<(&str, Box<dyn rusqlite::ToSql>)> =
            vec![(":origin", Box::new(Origin::Export.sql()))];
        if let Some(form) = &f.form {
            args.push((":form", Box::new(form.clone())));
            sql.push_str(" AND (form = :form OR package_form = :form)");
        }
        if let Some(y) = f.year {
            args.push((":year", Box::new(y)));
            sql.push_str(" AND period_year = :year");
        }
        if let Some(s) = f.status {
            args.push((":status", Box::new(s.code())));
            sql.push_str(" AND status = :status");
        }
        if let Some(d) = f.doc_id {
            args.push((":doc", Box::new(d)));
            sql.push_str(" AND doc_id = :doc");
        }
        if f.main_only {
            args.push((":annex", Box::new(Role::Annex.sql())));
            sql.push_str(" AND role <> :annex AND id = package_id");
        }
        let params: Vec<(&str, &dyn rusqlite::ToSql)> =
            args.iter().map(|(name, v)| (*name, v.as_ref())).collect();
        // The files of one organization are read as its rows: a remembered read that asked for
        // them (the day a return was filed) is kept until the journal of that organization changes.
        let order = " ORDER BY seq DESC";
        Ok(match f.org {
            Some(org) => {
                sql.push_str(" AND org = :org");
                sql.push_str(order);
                let mut stmt = reads.own_tables_of(&org).prepare_cached(&sql)?;
                let rows = stmt.query_map(&params, row_to)?;
                rows.collect::<rusqlite::Result<_>>()?
            }
            None => {
                sql.push_str(order);
                let mut stmt = reads.own_tables().prepare_cached(&sql)?;
                let rows = stmt.query_map(params.as_slice(), row_to)?;
                rows.collect::<rusqlite::Result<_>>()?
            }
        })
    })
}

/// An exported file by id.
pub(crate) fn get(reads: &dyn engine::BoundedReads, id: &Id) -> engine::Result<Option<Submission>> {
    own(|| {
        Ok(reads
            .own_tables()
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM pri_regforms_tax_submissions WHERE id = ?1 AND origin = ?2"
            ))?
            .query_row(params![id, Origin::Export.sql()], row_to)
            .optional()?)
    })
}

/// Every file of a package with its bytes, in export order.
pub fn package_files(
    reads: &dyn engine::BoundedReads,
    package_id: &Id,
) -> engine::Result<Vec<(Submission, Vec<u8>)>> {
    own(|| {
        let mut stmt = reads.own_tables().prepare_cached(&format!(
            "SELECT {COLUMNS}, xml FROM pri_regforms_tax_submissions
              WHERE package_id = ?1 AND origin = ?2 ORDER BY seq"
        ))?;
        let rows = stmt.query_map(params![package_id, Origin::Export.sql()], |r| {
            Ok((row_to(r)?, r.get::<_, Vec<u8>>(21)?))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

/// A package receipt: «прийнято» on the business date `filed_on` with the registration number
/// `receipt`, or «не прийнято» (`filed_on` is `None`).
pub(crate) struct Receipt<'a> {
    pub status: Status,
    pub filed_on: Option<chrono::NaiveDate>,
    pub receipt: Option<&'a str>,
    pub note: Option<&'a str>,
}

/// Sets the receipt of every file of a package.
pub(crate) fn set_status(
    ctx: &mut WriteCtx<'_>,
    package: &Submission,
    r: &Receipt<'_>,
    at: &str,
) -> engine::Result<usize> {
    let package_id = &package.package_id;
    own(|| {
        ctx.write_own(
            TAX_SUBMISSIONS,
            Some(&package.org),
            period_from(&package.period),
            |conn| {
                conn.execute(
            "UPDATE pri_regforms_tax_submissions SET status = ?2, status_note = ?3, status_at = ?4,
                filed_on = ?5, receipt = ?6
             WHERE package_id = ?1 AND origin = ?7",
            params![
                package_id,
                r.status.code(),
                r.note,
                at,
                r.filed_on.map(|d| d.format("%Y-%m-%d").to_string()),
                r.receipt,
                Origin::Export.sql()
            ],
        )
            },
        )
    })
}

/// Sets the filling date (`D_FILL`) of every file of package `package_id` of `org`: the print
/// sample of a clarifying calculation (`mod-vat`) files the return it clarifies on that return's
/// deadline. The journal belongs to this crate, so another crate writes it only through this
/// function, within its write context.
pub fn set_filled_on(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    package_id: &Id,
    d_fill: chrono::NaiveDate,
) -> engine::Result<usize> {
    let Some(package) = get(ctx, package_id)? else {
        return Ok(0);
    };
    own(|| {
        ctx.write_own(TAX_SUBMISSIONS, Some(org), period_from(&package.period), |own| {
            own.execute(
                "UPDATE pri_regforms_tax_submissions SET d_fill = ?1 WHERE org = ?2 AND package_id = ?3",
                params![d_fill.format("%Y-%m-%d").to_string(), org, package_id],
            )
        })
    })
}

/// What the journal knows about earlier documents with the same key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prior {
    /// Highest `C_DOC_TYPE` among filed (not rejected) documents: the exported files, the marks
    /// «подано» and the reports filed before the start of accounting.
    pub max_doc_type: Option<u32>,
    /// The latest exported (not rejected) file of the key.
    pub last: Option<Submission>,
    /// The key's latest «подано» fact without a file (a mark or a report filed before the start),
    /// if it is newer than [`Prior::last`]; the numbering of a new document names it.
    pub last_fact: Option<Fact>,
}

/// Earlier filed documents of `form` for `period` with `C_DOC_CNT` = `cnt`.
pub fn prior(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    cnt: u32,
) -> engine::Result<Prior> {
    own(|| {
        let tables = reads.own_tables();
        let key = params![
            org,
            form,
            period.kind().code(),
            period.end().month(),
            period.year_of().get(),
            cnt,
            Status::Rejected.sql()
        ];
        let max: Option<u32> = tables
            .prepare_cached(
                "SELECT MAX(c_doc_type) FROM pri_regforms_tax_submissions
             WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
               AND period_year = ?5 AND c_doc_cnt = ?6 AND status <> ?7",
            )?
            .query_row(key, |r| r.get(0))?;
        let last = tables
            .prepare_cached(&format!(
                "SELECT {COLUMNS} FROM pri_regforms_tax_submissions
                     WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
                       AND period_year = ?5 AND c_doc_cnt = ?6 AND status <> ?7
                       AND origin = ?8
                     ORDER BY seq DESC LIMIT 1"
            ))?
            .query_row(
                params![
                    org,
                    form,
                    period.kind().code(),
                    period.end().month(),
                    period.year_of().get(),
                    cnt,
                    Status::Rejected.sql(),
                    Origin::Export.sql()
                ],
                row_to,
            )
            .optional()?;
        let fact = tables
            .prepare_cached(&format!(
                "SELECT {FACT_COLUMNS} FROM pri_regforms_tax_submissions
                     WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
                       AND period_year = ?5 AND c_doc_cnt = ?6 AND status <> ?7
                       AND id = package_id
                     ORDER BY seq DESC LIMIT 1"
            ))?
            .query_row(key, fact_of)
            .optional()?;
        Ok(Prior {
            max_doc_type: max,
            last,
            last_fact: fact.filter(|f| f.origin != Origin::Export),
        })
    })
}

/// Number of filed (not rejected) packages of `form` for `period` (any `C_DOC_CNT`).
pub(crate) fn filed_count(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
) -> engine::Result<u32> {
    own(|| {
        Ok(reads
            .own_tables()
            .prepare_cached(
                "SELECT COUNT(*) FROM pri_regforms_tax_submissions
             WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
               AND period_year = ?5 AND status <> ?6 AND id = package_id",
            )?
            .query_row(
                params![
                    org,
                    form,
                    period.kind().code(),
                    period.end().month(),
                    period.year_of().get(),
                    Status::Rejected.sql()
                ],
                |r| r.get(0),
            )?)
    })
}

/// `C_DOC_CNT` of the documents filed for `period` under `key` (that of the first one not
/// rejected); `None` if nothing was filed under the key.
pub(crate) fn key_doc_count(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    key: &str,
) -> engine::Result<Option<u32>> {
    own(|| {
        Ok(reads
            .own_tables()
            .prepare_cached(
                "SELECT c_doc_cnt FROM pri_regforms_tax_submissions
             WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
               AND period_year = ?5 AND submission_key = ?6 AND status <> ?7
               AND id = package_id
             ORDER BY seq LIMIT 1",
            )?
            .query_row(
                params![
                    org,
                    form,
                    period.kind().code(),
                    period.end().month(),
                    period.year_of().get(),
                    key,
                    Status::Rejected.sql()
                ],
                |r| r.get(0),
            )
            .optional()?)
    })
}

/// The highest `C_DOC_CNT` among filed (not rejected) documents of `form` for `period`
/// (0 when none).
pub(crate) fn max_doc_count(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
) -> engine::Result<u32> {
    own(|| {
        Ok(reads
            .own_tables()
            .prepare_cached(
                "SELECT COALESCE(MAX(c_doc_cnt), 0) FROM pri_regforms_tax_submissions
             WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
               AND period_year = ?5 AND status <> ?6 AND id = package_id",
            )?
            .query_row(
                params![
                    org,
                    form,
                    period.kind().code(),
                    period.end().month(),
                    period.year_of().get(),
                    Status::Rejected.sql()
                ],
                |r| r.get(0),
            )?)
    })
}

/// Number of filed (not rejected) packages of `form` for `period` with the key `key`.
pub(crate) fn filed_count_of_key(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    key: &str,
) -> engine::Result<u32> {
    own(|| {
        Ok(reads
            .own_tables()
            .prepare_cached(
                "SELECT COUNT(*) FROM pri_regforms_tax_submissions
             WHERE org = ?1 AND form = ?2 AND period_type = ?3 AND period_month = ?4
               AND period_year = ?5 AND status <> ?7 AND id = package_id
               AND submission_key = ?6",
            )?
            .query_row(
                params![
                    org,
                    form,
                    period.kind().code(),
                    period.end().month(),
                    period.year_of().get(),
                    key,
                    Status::Rejected.sql()
                ],
                |r| r.get(0),
            )?)
    })
}

/// The files of one package with their bytes, in export order.
pub type PackageFiles = Vec<(Submission, Vec<u8>)>;

/// Filed (not rejected) packages of an organization whose main form is one of `forms`, in
/// export order (oldest first): every file of a package with its bytes. Modules read back what
/// was filed (the «подана редакція» of a VAT return, the previous data of a clarifying
/// return) with [`crate::filed::read_form`].
pub fn filed_packages(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    forms: &[&str],
) -> engine::Result<Vec<PackageFiles>> {
    own(|| {
        let mut out = Vec::new();
        if forms.is_empty() {
            return Ok(out);
        }
        let marks: Vec<String> = (0..forms.len())
            .map(|i| sql::ph(i + 4).to_string())
            .collect();
        let sql = format!(
            "SELECT package_id FROM pri_regforms_tax_submissions
              WHERE org = ?1 AND id = package_id AND status <> ?2 AND origin = ?3
                AND form IN ({})
              ORDER BY seq",
            marks.join(", ")
        );
        let mut stmt = reads.own_tables().prepare_cached(&sql)?;
        let (rejected, export) = (Status::Rejected.sql(), Origin::Export.sql());
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![org, &rejected, &export];
        for f in forms {
            args.push(f);
        }
        let ids: Vec<Id> = stmt
            .query_map(args.as_slice(), |r| r.get::<_, Id>(0))?
            .collect::<rusqlite::Result<_>>()?;
        for id in ids {
            out.push(package_files(reads, &id)?);
        }
        Ok(out)
    })
}

/// The module's tables: every table that its migrations create.
pub const TABLES: &[engine::storage::Table] = &[NOT_FILED_FORMS, TAX_SUBMISSIONS];
/// A table of the module `regforms`.
pub const NOT_FILED_FORMS: engine::storage::Table = engine::table! {
    tier: Primary, owner: regforms, entity: not_filed_forms,
    columns: {
        org: Text [references(pri_core_catalog_items(id))],
        form: Text,
        created_at: Text,
    },
    primary_key: [org, form],
};
/// A table of the module `regforms`.
pub const TAX_SUBMISSIONS: engine::storage::Table = engine::table! {
    tier: Primary, owner: regforms, entity: tax_submissions,
    columns: {
        id: Text [pk],
        origin: Text [open_codes(Origin)],
        package_id: Text,
        org: Text [references(pri_core_catalog_items(id))],
        form: Text,
        package_form: Text,
        title: Text,
        role: Text [open_codes(Role)],
        period: Text,
        period_type: Integer,
        period_month: Integer,
        period_year: Integer,
        c_doc_stan: Integer,
        c_doc_type: Integer,
        c_doc_cnt: Integer,
        doc_id: Text [null],
        file_name: Text [null],
        xml: Blob [null],
        size: Integer [null],
        sha256: Text [null],
        d_fill: Text,
        status: Text [open_codes(Status)],
        status_note: Text [null],
        status_at: Text [null],
        filed_on: Text [null],
        receipt: Text [null],
        created_at: Text,
        seq: Integer,
        submission_key: Text [null],
    },
    constraints: [
        check("origin <> 'EXPORT' OR (xml IS NOT NULL AND file_name IS NOT NULL AND size IS NOT NULL AND sha256 IS NOT NULL)"),
        check("(origin <> 'MARK' AND origin <> 'OPENING') OR (xml IS NULL AND file_name IS NULL AND size IS NULL AND sha256 IS NULL)"),
        check("(origin <> 'MARK' AND origin <> 'OPENING') OR (status = 'ACCEPTED' AND role = 'MAIN' AND id = package_id)"),
        check("status <> 'ACCEPTED' OR filed_on IS NOT NULL"),
        check("(status <> 'EXPORTED' AND status <> 'REJECTED') OR filed_on IS NULL"),
    ],
    indexes: [
        ix("key", &["org", "form", "period_type", "period_month", "period_year", "c_doc_cnt"]),
        ix("package", &["package_id"]),
        ix("doc", &["doc_id"]),
    ],
};

#[cfg(test)]
mod tests {
    use rusqlite::Connection;

    impl Statements for Connection {
        fn execute<P: rusqlite::Params>(&self, sql: &str, params: P) -> rusqlite::Result<usize> {
            Connection::execute(self, sql, params)
        }
        fn query_row<T, P: rusqlite::Params>(
            &self,
            sql: &str,
            params: P,
            f: impl FnOnce(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
        ) -> rusqlite::Result<T> {
            Connection::query_row(self, sql, params, f)
        }
    }

    /// [`get`] over a bare connection: the same statement and mapping.
    fn get_in(conn: &Connection, id: &Id) -> rusqlite::Result<Option<Submission>> {
        conn.query_row(
            &format!(
                "SELECT {COLUMNS} FROM pri_regforms_tax_submissions WHERE id = ?1 AND origin = 'EXPORT'"
            ),
            params![id],
            row_to,
        )
        .optional()
    }

    use super::*;

    fn journal() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        // The table refers to the catalog of the platform.
        conn.execute_batch("CREATE TABLE pri_core_catalog_items (id TEXT PRIMARY KEY);")
            .unwrap();
        for m in MIGRATIONS {
            conn.execute_batch(&m.sql_text()).unwrap();
        }
        conn
    }

    fn row(conn: &Connection, id: &Id, period: &ReportPeriod) {
        let org = Id::new();
        conn.execute(
            "INSERT INTO pri_core_catalog_items (id) VALUES (?1)",
            params![org],
        )
        .unwrap();
        insert_row(
            conn,
            &NewSubmission {
                id: *id,
                package_id: *id,
                org,
                form: "J0200126",
                package_form: "J0200126",
                title: "Декларація з ПДВ",
                role: Role::Main,
                period: *period,
                state: DocState::Original,
                c_doc_type: 0,
                c_doc_cnt: 1,
                doc_id: None,
                file_name: "f.xml",
                bytes: b"<x/>",
                d_fill: kernel::date!(2026, 11, 3),
                created_at: "2026-11-03T10:00:00Z",
                submission_key: None,
            },
        )
        .unwrap();
    }

    #[test]
    fn a_row_reads_back_with_its_period_and_codes() {
        let conn = journal();
        let id = Id::new();
        let q = ReportPeriod::parse("2026-Q3").unwrap();
        row(&conn, &id, &q);
        let codes: (String, u8, u32, i32) = conn
            .query_row(
                "SELECT period, period_type, period_month, period_year
                   FROM pri_regforms_tax_submissions WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(codes, ("2026-Q3".to_string(), 2, 9, 2026));
        let s = get_in(&conn, &id).unwrap().unwrap();
        assert_eq!((s.period, s.period_label.as_str()), (q, "III квартал 2026"));
        assert_eq!(
            (s.status, s.role, s.state),
            (Status::Exported, Role::Main, DocState::Original)
        );
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(json["period"], "2026-Q3");
    }

    /// A value the program cannot read is an error that names it, never a substitute (the year
    /// 2000, «вивантажено», «звітний», 1970-01-01).
    #[test]
    fn an_unknown_value_of_a_row_is_an_error() {
        for (column, value, message) in [
            ("period", "'2026-Q5'", "некоректний період «2026-Q5»"),
            ("c_doc_stan", "7", "невідомий стан документа C_DOC_STAN «7»"),
            (
                "d_fill",
                "'03.11.2026'",
                "некоректна дата заповнення «03.11.2026»",
            ),
        ] {
            let conn = journal();
            let id = Id::new();
            row(&conn, &id, &ReportPeriod::parse("2026-10").unwrap());
            conn.execute(
                &format!("UPDATE pri_regforms_tax_submissions SET {column} = {value}"),
                [],
            )
            .unwrap();
            let err = get_in(&conn, &id).unwrap_err().to_string();
            assert!(
                err.contains(&format!("журнал поданих звітів: {message}")),
                "{column}: {err}"
            );
            let app = engine::AppBuilder::new().build().unwrap();
            let reads = engine::ReadCtx::new(&app, &conn);
            assert!(list(&reads, &Filter::default()).is_err(), "{column}");
        }
        // The status and the role are guarded by CHECK as well; their readers refuse too.
        assert_eq!(Status::parse("SENT"), None);
        assert_eq!(Role::parse("OTHER"), None);
        assert_eq!(Role::parse("MAIN"), Some(Role::Main));
    }
}

/// Where a row of the journal comes from ([`MIGRATIONS`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema, engine::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformFilingOrigin")]
pub enum Origin {
    // A file exported by the program; filed by its receipt «прийнято».
    #[value(code = "EXPORT")]
    Export,
    // The accountant marked the report filed.
    #[value(code = "MARK")]
    Mark,
    // Filed before the start of accounting (the opening data of the module).
    #[value(code = "OPENING")]
    Opening,
}

/// A fact of the journal as [`crate::filing`] reads it: the main row of a package (an exported
/// file) or a row without a file (a mark, a report filed before the start).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fact {
    pub id: Id,
    pub origin: Origin,
    pub form: String,
    pub period: ReportPeriod,
    pub key: Option<String>,
    pub state: DocState,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub doc_id: Option<Id>,
    pub status: Status,
    pub d_fill: chrono::NaiveDate,
    pub filed_on: Option<chrono::NaiveDate>,
    pub receipt: Option<String>,
    pub file_name: Option<String>,
    pub seq: i64,
}

const FACT_COLUMNS: &str = "id, origin, package_form, period, submission_key, c_doc_stan, \
    c_doc_type, c_doc_cnt, doc_id, status, d_fill, filed_on, receipt, file_name, seq";

fn date_of(column: usize, s: &str, what: &str) -> rusqlite::Result<chrono::NaiveDate> {
    chrono::NaiveDate::parse_from_str(s, "%Y-%m-%d").map_err(|_| {
        unreadable(
            column,
            rusqlite::types::Type::Text,
            format!("некоректна {what} «{s}»"),
        )
    })
}

fn fact_of(r: &rusqlite::Row<'_>) -> rusqlite::Result<Fact> {
    use rusqlite::types::Type;
    let origin: String = r.get(1)?;
    let origin = Origin::parse(&origin)
        .ok_or_else(|| unreadable(1, Type::Text, format!("невідоме походження «{origin}»")))?;
    let period: String = r.get(3)?;
    let period =
        ReportPeriod::parse(&period).map_err(|e| unreadable(3, Type::Text, e.to_string()))?;
    let stan: u32 = r.get(5)?;
    let state = DocState::from_code(stan).ok_or_else(|| {
        unreadable(
            5,
            Type::Integer,
            format!("невідомий стан документа C_DOC_STAN «{stan}»"),
        )
    })?;
    let status: String = r.get(9)?;
    let status = Status::parse(&status).ok_or_else(|| {
        unreadable(
            9,
            Type::Text,
            format!("невідомий статус подання «{status}»"),
        )
    })?;
    let d_fill: String = r.get(10)?;
    let filed_on: Option<String> = r.get(11)?;
    Ok(Fact {
        id: r.get(0)?,
        origin,
        form: r.get(2)?,
        period,
        key: r.get(4)?,
        state,
        c_doc_type: r.get(6)?,
        c_doc_cnt: r.get(7)?,
        doc_id: r.get(8)?,
        status,
        d_fill: date_of(10, &d_fill, "дата заповнення")?,
        filed_on: filed_on
            .map(|d| date_of(11, &d, "дата подання"))
            .transpose()?,
        receipt: r.get(12)?,
        file_name: r.get(13)?,
        seq: r.get(14)?,
    })
}

/// Every fact of `org` (the main rows of the packages and the rows without a file), oldest first.
pub(crate) fn facts(reads: &dyn engine::BoundedReads, org: &Id) -> engine::Result<Vec<Fact>> {
    own(|| {
        // The rows of the organization (`:org`): the verdict of a filed declaration reads them.
        let mut stmt = reads.own_tables_of(org).prepare_cached(&format!(
            "SELECT {FACT_COLUMNS} FROM pri_regforms_tax_submissions
              WHERE org = :org AND id = package_id AND role <> :annex ORDER BY seq"
        ))?;
        let rows = stmt.query_map(&[(":annex", &Role::Annex.sql())], fact_of)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

/// A fact «подано» without a file ([`Origin::Mark`] or [`Origin::Opening`]).
pub(crate) struct NewFact<'a> {
    pub origin: Origin,
    pub org: Id,
    pub form: &'a str,
    pub title: &'a str,
    pub period: ReportPeriod,
    pub key: Option<&'a str>,
    pub state: DocState,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub doc_id: Option<Id>,
    pub filed_on: chrono::NaiveDate,
    pub receipt: Option<&'a str>,
    pub at: &'a str,
}

/// Writes a fact without a file within the write context of the caller.
pub(crate) fn insert_fact(ctx: &mut WriteCtx<'_>, f: &NewFact<'_>) -> engine::Result<Id> {
    let id = Id::new();
    own(|| {
        ctx.write_own(
            TAX_SUBMISSIONS,
            Some(&f.org),
            period_from(&f.period),
            |conn| {
                let seq: i64 = conn.query_row(
                    "SELECT COALESCE(MAX(seq), 0) + 1 FROM pri_regforms_tax_submissions",
                    [],
                    |r| r.get(0),
                )?;
                let day = f.filed_on.format("%Y-%m-%d").to_string();
                conn.prepare(
                    "INSERT INTO pri_regforms_tax_submissions (id, origin, package_id, org, form,
                package_form, title, role, period, period_type, period_month, period_year,
                c_doc_stan, c_doc_type, c_doc_cnt, doc_id, d_fill, status, status_at, filed_on,
                receipt, created_at, seq, submission_key)
             VALUES (?1, ?2, ?1, ?3, ?4, ?4, ?5, ?19, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14,
                ?20, ?15, ?14, ?16, ?15, ?17, ?18)",
                )?
                .execute(params![
                    id,
                    f.origin.code(),
                    f.org,
                    f.form,
                    f.title,
                    f.period.to_string(),
                    f.period.kind().code(),
                    f.period.end().month(),
                    f.period.year_of().get(),
                    f.state.code(),
                    f.c_doc_type,
                    f.c_doc_cnt,
                    f.doc_id,
                    day,
                    f.at,
                    f.receipt,
                    seq,
                    f.key,
                    Role::Main.sql(),
                    Status::Accepted.sql(),
                ])?;
                Ok(())
            },
        )
    })?;
    Ok(id)
}

/// Removes facts without a file that [`insert_fact`] wrote: the `origin` facts written by `doc`
/// ([`Origin::Opening`]) or the marks of `form` for `period` (and `key`, and the document `doc`).
/// Exported files are never removed.
pub(crate) fn delete_facts(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    origin: Origin,
    scope: FactScope<'_>,
) -> engine::Result<usize> {
    debug_assert!(origin != Origin::Export);
    // A document may have written facts of any period, so the change counts from the start.
    let from = match &scope {
        FactScope::Document(_) => ChangeFrom::Start,
        FactScope::Report { period, .. } => period_from(period),
    };
    own(|| {
        ctx.write_own(TAX_SUBMISSIONS, Some(org), from, |conn| {
            Ok(match scope {
                FactScope::Document(doc) => conn
                    .prepare(
                        "DELETE FROM pri_regforms_tax_submissions
                      WHERE org = ?1 AND origin = ?2 AND doc_id = ?3",
                    )?
                    .execute(params![org, origin.code(), doc])?,
                FactScope::Report {
                    form,
                    period,
                    key,
                    doc,
                } => conn
                    .prepare(
                        "DELETE FROM pri_regforms_tax_submissions
                      WHERE org = ?1 AND origin = ?2 AND package_form = ?3 AND period = ?4
                        AND submission_key IS ?5 AND doc_id IS ?6",
                    )?
                    .execute(params![
                        org,
                        origin.code(),
                        form,
                        period.to_string(),
                        key,
                        doc
                    ])?,
            })
        })
    })
}

/// What [`delete_facts`] removes.
pub(crate) enum FactScope<'a> {
    /// Every fact the document wrote.
    Document(&'a Id),
    /// The facts of a report, narrowed to the document if one is given.
    Report {
        form: &'a str,
        period: &'a ReportPeriod,
        key: Option<&'a str>,
        doc: Option<&'a Id>,
    },
}

/// The Держстат forms `org` does not file ([`MIGRATIONS`], `regforms_e9_001`). Only a respondent of
/// a form's survey files it (1-ПВ and 3-борг: by the sample or the continuous survey; 9-ЗЕЗ: with
/// operations with non-residents), so the accountant of a non-respondent switches the form off for
/// the organization.
pub fn forms_not_filed(reads: &dyn engine::BoundedReads, org: &Id) -> engine::Result<Vec<String>> {
    own(|| {
        // The rows of the organization (`own_tables_of`): a remembered read is of its organization.
        let mut stmt = reads.own_tables_of(org).prepare_cached(
            "SELECT form FROM pri_regforms_not_filed_forms WHERE org = :org ORDER BY form",
        )?;
        let rows = stmt.query_map(&[], |r| r.get(0))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    })
}

/// Switches the form `form` of Держстат off for `org` (`files == false`) or back on.
pub fn set_form_filed(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    form: &str,
    files: bool,
    at: &str,
) -> engine::Result<()> {
    // The choice of forms an organization files applies to all its periods, so the change counts
    // from the start.
    own(|| {
        ctx.write_own(NOT_FILED_FORMS, Some(org), ChangeFrom::Start, |own| {
            if files {
                own.execute(
                    "DELETE FROM pri_regforms_not_filed_forms WHERE org = ?1 AND form = ?2",
                    params![org, form],
                )?;
            } else {
                own.execute(
                    "INSERT INTO pri_regforms_not_filed_forms (org, form, created_at) VALUES (?1, ?2, ?3)
                     ON CONFLICT (org, form) DO NOTHING",
                    params![org, form, at],
                )?;
            }
            Ok(())
        })
    })
}
