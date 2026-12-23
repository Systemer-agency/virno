//! The chart of accounts of Наказ Мінфіну №291 (the synthetic accounts of classes 0–9 and the
//! commonly used sub-accounts) plus the auxiliary account `00` for entering opening balances. This
//! one description both seeds the database ([`CHART_291`]) and generates the typed account
//! constants (`acc::SUPPLIERS` — 631), so a number that is not an account of the chart does not
//! compile.
//!
//! Row format: `NAME = code, name, kind, flags, (analytics);`.
//! * `kind`: `A` — active, `P` — passive, `AP` — active-passive.
//! * `flags`: `q` — quantitative, `c` — currency, `o` — off-balance.
//! * analytics: the subconto kinds (≤ 3) in order: a marker for a required kind (`Counterparty`),
//!   `Option<…>` for an optional one ([`super::subconto`]).
//!
//! The parent of an account is its longest proper prefix present in the chart (`361` → `36`).
//!
//! The names match Інструкція № 291 (z0893-99) word for word.
//! `engine/crates/engine/data/chart-291.yaml` holds the table of the Instruction's names with the
//! date it was read, and the golden test `terms::` compares every row with it. A name that differs
//! on purpose (363 and 633 spell out «ПФГ») has an entry in the dictionary of terms that names the
//! account; an account the Instruction does not have (00, 89, 899, 981) is listed in the table with
//! its reason.

pub use super::account::{AnyAccount, ChartAccount, Side, entry};
pub use super::sets::{
    ALL as ALL_SETS, AccountSet, CASH_AND_BANK, DEPRECIABLE_ASSETS, EXPENSES_BY_ELEMENT,
    FINANCIAL_OPERATIONS, FUNCTION_EXPENSES, MONEY, OTHER_ACTIVITIES,
    SETTLEMENTS_WITH_COUNTERPARTIES, VAT_LIABILITY_AND_CREDIT,
};
pub use super::subconto::{
    Analytics, BankAccount, CashDesk, CashFlowItem, Contract, Counterparty, Deferral, Division,
    Employee, EquityMovement, ExpenseItem, FixedAsset, IncomeItem, Item, Position, ReceivableItem,
    Tax, Term, VatBalanceKind, Warehouse,
};

use crate::platform::ledger::accounts::AccountKind;

/// A row of the description: `(code, name, kind, flags, subconto kinds)`.
pub(crate) type ChartRow = (
    &'static str,
    &'static str,
    AccountKind,
    &'static str,
    &'static [&'static str],
);

/// The kind of an account of the description: `A`, `P`, `AP`; any other letter does not compile.
macro_rules! kind {
    (A) => {
        AccountKind::Active
    };
    (P) => {
        AccountKind::Passive
    };
    (AP) => {
        AccountKind::ActivePassive
    };
}

/// Generates the account constants and the chart rows from one description.
macro_rules! chart {
    ($($name:ident = $code:literal, $label:literal, $kind:ident, $flags:literal, ($($k:ty),* $(,)?);)*) => {
        $(
            #[doc = concat!("Рахунок ", $code, " «", $label, "».")]
            pub const $name: ChartAccount<($($k,)*)> = ChartAccount::of($code);
        )*

        /// The rows of the chart, in the order of the description.
        pub(crate) const CHART_291: &[ChartRow] = &[
            $(($code, $label, kind!($kind), $flags, <($($k,)*) as Analytics>::KINDS),)*
        ];

        /// The required positions of the analytics of every constant (`chart::tests`).
        #[cfg(test)]
        pub(crate) const REQUIRED: &[(&str, &[bool])] = &[
            $(($code, <($($k,)*) as Analytics>::REQUIRED),)*
        ];
    };
}

