//! Engine extension points for modules: dirty keys of derived movements removed by the engine,
//! per-key change moments, policy invalidation, exclusions in virtual tables, optional «на
//! підставі» sources, document references in metadata, document hooks, header filters, system
//! document bodies, the `period` field kind and names of `catalog` dimensions.

use engine::testing::TestFields;
use std::sync::{Arc, Mutex};

use engine::prelude::*;
use engine::testing::{FnDocument, TestApp, amount, date};
use pretty_assertions::assert_eq;

// ---- a calculator that mirrors movements of place A into place B --------------------------

type CallLog = Arc<Mutex<Vec<(Vec<Option<String>>, Moment)>>>;

/// Watches `test_stock`: every primary movement at place `A` gets a derived copy at place `B`,
/// recorded by the same document (like the receipt side of a stock transfer). It logs the keys and
/// moments it is called with.
struct Mirror {
    log: CallLog,
}

impl Calculator for Mirror {
    fn code(&self) -> &str {
        "test_mirror"
    }

    fn watches(&self) -> &[&str] {
        &["test_stock"]
    }

    /// The accounting policy: a calculator that reads it is replayed by its change
    /// (`policy_change_recalculates_keys_from_its_date`).
    fn reads(&self) -> Reads {
        Reads {
            info: &["accounting_policy"],
            ..Reads::NOTHING
        }
    }

    fn writes(&self) -> Writes {
        Writes {
            registers: &["test_stock"],
            ..Writes::NOTHING
        }
    }

    fn recalc(&self, _: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        unreachable!("the engine calls recalc_keys")
    }

    fn recalc_keys(
        &self,
        tx: &mut DerivedTx<'_, '_>,
        org: &Id,
        keys: &[(DimKey, Moment)],
    ) -> Result<()> {
        for (key, from) in keys {
            self.log.lock().unwrap().push((key.dims.clone(), *from));
            if key.dim(0) != Some("A") {
                continue;
            }
            for m in tx.movements(
                &MovementQuery::new("test_stock", *org)
                    .filter(DimFilter::new().eq("place", "B"))
                    .source(self.code()),
            )? {
                tx.delete_movements(&m.recorder_id, Some(m.line_no))?;
            }
            for m in tx.movements(
                &MovementQuery::new("test_stock", *org)
                    .filter(DimFilter::new().eq("place", "A"))
                    .source("primary"),
            )? {
                let rec = m.recorder();
                let mv = RegMovement::receipt("test_stock")
                    .dim("place", "B")
                    .qty("qty", m.row.qty("qty")?)
                    .line(m.line_no);
                tx.insert_movement(&rec, &mv)?;
            }
        }
        Ok(())
    }
}

/// `test_move`: header `place`, `qty`, optional `earlierPlace` written one day earlier.
fn move_doc() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::new("test_move", "Рух", "Рухи", "test")
            .field(FieldMeta::string("place", "Місце").required())
            .field(FieldMeta::qty("qty", "Кількість").required())
            .field(FieldMeta::string("earlierPlace", "Місце днем раніше")),
        |ctx, doc| {
            let mut set = MovementSet::new();
            let qty = doc.header.get_qty("qty")?;
            set.movement(
                RegMovement::receipt("test_stock")
                    .dim("place", doc.header.get_str("place").unwrap())
                    .qty("qty", qty),
            );
            let earlier = doc.header.get_str("earlierPlace").unwrap();
            if !earlier.is_empty() {
                let day_before = ctx.date().pred_opt().expect("valid date");
                set.movement(
                    RegMovement::receipt("test_stock")
                        .dim("place", earlier)
                        .qty("qty", qty)
                        .at(Moment::new(day_before, 1)),
                );
            }
            Ok(set)
        },
    )
}

fn mirror_app() -> (TestApp, CallLog) {
    let log: CallLog = Arc::new(Mutex::new(Vec::new()));
    let calc_log = log.clone();
    let t = TestApp::builder()
        .configure(move |m| {
            m.register(
                RegisterDef::balance("test_stock", "Тестові залишки")
                    .dim("place", "Місце", None)
                    .resource("qty", "Кількість", ResourceKind::Qty),
            );
            m.document(move_doc());
            m.calculator(Mirror {
                log: calc_log.clone(),
            });
        })
        .build();
    (t, log)
}

