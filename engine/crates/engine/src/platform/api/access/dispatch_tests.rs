//! The dispatcher and the access of methods: a role source of the test gives users their roles, as
//! the role store does.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use rusqlite::Connection;
use serde_json::{Value, json};

use super::spec::{Access, AgentPolicy, Target};
use super::{RoleSource, UserRoles};
use crate::accounting::access::PERIOD_LOCK;
use crate::ctx::{Actor, ReadCtx, WriteCtx};
use crate::error::Result;
use crate::platform::access::{DocAction, ProcAction, RoleRow};
use crate::testing::{TestApp, TestAppBuilder};
use crate::usecase::{Command, DryRun, NoInput, Query, WriteEffect};
use crate::users::{AgentGrant, TokenAccess};

/// The roles of a test database and the roles of each user.
#[derive(Default)]
struct Roles {
    users: Mutex<HashMap<kernel::Id, Vec<String>>>,
}

fn row(code: &str, label: &str, includes: &[&str], grants: &[&str]) -> RoleRow {
    RoleRow {
        key: code.into(),
        code: code.into(),
        label: label.into(),
        includes: includes.iter().map(|s| (*s).to_string()).collect(),
        grants: grants.iter().map(|s| (*s).to_string()).collect(),
    }
}

impl RoleSource for Roles {
    fn roles(&self, _conn: &Connection, user: &kernel::Id) -> Result<Option<UserRoles>> {
        let rows = vec![
            row("administrator", "Адміністратор", &[], &["*"]),
            row("locker", "Хто ставить дату заборони", &["period_lock"], &[]),
            row(
                "reader",
                "Читач ручних операцій",
                &[],
                &["document:manual_operation:READ"],
            ),
            row("nobody", "Без прав", &[], &[]),
            row(
                "counterparties",
                "Читач контрагентів",
                &[],
                &["catalog:counterparty:READ"],
            ),
        ];
        let assigned = self
            .users
            .lock()
            .map_err(|_| crate::error::Error::internal("roles"))?
            .get(user)
            .cloned()
            .unwrap_or_default();
        Ok(Some(UserRoles { rows, assigned }))
    }
}

struct Lock;
impl Query for Lock {
    const NAME: &'static str = "test.lock";
    const DESCRIPTION: &'static str = "Право дати заборони";
    const ACCESS: Access = Access::special(&PERIOD_LOCK);
    /// It reads the access of the caller only.
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = Value;
    fn execute(&self, _input: NoInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let roles: Vec<String> = ctx
            .access()
            .roles()
            .iter()
            .map(|r| r.code.clone())
            .collect();
        Ok(json!({"roles": roles, "all": ctx.access().is_all()}))
    }
}

crate::input! {
    pub struct IdInput {
        id: ["required", "uuid"],
    }
}

struct DocRead;
impl Query for DocRead {
    const NAME: &'static str = "test.docRead";
    const DESCRIPTION: &'static str = "Перегляд документа";
    const ACCESS: Access = Access::document(DocAction::Read, Target::Id("id"));
    type Speed = crate::usecase::Fast;
    type Input = IdInput;
    type Output = Value;
    fn execute(&self, input: IdInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(ctx.document(&input.id)?.number))
    }
}

crate::input! {
    pub struct SourceInput {
        source: ["required", "uuid"],
    }
}

