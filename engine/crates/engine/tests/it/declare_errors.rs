//! Declaration checks that are errors of `build`: each test declares something the build would
//! otherwise accept (a finding of mode `Report` in `App::declaration_findings`, or a registry where
//! the module order silently decides) and expects the error with its Ukrainian text.

use engine::accounts::ChartPatch;
use engine::app::{ChartPatches, NormFamilies, NormFamily, Policy, Seed};
use engine::extension::{Extension, Of};
use engine::meta::{CatalogTypeMeta, DocumentTypeMeta, FieldMeta};
use engine::policy_checks::PolicyChecks;
use engine::prelude::*;
use engine::testing::{FnDocument, TestApp};
use engine::typed::{CatalogFields, Kind, NoFields, NoTables};
use engine::{AppBuilder, EngineModule, Manifest};

/// A test module: its manifest and registration.
struct As<F: Fn(&mut ModuleBuilder<'_>)>(Manifest, F);

impl<F: Fn(&mut ModuleBuilder<'_>)> Module for As<F> {
    fn manifest(&self) -> Manifest {
        self.0.clone()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

/// The manifest of a test module: its code and a version.
fn manifest(code: &'static str) -> Manifest {
    Manifest::new(code, code)
        .applies_to_all("тестова реєстрація")
        .version("0.1.0")
}

fn nothing(_: &mut ModuleBuilder<'_>) {}

/// The error of a build that must fail.
fn error_of(b: AppBuilder) -> String {
    match b.build() {
        Ok(_) => panic!("the build must fail"),
        Err(e) => e.to_string(),
    }
}

fn doc(meta: DocumentTypeMeta) -> FnDocument {
    FnDocument::new(meta, |_, _| Ok(engine::document::MovementSet::new()))
}

/// D04: a prefix that a module declares is another module's code.
#[test]
fn a_prefix_that_is_the_code_of_another_module_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(As(manifest("d4_a").owns_rpc_prefix("d4_b"), nothing))
            .module(As(manifest("d4_b"), nothing)),
    );
    assert!(
        err.contains("D04 [d4_a] префікс «d4_b» (методи RPC) уже належить модулю «d4_b»"),
        "{err}"
    );
}

/// D06: a module's field names another module's type by its code.
#[test]
fn a_reference_by_a_code_into_another_module_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(As(manifest("d6_a"), |m| {
                m.document(doc(DocumentTypeMeta::new(
                    "d6_a_doc", "Акт", "Акти", "d6_a",
                )));
            }))
            .module(As(manifest("d6_b"), |m| {
                m.document(doc(DocumentTypeMeta::new(
                    "d6_b_doc",
                    "Звіт",
                    "Звіти",
                    "d6_b",
                )
                .fields(vec![FieldMeta::reference("act", "Акт", "d6_a_doc")])));
            })),
    );
    assert!(
        err.contains("D06 [d6_b]")
            && err.contains(
                "«d6_b_doc» посилається на «d6_a_doc» модуля «d6_a»: лише через Cap чи точку"
            ),
        "{err}"
    );
}

engine::catalog_kind!(D6Card = "d6_card");

#[derive(CatalogFields, Debug, Clone, PartialEq)]
struct D6CardData {
    #[field(label = "Примітка")]
    note: Option<String>,
}

engine::typed_catalog!(D6Card => D6CardData);

/// A module's extension of its own card.
struct OwnCardNote;

impl Extension for OwnCardNote {
    type On = Of<D6Card>;
    type Fields = NoFields;
    type Tables = NoTables;
}

/// D06 for extensions: the module `engine` is excepted only for the extensions in
/// `src/accounting/extensions/`; any other extension of `engine` on its own card is an error.
#[test]
fn an_extension_of_the_core_outside_its_folder_is_an_error() {
    let err = error_of(AppBuilder::new().module(As(manifest("engine"), |m| {
        m.catalog(CatalogTypeMeta::of(D6Card::CODE, "Картка", "Картки").data_of::<D6CardData>())
            .typed::<D6Card>();
        m.extend::<OwnCardNote>();
    })));
    assert!(
        err.contains(
            "D06 [engine] розширення «OwnCardNote» розширює свій довідник «d6_card»: свій тип не \
             розширюють"
        ),
        "{err}"
    );
    // The core's extensions in its folder are allowed: the full core builds.
    AppBuilder::new()
        .platform(EngineModule)
        .build()
        .expect("the core builds");
}

/// D09: a manifest without a version, or an area with nothing in it.
#[test]
fn an_incomplete_manifest_is_an_error() {
    let err = error_of(
        AppBuilder::new()
            .module(As(
                Manifest::new("d9_a", "Без версії").applies_to_all("тестова реєстрація"),
                nothing,
            ))
            .module(As(manifest("d9_b").area("d9_empty", "Порожня"), nothing)),
    );
    assert!(
        err.contains("D09 [d9_a] маніфест не задає версії модуля (`version`)"),
        "{err}"
    );
    assert!(
        err.contains("D09 [d9_b] область «d9_empty» нічого не містить"),
        "{err}"
    );
}

/// D03: a policy section or a seeder outside the module's namespace.
#[test]
fn a_policy_section_or_a_seeder_outside_the_namespace_is_an_error() {
    let err = error_of(AppBuilder::new().module(As(manifest("d3_a"), |m| {
        m.policy(Policy::stub_option_in(
            "d3_other",
            None,
            FieldMeta::boolean("flag", "Опція"),
        ));
        m.seed(Seed::run("d3_other.seed", |_| Ok(())));
    })));
    assert!(
        err.contains("D03 [d3_a] розділ політики «d3_other» поза простором модуля (d3_a)"),
        "{err}"
    );
    assert!(
        err.contains(
            "D03 [d3_a] початкове заповнення «d3_other.seed» поза простором модуля (d3_a)"
        ),
        "{err}"
    );
}

