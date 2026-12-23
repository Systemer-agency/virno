//! The columns of the books are one declaration with a class for each
//! (`engine::platform::ledger::columns`). The second line of defence: the database of a new
//! application has exactly the declared columns (`PRAGMA table_info`), and the writer of the books
//! marks the date it writes for the closing fingerprint, with no column missing and none written by
//! hand.

use chrono::NaiveDate;
use engine::platform::ledger::columns::{GlEntryRow, InfoRecordRow, RegMovementRow};
use engine::platform::storage::tables;
use engine::testing::TestApp;
use engine::typed::{BookColumns, DataClass};
use kernel::Id;
use pretty_assertions::assert_eq;

fn columns_of(t: &mut TestApp, table: &str) -> Vec<String> {
    t.read(|ctx| {
        let mut stmt = ctx.test_conn().prepare(&format!(
            "SELECT name FROM pragma_table_info('{table}') ORDER BY cid"
        ))?;
        let names = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(names)
    })
}

fn declared<C: BookColumns>() -> Vec<String> {
    let mut out: Vec<String> = C::COLUMNS.iter().map(|c| c.name.to_string()).collect();
    out.sort();
    out
}

fn check<C: BookColumns>(t: &mut TestApp) {
    let mut stored = columns_of(t, C::TABLE);
    stored.sort();
    assert_eq!(
        stored,
        declared::<C>(),
        "{}: the columns of the base and of the declaration",
        C::TABLE
    );
    // Every column has exactly one class (the derive rejects a field without one), so the classes
    // partition the columns.
    let n: usize = [
        DataClass::ClosingInput,
        DataClass::Analytic,
        DataClass::Protected,
        DataClass::Technical,
    ]
    .into_iter()
    .map(|c| C::of_class(c).count())
    .sum();
    assert_eq!(n, C::COLUMNS.len());
}

#[test]
fn the_tables_of_the_books_have_exactly_the_declared_columns() {
    let mut t = TestApp::new();
    check::<GlEntryRow<'static>>(&mut t);
    check::<RegMovementRow<'static>>(&mut t);
    check::<InfoRecordRow<'static>>(&mut t);
}

