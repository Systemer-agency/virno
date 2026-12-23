//! The module in the sections of the client: its documents, the catalog of fixed assets and the
//! reports in «ОЗ і НМА», the preview of depreciation, the actions «Створити» of the workplace of
//! «ОЗ і НМА» and the receipt in «Закупівля». The numbers set the order inside a group
//! (`meta.sections` sorts by them), so they keep the standard layout wherever the module is
//! registered.

use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement};

use crate::documents::{
    AssetCommissioning, AssetDisposal, AssetHeldForSale, AssetImprovement, AssetOpening,
    AssetOutput, AssetReceipt,
};
use crate::model::SECTION;
use crate::reports::asset_card::ASSET_CARD;
use crate::reports::asset_list::ASSET_LIST;
use crate::reports::depreciation_sheet::DEPRECIATION_SHEET;

/// The processor of the preview of depreciation (it runs the method of the same name); the
/// closing step `assets.depreciation` opens it too ([`engine::ClosingStep::processors`]).
pub(crate) const DEPRECIATION_PREVIEW: &str = "assets.depreciation.preview";

/// Places the documents and reports of the module in the sections. The card of a fixed asset is an
/// object of the core, so the extension of the module declares its place in the section
/// (`crate::extensions::fixed_asset`).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |o: u32| Placement::new(SECTION, "documents", o);
    let rep = |o: u32| Placement::new(SECTION, "reports", o);
    for (item, placement) in [
        (ItemRef::of::<AssetReceipt>(), doc(10)),
        (ItemRef::of::<AssetCommissioning>(), doc(20)),
        (ItemRef::of::<AssetHeldForSale>(), doc(30)),
        (ItemRef::of::<AssetDisposal>(), doc(40)),
        (ItemRef::of::<AssetOutput>(), doc(50)),
        (ItemRef::of::<AssetOpening>(), doc(60)),
        (ItemRef::report(ASSET_LIST), rep(10)),
        (ItemRef::report(DEPRECIATION_SHEET), rep(20)),
        (ItemRef::report(ASSET_CARD), rep(30)),
        // A fixed asset is bought as goods are, so its receipt is in «Закупівля» too, only for the
        // organizations that see «ОЗ і НМА». The placement gives the bricks of «Закупівля» no
        // permission («Розміщення без права»): whoever may work with the receipt in «ОЗ і НМА» sees
        // it, and the roles keep their rights.
        (
            ItemRef::of::<AssetReceipt>(),
            Placement::new("purchases", "documents", 35)
                .visible(engine::assets::applies())
                .without_grant(),
        ),
    ] {
        m.menu(Menu::place(item, placement));
    }
    m.menu(Menu::processor(
        standard_processor(
            DEPRECIATION_PREVIEW,
            "Попередній перегляд амортизації",
            SECTION,
            10,
        )
        .method(DEPRECIATION_PREVIEW)
        .on_month(),
    ));
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The actions «Створити» of «ОЗ і НМА», in order of how often they are used (keys 1…5 of the
/// page). The name of an action is the name of its document type; the line under it names the
/// primary document or the account. The receipt is in «Закупівля» too (place 40). Every action of
/// the module, like the section, is shown to the organizations it applies to
/// (`engine::assets::applies`, the manifest). An action, like a placement, gives no right: whoever
/// may create the receipt sees it.
fn actions() -> [Action; 6] {
    [
        Action::create::<AssetReceipt>(Section::Assets, 10)
            .hint("рахунок 15 «Капітальні інвестиції»"),
        Action::create::<AssetCommissioning>(Section::Assets, 20).hint("форми ОЗ-1, НА-1"),
        Action::create::<AssetDisposal>(Section::Assets, 30)
            .hint("продаж — акт приймання-передачі; ліквідація — форми ОЗ-3, НА-3"),
        Action::create::<AssetImprovement>(Section::Assets, 40).hint("форма ОЗ-2"),
        Action::create::<AssetHeldForSale>(Section::Assets, 50).hint("рахунок 286, НП(С)БО 27"),
        Action::create::<AssetReceipt>(Section::Purchases, 40)
            .hint("основні засоби й нематеріальні активи"),
    ]
}

#[cfg(test)]
mod tests {
    use crate::AssetsModule;
    use engine::testing::TestApp;

    /// The module places every type of its own without a default layout of the core and keeps its
    /// processor.
    #[test]
    fn the_module_alone_places_its_types() {
        let t = TestApp::builder().module(AssetsModule).build();
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        assert!(
            t.app
                .processors()
                .any(|p| p.code == "assets.depreciation.preview")
        );
    }

    /// The receipt of non-current assets is in «Закупівля» too, shown to the same
    /// organizations as the section «ОЗ і НМА» (a legal entity with fixed assets).
    #[test]
    fn the_receipt_is_in_purchases_for_the_organizations_of_the_section() {
        let t = TestApp::builder().module(AssetsModule).build();
        let receipt = t.app.document_meta("assets.receipt").unwrap();
        // The bricks of «Закупівля» get no permission from it: the roles keep their rights.
        let places: Vec<(&str, Option<&engine::Visibility>, bool)> = receipt
            .placements()
            .iter()
            .map(|p| (p.section.as_str(), p.visible.as_ref(), p.gives_no_grant()))
            .collect();
        let applies = engine::assets::applies();
        assert_eq!(
            places,
            vec![
                // The section of the module: the applicability of the module.
                ("assets", None, false),
                ("purchases", Some(&applies), true),
            ]
        );
    }
}
