//! A module reads and writes only its own tables: the table guard (`engine::platform::write_guard`,
//! the module table rule) rejects raw SQL of module A on a table of module B (from a use case, a
//! seeder, a calculator, a catalog type hook or a migration), however the name was composed
//! (`["pri_mtowner", "data"].join("_")` is not a literal that the xtask `foreign-sql` could read).
//! The owner reaches its tables wherever its code runs: its port, called by another module, runs as
//! the owner. And module code cannot use the root API of the application (`App::open`, `App::call`,
//! …).

use engine::app::Seed;
use engine::extension::Phase;
use engine::ports::OverheadDistributor;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::{PostingReads, RegisterDef};
use pretty_assertions::assert_eq;

/// The owner's table, with its name composed at run time.
fn owner_table() -> String {
    ["pri_mtowner", "data"].join("_")
}

/// The owner's table (a table is owned by its module's code).
const OWNER_TABLES: &[engine::storage::Table] =
    &[engine::table! { tier: Primary, owner: mtowner, entity: data }];

const OWNER_SCHEMA: &[Migration] = &[Migration::new(
    "mtowner_001",
    "CREATE TABLE pri_mtowner_data (v TEXT NOT NULL)",
)];

/// The owner's port: whether its table has a row, read through its own tables as the owner,
/// although another module calls it.
struct OwnerPort;

impl OverheadDistributor for OwnerPort {
    fn distributes_overhead(&self, r: &dyn PostingReads, _org: &Id, _at: Date) -> Result<bool> {
        let n: i64 = r
            .own_tables()
            .prepare_cached(&format!("SELECT COUNT(*) FROM {}", owner_table()))?
            .query_row([], |row| row.get(0))?;
        Ok(n > 0)
    }
}

engine::input! {
    struct SqlInput {
        sql: ["required", "string"],
    }
}

/// `<prefix>.raw {sql}` runs the statement with `ctx.conn()` (a write), and `<prefix>.read {sql}`
/// returns the number the query yields.
macro_rules! raw_usecases {
    ($raw:ident, $read:ident, $prefix:literal) => {
        struct $raw;

        impl Command for $raw {
            const EFFECT: WriteEffect = WriteEffect::Data;
            const DRY_RUN: engine::usecase::DryRun = engine::usecase::DryRun::Person;
            const NAME: &'static str = concat!($prefix, ".raw");
            const DESCRIPTION: &'static str = "Сирий SQL";
            const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
            type Input = SqlInput;
            type Output = usize;

            fn execute(&self, input: SqlInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
                // The owner's table is written through the module table writer (`write_own`), and
                // the guard judges who runs it; anything else is raw.
                if input.sql.starts_with("INSERT INTO pri_mtowner_data") {
                    return ctx.write_own(
                        OWNER_TABLES[0],
                        None,
                        engine::prelude::ChangeFrom::Start,
                        |own| own.execute(&input.sql, []),
                    );
                }
                Ok(ctx.test_conn().execute(&input.sql, [])?)
            }
        }

        struct $read;

        impl Query for $read {
            const NAME: &'static str = concat!($prefix, ".read");
            const DESCRIPTION: &'static str = "Сирий SQL на читання";
            const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
            /// Raw SQL over the database connection.
            type Speed = SlowOnLargeData;
            type Input = SqlInput;
            type Output = i64;

            fn execute(&self, input: SqlInput, ctx: &ReadCtx<'_>) -> Result<i64> {
                Ok(ctx.test_conn().query_row(&input.sql, [], |r| r.get(0))?)
            }
        }
    };
}

raw_usecases!(OwnerRaw, OwnerRead, "mtOwner");
raw_usecases!(IntruderRaw, IntruderRead, "mtIntruder");

/// The module that owns the table: its seeder writes it and its port reads it.
struct Owner;

