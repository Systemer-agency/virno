//! The write API's guarantees: the movement journal with its hash chain, the monthly totals, the
//! calculators' idempotence (`Calculator::verify`), posting purity (`integrity.repost.start`) and
//! the limits of the derived writers. A defect that the public API cannot produce is made here: a
//! change to rows behind the engine's back (`write_guard::unguarded`), or a test calculator or
//! document that breaks the rule on purpose. The legal operations are accounting scenarios.

use engine::testing::TestFields;
use std::sync::atomic::{AtomicI64, Ordering};

use chrono::NaiveDate;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use pretty_assertions::assert_eq;

/// How the calculator of the test misbehaves.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Writes Дт 949 Кт 719 for the cost of every stock receipt, as declared.
    Honest,
    /// Writes an entry on 702, which it does not declare.
    UndeclaredAccount,
    /// Writes a movement of `cash`, which it does not declare.
    UndeclaredRegister,
    /// Writes its entry with the source `primary`.
    ForeignSource,
    /// Each run gives a different amount (a counter), so the incremental rows drift from a full
    /// recalculation.
    Drifting,
    /// Reads the business date.
    ReadsToday,
    /// Writes its entry on 15.02.2026, before the moment of the recorder.
    BackInTime,
    /// Writes off 5 kg of the 2 kg received (a movement of `stock` and its entry Дт 949 Кт 281).
    Overdraws,
}

static RUNS: AtomicI64 = AtomicI64::new(0);

struct TestCalc(Mode);

impl Calculator for TestCalc {
    fn code(&self) -> &str {
        "test_calc"
    }

