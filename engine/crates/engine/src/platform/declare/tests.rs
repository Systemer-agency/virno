//! The holes the checks close (an object on behalf of another module, a reference that leads
//! nowhere, a code twice, a silent «last wins»): each test registers one of these and expects the
//! finding.

use serde_json::Value;

use super::{Check, Mode};
use crate::app::{App, AppBuilder, CoreBuilder, Menu, Module};
use crate::meta::{CatalogTypeMeta, ChoiceParam, DocumentTypeMeta, FieldMeta, ReportMeta};
use crate::platform::meta::sections::{AccountingArea, ItemKind, ProcessorMeta, SectionMeta};
use crate::testing::FnDocument;

/// A test module: `code` plus the registrations `f`. Its types stand in for the types of a module
/// to exercise a check, so the obligations of an application module (D13: a print form, the marker,
/// a place in the menu) do not apply ([`App1`] is the module they do apply to).
struct M<F: Fn(&mut CoreBuilder<'_>)>(&'static str, F);

impl<F: Fn(&mut CoreBuilder<'_>)> Module for M<F> {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        crate::platform::manifest::Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
        (self.1)(&mut m.app().core())
    }
}

fn error_of(b: AppBuilder) -> String {
    match b.build() {
        Err(e) => e.to_string(),
        Ok(_) => panic!("the build must fail"),
    }
}

/// A test report: metadata only.
struct Rep(ReportMeta);

impl crate::platform::report::Report for Rep {
    fn meta(&self) -> ReportMeta {
        self.0.clone()
    }
    fn run(
        &self,
        _: &crate::ctx::ReadCtx<'_>,
        _: &Value,
    ) -> crate::error::Result<crate::platform::report::ReportResult> {
        Err(crate::error::Error::internal("not run"))
    }
}

fn doc(meta: DocumentTypeMeta) -> FnDocument {
    FnDocument::new(meta, |_, _| Ok(crate::document::MovementSet::new()))
}

/// Declaring a document, a catalog, a report or a processor on behalf of another module is an
/// error: `build` must not take the `module` of the metadata as given.
#[test]
fn an_object_on_behalf_of_another_module_is_an_error() {
    let err = error_of(AppBuilder::new().module(M("shop", |app| {
        app.document(doc(DocumentTypeMeta::new("shop_doc", "Д", "Д", "bank")));
        let mut item = CatalogTypeMeta::of("shop_item", "Т", "Т");
        item.module = "bank".to_string();
        app.catalog(item);
        app.report(Rep(ReportMeta::new("shop_rep", "З", "bank")));
        let mut run = ProcessorMeta::new("shop.run", "Обробка", "main", 1);
        run.module = "bank".to_string();
        app.menu(Menu::processor(run));
    })));
    for text in [
        "D01 [shop] тип документа «shop_doc» оголошено від імені модуля «bank»",
        "D01 [shop] довідник «shop_item» оголошено від імені модуля «bank»",
        "D01 [shop] звіт «shop_rep» оголошено від імені модуля «bank»",
        "D01 [shop] обробка «shop.run» оголошено від імені модуля «bank»",
    ] {
        assert!(err.contains(text), "{err}");
    }
    // Metadata with the module's own code, or none, is fine: `build` fills in the attribution.
    AppBuilder::new()
        .module(M("shop", |app| {
            app.document(doc(DocumentTypeMeta::new("shop_doc", "Д", "Д", "shop")));
            app.catalog(CatalogTypeMeta::of("shop_item", "Т", "Т"));
        }))
        .build()
        .expect("own attribution");
}

/// A second subconto kind with the same code must not silently replace the first.
#[test]
fn a_subconto_kind_declared_twice_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(M("a", |app| {
                app.subconto_kind(
                    "party",
                    "Контрагент",
                    None,
                    crate::app::SubcontoMode::BalanceAndTurnover,
                );
            }))
            .module(M("b", |app| {
                app.subconto_kind(
                    "party",
                    "Сторона",
                    None,
                    crate::app::SubcontoMode::BalanceAndTurnover,
                );
            })),
    );
    assert!(
        err.contains("D02 [b] вид аналітики «party» оголошено двічі: модулями «a» і «b»"),
        "{err}"
    );
    let err = error_of(AppBuilder::new().module(M("a", |app| {
        app.negative_floor("cash", |_, _, _| Ok(0));
        app.negative_floor("cash", |_, _, _| Ok(-1));
    })));
    assert!(
        err.contains("D02 [a] нижню межу залишку регістру «cash» оголошено двічі"),
        "{err}"
    );
}