fn place_qty(t: &TestApp, org: Id, place: &str) -> Qty {
    t.read(|ctx| {
        ctx.balance_total(
            "test_stock",
            &org,
            MomentBound::end_of_day(date("2026-12-31")),
            &DimFilter::new().eq("place", place),
        )?
        .qty("qty")
    })
}

fn logged_places(log: &CallLog) -> Vec<String> {
    let mut v: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .map(|(dims, _)| dims[0].clone().unwrap_or_default())
        .collect();
    v.sort();
    v.dedup();
    v
}

#[test]
fn derived_movements_removed_by_the_engine_reach_their_calculator() {
    let (mut t, log) = mirror_app();
    let org = t.org("ТОВ «Дзеркало»");
    let id = t.post_doc(
        "test_move",
        org,
        "2026-03-10",
        json!({"place": "A", "qty": "5"}),
        json!({}),
    );
    assert_eq!(place_qty(&t, org, "B"), Qty::from_int(5));
    // The calculator's own insert at B did not call it again for B.
    assert_eq!(logged_places(&log), vec!["A".to_string()]);

    log.lock().unwrap().clear();
    t.ok("doc.unpost", json!({"id": id}));
    // The engine removed the derived movement at B: the calculator hears about B as well.
    assert_eq!(logged_places(&log), vec!["A".to_string(), "B".to_string()]);
    assert_eq!(place_qty(&t, org, "B"), Qty::ZERO);
}

#[test]
fn every_dirty_key_comes_with_its_own_earliest_moment() {
    let (mut t, log) = mirror_app();
    let org = t.org("ТОВ «Моменти»");
    let id = t.post_doc(
        "test_move",
        org,
        "2026-03-10",
        json!({"place": "A", "qty": "1", "earlierPlace": "C"}),
        json!({}),
    );
    let seq = t.doc(id).seq;
    let calls = log.lock().unwrap().clone();
    let moment_of = |place: &str| {
        calls
            .iter()
            .find(|(d, _)| d[0].as_deref() == Some(place))
            .map(|(_, m)| *m)
    };
    assert_eq!(moment_of("A"), Some(Moment::new(date("2026-03-10"), seq)));
    assert_eq!(moment_of("C"), Some(Moment::new(date("2026-03-09"), 1)));
}

#[test]
fn policy_change_recalculates_keys_from_its_date() {
    let (mut t, log) = mirror_app();
    let org = t.org("ТОВ «Політика»");
    t.post_doc(
        "test_move",
        org,
        "2026-03-10",
        json!({"place": "A", "qty": "2"}),
        json!({}),
    );
    log.lock().unwrap().clear();
    // Changes an option, because an edition that the accounting reads the same from replays nothing
    // at all (`calc_reads`).
    let mut average = AccountingPolicy::default();
    average.inventory_method = InventoryMethod::Average;
    // No movements on or after 1 April: nothing to recalculate.
    t.set_policy(org, "2026-04-01", &average);
    assert!(log.lock().unwrap().is_empty());

    t.set_policy(org, "2026-03-01", &average);
    let calls = log.lock().unwrap().clone();
    let start = Moment::start_of(date("2026-03-01"));
    assert!(
        calls.contains(&(vec![Some("A".into())], start)),
        "{calls:?}"
    );
    assert!(
        calls.contains(&(vec![Some("B".into())], start)),
        "{calls:?}"
    );
    assert_eq!(place_qty(&t, org, "B"), Qty::from_int(2));
}

// ---- exclusions in virtual tables -------------------------------------------------------------

