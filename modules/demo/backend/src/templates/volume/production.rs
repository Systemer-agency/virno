//! The profile of `demo_production`, a bakery that bakes and delivers every day: 140 customers
//! (shops, cafés, sole proprietors), 28 suppliers (20 of materials, 8 of services), 45 materials
//! and 28 products (the specifications and the outputs belong to the production module), a second
//! production division, 55 people at the start (62 with the story's seven: two shifts of bakers,
//! packers, drivers, the technologists and the rest) and the second bank account.
//!
//! The category: 62–68 employees (> 50), but a revenue of about 45 млн грн (≤ 8 млн € × 47) and
//! assets of about 8 млн грн (≤ 4 млн €), so two criteria of three are within the small enterprise
//! (ст. 2 ч. 2 Закону № 996-XIV): `SMALL`, with the statements of a small one. The vacation reserve
//! is mandatory (НП(С)БО 25 розд. I п. 7).

use engine::core_catalogs::{DivisionKind, ItemKind};
use engine::demo::vol::{CustomerKind, StaffKind, SupplierKind};
use engine::demo::{Demo, DemoPart, Volume};
use engine::prelude::*;

use super::{DivisionSpec, Group, Org, PositionSpec, Profile, ServiceSpec, Size, Variant};
use crate::templates::DEMO_PRODUCTION;

const SACKS: &[Variant] = &[Variant {
    suffix: "",
    unit: "kg",
    pack: 25,
    factor: 1000,
}];
const SMALL_PACKS: &[Variant] = &[Variant {
    suffix: "",
    unit: "kg",
    pack: 5,
    factor: 1000,
}];
const PACKAGING: &[Variant] = &[Variant {
    suffix: "",
    unit: "pcs",
    pack: 500,
    factor: 1000,
}];
const TRAYS: &[Variant] = &[Variant {
    suffix: "",
    unit: "pcs",
    pack: 10,
    factor: 1000,
}];

const GROUPS: &[Group] = &[
    Group {
        name: "Борошно і зернові",
        kind: ItemKind::Material,
        uktzed: "1101001500",
        margin: 0,
        products: &[
            ("Борошно пшеничне першого ґатунку (мішок)", 1_700),
            ("Борошно житнє сіяне", 1_900),
            ("Борошно житнє обдирне (мішок)", 1_800),
            ("Борошно пшеничне цільнозернове", 2_200),
            ("Борошно кукурудзяне (мішок)", 2_600),
            ("Висівки пшеничні", 700),
            ("Пластівці вівсяні (мішок)", 2_400),
            ("Солод житній ферментований", 4_900),
            ("Крупа манна (мішок)", 2_100),
            ("Борошно пшеничне з твердих сортів", 2_800),
        ],
        variants: SACKS,
    },
    Group {
        name: "Інгредієнти",
        kind: ItemKind::Material,
        uktzed: "2102101000",
        margin: 0,
        products: &[
            ("Дріжджі хлібопекарські пресовані", 5_400),
            ("Дріжджі хлібопекарські сухі", 14_500),
            ("Сіль кухонна кам'яна", 650),
            ("Цукор білий (мішок)", 2_700),
            ("Олія соняшникова рафінована (бочка)", 6_000),
            ("Маргарин для випічки", 7_900),
            ("Масло вершкове 72,5 %", 29_000),
            ("Молоко сухе", 15_000),
            ("Меланж яєчний", 9_800),
            ("Насіння соняшнику очищене", 5_200),
            ("Насіння льону", 6_100),
            ("Кунжут", 11_500),
            ("Насіння гарбуза очищене", 19_000),
            ("Мак харчовий", 14_000),
            ("Родзинки", 12_500),
            ("Кмин", 16_000),
            ("Коріандр", 13_000),
            ("Глютен пшеничний", 9_500),
            ("Поліпшувач хлібопекарський", 11_000),
            ("Повидло яблучне", 5_600),
            ("Начинка вишнева", 9_400),
            ("Кориця мелена (пакування)", 31_000),
            ("Ванілін", 85_000),
            ("Мед натуральний (відро)", 19_500),
            ("Розпушувач тіста (пакування)", 7_200),
        ],
        variants: SMALL_PACKS,
    },
    Group {
        name: "Пакування",
        kind: ItemKind::Material,
        uktzed: "3923210000",
        margin: 0,
        products: &[
            ("Пакет поліпропіленовий для хліба 0,5 кг", 45),
            ("Пакет поліпропіленовий для хліба 0,8 кг", 55),
            ("Пакет паперовий для багета", 70),
            ("Плівка харчова стретч", 3),
            ("Етикетка самоклейна", 12),
            ("Пергамент для випічки", 9),
            ("Лоток картонний для здоби", 180),
            ("Кліпса для пакетів", 6),
            ("Коробка для тортів і пирогів", 950),
            ("Папір пакувальний", 22),
        ],
        variants: PACKAGING,
    },
    Group {
        name: "Хліб",
        kind: ItemKind::Product,
        uktzed: "1905901000",
        margin: 350,
        products: &[
            ("Хліб пшеничний подовий 0,6 кг", 1_750),
            ("Хліб житній заварний 0,7 кг", 2_100),
            ("Хліб житньо-пшеничний з кмином 0,7 кг", 2_050),
            ("Хліб висівковий 0,5 кг", 1_900),
            ("Хліб цільнозерновий 0,5 кг", 2_400),
            ("Хліб з насінням 0,45 кг", 2_600),
            ("Хліб тостовий нарізний 0,5 кг", 2_300),
            ("Хліб формовий пшеничний 0,6 кг", 1_600),
            ("Хліб солодовий 0,4 кг", 2_200),
            ("Багет пшеничний 0,3 кг", 1_400),
            ("Чіабата 0,25 кг", 1_700),
            ("Лаваш тонкий 0,2 кг", 1_200),
            ("Батон молочний 0,4 кг", 1_550),
            ("Батон з родзинками 0,4 кг", 2_100),
        ],
        variants: TRAYS,
    },
    Group {
        name: "Здоба",
        kind: ItemKind::Product,
        uktzed: "1905909000",
        margin: 400,
        products: &[
            ("Булочка здобна 0,1 кг", 650),
            ("Булочка з маком 0,1 кг", 780),
            ("Рогалик з повидлом 0,08 кг", 720),
            ("Плетінка з маком 0,4 кг", 2_500),
            ("Хала 0,4 кг", 2_300),
            ("Пиріжок з вишнею 0,08 кг", 850),
            ("Пиріжок з яблуком 0,08 кг", 800),
            ("Круасан вершковий 0,07 кг", 1_150),
            ("Пампушки часникові (6 шт.) 0,3 кг", 1_900),
            ("Бублики з маком 0,4 кг", 1_650),
            ("Сухарі здобні 0,3 кг", 2_100),
            ("Кекс з родзинками 0,3 кг", 3_200),
            ("Рулет з повидлом 0,35 кг", 3_000),
            ("Печиво здобне вагове 0,4 кг", 2_900),
        ],
        variants: TRAYS,
    },
];