    fn label(&self) -> Option<&str> {
        Some("Перевірочний розрахунок")
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    /// The accounting policy the books it writes read (`Calculator::reads`).
    fn reads(&self) -> Reads {
        Reads {
            info: &["accounting_policy"],
            ..Reads::NOTHING
        }
    }

    fn writes(&self) -> Writes {
        match self.0 {
            Mode::Overdraws => Writes {
                registers: &["stock"],
                accounts: &["949", "281"],
                ..Writes::NOTHING
            },
            _ => Writes {
                accounts: &["949", "719"],
                ..Writes::NOTHING
            },
        }
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        _keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        let recorders: Vec<(Id, NaiveDate, i64)> = {
            let mut stmt = tx.test_conn().prepare(
                "SELECT DISTINCT d.id, d.date, d.seq FROM led_core_reg_movements m JOIN pri_core_documents d ON d.id = m.recorder_id
                  WHERE m.register = 'stock' AND m.org_id = ?1 AND m.source = 'primary' AND m.date >= ?2
                  ORDER BY d.date, d.seq",
            )?;
            let rows = stmt.query_map(rusqlite::params![org, from.date], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?;
            rows.collect::<rusqlite::Result<_>>()?
        };
        let chart = tx.chart()?;
        let last = recorders.last().map(|r| r.0);
        let several = recorders.len() > 1;
        for (id, date, seq) in recorders {
            // Once an earlier receipt is posted backdated, the overdraft lands on the latest
            // receipt.
            if self.0 == Mode::Overdraws && !(several && Some(id) == last) {
                continue;
            }
            tx.delete_gl_entries(&id, None)?;
            let rec = engine::testing::recorder(
                engine::typed::AnyDocRef(id),
                *org,
                Moment::new(date, seq),
            );
            let amount = match self.0 {
                Mode::Drifting => Amount::from_int(RUNS.fetch_add(1, Ordering::SeqCst) + 1),
                _ => Amount::from_int(10),
            };
            if self.0 == Mode::ReadsToday {
                let _ = tx.read().today();
            }
            let (dr, source) = match self.0 {
                Mode::UndeclaredAccount => ("702", "test_calc"),
                Mode::ForeignSource => ("949", "primary"),
                _ => ("949", "test_calc"),
            };
            let cr = if dr == "702" { "361" } else { "719" };
            let mut e = GlEntry::new(dr, cr, amount).content("Перевірка");
            if dr == "702" {
                e = GlEntry::new("361", "702", amount);
            }
            if self.0 == Mode::BackInTime {
                e = e.at(Moment::start_of(engine::testing::date("2026-02-15")));
            }
            if self.0 == Mode::Overdraws {
                let (wh, item): (String, String) = tx.test_conn().query_row(
                    "SELECT d1, d2 FROM led_core_reg_movements WHERE recorder_id = ?1 AND source = 'primary'",
                    [id],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )?;
                tx.delete_movements(&id, None)?;
                tx.insert_movement(
                    &rec,
                    &RegMovement::expense("stock")
                        .dim("warehouse", &wh)
                        .dim("item", &item)
                        .dim("batch", id)
                        .qty("qty", Qty::from_int(5))
                        .amount("amount", Amount::from_int(10)),
                )?;
                e = GlEntry::new("949", "281", Amount::from_int(10))
                    .cr_subs([item, wh])
                    .cr_qty(Qty::from_int(5));
            }
            if source == "test_calc" {
                tx.insert_gl_entry(&rec, &e, &chart)?;
            } else {
                // A calculator's context cannot write a row of another source (`engine-seal`,
                // `derived_foreign_source.rs`): the test goes under it to show that the derived
                // writer's scope still checks it at run time.
                engine::testing::raw(engine::testing::derived_raw(tx))
                    .insert_gl_entry(&rec, source, &e, &chart)?;
            }
            if self.0 == Mode::UndeclaredRegister {
                let bank = tx
                    .test_conn()
                    .query_row(
                        "SELECT id FROM pri_core_catalog_items WHERE type = 'bank_account' LIMIT 1",
                        [],
                        |r| r.get::<_, String>(0),
                    )
                    .unwrap_or_default();
                tx.insert_movement(
                    &rec,
                    &RegMovement::receipt("cash")
                        .dim("kind", "BANK")
                        .dim("account", bank)
                        .dim("currency", "UAH")
                        .amount("amount", Amount::from_int(1))
                        .amount("curAmount", Amount::from_int(1)),
                )?;
            }
        }
        Ok(())
    }
}

/// `test_receipt`'s posting counts its runs when its header says `impure`, so a repost gives a
/// different amount (a posting that depends on something other than its data).
static POSTS: AtomicI64 = AtomicI64::new(0);

fn app(mode: Option<Mode>) -> TestApp {
    builder(mode).build()
}

fn builder(mode: Option<Mode>) -> engine::testing::TestAppBuilder {
    TestApp::builder().configure(move |m| {
        m.document(
            FnDocument::new(
                DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
                    .moves(&["stock"])
                    .field(FieldMeta::reference("item", "Номенклатура", "item"))
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
                    .field(FieldMeta::boolean("impure", "Нечисте")),
                |_ctx, doc| {
                    let id = |f: &str| doc.header.get_id(f).ok().flatten();
                    let (wh, item) = (id("warehouse").unwrap(), id("item").unwrap());
                    let amount = if doc.header.get_bool("impure").unwrap() {
                        Amount::from_int(100 + POSTS.fetch_add(1, Ordering::SeqCst))
                    } else {
                        Amount::from_int(100)
                    };
                    let mut set = MovementSet::new();
                    set.movement(
                        RegMovement::receipt("stock")
                            .dim("warehouse", wh)
                            .dim("item", item)
                            .dim("batch", doc.id)
                            .qty("qty", Qty::from_int(2))
                            .amount("amount", amount),
                    );
                    set.entry(
                        GlEntry::new("281", "719", amount)
                            .dr_subs([item.to_string(), wh.to_string()])
                            .dr_qty(Qty::from_int(2)),
                    );
                    Ok(set)
                },
            )
            .checked(),
        );
        if let Some(mode) = mode {
            m.calculator(TestCalc(mode));
        }
    })
}

struct Fx {
    t: TestApp,
    org: Id,
    wh: Id,
    item: Id,
}

fn fx(mode: Option<Mode>) -> Fx {
    let mut t = app(mode);
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let item = t.goods("Цукор");
    Fx { t, org, wh, item }
}

impl Fx {
    fn receive(&mut self, date: &str, impure: bool) -> Result<Value, engine::testing::RpcError> {
        let doc = self.t.doc_json(
            "test_receipt",
            self.org,
            date,
            json!({"warehouse": self.wh, "item": self.item, "impure": impure}),
            json!({}),
        );
        self.t.call("doc.save", json!({"doc": doc, "post": true}))
    }

    fn received(&mut self, date: &str) -> Id {
        let doc = self.receive(date, false).expect("posted");
        Id::parse(doc["id"].as_str().unwrap()).unwrap()
    }

    /// The codes of the rules `integrity.start` reports (violations and findings).
    fn reported(&mut self) -> Vec<String> {
        let r = self.t.ok("integrity.start", json!({}));
        let mut out: Vec<String> = Vec::new();
        for list in ["violations", "findings"] {
            for v in r[list].as_array().cloned().unwrap_or_default() {
                let code = v["code"]
                    .as_str()
                    .or_else(|| v["rule"].as_str())
                    .unwrap_or_default()
                    .to_string();
                if !out.contains(&code) {
                    out.push(code);
                }
            }
        }
        out
    }

    fn sql(&mut self, sql: &str) {
        self.t.write(|ctx| {
            engine::testing::unguarded(|| ctx.test_conn().execute_batch(sql))?;
            Ok(())
        });
    }

    fn count(&mut self, sql: &str) -> i64 {
        self.t
            .read(|ctx| Ok(ctx.test_conn().query_row(sql, [], |r| r.get::<_, i64>(0))?))
    }
}

fn violation_codes(err: &engine::testing::RpcError) -> Vec<String> {
    err.data["violations"]
        .as_array()
        .map(|vs| {
            vs.iter()
                .map(|v| v["code"].as_str().unwrap().to_string())
                .collect()
        })
        .unwrap_or_default()
}

// --- the journal of the movements ---------------------------------------------------------

#[test]
fn every_replacement_of_the_rows_appends_a_record_to_the_journal() {
    let mut f = fx(None);
    let doc = f.received("2026-03-10");
    // One record of the source `primary` of the document.
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_journal WHERE source = 'primary'"),
        1
    );
    // A repost with the same rows changes nothing in the books, so no record appears.
    f.t.ok("doc.post", json!({"id": doc}));
    assert_eq!(f.count("SELECT COUNT(*) FROM led_core_journal"), 1);
    // Unposting removes the rows: a record with the digest of no rows.
    f.t.ok("doc.unpost", json!({"id": doc}));
    assert_eq!(f.count("SELECT COUNT(*) FROM led_core_journal"), 2);
    assert_eq!(
        f.t.read(|ctx| Ok(ctx.test_conn().query_row(
            "SELECT rows_digest FROM led_core_journal ORDER BY id DESC LIMIT 1",
            [],
            |r| r.get::<_, String>(0)
        )?)),
        engine::platform::ledger::digest::EMPTY_DIGEST
    );
    // The chain links every record to the one before it.
    assert_eq!(
        f.count(
            "SELECT COUNT(*) FROM led_core_journal j JOIN led_core_journal p ON p.id = j.id - 1
              WHERE j.prev_hash = p.hash"
        ),
        1
    );
    assert!(
        !f.reported()
            .contains(&"engine.ledger_journal_intact".to_string())
    );
}

#[test]
fn the_journal_cannot_be_changed_or_deleted() {
    let mut f = fx(None);
    f.received("2026-03-10");
    for sql in [
        "UPDATE led_core_journal SET rows_digest = 'x'",
        "DELETE FROM led_core_journal",
    ] {
        let err =
            f.t.try_write(|ctx| {
                engine::testing::unguarded(|| ctx.test_conn().execute_batch(sql))?;
                Ok(())
            })
            .unwrap_err();
        assert!(
            err.to_string()
                .contains("Журнал рухів не можна змінювати або видаляти"),
            "{sql}: {err}"
        );
    }
    // A module (any code outside the write API) cannot write it either.
    let err = f
        .t
        .try_write(|ctx| {
            ctx.test_conn().execute_batch(
                "INSERT INTO led_core_journal(tx, recorder_id, source, doc_version, rows_digest, prev_hash, hash, actor, at)
                 VALUES (1, 'x', 'primary', 1, 'd', 'p', 'h', 'a', 't')",
            )?;
            Ok(())
        })
        .unwrap_err();
    assert!(err.to_string().contains("led_core_journal"), "{err}");
}

#[test]
fn an_entry_changed_past_the_write_api_breaks_the_journal() {
    let mut f = fx(None);
    f.received("2026-03-10");
    assert!(
        !f.reported()
            .contains(&"engine.ledger_journal_intact".to_string())
    );
    // Another program edits the amount of the entry (and of the movement: the mirror agrees).
    f.sql("UPDATE led_core_gl_entries SET amount = amount + 100; UPDATE led_core_reg_movements SET r2 = r2 + 100;");
    let r = f.t.ok("integrity.start", json!({}));
    let all: Vec<Value> = ["violations", "findings"]
        .iter()
        .flat_map(|l| r[*l].as_array().cloned().unwrap_or_default())
        .filter(|v| {
            v["code"] == "engine.ledger_journal_intact"
                || v["rule"] == "engine.ledger_journal_intact"
        })
        .collect();
    assert_eq!(all.len(), 1, "{r:#}");
    assert!(
        all[0]["message"]
            .as_str()
            .unwrap()
            .contains("відрізняються від записаних у журналі рухів"),
        "{:#}",
        all[0]
    );
}

#[test]
fn rows_of_a_document_removed_past_the_program_are_still_checked() {
    let mut f = fx(None);
    f.received("2026-03-10");
    // Another program switches off the foreign keys, drops the trigger that keeps posted documents
    // (`engine.no_physical_delete`), removes the document and changes its rows: the journal still
    // knows the rows, and the organization on the rows says whose books they are (run outside a
    // transaction: SQLite ignores `PRAGMA foreign_keys` inside one).
    engine::testing::unguarded(|| {
        f.t.conn.execute_batch(
            "PRAGMA foreign_keys = OFF; DROP TRIGGER pri_core_documents__trg_no_delete_when; \
             DELETE FROM pri_core_documents; \
             UPDATE led_core_gl_entries SET amount = amount + 100; PRAGMA foreign_keys = ON;",
        )
    })
    .unwrap();
    let r = f.t.ok("integrity.start", json!({}));
    let all: Vec<Value> = ["violations", "findings"]
        .iter()
        .flat_map(|l| r[*l].as_array().cloned().unwrap_or_default())
        .filter(|v| {
            v["code"] == "engine.ledger_journal_intact"
                || v["rule"] == "engine.ledger_journal_intact"
        })
        .collect();
    assert!(!all.is_empty(), "{r:#}");
}

#[test]
fn an_edited_record_breaks_the_chain_of_the_journal() {
    let mut f = fx(None);
    f.received("2026-03-10");
    f.received("2026-03-11");
    // Another program that drops the trigger, edits a record and puts the trigger back.
    f.sql(
        "DROP TRIGGER led_core_journal__trg_no_update;
         UPDATE led_core_journal SET doc_version = doc_version + 1 WHERE id = 1;
         CREATE TRIGGER led_core_journal__trg_no_update BEFORE UPDATE ON led_core_journal
         BEGIN SELECT RAISE(ABORT, 'Журнал рухів не можна змінювати або видаляти'); END;",
    );
    let r = f.t.ok("integrity.start", json!({}));
    let text = r.to_string();
    assert!(text.contains("Журнал рухів: змінено запис № 1"), "{r:#}");
}

// --- the monthly totals ---------------------------------------------------------------------

#[test]
fn the_totals_follow_every_write_in_the_same_transaction() {
    let mut f = fx(None);
    let doc = f.received("2026-03-10");
    // Дт 281 Кт 719 100,00 (2 кг) in March: 10000 kopecks, 2000 thousandths of a kg
    assert_eq!(
        f.count(
            "SELECT dr_amount FROM drv_core_gl_totals WHERE account = '281' AND period = '2026-03'"
        ),
        10_000
    );
    assert_eq!(
        f.count(
            "SELECT dr_qty FROM drv_core_gl_totals WHERE account = '281' AND period = '2026-03'"
        ),
        2_000
    );
    assert_eq!(
        f.count(
            "SELECT cr_amount FROM drv_core_gl_totals WHERE account = '719' AND period = '2026-03'"
        ),
        10_000
    );
    assert_eq!(
        f.count(
            "SELECT r2 FROM drv_core_reg_totals WHERE register = 'stock' AND period = '2026-03'"
        ),
        10_000
    );
    // Unposting nets the month to zero: the key has no row, as in the full fold.
    f.t.ok("doc.unpost", json!({"id": doc}));
    assert_eq!(
        f.count(
            "SELECT count(*) FROM drv_core_gl_totals WHERE account = '281' AND period = '2026-03'"
        ),
        0
    );
    assert!(
        !f.reported()
            .contains(&"engine.derived_matches_full".to_string())
    );
}

// --- the derived data -------------------------------------------------------------

/// Every row of every derived table of the app that a rebuild writes (folds and projections), in
/// column order. It excludes the versions and the kinds whose empty state is valid (marks,
/// verdicts, checkpoints), which the rebuild does not write.
fn derived_rows(t: &TestApp) -> Vec<(String, Vec<String>)> {
    // The kinds with a valid empty state are not rebuilt from the books: clearing or rebuilding the
    // marks and verdicts writes the floor anew.
    let memos: Vec<&'static str> = t
        .app
        .derived()
        .iter()
        .filter(|d| d.derived.kind.empty_is_valid())
        .flat_map(|d| d.derived.tables.iter().map(|t| t.name()))
        .collect();
    let tables: Vec<_> = t
        .app
        .tables_of(engine::storage::Tier::Derived)
        .filter(|d| d.name() != engine::storage::DRV_META.name())
        .filter(|d| !memos.contains(&d.name()))
        .collect();
    let mut out = Vec::new();
    for d in tables {
        let table = d.name();
        // Every declared column except a rowid alias (a rebuild renumbers the rows).
        let cols: Vec<&str> = d
            .columns()
            .iter()
            .filter(|c| !c.is_rowid_alias())
            .map(|c| c.name())
            .collect();
        let cols = if cols.is_empty() {
            "*".to_string()
        } else {
            cols.join(", ")
        };
        let width = t
            .conn
            .prepare(&format!("SELECT {cols} FROM {table}"))
            .unwrap()
            .column_count();
        let order: Vec<String> = (1..=width).map(|i| i.to_string()).collect();
        let mut stmt = t
            .conn
            .prepare(&format!(
                "SELECT {cols} FROM {table} ORDER BY {}",
                order.join(", ")
            ))
            .unwrap();
        let rows = stmt
            .query_map([], |r| {
                (0..width)
                    .map(|i| {
                        let v: rusqlite::types::Value = r.get(i)?;
                        Ok(format!("{v:?}"))
                    })
                    .collect::<rusqlite::Result<Vec<String>>>()
            })
            .unwrap();
        for row in rows {
            out.push((table.to_string(), row.unwrap()));
        }
    }
    out
}

/// A database with totals over several months: receipts, one of them unposted (a key that nets to
/// zero), and one reposted with another date.
fn derived_fx() -> Fx {
    let mut f = fx(None);
    f.received("2026-01-15");
    f.received("2026-02-10");
    let gone = f.received("2026-02-20");
    f.t.ok("doc.unpost", json!({"id": gone}));
    f.received("2026-03-05");
    f.received("2026-03-31");
    f
}

#[test]
fn a_key_that_nets_to_zero_has_no_row_of_the_totals() {
    let mut f = fx(None);
    let doc = f.received("2026-04-10");
    f.t.ok("doc.unpost", json!({"id": doc}));
    // The full fold has no row of April: the incremental path keeps none either.
    assert_eq!(
        f.count("SELECT count(*) FROM drv_core_gl_totals WHERE period = '2026-04'"),
        0
    );
    assert_eq!(
        f.count("SELECT count(*) FROM drv_core_reg_totals WHERE period = '2026-04'"),
        0
    );
}

#[test]
fn clearing_the_derived_data_and_opening_the_base_rebuilds_the_same_rows() {
    let mut f = derived_fx();
    let before = derived_rows(&f.t);
    assert!(before.iter().any(|(t, _)| t == "drv_core_gl_totals"));
    assert!(before.iter().any(|(t, _)| t == "drv_core_reg_totals"));
    assert!(f.t.app.is_current(&f.t.conn).unwrap());
    // `ledgerd bases derived clear`: one DELETE for every derived table, including the versions.
    let cleared = engine::storage::tiers::clear(&f.t.app, &mut f.t.conn).unwrap();
    assert!(cleared.contains(&"drv_core_meta"), "{cleared:?}");
    assert!(derived_rows(&f.t).is_empty());
    // The opening sees the derived data missing and rebuilds them, as it applies a migration.
    assert!(!f.t.app.is_current(&f.t.conn).unwrap());
    f.t.app.init(&mut f.t.conn).unwrap();
    assert!(f.t.app.is_current(&f.t.conn).unwrap());
    assert_eq!(derived_rows(&f.t), before);
    // `rebuild` gives the same rows again, and `check` finds nothing.
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    assert_eq!(derived_rows(&f.t), before);
    for d in engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap() {
        assert!(d.is_sound(), "{d:?}");
    }
    assert!(
        !f.reported()
            .contains(&"engine.derived_matches_full".to_string())
    );
}

/// After every update of the program every derived declaration is rebuilt, because a declaration's
/// version guarantees nothing. The program build is part of the revision, so a database of another
/// build is not current; opening it recreates every derived table and rebuilds every declaration
/// regardless of its version (here a fold whose rows no longer equal the books at the same
/// version), raises the verdicts' floor and reports progress, one step per declaration (the server
/// shows it while the database's calls wait, `server::upgrade`).
#[test]
fn a_base_of_another_build_is_rebuilt_whole_by_its_opening() {
    use std::cell::RefCell;
    use std::rc::Rc;
    let mut f = derived_fx();
    let before = derived_rows(&f.t);
    f.sql("UPDATE drv_core_gl_totals SET dr_amount = dr_amount + 1;");
    let floor = "SELECT coalesce(max(seq), 0) FROM drv_core_change_marks WHERE class = '@floor'";
    let floor_before = f.count(floor);
    // The same build: the database is current, and opening it takes a single statement.
    assert!(f.t.app.is_current(&f.t.conn).unwrap());
    assert_ne!(derived_rows(&f.t), before);
    let next = builder(None)
        .server_build("the next build of the program")
        .try_build()
        .unwrap();
    assert_ne!(
        next.revision(),
        f.t.app.revision(),
        "the build is in the revision"
    );
    assert!(!next.is_current(&f.t.conn).unwrap());
    let steps = Rc::new(RefCell::new(Vec::new()));
    let seen = Rc::clone(&steps);
    engine::storage::tiers::observe_rebuild(
        Box::new(move |step| seen.borrow_mut().push(step)),
        || next.init(&mut f.t.conn),
    )
    .unwrap();
    assert!(next.is_current(&f.t.conn).unwrap());
    let declarations: Vec<&str> = next.derived().iter().map(|d| d.derived.title).collect();
    let steps: Vec<(usize, usize, &str)> = steps
        .borrow()
        .iter()
        .map(|s| (s.done, s.total, s.title))
        .collect();
    assert_eq!(
        steps,
        declarations
            .iter()
            .enumerate()
            .map(|(i, title)| (i, declarations.len(), *title))
            .collect::<Vec<_>>(),
        "a step per declaration"
    );
    f.t.app = std::sync::Arc::new(next);
    assert_eq!(derived_rows(&f.t), before, "every declaration rebuilt");
    assert!(f.count(floor) > floor_before, "the floor raised");
    // Every declaration is recorded as built at its version.
    assert_eq!(
        f.count("SELECT count(*) FROM drv_core_meta"),
        i64::try_from(declarations.len()).unwrap()
    );
}

#[test]
fn the_check_names_a_derived_row_changed_behind_the_core_and_the_rebuild_restores_it() {
    let mut f = derived_fx();
    let before = derived_rows(&f.t);
    f.sql(
        "UPDATE drv_core_reg_totals SET r2 = r2 + 7 WHERE register = 'stock' AND period = '2026-03'",
    );
    let states = engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap();
    let reg = states
        .iter()
        .find(|d| d.name == "drv_core_reg_totals")
        .unwrap();
    assert!(!reg.is_sound());
    // The stored row and the row of the fold two keys of March (a batch per receipt), each twice.
    assert_eq!(reg.problems.len(), 4, "{:?}", reg.problems);
    assert!(
        reg.problems[0].contains("register=stock"),
        "{:?}",
        reg.problems
    );
    assert!(
        f.reported()
            .contains(&"engine.derived_matches_full".to_string())
    );
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    assert_eq!(derived_rows(&f.t), before);
    assert!(
        !f.reported()
            .contains(&"engine.derived_matches_full".to_string())
    );
}

/// The document counts by type (`drv_core_doc_counts`) are a fold like the totals: a document
/// written past the writer (its deletion mark set by SQL) leaves them behind; the rule
/// `engine.derived_matches_full` and `ledgerd bases derived check` name the row, and the rebuild
/// restores the journal's exact total.
#[test]
fn a_document_changed_past_the_writer_breaks_the_counts_and_the_rebuild_restores_them() {
    let mut f = derived_fx();
    let total = |f: &mut Fx| {
        f.t.ok("doc.list", json!({"org": f.org, "includeDeleted": false}))["total"].clone()
    };
    let before = total(&mut f);
    // A deletion mark written by SQL: the fold still counts the document as unmarked.
    f.sql(
        "UPDATE pri_core_documents SET deletion_mark = 1 \
         WHERE id = (SELECT MIN(id) FROM pri_core_documents WHERE deletion_mark = 0);",
    );
    let states = engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap();
    let counts = states
        .iter()
        .find(|d| d.name == "drv_core_doc_counts")
        .unwrap();
    assert!(!counts.is_sound());
    assert!(
        f.reported()
            .contains(&"engine.derived_matches_full".to_string())
    );
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    for d in engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap() {
        assert!(d.is_sound(), "{d:?}");
    }
    assert_eq!(
        total(&mut f),
        json!(before.as_i64().unwrap() - 1),
        "the fold counts what the base holds"
    );
}

/// The writer derives a card's name sort key (`name_key`) from the name: a name written past the
/// writer leaves the key behind, the check names the card, and the rebuild (like the full opening)
/// writes the key anew, so the list is sorted by name again.
#[test]
fn a_card_name_written_past_the_writer_is_found_and_rekeyed_by_the_rebuild() {
    let mut f = fx(None);
    let names = |f: &mut Fx| -> Vec<String> {
        f.t.ok("catalog.list", json!({"type": "item"}))["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["isGroup"] != json!(true))
            .map(|i| i["name"].as_str().unwrap().to_string())
            .collect()
    };
    f.t.goods("Борошно");
    f.t.goods("Яблука");
    assert_eq!(names(&mut f), ["Борошно", "Цукор", "Яблука"]);
    f.sql("UPDATE pri_core_catalog_items SET name = 'Абрикоси' WHERE name = 'Яблука';");
    let states = engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap();
    let keys = states
        .iter()
        .find(|d| d.name == engine::storage::tiers::NAME_KEYS)
        .unwrap();
    assert_eq!(keys.problems.len(), 1, "{:?}", keys.problems);
    assert!(keys.problems[0].contains("Абрикоси"), "{:?}", keys.problems);
    // The stale key still orders the card as «Яблука».
    assert_eq!(names(&mut f), ["Борошно", "Цукор", "Абрикоси"]);
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    for d in engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap() {
        assert!(d.is_sound(), "{d:?}");
    }
    assert_eq!(names(&mut f), ["Абрикоси", "Борошно", "Цукор"]);
}

/// A movement's attribute key (`attr_key`) is a technical mirror of its `attrs` that the movement
/// writer writes in the row's own statement: the check (also run after every accounting scenario)
/// names a key written past the writer, and the rebuild, like the full opening, writes it anew from
/// the attributes.
#[test]
fn a_key_of_the_attributes_written_past_the_writer_is_found_and_rekeyed_by_the_rebuild() {
    let mut f = fx(None);
    f.received("2026-03-10");
    let attr_keys = |f: &Fx| {
        engine::storage::tiers::check_base(&f.t.app, &f.t.conn)
            .unwrap()
            .into_iter()
            .find(|d| d.name == engine::storage::tiers::ATTR_KEYS)
            .unwrap()
    };
    // The writer keeps the mirror: a receipt is not a correction of an issue's cost.
    assert!(attr_keys(&f).is_sound(), "{:?}", attr_keys(&f));
    f.sql("UPDATE led_core_reg_movements SET attr_key = 'doc:forged' WHERE register = 'stock';");
    let state = attr_keys(&f);
    assert!(!state.problems.is_empty(), "{state:?}");
    assert!(
        state.problems[0].contains("«doc:forged»"),
        "{:?}",
        state.problems
    );
    assert!(
        state.problems[0].contains("«stock»"),
        "{:?}",
        state.problems
    );
    engine::storage::tiers::rebuild_all(&f.t.app, &mut f.t.conn).unwrap();
    for d in engine::storage::tiers::check_base(&f.t.app, &f.t.conn).unwrap() {
        assert!(d.is_sound(), "{d:?}");
    }
}

#[test]
fn a_movement_changed_past_the_write_api_breaks_the_totals() {
    let mut f = fx(None);
    f.received("2026-03-10");
    f.sql("UPDATE led_core_reg_movements SET r1 = r1 + 1000;");
    let r = f.t.ok("integrity.start", json!({}));
    let text = r.to_string();
    assert!(text.contains("engine.derived_matches_full"), "{r:#}");
    assert!(text.contains("register=stock"), "{r:#}");
}

// --- the limits of the derived writers --------------------------------------------------------

#[test]
fn an_honest_calculator_writes_its_rows_and_verifies() {
    let mut f = fx(Some(Mode::Honest));
    f.received("2026-03-10");
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_gl_entries WHERE source = 'test_calc'"),
        1
    );
    let reported = f.reported();
    for code in [
        "engine.derived_write_scope",
        "test_calc.incremental_equals_full",
        "engine.calculator_reads_no_today",
    ] {
        assert!(
            !reported.contains(&code.to_string()),
            "{code}: {reported:?}"
        );
    }
}

#[test]
fn a_calculator_writing_outside_its_declaration_is_a_defect() {
    for (mode, kind) in [
        (Mode::UndeclaredAccount, "account"),
        (Mode::UndeclaredRegister, "register"),
        (Mode::ForeignSource, "source"),
    ] {
        let mut f = fx(Some(mode));
        f.t.bank_account(f.org, "Поточний рахунок", "UAH", json!({}));
        let err = f.receive("2026-03-10", false).unwrap_err();
        assert_eq!(err.code, 1008, "{kind}: {}", err.message);
        assert_eq!(
            violation_codes(&err),
            vec!["engine.derived_write_scope"],
            "{kind}"
        );
        assert_eq!(err.data["violations"][0]["details"]["kind"], kind);
        assert_eq!(
            err.data["violations"][0]["details"]["calculator"],
            "test_calc"
        );
    }
}

#[test]
fn a_calculator_writing_the_closed_period_is_a_defect() {
    let mut f = fx(Some(Mode::BackInTime));
    let org = f.org;
    f.t.write(|ctx| {
        engine::testing::raw(ctx).set_period_lock(&org, Some(engine::testing::date("2026-02-28")))
    });
    // A receipt of the open March: the calculator writes its entry into the closed February.
    let err = f.receive("2026-03-10", false).unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(violation_codes(&err), vec!["engine.derived_write_scope"]);
    assert_eq!(
        err.data["violations"][0]["details"]["calculator"],
        "test_calc"
    );
    assert_eq!(
        err.data["violations"][0]["details"]["lockDate"],
        "2026-02-28"
    );
}

#[test]
fn a_calculator_reading_today_is_a_defect() {
    // A recalculation must give the same rows on any day (Закон № 996-XIV ст. 9 ч. 5): whatever
    // depends on today belongs in a use case or a document (`DocumentType::after`).
    let mut f = fx(Some(Mode::ReadsToday));
    let err = f.receive("2026-03-10", false).unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        violation_codes(&err),
        vec!["engine.calculator_reads_no_today"]
    );
    assert_eq!(
        err.data["violations"][0]["details"]["calculator"],
        "test_calc"
    );
}

