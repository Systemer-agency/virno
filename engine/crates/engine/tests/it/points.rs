//! Extension points: a module contributes as itself (`m.contribute`), readers take the
//! contributions according to the point's arity, a second contribution to a point that takes one is
//! D08, a contribution to a point whose owner is not in the build is dropped with D05 (`Report`),
//! the owner checks the contributions in `verify` over a `BuildView`, and a module checks its
//! registrations through the `BuildChecks` point.

use std::sync::Arc;

use engine::app::{BuildChecks, BuildView, Contribution, Many, One, Optional, Point};
use engine::platform::declare::{Check, Findings};
use engine::prelude::*;
use engine::{AppBuilder, EngineModule};
use pretty_assertions::assert_eq;

trait Greeting: Send + Sync {
    fn hello(&self) -> String;
}

impl Point for dyn Greeting {
    type Item = dyn Greeting;
    type Arity = Optional;
    const NAME: &'static str = "pt_greeting";
}

impl<T: Greeting + 'static> engine::app::Accepts<T> for dyn Greeting {
    fn item(value: T) -> Arc<dyn Greeting> {
        Arc::new(value)
    }
}

struct Ukrainian(&'static str);

impl Greeting for Ukrainian {
    fn hello(&self) -> String {
        self.0.to_string()
    }
}

/// A service: a module that `requires` it gets exactly one.
struct Tariff;

impl Point for Tariff {
    type Item = String;
    type Arity = One;
    const NAME: &'static str = "pt_tariff";
}

/// A registry: the owner refuses an empty name (`verify`).
struct Names;

impl Point for Names {
    type Item = String;
    type Arity = Many;
    const NAME: &'static str = "pt_names";

    fn verify(items: &[Contribution<String>], view: &BuildView<'_>, out: &mut Findings) {
        for c in items.iter().filter(|c| c.item().is_empty()) {
            out.add(
                Check::D05,
                c.module(),
                "point:pt_names",
                format!(
                    "порожня назва; модулів у збірці: {}",
                    view.manifests().len()
                ),
            );
        }
    }
}

/// The owner of the points (the core in the application).
struct Owner;

impl Module for Owner {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("pt_owner", "Власник")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, _m: &mut ModuleBuilder<'_>) {}
}

/// Only the core and the crates of the platform level declare points.
impl engine::PlatformModule for Owner {
    fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
        c.point::<dyn Greeting>().point::<Tariff>().point::<Names>();
    }
}

/// A module that contributes what its closure says.
struct Contributor(&'static str, fn(&mut ModuleBuilder<'_>));

impl Module for Contributor {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(self.0, self.0)
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
    }
    fn register(&self, m: &mut ModuleBuilder<'_>) {
        (self.1)(m)
    }
}

/// A consumer that requires the service.
struct Consumer;

impl Module for Consumer {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("pt_consumer", "Споживач")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
            .of_tests()
            .requires::<Tariff>()
            .uses::<dyn Greeting>()
            .gathers::<Names>()
    }
    fn register(&self, _m: &mut ModuleBuilder<'_>) {}
}

/// Returns the error of an application build that must fail.
fn failed(modules: &[&dyn Module]) -> String {
    failed_on(&[], modules)
}

fn build(modules: &[&dyn Module]) -> std::result::Result<engine::App, String> {
    build_on(&[], modules)
}

/// [`failed`] with crates of the platform level after the core.
fn failed_on(platform: &[&dyn engine::PlatformModule], modules: &[&dyn Module]) -> String {
    match build_on(platform, modules) {
        Ok(_) => panic!("the build must fail"),
        Err(e) => e,
    }
}

/// [`build`] with crates of the platform level after the core.
fn build_on(
    platform: &[&dyn engine::PlatformModule],
    modules: &[&dyn Module],
) -> std::result::Result<engine::App, String> {
    let mut b = AppBuilder::new();
    b.add_platform_module(&EngineModule);
    for p in platform {
        b.add_platform_module(*p);
    }
    for m in modules {
        b.add_module(*m);
    }
    b.build().map_err(|e| e.to_string())
}

fn names(m: &mut ModuleBuilder<'_>) {
    m.contribute::<Names>("перша".to_string())
        .contribute::<Names>("друга".to_string());
}

fn other_names(m: &mut ModuleBuilder<'_>) {
    m.contribute::<Names>("третя".to_string());
}

