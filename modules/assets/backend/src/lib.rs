//! Non-current assets module: fixed assets (103–109), other tangible non-current assets including
//! low-value ones (111–117, МНМА — 112) and intangible assets (121–127), accounting depreciation
//! (П(С)БО 7 п. 26, П(С)БО 8) and tax depreciation (ПКУ п. 138.3). The crate README lists what the
//! module registers. Standard module layout: `lib.rs` only registers; every folder registers its
//! own contents.
//!
//! * [`model`]: the module code and menu section; account classes and the tax groups of ПКУ
//!   пп. 138.3.3, п. 138.3.4 (the group depends on the cost and the tax threshold at
//!   commissioning); the policy section `assets` (`assetThreshold`, `mnmaMethod`, `yearBasis`; the
//!   retired `taxMnmaMethod` is ignored); the depreciation fields added to the core card
//!   `fixed_asset` and their typed view `AssetCard`; the choice predicate `@assetState`.
//! * [`registers`]: `assets.in_use`, `assets.held_for_sale`, `assets.tax_depreciation`,
//!   `assets.output`.
//! * [`documents`], each with its print forms (Art. 9 of Law 996-XIV): «Надходження»
//!   `assets.receipt`, «Введення в експлуатацію» `assets.commissioning` (ОЗ-1, НА-1), «Переведення
//!   до утримуваних для продажу» `assets.held_for_sale` (П(С)БО 27), «Вибуття» `assets.disposal`
//!   (ОЗ-3, the act for the buyer), «Виробіток» `assets.output`, «Введення залишків»
//!   `assets.opening`, «Поліпшення» `assets.improvement` (ОЗ-2, П(С)БО 7 п. 14).
//! * [`closing`]: the step `assets.depreciation` (order 20). Depreciation starts in the month after
//!   commissioning and stops at the residual value; accounting depreciation posts Dt expense Ct
//!   131/132/133, tax depreciation goes to `assets.tax_depreciation`. [`domain`] holds the pure
//!   arithmetic (straight line, reducing balance, accelerated reducing by reporting years or years
//!   of use, cumulative, production; estimates that change prospectively, НП(С)БО 6 п. 6–8).
//! * [`invariants`]: the module's rules (`assets.*`): an asset has one state; the asset accounts
//!   and 286 match that state; balances after disposal; accumulated depreciation stays within the
//!   depreciable amount; bounds of the tax register; recalculation of depreciation in a closed
//!   month.
//! * [`queries`]: the state and history of an asset, the base points of its plans, the read models
//!   of [`usecases`] (`assets.depreciation.preview`, `assets.card.get`,
//!   `assets.depreciationSchedule.get`, `assets.taxDifferences.get`, `assets.taxBase.list`).
//! * [`reports`]: `assets.list`, `assets.depreciation_sheet`, `assets.card` (ОЗ-6 / НА-2),
//!   `assets.movement` (form № 5, sections I–II).
//! * [`ports`]: provides `engine::ports::AssetUsage`. `sections` holds the menu. [`setup`]: the
//!   wizard step `assets.opening`, the seeder of the minimum useful lives, the print samples.
#![forbid(unsafe_code)]
#![deny(clippy::float_arithmetic)]
#![cfg_attr(
    test,
    allow(
        clippy::as_conversions,
        clippy::wildcard_enum_match_arm,
        clippy::string_slice,
        clippy::let_underscore_must_use,
        reason = "the `#[cfg(test)]` modules (X1-c): the rules guard the production code, which \
                  the build without `test` checks; clippy.toml exempts unwrap/expect/panic there"
    )
)]

pub mod closing;
pub mod documents;
pub mod domain;
pub mod extensions;
pub mod model;
pub mod ports;
mod print;
pub mod queries;
pub mod registers;
pub mod reports;
pub mod review;
pub mod rules;
mod sections;
pub mod setup;
pub mod usecases;

use engine::prelude::*;

/// The `assets` module.
pub struct AssetsModule;

impl Module for AssetsModule {
    /// The recipe of `api.guide`: a fixed asset from the purchase to the depreciation.
    fn manifest(&self) -> engine::Manifest {
        engine::Manifest::new(model::MODULE, "Необоротні активи")
            .version(env!("CARGO_PKG_VERSION"))
            .unprinted("assets.receipt", model::UNPRINTED)
            .unprinted("assets.held_for_sale", model::UNPRINTED)
            .unprinted("assets.output", model::UNPRINTED)
            .unprinted("assets.opening", model::UNPRINTED)
            .summary("Введення, амортизація, вибуття")
            // Applies to whoever has fixed assets, a ФОП included (the area is declared in one
            // place, the core).
            .applies(engine::assets::applies(), "необоротні активи")
            .guide(include_str!("../guides/fixed_asset.yaml"))
    }

    fn register(&self, m: &mut ModuleBuilder<'_>) {
        // The title of its forms in the print sample catalog.
        m.contribute::<::print::samples::SampleGroups>(::print::samples::group(
            "Необоротні активи",
        ));
        m.contribute::<::print::samples::Samples>(setup::samples::disposal_sample());
        model::register(m);
        extensions::fixed_asset::register_derived(m);
        registers::register(m);
        ports::register(m);
        documents::register(m);
        closing::register(m);
        rules::register(m);
        reports::register(m);
        usecases::register(m);
        sections::register(m);
        review::register(m);
        setup::register(m);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::TestApp;
    use serde_json::json;

    #[test]
    fn module_registers_into_an_app() {
        let mut t = TestApp::builder().module(AssetsModule).build();
        let info = t.ok("system.info.get", json!({}));
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "assets"));
        // The step of the module (the core also has the revaluation of monetary items).
        let steps = t.ok("meta.closingSteps", json!({}));
        assert!(steps.as_array().unwrap().contains(
            &json!({"code": "assets.depreciation", "label": "Нарахування амортизації", "order": 20, "scope": "EVERY_MONTH",
                    "module": "assets", "postsTo": ["13", "23", "91", "92", "93", "949"],
                    "processors": ["assets.depreciation.preview"]})
        ));
    }
}
