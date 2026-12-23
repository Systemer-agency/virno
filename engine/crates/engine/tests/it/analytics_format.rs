//! The format of the analytics R in the books: the rules of the write and of the database check,
//! and the two fingerprints of the closing. The regulated one stays the same while only the
//! analytics changes (the sets of dimensions, a line split by dimensions), the full one does not;
//! the cost object and a regulated analytic type are regulated; new but empty things change
//! neither.

use engine::testing::TestApp;
use engine::typed::BookColumns;
use kernel::{Id, Period};
use serde_json::json;

fn date(s: &str) -> chrono::NaiveDate {
    s.parse().unwrap()
}

/// Runs raw SQL bypassing the write API. Only the writer records change marks (there is no mark
/// trigger), so a statement over the entries of the ledger is followed by the mark that the writer
/// of the books would set: the change counter of every organization with entries is raised, and the
/// class `Entries` is marked from the start (the remembered verdicts of the closed months are
/// judged again, `platform::verdict`).
fn raw(t: &TestApp, sql: &str, params: impl rusqlite::Params) -> usize {
    engine::testing::unguarded(|| {
        let n = t.conn.execute(sql, params)?;
        if sql.contains("led_core_gl_entries") {
            t.conn.execute_batch(
                "INSERT INTO sys_core_change_seq(org_id, seq)
                 SELECT DISTINCT org_id, 1 FROM led_core_gl_entries WHERE true
                 ON CONFLICT(org_id) DO UPDATE SET seq = seq + 1;
                 INSERT INTO drv_core_change_marks(org_id, class, period, seq)
                 SELECT org_id, 'Entries', '0000-00', seq FROM sys_core_change_seq
                  WHERE org_id IN (SELECT org_id FROM led_core_gl_entries)
                 ON CONFLICT(org_id, class, period) DO UPDATE SET seq = excluded.seq;",
            )?;
        }
        Ok::<_, rusqlite::Error>(n)
    })
    .unwrap()
}

/// The codes of the findings `integrity.start` reports for `org` (violations and findings).
fn found(t: &mut TestApp, org: Id) -> Vec<String> {
    let r = t.ok("integrity.start", json!({"org": org}));
    ["violations", "findings"]
        .iter()
        .flat_map(|k| r[*k].as_array().cloned().unwrap_or_default())
        .map(|f| f["code"].as_str().unwrap_or_default().to_string())
        .collect()
}

/// The information register `rates` of the tests (an organization's).
fn declare_rates(m: &mut engine::ModuleBuilder<'_>) {
    m.register(
        engine::InfoRegisterDef::new(
            "test_rates",
            "Ставки (тест)",
            engine::Overlap::Exclusive,
            engine::typed::DataClass::ClosingInput,
        )
        .org_scoped()
        .value(engine::FieldMeta::string("rate", "Ставка")),
    );
}

/// `engine.ledger_json_integers`: a fraction in the value of a record is a defect of the program
/// (the canonical line refuses it); the decimal as a string is written.
#[test]
fn a_fraction_in_the_json_of_the_books_is_a_defect() {
    let mut t = TestApp::builder().configure(declare_rates).build();
    let org = t.org("ТОВ «Ставки»");
    let write = |t: &mut TestApp, value: serde_json::Value| {
        t.try_write(|ctx| {
            ctx.set_info(
                "test_rates",
                Some(&org),
                date("2026-01-01"),
                &[],
                value,
                None,
            )
        })
    };
    let err = write(&mut t, json!({"rate": 1.5})).unwrap_err();
    assert!(
        err.to_string().contains("engine.ledger_json_integers")
            || err.to_string().contains("лише цілі"),
        "{err}"
    );
    write(&mut t, json!({"rate": "1.5"})).unwrap();
    write(&mut t, json!({"rate": "2", "n": 7})).unwrap();
}

