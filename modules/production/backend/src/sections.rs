//! The module in the client menu: its own section «Виробництво» and the processors (обробки) that
//! open the settings screens of the module and the costing screen (the actual cost of the month,
//! the planned cost by the specification). The document types, the catalog and the reports place
//! themselves there through their metadata (`section(SECTION, order)`).

use engine::access::{Level, Part, RoleSeed, RoleSeeds};
use engine::accounting::sections::Section;
use engine::app::Menu;
use engine::sections::{Action, SectionRef};
use engine::{AccountingArea, ModuleBuilder, ProcessorMeta, SectionMeta};

use crate::documents::defect_act::DefectAct;
use crate::documents::material_issue::MaterialIssue;
use crate::documents::production_order::ProductionOrder;
use crate::documents::production_output::ProductionOutput;
use crate::documents::wip_count::WipCount;
use crate::model::SECTION;
use crate::usecases::{ARTICLES, DIVISION_SETTINGS};

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(section()))
        .menu(Menu::processor(
            ProcessorMeta::new(ARTICLES, "Статті калькуляції", SECTION, 10)
                .route("/production?tab=articles")
                .method(ARTICLES),
        ))
        .menu(Menu::processor(
            ProcessorMeta::new(
                DIVISION_SETTINGS,
                "Налаштування виробничих підрозділів",
                SECTION,
                20,
            )
            .route("/production?tab=divisions")
            .method(DIVISION_SETTINGS),
        ))
        .menu(Menu::processor(
            ProcessorMeta::new(
                COSTING_SCREEN,
                "Калькуляція і планова собівартість",
                SECTION,
                30,
            )
            .route("/production?tab=costing")
            .on_month()
            .hint("Фактична собівартість місяця, розподіл ЗВВ, НЗВ"),
        ));
    m.contribute::<RoleSeeds>(ACCOUNTANT);
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «Виробництво» workplace, ordered by how often the area creates
/// them: keys 1…5 of the page.
fn actions() -> Vec<Action> {
    let own = || SectionRef::own(SECTION);
    vec![
        Action::create::<MaterialIssue>(own(), 10).hint("матеріали зі складу у виробництво"),
        Action::create::<ProductionOutput>(own(), 20).hint("готова продукція на склад"),
        Action::create::<ProductionOrder>(own(), 30).hint("що й скільки виготовити, до якої дати"),
        Action::create::<DefectAct>(own(), 40).hint("брак, виявлений у цеху чи на складі"),
        Action::create::<WipCount>(own(), 50).hint("опис незавершеного виробництва"),
    ]
}

/// The seeded role «Бухгалтер з виробництва»: work in the module's own section and viewing of the
/// core's «Склад», where the materials and the products are.
pub const ACCOUNTANT: RoleSeed = RoleSeed::new(
    "production.accountant",
    "Бухгалтер з виробництва",
    &[
        Part::OwnSections(Level::Work),
        Part::Section(Section::Inventory, Level::View),
    ],
)
.description("Робота у виробництві, перегляд складу");

/// The module's costing screen.
const COSTING_SCREEN: &str = "production.costingScreen";

/// The section «Виробництво» (the fifth: `order` 50, between «Склад» and «Роздріб» in the core's
/// numbering) and its visibility: an organization with its own production, including a ФОП
/// (`crate::model::applies`, as in the manifest). Its «Можливості програми» page is `production`.
fn section() -> SectionMeta {
    SectionMeta::new(
        SECTION,
        "Виробництво",
        "factory",
        50,
        "production",
        AccountingArea::Stock,
        "Виробничі замовлення, відпуск матеріалів у виробництво, випуск продукції, калькуляція собівартості",
    )
    .visible(crate::model::applies())
    .hidden_hint("організація не має власного виробництва")
}