/// A point of one contribution must not silently keep the last one (D08).
#[test]
fn a_second_contribution_to_a_point_of_one_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(M("print", |app| {
                app.contribute::<crate::platform::app::PrintMethods>(
                    crate::platform::app::MethodPair(
                        "print.document".into(),
                        "print.catalogItem".into(),
                    ),
                );
            }))
            .module(M("other", |app| {
                app.contribute::<crate::platform::app::PrintMethods>(
                    crate::platform::app::MethodPair(
                        "other.document".into(),
                        "other.catalogItem".into(),
                    ),
                );
            })),
    );
    assert!(
        err.contains(
            "D08 [other] точка «print_methods» має лише один внесок, а внесли «print» і «other»"
        ),
        "{err}"
    );
}

/// A processor with an unregistered method, a placement of an unknown code and an unknown rule of a
/// legal path are not silently dropped or skipped: for the module's own targets and the core's they
/// are errors.
#[test]
fn a_reference_to_an_own_object_that_does_not_exist_is_an_error() {
    let err = error_of(AppBuilder::new().module(M("shop", |app| {
        app.menu(Menu::section(SectionMeta::new(
            "main",
            "Головне",
            "home",
            1,
            "",
            AccountingArea::General,
            "Тестовий розділ",
        )));
        app.menu(Menu::processor(
            ProcessorMeta::new("shop.run", "Обробка", "main", 1).method("shop.runn"),
        ));
        app.place(
            ItemKind::Document,
            "shop_invoce",
            crate::meta::Placement::new("main", "documents", 1),
        );
        crate::platform::app::push_legal_path(app.app(), "shop.limit", &["shop_doc"]);
        app.seed(crate::app::Seed::run("shop.payees", |_| Ok(())).reading(&["shop.acounts"]));
    })));
    for text in [
        "D05 [shop] обробка «shop.run»: метод «shop.runn» не існує",
        "D05 [shop] початкове заповнення «shop.payees»: набір довідкових даних «shop.acounts» не існує",
        "D05 [shop] розміщення в меню: тип документа «shop_invoce» не існує",
        "D05 [shop] законний шлях документів «shop_doc»: правило «shop.limit» не існує",
        "D05 [shop] законний шлях правила «shop.limit»: тип документа «shop_doc» не існує",
    ] {
        assert!(err.contains(text), "{err}");
    }
}

/// A dimension names a type of the build or «any» explicitly («document», «catalog»); otherwise the
/// panel of the movements could show «Довідник не знайдено». An unknown type of the core is an
/// error of `build`, one under the prefix of a module the build lacks is a report.
#[test]
fn a_dimension_of_a_type_the_build_lacks_is_an_error_unless_it_is_any() {
    let reg = |code: &str, ty: &str| {
        crate::RegisterDef::balance(code, "Регістр")
            .dim("holder", "Тримач", Some(ty))
            .resource("amount", "Сума", crate::ResourceKind::Amount)
    };
    let err = error_of(AppBuilder::new().module(M("shop", move |app| {
        app.catalog(CatalogTypeMeta::of("shop_item", "Т", "Т"));
        app.register(reg("shop_typo", "shop_iteem"));
        app.register(reg("shop_known", "shop_item"));
        app.register(reg("shop_any_catalog", "catalog"));
        app.register(reg("shop_any_document", "document"));
    })));
    assert!(
        err.contains(
            "D05 [shop] регістр «shop_typo»: тип «shop_iteem» виміру «holder» не існує \
             (будь-який документ — «document», будь-який довідник — «catalog»)"
        ),
        "{err}"
    );
    for fine in ["shop_known", "shop_any_catalog", "shop_any_document"] {
        assert!(!err.contains(&format!("«{fine}»")), "{fine}: {err}");
    }
    // A type of a module the build lacks: a report (the module tests build it alone).
    let app = AppBuilder::new()
        .module(M("shop", move |app| {
            app.register(reg("shop_paid", "bank.account"));
        }))
        .build()
        .expect("a report only");
    assert!(
        app.declaration_findings()
            .iter()
            .any(|f| f.check == Check::D05
                && f.mode == Mode::Report
                && f.subject == "register:shop_paid:holder:refType"),
        "{:?}",
        app.declaration_findings()
    );
}