/// `engine.analytics_register_org`: a record of an analytics register without an organization is
/// rejected (1001), because it would enter the fingerprint of every organization.
#[test]
fn a_record_of_the_analytics_without_an_organization_is_refused() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Аналітика»");
    for register in [
        "analytics_rules",
        "analytics_derived",
        "cost_object_estimates",
        "cost_object_prices",
        "cost_object_revenue_methods",
    ] {
        let err = t
            .try_write(|ctx| {
                ctx.set_info(
                    register,
                    None,
                    date("2026-01-01"),
                    &["x"],
                    json!({"a": "1"}),
                    None,
                )
            })
            .unwrap_err();
        assert!(
            err.to_string().contains("ведеться за організацією"),
            "{register}: {err}"
        );
        t.write(|ctx| {
            ctx.set_info(
                register,
                Some(&org),
                date("2026-01-01"),
                &["x"],
                json!({"a": "1"}),
                None,
            )
        });
    }
}

/// `engine.dim_set_key_matches`: the database check finds a set whose key is not the hash of its
/// pairs; a set written by the core is not found.
#[test]
fn a_set_whose_key_is_not_its_hash_is_found() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Набори»");
    let key = engine::testing::store_dim_set(&t.conn, &[("division", org)])
        .unwrap()
        .unwrap();
    assert!(
        !found(&mut t, org)
            .iter()
            .any(|c| c == "engine.dim_set_key_matches")
    );
    raw(
        &t,
        "INSERT INTO led_core_dim_sets(set_key, pair_count) VALUES ('00000000000000000000000000000000', 1)",
        [],
    );
    raw(
        &t,
        "INSERT INTO led_core_dim_set_items(set_key, type, value) VALUES ('00000000000000000000000000000000', 'division', ?1)",
        [org],
    );
    let codes = found(&mut t, org);
    assert_eq!(
        codes
            .iter()
            .filter(|c| *c == "engine.dim_set_key_matches")
            .count(),
        1,
        "{codes:?} ({key})"
    );
    // A stored set is append-only.
    let err = engine::testing::unguarded(|| {
        t.conn
            .execute("DELETE FROM led_core_dim_sets WHERE set_key = ?1", [&key])
    })
    .unwrap_err();
    assert!(err.to_string().contains("Набір вимірів не можна"), "{err}");
}

/// `engine.dims_only_on_dimension_accounts` in the database check: a set on a settlement account
/// (361) written bypassing the write API is found; one on 92 is not.
#[test]
fn a_set_on_a_settlement_account_is_found_in_the_base() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Розрахунки»");
    t.manual(org, "2026-01-15", &[("92", "631", "100")]);
    let key = engine::testing::store_dim_set(&t.conn, &[("division", org)])
        .unwrap()
        .unwrap();
    raw(&t, "UPDATE led_core_gl_entries SET dr_dims = ?1", [&key]);
    assert!(
        !found(&mut t, org)
            .iter()
            .any(|c| c == "engine.dims_only_on_dimension_accounts")
    );
    raw(
        &t,
        "UPDATE led_core_gl_entries SET dr_dims = NULL, cr_dims = ?1",
        [&key],
    );
    assert!(
        found(&mut t, org)
            .iter()
            .any(|c| c == "engine.dims_only_on_dimension_accounts")
    );
}

/// `engine.analytics_ceiling` in the database check: a cost object on 92 written bypassing the
/// write API is found.
#[test]
fn a_cost_object_outside_the_ceiling_is_found_in_the_base() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Стеля»");
    t.manual(org, "2026-01-15", &[("92", "631", "100")]);
    assert!(
        !found(&mut t, org)
            .iter()
            .any(|c| c == "engine.analytics_ceiling")
    );
    raw(&t, "UPDATE led_core_gl_entries SET dr_carrier = ?1", [org]);
    assert!(
        found(&mut t, org)
            .iter()
            .any(|c| c == "engine.analytics_ceiling")
    );
}

// ---- the two fingerprints ---------------------------------------------------------------------

/// What the closing kept of January: the regulated and the full fingerprint.
fn kept(t: &TestApp, org: Id) -> (String, String, String, String) {
    t.conn
        .query_row(
            "SELECT fingerprint, analytics_fingerprint, norms, versions FROM pri_core_closing_periods
              WHERE org_id = ?1 AND period = '2026-01'",
            [org],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
        )
        .unwrap()
}