// --- a closing step writes through its outcome -------------------------------------------------

/// How the closing step of the test writes its provisional row onto the receipt.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StepMode {
    /// Itself, outside its outcome.
    Direct,
    /// In a trial pass (`WriteCtx::provisional`), reading what it wrote.
    Trial,
}

/// What the trial pass of the step saw: the provisional entries inside it.
static SEEN: AtomicI64 = AtomicI64::new(-1);

struct TrialStep(StepMode);

impl ClosingStep for TrialStep {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "test_trial"
    }
    fn label(&self) -> &str {
        "Перевірочний крок"
    }
    fn order(&self) -> u32 {
        44
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        &["949", "719"]
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, _period: Period) -> Result<StepOutcome> {
        let (id, date, seq): (Id, NaiveDate, i64) = cx.test_conn().query_row(
            "SELECT id, date, seq FROM pri_core_documents WHERE type = 'test_receipt' LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let rec =
            engine::testing::recorder(engine::typed::AnyDocRef(id), *org, Moment::new(date, seq));
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("949", "719", Amount::from_int(7)).content("Пробний прохід"));
        let count = |c: &ReadCtx<'_>| -> Result<i64> {
            Ok(c.test_conn().query_row(
                "SELECT COUNT(*) FROM led_core_gl_entries WHERE source = 'test_trial_provisional'",
                [],
                |r| r.get(0),
            )?)
        };
        match self.0 {
            // The write context under the step, available only with the test features: a step's
            // type has no API that writes to the books.
            StepMode::Direct => engine::testing::raw(engine::testing::step_raw(cx))
                .replace_movements(&rec, "test_trial_provisional", set)?,
            StepMode::Trial => {
                let seen = cx.provisional(|c| {
                    c.replace_movements(&rec, "test_trial_provisional", set)?;
                    count(&c.read())
                })?;
                SEEN.store(seen, Ordering::SeqCst);
            }
        }
        Ok(StepOutcome::skipped())
    }
}

