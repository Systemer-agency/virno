//! What the module gives the application besides its own objects: its menu section and the port
//! `OverheadDistributor`, through which the closing module learns that the production steps
//! distribute 91, without naming the module.

use engine::ports::OverheadDistributor;
use engine::prelude::*;
use engine::stock::{CostingProvider, StockKey};
use engine::testing::{TestApp, date};
use mod_production::ProductionModule;
use serde_json::json;

/// A provider of the costing protocol, which the module requires (the tests post nothing).
struct NoCosting;

impl CostingProvider for NoCosting {
    fn preview_issues(
        &self,
        _: &dyn engine::BoundedReads,
        _: &Id,
        _: Moment,
        lines: &[(StockKey, Qty)],
        _: Option<&engine::typed::AnyDocRef>,
    ) -> Result<Vec<Amount>> {
        Ok(vec![Amount::ZERO; lines.len()])
    }
}

fn app() -> TestApp {
    TestApp::builder()
        .module(ProductionModule)
        .configure(|m| {
            m.contribute::<dyn CostingProvider>(NoCosting);
        })
        .build()
}

/// A legal entity with or without its own production (the profile flag `hasProduction`).
fn org(t: &mut TestApp, name: &str, edrpou: &str, has_production: bool) -> Id {
    t.catalog(
        "organization",
        name,
        json!({"kind": "LEGAL", "edrpou": edrpou, "vatPayer": false, "taxSystem": "GENERAL",
               "hasProduction": has_production}),
    )
}

/// A ФОП of the 3rd group with its own production (the modules follow the law, not the kind of
/// person).
fn fop(t: &mut TestApp) -> Id {
    t.catalog(
        "organization",
        "ФОП Медова О. І.",
        json!({"kind": "FOP", "edrpou": "3111111111", "vatPayer": false, "taxSystem": "SINGLE_3",
               "hasProduction": true}),
    )
}

fn distributes(t: &TestApp, org: Id) -> bool {
    t.read(|ctx| {
        let port = ctx
            .port::<dyn OverheadDistributor>()
            .expect("the module provides the port");
        port.distributes_overhead(ctx, &org, date("2026-01-31"))
    })
}

/// The section «Виробництво» comes with the module, in its place in the menu: `order` 50, for an
/// organization with production, a ФОП too (`model::applies`).
#[test]
fn the_module_registers_its_section() {
    let t = app();
    let sections = t.app.sections();
    let section = sections
        .iter()
        .find(|s| s.code == "production")
        .expect("the section of the module");
    assert_eq!(section.label, "Виробництво");
    assert_eq!(section.order, 50);
    assert_eq!(section.icon, "factory");
    assert_eq!(section.help, "production");
    assert_eq!(
        section.hidden_hint.as_deref(),
        Some("організація не має власного виробництва")
    );
    assert_eq!(
        serde_json::to_value(&section.visible).expect("visibility"),
        json!({"op": "FLAG", "name": "hasProduction"})
    );
}

/// The module distributes the overhead of an organization whose profile has `hasProduction`, and of
/// one without the flag in a month with posted production documents: the data decide, not a policy
/// option.
#[test]
fn the_module_distributes_the_overhead_of_an_organization_with_production() {
    let mut t = app();
    let with = org(&mut t, "ТОВ «Цех»", "43997005", true);
    let without = org(&mut t, "ТОВ «Торгівля»", "34554325", false);
    let fop = fop(&mut t);
    assert!(distributes(&t, with));
    assert!(!distributes(&t, without));
    // A ФОП with production distributes his overhead too.
    assert!(distributes(&t, fop));
    // A count of the month's work in progress is a production document of the organization.
    let v = t.ok(
        "catalog.save",
        json!({"type": "division", "item": {"name": "Цех", "data": {"org": without, "kind": "MAIN"}}}),
    );
    let shop = v["id"].as_str().expect("id").to_string();
    t.post_doc(
        "production.wip_count",
        without,
        "2026-01-31",
        json!({"division": shop}),
        json!({"items": []}),
    );
    assert!(
        distributes(&t, without),
        "production documents of the month"
    );
}
