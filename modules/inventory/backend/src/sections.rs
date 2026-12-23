//! The module's place in the client's sections: its documents and reports in «Склад», the costing
//! processors and the «Створити» actions of the «Склад» workplace. The numbers set the order within
//! a group (`meta.sections` sorts by them), so the standard layout holds wherever the module is
//! registered.

use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement};

use crate::documents::{
    FreeReceipt, FreeTransfer, InventoryCount, RegradingOffset, StockSurplus, StockTransfer,
    StockWriteoff,
};
use crate::model::SECTION;
use crate::reports::{STOCK_BALANCE, STOCK_CARD};
use crate::usecases::{RECALCULATE, VERIFY_COSTING};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |o: u32| Placement::new(SECTION, "documents", o);
    let rep = |o: u32| Placement::new(SECTION, "reports", o);
    for (item, placement) in [
        (ItemRef::of::<StockTransfer>(), doc(10)),
        (ItemRef::of::<StockWriteoff>(), doc(20)),
        (ItemRef::of::<FreeTransfer>(), doc(25)),
        (ItemRef::of::<StockSurplus>(), doc(30)),
        (ItemRef::of::<FreeReceipt>(), doc(35)),
        (ItemRef::of::<InventoryCount>(), doc(40)),
        (ItemRef::of::<RegradingOffset>(), doc(45)),
        (ItemRef::report(STOCK_BALANCE), rep(10)),
        (ItemRef::report(STOCK_CARD), rep(20)),
    ] {
        m.menu(Menu::place(item, placement));
    }
    m.menu(Menu::processor(
        standard_processor(VERIFY_COSTING, "Перевірити собівартість", SECTION, 10)
            .method(VERIFY_COSTING)
            .hint("Порівнює розраховану собівартість зі збереженою"),
    ));
    m.menu(Menu::processor(
        standard_processor(RECALCULATE, "Повний перерахунок собівартості", SECTION, 20)
            .method(RECALCULATE),
    ));
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of «Склад», ordered by how often they are used: keys 1…4 on the page. An
/// action is named after its document type, and the line under it names the primary document that
/// the type prints. Place 50 belongs to the waybill of the fuel module; the free transfer, the
/// offset of a regrading and the stock write-down are in the «Створити…» menu (Ins).
fn actions() -> [Action; 4] {
    [
        Action::create::<StockTransfer>(Section::Inventory, 10)
            .hint("накладна на внутрішнє переміщення"),
        Action::create::<StockWriteoff>(Section::Inventory, 20).hint("акт списання запасів"),
        Action::create::<InventoryCount>(Section::Inventory, 30)
            .hint("інвентаризаційний опис, звіряльна відомість"),
        Action::create::<StockSurplus>(Section::Inventory, 40).hint("акт оприбуткування лишків"),
    ]
}

#[cfg(test)]
mod tests {
    use crate::InventoryModule;
    use engine::testing::TestApp;

    /// The module builds on its own, places all its types (without a default layout from the core)
    /// and keeps its processors.
    #[test]
    fn module_registers_into_an_app_and_places_its_types() {
        let mut t = TestApp::builder().module(InventoryModule).build();
        let info = t.ok(
            "system.info.get",
            serde_json::Value::Object(Default::default()),
        );
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "inventory"));
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let processors: Vec<&str> = t
            .app
            .processors()
            .filter(|p| p.section == "inventory")
            .map(|p| p.code.as_str())
            .collect();
        assert_eq!(
            processors,
            vec!["inventory.costing.check", "inventory.costing.recalculate"]
        );
    }
}
