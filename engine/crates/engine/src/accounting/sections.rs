//! The core's part of the client's sections: 13 of the 15 standard sections, the processors of the
//! core screens and the default placement of the core types. The framework (sections, visibility,
//! profile, `meta.sections`) is [`crate::platform::meta::sections`].
//!
//! The core names no module code: every module places its own documents, catalogs and reports and
//! registers the processors that run its methods, in its `sections.rs` (`app.default_placement`,
//! `app.processor`, [`standard_processor`]); the screens of the DPS forms come from
//! `regforms::section_screen`. A section that belongs to a single module, «Виробництво» (50) or
//! «Роздріб» (60), is registered by that module (`mod-production`, `mod-retail`): without the
//! module, the menu has no such section.
//!
//! **Order.** `meta.sections` sorts the sections by `order` ([`crate::App::sections`]) and the
//! items of a group by `order`, then by label (`sections_json`), not by registration. So the
//! numbers of the sections, placements and processors keep the standard order wherever they are
//! registered. The numbers are part of the client contract (the snapshot test pins them). Several
//! placements of one type keep the order of their registration (`meta.documentTypes`,
//! `meta.reports`), so only one registrant places a type: its owner.

use serde_json::json;

use crate::accounting::chart::subconto::Employee;
use crate::accounting::docs::{ManualOperation, OpeningBalance, PreStartTurnovers};
use crate::accounting::kinds::{
    BankAccount, CashDesk, CashFlowItem, Contract, Counterparty, Currency, Item, Organization,
    Warehouse,
};
use crate::accounting::reports::{
    AccountAnalysis, AccountCard, ChessSheet, EntriesJournal, GeneralLedger, JournalOrder,
    Register356, SubcontoAnalysis, SubcontoCard, TrialBalance,
};
use crate::meta::Placement;
use crate::platform::app::CoreBuilder;
use crate::platform::meta::sections::{
    AccountingArea, Action, ItemKind, ProcessorMeta, SectionMeta, Visibility,
};
use crate::typed::Kind;

pub use crate::platform::meta::sections::Section;

/// The default placement of the document type `K`.
fn document<K: Kind>(placement: Placement) -> (ItemKind, &'static str, Placement) {
    (ItemKind::Document, K::CODE, placement)
}

/// The default placement of the catalog type `K`.
fn catalog<K: Kind>(placement: Placement) -> (ItemKind, &'static str, Placement) {
    (ItemKind::Catalog, K::CODE, placement)
}

/// The default placement of the report `code` (the reports have no marker types yet: their
/// codes are the constants next to them).
fn report(code: &'static str, placement: Placement) -> (ItemKind, &'static str, Placement) {
    (ItemKind::Report, code, placement)
}