/// The staleness of January relative to what its closing kept.
fn staleness(t: &TestApp, org: Id) -> engine::closing::Staleness {
    let (fingerprint, analytics, norms, versions) = kept(t, org);
    t.read(|ctx| {
        engine::closing::staleness(
            ctx,
            &org,
            &engine::closing::KeptClosing {
                period: "2026-01".parse::<Period>().unwrap(),
                fingerprint: &fingerprint,
                analytics: &analytics,
                norms: &norms,
                versions: &versions,
            },
        )
    })
}

/// A month with Дт 92 Кт 631 1 000,00 and Дт 23 Кт 631 500,00, closed.
fn closed_month() -> (TestApp, Id) {
    closed_month_of(TestApp::builder().today(date("2026-02-20")).build())
}

/// [`closed_month`] of an application `t`.
fn closed_month_of(mut t: TestApp) -> (TestApp, Id) {
    let org = t.org("ТОВ «Відбитки»");
    t.manual(
        org,
        "2026-01-15",
        &[("92", "631", "1000"), ("23", "631", "500")],
    );
    let r = t.close_month(json!({"org": org, "period": "2026-01", "lock": false}));
    assert_eq!(r["closed"], true, "{r:#}");
    assert!(staleness(&t, org).is_current());
    (t, org)
}

/// The columns of a GL entry but the rowid, comma-separated (a copy of a row in SQL).
fn gl_columns_but(skip: &[&str]) -> String {
    <engine::platform::ledger::columns::GlEntryRow<'static> as BookColumns>::COLUMNS
        .iter()
        .filter(|c| !c.rowid && !skip.contains(&c.name))
        .map(|c| c.name)
        .collect::<Vec<_>>()
        .join(", ")
}

/// Sets of dimensions, and a line of the ledger split between two sets, leave the regulated
/// fingerprint as it was, and with it the approved statements, which compare it. The full
/// fingerprint changes: the month needs a re-closing for its analytics only. A cost object changes
/// the regulated one.
#[test]
fn dims_and_splits_leave_the_regulated_fingerprint() {
    let (mut t, org) = closed_month();
    let regulated =
        t.read(|ctx| engine::closing::fingerprint(ctx, &org, "2026-01".parse().unwrap()));
    let web = engine::testing::store_dim_set(&t.conn, &[("direction", org)])
        .unwrap()
        .unwrap();
    let other = t.org("ТОВ «Значення»");
    let mobile = engine::testing::store_dim_set(&t.conn, &[("direction", other)])
        .unwrap()
        .unwrap();
    // Splits the line of 92: 600,00 [Напрям = Веб] + 400,00 [Напрям = Мобільні].
    let copy = gl_columns_but(&["line_no", "amount", "dr_dims"]);
    raw(
        &t,
        &format!(
            "INSERT INTO led_core_gl_entries(line_no, amount, dr_dims, {copy})
             SELECT line_no + 100, amount * 4 / 10, ?1, {copy} FROM led_core_gl_entries
              WHERE dr_account = '92'"
        ),
        [&mobile],
    );
    raw(
        &t,
        "UPDATE led_core_gl_entries SET amount = amount * 6 / 10, dr_dims = ?1
          WHERE dr_account = '92' AND line_no < 100",
        [&web],
    );
    let stale = staleness(&t, org);
    assert!(stale.analytics_only(), "{stale:?}");
    assert!(
        !stale.is_current() && stale.regulated_current(),
        "{stale:?}"
    );
    let now = t.read(|ctx| engine::closing::fingerprint(ctx, &org, "2026-01".parse().unwrap()));
    assert_eq!(
        now, regulated,
        "the approved statements compare the regulated one"
    );
    let months = t.ok("closing.month.list", json!({"org": org, "year": 2026}));
    assert_eq!(months["months"][0]["status"], "NEEDS_RECLOSE", "{months:#}");
    // Only the analytics changed, so neither closing the next month nor the closed-month check (the
    // gate for approving the statements) is held back.
    let codes = found(&mut t, org);
    assert!(
        !codes.iter().any(|c| c == "engine.closed_month_is_current"),
        "{codes:?}"
    );
    t.manual(org, "2026-02-10", &[("92", "631", "50")]);
    let r = t.close_month(json!({"org": org, "period": "2026-02", "lock": false}));
    assert_eq!(r["closed"], true, "the next month closes: {r:#}");
    // The cost object determines a figure, so the regulated fingerprint changes.
    raw(
        &t,
        "UPDATE led_core_gl_entries SET dr_carrier = ?1 WHERE dr_account = '23'",
        [other],
    );
    let stale = staleness(&t, org);
    assert!(!stale.regulated_current(), "{stale:?}");
}

