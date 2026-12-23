//! The authorship of a write (`engine::platform::ledger::writer::author`): every ledger entry,
//! register movement, information register record and document version names the module and module
//! version that wrote it. The platform's writer sets this, and a module cannot. The database
//! rejects a row without an author. A row that an extension contributes belongs to the extension. A
//! newer version of a module writes under its own row and leaves the rows of the older one as they
//! are. A repost or an unposting never drops the rows of a module that the build lacks (the mode
//! «модуль відсутній»).

use engine::extension::{Anchor, Draft, Extension, Moves, Read, RegisterKey};
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::typed::{ByCap, DocFields, InfoRecordValue, NoTables, RegisterRecord};
use pretty_assertions::assert_eq;
use rusqlite::Connection;

/// The capability of the payment the extension extends.
const AUTH_PAY: Capability = Capability::new("AUTH_PAY");

/// What the extension reads of a payment.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AuthPayView {
    #[field(label = "Сума", default)]
    pub amount: Amount,
}

engine::cap_kind!(
    /// A test payment accessed through [`AuthPayView`].
    pub AuthPay = AUTH_PAY, view = AuthPayView
);

/// A test module of a given version.
struct As<F: Fn(&mut ModuleBuilder<'_>)>(&'static str, &'static str, F);

impl<F: Fn(&mut ModuleBuilder<'_>)> Module for As<F> {
    fn manifest(&self) -> Manifest {
        Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version(self.1)
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.2)(m)
    }
}

/// The register of the payment's owner.
fn own_register() -> RegisterDef {
    RegisterDef::balance("auth_own", "Регістр власника")
        .dim("note", "Примітка", None)
        .resource("amount", "Сума", ResourceKind::Amount)
}

/// The register of the extension's module.
fn ext_register() -> RegisterDef {
    RegisterDef::balance("auth_ext", "Регістр розширення")
        .dim("note", "Примітка", None)
        .resource("amount", "Сума", ResourceKind::Amount)
}

/// The record of [`ext_register`], the type by which `MOVES` names it.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(code = "auth_ext", label = "Регістр розширення", balance)]
pub struct AuthExt {
    #[dim(label = "Примітка")]
    pub note: String,
    #[resource(label = "Сума")]
    pub amount: Amount,
}

/// The record of the information register of the extension's module: a payment note.
#[derive(RegisterRecord, Debug, Clone, PartialEq)]
#[register(
    code = "auth_ext_note",
    label = "Примітка розширення",
    info, overlap = exclusive, class = closing_input,
    org_scoped
)]
pub struct AuthExtNote {
    #[dim(label = "Примітка")]
    pub note: String,
    #[value(label = "Сума")]
    pub amount: String,
}

/// The payment of the owner: an entry, a movement of its register and a record of its
/// information register.
fn payment() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of("auth_pay", "Тестовий платіж", "Тестові платежі")
            .field(FieldMeta::amount("amount", "Сума").required())
            .moves(&["auth_own"])
            .capability(AUTH_PAY),
        |_ctx, doc| {
            let amount = doc.header.get_amount("amount")?;
            let mut set = MovementSet::new();
            set.entry(GlEntry::new("92", "631", amount));
            set.movement(
                RegMovement::receipt("auth_own")
                    .dim("note", "власник")
                    .amount("amount", amount),
            );
            set.info(InfoWrite {
                register: "auth_rate".into(),
                org: Some(doc.org),
                period: doc.date,
                dims: vec![],
                value: json!({"amount": amount.to_string()}),
            });
            Ok(set)
        },
    )
}

/// The field the extension adds to the payment.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct AuthNote {
    #[field(label = "Примітка модуля")]
    pub note: Option<String>,
}

