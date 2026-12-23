//! The catalog of permissions: the exact catalog of the core, the dependencies, the bricks of the
//! sections and the special ones, the seed roles, a user's view as a pure function of the role rows
//! (a proptest of the closure), the parts of checks D02, D03, D05, D06 and D13 about permissions,
//! and independence from module order.

use std::sync::Arc;

use engine::access::{
    AccessCatalog, AccessView, Brick, Bricks, CatAction, DocAction, Grant, Grants, Level, Part,
    Perm, PermCode, ProcAction, RoleRow, RoleSeed, RoleSeeds, Special, Specials,
};
use engine::app::Menu;
use engine::meta::CatalogTypeMeta;
use engine::platform::meta::sections::{AccountingArea, ProcessorMeta, SectionMeta};
use engine::sections::Section;
use engine::testing::TestApp;
use engine::{AppBuilder, Module, ModuleBuilder};
use proptest::prelude::*;

engine::catalog_kind!(ShopItem = "shop.item");
engine::catalog_kind!(ShopSecret = "shop.secret");
engine::catalog_kind!(BankItem = "bank.item");
engine::catalog_kind!(LendCard = "lend.card");

/// A module of the application (not of a test: the checks of the namespace and the obligations
/// apply): `code` with the registrations `f`.
struct Probe(&'static str, fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

fn build_error(modules: Vec<Probe>) -> String {
    let mut app = AppBuilder::new().platform(engine::EngineModule);
    for m in modules {
        app = app.module(m);
    }
    match app.db_path(":memory:").build() {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

fn build(modules: Vec<Probe>) -> engine::App {
    let mut app = AppBuilder::new().platform(engine::EngineModule);
    for m in modules {
        app = app.module(m);
    }
    app.db_path(":memory:")
        .build()
        .expect("the application builds")
}

fn core() -> Arc<AccessCatalog> {
    TestApp::new().app.access_catalog()
}

fn codes(c: &AccessCatalog, brick: &str) -> Vec<String> {
    let b = c.brick(brick).unwrap_or_else(|| panic!("no brick {brick}"));
    c.brick_perms(b).map(|p| p.code.to_string()).collect()
}

fn has(c: &AccessCatalog, code: &str) -> bool {
    c.perms().any(|p| p.code.as_str() == code)
}

/// The permission `code` of the catalog.
fn pc(c: &AccessCatalog, code: &str) -> PermCode {
    c.perms()
        .find(|p| p.code.as_str() == code)
        .unwrap_or_else(|| panic!("no permission {code}"))
        .code
        .clone()
}

/// The shop: its section with a catalog placed in it, a restricted catalog that its brick grants, a
/// special permission and a seed role.
fn shop(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(SectionMeta::new(
        "shop",
        "Магазин",
        "store",
        65,
        "shop",
        AccountingArea::Sales,
        "Тестовий розділ",
    )));
    m.catalog(CatalogTypeMeta::of("shop.item", "Товар", "Товари"))
        .place("shop", 10);
    m.catalog(CatalogTypeMeta::of("shop.secret", "Секрет", "Секрети"))
        .place("shop", 20)
        .restricted();
    m.menu(Menu::processor(
        ProcessorMeta::new("shop.panel", "Панель", "shop", 10).route("/shop"),
    ));
    m.contribute::<Specials>(SHOP_LIMIT);
    m.contribute::<Bricks>(SHOP_SECRETS);
    m.contribute::<RoleSeeds>(SHOP_KEEPER);
    m.contribute::<Grants>(SHOP_IN_MANAGER);
}

const SHOP_LIMIT: Special = Special::new("shop.limit", "Ліміт магазину")
    .implies(&[Perm::catalog::<ShopItem>(CatAction::Read)]);
const SHOP_SECRETS: Brick = Brick::new(
    "shop.secrets",
    "Секрети магазину",
    &[
        Part::cat::<ShopSecret>(Level::Work),
        Part::Perm(Perm::special(&SHOP_LIMIT)),
    ],
);
const SHOP_KEEPER: RoleSeed = RoleSeed::new(
    "shop.keeper",
    "Комірник магазину",
    &[
        Part::OwnSections(Level::Work),
        Part::Brick(&SHOP_SECRETS),
        Part::Section(Section::Inventory, Level::View),
    ],
)
.description("Робота в магазині, перегляд складу")
.start_section("shop");
const SHOP_IN_MANAGER: Grant = Grant::into_role(
    engine::access::roles::MANAGER,
    &[Part::Perm(Perm::catalog::<ShopSecret>(CatAction::Read))],
);

#[test]
fn the_catalog_is_exact() {
    let c = core();
    // A system type allows only reading (and printing, if it has a form; the core alone has no
    // print).
    assert!(has(&c, "document:month_closing:READ"));
    for a in ["CREATE", "EDIT", "POST", "UNPOST", "MARK_DELETION"] {
        assert!(!has(&c, &format!("document:month_closing:{a}")), "{a}");
    }
    for a in ["READ", "CREATE", "EDIT", "POST", "UNPOST", "MARK_DELETION"] {
        assert!(has(&c, &format!("document:manual_operation:{a}")), "{a}");
    }
    // No print form in the build of the core alone: no PRINT.
    assert!(!has(&c, "document:manual_operation:PRINT"));
    assert!(has(&c, "catalog:counterparty:CHOOSE"));
    assert!(has(&c, "report:trial_balance:RUN"));
    // A report opened only by a drill-down has no separate permission.
    assert!(!has(&c, "report:document_movements:RUN"));
    assert!(has(&c, "processor:main.dashboard:VIEW"));
    // The RUN of a processor comes from a method that declares it («Закриття місяця і року», the
    // wizard); a processor without such a method has only VIEW.
    assert!(has(&c, "processor:closing.month:RUN"));
    assert!(has(&c, "processor:main.setup:RUN"));
    assert!(!has(&c, "processor:main.dashboard:RUN"));
    for s in [
        "period_lock",
        "setup",
        "audit",
        "admin_users",
        "admin_bases",
        "norm_closed_period",
        "settings",
    ] {
        assert!(has(&c, &format!("special:{s}")), "{s}");
    }
}

#[test]
fn the_dependencies_follow_the_actions_and_the_assembled_forms() {
    let c = core();
    let implied = |code: &str| -> Vec<String> {
        c.implied(&pc(&c, code))
            .iter()
            .map(|p| p.to_string())
            .collect()
    };
    assert_eq!(
        implied("document:manual_operation:POST"),
        ["document:manual_operation:EDIT"]
    );
    assert_eq!(
        implied("document:manual_operation:UNPOST"),
        ["document:manual_operation:READ"]
    );
    // Reading a document lets one choose the cards its fields refer to, not read them.
    let read = implied("document:opening_balance:READ");
    assert!(
        read.contains(&"catalog:counterparty:CHOOSE".to_string()),
        "{read:?}"
    );
    assert!(!read.iter().any(|p| p.ends_with(":READ")), "{read:?}");
    assert_eq!(
        implied("catalog:counterparty:EDIT"),
        ["catalog:counterparty:READ"]
    );
    assert!(implied("catalog:contract:READ").contains(&"catalog:counterparty:CHOOSE".to_string()));
}

#[test]
fn the_bricks_of_the_sections_leave_out_the_restricted_and_the_unlisted() {
    let c = core();
    let catalogs = codes(&c, "catalogs_view");
    assert!(catalogs.contains(&"catalog:counterparty:READ".to_string()));
    // Organizations are restricted; persons and employees are unlisted.
    for code in ["organization", "person", "employee"] {
        assert!(
            !catalogs.contains(&format!("catalog:{code}:READ")),
            "{code}: {catalogs:?}"
        );
    }
    // «Кадри» gets the persons through a grant of the core.
    assert!(codes(&c, "hr_view").contains(&"catalog:person:READ".to_string()));
    assert!(codes(&c, "hr_work").contains(&"catalog:person:EDIT".to_string()));
    assert!(!codes(&c, "payroll_view").contains(&"catalog:person:EDIT".to_string()));
    // The manual operations and the GL reports are in their special bricks only.
    let main = codes(&c, "main_work");
    assert!(!main.contains(&"document:manual_operation:READ".to_string()));
    assert!(codes(&c, "manual_entries").contains(&"document:manual_operation:POST".to_string()));
    // In «Звітність» of the core alone, the GL reports are in their special brick, and both bricks
    // of the section have only the screen «Усі звіти»; «робота» of every section also shares the
    // variants of the reports, «перегляд» does not (a shared variant belongs to the whole
    // database).
    let screen = "processor:reporting.allReports:VIEW".to_string();
    assert_eq!(codes(&c, "reporting_view"), vec![screen.clone()]);
    assert_eq!(
        codes(&c, "reporting_work"),
        vec![screen, "special:report_variants".to_string()]
    );
    assert!(codes(&c, "gl_reports").contains(&"report:trial_balance:RUN".to_string()));
    // «перегляд» reads, «робота» has everything «перегляд» has
    let view = codes(&c, "cash_view");
    let work = codes(&c, "cash_work");
    assert!(view.iter().all(|p| work.contains(p)));
    assert!(!view.iter().any(|p| p.ends_with(":CREATE")), "{view:?}");
    // Every item of «Адміністрування» is restricted, so the section has no brick at all.
    assert!(c.brick("admin_view").is_none() && c.brick("admin_work").is_none());
    // A brick is closed: the cards its documents refer to can be chosen.
    assert!(codes(&c, "manual_entries").contains(&"catalog:currency:CHOOSE".to_string()));
}

#[test]
fn the_brick_base_reads_only() {
    let c = core();
    let base = codes(&c, "base");
    assert!(base.contains(&"processor:main.dashboard:VIEW".to_string()));
    assert!(base.contains(&"catalog:organization:READ".to_string()));
    assert!(base.contains(&"report:accounting_policy:RUN".to_string()));
    for p in &base {
        assert!(
            p.ends_with(":READ")
                || p.ends_with(":CHOOSE")
                || p.ends_with(":VIEW")
                || p.ends_with(":PRINT")
                || p.ends_with(":RUN") && p.starts_with("report:"),
            "{p}"
        );
    }
}

#[test]
fn the_roles_of_the_seed_are_written_with_the_codes_of_their_bricks() {
    let c = core();
    let seed = |code: &str| c.declared_seeds().find(|s| s.code == code).unwrap().clone();
    let admin = seed("administrator");
    assert_eq!(admin.grants, ["*"]);
    assert!(admin.includes.is_empty());
    let chief = seed("chief_accountant");
    for b in [
        "cash_work",
        "sales_work",
        "gl_reports",
        "period_closing",
        "setup",
        "audit",
    ] {
        assert!(chief.includes.contains(&b.to_string()), "{b}: {chief:?}");
    }
    let manager = seed("manager");
    assert!(manager.includes.contains(&"cash_view".to_string()));
    assert!(!manager.includes.iter().any(|b| b.ends_with("_work")));
    assert_eq!(seed("hr_officer").includes, ["hr_work"]);
    let codes: Vec<&str> = c.declared_seeds().map(|s| s.code.as_str()).collect();
    let mut sorted = codes.clone();
    sorted.sort_unstable();
    assert_eq!(codes, sorted, "the seed is ordered by code");
    assert_eq!(c.seed_version().len(), 16);
}

#[test]
fn a_module_declares_its_specials_bricks_roles_and_grants() {
    let app = build(vec![Probe("shop", shop)]);
    let c = app.access_catalog();
    // Its section gives the open catalog, not the restricted one.
    let work = codes(&c, "shop_work");
    assert!(work.contains(&"catalog:shop.item:EDIT".to_string()));
    assert!(!work.iter().any(|p| p.contains("shop.secret")), "{work:?}");
    assert!(codes(&c, "shop_view").contains(&"processor:shop.panel:VIEW".to_string()));
    // Its brick: the restricted catalog and the special permission with what it implies.
    let secrets = codes(&c, "shop.secrets");
    assert!(secrets.contains(&"catalog:shop.secret:MARK_DELETION".to_string()));
    assert!(secrets.contains(&"special:shop.limit".to_string()));
    assert!(
        secrets.contains(&"catalog:shop.item:READ".to_string()),
        "{secrets:?}"
    );
    let keeper = c
        .declared_seeds()
        .find(|s| s.code == "shop.keeper")
        .unwrap();
    assert_eq!(
        keeper.includes,
        ["inventory_view", "shop.secrets", "shop_work"]
    );
    assert_eq!(keeper.start_section.as_deref(), Some("shop"));
    // Its part of a role of the core.
    let manager = c.declared_seeds().find(|s| s.code == "manager").unwrap();
    assert!(
        manager
            .grants
            .contains(&"catalog:shop.secret:READ".to_string())
    );
    assert!(
        manager.includes.contains(&"shop_view".to_string()),
        "{manager:?}"
    );
}

#[test]
fn the_view_of_a_user_is_the_closure_of_the_rows_of_the_roles() {
    let c = core();
    let row = |key: &str, includes: &[&str], grants: &[&str]| RoleRow {
        key: key.to_string(),
        code: key.to_string(),
        label: key.to_string(),
        includes: includes.iter().map(|s| s.to_string()).collect(),
        grants: grants.iter().map(|s| s.to_string()).collect(),
    };
    let rows = vec![
        row("treasurer", &["cash_work"], &[]),
        row("poster", &[], &["document:manual_operation:POST"]),
        row("cash_and_more", &["treasurer", "loop"], &["no:such:CODE"]),
        row("loop", &["cash_and_more"], &[]),
        row("admin", &[], &["*"]),
    ];
    let view = |roles: &[&str]| {
        AccessView::of_rows(
            Arc::clone(&c),
            &rows,
            &roles.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
    };
    let poster = view(&["poster"]);
    // POST implies EDIT, EDIT implies READ, and READ implies choosing the cards of its fields.
    assert!(
        poster.can(Perm::document::<engine::core_docs::ManualOperation>(
            DocAction::Edit
        ))
    );
    assert!(poster.can_code(&pc(&c, "document:manual_operation:READ")));
    assert!(poster.can_code(&pc(&c, "catalog:currency:CHOOSE")));
    assert!(!poster.can_code(&pc(&c, "catalog:currency:READ")));
    assert!(!poster.can_code(&pc(&c, "document:manual_operation:UNPOST")));
    // A cycle of includes and an unknown code break nothing.
    let cash = view(&["cash_and_more"]);
    assert_eq!(cash.roles().len(), 1);
    let treasurer = view(&["treasurer"]);
    assert!(treasurer.count() > 0);
    assert!(treasurer.perms().all(|p| cash.can_code(p)));
    assert!(!cash.is_all());
    // `*` is every permission, the system ones too.
    assert!(view(&["admin"]).is_all());
    assert!(view(&["admin"]).can_code(&pc(&c, "special:audit")));
    assert!(AccessView::system(Arc::clone(&c)).is_all());
    // With no roles, a user has only the brick every user has (`base`).
    let base = c.brick(engine::platform::access::view::EVERYONE).unwrap();
    assert_eq!(view(&[]).count(), c.brick_perms(base).count());
    assert!(view(&[]).perms().all(|p| poster.can_code(p)));
    assert_ne!(view(&[]).hash(), view(&["poster"]).hash());
}

/// Random role rows over the bricks and permissions of the core's catalog.
fn rows_strategy(c: &AccessCatalog) -> impl Strategy<Value = Vec<RoleRow>> + use<> {
    let bricks: Vec<String> = c.bricks().map(|b| b.code.clone()).collect();
    let perms: Vec<String> = c.perms().map(|p| p.code.to_string()).collect();
    let role = (
        proptest::sample::subsequence(bricks.clone(), 0..4),
        proptest::sample::subsequence(perms.clone(), 0..8),
        proptest::collection::vec(0usize..4, 0..2),
    );
    proptest::collection::vec(role, 1..5).prop_map(|roles| {
        roles
            .into_iter()
            .enumerate()
            .map(|(i, (bricks, grants, nested))| {
                let mut includes = bricks;
                includes.extend(nested.into_iter().map(|n| format!("r{n}")));
                RoleRow {
                    key: format!("r{i}"),
                    code: format!("r{i}"),
                    label: format!("r{i}"),
                    includes,
                    grants,
                }
            })
            .collect()
    })
}

fn keys(rows: &[RoleRow]) -> Vec<String> {
    rows.iter().map(|r| r.key.clone()).collect()
}

fn set(v: &AccessView) -> Vec<String> {
    v.perms().map(|p| p.to_string()).collect()
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// The closure is idempotent, monotone, independent of role order and stays within the catalog;
    /// taking an explicit permission away leaves nothing that only it implied.
    #[test]
    fn the_closure_holds_its_invariants(rows in rows_strategy(&core())) {
        let c = core();
        let all = keys(&rows);
        let v = AccessView::of_rows(Arc::clone(&c), &rows, &all);
        // Idempotent: the effective permissions as one explicit role give the same result.
        let again = vec![RoleRow {
            key: "x".into(), code: "x".into(), label: "x".into(),
            includes: Vec::new(), grants: set(&v),
        }];
        prop_assert_eq!(set(&AccessView::of_rows(Arc::clone(&c), &again, &["x".into()])), set(&v));
        // The order of the roles does not matter.
        let mut reversed = all.clone();
        reversed.reverse();
        let mut rows_rev = rows.clone();
        rows_rev.reverse();
        prop_assert_eq!(set(&AccessView::of_rows(Arc::clone(&c), &rows_rev, &reversed)), set(&v));
        // Monotone: fewer roles give a subset.
        let first = AccessView::of_rows(Arc::clone(&c), &rows, &all[..1]);
        let whole = set(&v);
        prop_assert!(set(&first).iter().all(|p| whole.contains(p)));
        // in the catalog
        prop_assert!(v.perms().all(|p| c.index(p).is_some()));
        // Without the explicit permissions of the first role, nothing that only they implied
        // remains: what is lost is in the closure of those permissions alone.
        let mut fewer = rows.clone();
        let taken = std::mem::take(&mut fewer[0].grants);
        let rest = set(&AccessView::of_rows(Arc::clone(&c), &fewer, &all));
        let alone = vec![RoleRow {
            key: "a".into(), code: "a".into(), label: "a".into(),
            includes: Vec::new(), grants: taken,
        }];
        let alone = set(&AccessView::of_rows(Arc::clone(&c), &alone, &["a".into()]));
        prop_assert!(rest.iter().all(|p| whole.contains(p)));
        prop_assert!(whole.iter().filter(|p| !rest.contains(p)).all(|p| alone.contains(p)));
    }
}

#[test]
fn the_catalog_does_not_depend_on_the_order_of_the_modules() {
    fn other(m: &mut ModuleBuilder<'_>) {
        m.catalog(CatalogTypeMeta::of("bank.item", "Рахунок", "Рахунки"))
            .place("cash", 90);
    }
    let a = build(vec![Probe("shop", shop), Probe("bank", other)]);
    let b = build(vec![Probe("bank", other), Probe("shop", shop)]);
    assert_eq!(a.access_catalog().render(), b.access_catalog().render());
}

#[test]
fn a_code_outside_the_namespace_or_twice_is_an_error() {
    const OUT: Special = Special::new("limit", "Ліміт");
    const OTHER: Special = Special::new("shop.limit", "Інший ліміт");
    let err = build_error(vec![
        Probe("shop", shop),
        Probe("bank", |m| {
            m.contribute::<Specials>(OUT);
        }),
        Probe("bank2", |m| {
            m.contribute::<Specials>(OTHER);
        }),
    ]);
    assert!(
        err.contains("D03 [bank] спеціальне право «limit» поза простором модуля (bank)"),
        "{err}"
    );
    assert!(
        err.contains(
            "D02 [bank2] спеціальне право «shop.limit» оголошено двічі: модулями «shop» і «bank2»"
        ),
        "{err}"
    );
}

#[test]
fn a_grant_adds_only_the_objects_of_its_module() {
    const BASE_INTO_SETUP: Grant = Grant::into_brick(
        engine::access::bricks::SETUP,
        &[Part::Core(engine::access::bricks::BASE)],
    );
    let err = build_error(vec![Probe("cyc", |m| {
        m.contribute::<Grants>(BASE_INTO_SETUP);
    })]);
    assert!(
        err.contains("D06 [cyc] внесок у цеглинку «setup» додає «brick:base» модуля «engine»"),
        "{err}"
    );
}

#[test]
fn a_part_that_does_not_resolve_or_is_foreign_is_an_error() {
    const LOST: Brick = Brick::new(
        "lost.brick",
        "Загублене",
        &[
            Part::Perm(Perm::report("lost.nothing")),
            Part::Perm(Perm::processor("lost.screen", ProcAction::Run)),
        ],
    );
    const GREEDY: Brick = Brick::new(
        "greedy.brick",
        "Чуже",
        &[Part::Perm(Perm::catalog::<ShopItem>(CatAction::Read))],
    );
    const TAKES_CORE: Grant = Grant::into_brick(
        engine::access::bricks::SETUP,
        &[Part::Perm(Perm::catalog::<engine::kinds::Counterparty>(
            CatAction::Read,
        ))],
    );
    let err = build_error(vec![
        Probe("shop", shop),
        Probe("lost", |m| {
            m.contribute::<Bricks>(LOST);
        }),
        Probe("greedy", |m| {
            m.contribute::<Bricks>(GREEDY);
            m.contribute::<Grants>(TAKES_CORE);
        }),
    ]);
    assert!(
        err.contains(
            "D05 [lost] цеглинка «lost.brick»: «report:lost.nothing:RUN» — такого об'єкта немає в \
             збірці"
        ),
        "{err}"
    );
    assert!(
        err.contains("D05 [lost] цеглинка «lost.brick»: «processor:lost.screen:RUN»"),
        "{err}"
    );
    assert!(
        err.contains(
            "D06 [greedy] цеглинка «greedy.brick» посилається на «catalog:shop.item:READ» модуля \
             «shop»"
        ),
        "{err}"
    );
    assert!(
        err.contains(
            "D06 [greedy] внесок у цеглинку «setup» додає «catalog:counterparty:READ» модуля \
             «engine»: внесок додає лише свої об'єкти"
        ),
        "{err}"
    );
}

#[test]
fn a_role_of_the_seed_without_a_description_is_an_error() {
    // The list «Ролі» shows what a system role gives next to its name, so every seed role needs a
    // description.
    const MUTE: RoleSeed = RoleSeed::new(
        "mute.clerk",
        "Мовчазний",
        &[Part::Section(Section::Inventory, Level::View)],
    );
    let err = build_error(vec![Probe("mute", |m| {
        m.contribute::<RoleSeeds>(MUTE);
    })]);
    assert!(
        err.contains("D13 [mute] системна роль «mute.clerk» без опису"),
        "{err}"
    );
}

#[test]
fn a_restricted_object_nobody_gives_is_an_error() {
    let err = build_error(vec![Probe("orphan", |m| {
        m.catalog(CatalogTypeMeta::of("orphan.card", "Картка", "Картки"))
            .place("catalogs", 10)
            .restricted();
    })]);
    assert!(
        err.contains(
            "D13 [orphan] довідник «orphan.card»: закритий, але жодна цеглинка його не дає"
        ),
        "{err}"
    );
}

#[test]
fn restricted_run_needs_a_run_and_base_reads_only() {
    const WRITES: Grant = Grant::into_brick(
        engine::access::bricks::BASE,
        &[Part::cat::<ShopItem>(Level::Work)],
    );
    let err = build_error(vec![
        Probe("shop", |m| {
            shop(m);
            m.contribute::<Grants>(WRITES);
        }),
        Probe("view", |m| {
            m.menu(Menu::processor(
                ProcessorMeta::new("view.only", "Лише перегляд", "main", 90)
                    .route("/view")
                    .restricted_run(),
            ));
        }),
    ]);
    assert!(
        err.contains("D05 [view] обробка «view.only»: закритий запуск, але в неї немає дії RUN"),
        "{err}"
    );
    assert!(
        err.contains(
            "D13 [engine] цеглинка «base» (є в кожного) дає право запису «catalog:shop.item:CREATE»"
        ),
        "{err}"
    );
}

#[test]
fn a_placement_without_grant_gives_nothing() {
    let app = build(vec![Probe("lend", |m| {
        m.catalog(CatalogTypeMeta::of("lend.card", "Позика", "Позики"));
        m.menu(Menu::place(
            engine::app::ItemRef::of::<LendCard>(),
            engine::meta::Placement::new("cash", "catalogs", 99).without_grant(),
        ));
        m.menu(Menu::place(
            engine::app::ItemRef::of::<LendCard>(),
            engine::meta::Placement::new("sales", "catalogs", 99),
        ));
    })]);
    let c = app.access_catalog();
    assert!(
        !codes(&c, "cash_view")
            .iter()
            .any(|p| p.contains("lend.card"))
    );
    assert!(codes(&c, "sales_view").contains(&"catalog:lend.card:READ".to_string()));
}