/// The virtual pairs of the regulated analytic types: a set of a type that a module declared plain
/// leaves the regulated fingerprint unchanged; the same set of a type the module declared
/// `.regulated()` changes it. The flag comes from the declaration in the code, not from the
/// database.
#[test]
fn a_regulated_analytic_type_is_in_the_regulated_fingerprint() {
    use engine::platform::analytics::AnalyticTypeDecl;
    let set_on_92 = |t: &TestApp, org: Id| {
        let key = engine::testing::store_dim_set(&t.conn, &[("test.segment", org)])
            .unwrap()
            .unwrap();
        raw(
            t,
            "UPDATE led_core_gl_entries SET dr_dims = ?1 WHERE dr_account = '92'",
            [&key],
        );
    };
    let (t, org) = closed_month_of(
        TestApp::builder()
            .today(date("2026-02-20"))
            .configure(|m| {
                m.analytic_type(AnalyticTypeDecl::own_list("test.segment"));
            })
            .build(),
    );
    set_on_92(&t, org);
    let stale = staleness(&t, org);
    assert!(stale.analytics_only(), "a type without the mark: {stale:?}");
    let (t, org) = closed_month_of(
        TestApp::builder()
            .today(date("2026-02-20"))
            .configure(|m| {
                m.analytic_type(AnalyticTypeDecl::own_list("test.segment").regulated());
            })
            .build(),
    );
    set_on_92(&t, org);
    let stale = staleness(&t, org);
    assert!(!stale.regulated_current(), "a regulated type: {stale:?}");
}