#[test]
fn balances_and_entries_can_leave_out_a_recorder_or_a_source() {
    let (mut t, _) = mirror_app();
    let org = t.org("ТОВ «Виключення»");
    let first = t.post_doc(
        "test_move",
        org,
        "2026-03-10",
        json!({"place": "A", "qty": "5"}),
        json!({}),
    );
    t.post_doc(
        "test_move",
        org,
        "2026-03-11",
        json!({"place": "A", "qty": "3"}),
        json!({}),
    );
    let at = MomentBound::end_of_day(date("2026-03-31"));
    let all = DimFilter::new();
    t.read(|ctx| {
        // Total: A 5 + 3, B mirrored 5 + 3 = 16.
        let total = ctx.balance_total("test_stock", &org, at, &all)?;
        assert_eq!(total.qty("qty")?, Qty::from_int(16));
        // Without the mirror: 8.
        let primary = ctx.balance_total_excluding(
            "test_stock",
            &org,
            at,
            &all,
            &Exclude::sources(&["test_mirror"]),
        )?;
        assert_eq!(primary.qty("qty")?, Qty::from_int(8));
        // Without the first document (both its sources): 3 + 3 = 6.
        let rows = ctx.balance_excluding(
            "test_stock",
            &org,
            at,
            &all,
            &["place"],
            &Exclude::recorder(first),
        )?;
        let qty: Vec<(String, Qty)> = rows
            .iter()
            .map(|r| (r.dim("place").unwrap().to_string(), r.qty("qty").unwrap()))
            .collect();
        assert_eq!(
            qty,
            vec![
                ("A".to_string(), Qty::from_int(3)),
                ("B".to_string(), Qty::from_int(3))
            ]
        );
        // Both together: only the second document's primary movement.
        let both = ctx.balance_total_excluding(
            "test_stock",
            &org,
            at,
            &all,
            &Exclude::recorder(first).and_source("test_mirror"),
        )?;
        assert_eq!(both.qty("qty")?, Qty::from_int(3));
        let turn = ctx.turnovers_excluding(
            "test_stock",
            &org,
            date("2026-03-01"),
            date("2026-03-31"),
            &all,
            &[],
            Periodicity::None,
            &Exclude::sources(&["primary"]),
        )?;
        assert_eq!(turn[0].net_qty("qty")?, Qty::from_int(8));
        let moves = ctx.movements(
            &MovementQuery::new("test_stock", org)
                .exclude_recorder(first)
                .exclude_source("primary"),
        )?;
        assert_eq!(moves.len(), 1);
        assert_eq!(moves[0].source, "test_mirror");
        Ok(())
    });
}

#[test]
fn account_queries_can_leave_out_sources_and_entries_filter_by_source() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Джерела»");
    let manual = t.manual(org, "2026-03-05", &[("92", "631", "100.00")]);
    // A closing-like step writes its own entry on behalf of the same recorder.
    t.write(|ctx| {
        let doc = ctx.document(&manual)?;
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("92", "131", amount("40.00")));
        engine::testing::raw(ctx).replace_movements(
            &engine::testing::recorder(engine::typed::AnyDocRef(doc.id), org, doc.moment()),
            "test_step",
            set,
        )
    });
    let at = MomentBound::end_of_day(date("2026-03-31"));
    t.read(|ctx| {
        // 100.00 + 40.00 = 140.00 on 92; without the step's own entry — 100.00.
        assert_eq!(
            ctx.account_net(&org, &AccountQuery::new("92"), at)?,
            amount("140.00")
        );
        assert_eq!(
            ctx.account_net(
                &org,
                &AccountQuery::new("92").exclude_source("test_step"),
                at
            )?,
            amount("100.00")
        );
        let step_entries = ctx.gl_entries(&EntryQuery {
            org: Some(org),
            source: Some("test_step".into()),
            ..Default::default()
        })?;
        assert_eq!(step_entries.len(), 1);
        assert_eq!(step_entries[0].entry.cr, "131");
        Ok(())
    });
}

// ---- metadata: optional basedOn, document references, period kind --------------------------

fn plain(code: &str) -> FnDocument {
    FnDocument::new(DocumentTypeMeta::new(code, code, code, "test"), |_, _| {
        Ok(MovementSet::new())
    })
}