#[test]
fn the_readers_take_the_contributions_by_the_arity() {
    let app = build_on(
        &[&Owner],
        &[
            &Contributor("pt_a", |m| {
                m.contribute::<dyn Greeting>(Ukrainian("Добрий день"))
                    .contribute::<Tariff>("Т-1".to_string());
                names(m);
            }),
            &Contributor("pt_b", other_names),
            &Consumer,
        ],
    )
    .expect("builds");
    assert_eq!(app.port::<dyn Greeting>().unwrap().hello(), "Добрий день");
    assert_eq!(app.service::<Tariff>().unwrap(), "Т-1");
    // In registration order of the modules, each with the module that contributed it.
    let many: Vec<(&str, &str)> = app
        .contributions::<Names>()
        .iter()
        .map(|c| (c.module().as_str(), c.item().as_str()))
        .collect();
    assert_eq!(
        many,
        [("pt_a", "перша"), ("pt_a", "друга"), ("pt_b", "третя")]
    );
    assert_eq!(
        app.contributors("pt_names")
            .iter()
            .map(|m| m.as_str())
            .collect::<Vec<_>>(),
        ["pt_a", "pt_a", "pt_b"]
    );
}

#[test]
fn without_a_contribution_each_arity_has_its_one_behaviour() {
    let app = build_on(&[&Owner], &[]).expect("builds");
    // `Optional`: the concept is absent
    assert!(app.port::<dyn Greeting>().is_none());
    // `Many`: empty
    assert!(app.contributions::<Names>().is_empty());
    // `One` read without `requires`: the internal error of the arity
    let err = app.service::<Tariff>().unwrap_err().to_string();
    assert!(
        err.contains("точка «pt_tariff» без внеску: модуль не оголосив requires"),
        "{err}"
    );
    // `One` that a module `requires`: `build` fails
    let err = failed_on(&[&Owner], &[&Consumer]);
    assert!(
        err.contains("D09 [pt_consumer] маніфест вимагає точку «pt_tariff» (`")
            && err.contains("Tariff`), але жоден модуль застосунку її не вносить"),
        "{err}"
    );
}

#[test]
fn a_second_contribution_to_a_point_of_one_is_d08() {
    let err = failed_on(
        &[&Owner],
        &[
            &Contributor("pt_a", |m| {
                m.contribute::<dyn Greeting>(Ukrainian("a"));
            }),
            &Contributor("pt_b", |m| {
                m.contribute::<dyn Greeting>(Ukrainian("b"))
                    .contribute::<Tariff>("1".to_string())
                    .contribute::<Tariff>("2".to_string());
            }),
        ],
    );
    assert!(
        err.contains(
            "D08 [pt_b] точка «pt_greeting» має лише один внесок, а внесли «pt_a» і «pt_b»"
        ),
        "{err}"
    );
    assert!(
        err.contains("D08 [pt_b] точка «pt_tariff» має лише один внесок, а внесли «pt_b» і «pt_b»"),
        "{err}"
    );
}

#[test]
fn a_contribution_to_a_point_without_its_owner_is_dropped_with_a_report() {
    // A test of a module without the crate that owns the point (`print`, `regforms`).
    let app = build(&[&Contributor("pt_a", |m| {
        m.contribute::<dyn Greeting>(Ukrainian("a"));
        names(m);
    })])
    .expect("builds");
    assert!(app.port::<dyn Greeting>().is_none());
    assert!(app.contributions::<Names>().is_empty());
    let found: Vec<String> = app
        .declaration_findings()
        .iter()
        .filter(|f| f.check == Check::D05)
        .map(|f| f.text.clone())
        .collect();
    assert_eq!(
        found,
        [
            "D05 [pt_a] внесок у точку «pt_greeting»: точку не оголошено — її власника немає в збірці",
            "D05 [pt_a] внесок у точку «pt_names»: точку не оголошено — її власника немає в збірці",
        ]
    );
}

#[test]
fn the_owner_checks_the_contributions_over_the_view() {
    let err = failed_on(
        &[&Owner],
        &[&Contributor("pt_a", |m| {
            m.contribute::<Names>(String::new());
        })],
    );
    assert!(
        err.contains("D05 [pt_a] порожня назва; модулів у збірці: 3"),
        "{err}"
    );
}

#[test]
fn a_module_checks_its_registrations_through_build_checks() {
    fn check(view: &BuildView<'_>, errors: &mut Vec<String>) {
        if view.catalog_meta("counterparty").is_some() && !view.has_register("pt_nothing") {
            errors.push("module `pt_a`: no register `pt_nothing`".to_string());
        }
    }
    let err = failed(&[&Contributor("pt_a", |m| {
        m.contribute::<BuildChecks>(check);
    })]);
    assert!(
        err.contains("module `pt_a`: no register `pt_nothing`"),
        "{err}"
    );
    // The platform extension point has an owner in every application.
    let app = AppBuilder::new().build().expect("an empty application");
    let platform: Vec<&str> = app.points().iter().map(|p| p.name).collect();
    assert!(platform.contains(&"build_checks"), "{platform:?}");
}

