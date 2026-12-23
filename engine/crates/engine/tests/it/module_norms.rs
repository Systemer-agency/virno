//! A module declares its own typed keys for norms of the legislation (`engine::norms::keys`): the
//! key's constructor checks the kind of its description at compile time (in a `const`); the module
//! registers the description with `ModuleBuilder::norms` and reads the value as its type,
//! `KEY.on(ctx, date)`. A code declared twice (by the core and a module, or by two modules) is D02,
//! an error of `App::build`; `norms.list` names the module that declared each norm.

use engine::kernel::{Amount, Days, Percent};
use engine::norms::keys::{self, Norm};
use engine::norms::{NormDef, NormKind};
use engine::prelude::*;
use engine::testing::{TestApp, date};
use pretty_assertions::assert_eq;
use serde_json::json;

/// Щорічна основна відпустка, календарних днів: a key of the module, as `hr.annual_leave_days` of
/// the HR records.
const LEAVE_DAYS: Norm<Days> = Norm::days(keys::def(
    "test_hr.leave_days",
    "Тест: щорічна основна відпустка, календарних днів",
    NormKind::Integer,
    None,
));
/// A rate stored in percent (`15` means 15 %).
const SURCHARGE: Norm<Percent> = Norm::percent(keys::def(
    "test_hr.surcharge",
    "Тест: надбавка, %",
    NormKind::Decimal,
    Some(2),
));
/// An amount in hryvnias.
const FEE: Norm<Amount> = Norm::amount(keys::def(
    "test_hr.fee",
    "Тест: збір, грн",
    NormKind::Amount,
    Some(2),
));

/// A module with its own parameters.
struct Hr;

impl Module for Hr {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("test_hr", "test_hr")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        const DEFS: &[NormDef] = &[LEAVE_DAYS.def(), SURCHARGE.def(), FEE.def()];
        m.norms(DEFS);
        // Their built-in versions are a data file of the module (`engine::norm_data!` in a crate).
        m.norm_data(engine::norms::NormData {
            file: "test_hr/norms/test_hr.yaml",
            text: HR_DATA,
        });
    }
}

/// The data file of the built-in versions of [`Hr`].
const HR_DATA: &str = r#"
test_hr.leave_days:
  - from: 2026-01-01
    value: "24"
    article: "Тест, ст. 1"
test_hr.surcharge:
  - from: 2026-01-01
    value: "15"
    article: "Тест, ст. 2"
test_hr.fee:
  - from: 2026-01-01
    value: "100.5"
    article: "Тест, ст. 3"
"#;

fn set(t: &mut TestApp, code: &str, from: &str, value: &str) {
    t.ok(
        "norms.versions.set",
        json!({"code": code, "validFrom": from, "value": value, "legalRef": "Тест"}),
    );
}

#[test]
fn a_module_declares_a_key_and_reads_it_as_its_type() {
    let mut t = TestApp::builder().module(Hr).build();
    // The descriptions are those of the keys: `norms.list`, the checks of `norms.versions.set`.
    for key in [LEAVE_DAYS.def(), SURCHARGE.def(), FEE.def()] {
        assert_eq!(t.read(|ctx| Ok(ctx.app().norm_def(key.code))), Some(key));
    }
    let listed = t.ok("norms.list", json!({}));
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d["code"] == "test_hr.leave_days"
                && d["owner"] == "test_hr"
                && d["unit"] == "DAYS"
                && d["form"] == "VALUE"
                && d["withoutVersion"] == "UNSET"
                && d["group"] == "GENERAL"),
        "{listed}"
    );
    set(&mut t, "test_hr.leave_days", "2026-01-01", "24");
    set(&mut t, "test_hr.surcharge", "2026-01-01", "15");
    set(&mut t, "test_hr.fee", "2026-01-01", "100.5");
    set(&mut t, "test_hr.leave_days", "2026-07-01", "28");
    let d = date("2026-03-01");
    assert_eq!(t.read(|ctx| LEAVE_DAYS.on(ctx, d)), Days::new(24));
    assert_eq!(
        t.read(|ctx| LEAVE_DAYS.on(ctx, date("2026-07-01"))),
        Days::new(28)
    );
    assert_eq!(t.read(|ctx| SURCHARGE.on(ctx, d)), Percent::from_int(15));
    assert_eq!(t.read(|ctx| FEE.on(ctx, d)).to_string(), "100.50");
    // A value of another kind is refused by `norms.versions.set` (the description is registered).
    t.err(
        "norms.versions.set",
        json!({"code": "test_hr.leave_days", "validFrom": "2026-02-01", "value": "24.5", "legalRef": "Тест"}),
    );
    // Not set on the date: as «не діє» the reading is `None`, as «не задано» `on` is the error of
    // `ReadCtx::norm_str`.
    let before = date("2025-06-01");
    assert_eq!(
        t.read(|ctx| LEAVE_DAYS.or_not_in_force().on(ctx, before)),
        None
    );
    let typed = t.read(|ctx| Ok(LEAVE_DAYS.on(ctx, before).unwrap_err().to_string()));
    let by_code = t.read(|ctx| {
        Ok(engine::testing::norm_str(ctx, LEAVE_DAYS.code(), before)
            .unwrap_err()
            .to_string())
    });
    assert_eq!(typed, by_code);
    // The error names the norm by its name in «Норми законодавства».
    assert!(
        typed.contains("Тест: щорічна основна відпустка, календарних днів"),
        "{typed}"
    );
}