#[test]
fn optional_based_on_keeps_registered_sources_only() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(plain("test_source"));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_target", "Ціль", "Цілі", "test")
                    .based_on(&["test_source"])
                    .based_on_optional(&["test_source", "missing_module_doc"])
                    // The side: a test type whose base document only fills the draft.
                    .base_side_none("test type: the base only fills the draft")
                    .base_date(BaseDate::may_precede(
                        "test type: the base only fills the draft",
                    ))
                    .field(
                        FieldMeta::document_ref("source", "Підстава", "test_source")
                            .link(engine::links::LinkKind::BasedOn),
                    )
                    .field(
                        FieldMeta::reference("anyDoc", "Будь-який документ", "document")
                            .link(engine::links::LinkKind::Mentions),
                    )
                    .field(FieldMeta::reference("cp", "Контрагент", "counterparty"))
                    .field(FieldMeta::period("month", "Місяць")),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let metas = t.ok("meta.documentTypes", json!({}));
    let target = metas
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "test_target")
        .unwrap()
        .clone();
    // Duplicates are not repeated; unregistered optional sources disappear.
    assert_eq!(target["basedOn"], json!(["test_source"]));
    assert!(target.get("basedOnOptional").is_none());
    let field = |name: &str| {
        target["fields"]
            .as_array()
            .unwrap()
            .iter()
            .find(|f| f["name"] == name)
            .unwrap()
            .clone()
    };
    assert_eq!(field("source")["refKind"], "DOCUMENT");
    assert_eq!(field("anyDoc")["refKind"], "DOCUMENT");
    assert!(field("cp").get("refKind").is_none());
    assert_eq!(field("month")["kind"], "PERIOD");
}

#[test]
fn ref_kind_is_inferred_for_references_to_document_types() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(plain("test_sale_doc"));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_return_doc", "Повернення", "Повернення", "test")
                    .field(
                        FieldMeta::reference("sale", "Реалізація", "test_sale_doc")
                            .link(engine::links::LinkKind::Returns),
                    )
                    .table(TableMeta::new(
                        "rows",
                        "Рядки",
                        vec![FieldMeta::reference("item", "Номенклатура", "item")],
                    )),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let metas = t.ok("meta.documentTypes", json!({}));
    let ret = metas
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["code"] == "test_return_doc")
        .unwrap()
        .clone();
    assert_eq!(ret["fields"][0]["refKind"], "DOCUMENT");
    assert!(ret["tables"][0]["fields"][0].get("refKind").is_none());
}

#[test]
fn subconto_kind_choice_lists_registered_kinds_and_links_the_value() {
    let mut t = TestApp::builder()
        .configure_core(|m| {
            m.subconto_kind(
                "test_kind",
                "Тестовий вид",
                Some("item"),
                engine::app::SubcontoMode::BalanceAndTurnover,
            );
        })
        .build();
    let reports = t.ok("meta.reports", json!({}));
    let analysis = reports
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["code"] == "subconto_analysis")
        .unwrap()
        .clone();
    let param = |name: &str| {
        analysis["params"]
            .as_array()
            .unwrap()
            .iter()
            .find(|p| p["name"] == name)
            .unwrap()
            .clone()
    };
    let kind = param("kind");
    assert_eq!(kind["kind"], "ENUM");
    assert_eq!(kind["required"], true);
    let values = kind["enumValues"].as_array().unwrap();
    assert!(values.contains(&json!({"value": "counterparty", "label": "Контрагенти"})));
    assert!(values.contains(&json!({"value": "test_kind", "label": "Тестовий вид"})));
    let codes: Vec<&str> = values
        .iter()
        .map(|v| v["value"].as_str().unwrap())
        .collect();
    let kinds = t.ok("meta.subcontoKinds", json!({}));
    let mut registered: Vec<&str> = kinds
        .as_array()
        .unwrap()
        .iter()
        .map(|k| k["code"].as_str().unwrap())
        .collect();
    // «Вид аналітики» lists the analytic types of R: the registered kinds, then the base type
    // «Об'єкт витрат»; the test application declares no types of its own.
    registered.push("cost_object");
    assert_eq!(codes, registered);
    let value = param("value");
    assert_eq!(value["kind"], "REF");
    assert_eq!(value["refTypeOf"], "kind");
    assert!(value.get("refType").is_none());
    assert!(value.get("subcontoKinds").is_none());
}