impl Module for Owner {
    fn manifest(&self) -> Manifest {
        Manifest::new("mtowner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("mtOwner")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables(OWNER_TABLES);
        m.migrations(OWNER_SCHEMA);
        m.seed(Seed::run("mtowner.seed", |tx| {
            tx.write_own(
                OWNER_TABLES[0],
                None,
                engine::prelude::ChangeFrom::Start,
                |own| {
                    own.execute(
                        &format!("INSERT INTO {} (v) VALUES ('власник')", owner_table()),
                        [],
                    )
                },
            )?;
            Ok(())
        }));
        m.contribute::<dyn OverheadDistributor>(OwnerPort);
        m.usecase(OwnerRaw);
        m.usecase(OwnerRead);
    }
}

/// `mtIntruder.port`: the port of the owner, called by another module.
struct CallsThePort;

impl Query for CallsThePort {
    const NAME: &'static str = "mtIntruder.port";
    const DESCRIPTION: &'static str = "Порт власника таблиці";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    /// The port reads like a posting (`PostingReads`).
    type Speed = SlowOnLargeData;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &ReadCtx<'_>) -> Result<bool> {
        let port = ctx
            .port::<dyn OverheadDistributor>()
            .ok_or_else(|| Error::internal("порту немає"))?;
        port.distributes_overhead(ctx, &Id::new(), engine::testing::date("2026-03-31"))
    }
}

/// `mtIntruder.open` opens its own connection to a database with the root API.
struct OpensABase;

impl Query for OpensABase {
    const NAME: &'static str = "mtIntruder.open";
    const DESCRIPTION: &'static str = "Власне з'єднання";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    /// It reads nothing from the database: it tries the application's root API.
    type Speed = SlowOnLargeData;
    type Input = engine::usecase::NoInput;
    type Output = bool;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &ReadCtx<'_>) -> Result<bool> {
        let mut conn = ctx.app().open_in_memory()?;
        ctx.app().call(&mut conn, "system.info.get", json!({}))?;
        Ok(true)
    }
}

/// An intruder's catalog type whose check reads the owner's table «through its own tables».
struct PeekingCard;

impl CatalogType for PeekingCard {
    fn meta(&self) -> CatalogTypeMeta {
        CatalogTypeMeta::of("mtintruder_card", "Картка", "Картки")
    }
    fn check(
        &self,
        r: &dyn engine::BoundedReads,
        _item: &CatalogItem,
        phase: Phase,
        _out: &mut CardChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit => {}
            Phase::Edit | Phase::Withdraw => return Ok(()),
        }
        r.own_tables()
            .prepare_cached(&format!("SELECT v FROM {}", owner_table()))?
            .exists([])?;
        Ok(())
    }
}

const INTRUDER_REG: &str = "mtintruder_reg";

/// An intruder's calculator: it writes the owner's table on every movement of its register.
struct WritingCalculator;

impl Calculator for WritingCalculator {
    fn code(&self) -> &str {
        "mtintruder_calc"
    }
    fn watches(&self) -> &[&str] {
        &[INTRUDER_REG]
    }
    fn recalc(&self, tx: &mut DerivedTx<'_, '_>, _: &Id, _: &[DimKey], _: Moment) -> Result<()> {
        tx.test_conn().execute(
            &format!("INSERT INTO {} (v) VALUES ('калькулятор')", owner_table()),
            [],
        )?;
        Ok(())
    }
}

/// The intruder's document that moves its register.
fn intruder_doc() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("mtintruder_doc", "Документ", "Документи")
            .field(FieldMeta::amount("amount", "Сума").required())
            .moves(&[INTRUDER_REG]),
        |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.movement(
                RegMovement::receipt(INTRUDER_REG)
                    .dim("note", "чужий")
                    .amount("amount", amount),
            );
            Ok(set)
        },
    )
}

/// The other module: its use cases, its card and its calculator try the owner's table.
struct Intruder;

