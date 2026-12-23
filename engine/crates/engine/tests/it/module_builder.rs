//! The verbs of `ModuleBuilder`: a module declared with the verbs builds its application (`meta.*`,
//! methods, rules, seeders, points). What a handle says about its object must be about that object
//! (`declare::verbs`: D02, D05, D06); `CoreBuilder` declares the points.

use engine::app::{ArityKind, ItemRef, Many, Menu, One, Optional, Point, Policy, Seed};
use engine::invariants::mirror::From;
use engine::invariants::templates::bounded::{Aggregate, Bound, Bounded, Factor};
use engine::meta::base_date::BaseDate;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::typed::*;
use engine::{
    Allow, AppBuilder, EngineModule, EntryPolicy, InfoRegisterDef, Measure, Mirror, Outcome, Place,
    RuleMeta,
};
use pretty_assertions::assert_eq;

engine::document_kind!(MbAct = "mb_act");
engine::document_kind!(MbReturn = "mb_return");
engine::catalog_kind!(MbPlace = "mb_place");

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ActHeader {
    #[field(label = "Контрагент")]
    counterparty: Ref<engine::kinds::Counterparty>,
    #[field(label = "Місце")]
    place: Option<Ref<MbPlace>>,
}

#[derive(DocFields, Debug, Clone, PartialEq)]
struct ActLine {
    #[field(label = "Кількість")]
    qty: Qty,
}

#[derive(DocTables, Debug, Clone, PartialEq)]
struct ActTables {
    #[table(label = "Цінності")]
    goods: Vec<ActLine>,
}

engine::typed_document!(MbAct => header = ActHeader, tables = ActTables);
engine::typed_document!(MbReturn => header = ActHeader, tables = ActTables);

#[derive(CatalogFields, Debug, Clone, PartialEq)]
struct PlaceData {
    #[field(label = "Місткість")]
    capacity: Option<Qty>,
}

engine::typed_catalog!(MbPlace => PlaceData);

impl DocInvariants for MbAct {
    type Reading = DocDraft<MbAct>;
    fn check(
        doc: &Self::Reading,
        _ctx: &dyn engine::BoundedReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        if doc.tables.goods.is_empty() {
            errors.push(FieldError::new(
                ActTables::F.goods.name(),
                "Додайте хоча б одну цінність",
            ));
        }
        Ok(())
    }
}

impl DocInvariants for MbReturn {
    type Reading = DocDraft<MbReturn>;
    fn check(
        _doc: &Self::Reading,
        _ctx: &dyn engine::BoundedReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        Ok(())
    }
}

impl CatalogInvariants for MbPlace {
    type Reading = CardDraft<MbPlace>;
    fn check(
        _card: &Self::Reading,
        _ctx: &dyn PostingReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        Ok(())
    }
}

impl FromBasis<MbAct> for MbReturn {
    fn from_basis(
        basis: &DocDraft<MbAct>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        doc.header
            .write_opt(ActHeader::F.counterparty, basis.header.counterparty);
        Ok(taken.whole())
    }
}

const MIGRATIONS: &[Migration] = &[Migration::new(
    "mb_001_notes",
    "CREATE TABLE pri_mb_notes (id TEXT PRIMARY KEY, note TEXT NOT NULL);",
)];

const PARAMS: &[engine::platform::ledger::norms::NormDef] =
    &[engine::platform::ledger::norms::NormDef::new(
        "mb_k",
        "Пробний множник",
        engine::platform::ledger::norms::NormKind::Decimal,
        None,
    )
    // No built-in version (a norm «не задано» without one is an error of `build`).
    .not_in_force_without_version()];

fn warn(m: RuleMeta) -> RuleMeta {
    m.outcome(Outcome::Warn)
}

