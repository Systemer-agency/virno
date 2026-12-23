//! The reads of a calculator besides the books (`Calculator::reads`): a change of an information
//! register, a card or a module table that it declares makes its keys dirty, from the date of the
//! record or of the write, for the keys that name the card. In a test build, a read it does not
//! declare is a program error.

use std::sync::{Arc, Mutex};

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, date};
use pretty_assertions::assert_eq;

/// Every call of the calculator: the keys and the moment it replays from.
type Calls = Arc<Mutex<Vec<(Vec<DimKey>, Moment)>>>;

/// The table of the `test` module that the calculator reads (`Reads::tables`).
const NOTES: engine::storage::Table = engine::table! { tier: Primary, owner: test, entity: notes };
/// A table of the module `test` keyed by a document (`write_own_of`).
const MARKS: engine::storage::Table = engine::table! {
    tier: Primary, owner: test, entity: marks,
    columns: {
        doc_id: Text [pk references(pri_core_documents(id))],
        note: Text,
    },
};
/// What it reads of the table: one statement, cached by the connection.
const COUNT_NOTES: &str = "SELECT count(*) FROM pri_test_notes";

/// Reads the USD rate on the day of the change, the item card of every key and the table
/// `pri_test_notes` of its module; writes nothing. What it declares is a field, so a test here can
/// declare less than it reads.
struct Reader {
    calls: Calls,
    reads: Reads,
}

impl Calculator for Reader {
    fn code(&self) -> &str {
        "test.reader"
    }

    fn watches(&self) -> &[&str] {
        &["stock"]
    }

    fn reads(&self) -> Reads {
        self.reads
    }

    fn recalc(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        _org: &Id,
        keys: &[DimKey],
        from: Moment,
    ) -> Result<()> {
        self.calls.lock().unwrap().push((keys.to_vec(), from));
        tx.rate_opt("USD", from.date)?;
        for key in keys {
            if let Some(item) = key.dim(1).and_then(|i| Id::parse(i).ok()) {
                tx.catalog_item_opt(&item)?;
            }
        }
        tx.read()
            .own_tables()
            .prepare_cached(COUNT_NOTES)?
            .query_row([], |r| r.get::<_, i64>(0))?;
        Ok(())
    }
}

const DECLARED: Reads = Reads {
    info: &["exchange_rate"],
    cards: &["item"],
    posted_cards: &[],
    tables: &[NOTES.name()],
    document_tables: &[MARKS.name()],
};

fn app(calls: &Calls, reads: Reads) -> TestApp {
    builder(calls, reads).build()
}

