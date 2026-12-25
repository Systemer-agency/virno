//! The profile of `demo_it_diia`, an IT company of about 220 people: 147 employees on labour
//! contracts, 60 gig specialists and 7 contractors (civil contracts) at the start, 150 + 62 + 8
//! with the story's people; 26 customers (18 nonresidents in USD and EUR, 8 Ukrainian VAT payers),
//! 45 suppliers (30 of services, 10 of equipment, 5 of nonresident services in USD), the services
//! it sells and buys, the computer accessories it buys (the laptops are fixed assets of the assets
//! module) and the second bank account.
//!
//! The category (ст. 2 ч. 2 Закону № 996-XIV): 150 employees (> 50, ≤ 250) and a revenue of about
//! 420 млн грн a year (> 8 млн € × 47 ≈ 376 млн грн, ≤ 40 млн €) put two criteria above the small
//! enterprise, so it is a **medium** enterprise (`MEDIUM`) with the full statements (`FULL`,
//! НП(С)БО 1).

use engine::core_catalogs::{DivisionKind, ItemKind};
use engine::demo::vol::{CustomerKind, StaffKind, SupplierKind};
use engine::demo::{Demo, DemoPart, Volume};
use engine::prelude::*;

use super::{DivisionSpec, Group, Org, PositionSpec, Profile, ServiceSpec, Size, Variant, p};
use crate::templates::DEMO_IT_DIIA;

const PIECES: &[Variant] = &[Variant {
    suffix: "",
    unit: "pcs",
    pack: 1,
    factor: 1000,
}];

const GROUPS: &[Group] = &[Group {
    name: "Комп'ютерне приладдя",
    kind: ItemKind::Goods,
    margin: 0,
    products: &[
        p("Монітор 27 дюймів", 1_150_000, "8528521000"),
        p("Монітор 24 дюйми", 650_000, "8528521000"),
        p("Клавіатура бездротова", 120_000, "8471606000"),
        p("Миша бездротова", 65_000, "8471607000"),
        p("Гарнітура з мікрофоном", 210_000, "8518300090"),
        p("Док-станція для ноутбука", 480_000, "8471800000"),
        p("Вебкамера", 190_000, "8525890090"),
        p("Кабель HDMI 2 м", 25_000, "8544429091"),
        p("Підставка для ноутбука", 85_000, "7616999000"),
        p("Зовнішній SSD-накопичувач 1 ТБ", 390_000, "8523511000"),
        p("Тестовий смартфон", 1_450_000, "8517130000"),
        p("Тестовий планшет", 1_250_000, "8471300000"),
    ],
    variants: PIECES,
}];

/// The services. An act bills the work of about eight people (26 acts a month for 220), so the
/// prices cover the payroll at the Дія Сіті rates with its taxes, and the purchases, with a margin.
/// This holds at every scale of the mode; otherwise the company runs out of money in its first
/// year.
const SERVICES: &[ServiceSpec] = &[
    ServiceSpec {
        name: "Розроблення програмного забезпечення за договором (обсяг)",
        code: "62.01",
        price: 1_900_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Тестування програмного забезпечення за договором",
        code: "62.01",
        price: 680_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Супровід і підтримка програмного забезпечення",
        code: "62.09",
        price: 600_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Консультування з питань інформатизації",
        code: "62.02",
        price: 420_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Проєктування інтерфейсів користувача",
        code: "74.10",
        price: 500_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Налаштування і супровід хмарної інфраструктури",
        code: "62.03",
        price: 860_000,
        cost: 0,
    },
    ServiceSpec {
        name: "Хмарні обчислювальні ресурси",
        code: "63.11",
        price: 0,
        cost: 180_000,
    },
    ServiceSpec {
        name: "Ліцензії на інструменти розроблення",
        code: "58.29",
        price: 0,
        cost: 95_000,
    },
    ServiceSpec {
        name: "Оренда офісу (другий поверх)",
        code: "68.20",
        price: 0,
        cost: 260_000,
    },
    ServiceSpec {
        name: "Інтернет і зв'язок офісу",
        code: "61.10",
        price: 0,
        cost: 18_000,
    },
    ServiceSpec {
        name: "Ремонт комп'ютерної техніки",
        code: "95.11",
        price: 0,
        cost: 12_000,
    },
    ServiceSpec {
        name: "Підбір персоналу",
        code: "78.10",
        price: 0,
        cost: 65_000,
    },
    ServiceSpec {
        name: "Навчання і сертифікація працівників",
        code: "85.59",
        price: 0,
        cost: 40_000,
    },
    ServiceSpec {
        name: "Юридичний супровід резидента Дія Сіті",
        code: "69.10",
        price: 0,
        cost: 55_000,
    },
    ServiceSpec {
        name: "Аудит фінансової звітності",
        code: "69.20",
        price: 0,
        cost: 180_000,
    },
    ServiceSpec {
        name: "Медичне страхування працівників",
        code: "65.12",
        price: 0,
        cost: 210_000,
    },
];

const fn pos(
    code: &'static str,
    name: &'static str,
    classifier: &'static str,
    count: u32,
    pay: (i64, i64),
    female: u32,
    kind: StaffKind,
) -> PositionSpec {
    PositionSpec {
        code,
        name,
        classifier,
        count,
        pay,
        account: "92",
        female,
        kind,
    }
}