#[test]
fn period_fields_are_validated() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_monthly", "Місячний", "Місячні", "test")
                    .field(FieldMeta::period("period", "Місяць").required()),
                |_, _| Ok(MovementSet::new()),
            ));
        })
        .build();
    let org = t.org("ТОВ «Місяць»");
    let bad = t.doc_json(
        "test_monthly",
        org,
        "2026-03-10",
        json!({"period": "2026-13"}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": bad}));
    assert_eq!(err.code, 1001);
    assert_eq!(err.data["messages"][0]["field"], "period");
    assert!(
        err.data["messages"][0]["message"]
            .as_str()
            .unwrap()
            .contains("РРРР-ММ")
    );
    let good = t.doc_json(
        "test_monthly",
        org,
        "2026-03-10",
        json!({"period": "2026-03"}),
        json!({}),
    );
    let saved = t.save_doc(good, true);
    assert_eq!(saved["header"]["period"], "2026-03");
}

// ---- document hooks -----------------------------------------------------------------------

/// `test_frozen`: `frozen = true` forbids unposting and deletion; `importKey` is not copied;
/// `extra` shows the length of the note.
struct Frozen;

impl DocumentType for Frozen {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::new("test_frozen", "Заморожений", "Заморожені", "test")
            .field(FieldMeta::boolean("frozen", "Заморожено").key())
            .field(FieldMeta::string("importKey", "Ключ імпорту").key())
            .field(FieldMeta::string("note", "Примітка"))
    }

    /// A stub: its entries on 312 / 631 imitate another module's document without the register.
    fn skips_invariants(&self) -> bool {
        true
    }

    fn on_copy(
        &self,
        _: &dyn engine::InteractiveReads,
        doc: &mut Document,
        source: &Document,
    ) -> Result<()> {
        assert_eq!(
            doc.header.get_str("note").unwrap(),
            source.header.get_str("note").unwrap()
        );
        doc.header.remove("importKey");
        Ok(())
    }

    fn check(
        &self,
        _: &dyn engine::BoundedReads,
        doc: &Document,
        phase: engine::document::Phase,
        _: &mut DocChecks,
    ) -> Result<()> {
        if phase != engine::document::Phase::Withdraw {
            return Ok(());
        }
        if doc.header.get_bool("frozen").unwrap() {
            return Err(Error::business(
                "Документ зареєстровано: змінюйте його розрахунком коригування",
            ));
        }
        Ok(())
    }

    fn extra_json(&self, _: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Value>> {
        Ok(Some(
            json!({"noteLength": doc.header.get_str("note").unwrap().chars().count()}),
        ))
    }

    fn post(&self, _: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("92", "631", Amount::from_int(1)).content(doc.number.clone()));
        Ok(set)
    }
}

fn frozen_app() -> TestApp {
    TestApp::builder()
        .configure(|m| {
            m.document(Frozen);
        })
        .build()
}

#[test]
fn before_unpost_can_forbid_unposting_and_deletion() {
    let mut t = frozen_app();
    let org = t.org("ТОВ «Хуки»");
    let id = t.post_doc(
        "test_frozen",
        org,
        "2026-03-10",
        json!({"frozen": true}),
        json!({}),
    );
    let err = t.err("doc.unpost", json!({"id": id}));
    assert_eq!(err.code, 1006);
    let err = t.err("doc.markDeleted", json!({"id": id, "mark": true}));
    assert_eq!(err.code, 1006);
    assert!(t.doc(id).is_posted());
    assert_eq!(t.entries(id).len(), 1);

    let free = t.post_doc(
        "test_frozen",
        org,
        "2026-03-11",
        json!({"frozen": false}),
        json!({}),
    );
    let doc = t.ok("doc.unpost", json!({"id": free}));
    assert_eq!(doc["status"], "DRAFT");
    let doc = t.ok("doc.markDeleted", json!({"id": free, "mark": true}));
    assert_eq!(doc["deletionMark"], true);
}

