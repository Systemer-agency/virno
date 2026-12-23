//! The profile of `demo_trade`, a small grocery wholesaler: 300 customers (210 ТОВ/ПП VAT payers,
//! 60 ФОП, 30 non-payers), 64 suppliers (48 of goods, 12 of services, 4 importers in USD), 260
//! goods in 14 groups, 12 services, two more warehouses, 32 people in four divisions at the start
//! (36 with the story's four; the payroll module hires and dismisses through the years, up to
//! about 42) and the second bank account.
//!
//! The category: about 120 млн грн of revenue a year (≤ 8 млн € × 47 ≈ 376 млн грн) and 36–42
//! employees (≤ 50), so it is a small enterprise by every criterion of ст. 2 ч. 2 Закону № 996-XIV,
//! with the statements of a small one (`SMALL`). Outside the micro category the vacation reserve is
//! mandatory (НП(С)БО 25 розд. I п. 7: only a micro-enterprise may do without it).

use engine::core_catalogs::{DivisionKind, ItemKind};
use engine::demo::vol::{CustomerKind, StaffKind, SupplierKind};
use engine::demo::{Demo, DemoPart, Volume};
use engine::prelude::*;

use super::{DivisionSpec, Group, Org, PositionSpec, Profile, ServiceSpec, Size, Variant};
use crate::templates::DEMO_TRADE;

const PACKED: &[Variant] = &[
    Variant {
        suffix: "1 кг",
        unit: "pcs",
        pack: 10,
        factor: 1000,
    },
    Variant {
        suffix: "5 кг",
        unit: "pcs",
        pack: 4,
        factor: 4700,
    },
];
const BULK: &[Variant] = &[
    Variant {
        suffix: "фасований",
        unit: "kg",
        pack: 10,
        factor: 1000,
    },
    Variant {
        suffix: "у мішках",
        unit: "kg",
        pack: 50,
        factor: 920,
    },
];
const PIECES: &[Variant] = &[
    Variant {
        suffix: "",
        unit: "pcs",
        pack: 12,
        factor: 1000,
    },
    Variant {
        suffix: "(набір 3 шт.)",
        unit: "pcs",
        pack: 6,
        factor: 2900,
    },
];
const BOTTLES: &[Variant] = &[
    Variant {
        suffix: "0,5 л",
        unit: "pcs",
        pack: 12,
        factor: 1000,
    },
    Variant {
        suffix: "1,5 л",
        unit: "pcs",
        pack: 6,
        factor: 2400,
    },
];