/// The [`app`] application before the build: `test.note {org?, from?, nothing?}` writes a row to
/// `pri_test_notes` through `write_own` (for the organization `org`, from the day `from`; without
/// them, for no organization and from the start; `nothing` runs a statement that changes no row);
/// `test.mark {doc, table?, keep?}` writes a row for the document `doc` into `pri_test_marks`
/// through `write_own_of` (`keep` uses `keep_own_of`, a state that no cross-document reader sees).
fn builder(calls: &Calls, reads: Reads) -> engine::testing::TestAppBuilder {
    let calls = calls.clone();
    TestApp::builder()
        .configure(move |m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_calc_reads_001",
                "CREATE TABLE pri_test_notes (org_id TEXT, note TEXT NOT NULL);
                 CREATE TABLE pri_test_marks (doc_id TEXT PRIMARY KEY REFERENCES pri_core_documents(id),
                                              note TEXT NOT NULL)",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] = &[NOTES, MARKS];
                TABLES
            });
            m.migrations(MIGRATIONS);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
                    .field(FieldMeta::reference("item", "Номенклатура", "item").required())
                    .field(FieldMeta::qty("qty", "Кількість").required()),
                |_, doc| {
                    let h = &doc.header;
                    let mut set = MovementSet::new();
                    set.movement(
                        RegMovement::receipt("stock")
                            .dim("warehouse", h.req_id("warehouse", "")?)
                            .dim("item", h.req_id("item", "")?)
                            .dim("batch", doc.id)
                            .qty("qty", h.get_qty("qty")?),
                    );
                    Ok(set)
                },
            ));
            // A card a posting finds by the warehouse its documents name (as the store of the
            // module retail, `CatalogTypeMeta::found_by`).
            m.catalog(
                CatalogTypeMeta::new("test_store", "Магазин", "Магазини")
                    .fields(vec![FieldMeta::reference("warehouse", "Склад", "warehouse")])
                    .found_by("warehouse"),
            );
            m.calculator(Reader {
                calls: calls.clone(),
                reads,
            });
        })
        .configure_core(|m| {
            m.rpc(
                "test.count",
                "Читання таблиці модуля",
                engine::usecase::Access::Public,
                |ctx, _| {
                    let n = ctx
                        .read()
                        .own_tables()
                        .prepare_cached(COUNT_NOTES)?
                        .query_row([], |r| r.get::<_, i64>(0))?;
                    Ok(json!(n))
                },
            );
            m.rpc(
                "test.mark",
                "Запис рядка документа в таблицю модуля",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let doc = ctx.document(&Id::parse(params["doc"].as_str().unwrap_or_default())?)?;
                    // `table: notes` names a table whose key names no document, so it is rejected.
                    let table = if params["table"].as_str() == Some("notes") {
                        NOTES
                    } else {
                        MARKS
                    };
                    let from = ChangeFrom::Date(doc.date);
                    let sql = "INSERT OR REPLACE INTO pri_test_marks (doc_id, note) VALUES (?1, ?2)";
                    let note = params["note"].as_str().unwrap_or("x").to_string();
                    let write = |own: &OwnConn<'_>| own.execute(sql, [doc.id.to_string(), note]);
                    if params["keep"].as_bool() == Some(true) {
                        ctx.keep_own_of(table, &doc, from, write)?;
                    } else {
                        ctx.write_own_of(table, &doc, from, write)?;
                    }
                    Ok(json!({}))
                },
            );
            m.rpc(
                "test.note",
                "Запис таблиці модуля",
                engine::usecase::Access::Public,
                |ctx, params| {
                    let org = params["org"].as_str().and_then(|o| Id::parse(o).ok());
                    let from = match params["from"].as_str() {
                        Some(d) => ChangeFrom::Date(date(d)),
                        None => ChangeFrom::Start,
                    };
                    // `nothing` runs a statement that changes no row.
                    let sql = if params["nothing"].as_bool() == Some(true) {
                        "DELETE FROM pri_test_notes WHERE org_id = ?1 AND note = 'none'"
                    } else {
                        "INSERT INTO pri_test_notes (org_id, note) VALUES (?1, 'x')"
                    };
                    ctx.write_own(NOTES, org.as_ref(), from, |own| {
                        own.execute(sql, [org.map(|o| o.to_string())])
                    })?;
                    Ok(json!({}))
                },
            );
        })
}

fn receipt(t: &mut TestApp, org: Id, wh: Id, item: Id, on: &str) {
    let doc = t.doc_json(
        "test_receipt",
        org,
        on,
        json!({"warehouse": wh, "item": item, "qty": "1"}),
        json!({}),
    );
    t.ok("doc.save", json!({"doc": doc, "post": true}));
}

/// The items in the keys of the calls, and the earliest moment.
fn replayed(calls: &Calls) -> (Vec<String>, Option<Moment>) {
    let c = calls.lock().unwrap();
    let mut items: Vec<String> = c
        .iter()
        .flat_map(|(keys, _)| keys.iter().filter_map(|k| k.dim(1).map(str::to_string)))
        .collect();
    items.sort();
    items.dedup();
    (items, c.iter().map(|(_, m)| *m).min())
}

#[test]
fn a_rate_entered_back_dated_replays_the_keys_of_its_readers_from_its_date() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, DECLARED);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let (sugar, salt) = (t.goods("Цукор"), t.goods("Сіль"));
    receipt(&mut t, org, wh, sugar, "2026-03-05");
    receipt(&mut t, org, wh, salt, "2026-04-10");
    calls.lock().unwrap().clear();
    // A database-wide record reaches every organization: the keys with movements on or after its
    // date.
    t.set_rate("USD", "2026-04-01", "42.50");
    assert_eq!(
        replayed(&calls),
        (
            vec![salt.to_string()],
            Some(Moment::start_of(date("2026-04-01")))
        )
    );
    calls.lock().unwrap().clear();
    // The days of a locked period stay as they are: the replay starts the day after the lock date.
    t.set_lock(org, Some("2026-03-31"));
    t.set_rate("USD", "2026-03-01", "41.00");
    assert_eq!(
        replayed(&calls),
        (
            vec![salt.to_string()],
            Some(Moment::start_of(date("2026-04-01")))
        )
    );
}