const HALF: Bounded = Bounded::state(
    "mb.credit_within_half",
    "Пробне правило: кредит 719 не більший за частку дебету 949",
    "Пробна норма, п. 1",
    engine::invariants::templates::bounded::area_end,
)
.bounds(&[
    Bound::at_most(Aggregate::credit(&["719"]), Aggregate::debit(&["949"]))
        .times(Factor::Norm("mb_k"))
        .named("719", "949"),
])
.cause("Пробна причина")
.meta(warn);

fn post_nothing(_ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
    Ok(MovementSet::new())
}

fn act() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of(MbAct::CODE, "Пробний акт", "Пробні акти")
            .header_of::<ActHeader>()
            .tables_of::<ActTables>()
            .capability(Cap::ContinuousNumbering),
        post_nothing,
    )
}

fn ret() -> FnDocument {
    FnDocument::new(
        DocumentTypeMeta::of(MbReturn::CODE, "Пробне повернення", "Пробні повернення")
            .header_of::<ActHeader>()
            .tables_of::<ActTables>()
            .base_side_none("the act only fills the return")
            .base_date(BaseDate::may_precede("повернення за актом")),
        post_nothing,
    )
}

fn place() -> CatalogTypeMeta {
    CatalogTypeMeta::of(MbPlace::CODE, "Пробне місце", "Пробні місця")
        .org_scoped()
        .data_of::<PlaceData>()
}

fn tax() -> RegisterDef {
    RegisterDef::turnover("mb_tax", "Пробний податок")
        .dim("kind", "Вид", None)
        .resource("amount", "Сума", ResourceKind::Amount)
}

fn info() -> InfoRegisterDef {
    InfoRegisterDef::new(
        "mb_info",
        "Пробні відомості",
        engine::Overlap::Exclusive,
        engine::typed::DataClass::ClosingInput,
    )
    .org_scoped()
    .dim("place", "Місце", Some(MbPlace::CODE))
    .value(FieldMeta::string("note", "Примітка"))
}

/// A balance register of the module with its ledger mirror on 374.
fn claims() -> RegisterDef {
    RegisterDef::balance("mb_claims", "Пробні претензії")
        .dim("counterparty", "Контрагент", Some("counterparty"))
        .resource("amount", "Сума", ResourceKind::Amount)
}

const CLAIMS_RULE: engine::RuleDecl = engine::RuleDecl {
    code: "mb.claims_match_ledger",
    label: "Пробні претензії відповідають рахунку 374",
    norm: "Пробна норма, п. 2",
    meta: warn,
};

fn claims_mirror() -> Mirror {
    Mirror::on("mb_claims", &["374"])
        .dim("counterparty", From::Subconto("counterparty"))
        .res("amount", Measure::Amount, CLAIMS_RULE)
        .entry_policy(EntryPolicy {
            opening: Allow::None,
            manual: Allow::Any,
            money_doc: Allow::None,
            suggest: &[],
            hint: "",
        })
}

/// A calculator of the module (it derives nothing).
struct Calc;

impl Calculator for Calc {
    fn code(&self) -> &str {
        "mb_calc"
    }
    fn watches(&self) -> &[&str] {
        &["mb_tax"]
    }
    fn recalc(
        &self,
        _tx: &mut engine::DerivedTx<'_, '_>,
        _org: &Id,
        _keys: &[DimKey],
        _from: Moment,
    ) -> Result<()> {
        Ok(())
    }
}

/// A closing step of the module (it does nothing).
struct Step;

impl ClosingStep for Step {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        "mb_step"
    }
    fn label(&self) -> &str {
        "Пробний крок"
    }
    fn order(&self) -> u32 {
        97
    }
    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }
    fn run(&self, _tx: &mut StepCtx<'_, '_>, _org: &Id, _period: Period) -> Result<StepOutcome> {
        Ok(StepOutcome::default())
    }
}

/// The module's step in the «Нове підприємство» wizard (it does nothing).
struct Setup;

impl SetupStep for Setup {
    fn code(&self) -> &str {
        "mb_setup"
    }
    fn order(&self) -> u32 {
        99
    }
    fn run(
        &self,
        _ctx: &mut WriteCtx<'_>,
        _draft: &SetupDraft,
        _state: &mut SetupState,
    ) -> Result<()> {
        Ok(())
    }
}