/// The writer of the books writes the change marks at the moment it writes, without mark triggers:
/// a posting marks the class `Entries` of its organization in its month, and a statement that
/// bypasses the writer (raw SQL in a test) marks nothing, because only their writer writes the
/// books (lints `ledger-writes`, `writer-sql`).
#[test]
fn the_writer_of_the_books_marks_the_date_it_writes() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ");
    let marks = |t: &mut TestApp| -> Vec<String> {
        t.read(|ctx| {
            let mut stmt = ctx.test_conn().prepare(
                "SELECT period FROM drv_core_change_marks WHERE class = 'Entries' ORDER BY period",
            )?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    };
    let raw = |t: &mut TestApp, sql: &str| {
        engine::testing::unguarded(|| t.conn.execute(sql, [])).unwrap();
    };
    raw(
        &mut t,
        "DELETE FROM drv_core_change_marks WHERE class = 'Entries'",
    );
    t.manual(org, "2026-01-15", &[("92", "685", "100")]);
    assert_eq!(marks(&mut t), vec!["2026-01".to_string()]);
    raw(
        &mut t,
        "DELETE FROM drv_core_change_marks WHERE class = 'Entries'",
    );
    raw(
        &mut t,
        "UPDATE led_core_gl_entries SET origin_account = '93'",
    );
    assert!(marks(&mut t).is_empty(), "no trigger of marks");
}

// ---- a column added later with NULL changes no line ------------------------------

/// [`GlEntryRow`] with two columns added after epoch 9: one that the closing reads and one that it
/// only carries.
#[derive(engine::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(table = tables::GL_ENTRIES, tag = "gl", rowid = "id")]
struct GlEntryRowProbe<'a> {
    #[col(closing_input, uuid)]
    recorder_id: Id,
    #[col(technical, int)]
    line_no: i64,
    #[col(closing_input, code)]
    source: &'a str,
    #[col(closing_input, uuid)]
    org_id: Id,
    #[col(closing_input, date)]
    date: NaiveDate,
    #[col(closing_input, int)]
    seq: i64,
    #[col(closing_input, code)]
    dr_account: Option<&'a str>,
    #[col(closing_input, code)]
    cr_account: Option<&'a str>,
    #[col(closing_input, money)]
    amount: i64,
    #[col(closing_input, code)]
    dr_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    dr_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    dr_sub3: Option<&'a str>,
    #[col(closing_input, code)]
    cr_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    cr_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    cr_sub3: Option<&'a str>,
    #[col(closing_input, quantity)]
    dr_qty: Option<i64>,
    #[col(closing_input, quantity)]
    cr_qty: Option<i64>,
    #[col(closing_input, code)]
    dr_currency: Option<kernel::Currency>,
    #[col(closing_input, money)]
    dr_cur_amount: Option<i64>,
    #[col(closing_input, code)]
    cr_currency: Option<kernel::Currency>,
    #[col(closing_input, money)]
    cr_cur_amount: Option<i64>,
    #[col(protected, text)]
    content: &'a str,
    #[col(closing_input, code)]
    origin_account: Option<&'a str>,
    #[col(closing_input, code)]
    origin_sub1: Option<&'a str>,
    #[col(closing_input, code)]
    origin_sub2: Option<&'a str>,
    #[col(closing_input, code)]
    origin_sub3: Option<&'a str>,
    #[col(technical, code)]
    explain_subject: Option<&'a str>,
    #[col(closing_input, uuid)]
    dr_carrier: Option<Id>,
    #[col(closing_input, uuid)]
    cr_carrier: Option<Id>,
    #[col(closing_input, uuid)]
    origin_carrier: Option<Id>,
    #[col(analytic, hash)]
    dr_dims: Option<engine::platform::analytics::DimSetKey>,
    #[col(analytic, hash)]
    cr_dims: Option<engine::platform::analytics::DimSetKey>,
    #[col(analytic, hash)]
    origin_dims: Option<engine::platform::analytics::DimSetKey>,
    #[col(closing_input, code)]
    entry_kind: Option<engine::gl::EntryKind>,
    #[col(closing_input, code)]
    probe_input: Option<&'a str>,
    #[col(analytic, code)]
    probe_analytic: Option<&'a str>,
}

/// [`RegMovementRow`] with the same two columns.
#[derive(engine::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(table = tables::REG_MOVEMENTS, tag = "reg", rowid = "id")]
struct RegMovementRowProbe<'a> {
    #[col(closing_input, code)]
    register: &'a str,
    #[col(closing_input, uuid)]
    recorder_id: Id,
    #[col(technical, int)]
    line_no: i64,
    #[col(closing_input, code)]
    source: &'a str,
    #[col(closing_input, uuid)]
    org_id: Id,
    #[col(closing_input, date)]
    date: NaiveDate,
    #[col(closing_input, int)]
    seq: i64,
    #[col(closing_input, int)]
    sign: i64,
    #[col(closing_input, code)]
    d1: Option<&'a str>,
    #[col(closing_input, code)]
    d2: Option<&'a str>,
    #[col(closing_input, code)]
    d3: Option<&'a str>,
    #[col(closing_input, code)]
    d4: Option<&'a str>,
    #[col(closing_input, code)]
    d5: Option<&'a str>,
    #[col(closing_input, code)]
    d6: Option<&'a str>,
    #[col(closing_input, resource)]
    r1: i64,
    #[col(closing_input, resource)]
    r2: i64,
    #[col(closing_input, resource)]
    r3: i64,
    #[col(closing_input, resource)]
    r4: i64,
    #[col(closing_input, json)]
    attrs: Option<&'a str>,
    #[col(closing_input, code)]
    probe_input: Option<&'a str>,
    #[col(analytic, code)]
    probe_analytic: Option<&'a str>,
}

