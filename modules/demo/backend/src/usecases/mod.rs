//! The JSON-RPC methods of the demo module as use cases.

mod extend;
mod seed;
mod template_list;

pub use extend::{DemoExtend, DemoExtendInput};
pub use seed::{DemoSeed, DemoSeedInput, SEED_TITLE};
pub use template_list::TemplateList;

use engine::ModuleBuilder;

/// The seeder of the demo data (`system.reset {seedDemo}` and the server call it, the point
/// `engine::app::DemoMethods`).
pub const SEED: &str = <DemoSeed as engine::usecase::Job>::NAME;
/// The list of the demo templates.
pub const TEMPLATES: &str = <TemplateList as engine::artifacts::Artifact>::NAME;
/// The next steps of a volume database.
pub const EXTEND: &str = <DemoExtend as engine::usecase::Job>::NAME;

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.job(DemoSeed).job(DemoExtend).artifact(TemplateList);
}

#[cfg(test)]
mod tests {
    use crate::DemoModule;
    use engine::testing::TestApp;

    #[test]
    fn module_registers_its_methods() {
        let mut t = TestApp::builder().module(DemoModule).build();
        let info = t.ok("system.info.get", serde_json::json!({}));
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "demo"));
        let methods = t.ok("rpc.discover", serde_json::json!({}));
        let methods = methods["methods"].as_array().unwrap();
        for name in ["demo.seed", "demo.extend", "demo.template.list"] {
            assert!(
                methods
                    .iter()
                    .any(|m| m["name"] == name && m["x-module"] == "demo"),
                "{name}"
            );
        }
    }

    /// The demo data jobs declare a step (`Job::STEP_HOLD`: a module names no long class). Their
    /// `x-hold` is the class of a part of the demo data, which the engine derives from the
    /// `DemoMethods` extension point, because a step that runs a part may hold the writer as long
    /// as a part may. The list of the templates is an ordinary call.
    #[test]
    fn the_class_of_the_steps_of_the_demo_data_is_derived_by_the_engine() {
        use engine::usecase::{Hold, Job};
        assert_eq!(<super::DemoSeed as Job>::STEP_HOLD, Hold::Step);
        assert_eq!(<super::DemoExtend as Job>::STEP_HOLD, Hold::Step);
        let t = TestApp::builder().module(DemoModule).build();
        // The class the method is registered with is its `x-hold` in `rpc.discover`, and a long
        // class is marked `x-blocksOthers`.
        let hold = |name: &str| {
            t.app
                .rpc_method(name)
                .unwrap_or_else(|| panic!("{name}"))
                .ext()
                .hold()
        };
        for name in [super::SEED, super::EXTEND] {
            assert_eq!(hold(name).code(), "LONG_DEMO_PART", "{name}");
            assert!(matches!(hold(name), Hold::Long(_)), "{name}");
        }
        assert_ne!(hold(super::TEMPLATES).code(), "LONG_DEMO_PART");
    }

    #[test]
    fn seeding_needs_the_other_modules() {
        let mut t = TestApp::builder().module(DemoModule).build();
        let err = t.err("demo.seed", serde_json::json!({}));
        assert_eq!(err.code, 1006);
        assert!(err.message.contains("модул"), "{}", err.message);
        // No module of the application writes a part of the template (its modules are those of its
        // parts).
        let err = t.err("demo.seed", serde_json::json!({"template": "demo_fop3"}));
        assert_eq!(err.code, 1006);
        assert!(
            err.message.contains("ФОП Тестова") && err.message.contains("модулі, що пишуть"),
            "{}",
            err.message
        );
    }

    #[test]
    fn templates_without_their_modules_are_not_available() {
        let mut t = TestApp::builder()
            .module(DemoModule)
            .today(engine::testing::date("2026-10-30"))
            .build();
        let list = t.ok("demo.template.list", serde_json::json!({}));
        let list = list.as_array().unwrap();
        assert_eq!(list.len(), 5);
        for tpl in list {
            assert_eq!(tpl["available"], false, "{tpl}");
            assert!(
                tpl["reason"]
                    .as_str()
                    .unwrap()
                    .starts_with("Буде в наступній версії"),
                "{tpl}"
            );
            if tpl["code"] == "demo_it_diia" {
                // From 2026 only; on 30 October 2026 that means August–September.
                assert_eq!(tpl["years"], serde_json::json!([2026]), "{tpl}");
                assert_eq!(tpl["defaultYear"], 2026);
                assert_eq!(tpl["workingPeriodHint"], "2026-09");
                continue;
            }
            let years = if tpl["code"] == "demo_trade_retail" {
                serde_json::json!([2025])
            } else {
                serde_json::json!([2025, 2026])
            };
            assert_eq!(tpl["years"], years, "{tpl}");
            assert_eq!(tpl["defaultYear"], 2025);
            assert_eq!(tpl["workingPeriodHint"], "2025-12");
        }
    }

    #[test]
    fn an_unknown_template_is_a_field_error() {
        let mut t = TestApp::builder().module(DemoModule).build();
        let err = t.err(
            "demo.seed",
            serde_json::json!({"template": "demo_bank", "year": "x"}),
        );
        assert_eq!(err.code, 1001);
        let fields: Vec<&str> = err.data["messages"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["field"].as_str().unwrap())
            .collect();
        assert_eq!(fields, ["template", "year"], "{:#}", err.data);
    }
}