fn describe(_section: &serde_json::Map<String, Value>) -> String {
    "описано".to_string()
}

/// A catalog of the module without a marker (`CatDecl::print`).
fn shelf() -> CatalogTypeMeta {
    CatalogTypeMeta::of("mb_shelf", "Пробна полиця", "Пробні полиці").org_scoped()
}

fn shelf_form() -> Form {
    Form(PrintFormMeta::new("mb_shelf_form", "Полиця").catalog("mb_shelf"))
}

fn ret_form() -> Form {
    Form(PrintFormMeta::new("mb_ret_form", "Повернення").document(MbReturn::CODE))
}

/// A report of the module.
struct Sales;

impl Report for Sales {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("mb_sales", "Пробні продажі")
    }
    fn run(&self, _ctx: &ReadCtx<'_>, _params: &Value) -> Result<ReportResult> {
        Ok(ReportResult::new("Пробні продажі", "", Vec::new()))
    }
}

/// A form that only echoes what it prints.
struct Form(PrintFormMeta);

impl PrintForm for Form {
    fn meta(&self) -> PrintFormMeta {
        self.0.clone()
    }
    fn build(&self, _ctx: &PrintCtx<'_>, _input: PrintInput<'_>) -> Result<PrintSource> {
        Ok(PrintSource::new("#[x]", json!({}), self.0.label.clone()))
    }
}

fn act_form() -> Form {
    Form(PrintFormMeta::new("mb_act_form", "Акт").document(MbAct::CODE))
}

fn sales_form() -> Form {
    Form(PrintFormMeta::new("mb_sales_form", "Продажі").report("mb_sales"))
}

fn both_form() -> Form {
    Form(
        PrintFormMeta::new("mb_both_form", "Акт і продажі")
            .document(MbAct::CODE)
            .report("mb_sales"),
    )
}

fn place_form() -> Form {
    Form(PrintFormMeta::new("mb_place_form", "Картка місця").catalog(MbPlace::CODE))
}

engine::input! {
    #[derive(Debug)]
    pub struct PingInput {
        note: ["string"],
    }
}

/// `mb.ping` — a method of the module.
struct Ping;

impl Query for Ping {
    const NAME: &'static str = "mb.ping";
    const DESCRIPTION: &'static str = "Пробний метод";
    const ACCESS: engine::usecase::Access = engine::usecase::Access::Public;
    /// It reads nothing.
    type Speed = Fast;
    type Input = PingInput;
    type Output = Value;
    fn execute(&self, _input: PingInput, _ctx: &dyn engine::InteractiveReads) -> Result<Value> {
        Ok(json!(true))
    }
}

fn demo_run(_demo: &mut engine::demo::Demo<'_, '_>) -> Result<()> {
    Ok(())
}

/// A module declared with every verb.
struct Probe;

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("mb", "Пробний модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        assert_eq!(m.id().as_str(), "mb");
        verbs(m);
    }
}