/// The standard sections that the core registers (13 of 15: the modules register «Виробництво» and
/// «Роздріб»), with their visibility. «Закриття» is visible to ФОП too, because the single tax,
/// military levy and ЄСВ are closing steps. The order gives Alt+1…9 to the first nine visible
/// sections. Each section names its accounting area ([`AccountingArea`]; the client chooses the
/// colour of an area).
pub fn standard_sections() -> Vec<SectionMeta> {
    vec![
        SectionMeta::new(
            Section::Main.code(),
            "Головне",
            "home",
            10,
            "main",
            AccountingArea::General,
            "Початок роботи: робочий стіл, журнал операцій, ручні операції, введення залишків, облікова політика",
        ),
        SectionMeta::new(
            Section::Sales.code(),
            "Продаж",
            "storefront",
            20,
            "sales",
            AccountingArea::Sales,
            "Реалізація товарів і послуг, рахунки покупцям, повернення від покупців, коригування реалізації, взаємозаліки, розрахунки з покупцями",
        ),
        SectionMeta::new(
            Section::Purchases.code(),
            "Закупівля",
            "shopping_cart",
            30,
            "purchases",
            AccountingArea::Purchases,
            "Надходження товарів і послуг, повернення постачальникам, коригування надходження, митні декларації (імпорт), розрахунки з постачальниками",
        ),
        SectionMeta::new(
            Section::Inventory.code(),
            "Склад",
            "warehouse",
            40,
            "inventory",
            AccountingArea::Stock,
            "Запаси на складах, у комісіонерів і переробників: переміщення, списання, інвентаризація, собівартість, пальне й подорожні листи",
        )
        .visible(Visibility::flag(crate::ProfileFlag::HasInventory))
        .hidden_hint("організація не веде облік запасів"),
        // 50 «Виробництво» and 60 «Роздріб» are the sections of mod-production and mod-retail
        SectionMeta::new(
            Section::Cash.code(),
            "Банк і каса",
            "account_balance",
            70,
            "cash",
            AccountingArea::Money,
            "Рух коштів на банківських рахунках і в касі: банківські виписки, касові ордери, розрахунки з підзвітними особами, купівля й продаж валюти, курси валют",
        ),
        SectionMeta::new(
            Section::Assets.code(),
            "ОЗ і НМА",
            "domain",
            80,
            "assets",
            AccountingArea::Stock,
            "Основні засоби й нематеріальні активи: надходження, введення в експлуатацію, поліпшення, амортизація, переведення до утримуваних для продажу, вибуття",
        )
        // The area «ОЗ і НМА» (a ФОП too, by the flag of the card).
        .visible(crate::accounting::assets::applies())
        .hidden_hint("організація не веде облік основних засобів"),
        SectionMeta::new(
            Section::Hr.code(),
            "Кадри",
            "badge",
            90,
            "hr",
            AccountingArea::People,
            "Працівники: прийняття на роботу, переведення, звільнення, відпустки, штатний розпис, військовий облік",
        )
        // A ФОП of the 1st group has no employees (пп. 1 п. 291.4 ПКУ).
        .visible(Visibility::all([
            Visibility::flag(crate::ProfileFlag::HasEmployees),
            Visibility::flag(crate::ProfileFlag::SingleTax1).not(),
        ]))
        .hidden_hint("організація не має найманих працівників"),
        SectionMeta::new(
            Section::Payroll.code(),
            "Зарплата",
            "payments",
            100,
            "payroll",
            AccountingArea::People,
            "Нарахування й виплата заробітної плати, утримання, ПДФО, військовий збір і ЄСВ",
        )
        // A ФОП of the 1st group has no employees (пп. 1 п. 291.4 ПКУ).
        .visible(Visibility::all([
            Visibility::flag(crate::ProfileFlag::HasEmployees),
            Visibility::flag(crate::ProfileFlag::SingleTax1).not(),
        ]))
        .hidden_hint("організація не має найманих працівників"),
        SectionMeta::new(
            Section::Vat.code(),
            "ПДВ",
            "receipt_long",
            110,
            "vat",
            AccountingArea::Taxes,
            "Податкові накладні й розрахунки коригування, реєстрація в ЄРПН, податковий кредит, декларація з ПДВ",
        )
        .visible(Visibility::flag(crate::ProfileFlag::VatPayer))
        .hidden_hint("організація не є платником ПДВ"),
        SectionMeta::new(
            Section::Reporting.code(),
            "Звітність",
            "assessment",
            120,
            "statements",
            AccountingArea::Reporting,
            "Оборотно-сальдова відомість і звіти, регламентована звітність для ДПС; у юридичної особи — фінансова звітність, у платника єдиного податку — декларація й книга обліку доходів",
        ),
        SectionMeta::new(
            Section::Closing.code(),
            "Закриття",
            "lock_clock",
            130,
            "closing",
            AccountingArea::Reporting,
            "Закриття місяця і року, перевірка обліку перед закриттям, дата заборони змін; у юридичної особи — резерв сумнівних боргів, дивіденди, довгострокова заборгованість",
        ),
        SectionMeta::new(
            Section::Catalogs.code(),
            "Довідники",
            "menu_book",
            140,
            "platform",
            AccountingArea::Service,
            "Контрагенти, номенклатура, договори, організації, план рахунків, норми законодавства й інші довідники",
        ),
        SectionMeta::new(
            Section::Admin.code(),
            "Адміністрування",
            "admin_panel_settings",
            150,
            "admin",
            AccountingArea::Service,
            "Ця база, користувачі й ролі, журнал змін, налаштування програми й інтерфейсу",
        ),
    ]
}