fn closing_fx(mode: StepMode) -> Fx {
    let mut t = TestApp::builder()
        .today(engine::testing::date("2026-04-20"))
        .configure(move |m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
                        .writes_entries()
                        .field(FieldMeta::amount("amount", "Сума")),
                    |_ctx, doc| {
                        let mut set = MovementSet::new();
                        set.entry(GlEntry::new("92", "471", doc.header.get_amount("amount")?));
                        Ok(set)
                    },
                )
                .checked(),
            );
            m.closing_step(TrialStep(mode));
        })
        .build();
    let org = t.org("ТОВ «Тест»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let wh = t.warehouse("Основний склад");
    let item = t.goods("Цукор");
    Fx { t, org, wh, item }
}

#[test]
fn a_closing_step_writing_rows_itself_is_a_defect() {
    let mut f = closing_fx(StepMode::Direct);
    let doc = f.t.doc_json(
        "test_receipt",
        f.org,
        "2026-03-10",
        json!({"amount": "100"}),
        json!({}),
    );
    f.t.ok("doc.save", json!({"doc": doc, "post": true}));
    let r = f.t.close_month(json!({"org": f.org, "period": "2026-03"}));
    assert_eq!(r["closed"], false, "{r:#}");
    let step = r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == "test_trial")
        .expect("the step ran")
        .clone();
    assert_eq!(step["status"], "ERROR", "{step:#}");
    let text = step["diagnostics"].to_string();
    assert!(
        text.contains("Крок закриття записує рухи лише через свій результат"),
        "{text}"
    );
    // The row the step wrote itself is rolled back with it.
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_gl_entries WHERE source = 'test_trial_provisional'"),
        0
    );
}

