//! A seeder writes on behalf of its module: `App::init` runs it as the module that registered it,
//! so the ownership check of an information register (`engine.info_written_by_owner`) sees that
//! module. Run as «code without a module», a seeder could write another module's register
//! unchecked. That is the same hole as a `WriteCtx` that module code makes from its own connection,
//! which the type closes (`engine-seal/tests/seal_ui/write_ctx_forged.rs`).

use engine::app::Seed;
use engine::prelude::*;
use engine::testing::date;
use engine::{AppBuilder, EngineModule, InfoRegisterDef};

const OWNED: &str = "sm_owned_info";

/// The owner of the register; its seeder writes the register.
struct Owner;

impl Module for Owner {
    fn manifest(&self) -> Manifest {
        Manifest::new("sm_owner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.register(
            InfoRegisterDef::new(
                OWNED,
                "Відомості власника",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .value(FieldMeta::string("note", "Примітка")),
        );
        m.seed(Seed::run("sm_owner.seed", |tx| {
            tx.set_info(
                OWNED,
                None,
                date("2026-01-01"),
                &[],
                json!({"note": "власник"}),
                None,
            )
        }));
    }
}

/// Another module whose seeder writes the owner's register.
struct Intruder;

impl Module for Intruder {
    fn manifest(&self) -> Manifest {
        Manifest::new("sm_intruder", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.seed(Seed::run("sm_intruder.seed", |tx| {
            tx.set_info(
                OWNED,
                None,
                date("2026-02-01"),
                &[],
                json!({"note": "чужий"}),
                None,
            )
        }));
    }
}

fn open(intruder: bool) -> Result<rusqlite::Connection> {
    let mut b = AppBuilder::new()
        .platform(EngineModule)
        .module(Owner)
        .db_path(":memory:");
    if intruder {
        b = b.module(Intruder);
    }
    b.build()?.open_in_memory()
}

#[test]
fn a_seeder_writes_the_register_of_its_own_module() {
    let conn = open(false).unwrap();
    let notes: i64 = conn
        .query_row(
            "SELECT count(*) FROM pri_core_info_records WHERE register = ?1",
            [OWNED],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(notes, 1);
}

#[test]
fn a_seeder_does_not_write_the_register_of_another_module() {
    let Err(e) = open(true) else {
        panic!("the seeder of another module wrote the register of its owner");
    };
    let text = e.to_string();
    assert!(
        text.contains("початкове заповнення «sm_intruder.seed»"),
        "{text}"
    );
    assert!(
        text.contains(
            "Запис регістру відомостей «Відомості власника» робить модуль «Інший модуль», а \
             регістр веде модуль «Власник»"
        ),
        "{text}"
    );
}