/// A processor of the standard layout that a module registers next to the method it runs
/// (`vat.registry` of mod-vat, `profitTax.capitalWithdrawalTax.get` of mod-closing, …). It is
/// attributed to the module that registers it, like every other processor.
pub fn standard_processor(code: &str, label: &str, section: &str, order: u32) -> ProcessorMeta {
    ProcessorMeta::new(code, label, section, order)
}

/// The processors of the core screens: the dashboard, the journal, the wizard, the policy, the
/// chart, exchange rates, legal norms and administration. Each module registers the processors that
/// run its own methods ([`standard_processor`]).
pub fn standard_processors() -> Vec<ProcessorMeta> {
    vec![
        ProcessorMeta::new("main.dashboard", "Робочий стіл", Section::Main.code(), 10).route("/"),
        ProcessorMeta::new("main.journal", "Журнал операцій", Section::Main.code(), 20)
            .route("/documents")
            .hint("Усі документи організації"),
        ProcessorMeta::new(
            "main.setup",
            "Нова організація (майстер)",
            Section::Main.code(),
            30,
        )
        .route("/setup")
        .hint("Організація, облікова політика, рахунки й залишки за кілька кроків")
        // The `setup` brick grants it.
        .restricted(),
        ProcessorMeta::new("main.policy", "Облікова політика", Section::Main.code(), 40)
            .route("/settings?tab=accounting")
            .visible(Visibility::legal_entity()),
        // The screen with every report (`/reports`): a section's list shows only the reports placed
        // in it. The brick `reporting_view` grants this screen like any other item of the section
        // (a narrow role keeps «Усі звіти» of the card «Обрані звіти»).
        ProcessorMeta::new(
            "reporting.allReports",
            "Усі звіти",
            Section::Reporting.code(),
            5,
        )
        .group("reports")
        .route("/reports")
        .hint("Обрані першими, пошук; зірочка — в обране"),
        ProcessorMeta::new("cash.rates", "Курси валют", Section::Cash.code(), 20)
            .route("/settings?tab=rates")
            .visible(Visibility::flag(crate::ProfileFlag::HasForeignCurrency)),
        ProcessorMeta::new(
            "catalogs.norms",
            "Норми законодавства",
            Section::Catalogs.code(),
            10,
        )
        .route("/settings?tab=norms")
        .hint("МЗП, прожитковий мінімум, ставки податків з датами дії"),
        // «План рахунків» is read-only reference data, so it is in «Довідники» next to the norms
        // rather than in «Головне». The code is `main.accounts`: it is the permission of the `base`
        // brick and may be written in the roles of a database. It keeps «Довідники» in the menu of
        // anyone who can view it (`holds_section`): no other screen opens the chart, so a role with
        // nothing else there («Адміністратор системи», a user without roles) would otherwise lose
        // it along with the section. Only for a legal entity: a ФОП keeps no chart of accounts
        // (Закон 996-XIV ст. 2; ПКУ п. 177.10, 296.1).
        ProcessorMeta::new(
            "main.accounts",
            "План рахунків",
            Section::Catalogs.code(),
            20,
        )
        .route("/accounts")
        .hint("Рахунки й субрахунки, види аналітики; лише перегляд")
        .visible(Visibility::legal_entity())
        .holds_section(),
        // Every item of «Адміністрування» is restricted: the bricks `base`, `admin_users`,
        // `admin_bases`, `audit` grant them. «Ця база» is the open database: rename, copy, backups,
        // reset, «Вийти й обрати іншу базу». The list of databases, creating a new one, and
        // resetting or deleting any database are on the login screen (the program has no «Бази»).
        // The code is `admin.bases`: it is the screen of the brick `admin_bases` («Ця база») and
        // may be written in the roles of a database.
        ProcessorMeta::new("admin.bases", "Ця база", Section::Admin.code(), 10)
            .route("/admin/base")
            .hint("Перейменувати, копія, резервні копії, скидання відкритої бази")
            .restricted(),
        ProcessorMeta::new(
            "admin.interface",
            "Налаштування інтерфейсу",
            Section::Admin.code(),
            20,
        )
        .route("/settings?tab=interface")
        .restricted(),
        // The settings of the program: everybody can read them (the `base` brick); changing one
        // takes the right «Налаштування програми» of the `setup` brick.
        ProcessorMeta::new(
            "admin.programSettings",
            "Налаштування програми",
            Section::Admin.code(),
            25,
        )
        .route(&crate::platform::settings::screen_route(None))
        .hint("Вікна пошуку, пороги попереджень і нагадувань: типові значення, межі")
        .restricted(),
        // «Нумерація документів»: the last number, «Початковий номер» and the next number for every
        // kind of document by year; everybody can read, setting the start takes the right of the
        // accounting setup (`numbering.start.set`)
        ProcessorMeta::new(
            "admin.numbering",
            "Нумерація документів",
            Section::Admin.code(),
            27,
        )
        .route("/settings/numbering")
        .hint("Початковий номер виду документа за рік: продовжити нумерацію з BAS")
        .restricted(),
        // «Довідкові дані»: the reference data packs and their sets in the database; everybody can
        // read, applying one takes the right of the database administrator (`admin_bases`)
        ProcessorMeta::new(
            "admin.referenceData",
            "Довідкові дані",
            Section::Admin.code(),
            28,
        )
        .route("/settings?tab=referenceData")
        .hint("Класифікатори й реквізити (КВЕД, ДПІ, країни, КЗЕП …): пакет, версії, застосування")
        .restricted(),
        ProcessorMeta::new(
            "admin.developer",
            "Для розробника",
            Section::Admin.code(),
            30,
        )
        .route("/settings?tab=general")
        .hint("Адреса сервера, каталог методів rpc.discover")
        .restricted(),
        ProcessorMeta::new(
            "admin.help",
            "Можливості програми",
            Section::Admin.code(),
            40,
        )
        .route("/help")
        .restricted(),
        // The screens of users, the change log, network access, the bug report tokens and the API
        // description of the build.
        ProcessorMeta::new(
            "admin.usersScreen",
            "Користувачі",
            Section::Admin.code(),
            50,
        )
        .route("/admin/users")
        .restricted(),
        ProcessorMeta::new(
            "admin.agentConnectScreen",
            "Підключити ШІ-агента",
            Section::Admin.code(),
            60,
        )
        .route("/admin/users?tab=tokens&connect=1")
        .hint("Claude чи інший ШІ-помічник відповідає за даними бази: токен агента, промпт")
        .restricted(),
        ProcessorMeta::new(
            "admin.auditScreen",
            "Журнал змін",
            Section::Admin.code(),
            70,
        )
        .route("/admin/audit")
        .restricted(),
        ProcessorMeta::new(
            "admin.networkScreen",
            "Мережевий доступ",
            Section::Admin.code(),
            80,
        )
        .route("/settings?tab=network")
        .hint("Робота кількох бухгалтерів")
        .restricted(),
        ProcessorMeta::new(
            "admin.bugReportScreen",
            "Повідомлення про проблему",
            Section::Admin.code(),
            90,
        )
        .route("/settings?tab=bugReports")
        .hint("Ваші токени GitHub: повідомлення про проблему від вашого імені")
        .restricted(),
        ProcessorMeta::new(
            "admin.apiDocsScreen",
            "Опис API",
            Section::Admin.code(),
            100,
        )
        .route("/api-docs")
        .hint("Методи, модель даних і рецепти цієї збірки; openrpc.json")
        .restricted(),
    ]
}