const SERVICES: &[ServiceSpec] = &[
    ServiceSpec {
        name: "Доставка хлібобулочних виробів",
        code: "49.41",
        price: 900,
        cost: 0,
    },
    ServiceSpec {
        name: "Природний газ для печей",
        code: "35.22",
        price: 0,
        cost: 95_000,
    },
    ServiceSpec {
        name: "Електроенергія для цеху № 2",
        code: "35.14",
        price: 0,
        cost: 120_000,
    },
    ServiceSpec {
        name: "Водопостачання і водовідведення",
        code: "36.00",
        price: 0,
        cost: 14_000,
    },
    ServiceSpec {
        name: "Технічне обслуговування печей",
        code: "33.12",
        price: 0,
        cost: 18_000,
    },
    ServiceSpec {
        name: "Дезінсекція і дератизація",
        code: "81.29",
        price: 0,
        cost: 4_500,
    },
    ServiceSpec {
        name: "Лабораторні дослідження продукції",
        code: "71.20",
        price: 0,
        cost: 6_000,
    },
    ServiceSpec {
        name: "Прання спецодягу",
        code: "96.01",
        price: 0,
        cost: 3_800,
    },
    ServiceSpec {
        name: "Оренда автомобілів для доставки",
        code: "77.12",
        price: 0,
        cost: 42_000,
    },
];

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
        name: "Цех № 2 (здоба і хліб)",
        kind: DivisionKind::Main,
        positions: &[
            pos(
                "shop_master",
                "Майстер цеху",
                "1222.2",
                2,
                (21_000, 25_000),
                "91",
                300,
            ),
            pos(
                "technologist",
                "Технолог",
                "2149.2",
                2,
                (20_000, 26_000),
                "91",
                700,
            ),
            pos("baker", "Пекар", "7412", 26, (15_000, 21_000), "23", 550),
            pos(
                "packer",
                "Пакувальник",
                "9322",
                8,
                (11_000, 13_500),
                "23",
                700,
            ),
        ],
    },
    DivisionSpec {
        name: "Служба доставки",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "driver",
                "Водій автотранспортних засобів",
                "8322",
                9,
                (15_000, 19_000),
                "93",
                0,
            ),
            pos(
                "sales_agent",
                "Торговельний агент",
                "3422",
                3,
                (16_000, 22_000),
                "93",
                600,
            ),
        ],
    },
    DivisionSpec {
        name: "Склад і господарська служба",
        kind: DivisionKind::Other,
        positions: &[
            pos(
                "storekeeper",
                "Комірник",
                "4131",
                2,
                (14_000, 17_000),
                "91",
                400,
            ),
            pos(
                "cleaner",
                "Прибиральник виробничих приміщень",
                "9132",
                2,
                (9_000, 10_500),
                "91",
                900,
            ),
            pos(
                "accountant",
                "Бухгалтер",
                "3433",
                1,
                (18_000, 23_000),
                "92",
                900,
            ),
        ],
    },
];

/// The profile of the bakery.
pub const PROFILE: Profile = Profile {
    template: DEMO_PRODUCTION,
    customers: &[
        (CustomerKind::VatPayer, 100),
        (CustomerKind::Fop, 30),
        (CustomerKind::NonPayer, 10),
    ],
    suppliers: &[(SupplierKind::Goods, 20), (SupplierKind::Services, 8)],
    items: 73,
    groups: GROUPS,
    services: SERVICES,
    warehouses: &["Склад сировини цеху № 2"],
    divisions: DIVISIONS,
    currencies: &[],
    customer_terms: &[3, 7, 7, 10, 14],
    supplier_terms: &[7, 14, 21, 30],
    money: 3_000_000,
    debtors: 300,
    creditors: 300,
    debt: (3_000, 90_000),
    stock_packs: (10, 40),
    vat_rate: engine::vat::VatRate::Twenty,
};

/// The size of the bakery in a volume mode (see the module documentation).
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
            DEMO_PRODUCTION,
            55,
            "Обсяг: контрагенти, сировина і продукція, цех № 2, працівники, другий рахунок",
            master,
        )
        .volume(),
    );
}

fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::seed(demo, &PROFILE, &Org { vat_payer: true })
}