#[test]
fn copy_hook_and_extra_data() {
    let mut t = frozen_app();
    let org = t.org("ТОВ «Копія»");
    let doc = t.doc_json(
        "test_frozen",
        org,
        "2026-03-10",
        json!({"importKey": "row-17", "note": "Оплата"}),
        json!({}),
    );
    let saved = t.save_doc(doc, false);
    // "Оплата" has 6 characters.
    assert_eq!(saved["extra"], json!({"noteLength": 6}));
    let id = saved["id"].as_str().unwrap().to_string();
    let got = t.ok("doc.get", json!({"id": id}));
    assert_eq!(got["extra"]["noteLength"], 6);

    // `extra` sent back by the client is not stored.
    let mut edited = got.clone();
    edited["extra"] = json!({"noteLength": 999});
    edited["header"]["note"] = json!("Інше");
    let resaved = t.save_doc(edited, false);
    assert_eq!(resaved["extra"], json!({"noteLength": 4}));
    let stored: String = t
        .conn
        .query_row(
            "SELECT body FROM pri_core_documents WHERE id = ?1",
            [&id],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!stored.contains("999"));

    let copy = t.ok("doc.copy", json!({"id": id}));
    assert_eq!(copy["header"]["note"], "Інше");
    assert!(copy["header"].get("importKey").is_none());
    assert_eq!(copy["header"].get("importKey"), None);
}

// ---- header filter ---------------------------------------------------------------------------

#[test]
fn doc_list_filters_by_the_keys_of_the_header() {
    let mut t = frozen_app();
    let org = t.org("ТОВ «Фільтр»");
    for (key, frozen) in [("a", true), ("b", false), ("a", false)] {
        let d = t.doc_json(
            "test_frozen",
            org,
            "2026-03-10",
            json!({"importKey": key, "frozen": frozen}),
            json!({}),
        );
        t.save_doc(d, false);
    }
    let count = |t: &mut TestApp, filter: Value| {
        t.ok(
            "doc.list",
            json!({"org": org, "types": ["test_frozen"], "where": filter}),
        )["total"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(count(&mut t, json!({"importKey": {"eq": "a"}})), 2);
    assert_eq!(
        count(
            &mut t,
            json!({"importKey": {"eq": "a"}, "frozen": {"eq": true}})
        ),
        1
    );
    assert_eq!(count(&mut t, json!({"frozen": {"eq": false}})), 2);
    assert_eq!(count(&mut t, json!({"importKey": {"in": ["a", "b"]}})), 3);
    assert_eq!(count(&mut t, json!({"importKey": {"notIn": ["a"]}})), 1);
    assert_eq!(count(&mut t, json!({"importKey": {"blank": true}})), 0);
    assert_eq!(count(&mut t, json!({"importKey": {"eq": "c"}})), 0);
    // A field that is not a search key is rejected, because the bodies would have to be read.
    let err = t.err(
        "doc.list",
        json!({"org": org, "types": ["test_frozen"], "where": {"note": {"blank": true}}}),
    );
    assert_eq!(err.code, 1001);
    let text = format!("{} {}", err.message, err.data);
    assert!(text.contains("не індексоване"), "{text}");
    let err = t.err(
        "doc.list",
        json!({"org": org, "where": {"x') OR 1=1 --": {"eq": "a"}}}),
    );
    assert_eq!(err.code, 1001);
    let err = t.err(
        "doc.list",
        json!({"org": org, "where": {"importKey": {"eq": [1]}}}),
    );
    assert_eq!(err.code, 1001);
    let err = t.err(
        "doc.list",
        json!({"org": org, "where": {"importKey": {"eq": "a", "in": ["b"]}}}),
    );
    assert_eq!(err.code, 1001);
    // The same filter from Rust.
    let n = t.read(|ctx| {
        let f = DocFilter {
            org: Some(org),
            where_: vec![engine::typed::KeyFilter::named(
                "importKey",
                engine::typed::KeyCond::Eq(json!("b")),
            )],
            ..Default::default()
        };
        Ok(ctx.documents_page(&f)?.total)
    });
    assert_eq!(n, engine::usecase::Total::Exact(1));
}

// ---- system document body ---------------------------------------------------------------------

#[test]
fn system_document_body_is_updated_without_reposting() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_closing", "Закриття", "Закриття", "test")
                    .system()
                    .field(FieldMeta::string("period", "Період"))
                    .table(TableMeta::new(
                        "steps",
                        "Кроки",
                        vec![
                            FieldMeta::string("code", "Код"),
                            FieldMeta::int("movements", "Рухи"),
                        ],
                    )),
                |_, _| Ok(MovementSet::new()),
            ));
            m.document(plain("test_user_doc"));
        })
        .build();
    let org = t.org("ТОВ «Закриття»");
    let id = t.write(|ctx| {
        let mut d = Document::new("test_closing", org, date("2026-03-31"));
        d.header.put("period", "2026-03");
        let d = ctx.save_document(d, true)?;
        let mut set = MovementSet::new();
        set.entry(GlEntry::new("92", "131", amount("25.00")));
        engine::testing::raw(ctx).replace_movements(
            &engine::testing::recorder(engine::typed::AnyDocRef(d.id), org, d.moment()),
            "test_step",
            set,
        )?;
        Ok(d.id)
    });
    let version = t.doc(id).version;
    t.write(|ctx| {
        let mut row = Row::new();
        row.put("code", "test_step");
        row.put("movements", 1);
        let mut tables = indexmap::IndexMap::new();
        tables.insert("steps".to_string(), vec![row]);
        let mut header = Row::new();
        header.put("period", "2026-03");
        engine::testing::raw(ctx).update_system_document_body(&id, header, tables, Row::new())?;
        Ok(())
    });
    let doc = t.doc(id);
    assert_eq!(doc.version, version + 1);
    assert_eq!(doc.rows("steps")[0].get_str("code").unwrap(), "test_step");
    assert!(doc.is_posted());
    // The step's entry is still there.
    assert_eq!(
        t.entry_triples(id),
        vec![("92".to_string(), "131".to_string(), amount("25.00"))]
    );
    let versions = t.ok("doc.version.list", json!({"id": id}));
    assert_eq!(
        versions.as_array().unwrap().last().unwrap()["action"],
        "SAVE"
    );

    // Not for user documents.
    let user = t.write(|ctx| {
        let d = ctx.save_document(
            Document::new("test_user_doc", org, date("2026-03-10")),
            false,
        )?;
        Ok(d.id)
    });
    let err = t
        .try_write(|ctx| {
            engine::testing::raw(ctx).update_system_document_body(
                &user,
                Row::new(),
                Default::default(),
                Row::new(),
            )
        })
        .unwrap_err();
    assert_eq!(err.code(), 1006);
}