/// [`InfoRecordRow`] with the same two columns.
#[derive(engine::typed::BookColumns, Debug, Clone, Copy, PartialEq)]
#[book(table = tables::INFO_RECORDS, tag = "info")]
struct InfoRecordRowProbe<'a> {
    #[col(closing_input, code)]
    register: &'a str,
    #[col(closing_input, uuid)]
    org_id: Option<&'a str>,
    #[col(closing_input, date)]
    period: NaiveDate,
    #[col(closing_input, code)]
    d1: Option<&'a str>,
    #[col(closing_input, code)]
    d2: Option<&'a str>,
    #[col(closing_input, code)]
    d3: Option<&'a str>,
    #[col(closing_input, json)]
    value: &'a str,
    #[col(closing_input, uuid)]
    recorder_id: Option<Id>,
    #[col(closing_input, code)]
    probe_input: Option<&'a str>,
    #[col(analytic, code)]
    probe_analytic: Option<&'a str>,
}

/// The canonical lines of the stored rows of a table by the declaration `C`, in the order of the
/// rowid (the journal and the digest of a document read them so).
fn lines<C: BookColumns>(t: &mut TestApp) -> Vec<Vec<u8>> {
    t.read(|ctx| {
        let mut stmt = ctx.test_conn().prepare(&format!(
            "SELECT {} FROM {} ORDER BY rowid",
            C::GUARDED_COLUMNS,
            C::TABLE
        ))?;
        let mut rows = stmt.query([])?;
        let mut out = Vec::new();
        while let Some(r) = rows.next()? {
            out.push(engine::platform::ledger::canonical::stored_line::<C>(r, 0)?);
        }
        Ok(out)
    })
}

/// The fingerprint projections of a table of the books, per the declaration `C` (both digests of
/// January–March).
fn ledger_projection<C: BookColumns>(
    t: &mut TestApp,
    org: Id,
) -> Vec<(Option<String>, Option<String>)> {
    let months: Vec<(NaiveDate, NaiveDate)> = (1..=3)
        .map(|m| {
            let p = kernel::Period::new(2026, m).unwrap();
            (p.first_day(), p.last_day())
        })
        .collect();
    t.read(|ctx| {
        Ok(ctx
            .project_table::<C>(&org, &months, engine::closing::MONTH_CLOSING, true)?
            .into_iter()
            .map(|p| (p.regulated, p.full))
            .collect())
    })
}

/// The projections of the records per the declaration `I` (January–March).
fn records_projection<I: BookColumns>(
    t: &mut TestApp,
    org: Id,
) -> Vec<std::collections::BTreeMap<String, engine::platform::ledger::projection::RecordLines>> {
    let months: Vec<(NaiveDate, NaiveDate)> = (1..=3)
        .map(|m| {
            let p = kernel::Period::new(2026, m).unwrap();
            (p.first_day(), p.last_day())
        })
        .collect();
    t.read(|ctx| ctx.project_records_of::<I>(&org, &months, engine::closing::MONTH_CLOSING))
}

