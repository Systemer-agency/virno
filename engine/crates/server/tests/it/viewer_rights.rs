//! The role «Лише перегляд» (`viewer`) against every method of the Community build: the methods of
//! the engine (`App::rpc_methods`) and of the server (`server::usecases::registry`), which
//! `rpc.discover` lists.
//!
//! * A method writes when its `x-effect` is not `NONE`. The access of every such method is read the
//!   way the dispatcher checks it (`engine::platform::api::access::check::check_static`) and judged
//!   against the permissions of the viewer, for the worst object a caller may name. A viewer must
//!   pass none of them. An access that is not a role permission (`PUBLIC`, `ANONYMOUS`, one's own,
//!   this computer, a resolver of the data) is listed in [`NOT_BY_ROLE`] with the reason it is
//!   safe: a new method of that kind fails the test until it is reviewed.
//! * Every `PUBLIC` or `ANONYMOUS` method that only reads is listed in [`OPEN_READS`] with what it
//!   returns: the description of the API, the user's own data, the public data of the database.
//! * The viewer has only permissions of the level «перегляд» and no special permission, and it has
//!   every read permission that «Бухгалтер» has.
//! * As a live check, the viewer calls every writing method that the static part of the access
//!   check rejects even without parameters: none of them runs.

use std::collections::{BTreeMap, BTreeSet};

use engine::platform::access::Level;
use engine::platform::api::access::{Access, Subject, Target};
use engine::usecase::Effect;
use serde_json::{Value, json};
use server::app_mode::open_state;
use server::paths::Layout;
use server::usecases::ServerAccess;
use server::{AppState, AuthMode, Caller, OriginPolicy};

use crate::build_app;

const PORT: u16 = 17391;

/// Writing methods that no role permission rejects, each with the reason this is safe. A method
/// that the viewer passes here changes only the user's own state.
const NOT_BY_ROLE: &[(&str, &str)] = &[
    (
        "auth.login",
        "вхід: пароль, пауза за парою «людина + мережа»",
    ),
    (
        "auth.name.login",
        "той самий вхід за назвою бази та ім'ям: пароль, паузи за адресою і за парою «людина + мережа»",
    ),
    ("auth.logout", "завершує власний сеанс"),
    (
        "auth.password.set",
        "перший пароль людини без пароля: цей комп'ютер, пароль адміністратора програми або право «Користувачі й ролі»",
    ),
    (
        "bug.report",
        "повідомлення про проблему, без входу — лише з цього комп'ютера",
    ),
    (
        "bug.token.check",
        "перевірка токенів GitHub — лише на комп'ютері, де працює програма",
    ),
    ("job.cancel", "своя задача; чужа — лише з правом «Ця база»"),
    (
        "job.step",
        "крок лише того, хто почав задачу, з новою перевіркою його права на метод задачі",
    ),
    (
        "report.variant.setDefault",
        "особистий типовий варіант звіту, який людина запускає",
    ),
    (
        "server.consent.set",
        "згода першого запуску: лише людина за цим комп'ютером, у налаштування програми, не бази",
    ),
    (
        "server.shutdown",
        "лише цей комп'ютер, де програма — сама людина",
    ),
    (
        "server.updateCheck.set",
        "перевірка нових версій: лише людина за цим комп'ютером, у налаштування програми, не бази",
    ),
    (
        "session.agentToken.create",
        "делегований токен власного сеансу, з правами людини й не більше",
    ),
    (
        "session.end",
        "власний сеанс; чужий — з правом «Користувачі й ролі»",
    ),
    ("ui.prefs.set", "налаштування інтерфейсу самої людини"),
    (
        "user.agentToken.create",
        "токен агента собі, з правами людини",
    ),
    (
        "user.agentToken.revoke",
        "свій токен; чужий — з правом «Користувачі й ролі»",
    ),
    (
        "user.setPassword",
        "свій пароль; чужий — з правом «Користувачі й ролі»",
    ),
];