/// New but empty things do not change the fingerprints of a closed month: a card that the month
/// does not refer to (an analytics object created after the closing), a register without records
/// and an empty input of a module (another application on the same database), a field of the
/// organization card without a value. A reversal within a recorder (two rows of the same key that
/// add up to zero) leaves the regulated one unchanged.
#[test]
fn nothing_new_and_empty_changes_the_fingerprint() {
    let (t, org) = closed_month();
    let both = |t: &TestApp| {
        let s = staleness(t, org);
        assert!(s.is_current(), "{s:?}");
    };
    raw(
        &t,
        "INSERT INTO pri_core_catalog_items(id, type, code, name, name_key, org_id, subtype,
             created_at, updated_at, created_by, updated_by)
         VALUES (?1, 'analytic_object', 'P-2', 'Проєкт після закриття',
                 ukey('Проєкт після закриття'), ?2, 'projects.project', '', '', '', '')",
        rusqlite::params![Id::new(), org],
    );
    both(&t);
    // A register without records and an empty module input: another application on the same
    // database.
    struct Empty;
    impl engine::closing::ClosingInput for Empty {
        fn code(&self) -> &str {
            "test.empty"
        }
        fn feed(
            &self,
            _ctx: &dyn engine::posting::PostingReads,
            _org: &Id,
            _period: Period,
            _sink: &mut dyn FnMut(&[u8]),
        ) -> engine::Result<()> {
            Ok(())
        }
    }
    let other = TestApp::builder()
        .today(date("2026-02-20"))
        .configure(|m| {
            declare_rates(m);
            m.contribute::<engine::closing::ClosingInputs>(Empty);
        })
        .build();
    let period: Period = "2026-01".parse().unwrap();
    let of = |app: &engine::App| {
        engine::closing::fingerprint(&engine::ReadCtx::new(app, &t.conn), &org, period).unwrap()
    };
    assert_eq!(of(&other.app), of(&t.app));
    // A card field without a value is the same whether absent or null.
    let data: String = t
        .conn
        .query_row(
            "SELECT data FROM pri_core_catalog_items WHERE id = ?1",
            [org],
            |r| r.get(0),
        )
        .unwrap();
    raw(
        &t,
        "UPDATE pri_core_catalog_items SET data = json_remove(data, '$.hasEmployees') WHERE id = ?1",
        [org],
    );
    let absent = of(&t.app);
    raw(
        &t,
        "UPDATE pri_core_catalog_items SET data = json_set(data, '$.hasEmployees', json('null')) WHERE id = ?1",
        [org],
    );
    assert_eq!(of(&t.app), absent);
    raw(
        &t,
        "UPDATE pri_core_catalog_items SET data = ?2 WHERE id = ?1",
        rusqlite::params![org, data],
    );
    both(&t);
    // A reversal within the recorder: +X and −X on the same key as the line of 23.
    let copy = gl_columns_but(&["line_no", "amount"]);
    for (shift, sign) in [(200, 1), (300, -1)] {
        raw(
            &t,
            &format!(
                "INSERT INTO led_core_gl_entries(line_no, amount, {copy})
                 SELECT line_no + {shift}, {sign} * 777, {copy} FROM led_core_gl_entries
                  WHERE dr_account = '23' AND line_no < 100"
            ),
            [],
        );
    }
    let stale = staleness(&t, org);
    assert!(stale.regulated_current() && stale.analytics, "{stale:?}");
}

/// `cards:contract`: the price of a contract that the entries of a closed month refer to is an
/// input of the closing (the cost of services, step 41): changing it makes the month «потребує
/// перезакриття», while changing a detail of the card (the number) does not.
#[test]
fn the_price_of_a_contract_the_month_refers_to_is_an_input() {
    let mut t = TestApp::builder().today(date("2026-02-20")).build();
    let org = t.org("ТОВ «Договори»");
    let cp = t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "ТОВ «Замовник»",
            "data": {"kind": "LEGAL", "edrpou": "43000009"}}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    let ct = t.ok(
        "catalog.save",
        json!({"type": "contract", "item": {"name": "Договір на послуги", "data": {
            "counterparty": cp, "org": org, "kind": "SALE", "number": "1",
            "contractPrice": "1000.00"}}}),
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    t.ok(
        "doc.save",
        json!({"doc": {"type": "manual_operation", "org": org, "date": "2026-01-15",
            "comment": "Акт наданих послуг", "tables": {"entries": [
                {"dr": "361", "drSub1": cp, "drSub2": ct, "cr": "703", "amount": "500"}]}},
            "post": true}),
    );
    let r = t.close_month(json!({"org": org, "period": "2026-01", "lock": false}));
    assert_eq!(r["closed"], true, "{r:#}");
    assert!(staleness(&t, org).is_current());
    // A field changed over the stored data of the card, the rest as it is.
    let resave = |t: &mut TestApp, key: &str, value: serde_json::Value| {
        let text: String = t
            .conn
            .query_row(
                "SELECT data FROM pri_core_catalog_items WHERE id = ?1",
                [&ct],
                |r| r.get(0),
            )
            .unwrap();
        let mut data: serde_json::Value = serde_json::from_str(&text).unwrap();
        data[key] = value;
        t.ok(
            "catalog.save",
            json!({"type": "contract", "item": {"id": ct, "name": "Договір на послуги", "data": data}}),
        );
    };
    resave(&mut t, "number", json!("1/2026"));
    assert!(
        staleness(&t, org).is_current(),
        "a requisite leaves the month"
    );
    resave(&mut t, "contractPrice", json!("1200.00"));
    let stale = staleness(&t, org);
    assert!(!stale.regulated_current(), "the price: {stale:?}");
}

