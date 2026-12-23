//! The module in the client's menu: its section «Місцеві податки» (for legal entities) and its
//! reporting screens, the module's tax calendar and tax forms. The module's types place themselves
//! through their metadata.

use engine::access::{Grant, Grants, Level, Part, roles};
use engine::app::Menu;
use engine::prelude::*;
use engine::sections::{Action, SectionRef};

use crate::documents::eco_tax_calc::EcoTaxCalc;
use crate::documents::water_rent_calc::WaterRentCalc;
use crate::model::MODULE;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(
        SectionMeta::new(
            MODULE,
            "Місцеві податки",
            "account_balance_wallet",
            115,
            MODULE,
            AccountingArea::Taxes,
            "Плата за землю, податок на нерухоме майно, транспортний і екологічний податки, рентна плата: податковий календар і декларації",
        )
        .visible(Visibility::legal_entity())
        .hidden_hint("місцеві податки ведуться для юридичних осіб"),
    ));
    // «Звітність» розділу: податковий календар і форми модуля в «Регламентованій звітності»
    m.menu(Menu::processor(
        ProcessorMeta::new(
            "localtax.calendarScreen",
            "Податковий календар місцевих податків",
            MODULE,
            10,
        )
        .group("regulatory")
        .route("/localtax/calendar")
        .method("localtax.calendar.get")
        .on_month()
        .hint("Строки декларацій і сплати, нараховано, сплачено, борг за громадами"),
    ));
    m.menu(Menu::processor(
        ProcessorMeta::new(
            "localtax.regforms",
            "Регламентована звітність (XML для ДПС)",
            MODULE,
            20,
        )
        .group("regulatory")
        .route("/regforms?module=localtax")
        .method("regforms.form.list")
        .hint("Декларації з плати за землю, податку на майно, транспортного і екологічного податку, рентної плати"),
    ));
    m.contribute::<Grants>(TAX_ACCOUNTANT_PART);
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «Місцеві податки» workplace: the module's two calculations and the
/// calendar. The ДПС forms (`localtax.regforms`) are not an action: the processor runs a `regforms`
/// method, and a build without `regforms` drops the processor (`AppBuilder`), while an action over
/// it would fail D05; the first action of «Звітність» opens every form. Land, real estate and
/// vehicles are catalogs: an action opens a new document, a processor or a report, never a catalog
/// item, so they stay in the section's index.
fn actions() -> Vec<Action> {
    let own = || SectionRef::own(MODULE);
    vec![
        Action::create::<EcoTaxCalc>(own(), 10)
            .hint("викиди, скиди, розміщення відходів, за квартал"),
        Action::create::<WaterRentCalc>(own(), 20).hint("за обсяг використаної води, за квартал"),
        Action::processor("localtax.calendarScreen", own(), 30)
            .hint("строки декларацій і сплати за громадами"),
    ]
}

/// The module's part of the core's seeded role «Податковий бухгалтер»: work in «Місцеві податки»
/// (`localtax_work`) alongside ПДВ and reporting (the extension point `Grants`; a core role is
/// named by its constant). Without the module the role has no local taxes section.
const TAX_ACCOUNTANT_PART: Grant =
    Grant::into_role(roles::TAX_ACCOUNTANT, &[Part::OwnSections(Level::Work)]);