#[test]
fn a_trial_pass_of_a_closing_step_leaves_nothing_and_is_not_judged() {
    let mut f = closing_fx(StepMode::Trial);
    let doc = f.t.doc_json(
        "test_receipt",
        f.org,
        "2026-03-10",
        json!({"amount": "100"}),
        json!({}),
    );
    f.t.ok("doc.save", json!({"doc": doc, "post": true}));
    let r = f.t.close_month(json!({"org": f.org, "period": "2026-03"}));
    assert_eq!(r["closed"], true, "{r:#}");
    // Inside the trial the step read its provisional entry; nothing of it remains.
    assert_eq!(SEEN.load(Ordering::SeqCst), 1);
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_gl_entries WHERE source = 'test_trial_provisional'"),
        0
    );
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_journal WHERE source = 'test_trial_provisional'"),
        0
    );
    assert!(
        !f.reported()
            .contains(&"engine.step_writes_outcome".to_string())
    );
}

#[test]
fn a_calculator_whose_stored_rows_drifted_is_reported() {
    let mut f = fx(Some(Mode::Drifting));
    f.received("2026-03-10");
    let r = f.t.ok("integrity.start", json!({}));
    let text = r.to_string();
    assert!(text.contains("test_calc.incremental_equals_full"), "{r:#}");
    assert!(
        text.contains("відрізняються від повного перерахунку"),
        "{r:#}"
    );
}

// --- the purity of the posting ----------------------------------------------------------------

#[test]
fn a_pure_flow_reposts_to_the_same_rows() {
    let mut f = fx(Some(Mode::Honest));
    f.received("2026-03-10");
    f.received("2026-03-12");
    let org = f.org;
    let r = f.t.ok(
        "integrity.repost.start",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["ok"], true, "{r:#}");
    assert_eq!(r["reposted"], 2);
    assert_eq!(r["differences"], json!([]));
    // Nothing is kept: the journal has only the two postings.
    assert_eq!(
        f.count("SELECT COUNT(*) FROM led_core_journal WHERE source = 'primary'"),
        2
    );
}

#[test]
fn an_impure_document_is_reported_by_the_repost_check() {
    let mut f = fx(None);
    f.received("2026-03-10");
    let impure = f.receive("2026-03-12", true).expect("posted");
    let org = f.org;
    let r = f.t.ok(
        "integrity.repost.start",
        json!({"org": org, "from": "2026-03-01", "to": "2026-03-31"}),
    );
    assert_eq!(r["ok"], false, "{r:#}");
    assert_eq!(r["reposted"], 2);
    let diffs = r["differences"].as_array().unwrap();
    assert_eq!(diffs.len(), 1, "{r:#}");
    assert_eq!(diffs[0]["document"], impure["id"]);
    assert_eq!(diffs[0]["sources"], json!(["primary"]));
    // The period must be ordered.
    let err =
        f.t.call(
            "integrity.repost.start",
            json!({"org": org, "from": "2026-03-31", "to": "2026-03-01"}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1001);
}

#[test]
fn a_recalculation_leaving_a_negative_balance_is_a_defect() {
    let mut f = fx(Some(Mode::Overdraws));
    f.received("2026-03-12");
    // A 2 kg receipt backdated to 10.03: the recalculation writes off 5 kg on the 12.03 receipt,
    // leaving 2 + 2 − 5 = −1 kg. No rule of the posted document sees this shortage (its own
    // movements are receipts); stage 7 for the derived source finds it.
    let err = f.receive("2026-03-10", false).unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        violation_codes(&err),
        vec!["engine.derived_balance_not_negative"]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["register"], "stock");
    assert_eq!(v["details"]["resource"], "qty");
    assert_eq!(v["details"]["balance"], "-1.000");
}