/// A method with a param that names an object besides its target (a form command with the receipt
/// to fill from, «на підставі»); its own permission is a special one.
struct WithSource;
impl Query for WithSource {
    const NAME: &'static str = "test.withSource";
    const DESCRIPTION: &'static str = "Метод з параметром-посиланням";
    const ACCESS: Access = Access::special(&PERIOD_LOCK);
    type Speed = crate::usecase::Fast;
    type Input = SourceInput;
    type Output = Value;
    fn execute(&self, _input: SourceInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

/// The same, but the method itself filters the objects of `source` by access.
struct FiltersSource;
impl Query for FiltersSource {
    const NAME: &'static str = "test.filtersSource";
    const DESCRIPTION: &'static str = "Метод, що сам відбирає об'єкти параметра";
    const ACCESS: Access = Access::special(&PERIOD_LOCK);
    const FILTERED_REFS: &'static [&'static str] = &["source"];
    type Speed = crate::usecase::Fast;
    type Input = SourceInput;
    type Output = Value;
    fn execute(&self, _input: SourceInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

struct DocWrite;
impl Command for DocWrite {
    const NAME: &'static str = "test.docWrite";
    const DESCRIPTION: &'static str = "Зміна документа";
    const ACCESS: Access = Access::document(DocAction::Edit, Target::Id("id"));
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = IdInput;
    type Output = bool;
    fn execute(&self, _input: IdInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

struct Derived;
impl Query for Derived {
    const NAME: &'static str = "test.derived";
    const DESCRIPTION: &'static str = "Область системи";
    const ACCESS: Access = Access::Public;
    const AGENT: AgentPolicy = AgentPolicy::ByEffect;
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = Value;
    fn execute(&self, _input: NoInput, ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        let inside = crate::platform::acting::as_system(|| ctx.access().is_all());
        Ok(json!({"caller": ctx.access().is_all(), "system": inside}))
    }
}

/// A resolver of the core: the permission comes from the data of the call.
fn lock_when_asked(
    _ctx: &ReadCtx<'_>,
    params: &Value,
) -> Result<Vec<crate::platform::access::PermCode>> {
    Ok(if params["lock"] == true {
        vec![crate::platform::access::Perm::special(&PERIOD_LOCK).code()]
    } else {
        Vec::new()
    })
}

crate::input! {
    /// The param the resolver reads: a param of the method like any other (strict params).
    #[derive(Debug)]
    pub struct LockInput {
        lock: "boolean",
    }
}

struct Resolved;
impl Query for Resolved {
    const NAME: &'static str = "test.resolved";
    const DESCRIPTION: &'static str = "Право з даних";
    const ACCESS: Access = Access::resolve(lock_when_asked);
    type Speed = crate::usecase::Fast;
    type Input = LockInput;
    type Output = Value;
    fn execute(&self, _input: LockInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

fn builder(roles: Arc<Roles>) -> TestAppBuilder {
    TestApp::builder()
        .configure_core(move |c| {
            c.role_source(Arc::clone(&roles) as Arc<dyn RoleSource>);
        })
        .configure(|m| {
            let mut app = m.app().core();
            app.usecase(Lock)
                .usecase(DocRead)
                .usecase(DocWrite)
                .usecase(Derived)
                .usecase(Resolved)
                .usecase(WithSource)
                .usecase(FiltersSource);
        })
}

/// A user of the test with the roles `roles`.
fn person(t: &mut TestApp, roles: &Roles, name: &str, codes: &[&str]) -> Actor {
    let a = t.user(name);
    if let Ok(mut users) = roles.users.lock() {
        users.insert(a.user_id, codes.iter().map(|s| (*s).to_string()).collect());
    }
    a
}

#[test]
fn without_a_store_of_roles_every_person_is_the_administrator() {
    let mut t = TestApp::builder()
        .configure(|m| {
            let mut app = m.app().core();
            app.usecase(Lock);
        })
        .build();
    let anna = t.user("Анна Коваль");
    let r = t.call_as(&anna, "test.lock", json!({})).unwrap();
    assert_eq!(r, json!({"roles": ["administrator"], "all": true}));
}

#[test]
fn a_special_permission_is_checked_before_the_handler_with_the_text_of_1007() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let ok = person(&mut t, &roles, "Олена Бондар", &["locker"]);
    let r = t.call_as(&ok, "test.lock", json!({})).unwrap();
    assert_eq!(r, json!({"roles": ["locker"], "all": false}));
    let no = person(&mut t, &roles, "Іван Мельник", &["reader"]);
    let e = t.call_as(&no, "test.lock", json!({})).unwrap_err();
    assert_eq!(e.code, 1007);
    assert_eq!(
        e.message,
        "Немає права «Дата заборони змін». Ваші ролі: Читач ручних операцій. Право дають ролі «Адміністратор», «Хто ставить дату заборони». Зверніться до адміністратора бази."
    );
    assert_eq!(e.data["kind"], "FORBIDDEN");
    assert_eq!(e.data["reason"], "NO_PERMISSION");
    assert_eq!(e.data["method"], "test.lock");
    assert_eq!(e.data["permission"], "special:period_lock");
    assert_eq!(
        e.data["roles"],
        json!([{"code": "reader", "label": "Читач ручних операцій"}])
    );
    assert_eq!(e.data["grantedBy"][1]["code"], "locker");
    // Without roles: the text for a user nobody has given rights yet.
    let empty = person(&mut t, &roles, "Петро Шевчук", &[]);
    let e = t.call_as(&empty, "test.lock", json!({})).unwrap_err();
    assert_eq!(
        e.message,
        "Вам ще не надано прав у цій базі. Зверніться до адміністратора бази."
    );
}

#[test]
fn the_object_part_reads_the_type_of_the_document_and_says_nothing_of_it() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.manual(org, "2026-03-10", &[("301", "401", "100")]);
    let reader = person(&mut t, &roles, "Олена Бондар", &["reader"]);
    let number = t
        .call_as(&reader, "test.docRead", json!({"id": doc}))
        .unwrap();
    assert!(number.as_str().is_some_and(|n| !n.is_empty()));
    let locker = person(&mut t, &roles, "Іван Мельник", &["locker"]);
    let e = t
        .call_as(&locker, "test.docRead", json!({"id": doc}))
        .unwrap_err();
    assert_eq!(e.code, 1007);
    assert_eq!(e.data["object"]["code"], "manual_operation");
    assert_eq!(
        e.data["action"],
        json!({"code": "READ", "label": "Перегляд"})
    );
    assert!(
        e.message
            .starts_with("Немає права «Перегляд» для документів «"),
        "{}",
        e.message
    );
    // The refusal names neither the number nor the document date.
    assert!(
        !e.message.contains(number.as_str().unwrap_or("-")),
        "{}",
        e.message
    );
    // An id that matches no document gets the handler's response (1004), not a rejection.
    let e = t
        .call_as(&locker, "test.docRead", json!({"id": kernel::Id::new()}))
        .unwrap_err();
    assert_eq!(e.code, 1004);
    // A missing parameter is the validation's answer.
    assert_eq!(
        t.call_as(&locker, "test.docRead", json!({}))
            .unwrap_err()
            .code,
        1001
    );
}

#[test]
fn the_permission_of_the_person_is_refused_before_the_level_of_the_token() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.manual(org, "2026-03-10", &[("301", "401", "100")]);
    let mut reader = person(&mut t, &roles, "Олена Бондар", &["reader"]);
    reader.agent = Some(AgentGrant::stored("t1", TokenAccess::Read));
    // The user may not edit: the role is named first, not the token.
    let e = t
        .call_as(&reader, "test.docWrite", json!({"id": doc}))
        .unwrap_err();
    assert_eq!(e.data["reason"], "NO_PERMISSION", "{}", e.data);
    // The user may read, and so may the token.
    assert!(
        t.call_as(&reader, "test.docRead", json!({"id": doc}))
            .is_ok()
    );
    // An administrator with a token `READ`: the token refuses the write.
    let mut admin = person(&mut t, &roles, "Анна Коваль", &["administrator"]);
    admin.agent = Some(AgentGrant::stored("t2", TokenAccess::Read));
    let e = t
        .call_as(&admin, "test.docWrite", json!({"id": doc}))
        .unwrap_err();
    assert_eq!(e.data["reason"], "READ_ONLY", "{}", e.data);
}

/// A param that names a document or a catalog item is a route to it, just as a body field is: it
/// needs `READ` on the document or `CHOOSE` on the item, whatever access the method declares (here
/// a special permission).
#[test]
fn a_param_naming_an_object_needs_its_read_or_choose() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let org = t.org("ТОВ «Тест»");
    let doc = t.manual(org, "2026-03-10", &[("301", "401", "100")]);
    let counterparty = t.counterparty("ТОВ «Постачальник»");
    let locker = person(&mut t, &roles, "Іван Мельник", &["locker"]);
    // The document: `READ` of its type, without its number in the refusal.
    let e = t
        .call_as(&locker, "test.withSource", json!({"source": doc}))
        .unwrap_err();
    assert_eq!(e.code, 1007);
    assert_eq!(e.data["permission"], "document:manual_operation:READ");
    // The catalog item: what a choice of it needs.
    let e = t
        .call_as(&locker, "test.withSource", json!({"source": counterparty}))
        .unwrap_err();
    assert_eq!(e.code, 1007);
    assert_eq!(e.data["permission"], "catalog:counterparty:CHOOSE");
    // The organization: every user may choose it (the brick «Базовий доступ»).
    t.call_as(&locker, "test.withSource", json!({"source": org}))
        .unwrap();
    // An id of no stored object is left to the handler.
    t.call_as(
        &locker,
        "test.withSource",
        json!({"source": kernel::Id::new()}),
    )
    .unwrap();
    // With the rights: the call.
    let both = person(
        &mut t,
        &roles,
        "Олена Бондар",
        &["locker", "reader", "counterparties"],
    );
    t.call_as(&both, "test.withSource", json!({"source": doc}))
        .unwrap();
    t.call_as(&both, "test.withSource", json!({"source": counterparty}))
        .unwrap();
    // A param the method filters itself (`Query::FILTERED_REFS`): no refusal.
    t.call_as(&locker, "test.filtersSource", json!({"source": doc}))
        .unwrap();
}

/// The input rules turn a number into a text, so the handler would run on an object the check has
/// not seen: a param the access is read from is refused when it is not a text.
#[test]
fn a_param_of_the_access_that_is_not_a_text_is_refused() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let reader = person(&mut t, &roles, "Іван Мельник", &["reader"]);
    // The history of an account needs `audit`, whatever the type of its code.
    let history = |id: Value| json!({"entity": "ACCOUNT", "entityId": id});
    let e = t
        .call_as(&reader, "audit.entry.list", history(json!("311")))
        .unwrap_err();
    assert_eq!(e.code, 1007);
    for (method, params, field) in [
        ("audit.entry.list", history(json!(311)), "entityId"),
        (
            "audit.entry.list",
            json!({"entity": 7, "entityId": "311"}),
            "entity",
        ),
        ("test.docRead", json!({"id": 311}), "id"),
        ("catalog.list", json!({"type": true}), "type"),
        ("user.agentToken.list", json!({"user": 311}), "user"),
        ("report.run", json!({"code": 311}), "code"),
    ] {
        let e = t.call_as(&reader, method, params).unwrap_err();
        assert_eq!(e.code, 1001, "{method}: {}", e.message);
        assert_eq!(e.data["messages"][0]["field"], field, "{method}");
        assert_eq!(e.data["messages"].as_array().map(Vec::len), Some(1));
    }
}

#[test]
fn a_resolver_of_the_core_reads_the_permission_from_the_data() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let reader = person(&mut t, &roles, "Олена Бондар", &["reader"]);
    assert!(
        t.call_as(&reader, "test.resolved", json!({"lock": false}))
            .is_ok()
    );
    let e = t
        .call_as(&reader, "test.resolved", json!({"lock": true}))
        .unwrap_err();
    assert_eq!(e.data["permission"], "special:period_lock");
    let locker = person(&mut t, &roles, "Іван Мельник", &["locker"]);
    assert!(
        t.call_as(&locker, "test.resolved", json!({"lock": true}))
            .is_ok()
    );
}

#[test]
fn derived_code_works_in_the_scope_of_the_system() {
    let roles = Arc::new(Roles::default());
    let mut t = builder(Arc::clone(&roles)).build();
    let locker = person(&mut t, &roles, "Олена Бондар", &["locker"]);
    let r = t.call_as(&locker, "test.derived", json!({})).unwrap();
    assert_eq!(r, json!({"caller": false, "system": true}));
}

struct Run;
impl Command for Run {
    const NAME: &'static str = "test.run";
    const DESCRIPTION: &'static str = "Запуск обробки";
    const ACCESS: Access = Access::processor("test.screen", ProcAction::Run);
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    type Input = NoInput;
    type Output = bool;
    fn execute(&self, _input: NoInput, _ctx: &mut WriteCtx<'_>) -> Result<bool> {
        Ok(true)
    }
}

struct RunRead;
impl Query for RunRead {
    const NAME: &'static str = "test.runRead";
    const DESCRIPTION: &'static str = "Запуск, що лише читає";
    const ACCESS: Access = Access::processor("test.missing", ProcAction::Run);
    type Speed = crate::usecase::Fast;
    type Input = NoInput;
    type Output = Value;
    fn execute(&self, _input: NoInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

struct BadTarget;
impl Query for BadTarget {
    const NAME: &'static str = "test.badTarget";
    const DESCRIPTION: &'static str = "Ціль без параметра";
    const ACCESS: Access = Access::document(DocAction::Read, Target::Id("doc"));
    type Speed = crate::usecase::Fast;
    type Input = IdInput;
    type Output = Value;
    fn execute(&self, _input: IdInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

#[test]
fn the_access_of_a_method_is_checked_by_build() {
    let err = TestApp::builder()
        .configure(|m| {
            let mut app = m.app().core();
            app.usecase(RunRead).usecase(BadTarget);
        })
        .build_error();
    assert!(
        err.contains("обробку «test.missing» не зареєстровано"),
        "{err}"
    );
    assert!(
        err.contains("дія «RUN» обробки «test.missing» — лише для методу, що записує"),
        "{err}"
    );
    assert!(
        err.contains("параметра «doc», який називає доступ, немає у вхідній схемі"),
        "{err}"
    );
}

#[test]
fn a_processor_gets_run_when_a_method_declares_it() {
    use crate::app::Menu;
    use crate::platform::meta::sections::ProcessorMeta;
    let t = TestApp::builder()
        .configure(|m| {
            m.menu(Menu::processor(
                ProcessorMeta::new("test.screen", "Екран", "main", 1).method("test.run"),
            ));
            let mut app = m.app().core();
            app.usecase(Run);
        })
        .build();
    let catalog = t.app.access_catalog();
    let run = crate::platform::access::PermCode::processor("test.screen", ProcAction::Run);
    let view = crate::platform::access::PermCode::processor("test.screen", ProcAction::View);
    assert!(catalog.index(&run).is_some());
    assert_eq!(catalog.implied(&run), std::slice::from_ref(&view));
}

#[test]
fn x_access_and_x_agent_are_published() {
    let roles = Arc::new(Roles::default());
    let t = builder(roles).build();
    let doc = crate::platform::api::openrpc::document(&t.app);
    let method = |name: &str| -> Value {
        doc.openrpc["methods"]
            .as_array()
            .and_then(|ms| ms.iter().find(|m| m["name"] == name))
            .cloned()
            .unwrap_or(Value::Null)
    };
    assert_eq!(method("test.lock")["x-access"], "special:period_lock");
    assert_eq!(method("test.docRead")["x-access"], "document:{id}:READ");
    assert_eq!(method("meta.model")["x-access"], "anonymous");
    assert_eq!(method("user.agentToken.list")["x-agent"], "NEVER");
    assert!(method("test.lock").get("x-agent").is_none());
    assert!(doc.openrpc.get("x-guides").is_some());
    assert!(doc.published().get("x-guides").is_none());
}

/// A test platform kind: reporting forms spelled in capitals (`J0200126`).
static FORMS: crate::platform::access::ObjectKind = crate::platform::access::ObjectKind::new(
    "testform",
    "Форма",
    &[crate::platform::access::KindAction {
        code: "VIEW",
        label: "Перегляд",
        level: crate::platform::access::Level::View,
    }],
    &[],
    |_| {
        vec![crate::platform::access::KindObject {
            code: "J0200126".into(),
            label: "Декларація".into(),
            module: crate::platform::manifest::ModuleId::ENGINE,
            sections: vec!["main".into()],
        }]
    },
);

crate::input! {
    pub struct FormInput {
        form: ["required", "string"],
    }
}

struct FormView;
impl Query for FormView {
    const NAME: &'static str = "test.formView";
    const DESCRIPTION: &'static str = "Перегляд форми";
    const ACCESS: Access = Access::object(&FORMS, "VIEW", Target::Param("form"));
    type Speed = crate::usecase::Fast;
    type Input = FormInput;
    type Output = Value;
    fn execute(&self, input: FormInput, _ctx: &dyn crate::InteractiveReads) -> Result<Value> {
        Ok(json!(input.form.to_uppercase()))
    }
}

#[test]
fn the_code_of_an_object_of_a_kind_is_checked_in_the_spelling_of_the_catalog() {
    #[derive(Default)]
    struct FormRoles(Mutex<HashMap<kernel::Id, Vec<String>>>);
    impl RoleSource for FormRoles {
        fn roles(&self, _conn: &Connection, user: &kernel::Id) -> Result<Option<UserRoles>> {
            let rows = vec![row("forms", "Форми", &[], &["testform:J0200126:VIEW"])];
            let assigned = self
                .0
                .lock()
                .map_err(|_| crate::error::Error::internal("roles"))?
                .get(user)
                .cloned()
                .unwrap_or_default();
            Ok(Some(UserRoles { rows, assigned }))
        }
    }
    let roles = Arc::new(FormRoles::default());
    let source = Arc::clone(&roles);
    let mut t = TestApp::builder()
        .configure_core(move |c| {
            c.access_kind(&FORMS);
            c.role_source(Arc::clone(&source) as Arc<dyn RoleSource>);
        })
        .configure(|m| {
            let mut app = m.app().core();
            app.usecase(FormView);
        })
        .build();
    let olena = t.user("Олена Бондар");
    if let Ok(mut users) = roles.0.lock() {
        users.insert(olena.user_id, vec!["forms".to_string()]);
    }
    // The handler accepts the code in any case, and so does the check (a narrow role gets no 1007).
    for form in ["J0200126", "j0200126"] {
        assert_eq!(
            t.call_as(&olena, "test.formView", json!({"form": form}))
                .unwrap(),
            json!("J0200126"),
            "{form}"
        );
    }
    let e = t
        .call_as(&olena, "test.formView", json!({"form": "J0200127"}))
        .unwrap_err();
    assert_eq!(e.code, 1007);
    assert_eq!(e.data["permission"], "testform:J0200127:VIEW");
}