/// D07: a module writes a derived metadata field.
#[test]
fn a_derived_field_written_by_a_module_is_an_error() {
    let mut meta = DocumentTypeMeta::new("d7_doc", "Акт", "Акти", "d7_a");
    meta.printable = true;
    let err = error_of(AppBuilder::new().module(As(manifest("d7_a"), move |m| {
        m.document(doc(meta.clone()));
    })));
    assert!(
        err.contains("D07 [d7_a] тип документа «d7_doc»: поле «printable» заповнює ядро"),
        "{err}"
    );
}

/// D02 of `ChartPatches`: two modules patch one account (the account itself or one under it), so
/// the order of its subconto would depend on the order of the modules. One module's patches apply
/// in its own order.
#[test]
fn two_modules_patching_one_account_is_an_error() {
    fn patch(account: &'static str) -> impl Fn(&mut ModuleBuilder<'_>) {
        move |m| {
            m.contribute::<ChartPatches>(ChartPatch::add_subconto(account, "contract"));
        }
    }
    let err = error_of(
        AppBuilder::new()
            .module(As(manifest("cp_a"), patch("63")))
            .module(As(manifest("cp_b"), patch("631"))),
    );
    assert!(
        err.contains(
            "D02 [cp_b] латку плану рахунків на рахунок «631» оголошено двічі: модулями «cp_a» \
             (рахунок «63») і «cp_b»"
        ),
        "{err}"
    );
    let err = error_of(
        AppBuilder::new()
            .module(As(manifest("cp_a"), patch("631")))
            .module(As(manifest("cp_b"), patch("631"))),
    );
    assert!(
        err.contains(
            "D02 [cp_b] латку плану рахунків на рахунок «631» оголошено двічі: модулями «cp_a» і \
             «cp_b»: порядок аналітики рахунку залежав би від порядку модулів"
        ),
        "{err}"
    );
    // One module with two patches of one account, or two modules with two accounts, is fine.
    AppBuilder::new()
        .module(As(manifest("cp_a"), |m| {
            patch("631")(m);
            m.contribute::<ChartPatches>(ChartPatch::add_subconto("631", "division"));
        }))
        .module(As(manifest("cp_b"), patch("632")))
        .build()
        .expect("patches of different accounts");
}

const PF_DEF: engine::norms::NormDef =
    engine::norms::keys::def("pf_rate_<рік>", "Ставка", engine::norms::NUMBER, None);

fn no_member(_: &str) -> bool {
    false
}

/// D02 of `NormFamilies`: two families with nested prefixes would let the family of the first
/// registered module describe a code under both.
#[test]
fn two_families_of_nested_prefixes_are_an_error() {
    fn family(prefix: &'static str) -> impl Fn(&mut ModuleBuilder<'_>) {
        move |m| {
            m.contribute::<NormFamilies>(NormFamily::new(prefix, PF_DEF, no_member));
        }
    }
    let err = error_of(
        AppBuilder::new()
            .module(As(manifest("pf_a"), family("pf_a.rate_")))
            .module(As(manifest("pf_b"), family("pf_a.rate_ug_"))),
    );
    assert!(
        err.contains(
            "D02 [pf_b] сімейство кодів норм «pf_a.rate_ug_…» оголошено двічі: модулями \
             «pf_a» («pf_a.rate_…») і «pf_b»"
        ),
        "{err}"
    );
    AppBuilder::new()
        .module(As(manifest("pf_a"), family("pf_a.rate_")))
        .module(As(manifest("pf_b"), family("pf_b.term_")))
        .build()
        .expect("disjoint prefixes");
}

/// A family describes only the codes under its prefix: a function that recognizes another code
/// is never asked for it.
#[test]
fn a_family_describes_only_the_codes_under_its_prefix() {
    fn any(code: &str) -> bool {
        !code.is_empty()
    }
    let family = NormFamily::new("pf_rate_", PF_DEF, any);
    assert!(family.describe("pf_rate_2026").is_some());
    assert!(family.describe("vat_rate_basic").is_none());
}

/// `PolicyChecks`: errors from two checks on one field are all returned; otherwise only the error
/// of the first registered module would remain, and the order of the modules would decide what the
/// accountant sees.
#[test]
fn the_errors_of_one_field_from_two_checks_are_all_returned() {
    const FIELD: &str = "policy.pc.flag";
    let mut t = TestApp::builder()
        .module(As(manifest("pc_a"), |m| {
            m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(|_ctx, _req, issues| {
                issues.error(FIELD, "перша перевірка");
                Ok(())
            }));
        }))
        .module(As(manifest("pc_b"), |m| {
            m.contribute_arc::<PolicyChecks>(std::sync::Arc::new(|_ctx, _req, issues| {
                // The same error twice in one check is reported once.
                issues
                    .error(FIELD, "друга перевірка")
                    .error(FIELD, "друга перевірка ще раз");
                Ok(())
            }));
        }))
        .build();
    let org = t.catalog(
        "organization",
        "ТОВ «Перевірки»",
        json!({"edrpou": "12345678", "kind": "LEGAL", "accountingStartDate": "2026-01-01"}),
    );
    let err = t.err(
        "policy.set",
        json!({"org": org, "validFrom": "2026-01-01", "policy": {}}),
    );
    let text = err.data.to_string();
    assert!(text.contains("перша перевірка"), "{text}");
    assert!(text.contains("друга перевірка"), "{text}");
    assert!(!text.contains("друга перевірка ще раз"), "{text}");
}