impl Extension for AuthNote {
    type On = ByCap<AuthPay>;
    type Fields = Self;
    type Tables = NoTables;
    const ANCHOR: Anchor = Anchor::After("amount");
    const MOVES: &'static [RegisterKey] = &[
        RegisterKey::of::<AuthExt>(),
        RegisterKey::info::<AuthExtNote>(),
    ];

    fn contribute(
        _r: &PostingCtx<'_>,
        on: &Read<Self>,
        ext: &Draft<Self>,
        out: &mut Moves<Self>,
    ) -> Result<()> {
        if let (Some(note), Some(amount)) = (&ext.note, on.view.amount) {
            out.movement(
                RegMovement::expense("auth_ext")
                    .dim("note", note.as_str())
                    .amount("amount", amount),
            )?;
            // A record in its own information register is the extension's too (`info_by`).
            out.info(InfoWrite {
                register: "auth_ext_note".into(),
                org: Some(on.doc.org),
                period: on.doc.date,
                dims: vec![note.clone()],
                value: json!({"amount": amount.to_string()}),
            })?;
        }
        Ok(())
    }
}

/// The payment's owner of version `version`.
fn owner(version: &'static str) -> impl Module {
    As("auth_owner", version, |m| {
        m.register(own_register());
        m.register(
            engine::InfoRegisterDef::new(
                "auth_rate",
                "Ставка власника",
                engine::Overlap::Exclusive,
                engine::typed::DataClass::Protected,
            )
            .value(FieldMeta::string("amount", "Сума")),
        );
        m.document(payment());
    })
}

/// The extension's module.
fn extension() -> impl Module {
    As("auth_extension", "0.3.0", |m| {
        m.register(ext_register());
        m.register(AuthExtNote::info_def());
        m.extend::<AuthNote>();
    })
}

/// The application with owner version `version`, with or without the extension.
fn app(version: &'static str, with_extension: bool) -> TestApp {
    let b = TestApp::builder().module(owner(version));
    if with_extension {
        b.module(extension()).build()
    } else {
        b.build()
    }
}

/// Opens the database of `conn` with `app`, as the server opens a file with another build.
fn reopen(app: &engine::App, conn: &mut Connection) {
    app.prepare_connection(conn).expect("prepare");
    app.init(conn).expect("the base opens");
}