/// A module of the test with a register of the class `closing_input` and its records.
struct NotesModule;

impl engine::Module for NotesModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("notes_probe", "Примітки (тестовий модуль)")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.register(
            engine::InfoRegisterDef::new(
                "notes_probe_rates",
                "Ставки модуля (тест)",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .org_scoped()
            .value(engine::FieldMeta::string("rate", "Ставка")),
        );
    }
}

/// The regulated fingerprint of a database does not depend on the modules of a build: a register
/// that a build does not know is read as `closing_input`, the class a module may declare.
#[test]
fn the_regulated_fingerprint_does_not_depend_on_the_modules_of_the_build() {
    let (t, org) = closed_month();
    engine::testing::unguarded(|| {
        t.conn.execute(
            "INSERT INTO pri_core_info_records(register, org_id, period, value, author)
             VALUES ('notes_probe_rates', ?1, '2026-01-01', '{\"rate\":\"7\"}',
                     (SELECT id FROM sys_core_module_versions WHERE code = 'engine'))",
            [org],
        )?;
        // A record written bypassing the write API moves no change counter, so the remembered
        // verdicts (derived data) are deleted and both builds compute the month in full. Otherwise
        // the build of the database would answer with its verdict from before the record, while the
        // other one (its revision of the derived data differs) would compute in full.
        t.conn.execute("DELETE FROM drv_core_closing_verdicts", [])
    })
    .unwrap();
    let with = TestApp::builder()
        .today(date("2026-02-20"))
        .module(NotesModule)
        .build();
    let period: Period = "2026-01".parse().unwrap();
    let of = |app: &engine::App| {
        engine::closing::fingerprint(&engine::ReadCtx::new(app, &t.conn), &org, period).unwrap()
    };
    assert_eq!(of(&with.app), of(&t.app));
}

/// A module that declares a register of the class `analytic`.
struct AnalyticModule;

impl engine::Module for AnalyticModule {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("analytic_probe", "Аналітика модуля (тест)")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.register(
            engine::InfoRegisterDef::new(
                "analytic_probe_rules",
                "Правила модуля (тест)",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::Analytic,
            )
            .org_scoped(),
        );
    }
}

/// Only registers of the core may have the class `analytic`: the application rejects a module that
/// declares one.
#[test]
fn a_module_cannot_declare_an_analytic_register() {
    let err = engine::App::builder()
        .module(AnalyticModule)
        .build()
        .err()
        .expect("the application refuses the module");
    assert!(err.to_string().contains("analytic_probe_rules"), "{err}");
}

/// The API is the same for any analytic types the accountant has created in a database: a type of
/// the user is data (a row of `analytic_type`, its objects, the rules of the organization) and
/// never a method, a parameter or a schema, so `x-apiHash` of `rpc.discover` and the description of
/// the analytics methods do not change.
#[test]
fn the_api_hash_does_not_depend_on_the_types_of_the_user() {
    let mut plain = TestApp::new();
    let mut with_types = TestApp::new();
    let org = with_types.org("ТОВ «Види»");
    for name in ["Канал продажу", "Напрям бізнесу"] {
        with_types.ok(
            "catalog.save",
            json!({"type": "analytic_type", "item": {"name": name, "data": {
                "nameOne": name, "nameMany": name, "values": "OWN_LIST"}}}),
        );
    }
    with_types.ok(
        "catalog.save",
        json!({"type": "analytic_object", "item": {"name": "Онлайн", "subtype": "user.t1",
            "data": {"org": org}}}),
    );
    let hash = |t: &mut TestApp| t.ok("rpc.discover", json!({}))["x-apiHash"].clone();
    let h = hash(&mut plain);
    assert!(h.as_str().is_some_and(|s| s.starts_with("sha256:")), "{h}");
    assert_eq!(h, hash(&mut with_types));
    for method in ["analytics.rule.set", "analytics.field.list", "catalog.save"] {
        let describe = |t: &mut TestApp| t.ok("api.method", json!({"name": method}));
        assert_eq!(describe(&mut plain), describe(&mut with_types), "{method}");
    }
}