/// Saving a policy replays nothing when only the details of the order (its number and date) change,
/// since they change no figure; a changed accounting option replays the readers of the policy from
/// the day of the edition. Otherwise, saving a policy from 1 January in a full database would
/// replay the cost of every item of the year for minutes, whatever was changed in it.
#[test]
fn a_policy_replays_its_readers_only_when_the_accounting_reads_something_new_of_it() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, {
        const POLICY: Reads = Reads {
            info: &["accounting_policy", "exchange_rate"],
            ..DECLARED
        };
        POLICY
    });
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    receipt(&mut t, org, wh, sugar, "2026-03-05");
    let set = |t: &mut TestApp, from: &str, policy: Value| {
        t.ok(
            "policy.set",
            json!({"org": org, "validFrom": from, "policy": policy}),
        );
        let seen = replayed(&calls);
        calls.lock().unwrap().clear();
        seen
    };
    set(&mut t, "2026-01-01", json!({"inventoryMethod": "FIFO"}));
    let order = json!({"orderNumber": "7-ОП", "orderDate": "2026-01-02"});
    // The order of the edition in force, then a new edition with the same options.
    for from in ["2026-01-01", "2026-02-01"] {
        assert_eq!(
            set(
                &mut t,
                from,
                json!({"inventoryMethod": "FIFO", "engine": order})
            ),
            (vec![], None),
            "{from}"
        );
    }
    assert_eq!(
        t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}))["engine"]["orderNumber"],
        "7-ОП"
    );
    assert_eq!(
        set(
            &mut t,
            "2026-02-01",
            json!({"inventoryMethod": "AVERAGE", "engine": order})
        ),
        (
            vec![sugar.to_string()],
            Some(Moment::start_of(date("2026-02-01")))
        )
    );
}

#[test]
fn a_change_of_a_card_replays_the_keys_that_name_it_from_the_first_open_day() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, DECLARED);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let (sugar, salt) = (t.goods("Цукор"), t.goods("Сіль"));
    receipt(&mut t, org, wh, sugar, "2026-03-05");
    receipt(&mut t, org, wh, salt, "2026-04-10");
    calls.lock().unwrap().clear();
    let mut card = t.ok("catalog.get", json!({"type": "item", "id": sugar}));
    card["data"]["uktzed"] = json!("1702");
    t.ok("catalog.save", json!({"type": "item", "item": card}));
    assert_eq!(
        replayed(&calls),
        (
            vec![sugar.to_string()],
            Some(Moment::start_of(date("2026-03-05")))
        )
    );
    // A card that no key names, of a catalog that is not declared, replays nothing.
    calls.lock().unwrap().clear();
    t.warehouse("Інший склад");
    assert_eq!(replayed(&calls), (vec![], None));
}

/// A card that a posting finds by the value of one of its fields (`CatalogTypeMeta::found_by`: the
/// store on a warehouse) is not named by any document. For a calculator that reads it as a posting
/// does, a change of the card replays the keys of the documents that name the old or the new value,
/// and not those of another warehouse.
#[test]
fn a_change_of_a_card_found_by_a_field_replays_the_documents_of_the_old_and_the_new_value() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, {
        const STORE: Reads = Reads {
            posted_cards: &["test_store"],
            ..DECLARED
        };
        STORE
    });
    let org = t.org("ТОВ");
    let (old, new, other) = (
        t.warehouse("Склад 1"),
        t.warehouse("Склад 2"),
        t.warehouse("Склад 3"),
    );
    let (sugar, salt, pepper) = (t.goods("Цукор"), t.goods("Сіль"), t.goods("Перець"));
    receipt(&mut t, org, old, sugar, "2026-03-05");
    receipt(&mut t, org, new, salt, "2026-04-10");
    receipt(&mut t, org, other, pepper, "2026-02-10");
    let store = t.ok(
        "catalog.save",
        json!({"type": "test_store", "item": {"name": "Магазин", "data": {"warehouse": old}}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    calls.lock().unwrap().clear();
    let mut card = t.ok("catalog.get", json!({"type": "test_store", "id": store}));
    card["data"]["warehouse"] = json!(new);
    t.ok("catalog.save", json!({"type": "test_store", "item": card}));
    let mut expected = vec![sugar.to_string(), salt.to_string()];
    expected.sort();
    assert_eq!(
        replayed(&calls),
        (expected, Some(Moment::start_of(date("2026-03-05"))))
    );
}

#[test]
fn a_calculator_does_not_read_what_it_does_not_declare() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(
        &calls,
        Reads {
            info: &[],
            cards: &["item"],
            posted_cards: &[],
            tables: &[],
            document_tables: &[],
        },
    );
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let doc = t.doc_json(
        "test_receipt",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        err.message.contains("test.reader") && err.message.contains("Info:exchange_rate"),
        "{}",
        err.message
    );
}

#[test]
fn a_write_of_a_table_of_a_module_replays_the_keys_of_its_readers_from_its_day() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, DECLARED);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let (sugar, salt) = (t.goods("Цукор"), t.goods("Сіль"));
    receipt(&mut t, org, wh, sugar, "2026-03-05");
    receipt(&mut t, org, wh, salt, "2026-04-10");
    calls.lock().unwrap().clear();
    // A row of the organization from a day: the keys with movements on or after it.
    t.ok("test.note", json!({"org": org, "from": "2026-04-01"}));
    assert_eq!(
        replayed(&calls),
        (
            vec![salt.to_string()],
            Some(Moment::start_of(date("2026-04-01")))
        )
    );
    // A statement that changed no row changed no input, so nothing is replayed.
    calls.lock().unwrap().clear();
    t.ok(
        "test.note",
        json!({"org": org, "from": "2026-03-01", "nothing": true}),
    );
    assert_eq!(replayed(&calls), (vec![], None));
    // A row with no organization and no date replays every organization from the first day of its
    // books, but the days of a locked period stay: the replay starts the day after the lock date.
    calls.lock().unwrap().clear();
    t.set_lock(org, Some("2026-03-31"));
    t.ok("test.note", json!({}));
    assert_eq!(
        replayed(&calls),
        (
            vec![salt.to_string()],
            Some(Moment::start_of(date("2026-04-01")))
        )
    );
}

