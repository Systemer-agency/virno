//! Places the module in the client's sections: its documents and reports in «Банк і каса» and the
//! import of a bank statement, and its «Створити» actions of the workplaces (plan «Робоче місце
//! ділянки»). The catalogs of the money holders are the core's, and the core places them. The
//! numbers give the order inside a group (`meta.sections` sorts by them), so the standard layout is
//! kept wherever the module is registered.

use engine::ModuleBuilder;
use engine::Placement;
use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};

use crate::documents::advance_report::AdvanceReportKind;
use crate::documents::bank_payment::model::BankPayment;
use crate::documents::bank_receipt::model::BankReceipt;
use crate::documents::cash_expense::model::CashExpense;
use crate::documents::cash_receipt::model::CashReceipt;
use crate::documents::currency_purchase::model::CurrencyPurchase;
use crate::documents::currency_sale::model::CurrencySale;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |o: u32| Placement::new("cash", "documents", o);
    let rep = |o: u32| Placement::new("cash", "reports", o);
    for (item, placement) in [
        (ItemRef::of::<BankReceipt>(), doc(10)),
        (ItemRef::of::<BankPayment>(), doc(20)),
        (ItemRef::of::<CashReceipt>(), doc(30)),
        (ItemRef::of::<CashExpense>(), doc(40)),
        (ItemRef::of::<AdvanceReportKind>(), doc(50)),
        (ItemRef::of::<CurrencyPurchase>(), doc(60)),
        (ItemRef::of::<CurrencySale>(), doc(70)),
        (ItemRef::report("cash.book"), rep(10)),
        (ItemRef::report("cash.bank_statement"), rep(20)),
    ] {
        m.menu(Menu::place(item, placement));
    }
    m.menu(Menu::processor(
        standard_processor(IMPORT, "Імпорт банківської виписки", "cash", 10)
            .route("/bank")
            .method("cash.bankStatement.preview"),
    ));
    // The module's program settings: the search window for advance reports.
    m.menu(Menu::processor(engine::settings::screen(
        m.id(),
        "cash",
        900,
    )));
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The code of the processor that imports a bank statement.
const IMPORT: &str = "cash.import";

/// The «Створити» actions, the most frequent first (the keys 1…5 of the page); the name of an
/// action is the name of its document type. In «Банк і каса» the line under it names the primary
/// document. In «Продаж» and «Закупівля» it names the operation the new document opens with: the
/// first operation of the type (`default_value` of the field «Вид операції»), so no preset is
/// needed. The advance report, the purchase and the sale of currency are in the menu «Створити…»
/// (Ins).
fn actions() -> [Action; 7] {
    [
        Action::processor(IMPORT, Section::Cash, 10).hint("файл клієнт-банку"),
        Action::create::<BankReceipt>(Section::Cash, 20).hint("за банківською випискою"),
        Action::create::<BankPayment>(Section::Cash, 30).hint("платіжна інструкція"),
        Action::create::<CashReceipt>(Section::Cash, 40).hint("форма КО-1"),
        Action::create::<CashExpense>(Section::Cash, 50).hint("форма КО-2"),
        Action::create::<BankReceipt>(Section::Sales, 40).hint("оплата від покупця"),
        Action::create::<BankPayment>(Section::Purchases, 50).hint("оплата постачальнику"),
    ]
}

#[cfg(test)]
mod tests {
    use crate::CashModule;
    use engine::testing::TestApp;

    /// The module places every one of its types by itself (without the default layout of the core)
    /// and keeps its processor.
    #[test]
    fn the_module_alone_places_its_types() {
        let t = TestApp::builder().module(CashModule).build();
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let import = t.app.processors().find(|p| p.code == "cash.import");
        assert_eq!(
            import.and_then(|p| p.method.as_deref()),
            Some("cash.bankStatement.preview")
        );
    }
}
