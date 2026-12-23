//! The module in the client menu. The documents and reports place themselves through their
//! metadata; this file adds the single tax panel in «Головне» (the income limit, the payments and
//! the declarations) and the module's part of the core role «Податковий бухгалтер»: that panel and
//! its reports.

use engine::access::{Grant, Grants, Level, Part, Perm, ProcAction, roles};
use engine::accounting::sections::Section;
use engine::app::Menu;
use engine::sections::Action;
use engine::{ModuleBuilder, ProcessorMeta, Visibility};

use crate::documents::fop_declaration::model::{FopDeclaration, LegalDeclaration};
use crate::documents::fop_income_entry::IncomeEntry;
use crate::model::visibility::{for_fop, for_legal_single, for_single_tax};

/// The panel of a ФОП («Панель ФОП»).
pub(crate) const FOP_PANEL: &str = "fop.panelScreen";
/// The same panel for a legal entity on the single tax, because a ТОВ is not a ФОП.
pub(crate) const SINGLE_TAX_PANEL: &str = "fop.singleTaxPanelScreen";

const HINT: &str = "Податковий статус, ліміт доходу, календар платежів і звітів";

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    let main = Section::Main.code();
    m.menu(Menu::processor(
        ProcessorMeta::new(FOP_PANEL, "Панель ФОП: ліміт, податки, строки", main, 60)
            .route("/fop")
            .on_month()
            .hint(HINT)
            .visible(Visibility::fop()),
    ));
    m.menu(Menu::processor(
        ProcessorMeta::new(
            SINGLE_TAX_PANEL,
            "Панель платника єдиного податку: ліміт, податки, строки",
            main,
            61,
        )
        .route("/fop")
        .on_month()
        .hint(HINT)
        .visible(single_tax_entity()),
    ));
    // Shows the program settings of the module (the thresholds of the income limit warnings) to
    // whoever sees the panel.
    m.menu(Menu::processor(
        engine::settings::screen(m.id(), main, 900)
            .visible(Visibility::any([Visibility::fop(), single_tax_entity()])),
    ));
    m.contribute::<Grants>(TAX_ACCOUNTANT_PART);
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of a single tax payer on the «Звітність» workplace: the declaration and
/// the income book come first, before the regulated reporting of the platform (10). Each action is
/// for the profile its type serves: the declaration of a ФОП or of a legal entity of the 3rd group.
fn actions() -> Vec<Action> {
    vec![
        Action::create::<FopDeclaration>(Section::Reporting, 4)
            .hint("заповнюється з даних обліку")
            .visible(for_fop()),
        Action::create::<LegalDeclaration>(Section::Reporting, 5)
            .hint("заповнюється з даних обліку")
            .visible(for_legal_single()),
        Action::create::<IncomeEntry>(Section::Reporting, 6)
            .hint("дохід, що не пройшов через банк чи касу")
            .visible(for_single_tax()),
    ]
}

/// The module's part of the core's seeded role «Податковий бухгалтер»: the single tax panel and the
/// three reports it opens (the income limit with its methods `fop.status.get` and
/// `fop.incomeLimit.get`, the tax calendar `fop.calendar.get` and the settlements with the budget).
/// They are in «Головне» (`main_*`), which the role does not have, while the role keeps the
/// declaration and the income book (`reporting_work`): by design, the tax accountant sees what the
/// single tax comes to, as in BAS. The documents of «Головне» that the panel opens (the tax status,
/// the tax holiday, the ЄСВ base) are granted for viewing only (`READ`, `PRINT`), so its buttons
/// give no 1007; entering them stays with `main_work`.
const TAX_ACCOUNTANT_PART: Grant = Grant::into_role(
    roles::TAX_ACCOUNTANT,
    &[
        Part::Perm(Perm::processor(FOP_PANEL, ProcAction::View)),
        Part::Perm(Perm::processor(SINGLE_TAX_PANEL, ProcAction::View)),
        Part::Perm(Perm::report(crate::reports::LimitMonitor::CODE)),
        Part::Perm(Perm::report(crate::reports::TaxCalendar::CODE)),
        Part::Perm(Perm::report(crate::reports::fop_budget_settlements::CODE)),
        Part::doc::<crate::documents::fop_tax_holiday::TaxHoliday>(Level::View),
        Part::doc::<crate::documents::fop_esv_base::EsvBase>(Level::View),
    ],
);

/// A legal entity on the single tax.
fn single_tax_entity() -> Visibility {
    Visibility::all([Visibility::legal_entity(), Visibility::single_tax()])
}