/// The default placement of the core types: the core documents and catalogs, the basic GL reports,
/// the registers of Наказ 356, the registers report, the report builder and the change log.
/// `App::build` applies it to every registered type without its own placements. Modules place their
/// types themselves: on the handle of the verb that registers the type
/// (`m.document(X).place(section, order)`) or in their `sections.rs` (`m.menu(Menu::place(..))`).
pub fn default_layout() -> Vec<(ItemKind, &'static str, Placement)> {
    use Section::{Cash, Inventory, Main, Purchases, Reporting, Sales};
    let mut out = vec![
        // 1 Головне
        document::<OpeningBalance>(Main.documents(10)),
        // Data from before the start of a legal entity's books: a ФОП keeps no income statement;
        // its introductory data are «Вступні дані ЄП».
        document::<PreStartTurnovers>(Main.documents(15).visible(Visibility::legal_entity())),
        document::<ManualOperation>(Main.documents(20)),
        catalog::<Organization>(Main.catalogs(10)),
        // 2 Продаж
        catalog::<Counterparty>(Sales.catalogs(10)),
        catalog::<Contract>(Sales.catalogs(20)),
        catalog::<Item>(Sales.catalogs(30)),
        // Відомість 3.1 (наказ МФУ № 356, п. 29.1)
        report(
            Register356::CODE,
            Sales
                .reports(40)
                .label("Відомість 3.1 (покупці)")
                .params_preset(json!({"form": "V3_1"}))
                .visible(Visibility::legal_entity()),
        ),
        // 3 Закупівля
        catalog::<Counterparty>(Purchases.catalogs(10)),
        catalog::<Contract>(Purchases.catalogs(20)),
        catalog::<Item>(Purchases.catalogs(30)),
        // The state statistical classifiers (form 9-ЗЕЗ): the country of a nonresident (ПК КС) and
        // the service code (КЗЕП), read-only; their markers will come with their catalogs, and
        // until then the codes stay.
        (ItemKind::Catalog, "country", Purchases.catalogs(40)),
        (ItemKind::Catalog, "kzep", Purchases.catalogs(50)),
        // Відомість 3.3 (наказ МФУ № 356, п. 29.3)
        report(
            Register356::CODE,
            Purchases
                .reports(30)
                .label("Відомість 3.3 (постачальники)")
                .params_preset(json!({"form": "V3_3"}))
                .visible(Visibility::legal_entity()),
        ),
        // 4 Склад
        catalog::<Warehouse>(Inventory.catalogs(10)),
        catalog::<Item>(Inventory.catalogs(20)),
        (ItemKind::Catalog, "unit", Inventory.catalogs(30)),
        // 7 Банк і каса (the catalogs of the money holders are the core's)
        catalog::<BankAccount>(Cash.catalogs(10)),
        catalog::<CashDesk>(Cash.catalogs(20)),
        catalog::<Currency>(Cash.catalogs(30)),
        catalog::<CashFlowItem>(Cash.catalogs(40)),
        // Журнал 1 і Відомість 1.2 (наказ МФУ № 356, п. 19–22)
        report(
            Register356::CODE,
            Cash.reports(30)
                .label("Журнал 1 (каса, банк)")
                .params_preset(json!({"form": "ZH1"}))
                .visible(Visibility::legal_entity()),
        ),
        report(
            Register356::CODE,
            Cash.reports(40)
                .label("Відомість 1.2 (банк)")
                .params_preset(json!({"form": "V1_2"}))
                .visible(Visibility::legal_entity()),
        ),
        // 12 Звітність: standard reports (legal entities keep double entry; ФОП does not,
        // Закон 996-XIV ст. 2)
        report(
            TrialBalance::CODE,
            Reporting.reports(10).visible(Visibility::legal_entity()),
        ),
        report(
            AccountCard::CODE,
            Reporting.reports(20).visible(Visibility::legal_entity()),
        ),
        report(
            AccountAnalysis::CODE,
            Reporting.reports(30).visible(Visibility::legal_entity()),
        ),
        report(
            SubcontoAnalysis::CODE,
            Reporting.reports(40).visible(Visibility::legal_entity()),
        ),
        report(
            SubcontoCard::CODE,
            Reporting.reports(45).visible(Visibility::legal_entity()),
        ),
        // The work in progress and the turnovers by cost object: the breakdown of row 1102 of the
        // balance sheet.
        report(
            crate::accounting::reports::cost_objects::WipByCostObject::CODE,
            Reporting.reports(46).visible(Visibility::legal_entity()),
        ),
        report(
            crate::accounting::reports::cost_objects::TurnoversByCostObject::CODE,
            Reporting.reports(47).visible(Visibility::legal_entity()),
        ),
        report(
            ChessSheet::CODE,
            Reporting.reports(50).visible(Visibility::legal_entity()),
        ),
        // The registers of the journal-order form (наказ МФУ № 356) and the general ledger.
        report(
            JournalOrder::CODE,
            Reporting.reports(52).visible(Visibility::legal_entity()),
        ),
        report(
            Register356::CODE,
            Reporting.reports(54).visible(Visibility::legal_entity()),
        ),
        report(
            GeneralLedger::CODE,
            Reporting.reports(56).visible(Visibility::legal_entity()),
        ),
        report(
            EntriesJournal::CODE,
            Reporting.reports(60).visible(Visibility::legal_entity()),
        ),
        // Registers of accumulation: also ФОП (`fop.income`); the code of a report of the platform
        // without a constant (`platform::report`, the zone of PL).
        report("register_report", Reporting.reports(65)),
        // The reconciliation of the registers with their accounts (Закон № 996-XIV ст. 9 ч. 3).
        report(
            crate::report::REGISTER_RECONCILIATION,
            Reporting.reports(67).visible(Visibility::legal_entity()),
        ),
        // The change log for printing and CSV.
        report("audit_journal", Section::Admin.reports(90)),
        // The report builder (`report_builder.custom_report`, «Звітність» 90) is placed by its
        // crate.
    ];
    out.shrink_to_fit();
    out
}

