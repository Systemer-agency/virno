//! The profile of `demo_trade_retail`: the `demo_trade` wholesaler at half its scale (150
//! customers, 32 suppliers, 130 goods of the same groups, one more warehouse) plus the staff of
//! three shops (12 sellers and cashiers; the shops themselves, their transfers and Z-reports belong
//! to the retail module). The category: a small enterprise with the statements of a small one, like
//! the wholesaler.

use engine::core_catalogs::DivisionKind;
use engine::demo::vol::{CustomerKind, StaffKind, SupplierKind};
use engine::demo::{Demo, DemoPart, Volume};
use engine::prelude::*;

use super::trade::{GROUPS, SERVICES};
use super::{DivisionSpec, Org, PositionSpec, Profile, Size};
use crate::templates::DEMO_TRADE_RETAIL;

const fn pos(
    code: &'static str,
    name: &'static str,
    classifier: &'static str,
    count: u32,
    pay: (i64, i64),
    account: &'static str,
    female: u32,
) -> PositionSpec {
    PositionSpec {
        code,
        name,
        classifier,
        count,
        pay,
        account,
        female,
        kind: StaffKind::Staff,
    }
}

const DIVISIONS: &[DivisionSpec] = &[
    DivisionSpec {
        name: "Відділ оптових продажів",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "manager",
                "Менеджер",
                "1475.4",
                2,
                (24_000, 32_000),
                "93",
                500,
            ),
            pos(
                "sales_agent",
                "Торговельний агент",
                "3422",
                4,
                (17_000, 26_000),
                "93",
                450,
            ),
            pos(
                "driver",
                "Водій автотранспортних засобів",
                "8322",
                3,
                (15_000, 19_000),
                "93",
                0,
            ),
        ],
    },
    DivisionSpec {
        name: "Склад «Лівобережний»",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "storekeeper",
                "Комірник",
                "4131",
                2,
                (15_000, 18_000),
                "93",
                350,
            ),
            pos("loader", "Вантажник", "9333", 3, (11_000, 13_500), "93", 0),
        ],
    },
    DivisionSpec {
        name: "Роздрібна мережа",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "shop_manager",
                "Завідувач магазину",
                "1314",
                3,
                (19_000, 23_000),
                "93",
                700,
            ),
            pos(
                "seller",
                "Продавець продовольчих товарів",
                "5220",
                6,
                (12_000, 15_000),
                "93",
                800,
            ),
            pos(
                "cashier",
                "Касир торговельного залу",
                "4211",
                3,
                (11_500, 14_000),
                "93",
                850,
            ),
        ],
    },
    DivisionSpec {
        name: "Фінансовий відділ",
        kind: DivisionKind::Admin,
        positions: &[pos(
            "accountant",
            "Бухгалтер",
            "3433",
            1,
            (19_000, 25_000),
            "92",
            900,
        )],
    },
];

/// The profile of the wholesaler with shops.
pub const PROFILE: Profile = Profile {
    template: DEMO_TRADE_RETAIL,
    customers: &[
        (CustomerKind::VatPayer, 105),
        (CustomerKind::Fop, 30),
        (CustomerKind::NonPayer, 15),
    ],
    suppliers: &[
        (SupplierKind::Goods, 24),
        (SupplierKind::Services, 6),
        (SupplierKind::Nonresident, 2),
    ],
    items: 130,
    groups: GROUPS,
    services: SERVICES,
    warehouses: &["Склад «Лівобережний»"],
    divisions: DIVISIONS,
    currencies: &["USD"],
    customer_terms: &[7, 10, 14, 14, 21, 30],
    supplier_terms: &[10, 14, 21, 30, 45],
    money: 4_000_000,
    debtors: 250,
    creditors: 300,
    debt: (8_000, 200_000),
    stock_packs: (20, 80),
    vat_rate: engine::vat::VatRate::Twenty,
};

/// The size of the company in a volume mode.
pub fn size(volume: Volume, story_employees: u32) -> Size {
    Size {
        category: engine::core_catalogs::EnterpriseCategory::Small,
        framework: engine::core_catalogs::ReportingFramework::Small,
        employees: story_employees + PROFILE.employees(volume),
    }
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(
        DemoPart::setup(
            DEMO_TRADE_RETAIL,
            35,
            "Обсяг: контрагенти, номенклатура, склад, підрозділи, працівники магазинів, другий рахунок",
            master,
        )
        .volume(),
    );
}

fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::seed(demo, &PROFILE, &Org { vat_payer: true })
}
