//! D11: a norm of the legislation or an information register that no module of the application
//! declares is not written, because the value of an undeclared parameter code would be stored
//! without a check of its kind, and a record of an undeclared register would have no owner to judge
//! its writer. Only new writes are rejected: values and records already in a database (written
//! before the rule, by an older program) can still be read, listed and deleted.

use engine::prelude::*;
use engine::testing::TestFields;
use engine::testing::{FnDocument, TestApp, date};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const UNDECLARED_NORM: &str = "test_undeclared_param";
const UNDECLARED_INFO: &str = "test_undeclared_info";
const DECLARED_INFO: &str = "test_declared_info";

fn param_text(code: &str) -> String {
    format!("Норму законодавства «{code}» не оголошує жоден модуль програми: версію не записано")
}

fn info_text(code: &str) -> String {
    format!("Регістр відомостей «{code}» не оголошує жоден модуль програми: запис не виконано")
}

/// A module that declares one information register and writes the registers its RPC names.
struct Writer;

impl Module for Writer {
    /// Its methods `testWriter.*` are in its namespace (`App::build` refuses one outside, D03).
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("test_writer", "Тестовий модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .owns_rpc_prefix("testWriter")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        m.register(
            engine::InfoRegisterDef::new(
                DECLARED_INFO,
                "Оголошені відомості",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::ClosingInput,
            )
            .org_scoped()
            .value(FieldMeta::string("note", "Примітка")),
        );
        // A document whose posting writes the register named in its header.
        m.document(
            FnDocument::new(
                DocumentTypeMeta::new("test_info_doc", "Відомості", "Відомості", "test_writer")
                    .field(FieldMeta::string("register", "Регістр")),
                |_ctx, doc| {
                    let mut set = MovementSet::new();
                    set.info(InfoWrite {
                        register: doc.header.get_str("register").unwrap().to_string(),
                        org: Some(doc.org),
                        period: doc.date,
                        dims: Vec::new(),
                        value: json!({"note": "з документа"}),
                    });
                    Ok(set)
                },
            )
            .checked(),
        );
    }
}

/// Its raw method writes as the module (a crate of the platform level for the test: a raw
/// method is a registration of the core).
impl engine::PlatformModule for Writer {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        c.rpc(
            "testWriter.info.set",
            "Запис відомостей",
            engine::usecase::Access::Public,
            |ctx: &mut WriteCtx<'_>, p: Value| {
                let org =
                    Id::parse(p["org"].as_str().unwrap_or_default()).map_err(Error::internal)?;
                ctx.set_info(
                    p["register"].as_str().unwrap_or_default(),
                    Some(&org),
                    date("2026-03-01"),
                    &[],
                    json!({"note": "запис"}),
                    None,
                )?;
                Ok(json!({}))
            },
        );
    }
}

fn app() -> (TestApp, Id) {
    let mut t = TestApp::builder().platform(Writer).build();
    let org = t.org("ТОВ «Тест»");
    (t, org)
}

/// Runs SQL as another program would, with the guard of the core tables lifted, to build a database
/// of an older program.
fn sql(t: &mut TestApp, sql: &str) {
    t.write(|ctx| {
        engine::testing::unguarded(|| ctx.test_conn().execute_batch(sql))?;
        Ok(())
    });
}

fn info_count(t: &TestApp, register: &str) -> i64 {
    t.read(|ctx| {
        Ok(ctx.test_conn().query_row(
            "SELECT COUNT(*) FROM pri_core_info_records WHERE register = ?1",
            [register],
            |r| r.get(0),
        )?)
    })
}