/// Methods without a permission of a role that only read, with what they give.
const OPEN_READS: &[(&str, &str)] = &[
    (
        "access.effective.get",
        "свої права; чужі — з правом «Користувачі й ролі»",
    ),
    (
        "access.permissionTree.get",
        "каталог прав збірки, не дані бази",
    ),
    (
        "analytics.field.list",
        "довідкове для кожного, хто працює в базі",
    ),
    (
        "analytics.rule.list",
        "довідкове для кожного, хто працює в базі",
    ),
    ("api.guide", "опис API чи моделі збірки, не дані бази"),
    ("api.method", "опис API чи моделі збірки, не дані бази"),
    ("api.module", "опис API чи моделі збірки, не дані бази"),
    ("api.overview", "опис API чи моделі збірки, не дані бази"),
    ("api.prompt", "опис API чи моделі збірки, не дані бази"),
    ("api.schema", "опис API чи моделі збірки, не дані бази"),
    ("api.search", "опис API чи моделі збірки, не дані бази"),
    (
        "audit.entry.list",
        "відповідь відфільтровано правами того, хто питає (історія об'єкта — за правом на об'єкт)",
    ),
    ("audit.kind.list", "опис API чи моделі збірки, не дані бази"),
    (
        "audit.operation.list",
        "відповідь відфільтровано правами того, хто питає (журнал змін — право «Журнал змін і цілісність»)",
    ),
    ("auth.status.get", "екран входу: стан власного входу"),
    (
        "auth.user.list",
        "екран входу: імена людей бази (відоме обмеження мережевого сервера)",
    ),
    (
        "bug.token.get",
        "токени повідомлень про проблему: без тексту токена, лише з цього комп'ютера",
    ),
    (
        "changes.since",
        "відповідь відфільтровано правами того, хто питає",
    ),
    (
        "choice.links.calculate",
        "відповідь відфільтровано правами того, хто питає (зв'язки полів форми)",
    ),
    (
        "demo.template.list",
        "опис API чи моделі збірки, не дані бази",
    ),
    ("help.page.get", "довідка програми"),
    ("help.page.list", "довідка програми"),
    ("help.search", "довідка програми"),
    (
        "infobase.list",
        "екран входу: назви баз (відоме обмеження мережевого сервера)",
    ),
    (
        "infobase.template.list",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "job.get",
        "відповідь відфільтровано правами того, хто питає (свої задачі; чужі — з правом «Ця база»)",
    ),
    (
        "job.list",
        "відповідь відфільтровано правами того, хто питає (свої задачі; чужі — з правом «Ця база»)",
    ),
    ("meta.accounts", "опис API чи моделі збірки, не дані бази"),
    (
        "meta.catalogTypes",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "meta.closingSteps",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "meta.documentTypes",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "meta.infoRegisters",
        "опис API чи моделі збірки, не дані бази",
    ),
    ("meta.invariants", "опис API чи моделі збірки, не дані бази"),
    ("meta.model", "опис API чи моделі збірки, не дані бази"),
    (
        "meta.policyOptions",
        "опис API чи моделі збірки, не дані бази",
    ),
    ("meta.registers", "опис API чи моделі збірки, не дані бази"),
    ("meta.reports", "опис API чи моделі збірки, не дані бази"),
    ("meta.sections", "опис API чи моделі збірки, не дані бази"),
    (
        "meta.subcontoKinds",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "norms.effective.get",
        "довідкове для кожного, хто працює в базі",
    ),
    ("norms.list", "довідкове для кожного, хто працює в базі"),
    (
        "norms.series.get",
        "довідкове для кожного, хто працює в базі",
    ),
    (
        "norms.versions.diff",
        "довідкове для кожного, хто працює в базі",
    ),
    (
        "norms.versions.list",
        "довідкове для кожного, хто працює в базі",
    ),
    ("notices.list", "опис API чи моделі збірки, не дані бази"),
    ("numbering.list", "довідкове для кожного, хто працює в базі"),
    (
        "org.requisites.validate",
        "перевірка введеного, нічого не читає з обліку",
    ),
    (
        "period.lock.get",
        "довідкове для кожного, хто працює в базі",
    ),
    ("policy.get", "довідкове для кожного, хто працює в базі"),
    (
        "presence.set",
        "що відкрито у власному вікні (не дані обліку)",
    ),
    ("print.form.list", "опис API чи моделі збірки, не дані бази"),
    (
        "profitTax.capitalWithdrawalKind.list",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "rates.check",
        "довідкове для кожного, хто працює в базі: що змінить курс, без запису",
    ),
    ("rates.get", "довідкове для кожного, хто працює в базі"),
    ("rates.list", "довідкове для кожного, хто працює в базі"),
    (
        "referenceData.list",
        "довідкове для кожного, хто працює в базі",
    ),
    (
        "regforms.form.list",
        "відповідь відфільтровано правами того, хто питає (форми з правом «Перегляд»)",
    ),
    (
        "regforms.validate",
        "перевірка введеного, нічого не читає з обліку",
    ),
    (
        "review.attention.list",
        "відповідь відфільтровано правами того, хто питає",
    ),
    (
        "review.check.list",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "review.check",
        "відповідь відфільтровано правами того, хто питає",
    ),
    (
        "review.recalculation.start",
        "відповідь відфільтровано правами того, хто питає; обчислення без запису",
    ),
    (
        "review.remark.get",
        "відповідь відфільтровано правами того, хто питає",
    ),
    (
        "review.signal.list",
        "відповідь відфільтровано правами того, хто питає",
    ),
    ("rpc.discover", "опис API чи моделі збірки, не дані бази"),
    (
        "server.agentSetup.get",
        "адреса API цього сервера для підключення агента",
    ),
    (
        "server.consent.get",
        "чи питати згоду першого запуску і який номер тексту прийнято; колезі з мережі — лише «не питати»",
    ),
    (
        "server.network.get",
        "мережеві налаштування сервера, без секретів",
    ),
    (
        "server.updateCheck.get",
        "версія програми й останній випуск, не дані бази",
    ),
    (
        "session.list",
        "хто працює в базі (як «Активні користувачі» 1С)",
    ),
    ("settings.list", "довідкове для кожного, хто працює в базі"),
    (
        "statements.edition.list",
        "опис API чи моделі збірки, не дані бази",
    ),
    ("system.info.get", "опис API чи моделі збірки, не дані бази"),
    ("ui.prefs.get", "лише своє: налаштування інтерфейсу"),
    (
        "ui.target.resolve",
        "опис API чи моделі збірки, не дані бази",
    ),
    (
        "user.agentToken.list",
        "лише своє токени; чужі — з правом «Користувачі й ролі»",
    ),
    (
        "user.list",
        "люди бази: імена для полів «Відповідальний» і «Хто працює»",
    ),
];