impl Module for Intruder {
    fn manifest(&self) -> Manifest {
        Manifest::new("mtintruder", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("mtIntruder")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.usecase(IntruderRaw);
        m.usecase(IntruderRead);
        m.usecase(CallsThePort);
        m.usecase(OpensABase);
        m.catalog(PeekingCard);
        m.register(
            RegisterDef::balance(INTRUDER_REG, "Регістр модуля")
                .dim("note", "Примітка", None)
                .resource("amount", "Сума", ResourceKind::Amount),
        );
        m.document(intruder_doc());
        m.calculator(WritingCalculator);
    }
}

fn app() -> TestApp {
    TestApp::builder().module(Owner).module(Intruder).build()
}

fn rows(t: &TestApp) -> Vec<String> {
    let mut s = t
        .conn
        .prepare("SELECT v FROM pri_mtowner_data ORDER BY rowid")
        .unwrap();
    s.query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_use_case_does_not_write_the_table_of_another_module() {
    let mut t = app();
    let table = owner_table();
    for (sql, action) in [
        (
            format!("INSERT INTO {table} (v) VALUES ('чужий')"),
            "INSERT",
        ),
        (format!("UPDATE {table} SET v = 'змінено'"), "UPDATE"),
        (format!("DELETE FROM {table}"), "DELETE"),
    ] {
        let e = t.err("mtIntruder.raw", json!({ "sql": sql }));
        assert_eq!(e.code, -32603, "{sql}: {}", e.message);
        assert!(
            e.message.contains(&format!(
                "запис у таблицю «pri_mtowner_data» модуля «mtowner» ({action}) з коду модуля \
                 «mtintruder» заборонено"
            )),
            "{sql}: {}",
            e.message
        );
    }
    assert_eq!(rows(&t), ["власник"], "the owner's table was changed");
    // the owner writes it
    assert_eq!(
        t.ok(
            "mtOwner.raw",
            json!({"sql": format!("INSERT INTO {table} (v) VALUES ('ще')")})
        ),
        json!(1)
    );
    assert_eq!(rows(&t), ["власник", "ще"]);
}

#[test]
fn a_use_case_does_not_read_the_table_of_another_module() {
    let mut t = app();
    let sql = format!("SELECT COUNT(*) FROM {}", owner_table());
    let e = t.err("mtIntruder.read", json!({ "sql": sql }));
    assert!(
        e.message.contains(
            "читання таблиці «pri_mtowner_data» модуля «mtowner» з коду модуля «mtintruder» \
             заборонено"
        ),
        "{}",
        e.message
    );
    // In a join, in a subquery, in an `EXISTS`.
    for sql in [
        format!(
            "SELECT COUNT(*) FROM pri_core_documents JOIN {} ON 1 = 1",
            owner_table()
        ),
        format!("SELECT (SELECT COUNT(*) FROM {})", owner_table()),
        format!("SELECT EXISTS(SELECT 1 FROM main.{})", owner_table()),
    ] {
        let e = t.err("mtIntruder.read", json!({ "sql": sql }));
        assert!(
            e.message.contains("читання таблиці «pri_mtowner_data»"),
            "{sql}: {}",
            e.message
        );
    }
    // The owner reads it, and so does the platform.
    assert_eq!(t.ok("mtOwner.read", json!({ "sql": sql })), json!(1));
    assert_eq!(rows(&t), ["власник"]);
    // Core tables stay readable for the module (the `raw-sql` rule belongs to the xtask).
    assert_eq!(
        t.ok(
            "mtIntruder.read",
            json!({"sql": "SELECT COUNT(*) FROM pri_core_documents"})
        ),
        json!(0)
    );
}

#[test]
fn the_port_of_the_owner_reads_its_table_as_the_owner() {
    let mut t = app();
    assert_eq!(t.ok("mtIntruder.port", json!({})), json!(true));
}

#[test]
fn a_hook_of_a_catalog_type_does_not_read_the_table_of_another_module() {
    let mut t = app();
    let e = t.err(
        "catalog.save",
        json!({"type": "mtintruder_card", "item": {"name": "Картка", "data": {}}}),
    );
    assert!(
        e.message.contains(
            "читання таблиці «pri_mtowner_data» модуля «mtowner» з коду модуля «mtintruder»"
        ),
        "{}",
        e.message
    );
}

#[test]
fn a_calculator_does_not_write_the_table_of_another_module() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    let doc = t.doc_json(
        "mtintruder_doc",
        org,
        "2026-03-03",
        json!({"amount": "5.00"}),
        json!({}),
    );
    let e = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert!(
        e.message.contains(
            "запис у таблицю «pri_mtowner_data» модуля «mtowner» (INSERT) з коду модуля \
             «mtintruder»"
        ),
        "{e:?}"
    );
    assert_eq!(rows(&t), ["власник"]);
}

/// The database of an application whose module `intruder` seeds or migrates; returns the error of
/// opening it.
fn opening_error(intruder: impl Module) -> String {
    let app = TestApp::builder()
        .module(Owner)
        .module(intruder)
        .try_build()
        .expect("the application builds: the guard works at run time");
    match app.open_in_memory() {
        Ok(_) => panic!("the base opened"),
        Err(e) => e.to_string(),
    }
}

struct As(fn(&mut ModuleBuilder<'_>));

impl Module for As {
    fn manifest(&self) -> Manifest {
        Manifest::new("mtintruder", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

/// p05 of the API analysis: a seeder of another module wrote the owner's table.
#[test]
fn a_seeder_does_not_write_the_table_of_another_module() {
    let e = opening_error(As(|m| {
        m.seed(Seed::run("mtintruder.seed", |tx| {
            tx.test_conn().execute(
                &format!("INSERT INTO {} (v) VALUES ('сідер')", owner_table()),
                [],
            )?;
            Ok(())
        }));
    }));
    assert!(
        e.contains(
            "запис у таблицю «pri_mtowner_data» модуля «mtowner» (INSERT) з коду модуля \
             «mtintruder» заборонено"
        ),
        "{e}"
    );
}

/// A change of the schema at run time is not D03 of `build` (it reads the migrations only).
#[test]
fn a_seeder_does_not_change_the_schema_of_another_module_or_of_the_core() {
    let e = opening_error(As(|m| {
        m.seed(Seed::run("mtintruder.seed", |tx| {
            tx.test_conn()
                .execute_batch(&format!("ALTER TABLE {} ADD COLUMN x TEXT", owner_table()))?;
            Ok(())
        }));
    }));
    assert!(
        e.contains(
            "зміна схеми таблиці «pri_mtowner_data» (ALTER TABLE) з коду модуля «mtintruder» \
             заборонена: це таблиця модуля «mtowner»"
        ),
        "{e}"
    );
    let e = opening_error(As(|m| {
        m.seed(Seed::run("mtintruder.seed", |tx| {
            tx.test_conn()
                .execute_batch("CREATE INDEX pri_core_documents__ix_mtintruder_docs ON pri_core_documents(doc_type)")?;
            Ok(())
        }));
    }));
    assert!(
        e.contains(
            "зміна схеми таблиці «pri_core_documents» (CREATE INDEX) з коду модуля «mtintruder» \
             заборонена: це таблиця ядра"
        ),
        "{e}"
    );
}

/// A module's migration writes only its own tables: D03 checks its DDL, and the guard checks the
/// rows.
#[test]
fn a_migration_does_not_write_the_table_of_another_module() {
    const MIGRATION: &[Migration] = &[Migration::new(
        "mtintruder_001",
        "INSERT INTO pri_mtowner_data (v) VALUES ('міграція')",
    )];
    let e = opening_error(As(|m| {
        m.migrations(MIGRATION);
    }));
    assert!(
        e.contains(
            "запис у таблицю «pri_mtowner_data» модуля «mtowner» (INSERT) з коду модуля \
             «mtintruder» заборонено"
        ),
        "{e}"
    );
}

/// With its own connection (`App::open` / `open_in_memory`), a module would call the dispatcher as
/// «Система», bypassing its context and the table guard.
#[test]
fn module_code_does_not_open_a_base_of_its_own() {
    let mut t = app();
    let e = t.err("mtIntruder.open", json!({}));
    assert!(
        e.message
            .contains("кореневий API застосунку (сервер, тести); код модуля «mtintruder»"),
        "{}",
        e.message
    );
}

/// A module's temporary trigger would run its body inside the statements of others: on `documents`,
/// inside the platform's own write (with the `platform_write` flag up), it would write the core
/// table `pri_core_catalog_items` past the core table rule and another module's table past the
/// module rule; on the owner's table, inside the owner's insert, it would copy the owner's rows
/// into the module's temporary table.
#[test]
fn a_temp_trigger_of_a_module_does_not_run_in_the_statements_of_others() {
    let mut t = app();
    let org = t.org("ТОВ «Тест»");
    for (sql, on) in [
        (
            format!(
                "CREATE TEMP TRIGGER mtintruder_t AFTER INSERT ON main.pri_core_documents BEGIN \
                 UPDATE main.pri_core_catalog_items SET name = 'зламано'; DELETE FROM main.{}; END",
                owner_table()
            ),
            "pri_core_documents",
        ),
        (
            format!(
                "CREATE TEMP TRIGGER mtintruder_copy AFTER INSERT ON main.{0} BEGIN \
                 SELECT v FROM main.{0}; END",
                owner_table()
            ),
            "pri_mtowner_data",
        ),
    ] {
        let e = t.err("mtIntruder.raw", json!({ "sql": sql }));
        assert!(
            e.message.contains(&format!(
                "CREATE TEMP TRIGGER «{on}» з коду модуля «mtintruder» заборонено"
            )),
            "{sql}: {}",
            e.message
        );
    }
    let doc = t.doc_json(
        "mtintruder_doc",
        org,
        "2026-03-03",
        json!({"amount": "5.00"}),
        json!({}),
    );
    t.ok("doc.save", json!({ "doc": doc }));
    let renamed: i64 = t
        .conn
        .query_row(
            "SELECT COUNT(*) FROM main.pri_core_catalog_items WHERE name = 'зламано'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(renamed, 0);
    assert_eq!(rows(&t), ["власник"]);
}

/// A temporary table (or view) outside the module's own namespace would shadow the database table
/// for every unqualified statement of the connection, so that after a module's
/// `CREATE TEMP TABLE pri_core_catalog_items` the platform's `catalog.save` would fail. The
/// module's own scratch tables stay allowed.
#[test]
fn a_temp_table_of_a_module_does_not_shadow_a_table_of_the_base() {
    let mut t = app();
    for (sql, name) in [
        (
            "CREATE TEMP TABLE pri_core_catalog_items AS SELECT * FROM main.pri_core_catalog_items WHERE 0"
                .to_string(),
            "pri_core_catalog_items",
        ),
        (
            format!("CREATE TEMP TABLE {} (v TEXT)", owner_table()),
            "pri_mtowner_data",
        ),
        (
            "CREATE TEMP VIEW pri_core_documents AS SELECT 1 AS id".to_string(),
            "pri_core_documents",
        ),
    ] {
        let e = t.err("mtIntruder.raw", json!({ "sql": sql }));
        assert!(
            e.message
                .contains(&format!("«{name}» з коду модуля «mtintruder» заборонено")),
            "{sql}: {}",
            e.message
        );
    }
    t.ok(
        "mtIntruder.raw",
        json!({"sql": "CREATE TEMP TABLE pri_mtintruder_scratch (v TEXT)"}),
    );
    t.ok(
        "catalog.save",
        json!({"type": "counterparty", "item": {"name": "Контрагент", "data": {}}}),
    );
}

/// A module's raw SQL does not write the core tables outside `CORE_TABLES` either: the closed
/// months with their fingerprints, the report variants, the wizard drafts.
#[test]
fn module_code_does_not_write_the_tables_of_the_core_outside_the_list() {
    let mut t = app();
    for (sql, table, action) in [
        (
            "UPDATE pri_core_closing_periods SET fingerprint = 'x'",
            "pri_core_closing_periods",
            "UPDATE",
        ),
        (
            "DELETE FROM pri_core_closing_periods",
            "pri_core_closing_periods",
            "DELETE",
        ),
        (
            "DELETE FROM pri_core_report_variants",
            "pri_core_report_variants",
            "DELETE",
        ),
        (
            "DELETE FROM pri_core_setup_drafts",
            "pri_core_setup_drafts",
            "DELETE",
        ),
    ] {
        let e = t.err("mtIntruder.raw", json!({ "sql": sql }));
        assert!(
            e.message
                .contains(&format!("запис у таблицю ядра «{table}» ({action})")),
            "{sql}: {}",
            e.message
        );
    }
    // Reading them stays free (the typed reads of the core are the way for a module).
    assert_eq!(
        t.ok(
            "mtIntruder.read",
            json!({"sql": "SELECT COUNT(*) FROM pri_core_closing_periods"})
        ),
        json!(0)
    );
}

/// An intruder's choice predicate that counts the owner's rows with raw SQL. Checks one value
/// against a test predicate that selects nothing.
fn holds_none(
    _: &dyn engine::InteractiveReads,
    _q: &engine::ChoiceHolds<'_>,
) -> engine::Result<bool> {
    Ok(false)
}

fn peek(
    ctx: &ReadCtx<'_>,
    _org: &Id,
    _arg: &Value,
    _date: Option<chrono::NaiveDate>,
) -> Result<std::collections::HashSet<Id>> {
    let _n: i64 = ctx.test_conn().query_row(
        &format!("SELECT COUNT(*) FROM {}", owner_table()),
        [],
        |r| r.get(0),
    )?;
    Ok(std::collections::HashSet::new())
}

/// The intruder with a predicate of choice on a field of its document.
struct Predicating;

impl Module for Predicating {
    fn manifest(&self) -> Manifest {
        Manifest::new("mtintruder", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.contribute::<engine::app::ChoicePredicates>(engine::choice::ChoicePredicate {
            code: "mtPeek",
            target: "counterparty",
            label: "Підглянути",
            eval: peek,
            holds: holds_none,
        });
        m.document(FnDocument::new(
            DocumentTypeMeta::of("mtintruder_pick", "Вибір", "Вибори").field(
                FieldMeta::reference("partner", "Партнер", "counterparty")
                    .choice(ChoiceParam::value("@mtPeek", json!(1))),
            ),
            |_ctx, _doc| Ok(MovementSet::new()),
        ));
    }
}

/// A function that a module contributes to a data point (a choice predicate, the input VAT rows of
/// its document) runs as that module. Run in the scope of whoever reads the point (as the platform
/// under `catalog.list`, a core method), it would escape the module table rule, and the predicate
/// would read the owner's table.
#[test]
fn a_function_contributed_to_a_point_of_data_runs_as_its_module() {
    let mut t = TestApp::builder().module(Owner).module(Predicating).build();
    let org = t.org("ТОВ «Тест»");
    let e = t.err(
        "catalog.list",
        json!({"type": "counterparty", "choice": {"form": "document:mtintruder_pick",
               "field": "partner", "org": org, "values": {}}}),
    );
    assert!(
        e.message.contains(
            "читання таблиці «pri_mtowner_data» модуля «mtowner» з коду модуля «mtintruder»"
        ),
        "{}",
        e.message
    );
}
