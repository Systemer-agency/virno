//! The module in the client menu. Reports place themselves through their metadata; this file adds
//! the financial statement package screen to «Звітність».

use engine::accounting::sections::Section;
use engine::app::Menu;
use engine::sections::Action;
use engine::{ModuleBuilder, ProcessorMeta, Visibility};

/// The financial statement package screen: the package forms, controls, approval, comparatives,
/// rounding corrections and the enterprise category. It is for legal entities only: a ФОП prepares
/// no financial statements (Закон № 996-XIV ст. 2).
pub(crate) const PACKAGE_SCREEN: &str = "statements.packageScreen";

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::processor(
        ProcessorMeta::new(
            PACKAGE_SCREEN,
            "Фінансова звітність: комплект і затвердження",
            Section::Reporting.code(),
            10,
        )
        .group("financial")
        .route("/statements")
        .on_month()
        .hint(
            "Склад форм, контролі, затвердження, порівняльні показники, коригування \
             округлення, категорія підприємства",
        )
        .visible(Visibility::legal_entity()),
    ));
    // The «Створити» action of the «Звітність» workplace («Робоче місце ділянки»): it comes second,
    // after the regulated reporting.
    m.menu(Menu::action(
        Action::processor(PACKAGE_SCREEN, Section::Reporting, 20)
            .hint("баланс, звіт про фінансові результати, затвердження")
            .visible(Visibility::legal_entity()),
    ));
}