/// The «Створити» actions over core objects on the section workplaces: «Ручна операція» and
/// «Введення залишків» in «Головне», «Оборотно-сальдова відомість» and «Усі звіти» in «Звітність»,
/// «Закриття місяця і року» in «Закриття», the catalogs opened every day in «Довідники» (the index
/// under them lists some fifty by name). The numbering leaves places 1…2 of «Звітність» to the
/// regulated and financial reporting of their modules.
pub fn standard_actions() -> Vec<Action> {
    vec![
        Action::create::<ManualOperation>(Section::Main, 10).hint("проводки Дт/Кт вручну"),
        Action::create::<OpeningBalance>(Section::Main, 20)
            .hint("залишки на початок обліку в програмі"),
        Action::report(TrialBalance::CODE, Section::Reporting, 30)
            .hint("обороти й сальдо рахунків за період")
            .visible(Visibility::legal_entity()),
        Action::processor("reporting.allReports", Section::Reporting, 40)
            .hint("обрані першими, пошук за назвою"),
        Action::processor(
            crate::accounting::closing::sections::MONTH_PROCESSOR,
            Section::Closing,
            10,
        )
        .hint("кроки закриття, перевірка, перезакриття"),
        Action::catalog::<Counterparty>(Section::Catalogs, 10)
            .hint("покупці, постачальники та інші"),
        Action::catalog::<Item>(Section::Catalogs, 20).hint("товари, матеріали, послуги"),
        Action::catalog::<Contract>(Section::Catalogs, 30).hint("умови й строки розрахунків"),
        Action::catalog::<Employee>(Section::Catalogs, 40).hint("кадрові дані"),
        Action::catalog::<Warehouse>(Section::Catalogs, 50).hint("місця зберігання запасів"),
    ]
}