// ---- names of `catalog` dimensions -----------------------------------------------------------

#[test]
fn shortage_messages_name_cash_accounts() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.catalog(CatalogTypeMeta::new("test_desk", "Каса", "Каси"));
            m.document(FnDocument::new(
                DocumentTypeMeta::new("test_spend", "Видача", "Видачі", "test")
                    .field(FieldMeta::reference("desk", "Каса", "test_desk").required()),
                |_, doc| {
                    let mut set = MovementSet::new();
                    set.movement(
                        RegMovement::expense("cash")
                            .dim("kind", "CASH")
                            .dim("account", doc.header.req_id("desk", "Каса")?)
                            .dim("currency", "UAH")
                            .amount("amount", amount("10.00"))
                            .amount("curAmount", amount("10.00")),
                    );
                    Ok(set)
                },
            ));
        })
        .build();
    let org = t.org("ТОВ «Каса»");
    let desk = t.catalog("test_desk", "Головна каса", json!({}));
    let doc = t.doc_json(
        "test_spend",
        org,
        "2026-03-10",
        json!({"desk": desk}),
        json!({}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1003);
    let key = err.data["shortages"][0]["key"].as_str().unwrap();
    assert!(key.contains("Головна каса"), "{key}");
}

// ---- validation messages when posting --------------------------------------------------------