fn verbs(m: &mut ModuleBuilder<'_>) {
    m.tables({
        const TABLES: &[engine::storage::Table] =
            &[engine::table! { tier: Primary, owner: mb, entity: notes }];
        TABLES
    });
    m.migrations(MIGRATIONS);
    m.norms(PARAMS);
    m.catalog(place())
        .typed::<MbPlace>()
        .invariants()
        .print(place_form());
    m.catalog(shelf()).print(shelf_form());
    m.document(act())
        .typed_side(Place::Manual)
        .typed_side_rows("goods")
        .typed::<MbAct>()
        .invariants()
        .print(act_form());
    m.document(ret())
        .print(ret_form())
        .legal_path(CLAIMS_RULE.code)
        .typed::<MbReturn>()
        .invariants()
        .based_on::<MbAct>()
        .legal_path(HALF.code);
    m.register(tax());
    m.register(info());
    m.register(claims())
        .mirror(claims_mirror())
        .legal_path_of(CLAIMS_RULE.code, Cap::ContinuousNumbering);
    m.calculator(Calc);
    m.closing_step(Step);
    m.setup_step(Setup);
    m.report(Sales).print(sales_form());
    m.print_form(both_form());
    m.rule(HALF).legal_path_of(Cap::ContinuousNumbering);
    m.usecase(Ping);
    m.seed(Seed::run("mb.places", |_| Ok(())));
    m.seed(Seed::revised("mb.revised", |_| "1".to_string(), |_| Ok(())));
    m.policy(Policy::section(PolicyOrderSection::new(
        "mb",
        90,
        "Пробний розділ",
    )));
    m.policy(Policy::stub_clause(
        FieldMeta::boolean("flag", "Пробна опція").clause(1),
    ));
    m.policy(Policy::statement("mb", 2, "fixed", "Пробний пункт", None));
    m.policy(Policy::stub_clause_in(
        "mb",
        FieldMeta::boolean("other", "Ще опція").clause(3),
    ));
    m.policy(Policy::stub_clause_in(
        "mb",
        FieldMeta::string("described", "Описаний пункт")
            .clause(4)
            .describe(engine::DescribeValue(describe)),
    ));
    m.policy(Policy::stub_option(FieldMeta::string(
        "requisite",
        "Реквізит наказу",
    )));
    m.policy(Policy::stub_option_in(
        "mb",
        Some("Пробні витрати"),
        FieldMeta::string("scheme", "Схема"),
    ));
    m.menu(Menu::section(SectionMeta::new(
        "mb",
        "Пробний",
        "science",
        95,
        "mb",
        AccountingArea::Service,
        "Тестовий розділ",
    )));
    m.menu(Menu::processor(
        ProcessorMeta::new("mb.processor", "Пробна обробка", "mb", 10).route("/mb"),
    ));
    m.menu(Menu::place(
        ItemRef::of::<MbAct>(),
        Placement::new("mb", "documents", 10),
    ));
    m.menu(Menu::place(
        ItemRef::report("mb_sales"),
        Placement::new("mb", "reports", 10),
    ));
    m.menu(Menu::place(
        ItemRef::of::<MbPlace>(),
        Placement::new("mb", "catalogs", 10),
    ));
    m.demo(engine::demo::DemoPart::setup(
        "mb_demo",
        1,
        "Пробна частина",
        demo_run,
    ));
}

#[test]
fn the_verbs_build_the_module() {
    // (the old functions the verbs replaced are gone: the comparison with them was the first
    // check; `meta.*` of the modules are kept by the snapshots)
    let mut by_verbs = TestApp::builder().module(Probe).build();
    // The module is the owner of what it declared, without naming itself.
    let act = by_verbs.app.document_meta(MbAct::CODE).unwrap();
    assert_eq!(act.module(), "mb");
    assert_eq!(
        act.print_forms
            .iter()
            .map(|f| f.code.as_str())
            .collect::<Vec<_>>(),
        ["mb_act_form", "mb_both_form"]
    );
    assert_eq!(by_verbs.app.report_meta("mb_sales").unwrap().module(), "mb");
    assert_eq!(
        by_verbs.app.catalog_meta(MbPlace::CODE).unwrap().module(),
        "mb"
    );
    assert!(by_verbs.app.rpc_method("mb.ping").is_some());
    // The typed parts work: «на підставі» fills the return from the act.
    let org = by_verbs.org("ТОВ «Пробне»");
    let cp = by_verbs.counterparty("ТОВ «Покупець»");
    let saved = by_verbs.save_doc(
        by_verbs.doc_json(
            MbAct::CODE,
            org,
            "2026-03-10",
            json!({"counterparty": cp}),
            json!({"goods": [{"qty": "1"}]}),
        ),
        false,
    );
    let ret = by_verbs.ok(
        "doc.new",
        json!({"type": MbReturn::CODE, "org": org, "basedOn": saved["id"]}),
    );
    assert_eq!(ret["header"]["counterparty"], json!(cp));
}