#[test]
fn a_calculator_does_not_read_a_table_of_a_module_it_does_not_declare() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(
        &calls,
        Reads {
            tables: &[],
            ..DECLARED
        },
    );
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    // The statement is already in the connection's cache before the calculator takes it: its tables
    // are known from its text and are not checked again.
    t.ok("test.count", json!({}));
    let doc = t.doc_json(
        "test_receipt",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        err.message.contains("test.reader") && err.message.contains("Table:pri_test_notes"),
        "{}",
        err.message
    );
}

#[test]
fn a_calculator_declares_only_input_tables_of_the_modules() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let err = builder(
        &calls,
        Reads {
            tables: &[
                "pri_core_documents",
                "drv_test_cache",
                "pri_vat_erpn_statuses",
            ],
            ..DECLARED
        },
    )
    .build_error();
    for t in ["pri_core_documents", "drv_test_cache"] {
        assert!(
            err.contains(&format!("таблиця «{t}» (Reads::tables)")),
            "{err}"
        );
    }
    // A table of a module that is not in this build: nothing in the build writes it.
    assert!(!err.contains("pri_vat_erpn_statuses"), "{err}");
    // The rows of a document: a table keyed by documents, not also read across them.
    let err = builder(&calls, {
        const BOTH: Reads = Reads {
            tables: &[MARKS.name()],
            document_tables: &[NOTES.name(), MARKS.name()],
            ..DECLARED
        };
        BOTH
    })
    .build_error();
    assert!(
        err.contains("таблиця «pri_test_notes» (Reads, рядки документа) не має ключа"),
        "{err}"
    );
    assert!(
        err.contains("таблицю «pri_test_marks» оголошено і як"),
        "{err}"
    );
}

#[test]
fn a_row_of_a_document_replays_only_the_keys_the_document_moves() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, DECLARED);
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let (sugar, salt) = (t.goods("Цукор"), t.goods("Сіль"));
    let first = t.post_doc(
        "test_receipt",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
        json!({}),
    );
    receipt(&mut t, org, wh, salt, "2026-04-10");
    calls.lock().unwrap().clear();
    // The row is a fact about the sugar receipt: it replays that receipt's key from its date, not
    // the salt key.
    t.ok("test.mark", json!({"doc": first}));
    assert_eq!(
        replayed(&calls),
        (
            vec![sugar.to_string()],
            Some(Moment::start_of(date("2026-03-05")))
        )
    );
    // A table whose key names no document is not a table of the rows of a document.
    let err = t
        .call("test.mark", json!({"doc": first, "table": "notes"}))
        .unwrap_err();
    assert!(err.message.contains("pri_test_notes"), "{}", err.message);
    // A state that no cross-document reader sees still replays the same keys of the document.
    calls.lock().unwrap().clear();
    t.ok(
        "test.mark",
        json!({"doc": first, "note": "y", "keep": true}),
    );
    assert_eq!(
        replayed(&calls),
        (
            vec![sugar.to_string()],
            Some(Moment::start_of(date("2026-03-05")))
        )
    );
}