/// The probe database: entries, movements and records of an organization, then the two columns
/// added to every table of the books with `ALTER TABLE ADD COLUMN`.
fn probed_base() -> (TestApp, Id) {
    let mut t = TestApp::builder()
        .today("2026-03-31".parse().unwrap())
        .build();
    let org = t.org("ТОВ «Зонд»");
    t.manual(
        org,
        "2026-01-15",
        &[("92", "631", "100"), ("23", "631", "250")],
    );
    t.manual(org, "2026-02-10", &[("361", "702", "1200")]);
    let set = engine::testing::store_dim_set(&t.conn, &[("direction", org)])
        .unwrap()
        .unwrap();
    engine::testing::unguarded(|| -> rusqlite::Result<()> {
        t.conn.execute(
            "UPDATE led_core_gl_entries SET dr_dims = ?1 WHERE dr_account = '92'",
            [&set],
        )?;
        t.conn.execute(
            "INSERT INTO led_core_reg_movements(register, recorder_id, line_no, source, org_id,
                 date, seq, sign, d1, r1, attrs, author)
             SELECT 'probe', recorder_id, 1, 'probe', org_id, date, seq, 1, 'x', 500,
                    '{\"b\":2,\"a\":\"1.50\"}', author
               FROM led_core_gl_entries LIMIT 1",
            [],
        )?;
        t.conn.execute(
            "INSERT INTO pri_core_info_records(register, org_id, period, d1, value, author)
             VALUES ('probe', ?1, '2026-01-01', 'k', '{\"rate\":\"41.25\"}',
                     (SELECT id FROM sys_core_module_versions WHERE code = 'engine'))",
            [org],
        )?;
        for table in [
            "led_core_gl_entries",
            "led_core_reg_movements",
            "pri_core_info_records",
        ] {
            t.conn.execute_batch(&format!(
                "ALTER TABLE {table} ADD COLUMN probe_input TEXT;
                 ALTER TABLE {table} ADD COLUMN probe_analytic TEXT;"
            ))?;
        }
        Ok(())
    })
    .unwrap();
    (t, org)
}

fn set(t: &TestApp, sql: &str) {
    engine::testing::unguarded(|| t.conn.execute_batch(sql)).unwrap();
}

/// A column of the books added after epoch 9 that is `NULL` in every row changes no canonical line
/// (the journal, a document's digest, the period lock) and neither projection of the closing
/// fingerprint. With a value, the line and the full projection change; the regulated one changes
/// only for a `closing_input` column.
#[test]
fn a_null_column_added_later_changes_no_line() {
    let (mut t, org) = probed_base();
    type G = GlEntryRow<'static>;
    type GP = GlEntryRowProbe<'static>;
    type R = RegMovementRow<'static>;
    type RP = RegMovementRowProbe<'static>;
    type I = InfoRecordRow<'static>;
    type IP = InfoRecordRowProbe<'static>;
    // NULL gives the same bytes everywhere.
    assert_eq!(lines::<GP>(&mut t), lines::<G>(&mut t));
    assert_eq!(lines::<RP>(&mut t), lines::<R>(&mut t));
    assert_eq!(lines::<IP>(&mut t), lines::<I>(&mut t));
    let gl = ledger_projection::<G>(&mut t, org);
    assert!(gl.iter().all(|(r, f)| r.is_some() && f.is_some()), "{gl:?}");
    assert_eq!(ledger_projection::<GP>(&mut t, org), gl);
    let reg = ledger_projection::<R>(&mut t, org);
    assert_eq!(ledger_projection::<RP>(&mut t, org), reg);
    let info = records_projection::<I>(&mut t, org);
    assert_eq!(records_projection::<IP>(&mut t, org), info);
    // A value of the column the closing reads: the line and both projections change.
    for table in [
        "led_core_gl_entries",
        "led_core_reg_movements",
        "pri_core_info_records",
    ] {
        set(&t, &format!("UPDATE {table} SET probe_input = 'x'"));
    }
    assert_ne!(lines::<GP>(&mut t), lines::<G>(&mut t));
    assert_ne!(lines::<RP>(&mut t), lines::<R>(&mut t));
    assert_ne!(lines::<IP>(&mut t), lines::<I>(&mut t));
    for (probe, plain) in ledger_projection::<GP>(&mut t, org).into_iter().zip(&gl) {
        assert_ne!(probe.0, plain.0, "regulated");
        assert_ne!(probe.1, plain.1, "full");
    }
    for (probe, plain) in ledger_projection::<RP>(&mut t, org).into_iter().zip(&reg) {
        assert_ne!(probe.0, plain.0, "regulated");
        assert_ne!(probe.1, plain.1, "full");
    }
    for (probe, plain) in records_projection::<IP>(&mut t, org).into_iter().zip(&info) {
        assert_ne!(probe["probe"].regulated, plain["probe"].regulated);
        assert_ne!(probe["probe"].full, plain["probe"].full);
    }
    // A value in the column it carries changes the line and the full projection, but not the
    // regulated one.
    for table in [
        "led_core_gl_entries",
        "led_core_reg_movements",
        "pri_core_info_records",
    ] {
        set(
            &t,
            &format!("UPDATE {table} SET probe_input = NULL, probe_analytic = 'y'"),
        );
    }
    assert_ne!(lines::<GP>(&mut t), lines::<G>(&mut t));
    for (probe, plain) in ledger_projection::<GP>(&mut t, org).into_iter().zip(&gl) {
        assert_eq!(probe.0, plain.0, "regulated");
        assert_ne!(probe.1, plain.1, "full");
    }
    for (probe, plain) in ledger_projection::<RP>(&mut t, org).into_iter().zip(&reg) {
        assert_eq!(probe.0, plain.0, "regulated");
        assert_ne!(probe.1, plain.1, "full");
    }
    for (probe, plain) in records_projection::<IP>(&mut t, org).into_iter().zip(&info) {
        assert_eq!(probe["probe"].regulated, plain["probe"].regulated);
        assert_ne!(probe["probe"].full, plain["probe"].full);
    }
}