fn start(dir: &std::path::Path) -> AppState {
    crate::app_client::with_admin(
        open_state(
            build_app(None).expect("app"),
            Layout::new(dir),
            None,
            OriginPolicy::own_origin(PORT),
            PORT,
        )
        .expect("app mode state"),
    )
    .with_auth(AuthMode::Required)
}

async fn call(state: &AppState, token: Option<&str>, method: &str, params: Value) -> Value {
    let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
    let caller = Caller {
        token: token.map(str::to_string),
        ..Caller::local()
    };
    state
        .dispatch_as(body.to_string(), caller)
        .await
        .response
        .expect("a response")
}

#[track_caller]
fn result(v: Value) -> Value {
    assert!(v.get("error").is_none(), "unexpected error: {v:#}");
    v["result"].clone()
}

/// What the static part of the access does with a call of the viewer.
#[derive(Debug, Clone, PartialEq)]
enum Verdict {
    /// Rejected: the viewer lacks every permission that the access check may require.
    Refused,
    /// Passes with the permissions of the viewer.
    Passes(String),
    /// Not a permission of a role (the reason is in [`NOT_BY_ROLE`] / [`OPEN_READS`]).
    NotByRole(&'static str),
}

/// The viewer's permissions as `kind:object:ACTION` / `special:code`.
struct Perms(BTreeSet<String>);

impl Perms {
    fn has(&self, code: &str) -> bool {
        self.0.contains(code)
    }

    /// Some object of `kind` with `action`: a target named by a parameter is the caller's choice.
    fn has_any(&self, kind: &str, action: &str) -> bool {
        self.0.iter().any(|p| {
            p.split_once(':').is_some_and(|(k, rest)| {
                k == kind && rest.rsplit_once(':').is_some_and(|(_, a)| a == action)
            })
        })
    }

