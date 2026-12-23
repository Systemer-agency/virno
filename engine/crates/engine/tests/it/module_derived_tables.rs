//! A module's derived table (`drv_<module>_…`) is written only by its module's calculator
//! (`DerivedTx::write_own_derived`): opening a primary table of the module (`WriteCtx::write_own`)
//! does not write it, and the statements of that opening write no core table either.

use engine::prelude::*;
use engine::testing::TestApp;
use pretty_assertions::assert_eq;

const TABLES: &[engine::storage::Table] = &[
    engine::table! { tier: Primary, owner: mdmod, entity: data },
    engine::table! { tier: Derived, owner: mdmod, entity: cache },
];

const SCHEMA: &[Migration] = &[Migration::new(
    "mdmod_001",
    "CREATE TABLE pri_mdmod_data (v TEXT NOT NULL);
     CREATE TABLE drv_mdmod_cache (v TEXT NOT NULL);",
)];

static CACHE: engine::storage::Derived = engine::storage::Derived {
    tables: &[TABLES[1]],
    version: 1,
    title: "Кеш модуля",
    kind: engine::storage::DerivedKind::Checkpoint(engine::storage::Checkpoint { check: None }),
};

engine::input! {
    struct SqlInput {
        sql: ["required", "string"],
    }
}

/// `mdMod.inOwn {sql}`: the statement inside `write_own` of the module's primary table.
struct InOwn;

impl Command for InOwn {
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::Data;
    const NAME: &'static str = "mdMod.inOwn";
    const DESCRIPTION: &'static str = "Запис усередині write_own";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = SqlInput;
    type Output = usize;

    fn execute(&self, input: SqlInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
        ctx.write_own(TABLES[0], None, ChangeFrom::Start, |own| {
            own.execute(&input.sql, [])
        })
    }
}

/// `mdMod.ownDerived`: `write_own` of the module's derived table.
struct OwnDerived;

impl Command for OwnDerived {
    const EFFECT: engine::usecase::WriteEffect = engine::usecase::WriteEffect::Data;
    const NAME: &'static str = "mdMod.ownDerived";
    const DESCRIPTION: &'static str = "write_own похідної таблиці";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    type Input = engine::usecase::NoInput;
    type Output = usize;

    fn execute(&self, _: engine::usecase::NoInput, ctx: &mut WriteCtx<'_>) -> Result<usize> {
        ctx.write_own(TABLES[1], None, ChangeFrom::Start, |own| {
            own.execute("INSERT INTO drv_mdmod_cache (v) VALUES ('x')", [])
        })
    }
}

struct MdMod;

impl Module for MdMod {
    fn manifest(&self) -> Manifest {
        Manifest::new("mdmod", "Похідна таблиця модуля")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("mdMod")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.tables(TABLES);
        m.migrations(SCHEMA);
        m.derived(&CACHE);
        m.usecase(InOwn);
        m.usecase(OwnDerived);
    }
}

fn count(t: &TestApp, table: &str) -> i64 {
    t.conn
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn the_opening_of_a_primary_table_writes_no_derived_one_nor_the_core() {
    let mut t = TestApp::builder().module(MdMod).build();
    assert_eq!(
        t.ok(
            "mdMod.inOwn",
            json!({"sql": "INSERT INTO pri_mdmod_data (v) VALUES ('свій')"})
        ),
        json!(1)
    );
    for (sql, refusal) in [
        (
            "INSERT INTO drv_mdmod_cache (v) VALUES ('повз калькулятор')",
            "запис у таблицю модуля «drv_mdmod_cache» (INSERT) лише через запис таблиць модуля ядром",
        ),
        (
            "DELETE FROM drv_mdmod_cache",
            "запис у таблицю модуля «drv_mdmod_cache» (DELETE) лише через запис таблиць модуля ядром",
        ),
        (
            "DELETE FROM led_core_gl_entries",
            "запис у таблицю ядра «led_core_gl_entries» (DELETE) поза API запису платформи",
        ),
        (
            "DELETE FROM drv_core_change_marks",
            "запис у таблицю ядра «drv_core_change_marks» (DELETE) поза API запису платформи",
        ),
        (
            "DELETE FROM drv_core_meta",
            "запис у таблицю ядра «drv_core_meta» (DELETE) поза API запису платформи",
        ),
        (
            "INSERT INTO pri_mdmod_data (v) SELECT org_id FROM drv_core_change_marks",
            "запит таблиць модуля читає таблицю ядра «drv_core_change_marks»",
        ),
    ] {
        let e = t.err("mdMod.inOwn", json!({ "sql": sql }));
        assert!(e.message.contains(refusal), "{sql}: {}", e.message);
    }
    let e = t.err("mdMod.ownDerived", json!({}));
    assert!(
        e.message
            .contains("«drv_mdmod_cache» — не таблиця модуля шару pri, led чи sys"),
        "{}",
        e.message
    );
    assert_eq!(count(&t, "pri_mdmod_data"), 1);
    assert_eq!(count(&t, "drv_mdmod_cache"), 0);
}