#[test]
fn a_value_of_an_undeclared_parameter_is_refused_on_its_code() {
    let (mut t, _) = app();
    let err = t.err(
        "norms.versions.set",
        json!({"code": UNDECLARED_NORM, "validFrom": "2026-01-01", "value": "abc"}),
    );
    assert_eq!(err.code, 1001, "{}", err.message);
    // The code only: the value is not judged by a kind nobody declared.
    let messages: Vec<(String, String)> = err.data["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m["field"].as_str().unwrap().to_string(),
                m["message"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    assert_eq!(
        messages,
        vec![("code".to_string(), param_text(UNDECLARED_NORM))]
    );
    // Nothing is written.
    let listed = t.ok("norms.versions.list", json!({"code": UNDECLARED_NORM}));
    assert_eq!(listed, json!([]));
    // The engine API refuses it too, whoever calls it.
    let e = t
        .try_write(|ctx| {
            ctx.set_norm_version(&engine::norms::NormVersion::new(
                UNDECLARED_NORM,
                date("2026-01-01"),
                None,
                "1",
                Default::default(),
                "",
            ))
        })
        .unwrap_err();
    assert!(e.to_string().contains(&param_text(UNDECLARED_NORM)), "{e}");
}

#[test]
fn a_declared_parameter_is_written_as_before() {
    let (mut t, _) = app();
    t.ok(
        "norms.versions.set",
        json!({"code": "min_wage", "validFrom": "2031-01-01", "value": "20000.00"}),
    );
    let v = t.read(|ctx| engine::testing::norm(ctx, "min_wage", date("2031-02-01")));
    assert_eq!(v.to_string(), "20000.00");
}

#[test]
fn a_value_of_an_undeclared_parameter_already_in_the_base_is_read() {
    let (mut t, _) = app();
    // A database of an older program: the value was written when the code was not checked.
    sql(
        &mut t,
        &format!(
            "INSERT INTO pri_core_norm_versions(code, valid_from, origin, status, valid_to, value, article)
         VALUES ('{UNDECLARED_NORM}', '2025-01-01', 'USER', 'ENACTED', NULL, '7', 'Стара база')"
        ),
    );
    let listed = t.ok("norms.versions.list", json!({"code": UNDECLARED_NORM}));
    assert_eq!(listed.as_array().map(Vec::len), Some(1), "{listed}");
    assert_eq!(listed[0]["value"], "7");
    let v = t.read(|ctx| engine::testing::norm(ctx, UNDECLARED_NORM, date("2026-01-01")));
    assert_eq!(v.to_string(), "7");
}

#[test]
fn a_record_of_an_undeclared_information_register_is_refused() {
    let (mut t, org) = app();
    // The declared register is written by its owner.
    t.ok(
        "testWriter.info.set",
        json!({"org": org, "register": DECLARED_INFO}),
    );
    assert_eq!(info_count(&t, DECLARED_INFO), 1);
    // A register nobody declares is not.
    let err = t
        .call(
            "testWriter.info.set",
            json!({"org": org, "register": UNDECLARED_INFO}),
        )
        .unwrap_err();
    assert_eq!(err.code, 1006, "{}", err.message);
    assert_eq!(err.message, info_text(UNDECLARED_INFO));
    assert_eq!(info_count(&t, UNDECLARED_INFO), 0);
}

#[test]
fn a_posting_recording_an_undeclared_information_register_is_refused() {
    let (mut t, org) = app();
    let doc = t.doc_json(
        "test_info_doc",
        org,
        "2026-03-05",
        json!({"register": UNDECLARED_INFO}),
        json!({}),
    );
    let err = t
        .call("doc.save", json!({"doc": doc, "post": true}))
        .unwrap_err();
    assert_eq!(err.code, 1006, "{}", err.message);
    assert!(
        err.message.contains(&info_text(UNDECLARED_INFO)),
        "{}",
        err.message
    );
    assert_eq!(info_count(&t, UNDECLARED_INFO), 0);
    // The declared one is recorded.
    t.post_doc(
        "test_info_doc",
        org,
        "2026-03-05",
        json!({"register": DECLARED_INFO}),
        json!({}),
    );
    assert_eq!(info_count(&t, DECLARED_INFO), 1);
}

#[test]
fn records_of_an_undeclared_register_already_in_the_base_are_read_and_deleted() {
    let (mut t, org) = app();
    sql(
        &mut t,
        &format!(
        "INSERT INTO pri_core_info_records(register, org_id, period, d1, d2, d3, value, recorder_id, author)
         VALUES ('{UNDECLARED_INFO}', '{org}', '2025-06-01', NULL, NULL, NULL, '{{\"note\":\"стара\"}}', NULL,
                 (SELECT id FROM sys_core_module_versions WHERE code = 'engine'))"
    ));
    let rec = t.read(|ctx| ctx.slice_last(UNDECLARED_INFO, Some(&org), date("2026-01-01"), &[]));
    assert_eq!(rec.map(|r| r.value), Some(json!({"note": "стара"})));
    let history = t.read(|ctx| ctx.info_history(UNDECLARED_INFO, Some(&org), &[]));
    assert_eq!(history.len(), 1);
    // Removing an old record is not a new write.
    let gone = t.write(|ctx| {
        ctx.delete_info_records(
            UNDECLARED_INFO,
            Some(&org),
            date("2025-06-01"),
            engine::info::InfoSource::Any,
        )
    });
    assert_eq!(gone, 1);
    assert_eq!(info_count(&t, UNDECLARED_INFO), 0);
}