/// A module whose register runs `f` with the verbs.
struct With(fn(&mut ModuleBuilder<'_>));

impl Module for With {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("mb", "Пробний модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

/// A platform-level crate `mb` whose registration as the core runs `f`.
struct WithCore(fn(&mut engine::app::CoreBuilder<'_>));

impl Module for WithCore {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("mb", "Пробний модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, _m: &mut ModuleBuilder<'_>) {}
}

impl engine::PlatformModule for WithCore {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        (self.0)(c)
    }
}

/// The application built from the core and the platform-level crate `c`.
fn build_core(c: WithCore) -> std::result::Result<engine::App, String> {
    AppBuilder::new()
        .platform(EngineModule)
        .platform(c)
        .build()
        .map_err(|e| e.to_string())
}

/// Another module with a document, the target of a form of `mb`.
struct Other;

impl Module for Other {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("other", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        m.document(FnDocument::new(
            DocumentTypeMeta::of("other_doc", "Чужий документ", "Чужі документи"),
            post_nothing,
        ));
    }
}

fn build_error(modules: &[&dyn Module]) -> String {
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    for m in modules {
        b.add_module(*m);
    }
    match b.build() {
        Ok(_) => panic!("the build must fail"),
        Err(e) => e.to_string(),
    }
}

#[test]
fn a_handle_declares_only_about_its_object() {
    // The marker names another type: D02.
    let err = build_error(&[&With(|m| {
        m.document(act()).typed::<MbReturn>();
    })]);
    assert!(
        err.contains("D02 [mb] тип документа «mb_act»: маркер «"),
        "{err}"
    );
    assert!(err.contains("має код «mb_return»"), "{err}");
    let err = build_error(&[&With(|m| {
        m.catalog(CatalogTypeMeta::of("mb_other", "Інше", "Інші"))
            .typed::<MbPlace>();
    })]);
    assert!(
        err.contains("D02 [mb] довідник «mb_other»: маркер «"),
        "{err}"
    );
    // `.print(f)` of a handle: a form of that one target
    let err = build_error(&[&With(|m| {
        m.report(Sales);
        m.document(act()).print(both_form());
    })]);
    assert!(
        err.contains(
            "D05 [mb] друкована форма «mb_both_form»: `.print` оголошує форму лише для «тип \
             документа «mb_act»», а цілі форми — тип документа «mb_act», звіт «mb_sales»"
        ),
        "{err}"
    );
    // A mirror of another register.
    let err = build_error(&[&With(|m| {
        m.register(tax())
            .mirror(engine::Mirror::of("mb_other_register"));
    })]);
    assert!(
        err.contains(
            "D05 [mb] регістр «mb_tax»: дзеркало оголошено для регістру «mb_other_register»"
        ),
        "{err}"
    );
    // A legal operation by capability, of a rule that does not belong to the register's mirror.
    let err = build_error(&[&With(|m| {
        m.register(tax())
            .legal_path_of(CLAIMS_RULE.code, Cap::ContinuousNumbering);
    })]);
    assert!(
        err.contains(
            "D05 [mb] регістр «mb_tax»: правило «mb.claims_match_ledger» не є правилом його \
             дзеркала"
        ),
        "{err}"
    );
}

#[test]
fn the_print_forms_of_a_module_print_its_own_objects() {
    // A target of another module: D06.
    let err = build_error(&[
        &Other,
        &With(|m| {
            m.document(act());
            m.print_form(Form(
                PrintFormMeta::new("mb_foreign", "Чуже")
                    .document(MbAct::CODE)
                    .document("other_doc"),
            ));
        }),
    ]);
    assert!(
        err.contains(
            "D06 [mb] друкована форма «mb_foreign» посилається на «тип документа «other_doc»» \
             модуля «other»: лише через Cap чи точку"
        ),
        "{err}"
    );
    // An object of the core: the module's form may print it (a core document, as «Довідка про
    // закриття місяця» of closing prints `month_closing`).
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    b.add_module(&With(|m| {
        m.print_form(Form(
            PrintFormMeta::new("mb_core", "Ядро").document("manual_operation"),
        ));
    }));
    let app = b.build().unwrap();
    assert_eq!(
        app.print_form_metas()
            .find(|f| f.code == "mb_core")
            .map(|f| f.module.as_str()),
        Some("mb")
    );
    // Every document: the core's form.
    let err = build_error(&[&With(|m| {
        m.print_form(Form(PrintFormMeta::new("mb_any", "Усі").any_document()));
    })]);
    assert!(
        err.contains(
            "D05 [mb] друкована форма «mb_any»: ціль «усі документи» — форма всіх документів чи \
             звітів належить ядру (`CoreBuilder::print_form`)"
        ),
        "{err}"
    );
    // The same form builds through the core builder.
    let app = build_core(WithCore(|c| {
        c.print_form(Form(PrintFormMeta::new("mb_any", "Усі").any_document()));
    }))
    .unwrap();
    assert!(app.print_form_metas().any(|f| f.code == "mb_any"));
}

engine::document_kind!(OtherDoc = "other_doc");

#[test]
fn the_menu_places_only_the_objects_of_the_module() {
    // A catalog of the core: its place in the module's section is an attribute of an extension.
    let err = build_error(&[&With(|m| {
        m.menu(Menu::place(
            ItemRef::of::<engine::kinds::Employee>(),
            Placement::new("mb", "catalogs", 10),
        ));
    })]);
    assert!(
        err.contains(
            "D05 [mb] розміщення в меню: довідник «employee» — не об'єкт модуля; місце об'єкта \
             ядра в розділі модуля оголошує розширення модуля (`Extension::declare`)"
        ),
        "{err}"
    );
    // A document of another module.
    let err = build_error(&[
        &Other,
        &With(|m| {
            m.menu(Menu::place(
                ItemRef::of::<OtherDoc>(),
                Placement::new("mb", "documents", 10),
            ));
        }),
    ]);
    assert!(
        err.contains(
            "D06 [mb] розміщення в меню: тип документа «other_doc» модуля «other» — лише свої \
             об'єкти"
        ),
        "{err}"
    );
}

trait Pricing: Send + Sync {}

impl Point for dyn Pricing {
    type Item = dyn Pricing;
    type Arity = Optional;
    const NAME: &'static str = "mb_pricing";
}

struct Patches;

impl Point for Patches {
    type Item = String;
    type Arity = Many;
    const NAME: &'static str = "mb_patches";
}

struct Costing;

impl Point for Costing {
    type Item = String;
    type Arity = One;
    const NAME: &'static str = "mb_costing";
}

/// A second point under a name taken.
struct Again;

impl Point for Again {
    type Item = String;
    type Arity = Many;
    const NAME: &'static str = "mb_patches";
}

#[test]
fn the_core_declares_the_points_with_their_arity() {
    let app = build_core(WithCore(|c| {
        c.point::<dyn Pricing>()
            .point::<Patches>()
            .point::<Costing>();
    }))
    .unwrap();
    // The points of the platform and of the core come first; these are the module's.
    let points: Vec<(&str, ArityKind, &str)> = app
        .points()
        .iter()
        .filter(|p| p.name.starts_with("mb_"))
        .map(|p| (p.name, p.arity, p.owner.as_str()))
        .collect();
    assert_eq!(
        points,
        [
            ("mb_pricing", ArityKind::Optional, "mb"),
            ("mb_patches", ArityKind::Many, "mb"),
            ("mb_costing", ArityKind::One, "mb"),
        ]
    );
    // A point declared twice, by type or by name: D02.
    let err = build_core(WithCore(|c| {
        c.point::<Patches>().point::<Again>();
    }))
    .err()
    .unwrap();
    assert!(
        err.contains("D02 [mb] точку внеску «mb_patches» оголошено двічі: модулями «mb» і «mb»"),
        "{err}"
    );
    let err = build_core(WithCore(|c| {
        c.point::<Costing>().point::<Costing>();
    }))
    .err()
    .unwrap();
    assert!(
        err.contains("точку внеску «mb_costing» оголошено двічі"),
        "{err}"
    );
}

#[test]
fn the_identity_of_a_module_is_its_manifest() {
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    b.add_module(&With(|m| {
        assert_eq!(m.id().as_str(), "mb");
        assert_eq!(m.id().to_string(), "mb");
    }));
    let app = b.build().unwrap();
    let info = app.modules().iter().find(|m| m.code == "mb").unwrap();
    assert_eq!(info.label, "Пробний модуль");
    assert_eq!(app.manifest("mb").unwrap().code, "mb");
}

/// Another module whose register runs `f` with the verbs.
struct OtherWith(fn(&mut ModuleBuilder<'_>));

impl Module for OtherWith {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("other", "Інший модуль")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn no_value(
    _: &engine::ReadCtx<'_>,
    _: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    Ok(None)
}

/// A module derives a field of a core card by its own rule: one rule per field, for a field that
/// the card has; the field's metadata names the rule and the module.
#[test]
fn a_module_makes_a_core_card_field_derived_by_one_rule() {
    // Two modules derive the same core field.
    let err = build_error(&[
        &With(|m| {
            m.derive_rule("mb.code", engine::meta::derived::or_gone(no_value))
                .derive_field("position", "classifierCode", "mb.code", &["org"]);
        }),
        &OtherWith(|m| {
            m.derive_rule("other.code", engine::meta::derived::or_gone(no_value))
                .derive_field("position", "classifierCode", "other.code", &["org"]);
        }),
    ]);
    assert!(
        err.contains(
            "catalog `position`, field `classifierCode`: derived by two rules — `mb.code` (module `mb`) and `other.code` (module `other`)"
        ),
        "{err}"
    );
    // A field the type derives itself.
    let err = build_error(&[&With(|m| {
        m.derive_rule("mb.kind", engine::meta::derived::or_gone(no_value))
            .derive_field("contract", "kind", "mb.kind", &["org"]);
    })]);
    assert!(
        err.contains("catalog `contract`, field `kind`: derived by two rules — `")
            && err.contains("(the type) and `mb.kind` (module `mb`)"),
        "{err}"
    );
    // A field the card does not have, a type nobody declared.
    let err = build_error(&[&With(|m| {
        m.derive_rule("mb.code", engine::meta::derived::or_gone(no_value))
            .derive_field("position", "nope", "mb.code", &["org"])
            .derive_field("mb_nothing", "code", "mb.code", &["org"]);
    })]);
    assert!(
        err.contains("module `mb`: catalog `position` has no field `nope` to derive"),
        "{err}"
    );
    assert!(
        err.contains("module `mb`: derived field `code` of unknown catalog `mb_nothing`"),
        "{err}"
    );
    // A rule nobody registered: the lint of the derived fields.
    let err = build_error(&[&With(|m| {
        m.derive_field("position", "classifierCode", "mb.none", &["org"]);
    })]);
    assert!(
        err.contains("derived rule `mb.none` is not registered"),
        "{err}"
    );
    // One module: the field is derived by its rule, the metadata names the module.
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    b.add_module(&With(|m| {
        m.derive_rule("mb.code", engine::meta::derived::or_gone(no_value))
            .derive_field("position", "classifierCode", "mb.code", &["org"]);
    }));
    let app = b.build().unwrap();
    let f = app
        .catalog_meta("position")
        .and_then(|m| m.fields.iter().find(|f| f.name == "classifierCode"))
        .and_then(|f| f.derive.clone())
        .unwrap();
    assert_eq!(f.rule, "mb.code");
    assert_eq!(f.module.as_deref(), Some("mb"));
}