/// The rows of the books of `doc`: `(table, what, module, version)`, sorted.
fn authors_of(conn: &Connection, doc: &Id) -> Vec<(String, String, String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT t, what, v.code, v.version FROM (
                 SELECT 'gl' AS t, dr_account || '/' || cr_account AS what, author
                   FROM led_core_gl_entries WHERE recorder_id = ?1
                 UNION ALL SELECT 'reg', register, author
                   FROM led_core_reg_movements WHERE recorder_id = ?1
                 UNION ALL SELECT 'info', register, author
                   FROM pri_core_info_records WHERE recorder_id = ?1)
               JOIN sys_core_module_versions v ON v.id = author
              ORDER BY 1, 2",
        )
        .unwrap();
    stmt.query_map([doc], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// The versions of `doc`: `(version, module, version of the module)`.
fn version_authors(conn: &Connection, doc: &Id) -> Vec<(i64, String, String)> {
    let mut stmt = conn
        .prepare(
            "SELECT d.version, v.code, v.version FROM pri_core_document_versions d
               JOIN sys_core_module_versions v ON v.id = d.author
              WHERE d.doc_id = ?1 ORDER BY d.version",
        )
        .unwrap();
    stmt.query_map([doc], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

fn row(t: &str, what: &str, module: &str, version: &str) -> (String, String, String, String) {
    (t.into(), what.into(), module.into(), version.into())
}

/// Posts a payment of 100.00 with the note `note` of the extension.
fn pay(t: &mut TestApp, org: Id, date: &str, note: Option<&str>) -> Id {
    let mut header = json!({"amount": "100.00"});
    if let Some(n) = note {
        header["note"] = json!(n);
    }
    let doc = t.doc_json("auth_pay", org, date, header, json!({}));
    let saved = t.ok("doc.save", json!({"doc": doc, "post": true}));
    Id::parse(saved["id"].as_str().unwrap()).unwrap()
}

/// A document's rows name the module of its type and that module's version, and so does the
/// document version. A movement contributed by another module's extension belongs to that module,
/// and `doc.movements.get` lists both («хто записав»).
#[test]
fn every_row_names_the_module_and_the_version_that_wrote_it() {
    let mut t = app("1.0.0", true);
    let org = t.org("ТОВ «Автори»");
    let doc = pay(&mut t, org, "2026-03-03", Some("модуль"));
    assert_eq!(
        authors_of(&t.conn, &doc),
        vec![
            row("gl", "92/631", "auth_owner", "1.0.0"),
            row("info", "auth_ext_note", "auth_extension", "0.3.0"),
            row("info", "auth_rate", "auth_owner", "1.0.0"),
            row("reg", "auth_ext", "auth_extension", "0.3.0"),
            row("reg", "auth_own", "auth_owner", "1.0.0"),
        ]
    );
    assert_eq!(
        version_authors(&t.conn, &doc),
        vec![(1, "auth_owner".into(), "1.0.0".into())]
    );
    let movements = t.ok("doc.movements.get", json!({"id": doc}));
    assert_eq!(
        movements["authors"],
        json!([
            {"code": "auth_extension", "label": "auth_extension", "version": "0.3.0"},
            {"code": "auth_owner", "label": "auth_owner", "version": "1.0.0"},
        ])
    );
    let history = t.ok("doc.version.list", json!({"id": doc}));
    assert_eq!(
        history[0]["module"],
        json!({"code": "auth_owner", "label": "auth_owner", "version": "1.0.0"})
    );
}

/// The core writes as `engine` with the build's version: a manual operation and a record of the
/// core API.
#[test]
fn the_core_writes_as_the_engine_of_the_build() {
    let mut t = TestApp::new();
    let org = t.org("ТОВ «Ядро»");
    let doc = t.manual(org, "2026-01-15", &[("361", "703", "1000")]);
    let release = engine::App::release();
    for (_, _, module, version) in authors_of(&t.conn, &doc) {
        assert_eq!((module.as_str(), version.as_str()), ("engine", release));
    }
    assert!(!authors_of(&t.conn, &doc).is_empty());
    // A record of the core API (the accounting policy) is written by the core.
    let mut policy = t.ok("policy.get", json!({"org": org, "date": "2026-02-01"}));
    let object = policy.as_object_mut().unwrap();
    for key in ["validFrom", "org", "warnings"] {
        object.remove(key);
    }
    t.write(|ctx| {
        engine::testing::raw(ctx).set_core_info(
            engine::info::ACCOUNTING_POLICY,
            Some(&org),
            engine::testing::date("2026-02-01"),
            &[],
            policy.clone(),
        )
    });
    let author: (String, String) = t
        .conn
        .query_row(
            "SELECT v.code, v.version FROM pri_core_info_records r
               JOIN sys_core_module_versions v ON v.id = r.author
              WHERE r.register = 'accounting_policy' AND r.period = '2026-02-01'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(author, ("engine".to_string(), release.to_string()));
}

/// Every row has an author: the database rejects a row of the books without one, or with an author
/// it does not know (the schema enforces this invariant, not a convention).
#[test]
fn a_row_without_an_author_is_refused_by_the_base() {
    let mut t = app("1.0.0", false);
    let org = t.org("ТОВ «Автори»");
    let doc = pay(&mut t, org, "2026-03-03", None);
    let copy = |author: &str| {
        format!(
            "INSERT INTO led_core_gl_entries(recorder_id, line_no, source, org_id, date, seq,
                 dr_account, cr_account, amount, author)
             SELECT recorder_id, 99, source, org_id, date, seq, dr_account, cr_account, amount, {author}
               FROM led_core_gl_entries WHERE recorder_id = '{doc}' LIMIT 1"
        )
    };
    let without = engine::testing::unguarded(|| t.conn.execute_batch(&copy("NULL")));
    assert!(
        without
            .unwrap_err()
            .to_string()
            .contains("NOT NULL constraint failed: led_core_gl_entries.author"),
    );
    let unknown = engine::testing::unguarded(|| t.conn.execute_batch(&copy("987654")));
    assert!(
        unknown
            .unwrap_err()
            .to_string()
            .contains("FOREIGN KEY constraint failed"),
    );
    for table in [
        "led_core_gl_entries",
        "led_core_reg_movements",
        "pri_core_info_records",
        "pri_core_document_versions",
    ] {
        let without: i64 = t
            .conn
            .query_row(
                &format!("SELECT count(*) FROM {table} WHERE author IS NULL"),
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(without, 0, "{table}");
    }
}

/// A newer version of a module writes under its own row: the rows of the older version stay with it
/// until they are written again (a repost rewrites the document's rows), and the database keeps
/// both versions.
#[test]
fn a_newer_version_writes_under_its_own_row() {
    let mut t = app("1.0.0", false);
    let org = t.org("ТОВ «Автори»");
    let first = pay(&mut t, org, "2026-03-03", None);
    let second = pay(&mut t, org, "2026-03-04", None);
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());
    let newer = app("1.1.0", false).app;
    reopen(&newer, &mut conn);
    let repost = newer.call(&mut conn, "doc.post", json!({"id": second}));
    assert!(repost.is_ok(), "{repost:?}");
    assert!(
        authors_of(&conn, &first)
            .iter()
            .all(|(_, _, m, v)| m == "auth_owner" && v == "1.0.0"),
        "{:?}",
        authors_of(&conn, &first)
    );
    assert!(
        authors_of(&conn, &second)
            .iter()
            .all(|(_, _, m, v)| m == "auth_owner" && v == "1.1.0"),
        "{:?}",
        authors_of(&conn, &second)
    );
    assert_eq!(
        version_authors(&conn, &second),
        vec![
            (1, "auth_owner".into(), "1.0.0".into()),
            (2, "auth_owner".into(), "1.1.0".into()),
        ]
    );
    let versions: Vec<String> = conn
        .prepare(
            "SELECT version FROM sys_core_module_versions WHERE code = 'auth_owner' ORDER BY id",
        )
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(versions, vec!["1.0.0", "1.1.0"]);
}

/// The mode «модуль відсутній» for a module that writes the books: in a build without the
/// extension's module, a payment with a movement that this module wrote is neither reposted nor
/// unposted, because the movement would be lost; the error names the module and its version. A
/// payment without its movement reposts as usual, and once the module is back, the payment reposts
/// again.
#[test]
fn the_rows_of_an_absent_module_are_not_dropped() {
    let mut t = app("1.0.0", true);
    let org = t.org("ТОВ «Автори»");
    let with_note = pay(&mut t, org, "2026-03-03", Some("модуль"));
    let plain = pay(&mut t, org, "2026-03-04", None);
    let before = authors_of(&t.conn, &with_note);
    let mut conn = std::mem::replace(&mut t.conn, store::open_in_memory().unwrap());

    let bare = app("1.0.0", false).app;
    reopen(&bare, &mut conn);
    for method in ["doc.post", "doc.unpost"] {
        let e = bare
            .call(&mut conn, method, json!({"id": with_note}))
            .unwrap_err()
            .to_string();
        assert!(
            e.contains("модуль «auth_extension» версії 0.3.0, якого немає в цій збірці"),
            "{method}: {e}"
        );
    }
    assert_eq!(authors_of(&conn, &with_note), before);
    let repost = bare.call(&mut conn, "doc.post", json!({"id": plain}));
    assert!(repost.is_ok(), "{repost:?}");

    let back = app("1.0.0", true).app;
    reopen(&back, &mut conn);
    let repost = back.call(&mut conn, "doc.post", json!({"id": with_note}));
    assert!(repost.is_ok(), "{repost:?}");
    assert_eq!(authors_of(&conn, &with_note), before);
}