/// The groups of goods of a grocery wholesaler (the coffee, tea and spices last: the importers
/// take the groups from the end).
pub const GROUPS: &[Group] = &[
    Group {
        name: "Цукор і борошно",
        kind: ItemKind::Goods,
        uktzed: "1701991000",
        margin: 120,
        products: &[
            ("Цукор білий кристалічний", 2_900),
            ("Цукор тростинний", 7_800),
            ("Цукрова пудра", 5_400),
            ("Борошно пшеничне вищого ґатунку", 2_300),
            ("Борошно пшеничне першого ґатунку", 2_000),
            ("Борошно житнє обдирне", 2_400),
            ("Борошно кукурудзяне", 3_900),
            ("Борошно цільнозернове", 3_600),
            ("Крохмаль картопляний", 5_200),
            ("Борошно гречане", 6_100),
        ],
        variants: PACKED,
    },
    Group {
        name: "Крупи",
        kind: ItemKind::Goods,
        uktzed: "1104291800",
        margin: 150,
        products: &[
            ("Крупа гречана ядриця", 4_800),
            ("Рис довгозернистий", 5_600),
            ("Рис круглозернистий", 4_900),
            ("Крупа пшенична", 2_200),
            ("Крупа ячна", 2_000),
            ("Крупа перлова", 2_100),
            ("Пшоно", 2_600),
            ("Пластівці вівсяні", 3_300),
            ("Крупа манна", 2_700),
            ("Горох колотий", 2_500),
        ],
        variants: PACKED,
    },
    Group {
        name: "Макаронні вироби",
        kind: ItemKind::Goods,
        uktzed: "1902191000",
        margin: 170,
        products: &[
            ("Макарони ріжки", 3_100),
            ("Макарони спіральки", 3_300),
            ("Спагеті", 3_600),
            ("Вермішель тонка", 2_900),
            ("Локшина яєчна", 4_400),
            ("Макарони пір'я", 3_400),
            ("Макарони мушлі", 3_500),
            ("Макарони з твердих сортів пшениці", 5_200),
            ("Локшина гречана", 7_900),
            ("Лазанья листова", 9_800),
        ],
        variants: PACKED,
    },
    Group {
        name: "Олія і соуси",
        kind: ItemKind::Goods,
        uktzed: "1512191000",
        margin: 140,
        products: &[
            ("Олія соняшникова рафінована", 6_200),
            ("Олія соняшникова нерафінована", 6_600),
            ("Олія оливкова", 31_000),
            ("Олія кукурудзяна", 8_900),
            ("Кетчуп томатний", 4_700),
            ("Майонез класичний", 5_100),
            ("Гірчиця столова", 3_200),
            ("Соус соєвий", 6_800),
            ("Оцет яблучний", 2_900),
            ("Паста томатна", 4_200),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Консерви",
        kind: ItemKind::Goods,
        uktzed: "2005400000",
        margin: 180,
        products: &[
            ("Горошок зелений консервований", 3_300),
            ("Кукурудза цукрова консервована", 3_600),
            ("Квасоля біла в томатному соусі", 3_900),
            ("Огірки мариновані", 5_400),
            ("Томати мариновані", 5_200),
            ("Ікра кабачкова", 3_800),
            ("Скумбрія в олії", 7_200),
            ("Сардина атлантична в олії", 6_500),
            ("Тушонка яловича", 11_800),
            ("Персики в сиропі", 8_400),
        ],
        variants: PIECES,
    },
    Group {
        name: "Кондитерські вироби",
        kind: ItemKind::Goods,
        uktzed: "1806310000",
        margin: 220,
        products: &[
            ("Печиво вівсяне", 6_400),
            ("Печиво здобне", 5_900),
            ("Крекер солоний", 4_800),
            ("Вафлі з горіховою начинкою", 7_100),
            ("Пряники медові", 6_600),
            ("Цукерки желейні", 11_200),
            ("Цукерки шоколадні асорті", 23_000),
            ("Шоколад молочний", 19_500),
            ("Шоколад чорний", 21_000),
            ("Зефір ванільний", 9_800),
        ],
        variants: PIECES,
    },
    Group {
        name: "Снеки",
        kind: ItemKind::Goods,
        uktzed: "2005200000",
        margin: 250,
        products: &[
            ("Чипси картопляні з сіллю", 5_200),
            ("Сухарики житні", 2_400),
            ("Арахіс смажений солоний", 6_700),
            ("Насіння соняшнику смажене", 3_800),
            ("Попкорн солоний", 3_100),
            ("Кукурудзяні палички", 2_600),
            ("Горіхи волоські очищені", 29_000),
            ("Фісташки смажені", 46_000),
            ("Батончик зерновий", 2_900),
            ("Мигдаль смажений", 42_000),
        ],
        variants: PIECES,
    },
    Group {
        name: "Безалкогольні напої",
        kind: ItemKind::Goods,
        uktzed: "2202100000",
        margin: 200,
        products: &[
            ("Вода мінеральна газована", 1_400),
            ("Вода мінеральна негазована", 1_300),
            ("Вода питна дитяча", 1_600),
            ("Напій лимонад", 2_400),
            ("Напій зі смаком груші", 2_400),
            ("Квас хлібний", 2_700),
            ("Напій холодний чай лимонний", 3_100),
            ("Напій енергетичний", 3_600),
            ("Вода з лимоном", 1_900),
            ("Напій тонік", 2_800),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Соки і нектари",
        kind: ItemKind::Goods,
        uktzed: "2009119900",
        margin: 190,
        products: &[
            ("Сік яблучний", 3_800),
            ("Сік апельсиновий", 5_200),
            ("Сік томатний", 3_900),
            ("Сік мультифруктовий", 4_600),
            ("Нектар персиковий", 4_100),
            ("Нектар вишневий", 4_300),
            ("Сік виноградний", 4_900),
            ("Сік грейпфрутовий", 5_600),
            ("Нектар абрикосовий", 4_200),
            ("Сік морквяний", 4_400),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Молочна продукція тривалого зберігання",
        kind: ItemKind::Goods,
        uktzed: "0402219100",
        margin: 130,
        products: &[
            ("Молоко ультрапастеризоване 2,5 %", 3_400),
            ("Молоко ультрапастеризоване 3,2 %", 3_700),
            ("Молоко згущене з цукром", 5_900),
            ("Молоко сухе знежирене", 16_000),
            ("Вершки ультрапастеризовані 10 %", 6_800),
            ("Сир плавлений", 4_900),
            ("Какао-напій на молоці", 4_600),
            ("Молоко безлактозне", 5_200),
            ("Вершки сухі", 18_500),
            ("Молоко рисове", 6_900),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Бакалія",
        kind: ItemKind::Goods,
        uktzed: "2501009100",
        margin: 160,
        products: &[
            ("Сіль кухонна йодована", 900),
            ("Сіль морська", 2_600),
            ("Сода харчова", 2_200),
            ("Дріжджі сухі", 9_900),
            ("Розпушувач тіста", 7_600),
            ("Желатин харчовий", 16_000),
            ("Мед натуральний квітковий", 21_000),
            ("Варення полуничне", 9_200),
            ("Джем абрикосовий", 8_700),
            ("Ванільний цукор", 11_000),
        ],
        variants: PACKED,
    },
    Group {
        name: "Спеції",
        kind: ItemKind::Goods,
        uktzed: "0904211000",
        margin: 280,
        products: &[
            ("Перець чорний мелений", 32_000),
            ("Паприка мелена", 24_000),
            ("Лавровий лист", 28_000),
            ("Куркума мелена", 26_000),
            ("Кориця мелена", 35_000),
            ("Приправа до плову", 19_000),
            ("Приправа універсальна", 15_000),
            ("Гвоздика ціла", 52_000),
            ("Перець духмяний горошком", 38_000),
            ("Імбир мелений", 30_000),
        ],
        variants: BULK,
    },
    Group {
        name: "Чай",
        kind: ItemKind::Goods,
        uktzed: "0902300000",
        margin: 260,
        products: &[
            ("Чай чорний цейлонський", 27_000),
            ("Чай чорний індійський гранульований", 19_000),
            ("Чай зелений китайський", 31_000),
            ("Чай трав'яний м'ятний", 22_000),
            ("Чай фруктовий", 24_000),
            ("Чай чорний з бергамотом", 29_000),
            ("Чай зелений з жасмином", 33_000),
            ("Чай улун", 46_000),
            ("Чай каркаде", 21_000),
            ("Чай ройбуш", 34_000),
        ],
        variants: BULK,
    },
    Group {
        name: "Кава",
        kind: ItemKind::Goods,
        uktzed: "0901210000",
        margin: 240,
        products: &[
            ("Кава в зернах арабіка", 52_000),
            ("Кава в зернах робуста", 38_000),
            ("Кава мелена арабіка", 49_000),
            ("Кава мелена еспресо", 45_000),
            ("Кава розчинна сублімована", 78_000),
            ("Кава в зернах без кофеїну", 61_000),
            ("Кава мелена для турки", 43_000),
            ("Кава в зернах суміш", 41_000),
            ("Цикорій розчинний", 26_000),
            ("Кавовий напій 3 в 1", 21_000),
        ],
        variants: BULK,
    },
];

/// The wholesaler's services, sold (delivery and the like) and bought.
pub const SERVICES: &[ServiceSpec] = &[
    ServiceSpec {
        name: "Доставка вантажу по місту",
        code: "49.41",
        price: 1_800,
        cost: 0,
    },
    ServiceSpec {
        name: "Доставка вантажу по області",
        code: "49.41",
        price: 4_200,
        cost: 0,
    },
    ServiceSpec {
        name: "Палетування і маркування вантажу",
        code: "52.29",
        price: 650,
        cost: 0,
    },
    ServiceSpec {
        name: "Оренда складського приміщення",
        code: "68.20",
        price: 0,
        cost: 85_000,
    },
    ServiceSpec {
        name: "Перевезення вантажів автотранспортом",
        code: "49.41",
        price: 0,
        cost: 6_500,
    },
    ServiceSpec {
        name: "Охорона складу",
        code: "80.10",
        price: 0,
        cost: 24_000,
    },
    ServiceSpec {
        name: "Прибирання приміщень",
        code: "81.21",
        price: 0,
        cost: 9_500,
    },
    ServiceSpec {
        name: "Послуги зв'язку та інтернету",
        code: "61.10",
        price: 0,
        cost: 3_200,
    },
    ServiceSpec {
        name: "Вивезення відходів",
        code: "38.11",
        price: 0,
        cost: 2_800,
    },
    ServiceSpec {
        name: "Ремонт навантажувачів",
        code: "33.12",
        price: 0,
        cost: 7_400,
    },
    ServiceSpec {
        name: "Рекламні послуги в інтернеті",
        code: "73.11",
        price: 0,
        cost: 18_000,
    },
    ServiceSpec {
        name: "Юридичні консультації",
        code: "69.10",
        price: 0,
        cost: 12_000,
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

/// The wholesaler's divisions and their people at the start.
pub const DIVISIONS: &[DivisionSpec] = &[
    DivisionSpec {
        name: "Відділ оптових продажів",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "manager",
                "Менеджер",
                "1475.4",
                3,
                (24_000, 32_000),
                "93",
                500,
            ),
            pos(
                "sales_agent",
                "Торговельний агент",
                "3422",
                8,
                (17_000, 26_000),
                "93",
                450,
            ),
        ],
    },
    DivisionSpec {
        name: "Логістика",
        kind: DivisionKind::Sales,
        positions: &[
            pos(
                "logistician",
                "Логіст",
                "3422",
                2,
                (19_000, 24_000),
                "93",
                400,
            ),
            pos(
                "driver",
                "Водій автотранспортних засобів",
                "8322",
                5,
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
                3,
                (15_000, 18_000),
                "93",
                350,
            ),
            pos("loader", "Вантажник", "9333", 6, (11_000, 13_500), "93", 0),
            pos(
                "forklift_operator",
                "Водій навантажувача",
                "8334",
                2,
                (14_000, 17_000),
                "93",
                0,
            ),
        ],
    },
    DivisionSpec {
        name: "Фінансовий відділ",
        kind: DivisionKind::Admin,
        positions: &[
            pos(
                "accountant",
                "Бухгалтер",
                "3433",
                2,
                (19_000, 25_000),
                "92",
                900,
            ),
            pos(
                "economist",
                "Економіст",
                "2441.2",
                1,
                (21_000, 26_000),
                "92",
                700,
            ),
        ],
    },
];

/// The profile of the wholesaler.
pub const PROFILE: Profile = Profile {
    template: DEMO_TRADE,
    customers: &[
        (CustomerKind::VatPayer, 210),
        (CustomerKind::Fop, 60),
        (CustomerKind::NonPayer, 30),
    ],
    suppliers: &[
        (SupplierKind::Goods, 48),
        (SupplierKind::Services, 12),
        (SupplierKind::Nonresident, 4),
    ],
    items: 260,
    groups: GROUPS,
    services: SERVICES,
    warehouses: &["Склад «Лівобережний»", "Склад «Окружний»"],
    divisions: DIVISIONS,
    currencies: &["USD"],
    customer_terms: &[7, 10, 14, 14, 21, 30],
    supplier_terms: &[10, 14, 21, 30, 45],
    money: 6_000_000,
    debtors: 250,
    creditors: 300,
    debt: (8_000, 240_000),
    stock_packs: (20, 80),
    vat_rate: engine::vat::VatRate::Twenty,
};

/// The size of the wholesaler in a volume mode (see the module documentation).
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
            DEMO_TRADE,
            35,
            "Обсяг: контрагенти, номенклатура, склади, підрозділи, працівники, другий рахунок",
            master,
        )
        .volume(),
    );
}

fn master(demo: &mut Demo<'_, '_>) -> Result<()> {
    super::seed(demo, &PROFILE, &Org { vat_payer: true })
}