#[test]
fn posting_reports_generic_and_type_errors_together_in_document_order() {
    let mut t = TestApp::builder()
        .configure(|m| {
            m.document(
                FnDocument::new(
                    DocumentTypeMeta::new("test_checked", "Перевірка", "Перевірки", "test")
                        .field(FieldMeta::string("title", "Назва").required())
                        .field(FieldMeta::amount("limit", "Ліміт"))
                        .table(TableMeta::new(
                            "rows",
                            "Рядки",
                            vec![
                                FieldMeta::qty("qty", "Кількість"),
                                FieldMeta::period("month", "Місяць"),
                            ],
                        )),
                    |_, _| Ok(MovementSet::new()),
                )
                .with_validate(|_, doc| {
                    let mut errors = vec![FieldError::new("limit", "Ліміт має бути додатним")];
                    for (i, r) in doc.rows("rows").iter().enumerate() {
                        if r.get_str("month").unwrap().is_empty()
                            || r.get_str("month").unwrap() == "bad"
                        {
                            errors.push(FieldError::new(
                                format!("rows[{i}].month"),
                                "Рядок: місяць не заповнено",
                            ));
                        }
                        if r.get_qty("qty").map(|q| !q.is_positive()).unwrap_or(true) {
                            errors.push(FieldError::new(
                                format!("rows[{i}].qty"),
                                "Рядок: кількість має бути більшою за нуль",
                            ));
                        }
                    }
                    Error::check(errors)
                }),
            );
        })
        .build();
    let org = t.org("ТОВ «Перевірка»");
    let doc = t.doc_json(
        "test_checked",
        org,
        "2026-03-10",
        json!({"limit": "0"}),
        json!({"rows": [{"qty": "0", "month": "2026-03"}, {"qty": "1", "month": "bad"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc, "post": true}));
    assert_eq!(err.code, 1001);
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    // Header first (generic «title» then the type's «limit»), then rows in order; the malformed
    // month of row 2 is reported once, by the generic check.
    assert_eq!(
        fields,
        vec!["title", "limit", "rows[0].qty", "rows[1].month"]
    );
    let month = &err.data["messages"][3]["message"];
    assert!(month.as_str().unwrap().contains("РРРР-ММ"), "{month}");
    // Without posting only the format is checked.
    let doc = t.doc_json(
        "test_checked",
        org,
        "2026-03-10",
        json!({"limit": "0"}),
        json!({"rows": [{"qty": "0", "month": "bad"}]}),
    );
    let err = t.err("doc.save", json!({"doc": doc}));
    let fields: Vec<&str> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["field"].as_str().unwrap())
        .collect();
    assert_eq!(fields, vec!["rows[0].month"]);
}

// ---- RPC of another module from read-only code (closing №3 of the print phase) -------------

#[test]
fn call_read_runs_an_rpc_in_a_dry_run() {
    let mut t = TestApp::builder()
        .configure_core(|m| {
            // A handler that writes (a catalog item) and answers with the number of items.
            m.rpc(
                "test.countAfterSave",
                "test",
                engine::usecase::Access::Public,
                |ctx, params| {
                    ctx.save_catalog_item(
                        "counterparty",
                        CatalogItemInput {
                            name: params["name"].as_str().map(str::to_string),
                            ..Default::default()
                        },
                    )?;
                    let (items, total) = ctx.catalog_list(&engine::CatalogFilter {
                        catalog_type: "counterparty".into(),
                        ..Default::default()
                    })?;
                    Ok(json!({"total": total, "first": items[0].name}))
                },
            );
        })
        .build();
    t.counterparty("ТОВ «Альфа»");
    let v = t.read(|ctx| {
        engine::testing::call_read(ctx, "test.countAfterSave", json!({"name": "ТОВ «Бета»"}))
    });
    assert_eq!(v, Some(json!({"total": 2, "first": "ТОВ «Альфа»"})));
    // The handler's write is rolled back.
    let list = t.ok("catalog.list", json!({"type": "counterparty"}));
    assert_eq!(list["total"], 1);
    // A method no module registered.
    assert_eq!(
        t.read(|ctx| engine::testing::call_read(ctx, "t.none", json!({}))),
        None
    );
    // Errors of the handler are returned.
    let err =
        t.read(|ctx| {
            Ok(engine::testing::call_read(
                ctx,
                "catalog.get",
                json!({"type": "nope", "id": Id::new()}),
            )
            .unwrap_err())
        });
    // An unknown catalog type is an error of the field `type` (api-gaps п. 3).
    assert_eq!(err.code(), 1001);
}