/// The references into a module the build lacks are reports, not errors: the tests of a module
/// build it alone.
#[test]
fn a_reference_into_a_module_the_build_lacks_is_a_report() {
    let app = AppBuilder::new()
        .module(M("shop", |app| {
            app.menu(Menu::section(SectionMeta::new(
                "main",
                "Головне",
                "home",
                1,
                "",
                AccountingArea::General,
                "Тестовий розділ",
            )));
            app.menu(Menu::processor(
                ProcessorMeta::new("shop.forms", "Форми", "main", 1).method("regforms.form.list"),
            ));
            crate::platform::app::push_legal_path(app.app(), "bank.limit", &[]);
            app.app().field_choice(
                "document:cash.bank_payment",
                "employee",
                ChoiceParam::field("@employedOn", "date"),
            );
            app.document(doc(DocumentTypeMeta::new("shop_doc", "Д", "Д", "").field(
                FieldMeta::reference("payment", "Оплата", "cash.bank_payment"),
            )));
        }))
        .build()
        .expect("reports only");
    let keys: Vec<(Check, Mode, String)> = app
        .declaration_findings()
        .iter()
        .map(|f| (f.check, f.mode, f.subject.clone()))
        .collect();
    for subject in [
        "processor:shop.forms:method",
        "legal_path:bank.limit",
        "field_choice:document:cash.bank_payment:employee",
        "field:document:shop_doc:payment:refType",
    ] {
        assert!(
            keys.contains(&(Check::D05, Mode::Report, subject.to_string())),
            "{subject}: {keys:?}"
        );
    }
}

/// D03: a manifest without prefixes does not «own everything»: the module's code is always the
/// prefix of its methods; the core has no RPC part.
#[test]
fn a_method_outside_the_namespace_of_its_module_is_an_error() {
    let ping = |_: &mut crate::ctx::WriteCtx<'_>, _: Value| Ok(Value::Null);
    let err = error_of(AppBuilder::new().module(M("shop", move |app| {
        app.rpc("shop.ping", "Пінг", crate::usecase::Access::Public, ping);
        app.rpc("store.ping", "Пінг", crate::usecase::Access::Public, ping);
    })));
    assert!(
        err.contains("D03 [shop] метод «store.ping» поза простором модуля (shop)"),
        "{err}"
    );
    assert!(!err.contains("«shop.ping»"), "{err}");
    let app: App = AppBuilder::new()
        .module(M("engine", move |app| {
            app.rpc("doc.ping", "Пінг", crate::usecase::Access::Public, ping);
        }))
        .build()
        .expect("the core has no RPC namespace");
    assert!(
        app.declaration_findings()
            .iter()
            .all(|f| f.check != Check::D03)
    );
}

/// The key names the finding whatever its message.
#[test]
fn the_key_of_a_finding_names_the_check_the_module_and_the_subject() {
    let app = AppBuilder::new()
        .module(M("shop", |app| {
            crate::platform::app::push_legal_path(app.app(), "bank.limit", &[]);
        }))
        .build()
        .expect("a report");
    let f = &app.declaration_findings()[0];
    assert_eq!(f.key(), "D05\tshop\tlegal_path:bank.limit");
    assert_eq!(
        f.text,
        "D05 [shop] законний шлях документів «»: правило «bank.limit» не існує"
    );
}