    fn on(&self, kind: &str, target: &Target, action: &str) -> bool {
        match target {
            Target::Fixed(o) => self.has(&format!("{kind}:{}:{action}", o.code())),
            Target::Param(_)
            | Target::Id(_)
            | Target::Body(_)
            | Target::Via(..)
            | Target::Codes(_) => self.has_any(kind, action),
        }
    }
}

fn judge(passes: bool, what: String) -> Verdict {
    if passes {
        Verdict::Passes(what)
    } else {
        Verdict::Refused
    }
}

fn engine_verdict(access: &Access, viewer: &Perms) -> Verdict {
    let x = access.x_access();
    match access {
        Access::Anonymous => Verdict::NotByRole("anonymous"),
        Access::Public => Verdict::NotByRole("public"),
        Access::Resolve(_) => Verdict::NotByRole("resolve"),
        Access::SelfOr(s, Subject::User(_) | Subject::Via(..)) => {
            if viewer.has(&format!("special:{}", s.code())) {
                Verdict::Passes(x)
            } else {
                Verdict::NotByRole("self")
            }
        }
        Access::Special(s) => judge(viewer.has(&format!("special:{}", s.code())), x),
        Access::Processor(c, a) => judge(viewer.has(&format!("processor:{c}:{}", a.code())), x),
        Access::Document(a, t, _) => judge(viewer.on("document", t, a.code()), x),
        Access::Catalog(a, t, _) => judge(viewer.on("catalog", t, a.code()), x),
        Access::Owner(a, t) => judge(
            viewer.on("document", t, a.code()) || viewer.on("catalog", t, a.code()),
            x,
        ),
        Access::Report(t) => judge(viewer.on("report", t, "RUN"), x),
        Access::Object(k, action, t) => judge(viewer.on(k.code(), t, action), x),
        Access::Switch(_, cases) => judge(
            cases
                .iter()
                .any(|(_, perms)| perms.iter().all(|p| viewer.has(p.code().as_str()))),
            x,
        ),
    }
}

fn server_verdict(access: &ServerAccess, viewer: &Perms) -> Verdict {
    match access {
        ServerAccess::Anonymous => Verdict::NotByRole("anonymous"),
        ServerAccess::Local => Verdict::NotByRole("this computer"),
        ServerAccess::FirstPassword(_) => Verdict::NotByRole("first password"),
        // This needs the password of the server administrator, never a role.
        ServerAccess::ServerAdmin(_) | ServerAccess::ServerSetup => Verdict::Refused,
        ServerAccess::InBase(s, _) | ServerAccess::InBaseOrServerAdmin(s) => judge(
            viewer.has(&format!("special:{}", s.code())),
            access.x_access(),
        ),
        ServerAccess::Base(a) => engine_verdict(a, viewer),
    }
}

/// Every method of the build: name → (effect, verdict, whether the static part of the access check
/// rejects a call without parameters).
fn methods(app: &engine::App, viewer: &Perms) -> BTreeMap<String, (Effect, Verdict, bool)> {
    let mut out = BTreeMap::new();
    for m in app.rpc_methods() {
        let name = m.name().to_string();
        let (effect, _) = engine::platform::api::access::engine_method(app, &name).expect("method");
        let access = &m.ext().access;
        let refused_empty = matches!(
            access,
            Access::Special(_) | Access::Processor(..) | Access::Switch(..)
        ) || matches!(access.target(), Some(Target::Fixed(_)));
        out.insert(
            name,
            (effect, engine_verdict(access, viewer), refused_empty),
        );
    }
    for m in server::usecases::registry().iter() {
        let ext = m.ext();
        out.insert(
            m.name().to_string(),
            (ext.effect, server_verdict(&ext.access, viewer), false),
        );
    }
    out
}

/// A database with its administrator (Анна) and a viewer (Віра):
/// `(state, Анна's token, Віра's id, Віра's token)`.
async fn base_with_viewer(dir: &std::path::Path) -> (AppState, String, String, String) {
    let s = start(dir);
    let r = result(
        call(
            &s,
            None,
            "infobase.create",
            json!({"serverPassword": crate::app_client::ADMIN_PASSWORD, "name": "Перегляд",
                   "template": "empty",
                   "firstUser": {"name": "Анна Коваль", "password": crate::app_client::PASSWORD}}),
        )
        .await,
    );
    let base = r["id"].as_str().unwrap().to_string();
    let anna = r["token"].as_str().unwrap().to_string();
    let vira = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Віра Мороз", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    result(
        call(
            &s,
            Some(&anna),
            "access.userRoles.set",
            json!({"user": vira, "roles": ["viewer"]}),
        )
        .await,
    );
    let token = result(
        call(
            &s,
            None,
            "auth.login",
            json!({"baseId": base, "userId": vira, "password": crate::app_client::PASSWORD}),
        )
        .await,
    )["token"]
        .as_str()
        .unwrap()
        .to_string();
    (s, anna, vira, token)
}