/// Registers the standard sections, the processors of the core screens, the default layout of the
/// core types and the actions of the core, in this order.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    for s in standard_sections() {
        app.menu(crate::app::Menu::section(s));
    }
    for p in standard_processors() {
        app.menu(crate::app::Menu::processor(p));
    }
    for (kind, code, placement) in default_layout() {
        app.place(kind, code, placement);
    }
    for a in standard_actions() {
        app.menu(crate::app::Menu::action(a));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::TestApp;

    #[test]
    fn standard_sections_are_thirteen_in_order() {
        let s = standard_sections();
        assert_eq!(s.len(), 13);
        assert_eq!(s.len(), Section::ALL.len());
        assert!(
            s.iter()
                .zip(Section::ALL)
                .all(|(meta, section)| meta.code == section.code())
        );
        assert!(s.windows(2).all(|w| w[0].order < w[1].order));
        let mut codes: Vec<&str> = s.iter().map(|x| x.code.as_str()).collect();
        codes.sort();
        codes.dedup();
        assert_eq!(codes.len(), 13);
    }

    /// Single-module sections do not belong to the core: an application without modules has neither
    /// «Виробництво» nor «Роздріб», and the order of the core sections keeps the gap 40 → 70 that
    /// their modules fill.
    #[test]
    fn the_core_registers_no_section_of_a_module() {
        let t = TestApp::new();
        let codes: Vec<&str> = t.app.sections().iter().map(|s| s.code.as_str()).collect();
        assert!(!codes.contains(&"production"), "{codes:?}");
        assert!(!codes.contains(&"retail"), "{codes:?}");
        let orders: Vec<u32> = t.app.sections().iter().map(|s| s.order).collect();
        assert!(!orders.contains(&50) && !orders.contains(&60), "{orders:?}");
    }

    /// The core places and runs only what the engine itself registers:
    /// in an application without modules every placement finds its type and every processor
    /// stays.
    #[test]
    fn the_core_layout_names_only_core_types() {
        let t = TestApp::new();
        for (kind, code, _) in default_layout() {
            let registered = match kind {
                ItemKind::Document => t.app.document_meta(code).is_some(),
                ItemKind::Catalog => t.app.catalog_meta(code).is_some(),
                ItemKind::Report => t.app.report_meta(code).is_some(),
            };
            assert!(registered, "{kind:?} `{code}` is not a type of the engine");
        }
        let kept: Vec<&str> = t.app.processors().map(|p| p.code.as_str()).collect();
        // The core's closing processors, the «Відповідність витрат класу 8» table of the costs,
        // then those of the core screens.
        let core: Vec<String> = crate::accounting::closing::sections::processors()
            .into_iter()
            .chain([crate::accounting::costs::mapping_processor()])
            .chain([crate::accounting::analytics::processor()])
            .chain(standard_processors())
            .map(|p| p.code)
            .collect();
        assert_eq!(kept, core);
        assert!(t.app.processors().all(|p| p.module == "engine"));
    }

    #[test]
    fn a_standard_processor_is_attributed_to_the_registering_module() {
        struct Vat;
        impl crate::app::Module for Vat {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("vat_test", "vat_test")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                let mut app = m.app().core();
                app.menu(crate::app::Menu::processor(standard_processor(
                    "vat.registry",
                    "Реєстр",
                    "vat",
                    10,
                )));
                app.menu(crate::app::Menu::processor(ProcessorMeta::new(
                    "vat.own", "Своя", "vat", 20,
                )));
            }
        }
        let t = TestApp::builder().module(Vat).build();
        let module = |code: &str| {
            t.app
                .processors()
                .find(|p| p.code == code)
                .map(|p| p.module.clone())
        };
        assert_eq!(module("vat.registry").as_deref(), Some("vat_test"));
        assert_eq!(module("vat.own").as_deref(), Some("vat_test"));
    }
}