/// An overlap of namespaces (D04), a reference into a foreign module (D06), a derived field written
/// by a module (D07) and an incomplete manifest (D09) are errors of `build`, all reported at once.
#[test]
fn the_checks_deferred_to_c8_are_errors() {
    struct Bank;
    impl Module for Bank {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("bank", "Банк")
                .applies_to_all("тестова реєстрація")
                .version("1.0.0")
                .owns_rpc_prefix("shop")
                .area("loans", "Кредити")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.document(doc(DocumentTypeMeta::new(
                "cash.bank_payment",
                "П",
                "П",
                "",
            )));
        }
    }
    let err = error_of(
        AppBuilder::new()
            .module(M("shop", |app| {
                let mut meta = DocumentTypeMeta::new("shop_doc", "Д", "Д", "");
                meta.printable = true;
                app.document(doc(meta));
                app.place(
                    ItemKind::Document,
                    "cash.bank_payment",
                    crate::meta::Placement::new("main", "documents", 1),
                );
            }))
            .module(Bank),
    );
    for text in [
        "D04 [bank] префікс «shop» (методи RPC) уже належить модулю «shop»",
        "D06 [shop] розміщення в меню «cash.bank_payment» посилається на «cash.bank_payment» модуля «bank»: лише через Cap чи точку",
        "D07 [shop] тип документа «shop_doc»: поле «printable» заповнює ядро",
        "D09 [bank] область «loans» нічого не містить",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    assert!(!err.contains("D09 [bank] маніфест"), "{err}");
}

/// A test rule: just a code.
#[repr(transparent)]
struct Rule(&'static str);

impl crate::platform::integrity::Invariant for Rule {
    fn code(&self) -> &str {
        self.0
    }
    fn label(&self) -> &str {
        "Правило"
    }
    fn norm(&self) -> &str {
        ""
    }
    fn kind(&self) -> crate::platform::integrity::InvariantKind {
        crate::platform::integrity::InvariantKind::State
    }
}

/// D03: a rule is `<space>.<name>` (the codes without a prefix were renamed by epoch 8: no list
/// of exceptions); one without a dot fails `build` (all of them together).
#[test]
fn a_rule_without_a_prefix_is_an_error() {
    let err = error_of(AppBuilder::new().module(M("shop", |app| {
        app.rule(Rule("shop.limit"));
        app.rule(Rule("limit_holds"));
        app.rule(Rule("withdrawal_tax_holds"));
    })));
    assert!(
        err.contains("D03 [shop] правило «limit_holds» поза простором модуля (shop)"),
        "{err}"
    );
    assert!(
        err.contains("D03 [shop] правило «withdrawal_tax_holds» поза простором модуля (shop)"),
        "{err}"
    );
    assert!(!err.contains("shop.limit"), "{err}");
    AppBuilder::new()
        .module(M("shop", |app| {
            app.rule(Rule("shop.limit"));
        }))
        .build()
        .expect("a rule in the space of its module builds");
}

/// An application module: `code`, the manifest `manifest` (with its version given) and the
/// registrations `f`; the obligations of D13 apply to it.
struct App1<F: Fn(&mut CoreBuilder<'_>)>(
    &'static str,
    fn(crate::platform::manifest::Manifest) -> crate::platform::manifest::Manifest,
    F,
);

impl<F: Fn(&mut CoreBuilder<'_>)> Module for App1<F> {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        (self.1)(
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0"),
        )
    }
    fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
        (self.2)(&mut m.app().core())
    }
}

fn register(code: &str) -> crate::RegisterDef {
    crate::RegisterDef::balance(code, "Регістр")
        .dim("item", "Предмет", None)
        .resource("amount", "Сума", crate::ResourceKind::Amount)
}

/// A print form of the tests: its metadata only.
struct Form(crate::platform::print::PrintFormMeta);

impl crate::platform::print::PrintForm for Form {
    fn meta(&self) -> crate::platform::print::PrintFormMeta {
        self.0.clone()
    }
    fn build(
        &self,
        _: &crate::platform::print::PrintCtx<'_>,
        _: crate::platform::print::PrintInput<'_>,
    ) -> crate::error::Result<crate::platform::print::PrintSource> {
        Err(crate::error::Error::internal("not printed"))
    }
}