#[test]
fn the_ports_of_the_core_are_points_with_their_arity() {
    let app = build(&[]).expect("the core builds");
    let arity = |name: &str| {
        app.points()
            .iter()
            .find(|p| p.name == name)
            .map(|p| (p.arity.name(), p.owner.as_str(), p.is_port()))
    };
    assert_eq!(arity("costing_provider"), Some(("One", "engine", true)));
    assert_eq!(arity("debt_settlement"), Some(("Optional", "engine", true)));
    assert_eq!(arity("work_calendar"), Some(("Optional", "engine", true)));
    assert_eq!(arity("policy_checks"), Some(("Many", "engine", false)));
    assert_eq!(
        arity("cash_order_series"),
        Some(("Optional", "engine", false))
    );
    // The lock date guard is not an extension point: no module provides it.
    assert_eq!(arity("period_open_guard"), None);
}

/// A document type of the module `pt_shop` (its input VAT is given per type).
fn shop_receipt(m: &mut ModuleBuilder<'_>) {
    m.document(engine::testing::FnDocument::new(
        DocumentTypeMeta::of("pt_receipt", "Надходження", "Надходження"),
        |_, _| Ok(MovementSet::new()),
    ));
}

fn no_input(_: &dyn engine::BoundedReads, _: &Document) -> Result<engine::vat::input::VatInput> {
    Ok(engine::vat::input::VatInput {
        rows: Vec::new(),
        gross: Amount::ZERO,
        vat: Amount::ZERO,
    })
}

engine::document_kind!(PtReceipt = "pt_receipt");
// A typo in the code of a marker: the marker names a type no module registers.
engine::document_kind!(PtReceiptTypo = "pt_reciept");

fn input_of<K: engine::typed::Kind>(m: &mut ModuleBuilder<'_>) {
    m.contribute::<engine::vat::input::VatInputRows>(engine::app::ByDocType::of::<K>(
        no_input as engine::vat::input::InputRows,
    ));
}

/// A «per document type» contribution must name a type that is in the build and belongs to the
/// contributing module: every reference must resolve, and a typo would leave the rows unread.
#[test]
fn a_contribution_per_document_type_names_a_type_of_its_module() {
    // Naming the module's own type builds.
    build(&[&Contributor("pt_shop", |m| {
        shop_receipt(m);
        input_of::<PtReceipt>(m);
    })])
    .expect("the rows of its own type");
    // A type that is not registered.
    let err = failed(&[&Contributor("pt_shop", |m| {
        shop_receipt(m);
        input_of::<PtReceiptTypo>(m);
    })]);
    assert!(
        err.contains(
            "D05 [pt_shop] точка «vat_input_rows»: тип документа «pt_reciept» не зареєстровано"
        ),
        "{err}"
    );
    // Naming another module's type fails the build.
    let err = failed(&[
        &Contributor("pt_shop", shop_receipt),
        &Contributor("pt_other", input_of::<PtReceipt>),
    ]);
    assert!(
        err.contains(
            "D06 [pt_other] точка «vat_input_rows»: тип документа «pt_receipt» належить модулю «pt_shop»: внесок за тип документа дає лише його модуль"
        ),
        "{err}"
    );
}

/// A point of a crate named as a point of the platform: the code of a point is unique.
struct Shadow;

impl Point for Shadow {
    type Item = String;
    type Arity = Many;
    const NAME: &'static str = "chart_patches";
}

#[test]
fn a_point_named_as_a_point_of_the_platform_is_d02() {
    struct ShadowOwner;
    impl Module for ShadowOwner {
        fn manifest(&self) -> engine::Manifest {
            engine::Manifest::new("pt_owner", "Власник")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, _m: &mut ModuleBuilder<'_>) {}
    }
    impl engine::PlatformModule for ShadowOwner {
        fn register_core(&self, c: &mut engine::app::CoreBuilder<'_>) {
            c.point::<Shadow>();
        }
    }
    let err = failed_on(&[&ShadowOwner], &[]);
    assert!(
        err.contains(
            "D02 [pt_owner] точку внеску «chart_patches» оголошено двічі: модулями «engine» і «pt_owner»"
        ),
        "{err}"
    );
}