chart! {
    // Auxiliary
    OPENING_BALANCES = "00", "Допоміжний рахунок (введення залишків)", AP, "", ();
    // Class 0 — off-balance accounts
    LEASED_ASSETS = "01", "Орендовані необоротні активи", A, "o", (Option<Counterparty>,);
    ASSETS_IN_CUSTODY = "02", "Активи на відповідальному зберіганні", A, "o", ();
    EQUIPMENT_FOR_INSTALLATION = "021",
        "Устаткування, прийняте для монтажу",
        A, "oq", (Option<Item>,);
    // 022 and 024: the item, its owner (the counterparty) and the contract under which the goods
    // were taken. The contract is the third kind (for the side of the agent and of the processor,
    // which comes after the launch). An account with entries keeps its kinds
    // (`engine.chart_attributes_frozen`), so the kind is in the chart before the launch and the
    // documents fill it after. Інструкція № 291, рах. 02: the values are kept «за цінами, що
    // передбачені в договорах»; 024 by the kinds of the goods and the principals (unverified: the
    // contract as a kind of analytics is the enterprise's choice, not a word of the Instruction).
    MATERIALS_FOR_PROCESSING = "022",
        "Матеріали, прийняті для переробки",
        A, "oq", (Option<Item>, Option<Counterparty>, Option<Contract>);
    VALUABLES_IN_CUSTODY = "023",
        "Матеріальні цінності на відповідальному зберіганні",
        A, "oq", (Option<Item>, Option<Counterparty>);
    GOODS_ON_CONSIGNMENT_RECEIVED = "024",
        "Товари, прийняті на комісію",
        A, "oq", (Option<Item>, Option<Counterparty>, Option<Contract>);
    PROPERTY_IN_TRUST = "025", "Матеріальні цінності довірителя", A, "o", (Option<Counterparty>,);
    CONTRACT_COMMITMENTS = "03",
        "Контрактні зобов'язання",
        A, "o", (Option<Counterparty>, Option<Contract>);
    CONTINGENCIES = "04", "Непередбачені активи й зобов'язання", A, "o", ();
    CONTINGENT_ASSETS = "041", "Непередбачені активи", A, "o", (Option<Counterparty>,);
    CONTINGENT_LIABILITIES = "042", "Непередбачені зобов'язання", A, "o", (Option<Counterparty>,);
    GUARANTEES_GIVEN = "05", "Гарантії та забезпечення надані", A, "o", (Option<Counterparty>,);
    GUARANTEES_RECEIVED = "06",
        "Гарантії та забезпечення отримані",
        A, "o", (Option<Counterparty>,);
    WRITTEN_OFF_ASSETS = "07", "Списані активи", A, "o", ();
    WRITTEN_OFF_RECEIVABLES = "071",
        "Списана дебіторська заборгованість",
        A, "o", (Option<Counterparty>,);
    UNCOMPENSATED_SHORTAGES = "072",
        "Невідшкодовані нестачі і втрати від псування цінностей",
        A, "o", ();
    STRICT_ACCOUNTING_FORMS = "08", "Бланки суворого обліку", A, "oq", ();
    DEPRECIATION_CHARGES = "09", "Амортизаційні відрахування", A, "o", ();
    // Class 1 — non-current assets
    FIXED_ASSETS = "10", "Основні засоби", A, "", (Option<FixedAsset>,);
    INVESTMENT_PROPERTY = "100", "Інвестиційна нерухомість", A, "", (Option<FixedAsset>,);
    LAND = "101", "Земельні ділянки", A, "", (Option<FixedAsset>,);
    LAND_IMPROVEMENTS = "102",
        "Капітальні витрати на поліпшення земель",
        A, "", (Option<FixedAsset>,);
    BUILDINGS = "103", "Будинки та споруди", A, "", (Option<FixedAsset>,);
    MACHINERY = "104", "Машини та обладнання", A, "", (Option<FixedAsset>,);
    VEHICLES = "105", "Транспортні засоби", A, "", (Option<FixedAsset>,);
    TOOLS_AND_INVENTORY = "106", "Інструменти, прилади та інвентар", A, "", (Option<FixedAsset>,);
    ANIMALS = "107", "Тварини", A, "", (Option<FixedAsset>,);
    PERENNIAL_PLANTINGS = "108",
        "Багаторічні насадження та плодоносні рослини",
        A, "", (Option<FixedAsset>,);
    OTHER_FIXED_ASSETS = "109", "Інші основні засоби", A, "", (Option<FixedAsset>,);
    OTHER_TANGIBLE_ASSETS = "11",
        "Інші необоротні матеріальні активи",
        A, "", (Option<FixedAsset>,);
    LIBRARY_FUNDS = "111", "Бібліотечні фонди", A, "", (Option<FixedAsset>,);
    LOW_VALUE_TANGIBLE_ASSETS = "112",
        "Малоцінні необоротні матеріальні активи",
        A, "", (Option<FixedAsset>,);
    TEMPORARY_STRUCTURES = "113", "Тимчасові (нетитульні) споруди", A, "", (Option<FixedAsset>,);
    NATURAL_RESOURCES = "114", "Природні ресурси", A, "", (Option<FixedAsset>,);
    RETURNABLE_CONTAINERS = "115", "Інвентарна тара", A, "", (Option<FixedAsset>,);
    RENTAL_ITEMS = "116", "Предмети прокату", A, "", (Option<FixedAsset>,);
    OTHER_TANGIBLE_NONCURRENT_ASSETS = "117",
        "Інші необоротні матеріальні активи",
        A, "", (Option<FixedAsset>,);
    INTANGIBLE_ASSETS = "12", "Нематеріальні активи", A, "", (Option<FixedAsset>,);
    NATURAL_RESOURCE_RIGHTS = "121",
        "Права користування природними ресурсами",
        A, "", (Option<FixedAsset>,);
    PROPERTY_USE_RIGHTS = "122", "Права користування майном", A, "", (Option<FixedAsset>,);
    TRADEMARK_RIGHTS = "123", "Права на комерційні позначення", A, "", (Option<FixedAsset>,);
    INDUSTRIAL_PROPERTY_RIGHTS = "124",
        "Права на об'єкти промислової власності",
        A, "", (Option<FixedAsset>,);
    COPYRIGHTS = "125", "Авторське право та суміжні з ним права", A, "", (Option<FixedAsset>,);
    OTHER_INTANGIBLE_ASSETS = "127", "Інші нематеріальні активи", A, "", (Option<FixedAsset>,);
    DEPRECIATION = "13", "Знос (амортизація) необоротних активів", P, "", (Option<FixedAsset>,);
    FIXED_ASSET_DEPRECIATION = "131", "Знос основних засобів", P, "", (Option<FixedAsset>,);
    OTHER_TANGIBLE_ASSET_DEPRECIATION = "132",
        "Знос інших необоротних матеріальних активів",
        P, "", (Option<FixedAsset>,);
    INTANGIBLE_ASSET_AMORTIZATION = "133",
        "Накопичена амортизація нематеріальних активів",
        P, "", (Option<FixedAsset>,);
    BIOLOGICAL_ASSET_DEPRECIATION = "134",
        "Накопичена амортизація довгострокових біологічних активів",
        P, "", (Option<FixedAsset>,);
    INVESTMENT_PROPERTY_DEPRECIATION = "135",
        "Знос інвестиційної нерухомості",
        P, "", (Option<FixedAsset>,);
    LONG_TERM_INVESTMENTS = "14",
        "Довгострокові фінансові інвестиції",
        A, "", (Option<Counterparty>,);
    EQUITY_METHOD_INVESTMENTS = "141",
        "Інвестиції пов'язаним сторонам за методом обліку участі в капіталі",
        A, "", (Option<Counterparty>,);
    OTHER_RELATED_INVESTMENTS = "142",
        "Інші інвестиції пов'язаним сторонам",
        A, "", (Option<Counterparty>,);
    UNRELATED_INVESTMENTS = "143",
        "Інвестиції непов'язаним сторонам",
        A, "", (Option<Counterparty>,);
    CAPITAL_INVESTMENTS = "15", "Капітальні інвестиції", A, "", (Option<FixedAsset>,);
    CAPITAL_CONSTRUCTION = "151", "Капітальне будівництво", A, "", (Option<FixedAsset>,);
    FIXED_ASSET_ACQUISITION = "152",
        "Придбання (виготовлення) основних засобів",
        A, "", (Option<FixedAsset>,);
    OTHER_TANGIBLE_ASSET_ACQUISITION = "153",
        "Придбання (виготовлення) інших необоротних матеріальних активів",
        A, "", (Option<FixedAsset>,);
    INTANGIBLE_ASSET_ACQUISITION = "154",
        "Придбання (створення) нематеріальних активів",
        A, "", (Option<FixedAsset>,);
    BIOLOGICAL_ASSET_ACQUISITION = "155",
        "Придбання (вирощування) довгострокових біологічних активів",
        A, "", (Option<FixedAsset>,);
    LONG_TERM_BIOLOGICAL_ASSETS = "16", "Довгострокові біологічні активи", A, "", ();
    PLANT_BIOLOGICAL_ASSETS_AT_FAIR_VALUE = "161",
        "Довгострокові біологічні активи рослинництва, які оцінені за справедливою вартістю",
        A, "", ();
    PLANT_BIOLOGICAL_ASSETS_AT_COST = "162",
        "Довгострокові біологічні активи рослинництва, які оцінені за первісною вартістю",
        A, "", ();
    ANIMAL_BIOLOGICAL_ASSETS_AT_FAIR_VALUE = "163",
        "Довгострокові біологічні активи тваринництва, які оцінені за справедливою вартістю",
        A, "", ();
    ANIMAL_BIOLOGICAL_ASSETS_AT_COST = "164",
        "Довгострокові біологічні активи тваринництва, які оцінені за первісною вартістю",
        A, "", ();
    DEFERRED_TAX_ASSETS = "17", "Відстрочені податкові активи", A, "", ();
    LONG_TERM_RECEIVABLES = "18",
        "Довгострокова дебіторська заборгованість та інші необоротні активи",
        A, "", (Option<Counterparty>,);
    FINANCE_LEASE_RECEIVABLES = "181",
        "Заборгованість за майно, що передано у фінансову оренду",
        A, "", (Option<Counterparty>,);
    LONG_TERM_BILLS_RECEIVED = "182",
        "Довгострокові векселі одержані",
        A, "", (Option<Counterparty>,);
    OTHER_LONG_TERM_RECEIVABLES = "183",
        "Інша дебіторська заборгованість",
        A, "", (Option<Counterparty>,);
    OTHER_NONCURRENT_ASSETS = "184", "Інші необоротні активи", A, "", ();
    GOODWILL = "19", "Гудвіл", A, "", ();
    GOODWILL_ON_ACQUISITION = "191", "Гудвіл при придбанні", A, "", ();
    GOODWILL_ON_PRIVATIZATION = "193", "Гудвіл при приватизації (корпоратизації)", A, "", ();
    // Class 2 — inventories
    MATERIALS = "20", "Виробничі запаси", A, "q", (Item, Warehouse);
    RAW_MATERIALS = "201", "Сировина й матеріали", A, "q", (Item, Warehouse);
    PURCHASED_COMPONENTS = "202",
        "Купівельні напівфабрикати та комплектуючі вироби",
        A, "q", (Item, Warehouse);
    FUEL = "203", "Паливо", A, "q", (Item, Warehouse);
    PACKAGING = "204", "Тара й тарні матеріали", A, "q", (Item, Warehouse);
    CONSTRUCTION_MATERIALS = "205", "Будівельні матеріали", A, "q", (Item, Warehouse);
    MATERIALS_IN_PROCESSING = "206",
        "Матеріали, передані в переробку",
        A, "q", (Option<Item>, Option<Counterparty>);
    SPARE_PARTS = "207", "Запасні частини", A, "q", (Item, Warehouse);
    AGRICULTURAL_MATERIALS = "208",
        "Матеріали сільськогосподарського призначення",
        A, "q", (Item, Warehouse);
    OTHER_MATERIALS = "209", "Інші матеріали", A, "q", (Item, Warehouse);
    CURRENT_BIOLOGICAL_ASSETS = "21", "Поточні біологічні активи", A, "q", (Option<Item>,);
    CURRENT_PLANT_BIOLOGICAL_ASSETS_AT_FAIR_VALUE = "211",
        "Поточні біологічні активи рослинництва, які оцінені за справедливою вартістю",
        A, "q", (Option<Item>,);
    CURRENT_ANIMAL_BIOLOGICAL_ASSETS_AT_FAIR_VALUE = "212",
        "Поточні біологічні активи тваринництва, які оцінені за справедливою вартістю",
        A, "q", (Option<Item>,);
    CURRENT_ANIMAL_BIOLOGICAL_ASSETS_AT_COST = "213",
        "Поточні біологічні активи тваринництва, які оцінені за первісною вартістю",
        A, "q", (Option<Item>,);
    LOW_VALUE_ITEMS = "22", "Малоцінні та швидкозношувані предмети", A, "q", (Item, Warehouse);
    PRODUCTION = "23", "Виробництво", A, "", (Option<ExpenseItem>, Option<Division>, Option<Item>);
    PRODUCTION_DEFECTS = "24", "Брак у виробництві", A, "", (Option<Division>, Option<Item>);
    SEMI_FINISHED_PRODUCTS = "25", "Напівфабрикати", A, "q", (Item, Warehouse);
    FINISHED_GOODS = "26", "Готова продукція", A, "q", (Item, Warehouse);
    AGRICULTURAL_PRODUCTS = "27",
        "Продукція сільськогосподарського виробництва",
        A, "q", (Item, Warehouse);
    GOODS = "28", "Товари", A, "q", (Item, Warehouse);
    GOODS_IN_WAREHOUSE = "281", "Товари на складі", A, "q", (Item, Warehouse);
    GOODS_IN_RETAIL = "282", "Товари в торгівлі", A, "q", (Option<Item>, Option<Warehouse>);
    GOODS_ON_COMMISSION = "283", "Товари на комісії", A, "q", (Option<Item>, Option<Counterparty>);
    PACKAGING_UNDER_GOODS = "284", "Тара під товарами", A, "q", (Item, Warehouse);
    TRADE_MARKUP = "285", "Торгова націнка", P, "", (Option<Warehouse>, Option<Item>);
    ASSETS_HELD_FOR_SALE = "286",
        "Необоротні активи та групи вибуття, утримувані для продажу",
        A, "", (Option<FixedAsset>,);
    // Class 3 — cash, receivables
    CASH = "30", "Готівка", A, "", (CashDesk, Option<CashFlowItem>);
    CASH_UAH = "301", "Готівка в національній валюті", A, "", (CashDesk, Option<CashFlowItem>);
    CASH_FOREIGN = "302", "Готівка в іноземній валюті", A, "c", (CashDesk, Option<CashFlowItem>);
    // 308, 309 — Інструкція № 291 рах. 30 (доповнено наказом Мінфіну від 10.01.2024 № 10, чинний
    // з 23.02.2024): готівка за операціями, проведеними із застосуванням РРО
    CASH_UAH_RRO = "308",
        "Готівка в національній валюті за операціями, проведеними із застосуванням РРО",
        A, "", (CashDesk, Option<CashFlowItem>);
    CASH_FOREIGN_RRO = "309",
        "Готівка в іноземній валюті за операціями, проведеними із застосуванням РРО",
        A, "c", (CashDesk, Option<CashFlowItem>);
    BANK_ACCOUNTS = "31", "Рахунки в банках", A, "", (BankAccount, Option<CashFlowItem>);
    BANK_UAH = "311",
        "Поточні рахунки в національній валюті",
        A, "", (BankAccount, Option<CashFlowItem>);
    BANK_FOREIGN = "312",
        "Поточні рахунки в іноземній валюті",
        A, "c", (BankAccount, Option<CashFlowItem>);
    OTHER_BANK_UAH = "313",
        "Інші рахунки в банку в національній валюті",
        A, "", (BankAccount, Option<CashFlowItem>);
    OTHER_BANK_FOREIGN = "314",
        "Інші рахунки в банку в іноземній валюті",
        A, "c", (BankAccount, Option<CashFlowItem>);
    SPECIAL_BANK_UAH = "315",
        "Спеціальні рахунки в національній валюті",
        A, "", (BankAccount, Option<CashFlowItem>);
    SPECIAL_BANK_FOREIGN = "316",
        "Спеціальні рахунки в іноземній валюті",
        A, "c", (BankAccount, Option<CashFlowItem>);
    OTHER_FUNDS = "33", "Інші кошти", A, "", ();
    MONETARY_DOCUMENTS_UAH = "331", "Грошові документи в національній валюті", A, "", ();
    MONETARY_DOCUMENTS_FOREIGN = "332", "Грошові документи в іноземній валюті", A, "c", ();
    CASH_IN_TRANSIT_UAH = "333",
        "Грошові кошти в дорозі в національній валюті",
        A, "", (Option<CashFlowItem>,);
    CASH_IN_TRANSIT_FOREIGN = "334",
        "Грошові кошти в дорозі в іноземній валюті",
        A, "c", (Option<CashFlowItem>,);
    ELECTRONIC_MONEY_UAH = "335",
        "Електронні гроші, номіновані в національній валюті",
        A, "", (Option<CashFlowItem>,);
    SHORT_TERM_BILLS_RECEIVED = "34",
        "Короткострокові векселі одержані",
        A, "", (Option<Counterparty>,);
    SHORT_TERM_BILLS_RECEIVED_UAH = "341",
        "Короткострокові векселі, одержані в національній валюті",
        A, "", (Option<Counterparty>,);
    SHORT_TERM_BILLS_RECEIVED_FOREIGN = "342",
        "Короткострокові векселі, одержані в іноземній валюті",
        A, "c", (Option<Counterparty>,);
    CURRENT_INVESTMENTS = "35", "Поточні фінансові інвестиції", A, "", ();
    CASH_EQUIVALENTS = "351", "Еквіваленти грошових коштів", A, "", (Option<CashFlowItem>,);
    OTHER_CURRENT_INVESTMENTS = "352", "Інші поточні фінансові інвестиції", A, "", ();
    CUSTOMERS = "36",
        "Розрахунки з покупцями та замовниками",
        AP, "", (Counterparty, Option<Contract>);
    // currency: the sub-account is chosen by the counterparty, not the currency, so a domestic
    // customer under a contract in a currency is here, kept in hryvnias and at the same time in the
    // currency (Інструкція № 291, вступ до класу 3): a monetary item revalued at the balance date
    // (НП(С)БО 21 п. 7 «а», 8).
    DOMESTIC_CUSTOMERS = "361",
        "Розрахунки з вітчизняними покупцями",
        AP, "c", (Counterparty, Option<Contract>);
    FOREIGN_CUSTOMERS = "362",
        "Розрахунки з іноземними покупцями",
        AP, "c", (Counterparty, Option<Contract>);
    CUSTOMERS_IN_GROUPS = "363",
        "Розрахунки з учасниками промислово-фінансових груп",
        AP, "", (Counterparty, Option<Contract>);
    OTHER_DEBTORS_GROUP = "37", "Розрахунки з різними дебіторами", AP, "", ();
    ADVANCES_ISSUED = "371",
        "Розрахунки за виданими авансами",
        AP, "", (Counterparty, Option<Contract>);
    ACCOUNTABLE_PERSONS = "372", "Розрахунки з підзвітними особами", AP, "c", (Employee,);
    ACCRUED_INCOME = "373", "Розрахунки за нарахованими доходами", AP, "", (Counterparty,);
    CLAIMS = "374", "Розрахунки за претензіями", AP, "", (Counterparty,);
    DAMAGES_RECEIVABLE = "375",
        "Розрахунки за відшкодуванням завданих збитків",
        AP, "", (Counterparty,);
    // Інструкція № 291 рах. 37 (назва — у ред. наказу Мінфіну від 10.01.2024 № 10)
    LOANS_RECEIVABLE = "376", "Розрахунки за позиками та кредитами", AP, "", (Counterparty,);
    // currency: settlements with other debtors in a foreign currency (a lessor's operating lease in
    // a currency, a loan issued in a currency) are kept in hryvnias and at the same time in the
    // currency of the settlement (Інструкція № 291, вступ до класу 3). A debit balance is a
    // monetary item revalued at the balance date (НП(С)БО 21 п. 7 «а»); a credit balance is an
    // advance received, a non-monetary item that is not revalued (п. 6, 7 «б»; `fx::revaluation`).
    OTHER_DEBTORS = "377",
        "Розрахунки з іншими дебіторами",
        AP, "c", (Counterparty, Option<Contract>);
    STATE_FUNDS_RECEIVABLE = "378",
        "Розрахунки з державними цільовими фондами",
        AP, "", (Counterparty, Option<Contract>);
    // The reserve is kept by debtor and by the item of the receivable it reduces (Інструкція № 291
    // sets no analytics of 38; the enterprise does; the item gives the line of the balance: НП(С)БО
    // 10 п. 7, НП(С)БО 25 розд. II п. 2.9, 2.11). A debtor who is an employee (an accountable
    // person on 372) is the third analytics (the reserve «в аналітиці по конкретному боржнику»).
    DOUBTFUL_DEBTS_PROVISION = "38",
        "Резерв сумнівних боргів",
        P, "", (Option<Counterparty>, Option<ReceivableItem>, Option<Employee>);
    // 39 and 69: the object of the distribution in time, that is, the deferred expense or income
    // with its schedule. The kind is already in the chart; the card, the schedule and the closing
    // step come after the launch (`crate::accounting::deferrals`; НП(С)БО 16 п. 7, НП(С)БО 15
    // (unverified)).
    PREPAID_EXPENSES = "39",
        "Витрати майбутніх періодів",
        A, "", (Option<ExpenseItem>, Option<Deferral>);
    // Class 4 — equity and provisions
    REGISTERED_CAPITAL = "40",
        "Зареєстрований (пайовий) капітал",
        P, "", (Option<Counterparty>, Option<EquityMovement>);
    SHARE_CAPITAL = "401",
        "Статутний капітал",
        P, "", (Option<Counterparty>, Option<EquityMovement>);
    UNIT_CAPITAL = "402", "Пайовий капітал", P, "", (Option<Counterparty>, Option<EquityMovement>);
    OTHER_REGISTERED_CAPITAL = "403",
        "Інший зареєстрований капітал",
        P, "", (Option<Counterparty>, Option<EquityMovement>);
    UNREGISTERED_CAPITAL_CONTRIBUTIONS = "404",
        "Внески до незареєстрованого статутного капіталу",
        P, "", (Option<Counterparty>, Option<EquityMovement>);
    REVALUATION_CAPITAL = "41", "Капітал у дооцінках", P, "", (Option<EquityMovement>,);
    FIXED_ASSET_REVALUATION = "411",
        "Дооцінка (уцінка) основних засобів",
        P, "", (Option<EquityMovement>,);
    INTANGIBLE_ASSET_REVALUATION = "412",
        "Дооцінка (уцінка) нематеріальних активів",
        P, "", (Option<EquityMovement>,);
    FINANCIAL_INSTRUMENT_REVALUATION = "413",
        "Дооцінка (уцінка) фінансових інструментів",
        P, "", (Option<EquityMovement>,);
    OTHER_REVALUATION_CAPITAL = "414",
        "Інший капітал у дооцінках",
        P, "", (Option<EquityMovement>,);
    ADDITIONAL_CAPITAL = "42", "Додатковий капітал", P, "", (Option<EquityMovement>,);
    SHARE_PREMIUM = "421", "Емісійний дохід", P, "", (Option<EquityMovement>,);
    OTHER_CONTRIBUTED_CAPITAL = "422", "Інший вкладений капітал", P, "", (Option<EquityMovement>,);
    ACCUMULATED_EXCHANGE_DIFFERENCES = "423",
        "Накопичені курсові різниці",
        P, "", (Option<EquityMovement>,);
    DONATED_NONCURRENT_ASSETS = "424",
        "Безоплатно одержані необоротні активи",
        P, "", (Option<EquityMovement>,);
    OTHER_ADDITIONAL_CAPITAL = "425", "Інший додатковий капітал", P, "", (Option<EquityMovement>,);
    RESERVE_CAPITAL = "43", "Резервний капітал", P, "", (Option<EquityMovement>,);
    RETAINED_EARNINGS = "44",
        "Нерозподілені прибутки (непокриті збитки)",
        AP, "", (Option<EquityMovement>,);
    RETAINED_PROFIT = "441", "Прибуток нерозподілений", P, "", (Option<EquityMovement>,);
    UNCOVERED_LOSSES = "442", "Непокриті збитки", A, "", (Option<EquityMovement>,);
    PROFIT_USED = "443",
        "Прибуток, використаний у звітному періоді",
        A, "", (Option<EquityMovement>,);
    WITHDRAWN_CAPITAL = "45", "Вилучений капітал", A, "", (Option<EquityMovement>,);
    WITHDRAWN_SHARES = "451", "Вилучені акції", A, "", (Option<EquityMovement>,);
    WITHDRAWN_CONTRIBUTIONS = "452", "Вилучені вклади й паї", A, "", (Option<EquityMovement>,);
    OTHER_WITHDRAWN_CAPITAL = "453", "Інший вилучений капітал", A, "", (Option<EquityMovement>,);
    UNPAID_CAPITAL = "46",
        "Неоплачений капітал",
        A, "", (Option<Counterparty>, Option<EquityMovement>);
    PROVISIONS = "47", "Забезпечення майбутніх витрат і платежів", P, "", (Option<Term>,);
    // The part of the provision: the item «Заробітна плата» is the vacation pay, «Єдиний соціальний
    // внесок» the ESV on it (Інструкція № 291, субрах. 471: «забезпечення … оплати відпусток … та
    // обов'язкових відрахувань … на загальнообов'язкове державне соціальне страхування»). Every
    // entry of 471 the program makes names the part.
    VACATION_PROVISION = "471",
        "Забезпечення виплат відпусток",
        P, "", (Option<Term>, ExpenseItem);
    PENSION_PROVISION = "472", "Додаткове пенсійне забезпечення", P, "", (Option<Term>,);
    WARRANTY_PROVISION = "473", "Забезпечення гарантійних зобов'язань", P, "", (Option<Term>,);
    OTHER_PROVISIONS = "474", "Забезпечення інших витрат і платежів", P, "", (Option<Term>,);
    JACKPOT_RESERVE = "476",
        "Резерв на виплату джек-поту, не забезпеченого сплатою участі у лотереї",
        P, "", (Option<Term>,);
    BONUS_PROVISION = "477", "Забезпечення матеріального заохочення", P, "", (Option<Term>,);
    LAND_RESTORATION_PROVISION = "478",
        "Забезпечення відновлення земельних ділянок",
        P, "", (Option<Term>,);
    TARGET_FINANCING = "48", "Цільове фінансування і цільові надходження", P, "", ();
    INSURANCE_RESERVES = "49", "Страхові резерви", P, "", ();
    TECHNICAL_RESERVES = "491", "Технічні резерви", P, "", ();
    LIFE_INSURANCE_RESERVES = "492", "Резерви із страхування життя", P, "", ();
    REINSURERS_TECHNICAL_RESERVES = "493", "Частка перестраховиків у технічних резервах", A, "", ();
    REINSURERS_LIFE_RESERVES = "494",
        "Частка перестраховиків у резервах із страхування життя",
        A, "", ();
    TECHNICAL_RESERVES_CHANGE = "495", "Результат зміни технічних резервів", AP, "", ();
    LIFE_RESERVES_CHANGE = "496", "Результат зміни резервів із страхування життя", AP, "", ();
    // Class 5 — long-term liabilities
    LONG_TERM_LOANS = "50", "Довгострокові позики", P, "", (Option<Counterparty>, Option<Contract>);
    LONG_TERM_BANK_LOANS_UAH = "501",
        "Довгострокові кредити банків у національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    LONG_TERM_BANK_LOANS_FOREIGN = "502",
        "Довгострокові кредити банків в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    DEFERRED_LONG_TERM_BANK_LOANS_UAH = "503",
        "Відстрочені довгострокові кредити банків у національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    DEFERRED_LONG_TERM_BANK_LOANS_FOREIGN = "504",
        "Відстрочені довгострокові кредити банків в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    OTHER_LONG_TERM_LOANS_UAH = "505",
        "Інші довгострокові позики в національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    OTHER_LONG_TERM_LOANS_FOREIGN = "506",
        "Інші довгострокові позики в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    LONG_TERM_BILLS_ISSUED = "51", "Довгострокові векселі видані", P, "", (Option<Counterparty>,);
    LONG_TERM_BILLS_ISSUED_UAH = "511",
        "Довгострокові векселі, видані в національній валюті",
        P, "", (Option<Counterparty>,);
    LONG_TERM_BILLS_ISSUED_FOREIGN = "512",
        "Довгострокові векселі, видані в іноземній валюті",
        P, "c", (Option<Counterparty>,);
    BONDS = "52", "Довгострокові зобов'язання за облігаціями", P, "", ();
    BOND_LIABILITIES = "521", "Зобов'язання за облігаціями", P, "", ();
    BOND_PREMIUM = "522", "Премія за випущеними облігаціями", P, "", ();
    BOND_DISCOUNT = "523", "Дисконт за випущеними облігаціями", A, "", ();
    LONG_TERM_LEASE_LIABILITIES = "53",
        "Довгострокові зобов'язання з оренди",
        P, "", (Option<Counterparty>, Option<Contract>);
    // currency: a finance lease liability in a foreign currency is a monetary item in that
    // currency, revalued at the balance date (НП(С)БО 21 п. 7 пп. «а»; on 744/974). Інструкція
    // № 291 has no separate sub-account for it (as for 684).
    FINANCE_LEASE_LIABILITIES = "531",
        "Зобов'язання з фінансової оренди",
        P, "c", (Option<Counterparty>, Option<Contract>);
    PROPERTY_COMPLEX_LEASE_LIABILITIES = "532",
        "Зобов'язання з оренди єдиних (цілісних) майнових комплексів",
        P, "", (Option<Counterparty>, Option<Contract>);
    DEFERRED_TAX_LIABILITIES = "54", "Відстрочені податкові зобов'язання", P, "", ();
    OTHER_LONG_TERM_LIABILITIES = "55",
        "Інші довгострокові зобов'язання",
        P, "", (Option<Counterparty>,);
    // Class 6 — current liabilities
    SHORT_TERM_LOANS = "60",
        "Короткострокові позики",
        P, "", (Option<Counterparty>, Option<Contract>);
    SHORT_TERM_BANK_LOANS_UAH = "601",
        "Короткострокові кредити банків у національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    SHORT_TERM_BANK_LOANS_FOREIGN = "602",
        "Короткострокові кредити банків в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    DEFERRED_SHORT_TERM_BANK_LOANS_UAH = "603",
        "Відстрочені короткострокові кредити банків у національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    DEFERRED_SHORT_TERM_BANK_LOANS_FOREIGN = "604",
        "Відстрочені короткострокові кредити банків в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    OVERDUE_LOANS_UAH = "605",
        "Прострочені позики в національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    OVERDUE_LOANS_FOREIGN = "606",
        "Прострочені позики в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    CURRENT_PORTION_OF_LONG_TERM_DEBT = "61",
        "Поточна заборгованість за довгостроковими зобов'язаннями",
        P, "", (Option<Counterparty>, Option<Contract>);
    CURRENT_PORTION_OF_LONG_TERM_DEBT_UAH = "611",
        "Поточна заборгованість за довгостроковими зобов'язаннями в національній валюті",
        P, "", (Option<Counterparty>, Option<Contract>);
    CURRENT_PORTION_OF_LONG_TERM_DEBT_FOREIGN = "612",
        "Поточна заборгованість за довгостроковими зобов'язаннями в іноземній валюті",
        P, "c", (Option<Counterparty>, Option<Contract>);
    SHORT_TERM_BILLS_ISSUED = "62",
        "Короткострокові векселі видані",
        P, "", (Option<Counterparty>,);
    SHORT_TERM_BILLS_ISSUED_UAH = "621",
        "Короткострокові векселі, видані в національній валюті",
        P, "", (Option<Counterparty>,);
    SHORT_TERM_BILLS_ISSUED_FOREIGN = "622",
        "Короткострокові векселі, видані в іноземній валюті",
        P, "c", (Option<Counterparty>,);
    SUPPLIERS_GROUP = "63",
        "Розрахунки з постачальниками та підрядниками",
        AP, "", (Counterparty, Option<Contract>);
    // currency: as for 361, a domestic supplier under a contract in a currency
    SUPPLIERS = "631",
        "Розрахунки з вітчизняними постачальниками",
        AP, "c", (Counterparty, Option<Contract>);
    FOREIGN_SUPPLIERS = "632",
        "Розрахунки з іноземними постачальниками",
        AP, "c", (Counterparty, Option<Contract>);
    SUPPLIERS_IN_GROUPS = "633",
        "Розрахунки з учасниками промислово-фінансових груп",
        AP, "", (Counterparty, Option<Contract>);
    TAX_SETTLEMENTS = "64", "Розрахунки за податками й платежами", AP, "", ();
    TAXES = "641", "Розрахунки за податками", AP, "", (Option<Tax>,);
    MANDATORY_PAYMENTS = "642", "Розрахунки за обов'язковими платежами", AP, "", (Option<Tax>,);
    // The third analytics is «Вид залишку ПДВ» (ПДВ авансу, зменшення, що чекає реєстрації РК,
    // товари в комісіонера; І291 розд. I — the analytics is the enterprise's).
    TAX_LIABILITIES = "643",
        "Податкові зобов'язання",
        A, "", (Option<Counterparty>, Option<Contract>, VatBalanceKind);
    TAX_CREDIT = "644", "Податковий кредит", AP, "", (Option<Counterparty>, Option<Contract>);
    INSURANCE_SETTLEMENTS = "65", "Розрахунки за страхуванням", AP, "", (Option<Tax>,);
    SOCIAL_SECURITY = "651",
        "За розрахунками із загальнообов'язкового державного соціального страхування",
        AP, "", (Option<Tax>,);
    SOCIAL_INSURANCE = "652", "За соціальним страхуванням", AP, "", (Option<Tax>,);
    INDIVIDUAL_INSURANCE = "654", "За індивідуальним страхуванням", AP, "", (Option<Counterparty>,);
    PROPERTY_INSURANCE = "655", "За страхуванням майна", AP, "", (Option<Counterparty>,);
    EMPLOYEE_PAYMENTS = "66", "Розрахунки за виплатами працівникам", P, "", (Employee,);
    WAGES = "661", "Розрахунки за заробітною платою", P, "", (Employee,);
    DEPOSITED_WAGES = "662", "Розрахунки з депонентами", P, "", (Employee,);
    OTHER_EMPLOYEE_PAYMENTS = "663", "Розрахунки за іншими виплатами", P, "", (Employee,);
    PARTICIPANTS = "67",
        "Розрахунки з учасниками та кошти клієнтів",
        P, "", (Option<Counterparty>,);
    DIVIDENDS_PAYABLE = "671",
        "Розрахунки за нарахованими дивідендами",
        P, "", (Option<Counterparty>,);
    OTHER_PARTICIPANT_PAYMENTS = "672",
        "Розрахунки за іншими виплатами",
        P, "", (Option<Counterparty>,);
    OTHER_SETTLEMENTS = "68",
        "Розрахунки за іншими операціями",
        AP, "", (Counterparty, Option<Contract>);
    ASSETS_HELD_FOR_SALE_SETTLEMENTS = "680",
        "Розрахунки, пов'язані з необоротними активами та групами вибуття, утримуваними для продажу",
        AP, "", (Counterparty, Option<Contract>);
    ADVANCES_RECEIVED = "681",
        "Розрахунки за авансами одержаними",
        P, "", (Counterparty, Option<Contract>);
    INTERNAL_SETTLEMENTS = "682", "Внутрішні розрахунки", AP, "", (Counterparty, Option<Contract>);
    INTRA_COMPANY_SETTLEMENTS = "683",
        "Внутрішньогосподарські розрахунки",
        AP, "", (Counterparty, Option<Contract>);
    // currency: interest of a currency loan is a monetary item in that currency, revalued
    // at the balance date (П(С)БО 21 п. 7)
    ACCRUED_INTEREST = "684",
        "Розрахунки за нарахованими відсотками",
        P, "c", (Counterparty, Option<Contract>);
    // currency: as for 377, the credit balance (a lessee's operating lease in a currency, aid
    // received in a currency) is a monetary item revalued at the balance date, and the debit
    // balance is an advance issued, not revalued (НП(С)БО 21 п. 6, 7; Інструкція № 291, вступ до
    // класу 3).
    OTHER_CREDITORS = "685",
        "Розрахунки з іншими кредиторами",
        AP, "c", (Counterparty, Option<Contract>);
    DEFERRED_INCOME = "69", "Доходи майбутніх періодів", P, "", (Option<Deferral>,);
    // Class 7 — income
    SALES_REVENUE = "70", "Доходи від реалізації", P, "", (Option<Item>,);
    REVENUE_FINISHED_GOODS = "701",
        "Дохід від реалізації готової продукції",
        P, "", (Option<Item>,);
    REVENUE_GOODS = "702", "Дохід від реалізації товарів", P, "", (Option<Item>,);
    REVENUE_SERVICES = "703", "Дохід від реалізації робіт і послуг", P, "", (Option<Item>,);
    REVENUE_DEDUCTIONS = "704", "Вирахування з доходу", A, "", (Option<Item>,);
    REINSURANCE = "705", "Перестрахування", A, "", ();
    OTHER_OPERATING_INCOME = "71", "Інший операційний дохід", P, "", (Option<IncomeItem>,);
    FAIR_VALUE_INCOME = "710",
        "Дохід від первісного визнання та від зміни вартості активів, які обліковуються за справедливою вартістю",
        P, "", (Option<IncomeItem>,);
    CURRENCY_TRADING_INCOME = "711",
        "Дохід від купівлі-продажу іноземної валюти",
        P, "", (Option<IncomeItem>,);
    OTHER_CURRENT_ASSET_SALES_INCOME = "712",
        "Дохід від реалізації інших оборотних активів",
        P, "", (Option<IncomeItem>,);
    OPERATING_LEASE_INCOME = "713",
        "Дохід від операційної оренди активів",
        P, "", (Option<IncomeItem>,);
    OPERATING_EXCHANGE_GAINS = "714",
        "Дохід від операційної курсової різниці",
        P, "", (Option<IncomeItem>,);
    FINES_RECEIVED = "715", "Штрафи, пені, неустойки", P, "", (Option<IncomeItem>,);
    WRITTEN_OFF_ASSETS_RECOVERED = "716",
        "Відшкодування раніше списаних активів",
        P, "", (Option<IncomeItem>,);
    PAYABLES_WRITE_OFF_INCOME = "717",
        "Дохід від списання кредиторської заборгованості",
        P, "", (Option<IncomeItem>,);
    DONATED_CURRENT_ASSETS_INCOME = "718",
        "Дохід від безоплатно одержаних оборотних активів",
        P, "", (Option<IncomeItem>,);
    OTHER_OPERATING_INCOME_ITEMS = "719",
        "Інші доходи від операційної діяльності",
        P, "", (Option<IncomeItem>,);
    EQUITY_PARTICIPATION_INCOME = "72", "Дохід від участі в капіталі", P, "", (Option<IncomeItem>,);
    ASSOCIATES_INCOME = "721",
        "Дохід від інвестицій в асоційовані підприємства",
        P, "", (Option<IncomeItem>,);
    JOINT_ACTIVITY_INCOME = "722", "Дохід від спільної діяльності", P, "", (Option<IncomeItem>,);
    SUBSIDIARIES_INCOME = "723",
        "Дохід від інвестицій в дочірні підприємства",
        P, "", (Option<IncomeItem>,);
    OTHER_FINANCIAL_INCOME = "73", "Інші фінансові доходи", P, "", (Option<IncomeItem>,);
    DIVIDENDS_RECEIVED = "731", "Дивіденди одержані", P, "", (Option<IncomeItem>,);
    INTEREST_RECEIVED = "732", "Відсотки одержані", P, "", (Option<IncomeItem>,);
    OTHER_FINANCIAL_OPERATIONS_INCOME = "733",
        "Інші доходи від фінансових операцій",
        P, "", (Option<IncomeItem>,);
    OTHER_INCOME = "74", "Інші доходи", P, "", (Option<IncomeItem>,);
    FINANCIAL_INSTRUMENTS_VALUE_INCOME = "740",
        "Дохід від зміни вартості фінансових інструментів",
        P, "", (Option<IncomeItem>,);
    FINANCIAL_INVESTMENT_SALES_INCOME = "741",
        "Дохід від реалізації фінансових інвестицій",
        P, "", (Option<IncomeItem>,);
    IMPAIRMENT_REVERSAL_INCOME = "742",
        "Дохід від відновлення корисності активів",
        P, "", (Option<IncomeItem>,);
    NON_OPERATING_EXCHANGE_GAINS = "744",
        "Дохід від неопераційної курсової різниці",
        P, "", (Option<IncomeItem>,);
    DONATED_ASSETS_INCOME = "745",
        "Дохід від безоплатно одержаних активів",
        P, "", (Option<IncomeItem>,);
    OTHER_INCOME_ITEMS = "746", "Інші доходи", P, "", (Option<IncomeItem>,);
    INSURANCE_PAYMENTS = "76", "Страхові платежі", P, "", ();
    FINANCIAL_RESULTS = "79", "Фінансові результати", AP, "", ();
    OPERATING_RESULT = "791", "Результат операційної діяльності", AP, "", ();
    FINANCIAL_OPERATIONS_RESULT = "792", "Результат фінансових операцій", AP, "", ();
    OTHER_ACTIVITIES_RESULT = "793", "Результат іншої діяльності", AP, "", ();
    // Class 8 — expenses by elements
    MATERIAL_COSTS = "80", "Матеріальні витрати", A, "", (Option<ExpenseItem>, Option<Division>);
    RAW_MATERIAL_COSTS = "801",
        "Витрати сировини й матеріалів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    COMPONENT_COSTS = "802",
        "Витрати купівельних напівфабрикатів та комплектуючих виробів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    FUEL_AND_ENERGY_COSTS = "803",
        "Витрати палива й енергії",
        A, "", (Option<ExpenseItem>, Option<Division>);
    PACKAGING_COSTS = "804",
        "Витрати тари й тарних матеріалів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    CONSTRUCTION_MATERIAL_COSTS = "805",
        "Витрати будівельних матеріалів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    SPARE_PART_COSTS = "806",
        "Витрати запасних частин",
        A, "", (Option<ExpenseItem>, Option<Division>);
    AGRICULTURAL_MATERIAL_COSTS = "807",
        "Витрати матеріалів сільськогосподарського призначення",
        A, "", (Option<ExpenseItem>, Option<Division>);
    GOODS_COSTS = "808", "Витрати товарів", A, "", (Option<ExpenseItem>, Option<Division>);
    OTHER_MATERIAL_COSTS = "809",
        "Інші матеріальні витрати",
        A, "", (Option<ExpenseItem>, Option<Division>);
    LABOR_COSTS = "81", "Витрати на оплату праці", A, "", (Option<ExpenseItem>, Option<Division>);
    SALARIES = "811",
        "Виплати за окладами й тарифами",
        A, "", (Option<ExpenseItem>, Option<Division>);
    BONUSES = "812", "Премії та заохочення", A, "", (Option<ExpenseItem>, Option<Division>);
    COMPENSATION_PAYMENTS = "813",
        "Компенсаційні виплати",
        A, "", (Option<ExpenseItem>, Option<Division>);
    VACATION_PAY = "814", "Оплата відпусток", A, "", (Option<ExpenseItem>, Option<Division>);
    OTHER_UNWORKED_TIME_PAY = "815",
        "Оплата іншого невідпрацьованого часу",
        A, "", (Option<ExpenseItem>, Option<Division>);
    OTHER_LABOR_COSTS = "816",
        "Інші витрати на оплату праці",
        A, "", (Option<ExpenseItem>, Option<Division>);
    SOCIAL_CONTRIBUTIONS = "82",
        "Відрахування на соціальні заходи",
        A, "", (Option<ExpenseItem>, Option<Division>);
    SOCIAL_SECURITY_CONTRIBUTIONS = "821",
        "Відрахування на загальнообов'язкове державне соціальне страхування",
        A, "", (Option<ExpenseItem>, Option<Division>);
    INDIVIDUAL_INSURANCE_CONTRIBUTIONS = "824",
        "Відрахування на індивідуальне страхування",
        A, "", (Option<ExpenseItem>, Option<Division>);
    AMORTIZATION = "83", "Амортизація", A, "", (Option<ExpenseItem>, Option<Division>);
    FIXED_ASSET_AMORTIZATION = "831",
        "Амортизація основних засобів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    OTHER_TANGIBLE_ASSET_AMORTIZATION = "832",
        "Амортизація інших необоротних матеріальних активів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    INTANGIBLE_AMORTIZATION = "833",
        "Амортизація нематеріальних активів",
        A, "", (Option<ExpenseItem>, Option<Division>);
    OTHER_OPERATING_COSTS = "84",
        "Інші операційні витрати",
        A, "", (Option<ExpenseItem>, Option<Division>);
    // 85 «Інші затрати» is excluded from the chart of accounts by the order of Мінфін № 148 of
    // 26.05.2022. 89 / 899 are not in that chart: they are the technical account through which the
    // closing writes class 8 off («не напряму, а через 899»; the policy option
    // `costs.class8Transit`), and it is zero after every closing (`engine.class8_closed`).
    ELEMENT_COSTS_TRANSIT = "89",
        "Технічний рахунок списання витрат за елементами",
        AP, "", (Option<ExpenseItem>, Option<Division>);
    ELEMENT_COSTS_TRANSIT_ACCOUNT = "899",
        "Технічний рахунок списання витрат за елементами",
        AP, "", (Option<ExpenseItem>, Option<Division>);
    // Class 9 — expenses of activity
    COST_OF_SALES = "90", "Собівартість реалізації", A, "", (Option<Item>,);
    COST_OF_FINISHED_GOODS_SOLD = "901",
        "Собівартість реалізованої готової продукції",
        A, "", (Option<Item>,);
    COST_OF_GOODS_SOLD = "902", "Собівартість реалізованих товарів", A, "", (Option<Item>,);
    COST_OF_SERVICES = "903", "Собівартість реалізованих робіт і послуг", A, "", (Option<Item>,);
    INSURANCE_CLAIMS_PAID = "904", "Страхові виплати", A, "", ();
    OVERHEADS = "91", "Загальновиробничі витрати", A, "", (Option<ExpenseItem>, Option<Division>);
    ADMINISTRATIVE_EXPENSES = "92", "Адміністративні витрати", A, "", (Option<ExpenseItem>,);
    SELLING_EXPENSES = "93", "Витрати на збут", A, "", (Option<ExpenseItem>,);
    OTHER_OPERATING_EXPENSES = "94",
        "Інші витрати операційної діяльності",
        A, "", (Option<ExpenseItem>,);
    FAIR_VALUE_EXPENSES = "940",
        "Витрати від первісного визнання та від зміни вартості активів, які обліковуються за справедливою вартістю",
        A, "", (Option<ExpenseItem>,);
    RESEARCH_AND_DEVELOPMENT = "941",
        "Витрати на дослідження і розробки",
        A, "", (Option<ExpenseItem>,);
    // Інструкція № 291 (ред. від 23.12.2025), перелік субрахунків рахунку 94: «942 Витрати
    // на купівлю-продаж іноземної валюти»
    CURRENCY_TRADING_EXPENSES = "942",
        "Витрати на купівлю-продаж іноземної валюти",
        A, "", (Option<ExpenseItem>,);
    COST_OF_MATERIALS_SOLD = "943",
        "Собівартість реалізованих виробничих запасів",
        A, "", (Option<ExpenseItem>,);
    BAD_DEBTS = "944", "Сумнівні та безнадійні борги", A, "", (Option<ExpenseItem>,);
    OPERATING_EXCHANGE_LOSSES = "945",
        "Втрати від операційної курсової різниці",
        A, "", (Option<ExpenseItem>,);
    INVENTORY_IMPAIRMENT = "946", "Втрати від знецінення запасів", A, "", (Option<ExpenseItem>,);
    SHORTAGES_AND_SPOILAGE = "947",
        "Нестачі і втрати від псування цінностей",
        A, "", (Option<ExpenseItem>,);
    FINES_RECOGNIZED = "948", "Визнані штрафи, пені, неустойки", A, "", (Option<ExpenseItem>,);
    OTHER_OPERATING_EXPENSE_ITEMS = "949",
        "Інші витрати операційної діяльності",
        A, "", (Option<ExpenseItem>,);
    FINANCIAL_EXPENSES = "95", "Фінансові витрати", A, "", (Option<ExpenseItem>,);
    INTEREST_EXPENSE = "951", "Відсотки за кредит", A, "", (Option<ExpenseItem>,);
    OTHER_FINANCIAL_EXPENSES = "952", "Інші фінансові витрати", A, "", (Option<ExpenseItem>,);
    EQUITY_PARTICIPATION_LOSSES = "96",
        "Втрати від участі в капіталі",
        A, "", (Option<ExpenseItem>,);
    ASSOCIATES_LOSSES = "961",
        "Втрати від інвестицій в асоційовані підприємства",
        A, "", (Option<ExpenseItem>,);
    JOINT_ACTIVITY_LOSSES = "962", "Втрати від спільної діяльності", A, "", (Option<ExpenseItem>,);
    SUBSIDIARIES_LOSSES = "963",
        "Втрати від інвестицій в дочірні підприємства",
        A, "", (Option<ExpenseItem>,);
    OTHER_EXPENSES = "97", "Інші витрати", A, "", (Option<ExpenseItem>,);
    FINANCIAL_INSTRUMENTS_VALUE_EXPENSES = "970",
        "Витрати від зміни вартості фінансових інструментів",
        A, "", (Option<ExpenseItem>,);
    COST_OF_INVESTMENTS_SOLD = "971",
        "Собівартість реалізованих фінансових інвестицій",
        A, "", (Option<ExpenseItem>,);
    IMPAIRMENT_LOSSES = "972",
        "Втрати від зменшення корисності активів",
        A, "", (Option<ExpenseItem>,);
    NON_OPERATING_EXCHANGE_LOSSES = "974",
        "Втрати від неопераційних курсових різниць",
        A, "", (Option<ExpenseItem>,);
    NONCURRENT_ASSET_MARKDOWN = "975",
        "Уцінка необоротних активів і фінансових інвестицій",
        A, "", (Option<ExpenseItem>,);
    NONCURRENT_ASSET_WRITE_OFF = "976",
        "Списання необоротних активів",
        A, "", (Option<ExpenseItem>,);
    OTHER_EXPENSE_ITEMS = "977", "Інші витрати діяльності", A, "", (Option<ExpenseItem>,);
    INCOME_TAX = "98", "Податок на прибуток", A, "", ();
    INCOME_TAX_ORDINARY = "981", "Податок на прибуток від звичайної діяльності", A, "", ();
}