/// D03 also covers the codes of objects: when the module `zz` declares a document `yy.doc`, a
/// register `yy.reg` or a catalog `yy.cat` in the namespace of the module `yy`, or a document
/// `freedoc` without any prefix, `build` fails. The space is the part before the first dot
/// (`zz.doc`).
#[test]
fn a_code_of_an_object_outside_the_namespace_of_its_module_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(App1("yy", |m| m, |_| {}))
            .module(App1(
                "zz",
                |m| m,
                |app| {
                    app.document(doc(DocumentTypeMeta::new("yy.doc", "Д", "Д", "")));
                    app.document(doc(DocumentTypeMeta::new("freedoc", "Д", "Д", "")));
                    app.catalog(CatalogTypeMeta::of("yy.cat", "Т", "Т"));
                    app.register(register("yy.reg"));
                    app.report(Rep(ReportMeta::new("freerep", "З", "")));
                    app.print_form(Form(
                        crate::platform::print::PrintFormMeta::new("freeform", "Ф")
                            .document("zz.doc"),
                    ));
                    // The space before the first dot, not a prefix with «_» (epoch 8): the old
                    // forms `zz_x` and `zz` are outside, as is an empty name.
                    app.document(doc(DocumentTypeMeta::new("zz_old", "Д", "Д", "")));
                    app.catalog(CatalogTypeMeta::of("zz", "Т", "Т"));
                    app.catalog(CatalogTypeMeta::of("zz.", "Т", "Т"));
                    // the module's own: `<space>.<name>`
                    app.document(doc(DocumentTypeMeta::new("zz.doc", "Д", "Д", "")));
                    app.catalog(CatalogTypeMeta::of("zz.cat", "Т", "Т"));
                },
            )),
    );
    for text in [
        "D03 [zz] тип документа «yy.doc» поза простором модуля (zz)",
        "D03 [zz] тип документа «freedoc» поза простором модуля (zz)",
        "D03 [zz] довідник «yy.cat» поза простором модуля (zz)",
        "D03 [zz] регістр «yy.reg» поза простором модуля (zz)",
        "D03 [zz] звіт «freerep» поза простором модуля (zz)",
        "D03 [zz] друкована форма «freeform» поза простором модуля (zz)",
        "D03 [zz] тип документа «zz_old» поза простором модуля (zz)",
        "D03 [zz] довідник «zz» поза простором модуля (zz)",
        "D03 [zz] довідник «zz.» поза простором модуля (zz)",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    assert!(!err.contains("«zz.doc» поза"), "{err}");
    assert!(!err.contains("«zz.cat» поза"), "{err}");
    // Test registrations have no namespace of codes (`Manifest::of_tests`).
    let err = error_of(AppBuilder::new().module(M("zz", |app| {
        app.document(doc(DocumentTypeMeta::new("freedoc", "Д", "Д", "")));
        app.document(doc(DocumentTypeMeta::new("bad", "Д", "Д", "")));
        app.document(doc(DocumentTypeMeta::new("bad", "Д", "Д", "")));
    })));
    assert!(!err.contains("D03"), "{err}");
}

