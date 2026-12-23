//! The module's place in the sections of the client: its documents and reports in «ПДВ», the
//! processors of the registry, the first event, the deadlines, the СЕА, the data table and the
//! return, and the screen of its DPS forms. The numbers give the order inside a group
//! (`meta.sections` sorts by them), so they keep the standard layout wherever the module is
//! registered.

use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement};

use crate::invoices::documents::{
    IncomingTaxAdjustment, IncomingTaxInvoice, TaxAdjustment, TaxInvoice,
};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let doc = |o: u32| Placement::new("vat", "documents", o);
    let rep = |o: u32| Placement::new("vat", "reports", o);
    for (item, placement) in [
        (ItemRef::of::<TaxInvoice>(), doc(10)),
        (ItemRef::of::<TaxAdjustment>(), doc(20)),
        (ItemRef::of::<IncomingTaxInvoice>(), doc(30)),
        (ItemRef::of::<IncomingTaxAdjustment>(), doc(40)),
        (ItemRef::report("vat.register_out"), rep(10)),
        (ItemRef::report("vat.register_in"), rep(20)),
        (ItemRef::report("vat.register_credit_documents"), rep(25)),
        (ItemRef::report("vat.control"), rep(30)),
        (ItemRef::report("vat.first_event"), rep(40)),
    ] {
        m.menu(Menu::place(item, placement));
    }
    for processor in [
        standard_processor("vat.registry", "Реєстр ПН і ЄРПН", "vat", 10)
            .route("/vat?tab=registry")
            .method("vat.erpnStatus.list")
            .on_month(),
        // The import is not only a button on the page «ПДВ»: it is also in «Усе в розділі» and
        // found by Ctrl+K, and the route runs it immediately.
        standard_processor(
            "vat.importIncoming",
            "Імпорт вхідних ПН і РК (XML)",
            "vat",
            15,
        )
        // Only a route: the method of the import has the access of the incoming tax invoice
        // (`document:…:CREATE`, D05), the page runs it.
        .route("/vat?tab=registry&action=importIncoming")
        .on_month()
        .hint("отримані ПН і РК з M.E.Doc чи Електронного кабінету: XML або ZIP"),
        standard_processor("vat.generate", "Сформувати ПН за період", "vat", 20)
            .route("/vat?tab=registry&action=generate")
            .method("vat.taxInvoice.generate")
            .on_month(),
        standard_processor("vat.deadline.list", "Строки реєстрації", "vat", 30)
            .route("/vat?tab=deadlines")
            .method("vat.deadline.list")
            .on_month(),
        standard_processor("vat.sea", "СЕА ПДВ", "vat", 40)
            .route("/vat?tab=sea")
            .method("vat.registrationLimit.get")
            .on_month(),
        standard_processor("vat.dataTable", "Таблиця даних платника ПДВ", "vat", 50)
            .route("/vat?tab=dataTable")
            .method("vat.dataTable.get"),
        standard_processor("vat.declaration.get", "Декларація з ПДВ", "vat", 10)
            .group("regulatory")
            .route("/vat?tab=declaration")
            .method("vat.declaration.get")
            .on_month(),
    ] {
        m.menu(Menu::processor(processor));
    }
    // This is the screen of the module's forms ([`crate::invoices::regforms`]: the return, tax
    // invoices, …).
    let screen = regforms::screen(m.id(), "vat", 5);
    m.menu(Menu::processor(screen));
    // These are the module's program settings: the matching window of the imported tax invoices.
    m.menu(Menu::processor(engine::settings::screen(
        m.id(),
        "vat",
        900,
    )));
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «ПДВ» workplace («Робоче місце ділянки»), ordered by how often the
/// area makes them: the keys 1…5 of the page. The section is shown only to a payer of VAT, and so
/// are they.
fn actions() -> Vec<Action> {
    vec![
        Action::processor("vat.generate", Section::Vat, 10)
            .hint("за першою подією: відвантаження чи оплата"),
        Action::create::<TaxInvoice>(Section::Vat, 20).hint("складена вручну"),
        Action::create::<IncomingTaxInvoice>(Section::Vat, 30).hint("отримана від постачальника"),
        Action::create::<TaxAdjustment>(Section::Vat, 40).hint("до податкової накладної"),
        Action::create::<IncomingTaxAdjustment>(Section::Vat, 50)
            .hint("отриманий від постачальника"),
    ]
}

#[cfg(test)]
mod tests {
    use crate::VatModule;
    use engine::testing::TestApp;

    /// The module builds, places all of its own types (without the default layout of the core), and
    /// keeps its processors and the screen of its forms (the regforms module registers the method
    /// `regforms.form.list` of that screen; without it the screen is dropped).
    #[test]
    fn module_registers_into_an_app_and_places_its_types() {
        let mut t = TestApp::builder()
            .platform(regforms::RegformsModule)
            .module(VatModule)
            .build();
        let info = t.ok("system.info.get", serde_json::json!({}));
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "vat"));
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let processors: Vec<&str> = t
            .app
            .processors()
            .filter(|p| p.section == "vat")
            .map(|p| p.code.as_str())
            .collect();
        assert_eq!(
            processors,
            vec![
                "vat.registry",
                "vat.importIncoming",
                "vat.generate",
                "vat.deadline.list",
                "vat.sea",
                "vat.dataTable",
                "vat.declaration.get",
                "vat.regforms",
                // These are the program settings of the section, filtered by the module.
                "vat.programSettings",
            ]
        );
    }
}