#[test]
fn two_documents_of_one_moment_are_reported() {
    let mut f = fx(None);
    f.received("2026-03-10");
    f.received("2026-03-10");
    assert!(!f.reported().contains(&"engine.moment_unique".to_string()));
    // Another program puts the second document on the moment of the first.
    f.sql("UPDATE pri_core_documents SET seq = (SELECT MIN(seq) FROM pri_core_documents WHERE type = 'test_receipt') WHERE type = 'test_receipt';");
    let r = f.t.ok("integrity.start", json!({}));
    let text = r.to_string();
    assert!(text.contains("engine.moment_unique"), "{r:#}");
    assert!(text.contains("однаковий момент у хронології"), "{r:#}");
}

// --- the records of an information register are written by its owner ------------------

/// The module that registers the information register `test_owner_info` and writes it.
struct OwnerModule;

impl Module for OwnerModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("owner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.register(
            engine::InfoRegisterDef::new(
                "test_owner_info",
                "Відомості власника",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .org_scoped()
            .value(FieldMeta::string("note", "Примітка")),
        );
    }
}

/// Its raw method (a raw method is a registration of the core: the test module is a crate of the
/// platform level for it).
impl engine::PlatformModule for OwnerModule {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        c.rpc(
            "owner.note.set",
            "Запис відомостей власником",
            engine::usecase::Access::Public,
            |ctx, p| note(ctx, &p),
        );
    }
}

/// Another module that writes the register of `owner` directly.
struct IntruderModule;

impl Module for IntruderModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("intruder", "Сторонній модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, _m: &mut engine::ModuleBuilder<'_>) {}
}

impl engine::PlatformModule for IntruderModule {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        c.rpc(
            "intruder.note.set",
            "Запис чужих відомостей",
            engine::usecase::Access::Public,
            |ctx, p| note(ctx, &p),
        );
    }
}

fn note(ctx: &mut WriteCtx<'_>, p: &Value) -> Result<Value> {
    let org = Id::parse(p["org"].as_str().unwrap_or_default()).map_err(Error::internal)?;
    ctx.set_info(
        "test_owner_info",
        Some(&org),
        engine::testing::date("2026-03-01"),
        &[],
        json!({"note": p["note"]}),
        None,
    )?;
    Ok(json!({}))
}

#[test]
fn a_module_writing_the_information_register_of_another_is_a_defect() {
    let mut t = TestApp::builder()
        .platform(OwnerModule)
        .platform(IntruderModule)
        .build();
    let org = t.org("ТОВ «Тест»");
    // The owner writes its register.
    t.ok("owner.note.set", json!({"org": org, "note": "власник"}));
    // Another module may not: the write is a defect of the program, rolled back.
    let err = t
        .call("intruder.note.set", json!({"org": org, "note": "чужий"}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(violation_codes(&err), vec!["engine.info_written_by_owner"]);
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["register"], "test_owner_info");
    assert_eq!(v["details"]["writer"], "intruder");
    assert_eq!(v["details"]["owner"], "owner");
    assert!(
        v["message"]
            .as_str()
            .unwrap()
            .contains("робить модуль «Сторонній модуль», а регістр веде модуль «Власник»"),
        "{v:#}"
    );
    let kept: String = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT json_extract(value, '$.note') FROM pri_core_info_records WHERE register = 'test_owner_info'",
            [],
            |r| r.get(0),
        )?)
    });
    assert_eq!(kept, "власник");
}

// --- the totals of a document are the sums of its lines --------------------------------

/// A test document whose recalculation sets the total, declared as the sum of its lines, to `shift`
/// above that sum.
fn lines_app(shift: i64) -> TestApp {
    TestApp::builder()
        .configure(move |m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_lines", "Акт", "Акти", "test")
                        .table(TableMeta::new(
                            "rows",
                            "Рядки",
                            vec![FieldMeta::amount("amount", "Сума")],
                        ))
                        .lines_total("total", "rows", "amount")
                        .writes_entries(),
                    |_ctx, doc| {
                        let total = doc.totals.get_amount("total")?;
                        let mut set = MovementSet::new();
                        set.entry(GlEntry::new("949", "719", total));
                        Ok(set)
                    },
                )
                .with_recalc(move |_ctx, doc| {
                    let mut sum = Amount::ZERO;
                    for r in doc.rows("rows") {
                        sum += r.get_amount("amount")?;
                    }
                    doc.totals.put("total", sum + Amount::from_int(shift));
                    Ok(())
                })
                .checked(),
            );
        })
        .build()
}

#[test]
fn a_document_whose_total_is_not_the_sum_of_its_lines_is_a_defect() {
    for (shift, ok) in [(0, true), (5, false)] {
        let mut t = lines_app(shift);
        let org = t.org("ТОВ «Тест»");
        let doc = t.doc_json(
            "test_lines",
            org,
            "2026-03-10",
            json!({}),
            json!({"rows": [{"amount": "100"}, {"amount": "20"}]}),
        );
        let r = t.call("doc.save", json!({"doc": doc, "post": true}));
        if ok {
            let saved = r.expect("posted");
            assert_eq!(saved["totals"]["total"], "120.00", "{saved:#}");
            continue;
        }
        // 100 + 20 = 120,00 of the lines, 125,00 in the total: a defect, the posting is rolled
        // back
        let err = r.unwrap_err();
        assert_eq!(err.code, 1008, "{}", err.message);
        assert_eq!(
            violation_codes(&err),
            vec!["engine.document_lines_equal_totals"]
        );
        let v = &err.data["violations"][0];
        assert_eq!(v["details"]["total"], "total");
        assert_eq!(v["details"]["lines"], "120.00");
        assert_eq!(v["details"]["document"], "125.00");
    }
}

// --- the monetary balances of the month being closed are revalued --------------------

/// A closing step after `fx_revaluation` that adds 5,00 UAH, with no currency amount, to the USD
/// balance on 312, so the balance is no longer at the NBU rate when the month closes.
struct DriftAfterRevaluation;

impl ClosingStep for DriftAfterRevaluation {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "test_fx_drift"
    }
    fn label(&self) -> &str {
        "Перевірочний крок після переоцінки"
    }
    fn order(&self) -> u32 {
        46
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn posts_to(&self) -> &[&str] {
        &["312", "714"]
    }
    fn run(&self, cx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        let bank: String = cx.test_conn().query_row(
            "SELECT id FROM pri_core_catalog_items WHERE type = 'bank_account' LIMIT 1",
            [],
            |r| r.get(0),
        )?;
        let mut out = StepOutcome::default();
        out.movements.entry(
            GlEntry::new("312", "714", Amount::from_int(5))
                .dr_subs([bank.clone()])
                .dr_cur(kernel::CurAmount::new(Amount::ZERO, kernel::Currency::USD)),
        );
        out.movements.movement(
            RegMovement::receipt("cash")
                .dim("kind", "BANK")
                .dim("account", &bank)
                .dim("currency", "USD")
                .amount("amount", Amount::from_int(5))
                .amount("curAmount", Amount::ZERO),
        );
        Ok(out)
    }
}