/// A test wizard step: just a code.
#[repr(transparent)]
struct Step(&'static str);

impl crate::platform::setup::SetupStep for Step {
    fn code(&self) -> &str {
        self.0
    }
    fn order(&self) -> u32 {
        500
    }
    fn run(
        &self,
        _: &mut crate::ctx::WriteCtx<'_>,
        _: &crate::platform::setup::SetupDraft,
        _: &mut crate::platform::setup::SetupState,
    ) -> crate::error::Result<()> {
        Ok(())
    }
}

/// A test calculator: just a code.
#[repr(transparent)]
struct Calc(&'static str);

impl crate::calc::Calculator for Calc {
    fn code(&self) -> &str {
        self.0
    }
    fn watches(&self) -> &[&str] {
        &[]
    }
    fn recalc(
        &self,
        _: &mut crate::platform::ledger::derived::DerivedTx<'_, '_>,
        _: &kernel::Id,
        _: &[crate::calc::DimKey],
        _: kernel::Moment,
    ) -> crate::error::Result<()> {
        Ok(())
    }
}

/// The codes of a module's calculator (the `source` of its rows), closing step and wizard step are
/// `<space>.<name>` too: D03 is an error without exceptions. Those of the core have no space. The
/// rule of a calculator follows its code (`zz.calc.incremental_equals_full`).
#[test]
fn a_calculator_and_a_step_of_the_wizard_outside_the_namespace_are_errors() {
    let err = error_of(AppBuilder::new().module(App1(
        "zz",
        |m| m,
        |app| {
            app.calculator(Calc("zz_calc"));
            app.calculator(Calc("zz.ok"));
            app.setup_step(Step("zz_opening"));
            app.setup_step(Step("zz"));
            app.setup_step(Step("zz.setup"));
        },
    )));
    for text in [
        "D03 [zz] калькулятор «zz_calc» поза простором модуля (zz)",
        "D03 [zz] крок майстра «Нова організація» «zz_opening» поза простором модуля (zz)",
        "D03 [zz] крок майстра «Нова організація» «zz» поза простором модуля (zz)",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    assert!(!err.contains("«zz.ok» поза"), "{err}");
    assert!(!err.contains("«zz.setup» поза"), "{err}");
    // A test's registrations have no namespace (`Manifest::of_tests`).
    let err = error_of(AppBuilder::new().module(M("zz", |app| {
        app.calculator(Calc("free_calc"));
        app.document(doc(DocumentTypeMeta::new("bad", "Д", "Д", "")));
        app.document(doc(DocumentTypeMeta::new("bad", "Д", "Д", "")));
    })));
    assert!(!err.contains("D03"), "{err}");
}

/// A document type without a print form (ст. 9 Закону 996-XIV), without its type marker or without
/// a place in the menu is an error of `build` (D13), and so is a report without a place; all are
/// reported at once.
#[test]
fn a_module_without_its_obligations_is_an_error() {
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| m,
        |app| {
            app.document(doc(DocumentTypeMeta::new("mini_act", "Акт", "Акти", "")));
            app.report(Rep(ReportMeta::new("mini_rep", "Звіт", "")));
        },
    )));
    for text in [
        "D13 [mini] тип документа «mini_act»: немає власної типової друкованої форми (ст. 9 Закону 996-XIV",
        "D13 [mini] тип документа «mini_act»: немає маркера типу",
        "D13 [mini] тип документа «mini_act»: немає місця в меню",
        "D13 [mini] звіт «mini_rep»: немає місця в меню",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    // A print form that is not the default one, or of another type, is not the form of the type.
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| m,
        |app| {
            app.document(doc(DocumentTypeMeta::new("mini_act", "Акт", "Акти", "")));
            app.print_form(Form(
                crate::platform::print::PrintFormMeta::new("mini_act_form", "Акт")
                    .document("mini_act"),
            ));
        },
    )));
    assert!(
        err.contains("D13 [mini] тип документа «mini_act»: немає власної типової"),
        "{err}"
    );
    // Its own default form gives no print finding.
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| m,
        |app| {
            app.document(doc(DocumentTypeMeta::new("mini_act", "Акт", "Акти", "")));
            app.print_form(Form(
                crate::platform::print::PrintFormMeta::new("mini_act_form", "Акт")
                    .document("mini_act")
                    .default_form(),
            ));
        },
    )));
    assert!(!err.contains("друкованої форми"), "{err}");
    assert!(
        err.contains("D13 [mini] тип документа «mini_act»: немає маркера типу"),
        "{err}"
    );
}

/// A type that does not print yet is named with its finding (`Manifest::unprinted`); an exception
/// for a type that does print, or that the module does not register, fails `build`. Test
/// registrations (`of_tests`) have no obligations.
#[test]
fn the_exceptions_of_the_print_are_exact() {
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| {
            m.unprinted("mini_act", "звіт §3")
                .unprinted("mini_gone", "звіт §3")
                .unprinted("mini_printed", "звіт §3")
        },
        |app| {
            app.document(doc(DocumentTypeMeta::new("mini_act", "Акт", "Акти", "")));
            app.document(doc(DocumentTypeMeta::new(
                "mini_printed",
                "Акт",
                "Акти",
                "",
            )));
            app.print_form(Form(
                crate::platform::print::PrintFormMeta::new("mini_printed_form", "Акт")
                    .document("mini_printed")
                    .default_form(),
            ));
        },
    )));
    assert!(!err.contains("«mini_act»: немає власної"), "{err}");
    for text in [
        "D13 [mini] тип документа «mini_gone» у переліку документів без друкованої форми \
         (`Manifest::unprinted`), але модуль не оголошує такого типу документа",
        "D13 [mini] тип документа «mini_printed» у переліку документів без друкованої форми \
         (`Manifest::unprinted`), але тип уже має власну типову друковану форму",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    // test registrations
    let app = crate::testing::TestApp::builder()
        .configure(|m| {
            m.document(doc(DocumentTypeMeta::of("act", "Акт", "Акти")));
        })
        .try_build();
    assert!(app.is_ok(), "{:?}", app.err());
}

