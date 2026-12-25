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

use super::{DivisionSpec, Group, Org, PositionSpec, Profile, ServiceSpec, Size, Variant, p};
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
        suffix: "у пакетах по 1 кг",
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

/// The packs of what a group of bottles sells by weight (the sauces, the dry milk).
const JARS: &[Variant] = &[
    Variant {
        suffix: "0,5 кг",
        unit: "pcs",
        pack: 12,
        factor: 1000,
    },
    Variant {
        suffix: "1 кг",
        unit: "pcs",
        pack: 6,
        factor: 1900,
    },
];

/// The groups of goods of a grocery wholesaler (the coffee, tea and spices last: the importers
/// take the groups from the end).
pub const GROUPS: &[Group] = &[
    Group {
        name: "Цукор і борошно",
        kind: ItemKind::Goods,
        margin: 120,
        products: &[
            p("Цукор білий кристалічний", 2_900, "1701991000"),
            p("Цукор тростинний", 7_800, "1701149000"),
            p("Цукрова пудра", 5_400, "1701991000"),
            p("Борошно пшеничне вищого ґатунку", 2_300, "1101001500"),
            p("Борошно пшеничне першого ґатунку", 2_000, "1101001500"),
            p("Борошно житнє обдирне", 2_400, "1102907000"),
            p("Борошно кукурудзяне", 3_900, "1102209000"),
            p("Борошно цільнозернове", 3_600, "1101001500"),
            p("Крохмаль картопляний", 5_200, "1108130000"),
            p("Борошно гречане", 6_100, "1102909000"),
        ],
        variants: PACKED,
    },
    Group {
        name: "Крупи",
        kind: ItemKind::Goods,
        margin: 150,
        products: &[
            p("Крупа гречана ядриця", 4_800, "1104291700"),
            p("Рис довгозернистий", 5_600, "1006309800"),
            p("Рис круглозернистий", 4_900, "1006309200"),
            p("Крупа пшенична", 2_200, "1103119000"),
            p("Крупа ячна", 2_000, "1103192000"),
            p("Крупа перлова", 2_100, "1104290500"),
            p("Пшоно", 2_600, "1104291700"),
            p("Пластівці вівсяні", 3_300, "1104129000"),
            p("Крупа манна", 2_700, "1103119000"),
            p("Горох колотий", 2_500, "0713109000"),
        ],
        variants: PACKED,
    },
    Group {
        name: "Макаронні вироби",
        kind: ItemKind::Goods,
        margin: 170,
        products: &[
            p("Макарони ріжки", 3_100, "1902199000"),
            p("Макарони спіральки", 3_300, "1902199000"),
            p("Спагеті", 3_600, "1902199000"),
            p("Вермішель тонка", 2_900, "1902199000"),
            p("Локшина яєчна", 4_400, "1902110000"),
            p("Макарони пір'я", 3_400, "1902199000"),
            p("Макарони мушлі", 3_500, "1902199000"),
            p("Макарони з твердих сортів пшениці", 5_200, "1902191000"),
            p("Локшина гречана", 7_900, "1902199000"),
            p("Лазанья листова", 9_800, "1902199000"),
        ],
        variants: PACKED,
    },
    Group {
        name: "Олія і соуси",
        kind: ItemKind::Goods,
        margin: 140,
        products: &[
            p("Олія соняшникова рафінована", 6_200, "1512199010"),
            p("Олія соняшникова нерафінована", 6_600, "1512119100"),
            p("Олія оливкова", 31_000, "1509900000"),
            p("Олія кукурудзяна", 8_900, "1515299000"),
            p("Кетчуп томатний", 4_700, "2103200000").packs(JARS),
            p("Майонез класичний", 5_100, "2103909000").packs(JARS),
            p("Гірчиця столова", 3_200, "2103309000").packs(JARS),
            p("Соус соєвий", 6_800, "2103100000"),
            p("Оцет яблучний", 2_900, "2209009100"),
            p("Паста томатна", 4_200, "2002903900").packs(JARS),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Консерви",
        kind: ItemKind::Goods,
        margin: 180,
        products: &[
            p("Горошок зелений консервований", 3_300, "2005400000"),
            p("Кукурудза цукрова консервована", 3_600, "2005800000"),
            p("Квасоля біла в томатному соусі", 3_900, "2005510000"),
            p("Огірки мариновані", 5_400, "2001100000"),
            p("Томати мариновані", 5_200, "2001909700"),
            p("Ікра кабачкова", 3_800, "2005998000"),
            p("Скумбрія в олії", 7_200, "1604151910"),
            p("Сардина атлантична в олії", 6_500, "1604131900"),
            p("Тушонка яловича", 11_800, "1602509500"),
            p("Персики в сиропі", 8_400, "2008707100"),
        ],
        variants: PIECES,
    },
    Group {
        name: "Кондитерські вироби",
        kind: ItemKind::Goods,
        margin: 220,
        products: &[
            p("Печиво вівсяне", 6_400, "1905319900"),
            p("Печиво здобне", 5_900, "1905319900"),
            p("Крекер солоний", 4_800, "1905904500"),
            p("Вафлі з горіховою начинкою", 7_100, "1905329900"),
            p("Пряники медові", 6_600, "1905203000"),
            p("Цукерки желейні", 11_200, "1704906500"),
            p("Цукерки шоколадні асорті", 23_000, "1806901900"),
            p("Шоколад молочний", 19_500, "1806329000"),
            p("Шоколад чорний", 21_000, "1806329000"),
            p("Зефір ванільний", 9_800, "1704909900"),
        ],
        variants: PIECES,
    },
    Group {
        name: "Снеки",
        kind: ItemKind::Goods,
        margin: 250,
        products: &[
            p("Чипси картопляні з сіллю", 5_200, "2005202000"),
            p("Сухарики житні", 2_400, "1905409000"),
            p("Арахіс смажений солоний", 6_700, "2008119600"),
            p("Насіння соняшнику смажене", 3_800, "2008199900"),
            p("Попкорн солоний", 3_100, "1904101000"),
            p("Кукурудзяні палички", 2_600, "1904101000"),
            p("Горіхи волоські очищені", 29_000, "0802320000"),
            p("Фісташки смажені", 46_000, "2008199300"),
            p("Батончик зерновий", 2_900, "1904209900"),
            p("Мигдаль смажений", 42_000, "2008199300"),
        ],
        variants: PIECES,
    },
    Group {
        name: "Безалкогольні напої",
        kind: ItemKind::Goods,
        margin: 200,
        products: &[
            p("Вода мінеральна газована", 1_400, "2201101900"),
            p("Вода мінеральна негазована", 1_300, "2201101100"),
            p("Вода питна дитяча", 1_600, "2201900000"),
            p("Напій лимонад", 2_400, "2202100000"),
            p("Напій зі смаком груші", 2_400, "2202100000"),
            p("Квас хлібний", 2_700, "2202991900"),
            p("Напій холодний чай лимонний", 3_100, "2202100000"),
            p("Напій енергетичний", 3_600, "2202100000"),
            p("Вода з лимоном", 1_900, "2202100000"),
            p("Напій тонік", 2_800, "2202100000"),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Соки і нектари",
        kind: ItemKind::Goods,
        margin: 190,
        products: &[
            p("Сік яблучний", 3_800, "2009719900"),
            p("Сік апельсиновий", 5_200, "2009120090"),
            p("Сік томатний", 3_900, "2009509000"),
            p("Сік мультифруктовий", 4_600, "2009909890"),
            p("Нектар персиковий", 4_100, "2202991900"),
            p("Нектар вишневий", 4_300, "2202991900"),
            p("Сік виноградний", 4_900, "2009611000"),
            p("Сік грейпфрутовий", 5_600, "2009210090"),
            p("Нектар абрикосовий", 4_200, "2202991900"),
            p("Сік морквяний", 4_400, "2009899990"),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Молочна продукція тривалого зберігання",
        kind: ItemKind::Goods,
        margin: 130,
        products: &[
            p("Молоко ультрапастеризоване 2,5 %", 3_400, "0401201100"),
            p("Молоко ультрапастеризоване 3,2 %", 3_700, "0401209100"),
            p("Молоко згущене з цукром", 5_900, "0402991000").packs(JARS),
            p("Молоко сухе знежирене", 16_000, "0402101100").packs(JARS),
            p("Вершки ультрапастеризовані 10 %", 6_800, "0401401000"),
            p("Сир плавлений", 4_900, "0406303100").packs(JARS),
            p("Какао-напій на молоці", 4_600, "2202999500"),
            p("Молоко ультрапастеризоване 1 %", 3_100, "0401101000"),
            p("Вершки сухі", 18_500, "0402219100").packs(JARS),
            p("Молоко рисове", 6_900, "2202991500"),
        ],
        variants: BOTTLES,
    },
    Group {
        name: "Бакалія",
        kind: ItemKind::Goods,
        margin: 160,
        products: &[
            p("Сіль кухонна йодована", 900, "2501009100"),
            p("Сіль морська", 2_600, "2501009100"),
            p("Сода харчова", 2_200, "2836300000"),
            p("Дріжджі сухі", 9_900, "2102103100"),
            p("Розпушувач тіста", 7_600, "2102300000"),
            p("Желатин харчовий", 16_000, "3503001000"),
            p("Мед натуральний квітковий", 21_000, "0409000000"),
            p("Варення полуничне", 9_200, "2007993300"),
            p("Джем абрикосовий", 8_700, "2007993900"),
            p("Ванільний цукор", 11_000, "1701910000"),
        ],
        variants: PACKED,
    },
    Group {
        name: "Спеції",
        kind: ItemKind::Goods,
        margin: 280,
        products: &[
            p("Перець чорний мелений", 32_000, "0904120000"),
            p("Паприка мелена", 24_000, "0904220000"),
            p("Лавровий лист", 28_000, "0910995000"),
            p("Куркума мелена", 26_000, "0910300000"),
            p("Кориця мелена", 35_000, "0906200000"),
            p("Приправа до плову", 19_000, "0910919000"),
            p("Приправа універсальна", 15_000, "2103909000"),
            p("Гвоздика ціла", 52_000, "0907100000"),
            p("Перець духмяний горошком", 38_000, "0904219000"),
            p("Імбир мелений", 30_000, "0910120000"),
        ],
        variants: BULK,
    },
    Group {
        name: "Чай",
        kind: ItemKind::Goods,
        margin: 260,
        products: &[
            p("Чай чорний цейлонський", 27_000, "0902300090").bulk("0902400010"),
            p("Чай чорний індійський гранульований", 19_000, "0902300090").bulk("0902400010"),
            p("Чай зелений китайський", 31_000, "0902100090").bulk("0902200010"),
            p("Чай трав'яний м'ятний", 22_000, "1211908690"),
            p("Чай фруктовий", 24_000, "2106909200"),
            p("Чай чорний з бергамотом", 29_000, "0902300090").bulk("0902400010"),
            p("Чай зелений з жасмином", 33_000, "0902100090").bulk("0902200010"),
            p("Чай улун", 46_000, "0902300090").bulk("0902400010"),
            p("Чай каркаде", 21_000, "1211908690"),
            p("Чай ройбуш", 34_000, "1212999500"),
        ],
        variants: BULK,
    },
    Group {
        name: "Кава",
        kind: ItemKind::Goods,
        margin: 240,
        products: &[
            p("Кава в зернах арабіка", 52_000, "0901210000"),
            p("Кава в зернах робуста", 38_000, "0901210000"),
            p("Кава мелена арабіка", 49_000, "0901210000"),
            p("Кава мелена еспресо", 45_000, "0901210000"),
            p("Кава розчинна сублімована", 78_000, "2101110090").bulk("2101110010"),
            p("Кава в зернах без кофеїну", 61_000, "0901220000"),
            p("Кава мелена для турки", 43_000, "0901210000"),
            p("Кава в зернах суміш", 41_000, "0901210000"),
            p("Цикорій розчинний", 26_000, "2101309100"),
            p("Кавовий напій 3 в 1", 21_000, "2101129200"),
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