#[test]
fn a_currency_balance_left_at_another_rate_stops_the_closing() {
    let mut t = TestApp::builder()
        .today(engine::testing::date("2026-04-20"))
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_usd", "Надходження валюти", "Надходження", "test")
                        .moves(&["cash"])
                        .field(FieldMeta::reference("bank", "Рахунок", "bank_account")),
                    |_ctx, doc| {
                        let bank = doc.header.get_id("bank")?.unwrap().to_string();
                        // 100,00 USD × 40,00 = 4 000,00
                        let mut set = MovementSet::new();
                        set.entry(
                            GlEntry::new("312", "714", Amount::from_int(4000))
                                .dr_subs([bank.clone()])
                                .dr_cur(kernel::CurAmount::new(
                                    Amount::from_int(100),
                                    kernel::Currency::USD,
                                )),
                        );
                        // The money with its nature (`engine.cash_has_nature`).
                        set.regs.extend(
                            engine::cash::CashMove::of(
                                engine::cash::HolderKind::Bank,
                                Some(engine::cash::HolderRef::new(
                                    kernel::Id::parse(&bank).unwrap(),
                                )),
                                kernel::Currency::USD,
                                engine::cash::MoneyNature::OtherIncome,
                            )
                            .valued(
                                kernel::Valued::new(
                                    kernel::CurAmount::new(
                                        Amount::from_int(100),
                                        kernel::Currency::USD,
                                    ),
                                    Amount::from_int(4000),
                                )
                                .unwrap(),
                            )
                            .unwrap()
                            .movements(),
                        );
                        Ok(set)
                    },
                )
                .checked(),
            );
            m.closing_step(DriftAfterRevaluation);
        })
        .build();
    let org = t.org("ТОВ «Валюта»");
    t.set_policy(org, "2026-01-01", &AccountingPolicy::default());
    let bank = t.bank_account(org, "Валютний рахунок", "USD", json!({}));
    t.ok(
        "rates.set",
        json!({"currency": "USD", "date": "2026-03-01", "rate": "40"}),
    );
    t.ok(
        "rates.set",
        json!({"currency": "USD", "date": "2026-03-31", "rate": "41"}),
    );
    let doc = t.doc_json(
        "test_usd",
        org,
        "2026-03-10",
        json!({"bank": bank}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
    // `fx_revaluation` brings 312 to 100 × 41 = 4 100,00; the next step adds 5,00, and 4 105,00 is
    // not the balance at the NBU rate of 31.03, so the closing stops at «Контрольні перевірки».
    let r = t.close_month(json!({"org": org, "period": "2026-03"}));
    assert_eq!(r["closed"], false, "{r:#}");
    let checks = r["steps"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["code"] == "final_checks")
        .expect("final checks ran")
        .clone();
    assert_eq!(checks["status"], "ERROR", "{checks:#}");
    let fx: Vec<&Value> = checks["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|d| d["code"] == "engine.fx_monetary_revalued")
        .collect();
    assert_eq!(fx.len(), 1, "{checks:#}");
    assert_eq!(fx[0]["severity"], "ERROR");
    assert!(
        fx[0]["message"]
            .as_str()
            .unwrap()
            .contains("оцінено в 4 105,00"),
        "{:#}",
        fx[0]
    );
}

// --- a document moves only the registers its type may move -------------------------------------

/// The capability through which the test grants its register to documents of another module, as
/// `mod-finance`, `mod-fop`, `mod-localtax` and `mod-retail` grant theirs (an extension with `MOVES`).
const MARKED: Capability = Capability::new("TEST_MARKED");

/// A test document that writes one movement to the turnover register `test_marks`; its metadata
/// says how the type may move it (`moves`, a grant to the capability, or not at all).
fn marking_document(
    code: &str,
    label: &str,
    meta: impl Fn(DocumentTypeMeta) -> DocumentTypeMeta,
) -> FnDocument {
    FnDocument::new(
        meta(DocumentTypeMeta::new(code, label, label, "test")),
        |_ctx, _doc| {
            let mut set = MovementSet::new();
            set.movement(RegMovement::receipt("test_marks").amount("amount", Amount::from_int(10)));
            Ok(set)
        },
    )
}

engine::cap_kind!(
    /// The documents with [`MARKED`].
    pub Marked = MARKED
);

/// Grants the test register to documents with [`MARKED`] (an extension with `MOVES`).
struct GrantsMarks;

impl engine::extension::Extension for GrantsMarks {
    type On = engine::typed::ByCap<Marked>;
    type Fields = engine::typed::NoFields;
    type Tables = engine::typed::NoTables;
    const MOVES: &'static [engine::extension::RegisterKey] =
        &[engine::extension::RegisterKey::of::<TestMarks>()];
}

/// The test register's record, the type by which `MOVES` names it.
#[derive(engine::typed::RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "test_marks", label = "Тестові позначки", turnover)]
pub struct TestMarks {
    #[resource(label = "Сума")]
    pub amount: Amount,
}

fn grants_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::turnover("test_marks", "Тестові позначки").resource(
                    "amount",
                    "Сума",
                    ResourceKind::Amount,
                ),
            );
            // The type's owner declares the register in its `moves`.
            m.document(
                marking_document(
                    "test_moves_own",
                    "Акт з оголошеним регістром",
                    |m| m.moves(&["test_marks"]),
                )
                .checked(),
            );
            // The register's module grants it to the documents of a capability.
            m.document(
                marking_document(
                    "test_moves_granted",
                    "Акт з дозволом модуля регістру",
                    |m| m.capability(MARKED),
                )
                .checked(),
            );
            m.extend::<GrantsMarks>();
            // Nobody lets the type move the register.
            m.document(
                marking_document("test_moves_undeclared", "Акт без дозволу", |m| m).checked(),
            );
            // A stub of a test that imitates another module is not judged by the rules.
            m.document(marking_document(
                "test_moves_stub",
                "Заглушка без дозволу",
                |m| m,
            ));
        })
        .build()
}

#[test]
fn a_document_moving_a_register_its_type_may_not_move_is_a_defect() {
    let mut t = grants_app();
    let org = t.org("ТОВ «Тест»");
    for ty in ["test_moves_own", "test_moves_granted", "test_moves_stub"] {
        let doc = t.doc_json(ty, org, "2026-03-10", json!({}), json!({}));
        let saved = t
            .call("doc.save", json!({"doc": doc, "post": true}))
            .unwrap_or_else(|e| panic!("{ty}: {}", e.message));
        assert_eq!(saved["status"], "POSTED", "{ty}: {saved:#}");
    }
    let doc = t.doc_json(
        "test_moves_undeclared",
        org,
        "2026-03-10",
        json!({}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        violation_codes(&err),
        vec!["engine.movement_register_granted"]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["register"], "test_marks");
    assert_eq!(v["details"]["documentType"], "test_moves_undeclared");
    assert!(
        v["message"].as_str().unwrap().contains(
            "Документ «Акт без дозволу» записав рух регістру «Тестові позначки», на який його тип не має дозволу"
        ),
        "{v:#}"
    );
    // Rolled back: the movements of the three posted documents only.
    let rows: i64 = t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM led_core_reg_movements WHERE register = 'test_marks'",
            [],
            |r| r.get(0),
        )?)
    });
    assert_eq!(rows, 3);
}

/// A test document type for `movements` whose posting writes one entry and, with `register`, one
/// movement of `test_marks`.
fn entry_document(
    code: &str,
    label: &str,
    register: bool,
    meta: impl Fn(DocumentTypeMeta) -> DocumentTypeMeta,
) -> FnDocument {
    FnDocument::new(
        meta(DocumentTypeMeta::new(code, label, label, "test")),
        move |_ctx, _doc| {
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("949", "719", Amount::from_int(10)).content("Перевірка"));
            if register {
                set.movement(
                    RegMovement::receipt("test_marks").amount("amount", Amount::from_int(10)),
                );
            }
            Ok(set)
        },
    )
}