/// A module an agent sees (here, through its report) says what it does (`Manifest::summary`, the
/// line of `api.overview.modules`, not one made from its labels) and gives a recipe of `api.guide`
/// or the exception that says why there is none (`Manifest::without_guide`). Such an exception for
/// a module that gives a recipe is an error. A module with nothing to discover owes neither.
#[test]
fn a_module_an_agent_sees_describes_itself() {
    let report = |app: &mut CoreBuilder<'_>| {
        app.report(Rep(ReportMeta::new("mini_rep", "Звіт", "")));
    };
    let err = error_of(AppBuilder::new().module(App1("mini", |m| m, report)));
    for text in [
        "D13 [mini] немає рядка опису модуля для агента (назва модуля — не опис). Назва стоїть поруч",
        "D13 [mini] немає рецепта api.guide: `Manifest::guide(",
    ] {
        assert!(err.contains(text), "{text}: {err}");
    }
    // The label is not a line about the module.
    let err = error_of(AppBuilder::new().module(App1("mini", |m| m.summary("mini"), report)));
    assert!(err.contains("D13 [mini] немає рядка опису модуля"), "{err}");
    // Nor may the line open with the label: the label stands next to it.
    type Line = fn(crate::platform::manifest::Manifest) -> crate::platform::manifest::Manifest;
    let lines: [Line; 3] = [
        |m| m.summary("mini: звіт"),
        |m| m.summary("Mini — звіт"),
        |m| m.summary("MINI"),
    ];
    for line in lines {
        let err = error_of(AppBuilder::new().module(App1("mini", line, report)));
        assert!(
            err.contains("D13 [mini] рядок опису модуля повторює його назву «mini» на початку"),
            "{err}"
        );
    }
    // A word that merely begins like the label is not the label, but an area name ahead of the line
    // is rejected (the first item holds «: » or « — »).
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| m.summary("minimal звіт, рахунки"),
        report,
    )));
    assert!(!err.contains("рядок опису модуля"), "{err}");
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| m.summary("Торгівля: звіт, рахунки"),
        report,
    )));
    assert!(
        err.contains("D13 [mini] рядок опису модуля починається з назви ділянки «Торгівля»"),
        "{err}"
    );
    // The line plus the exception: no part of the description is missing.
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| {
            m.summary("Звіт міні")
                .without_guide("рецепта ще немає; шлях — api.module mini")
        },
        report,
    )));
    assert!(!err.contains("немає рядка опису"), "{err}");
    assert!(!err.contains("api.guide"), "{err}");
    // A recipe and its exception at once.
    let err = error_of(AppBuilder::new().module(App1(
        "mini",
        |m| {
            m.summary("Звіт міні")
                .guide("topic: mini")
                .without_guide("рецепта немає")
        },
        report,
    )));
    assert!(
        err.contains(
            "D13 [mini] модуль дає рецепти api.guide, але оголошує, що їх немає \
             (`Manifest::without_guide`): приберіть виняток"
        ),
        "{err}"
    );
    // A module with nothing for an agent to discover owes no description.
    let app = AppBuilder::new()
        .module(App1("mini", |m| m, |_app| {}))
        .build();
    assert!(app.is_ok(), "{:?}", app.err());
}

/// A module of the tests over the builder of a module (the catalogue of notices is a verb of
/// [`crate::platform::app::ModuleBuilder`]); like [`M`], of the tests.
struct MB<F: Fn(&mut crate::platform::app::ModuleBuilder<'_>)>(&'static str, F);