// ---- the columns of epoch 9 -------------------------------------------------

/// The committed list of the columns of the books of epoch 9.
const EPOCH_9: &str = include_str!("book_columns_e9.txt");

/// A line of the list: table, column, class, logical type, nullable.
fn listed() -> Vec<(String, String, String, String, bool)> {
    EPOCH_9
        .lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (
                f[0].to_string(),
                f[1].to_string(),
                f[2].to_string(),
                f[3].to_string(),
                f[4] == "null",
            )
        })
        .collect()
}

/// The columns of a declaration as lines of the list.
fn declared_lines<C: BookColumns>() -> Vec<(String, String, String, String, bool)> {
    C::COLUMNS
        .iter()
        .map(|c| {
            (
                C::TABLE.to_string(),
                c.name.to_string(),
                c.class.code().to_string(),
                c.logical.code().to_string(),
                c.nullable,
            )
        })
        .collect()
}

/// A column of the books of epoch 9 keeps its name, class, logical type and nullability and is
/// never removed (the name is part of the canonical line); a column added after epoch 9 is an
/// `Option<_>` without `DEFAULT`, so it is `NULL` in every old row and no line or fingerprint
/// changes. The database agrees with the declarations (`PRAGMA table_info`).
/// `BOOK_COLUMNS_E9_PRINT=1` prints the current list of the declarations.
#[test]
fn the_columns_after_epoch_9_are_nullable() {
    let mut declared = declared_lines::<GlEntryRow<'static>>();
    declared.extend(declared_lines::<RegMovementRow<'static>>());
    declared.extend(declared_lines::<InfoRecordRow<'static>>());
    if std::env::var("BOOK_COLUMNS_E9_PRINT").is_ok_and(|v| v == "1") {
        for (t, c, class, l, n) in &declared {
            println!(
                "{t}\t{c}\t{class}\t{l}\t{}",
                if *n { "null" } else { "not_null" }
            );
        }
    }
    let list = listed();
    for row in &list {
        assert!(
            declared.contains(row),
            "a column of epoch 9 changed or went: {row:?}"
        );
    }
    let t = TestApp::new();
    for row in &declared {
        let (table, column, ..) = row;
        let (not_null, default): (bool, Option<String>) = t.read(|ctx| {
            Ok(ctx.test_conn().query_row(
                &format!("SELECT \"notnull\", dflt_value FROM pragma_table_info('{table}') WHERE name = ?1"),
                [column],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?)
        });
        let rowid = column == "id";
        if !rowid {
            assert_eq!(
                not_null, !row.4,
                "{table}.{column}: the declaration and the base"
            );
        }
        if !list.contains(row) {
            assert!(
                row.4 && default.is_none(),
                "{table}.{column}: a column of the books after epoch 9 is an Option without DEFAULT"
            );
        }
    }
}