/// A test module whose registration is a function.
struct Probe(fn(&mut ModuleBuilder<'_>));

impl Module for Probe {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        (self.0)(m)
    }
}

fn build_error(modules: Vec<Box<dyn Fn(AppBuilder) -> AppBuilder>>) -> String {
    let mut app = AppBuilder::new().platform(engine::EngineModule);
    for m in modules {
        app = m(app);
    }
    match app.db_path(":memory:").build() {
        Ok(_) => panic!("the application was built"),
        Err(e) => e.to_string(),
    }
}

/// The minimum wage again, as a key of a module.
const MIN_WAGE_AGAIN: Norm<Amount> = Norm::amount(keys::def(
    "min_wage",
    "Мінімальна заробітна плата (модуль)",
    NormKind::Amount,
    Some(2),
));

#[test]
fn a_code_declared_twice_is_an_error_of_the_build() {
    // A code of the core.
    let e = build_error(vec![Box::new(|a| {
        a.module(Probe(|app| {
            const DEFS: &[NormDef] = &[MIN_WAGE_AGAIN.def()];
            app.norms(DEFS);
        }))
    })]);
    // D02 in its template, with the module of the first declaration
    assert!(
        e.contains(
            "D02 [probe] норму законодавства «min_wage» оголошено двічі: модулями «engine» і \
             «probe»"
        ),
        "{e}"
    );
    // A code of another module.
    let e = build_error(vec![
        Box::new(|a| a.module(Hr)),
        Box::new(|a| {
            a.module(Probe(|app| {
                const DEFS: &[NormDef] = &[FEE.def()];
                app.norms(DEFS);
            }))
        }),
    ]);
    assert!(
        e.contains(
            "D02 [probe] норму законодавства «test_hr.fee» оголошено двічі: модулями «test_hr» і \
             «probe»"
        ),
        "{e}"
    );
}

/// A module of this test with the norm `probe_days` (declared or not) and the data file `text`.
struct ProbeData {
    declare: bool,
    text: &'static str,
}

impl Module for ProbeData {
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new("probe", "probe")
            .applies_to_all("тестова реєстрація")
            .version("0.1.0")
    }
    fn register(&self, m: &mut engine::ModuleBuilder<'_>) {
        const PROBE_DAYS: Norm<Days> = Norm::days(keys::def(
            "probe_days",
            "Тест: строк, календарних днів",
            NormKind::Integer,
            None,
        ));
        if self.declare {
            const DEFS: &[NormDef] = &[PROBE_DAYS.def()];
            m.norms(DEFS);
        }
        m.norm_data(engine::norms::NormData {
            file: "probe/norms/probe.yaml",
            text: self.text,
        });
    }
}

fn with_data(declare: bool, text: &'static str) -> String {
    build_error(vec![Box::new(move |a| {
        a.module(ProbeData { declare, text })
    })])
}

#[test]
fn a_built_in_version_is_checked_by_the_build() {
    // A version of a code that no module declares.
    let e = with_data(
        false,
        "probe_days:\n  - from: 2026-01-01\n    value: \"5\"\n    article: \"Тест\"\n",
    );
    assert!(e.contains("probe/norms/probe.yaml"), "{e}");
    assert!(e.contains("не оголошує жоден модуль"), "{e}");
    // A value of another kind, «діє по» before «діє з», no basis, a start repeated.
    let e = with_data(
        true,
        "probe_days:\n  - from: 2026-01-01\n    value: \"5.5\"\n    article: \"Тест\"\n  \
         - from: 2026-02-01\n    to: 2026-01-01\n    value: \"6\"\n    article: \"Тест\"\n  \
         - from: 2026-03-01\n    value: \"7\"\n  \
         - from: 2026-03-01\n    value: \"8\"\n    article: \"Тест\"\n",
    );
    assert!(e.contains("цілим невід'ємним числом"), "{e}");
    assert!(e.contains("«діє по» раніше за «діє з»"), "{e}");
    assert!(e.contains("немає підстави"), "{e}");
    assert!(e.contains("з цією датою початку й підставою вже є"), "{e}");
    // A core norm in a module's data file.
    let e = with_data(
        true,
        "probe_days:\n  - from: 2026-01-01\n    value: \"5\"\n    article: \"Тест\"\n\
         min_wage:\n  - from: 2040-01-01\n    value: \"1.00\"\n    article: \"Тест\"\n",
    );
    assert!(e.contains("норму оголошує модуль `engine`"), "{e}");
    // A field the format does not know, a text that is not YAML of versions.
    let e = with_data(
        true,
        "probe_days:\n  - from: 2026-01-01\n    valeu: \"5\"\n",
    );
    assert!(e.contains("probe/norms/probe.yaml"), "{e}");
}

#[test]
fn a_norm_unset_without_a_built_in_version_is_an_error_of_the_build() {
    let e = build_error(vec![Box::new(|a| {
        a.module(Probe(|m| {
            const DEFS: &[NormDef] = &[LEAVE_DAYS.def()];
            m.norms(DEFS);
        }))
    })]);
    assert!(e.contains("«test_hr.leave_days»"), "{e}");
    assert!(e.contains("без жодної вбудованої версії"), "{e}");
}