impl<F: Fn(&mut crate::platform::app::ModuleBuilder<'_>)> Module for MB<F> {
    fn manifest(&self) -> crate::platform::manifest::Manifest {
        crate::platform::manifest::Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

mod notices {
    use super::*;
    use crate::notice::{Confirmation, Fix, NoticeKind, NoticeNorm, NoticeSpec};

    crate::notices! {
        /// Confirmed through a method of a module the build lacks.
        enum Absent {
            Export = "shop.export_mismatch" => NoticeSpec {
                label: "Розбіжність з обліком",
                kind: NoticeKind::Confirm {
                    confirmation: Confirmation::Param { method: "regforms.export", param: "confirmed" },
                },
                condition: "Рядок форми не дорівнює оборотам рахунку",
                norm: NoticeNorm::Program { reason: "Бухгалтер підтверджує розбіжність" },
                fix: Fix::method("regforms.preview", "Звірте форму з обліком"),
            },
        }
    }

    crate::notices! {
        /// Confirmed through a method of the module itself that it does not register.
        enum OwnMissing {
            Export = "shop.own_mismatch" => NoticeSpec {
                label: "Розбіжність з обліком",
                kind: NoticeKind::Confirm {
                    confirmation: Confirmation::Param { method: "shop.export", param: "confirmed" },
                },
                condition: "Рядок форми не дорівнює оборотам рахунку",
                norm: NoticeNorm::Program { reason: "Бухгалтер підтверджує розбіжність" },
                fix: Fix::method("regforms.preview", "Звірте форму з обліком"),
            },
        }
    }

    crate::notices! {
        /// Declaration texts that are wrong in any build.
        enum BadTexts {
            NoAction = "shop.no_action" => NoticeSpec {
                label: "Немає коду",
                kind: NoticeKind::Warning,
                condition: "Немає коду",
                norm: NoticeNorm::Program { reason: "" },
                fix: Fix::Informational,
            },
        }
    }

    fn subjects(app: &App) -> Vec<(Check, Mode, String)> {
        app.declaration_findings()
            .iter()
            .map(|f| (f.check, f.mode, f.subject.clone()))
            .collect()
    }

    /// In a module's tests `vat` is built without `regforms`: the form, and the notice with it, is
    /// not in this build, so both the action and the confirmation are only reported. The full
    /// application accepts no such report (`declarations.rs`).
    #[test]
    fn a_confirmation_through_a_module_the_build_lacks_is_a_report() {
        let app = AppBuilder::new()
            .module(MB("shop", |m| {
                m.notices::<Absent>();
            }))
            .build()
            .expect("a report only");
        assert_eq!(
            subjects(&app),
            vec![
                (
                    Check::D17,
                    Mode::Report,
                    "notice:shop.export_mismatch:fix".to_string()
                ),
                (
                    Check::D17,
                    Mode::Report,
                    "notice:shop.export_mismatch:confirmation".to_string()
                ),
            ]
        );
    }

    #[test]
    fn a_confirmation_through_a_missing_method_of_the_module_is_an_error() {
        let err = error_of(AppBuilder::new().module(MB("shop", |m| {
            m.notices::<OwnMissing>();
        })));
        assert!(
            err.contains(
                "D17 [shop] попередження «shop.own_mismatch»: метод підтвердження «shop.export» не зареєстровано"
            ),
            "{err}"
        );
    }

    #[test]
    fn the_texts_and_the_action_of_a_declaration_are_errors() {
        let err = error_of(AppBuilder::new().module(MB("shop", |m| {
            m.notices::<BadTexts>();
        })));
        for part in [
            "умова повторює назву",
            "попередження програми без пояснення",
            "лише інформаційне попередження може бути без дії, а це — WARNING",
        ] {
            assert!(err.contains(part), "{part}: {err}");
        }
    }

    /// D02: a code is declared once, across the catalogues of the build.
    #[test]
    fn a_code_declared_twice_is_an_error() {
        let err = error_of(
            AppBuilder::new()
                .module(MB("shop", |m| {
                    m.notices::<Absent>();
                }))
                .module(MB("shop2", |m| {
                    m.notices::<Absent>();
                })),
        );
        assert!(
            err.contains("D02 [shop2] попередження «shop.export_mismatch»: код уже оголошено в каталозі модуля «shop»"),
            "{err}"
        );
    }
}
