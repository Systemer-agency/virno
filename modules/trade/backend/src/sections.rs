//! Places the module in the sections of the client: its documents and reports in «Продаж» and
//! «Закупівля», and its «Створити» actions on their workplaces. The numbers give the order inside a
//! group (`meta.sections` sorts by them), so they keep the standard layout wherever it is
//! registered.

use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement};
use serde_json::json;

use crate::documents::{
    AdditionalCosts, ClaimAssignment, CustomerInvoice, CustomerReturn, CustomsDeclaration,
    DebtOffset, DebtTransfer, PurchaseAdjustment, PurchaseReceipt, RefundDemand, SalesAdjustment,
    SalesInvoice, Succession, SupplierReturn, TransportNote,
};
use crate::reports::{
    CUSTOMS_DECLARATIONS, FX_SETTLEMENT_TERMS, RECONCILIATION_ACT, SETTLEMENTS, UNPAID_INVOICES,
};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |s: &str, o: u32| Placement::new(s, "documents", o);
    let rep = |s: &str, o: u32| Placement::new(s, "reports", o);
    for (item, placement) in [
        // 2 Продаж
        (ItemRef::of::<CustomerInvoice>(), doc("sales", 10)),
        (ItemRef::of::<SalesInvoice>(), doc("sales", 20)),
        (ItemRef::of::<CustomerReturn>(), doc("sales", 30)),
        (ItemRef::of::<DebtOffset>(), doc("sales", 40)),
        // The return of a buyer's overpayment in money goes after the offset.
        (ItemRef::of::<RefundDemand>(), doc("sales", 45)),
        (ItemRef::of::<TransportNote>(), doc("sales", 50)),
        // The replacement of a party of an obligation: the settlements with buyers and suppliers
        // alike; placed after the offset of mutual debts and the transport note.
        (ItemRef::of::<DebtTransfer>(), doc("sales", 60)),
        (ItemRef::of::<ClaimAssignment>(), doc("sales", 70)),
        (ItemRef::of::<Succession>(), doc("sales", 80)),
        (
            ItemRef::report(SETTLEMENTS),
            rep("sales", 10)
                .label("Стан розрахунків з покупцями")
                .params_preset(json!({"side": "CUSTOMER"})),
        ),
        // The invoices to customers the buyers have not paid: the target of the signal «Рахунки
        // покупцям без оплати».
        (ItemRef::report(UNPAID_INVOICES), rep("sales", 15)),
        (ItemRef::report(RECONCILIATION_ACT), rep("sales", 20)),
        (ItemRef::report(GROSS_PROFIT), rep("sales", 30)),
        // The limit terms of an export (the proceeds) and an import (the advance).
        (ItemRef::report(FX_SETTLEMENT_TERMS), rep("sales", 35)),
        // 3 Закупівля
        (ItemRef::of::<PurchaseReceipt>(), doc("purchases", 10)),
        (ItemRef::of::<SupplierReturn>(), doc("purchases", 20)),
        (ItemRef::of::<PurchaseAdjustment>(), doc("purchases", 25)),
        // The costs of a purchase that come after the goods: delivery, insurance, an adjusted
        // customs payment.
        (ItemRef::of::<AdditionalCosts>(), doc("purchases", 27)),
        (ItemRef::of::<CustomsDeclaration>(), doc("purchases", 30)),
        // Our debts to the suppliers change their party too (we are the debtor of an assignment,
        // the original debtor of a transfer, the successor's supplier).
        (ItemRef::of::<DebtTransfer>(), doc("purchases", 40)),
        (ItemRef::of::<ClaimAssignment>(), doc("purchases", 50)),
        (ItemRef::of::<Succession>(), doc("purchases", 60)),
        (
            ItemRef::report(SETTLEMENTS),
            rep("purchases", 10)
                .label("Стан розрахунків з постачальниками")
                .params_preset(json!({"side": "SUPPLIER"})),
        ),
        // The act is drawn up with a supplier as with a buyer (the help of the section «Закупівля»
        // names it). This placement gives the bricks of «Закупівля» no permission, so the roles
        // keep their rights as they were, and the act is shown to whoever may run it from «Продаж».
        (
            ItemRef::report(RECONCILIATION_ACT),
            rep("purchases", 15).without_grant(),
        ),
        (ItemRef::report(CUSTOMS_DECLARATIONS), rep("purchases", 20)),
        (ItemRef::report(FX_SETTLEMENT_TERMS), rep("purchases", 30)),
    ] {
        m.menu(Menu::place(item, placement));
    }
    // Adds the module's program settings to both sections: the debt aging intervals of the
    // settlements report, with buyers and with suppliers.
    for section in ["sales", "purchases"] {
        m.menu(Menu::processor(engine::settings::screen(
            m.id(),
            section,
            900,
        )));
    }
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of «Продаж» and «Закупівля», ordered by how often they are used: the keys
/// 1…5 of the page. An action is named after its document type, and the line under the name says
/// which primary document the type prints. Places 40 of «Продаж» and 50 of «Закупівля» are the
/// payments of the cash module («Надходження на банківський рахунок», «Списання з банківського
/// рахунку»), and 40 of «Закупівля» is the receipt of non-current assets of the assets module. The
/// other documents of the sections (the offset of mutual debts, the transport note, the replacement
/// of a party, the customs declaration) are in the «Створити…» menu (Ins) of the page.
fn actions() -> [Action; 7] {
    [
        Action::create::<SalesInvoice>(Section::Sales, 10)
            .hint("видаткова накладна, акт надання послуг"),
        Action::create::<CustomerInvoice>(Section::Sales, 20).hint("рахунок на оплату"),
        Action::create::<CustomerReturn>(Section::Sales, 30).hint("накладна на повернення"),
        Action::create::<SalesAdjustment>(Section::Sales, 50).hint("зміна ціни після реалізації"),
        Action::create::<PurchaseReceipt>(Section::Purchases, 10).hint("прибуткова накладна"),
        Action::create::<SupplierReturn>(Section::Purchases, 20).hint("накладна на повернення"),
        Action::create::<PurchaseAdjustment>(Section::Purchases, 30)
            .hint("зміна ціни після надходження"),
    ]
}

/// The code of the sales gross profit report.
const GROSS_PROFIT: &str = "trade.sales_gross_profit";

#[cfg(test)]
mod tests {
    use crate::TradeModule;
    use engine::testing::TestApp;

    /// The module on its own builds and places all of its types (without the core's default
    /// layout).
    #[test]
    fn module_registers_into_an_app_and_places_its_types() {
        let mut t = TestApp::builder().module(TradeModule).build();
        let info = t.ok("system.info.get", serde_json::json!({}));
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "trade"));
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let settlements = t.app.report_meta("trade.settlements").unwrap();
        let sides: Vec<_> = settlements
            .placements()
            .iter()
            .map(|p| (p.section.as_str(), p.params_preset.clone()))
            .collect();
        assert_eq!(
            sides,
            vec![
                ("sales", Some(serde_json::json!({"side": "CUSTOMER"}))),
                ("purchases", Some(serde_json::json!({"side": "SUPPLIER"}))),
            ]
        );
        // The reconciliation act is drawn up with a supplier as with a buyer.
        let act = t
            .app
            .report_meta(crate::reports::RECONCILIATION_ACT)
            .unwrap();
        // The bricks of «Закупівля» get no permission from it: the roles keep their rights.
        let sections: Vec<(&str, bool)> = act
            .placements()
            .iter()
            .map(|p| (p.section.as_str(), p.gives_no_grant()))
            .collect();
        assert_eq!(sections, vec![("sales", false), ("purchases", true)]);
    }
}