fn movements_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::turnover("test_marks", "Тестові позначки").resource(
                    "amount",
                    "Сума",
                    ResourceKind::Amount,
                ),
            );
            // A register: its entries come with it.
            m.document(
                entry_document(
                    "test_entries_register",
                    "Акт з регістром",
                    true,
                    |m| m.moves(&["test_marks"]),
                )
                .checked(),
            );
            // no register, entries declared
            m.document(
                entry_document(
                    "test_entries_declared",
                    "Нарахування",
                    false,
                    |m| m.writes_entries(),
                )
                .checked(),
            );
            // No register and no declaration: the type may write nothing.
            m.document(
                entry_document("test_entries_undeclared", "Наказ з проводкою", false, |m| m)
                    .checked(),
            );
            // No register and nothing written: a tax return.
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_declaration", "Декларація", "Декларації", "test"),
                    |_ctx, _doc| Ok(MovementSet::new()),
                )
                .checked(),
            );
            // not posted
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_invoice", "Рахунок", "Рахунки", "test")
                        .not_postable(),
                    |_ctx, _doc| Ok(MovementSet::new()),
                )
                .checked(),
            );
            // The register granted by its module (`MOVES` of an extension).
            m.document(
                marking_document(
                    "test_moves_granted",
                    "Акт з дозволом модуля регістру",
                    |m| m.capability(MARKED),
                )
                .checked(),
            );
            m.extend::<GrantsMarks>();
        })
        .build()
}

#[test]
fn movements_of_a_type_are_derived_from_its_declarations() {
    let mut t = movements_app();
    let types = t.ok("meta.documentTypes", json!({}));
    let movements = |code: &str| {
        types
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["code"] == code)
            .unwrap_or_else(|| panic!("{code}: {types:#}"))["movements"]
            .clone()
    };
    for (code, expected) in [
        ("test_entries_register", "RECORDS"),
        ("test_entries_declared", "RECORDS"),
        ("test_moves_granted", "RECORDS"),
        ("test_entries_undeclared", "NONE"),
        ("test_declaration", "NONE"),
        ("test_invoice", "NONE"),
    ] {
        assert_eq!(movements(code), expected, "{code}");
    }
}

#[test]
fn an_entry_of_a_type_without_records_is_a_defect() {
    let mut t = movements_app();
    let org = t.org("ТОВ «Тест»");
    for ty in [
        "test_entries_register",
        "test_entries_declared",
        "test_declaration",
    ] {
        let doc = t.doc_json(ty, org, "2026-03-10", json!({}), json!({}));
        let saved = t
            .call("doc.save", json!({"doc": doc, "post": true}))
            .unwrap_or_else(|e| panic!("{ty}: {}", e.message));
        assert_eq!(saved["status"], "POSTED", "{ty}: {saved:#}");
    }
    let doc = t.doc_json(
        "test_entries_undeclared",
        org,
        "2026-03-10",
        json!({}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1008, "{}", err.message);
    assert_eq!(
        violation_codes(&err),
        vec!["engine.movement_register_granted"]
    );
    let v = &err.data["violations"][0];
    assert_eq!(v["details"]["register"], "gl");
    assert_eq!(v["details"]["documentType"], "test_entries_undeclared");
    assert!(
        v["message"].as_str().unwrap().contains(
            "Документ «Наказ з проводкою» записав проводку, а його вид документа не має записів обліку"
        ),
        "{v:#}"
    );
    // Rolled back: the entries of the two documents that may write them.
    let rows: i64 = t.read(|ctx| {
        Ok(ctx
            .test_conn()
            .query_row("SELECT COUNT(*) FROM led_core_gl_entries", [], |r| r.get(0))?)
    });
    assert_eq!(rows, 2);
}

#[test]
fn writes_entries_on_a_type_that_moves_a_register_or_is_not_posted_fails_the_build() {
    let err = TestApp::builder()
        .configure(|m| {
            m.register(
                RegisterDef::turnover("test_marks", "Тестові позначки").resource(
                    "amount",
                    "Сума",
                    ResourceKind::Amount,
                ),
            );
            m.document(
                entry_document("test_both", "Акт", true, |m| {
                    m.moves(&["test_marks"]).writes_entries()
                })
                .checked(),
            );
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_unposted", "Рахунок", "Рахунки", "test")
                        .not_postable()
                        .writes_entries(),
                    |_ctx, _doc| Ok(MovementSet::new()),
                )
                .checked(),
            );
        })
        .build_error();
    assert!(
        err.contains("document `test_both`: `writes_entries` on a type that moves registers"),
        "{err}"
    );
    assert!(
        err.contains("document `test_unposted`: `writes_entries` on a type that is not posted"),
        "{err}"
    );
}

/// A process that dies midway through the rebuild during another build's opening leaves nothing
/// half-rebuilt: the database is as it was (still current for the old build, not for the new one),
/// and the next opening by the new build rebuilds everything.
#[test]
fn an_opening_that_dies_mid_rebuild_leaves_the_base_as_it_was() {
    let mut f = derived_fx();
    let before = derived_rows(&f.t);
    f.sql("UPDATE drv_core_gl_totals SET dr_amount = dr_amount + 1;");
    let broken = derived_rows(&f.t);
    assert_ne!(broken, before);
    let next = builder(None)
        .server_build("the next build of the program")
        .try_build()
        .unwrap();
    let total = next.derived().len();
    let died = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        engine::storage::tiers::observe_rebuild(
            Box::new(move |s| {
                if s.done == total / 2 {
                    panic!("the process dies at {} of {}", s.done, s.total);
                }
            }),
            || next.init(&mut f.t.conn),
        )
    }));
    assert!(died.is_err(), "the opening died");
    // The process dies: SQLite rolls back what was not committed.
    if !f.t.conn.is_autocommit() {
        f.t.conn.execute_batch("ROLLBACK").unwrap();
    }
    assert!(
        f.t.app.is_current(&f.t.conn).unwrap(),
        "the old build: as it was"
    );
    assert!(
        !next.is_current(&f.t.conn).unwrap(),
        "the new build: not current"
    );
    assert_eq!(derived_rows(&f.t), broken, "nothing half-rebuilt");
    next.init(&mut f.t.conn).unwrap();
    assert!(next.is_current(&f.t.conn).unwrap());
    f.t.app = std::sync::Arc::new(next);
    assert_eq!(
        derived_rows(&f.t),
        before,
        "rebuilt whole by the next opening"
    );
}

/// Two processes of the new build on one file: while the first rebuilds the derived data of a
/// database from another build, the second does not treat the database as current, and its opening
/// is rejected as busy (1009 `UPGRADING`) instead of getting the old derived data; after the first
/// commits, the second opens the database as current without another rebuild.
#[test]
fn a_second_process_does_not_open_a_base_while_another_rebuilds_it() {
    use std::sync::mpsc;
    let dir = std::env::temp_dir().join(format!("two-processes-rebuild-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("base.db");
    let _ = std::fs::remove_file(&path);
    let old = builder(None).try_build().unwrap();
    drop(old.open(&path).unwrap());
    let next = std::sync::Arc::new(
        builder(None)
            .server_build("the next build of the program")
            .try_build()
            .unwrap(),
    );
    let (reached, at_step) = mpsc::channel::<()>();
    let (go, wait_go) = mpsc::channel::<()>();
    let first = {
        let next = std::sync::Arc::clone(&next);
        let path = path.clone();
        std::thread::spawn(move || {
            engine::storage::tiers::observe_rebuild(
                Box::new(move |s| {
                    if s.done == 1 {
                        reached.send(()).unwrap();
                        wait_go.recv().unwrap();
                    }
                }),
                || next.open(&path).map(drop),
            )
        })
    };
    at_step.recv().unwrap();
    // The second process: its own connection.
    let mut conn = store::open(&path).unwrap();
    next.prepare_connection(&mut conn).unwrap();
    assert!(
        !next.is_current(&conn).unwrap(),
        "not current while rebuilt"
    );
    assert!(
        old.is_current(&conn).unwrap(),
        "the committed state is the old one"
    );
    let refused = next.init(&mut conn).expect_err("busy while rebuilt");
    let text = format!("{refused:?}");
    assert!(
        text.contains("Upgrading") || text.contains("Busy"),
        "{text}"
    );
    go.send(()).unwrap();
    first.join().unwrap().unwrap();
    assert!(
        next.is_current(&conn).unwrap(),
        "current after the first committed"
    );
    assert!(!next.init(&mut conn).unwrap(), "nothing done again");
    drop(conn);
    let _ = std::fs::remove_dir_all(&dir);
}
