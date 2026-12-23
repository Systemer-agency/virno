//! Where the module appears in the client's sections: the closing journal in «Закриття», the
//! declarations in «ПДВ» and «Звітність», the processor of the tax on withdrawn capital and the
//! screen of its DPS forms. The core closing (`engine::closing`) places the closing document and
//! the processors for month closing and correction impact; the financial statements place
//! themselves ([`crate::statements`]). The numbers set the order inside a group (`meta.sections`
//! sorts by them), so items keep the standard layout wherever it is registered.

use engine::accounting::sections::standard_processor;
use engine::app::{ItemRef, Menu};
use engine::sections::{Action, Section};
use engine::{ModuleBuilder, Placement, Visibility};

use crate::documents::bad_debt_writeoff::BadDebtWriteoff;
use crate::documents::capital_withdrawal::CapitalWithdrawal;
use crate::documents::doubtful_debt_assessment::DoubtfulDebtAssessment;
use crate::documents::loan_schedule::LoanSchedule;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let reg = |s: &str, o: u32| Placement::new(s, "regulatory", o);
    // The menu item names the form the organization files: F0200126 for a ФОП, J0200126 for a legal
    // entity (наказ Мінфіну № 21 у ред. № 400).
    let vat_return = |p: Placement| {
        p.label_when(Visibility::fop(), "Декларація з ПДВ (F0200126)")
            .label("Декларація з ПДВ (J0200126)")
    };
    for (report, placement) in [
        // 11 ПДВ
        ("closing.vat_declaration", vat_return(reg("vat", 20))),
        // 12 Звітність: only profit tax payers file the declaration (ПКУ розд. III).
        (
            "closing.profit_tax_declaration",
            reg("reporting", 10).visible(Visibility::all([
                Visibility::legal_entity(),
                Visibility::flag(engine::ProfileFlag::GeneralSystem),
            ])),
        ),
        (
            "closing.vat_declaration",
            vat_return(reg("reporting", 30))
                .visible(Visibility::flag(engine::ProfileFlag::VatPayer)),
        ),
        // 13 Закриття
        ("closing.journal", Placement::new("closing", "reports", 10)),
    ] {
        m.menu(Menu::place(ItemRef::report(report), placement));
    }
    // податок на виведений капітал (п. 141.10 ПКУ)
    m.menu(Menu::processor(
        standard_processor(
            "profitTax.capitalWithdrawalTax.get",
            "Податок на виведений капітал (Дія Сіті)",
            "closing",
            30,
        )
        .route("/diia-city/capital-tax")
        .method("profitTax.capitalWithdrawalTax.get")
        .on_month()
        .hint("Операції з виведення капіталу (Дія Сіті), за рік: база, податок, строки")
        .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
    ));
    // Adds the screen of the module's forms (the profit tax declaration, the statements, …).
    let screen = regforms::screen(m.id(), "closing", 50);
    m.menu(Menu::processor(screen));
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «Закриття» workplace, after the core's «Закриття місяця і року»
/// (10): the closing documents of a legal entity, which are the reserve for doubtful debts (20) and
/// the schedule of long-term liabilities (40, НП(С)БО 11), and the capital withdrawal of a Дія Сіті
/// resident (50, п. 141.10 ПКУ). Position 30 belongs to «Нарахування дивідендів» of the finance
/// module. The write-off of a bad debt (НП(С)БО 10) is not one of the five scenario actions and
/// comes after them (60), so for a legal entity that is not a resident it is the fifth key. A ФОП
/// keeps no НП(С)БО accounting (Закон № 996-XIV ст. 2), so it sees none of them.
fn actions() -> Vec<Action> {
    vec![
        Action::create::<DoubtfulDebtAssessment>(Section::Closing, 20)
            .hint("резерв сумнівних боргів на кінець періоду")
            .visible(Visibility::legal_entity()),
        Action::create::<LoanSchedule>(Section::Closing, 40)
            .hint("строки погашення довгострокового кредиту чи позики")
            .visible(Visibility::legal_entity()),
        Action::create::<CapitalWithdrawal>(Section::Closing, 50)
            .hint("податок на прибуток на особливих умовах (пп. 14.1.282-1, п. 136.8 ПКУ)")
            .visible(Visibility::flag(engine::ProfileFlag::DiiaCityResident)),
        Action::create::<BadDebtWriteoff>(Section::Closing, 60)
            .hint("за рахунок резерву чи на витрати")
            .visible(Visibility::legal_entity()),
    ]
}

#[cfg(test)]
mod tests {
    use crate::ClosingModule;
    use engine::testing::TestApp;

    /// The module builds, places all its types without the core's default layout, and keeps its
    /// processors and the screen of its forms. The regforms module registers the screen's method
    /// `regforms.form.list`; without it the screen is dropped.
    #[test]
    fn module_registers_into_an_app_and_places_its_types() {
        let mut t = TestApp::builder()
            .platform(regforms::RegformsModule)
            .module(crate::ports::income_statement::stub::Statements)
            .module(ClosingModule)
            .build();
        let info = t.ok(
            "system.info.get",
            serde_json::Value::Object(Default::default()),
        );
        let modules = info["modules"].as_array().unwrap();
        assert!(modules.iter().any(|m| m["code"] == "closing"));
        assert!(
            t.app.unplaced_types().is_empty(),
            "{:?}",
            t.app.unplaced_types()
        );
        let declaration = t.app.report_meta("closing.vat_declaration").unwrap();
        let sections: Vec<&str> = declaration
            .placements()
            .iter()
            .map(|p| p.section.as_str())
            .collect();
        assert_eq!(sections, vec!["vat", "reporting"]);
        let processors: Vec<&str> = t
            .app
            .processors()
            .filter(|p| p.section == "closing")
            .map(|p| p.code.as_str())
            .collect();
        assert_eq!(
            processors,
            vec![
                "closing.month",
                "closing.impact.start",
                "closing.costMapping",
                "profitTax.capitalWithdrawalTax.get",
                "closing.regforms",
            ]
        );
    }
}
