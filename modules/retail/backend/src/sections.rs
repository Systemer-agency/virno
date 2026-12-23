//! The module in the client menu: its own section «Роздріб» and the processor (обробка) that opens
//! the import of the Z-reports of a PRRO. The document types, catalogs and reports place themselves
//! through their metadata (`section("retail", order)`).

use engine::access::{Level, Part, RoleSeed, RoleSeeds};
use engine::accounting::sections::Section;
use engine::app::Menu;
use engine::sections::{Action, SectionRef};
use engine::{AccountingArea, ModuleBuilder, ProcessorMeta, SectionMeta, Visibility};

use crate::documents::retail_inventory::RetailInventory;
use crate::documents::retail_price_setting::RetailPriceSetting;
use crate::documents::retail_sales_report::RetailSalesReport;
use crate::documents::retail_transfer_in::RetailTransferIn;
use crate::model::MODULE;
use crate::usecases::IMPORT_Z_REPORTS;

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.menu(Menu::section(section()));
    m.menu(Menu::processor(
        ProcessorMeta::new("retail.import", "Імпорт Z-звітів ПРРО", MODULE, 15)
            .route("/retail?tab=import")
            .method(IMPORT_Z_REPORTS)
            .on_month(),
    ));
    m.contribute::<RoleSeeds>(ACCOUNTANT);
    for action in actions() {
        m.menu(Menu::action(action));
    }
}

/// The «Створити» actions of the «Роздріб» workplace, ordered by how often the area uses them, on
/// the keys 1…5 of the page. The Z-report of the day comes first, entered by hand or from the PRRO.
fn actions() -> Vec<Action> {
    let own = || SectionRef::own(MODULE);
    vec![
        Action::create::<RetailSalesReport>(own(), 10).hint("виручка магазину за день"),
        Action::processor("retail.import", own(), 20).hint("файли Z-звітів з ПРРО"),
        Action::create::<RetailTransferIn>(own(), 30).hint("товари зі складу в магазин"),
        Action::create::<RetailPriceSetting>(own(), 40).hint("ціни продажу в магазині"),
        Action::create::<RetailInventory>(own(), 50)
            .hint("фактична наявність за роздрібними цінами"),
    ]
}

/// The seeded role «Бухгалтер роздробу» covers work in the module's own section and viewing the
/// core's «Склад», from which the goods come into the stores.
pub const ACCOUNTANT: RoleSeed = RoleSeed::new(
    "retail.accountant",
    "Бухгалтер роздробу",
    &[
        Part::OwnSections(Level::Work),
        Part::Section(Section::Inventory, Level::View),
    ],
)
.description("Робота в роздробі, перегляд складу");

/// The section «Роздріб», the sixth (`order` 60, between «Виробництво» and «Банк і каса» in the
/// core's numbering), visible to an organization with retail trade. Its page of «Можливості
/// програми» is `retail`.
pub(crate) fn section() -> SectionMeta {
    SectionMeta::new(
        MODULE,
        "Роздріб",
        "point_of_sale",
        60,
        "retail",
        AccountingArea::Stock,
        "Магазини: передача товарів у магазин, роздрібні ціни, звіти про роздрібні продажі (Z-звіти)",
    )
    .visible(Visibility::flag(engine::ProfileFlag::HasRetail))
    .hidden_hint("організація не веде роздрібну торгівлю")
}