/// The permissions a user has (`access.effective.get`).
async fn effective(s: &AppState, admin: &str, user: &str) -> BTreeSet<String> {
    let e = result(
        call(
            s,
            Some(admin),
            "access.effective.get",
            json!({"user": user}),
        )
        .await,
    );
    assert_eq!(e["all"], false, "{e}");
    e["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["granted"] == true)
        .map(|p| p["code"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_viewer_reads_and_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (s, anna, vira, token) = base_with_viewer(dir.path()).await;
    let app = s.app();
    let viewer = Perms(effective(&s, &anna, &vira).await);
    assert!(!viewer.0.is_empty(), "the viewer reads something");

    // Only permissions of the level «перегляд», no special one.
    let catalog = app.access_catalog();
    let level: BTreeMap<&str, Level> = catalog
        .perms()
        .map(|p| (p.code.as_str(), p.level))
        .collect();
    let not_reading: Vec<&String> = viewer
        .0
        .iter()
        .filter(|p| p.starts_with("special:") || level.get(p.as_str()) != Some(&Level::View))
        .collect();
    assert!(
        not_reading.is_empty(),
        "the viewer has more than reading: {not_reading:?}"
    );

    // The viewer also has every read permission of «Бухгалтер».
    let accountant = result(
        call(
            &s,
            Some(&anna),
            "user.create",
            json!({"name": "Олег Петренко", "password": crate::app_client::PASSWORD, "roles": ["administrator"]}),
        )
        .await,
    )["id"]
        .as_str()
        .unwrap()
        .to_string();
    result(
        call(
            &s,
            Some(&anna),
            "access.userRoles.set",
            json!({"user": accountant, "roles": ["accountant"]}),
        )
        .await,
    );
    let missing: Vec<String> = effective(&s, &anna, &accountant)
        .await
        .into_iter()
        .filter(|p| level.get(p.as_str()) == Some(&Level::View) && !viewer.has(p))
        .collect();
    assert!(
        missing.is_empty(),
        "the accountant reads, the viewer does not: {missing:?}"
    );

    let all = methods(app, &viewer);
    let mut problems = Vec::new();
    let reviewed: BTreeMap<&str, &str> = NOT_BY_ROLE.iter().copied().collect();
    let open: BTreeMap<&str, &str> = OPEN_READS.iter().copied().collect();
    for (name, (effect, verdict, _)) in &all {
        let writes = *effect != Effect::None;
        match verdict {
            Verdict::Passes(x) if writes && !reviewed.contains_key(name.as_str()) => {
                problems.push(format!(
                    "{name}: writes ({effect:?}), the viewer passes «{x}»"
                ));
            }
            Verdict::NotByRole(why) if writes && !reviewed.contains_key(name.as_str()) => {
                problems.push(format!(
                    "{name}: writes ({effect:?}), not by a role ({why}): review it into NOT_BY_ROLE"
                ));
            }
            Verdict::NotByRole(why) if !writes && !open.contains_key(name.as_str()) => {
                problems.push(format!(
                    "{name}: reads, not by a role ({why}): review it into OPEN_READS"
                ));
            }
            Verdict::Refused | Verdict::Passes(_) | Verdict::NotByRole(_) => {}
        }
    }
    for (name, _) in NOT_BY_ROLE {
        if !matches!(
            all.get(*name),
            Some((e, Verdict::NotByRole(_) | Verdict::Passes(_), _)) if *e != Effect::None
        ) {
            problems.push(format!(
                "NOT_BY_ROLE: {name} is not a writing method the viewer is not refused"
            ));
        }
    }
    for (name, _) in OPEN_READS {
        if !matches!(
            all.get(*name),
            Some((Effect::None, Verdict::NotByRole(_), _))
        ) {
            problems.push(format!(
                "OPEN_READS: {name} is not a reading method without a role"
            ));
        }
    }
    assert!(problems.is_empty(), "{}", problems.join("\n"));

    // Every method in `rpc.discover` belongs to one of the registries.
    let discover = result(call(&s, Some(&token), "rpc.discover", json!({})).await);
    for m in discover["methods"].as_array().unwrap() {
        let name = m["name"].as_str().unwrap();
        assert!(
            all.contains_key(name),
            "{name} of rpc.discover is in no registry"
        );
    }

    // live: what the access refuses without parameters does not run
    let mut ran = Vec::new();
    for (name, (effect, verdict, refused_empty)) in &all {
        if *effect == Effect::None || *verdict != Verdict::Refused || !refused_empty {
            continue;
        }
        let v = call(&s, Some(&token), name, json!({})).await;
        let reason = v["error"]["data"]["reason"].as_str().unwrap_or_default();
        // A database is wiped only from the interface: in app mode the method does not exist for
        // anyone and is rejected before the permissions are read (`rpc::features`, `ServeOnly`).
        if *name == "system.reset" && v["error"]["code"] == -32601 {
            continue;
        }
        if v["error"]["code"] != 1007 || reason != "NO_PERMISSION" {
            ran.push(format!("{name}: {v}"));
        }
    }
    assert!(ran.is_empty(), "{}", ran.join("\n"));
}