/// A calculator that reads the rows of the documents in an aggregate (a month's adjustment
/// registrations in the share of ст. 199 ПКУ) reads them at the steps of other documents, so a row
/// of one document replays every key of the organization from its day. A state that no such reader
/// sees (`keep_own_of`, «не подано») replays none of them.
#[test]
fn a_row_of_a_document_read_across_the_documents_replays_every_key_from_its_day() {
    let calls: Calls = Arc::new(Mutex::new(Vec::new()));
    let mut t = app(&calls, {
        const ACROSS: Reads = Reads {
            tables: &[NOTES.name(), MARKS.name()],
            document_tables: &[],
            ..DECLARED
        };
        ACROSS
    });
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let (sugar, salt) = (t.goods("Цукор"), t.goods("Сіль"));
    let first = t.post_doc(
        "test_receipt",
        org,
        "2026-04-05",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
        json!({}),
    );
    receipt(&mut t, org, wh, salt, "2026-04-10");
    calls.lock().unwrap().clear();
    // The row of the sugar receipt replays the salt key too, from the day of the write.
    t.ok("test.mark", json!({"doc": first}));
    assert_eq!(
        replayed(&calls),
        (
            vec![salt.to_string(), sugar.to_string()]
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect(),
            Some(Moment::start_of(date("2026-04-05")))
        )
    );
    // A state that no cross-document reader sees replays nothing.
    calls.lock().unwrap().clear();
    t.ok(
        "test.mark",
        json!({"doc": first, "note": "y", "keep": true}),
    );
    assert_eq!(replayed(&calls), (vec![], None));
}

/// The derived table of the module `test` its calculator writes (`write_own_derived`).
const PROBE_CACHE_T: engine::storage::Table =
    engine::table! { tier: Derived, owner: test, entity: cache };
static PROBE_CACHE: engine::storage::Derived = engine::storage::Derived {
    tables: &[PROBE_CACHE_T],
    version: 1,
    title: "Кеш проби",
    kind: engine::storage::DerivedKind::Checkpoint(engine::storage::Checkpoint { check: None }),
};
/// Reads `pri_test_notes` inside the opening of its derived table, declaring nothing.
struct ProbeDerived;
impl Calculator for ProbeDerived {
    fn code(&self) -> &str {
        "test.probe"
    }
    fn watches(&self) -> &[&str] {
        &["stock"]
    }
    fn recalc(&self, tx: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        tx.write_own_derived(PROBE_CACHE_T, |own| {
            own.query_row("SELECT count(*) FROM pri_test_notes", [], |r| {
                r.get::<_, i64>(0)
            })?;
            own.execute(
                "INSERT INTO drv_test_cache (v) SELECT note FROM pri_test_notes",
                [],
            )
        })?;
        Ok(())
    }
}

#[test]
fn a_calculator_does_not_read_a_table_of_a_module_inside_its_derived_write_undeclared() {
    // Statements run through `OwnConn` must be captured too, or this read would pass.
    let mut t = TestApp::builder()
        .configure(|m| {
            const MIGRATIONS: &[Migration] = &[Migration::new(
                "test_calc_reads_probe_001",
                "CREATE TABLE pri_test_notes (org_id TEXT, note TEXT NOT NULL);
                 CREATE TABLE drv_test_cache (v TEXT);",
            )];
            m.tables({
                const TABLES: &[engine::storage::Table] = &[NOTES, PROBE_CACHE_T];
                TABLES
            });
            m.migrations(MIGRATIONS);
            m.derived(&PROBE_CACHE);
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_receipt", "Надходження", "Надходження", "test")
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse").required())
                    .field(FieldMeta::reference("item", "Номенклатура", "item").required())
                    .field(FieldMeta::qty("qty", "Кількість").required()),
                |_, doc| {
                    let h = &doc.header;
                    let mut set = MovementSet::new();
                    set.movement(
                        RegMovement::receipt("stock")
                            .dim("warehouse", h.req_id("warehouse", "")?)
                            .dim("item", h.req_id("item", "")?)
                            .dim("batch", doc.id)
                            .qty("qty", h.get_qty("qty")?),
                    );
                    Ok(set)
                },
            ));
            m.calculator(ProbeDerived);
        })
        .build();
    let org = t.org("ТОВ");
    let wh = t.warehouse("Склад");
    let sugar = t.goods("Цукор");
    let doc = t.doc_json(
        "test_receipt",
        org,
        "2026-03-05",
        json!({"warehouse": wh, "item": sugar, "qty": "1"}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        err.message.contains("test.probe") && err.message.contains("Table:pri_test_notes"),
        "{}",
        err.message
    );
}