use StaffKind::{Contractor, Gig, Staff};

const DIVISIONS: &[DivisionSpec] = &[
    DivisionSpec {
        name: "Відділ розроблення",
        kind: DivisionKind::Other,
        positions: &[
            pos(
                "software_developer",
                "Розробник програмного забезпечення",
                "2132.2",
                70,
                (60_000, 160_000),
                250,
                Staff,
            ),
            pos(
                "team_lead",
                "Керівник групи розробників",
                "1236",
                6,
                (130_000, 190_000),
                150,
                Staff,
            ),
            pos(
                "devops_engineer",
                "Інженер з супроводу інфраструктури",
                "2139.2",
                8,
                (80_000, 150_000),
                100,
                Staff,
            ),
        ],
    },
    DivisionSpec {
        name: "Відділ якості",
        kind: DivisionKind::Other,
        positions: &[pos(
            "software_tester",
            "Фахівець з тестування програмного забезпечення",
            "3121",
            22,
            (45_000, 100_000),
            450,
            Staff,
        )],
    },
    DivisionSpec {
        name: "Продукт і дизайн",
        kind: DivisionKind::Other,
        positions: &[
            pos(
                "business_analyst",
                "Бізнес-аналітик",
                "2419.2",
                10,
                (55_000, 110_000),
                600,
                Staff,
            ),
            pos(
                "designer",
                "Дизайнер",
                "2452.2",
                8,
                (45_000, 90_000),
                600,
                Staff,
            ),
            pos(
                "project_manager",
                "Менеджер проєктів",
                "1238",
                10,
                (80_000, 140_000),
                500,
                Staff,
            ),
        ],
    },
    DivisionSpec {
        name: "Адміністративний відділ",
        kind: DivisionKind::Admin,
        positions: &[
            pos(
                "accountant",
                "Бухгалтер",
                "3433",
                3,
                (35_000, 50_000),
                850,
                Staff,
            ),
            pos(
                "hr_specialist",
                "Фахівець з добору персоналу",
                "3423",
                4,
                (30_000, 45_000),
                850,
                Staff,
            ),
            pos(
                "office_manager",
                "Офіс-адміністратор",
                "4115",
                3,
                (20_000, 26_000),
                800,
                Staff,
            ),
            pos(
                "lawyer",
                "Юрисконсульт",
                "2429",
                1,
                (50_000, 70_000),
                600,
                Staff,
            ),
            pos(
                "system_administrator",
                "Адміністратор системи",
                "3121",
                2,
                (45_000, 65_000),
                100,
                Staff,
            ),
        ],
    },
    // The gig specialists and the contractors are not on the staff (the staffing table skips them):
    // `position` of their rows names the work, the pay is the monthly rate of the acts.
    DivisionSpec {
        name: "Гіг-спеціалісти і підрядники",
        kind: DivisionKind::Other,
        positions: &[
            pos(
                "software_developer",
                "Розробник програмного забезпечення",
                "2132.2",
                45,
                (50_000, 150_000),
                250,
                Gig,
            ),
            pos(
                "software_tester",
                "Фахівець з тестування програмного забезпечення",
                "3121",
                10,
                (40_000, 90_000),
                450,
                Gig,
            ),
            pos(
                "designer",
                "Дизайнер",
                "2452.2",
                5,
                (45_000, 90_000),
                600,
                Gig,
            ),
            pos(
                "business_analyst",
                "Бізнес-аналітик",
                "2419.2",
                7,
                (30_000, 80_000),
                500,
                Contractor,
            ),
        ],
    },
];

/// The profile of the IT company.
pub const PROFILE: Profile = Profile {
    template: DEMO_IT_DIIA,
    customers: &[(CustomerKind::Nonresident, 18), (CustomerKind::VatPayer, 8)],
    suppliers: &[
        (SupplierKind::Services, 30),
        (SupplierKind::Goods, 10),
        (SupplierKind::Nonresident, 5),
    ],
    items: 12,
    groups: GROUPS,
    services: SERVICES,
    warehouses: &[],
    divisions: DIVISIONS,
    currencies: &["USD", "USD", "EUR"],
    customer_terms: &[10, 15, 30],
    supplier_terms: &[5, 10, 15, 30],
    money: 30_000_000,
    debtors: 500,
    creditors: 300,
    debt: (20_000, 600_000),
    stock_packs: (0, 0),
    vat_rate: engine::vat::VatRate::Twenty,
};

/// The size of the IT company in a volume mode (see the module documentation).
pub fn size(volume: Volume, story_employees: u32) -> Size {
    Size {
        category: engine::core_catalogs::EnterpriseCategory::Medium,
        framework: engine::core_catalogs::ReportingFramework::Full,
        employees: story_employees + PROFILE.employees(volume),
    }
}

pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.demo(
        DemoPart::setup(
            DEMO_IT_DIIA,
            45,
            "Обсяг: замовники, постачальники, послуги, підрозділи, працівники, гіг-спеціалісти, підрядники, другий рахунок",
            master,
        )
        .volume(),
    );
}

fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::seed(demo, &PROFILE, &Org { vat_payer: true })
}
