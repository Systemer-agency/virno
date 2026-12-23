//! The permissions of the accounting core: its special permissions and special bricks, the seed
//! roles it declares and the grant of individuals' cards to «Кадри» and «Зарплата». The targets a
//! module may name in a contribution, [`bricks`] and [`roles`], are constants here
//! (`engine::access::bricks`, `engine::access::roles`): only the core can construct them, so a
//! module can name only these.
//!
//! The section bricks (`cash_view`, `cash_work`, …) are not declared: the catalog generates them
//! from the placements (`engine::platform::access::catalog`). An «усі розділи» role (the chief
//! accountant, the manager) takes the bricks of every section of the build, module sections
//! included, without naming them.

use crate::accounting::assets::card::FixedAsset;
use crate::accounting::kinds::Organization;
use crate::accounting::reports::{
    AccountAnalysis, AccountCard, ChessSheet, EntriesJournal, GeneralLedger, JournalOrder,
    Register356, SubcontoAnalysis, SubcontoCard, TrialBalance,
};
use crate::app::CoreBuilder;
use crate::platform::access::{
    Brick, Bricks, CatAction, DocAction, Grant, Grants, Level, Part, Perm, ProcAction, RoleSeed,
    RoleSeeds, Special, Specials,
};
use crate::platform::meta::sections::Section;

/// The period lock date (`period.lock.set`). It belongs to the platform, whose method names it
/// (`platform::access::PERIOD_LOCK`).
pub const PERIOD_LOCK: Special = crate::platform::access::PERIOD_LOCK;
/// The accounting setup: the policy, the versions of the norms, the organizations, the wizard,
/// the chart, the transfer from BAS / 1С (`norms.versions.set` of the platform names it).
pub const SETUP: Special = crate::platform::access::SETUP;
/// The change journal of the whole database and the integrity of the books. It belongs to the
/// platform, whose `doc.repost` names it (`platform::access::AUDIT`).
pub const AUDIT: Special = crate::platform::access::AUDIT;
/// The users and roles of the database. It belongs to the platform, whose lock-out protection keeps
/// at least one person holding it (`platform::access::roles`).
pub const ADMIN_USERS: Special = crate::platform::access::ADMIN_USERS;
/// This database: its backups, restoring and resetting (the platform's `system.reset` names it).
pub const ADMIN_BASES: Special = crate::platform::access::ADMIN_BASES;
/// A version of a norm that touches closed months:
/// with `setup`, in the brick of whoever closes and reopens the months.
pub const NORM_CLOSED_PERIOD: Special = crate::platform::access::NORM_CLOSED_PERIOD;
/// The program settings: changing one or restoring its default.
pub const SETTINGS: Special = crate::platform::access::SETTINGS;
/// The shared report variants (`platform::access::REPORT_VARIANTS`); every work brick of a section
/// has this permission.
pub const REPORT_VARIANTS: Special = crate::platform::access::REPORT_VARIANTS;

/// The special bricks of the core a module may add its part to (`Grant::into_brick`).
pub mod bricks {
    use crate::platform::access::CoreBrick;

    /// Every user has it: the dashboard, the journal of operations, the interface settings, the
    /// help, the API description, and reading the chart of accounts, the norms, the program
    /// settings, the rates and the policy.
    pub const BASE: CoreBrick = CoreBrick::new("base");
    /// The reports of the general ledger.
    pub const GL_REPORTS: CoreBrick = CoreBrick::new("gl_reports");
    /// The manual operations and the opening balances.
    pub const MANUAL_ENTRIES: CoreBrick = CoreBrick::new("manual_entries");
    /// The closing of the period (not `closing`: the code of the module `mod-closing`).
    pub const PERIOD_CLOSING: CoreBrick = CoreBrick::new("period_closing");
    /// The period lock date.
    pub const PERIOD_LOCK: CoreBrick = CoreBrick::new("period_lock");
    /// The accounting setup.
    pub const SETUP: CoreBrick = CoreBrick::new("setup");
    /// The change journal and the integrity of the books.
    pub const AUDIT: CoreBrick = CoreBrick::new("audit");
    /// The users and the roles.
    pub const ADMIN_USERS: CoreBrick = CoreBrick::new("admin_users");
    /// This database.
    pub const ADMIN_BASES: CoreBrick = CoreBrick::new("admin_bases");
}

/// The core's seed roles to which a module may add its part (`Grant::into_role`).
pub mod roles {
    use crate::platform::access::CoreRole;

    pub const ADMINISTRATOR: CoreRole = CoreRole::new("administrator");
    /// The open role «Бухгалтер» of every build.
    pub const ACCOUNTANT: CoreRole = CoreRole::new("accountant");
    /// The open role «Лише перегляд» of every build.
    pub const VIEWER: CoreRole = CoreRole::new("viewer");
    pub const CHIEF_ACCOUNTANT: CoreRole = CoreRole::new("chief_accountant");
    pub const SYSTEM_ADMINISTRATOR: CoreRole = CoreRole::new("system_administrator");
    pub const MANAGER: CoreRole = CoreRole::new("manager");
    pub const SALES_ACCOUNTANT: CoreRole = CoreRole::new("sales_accountant");
    pub const PURCHASES_ACCOUNTANT: CoreRole = CoreRole::new("purchases_accountant");
    pub const TREASURER: CoreRole = CoreRole::new("treasurer");
    pub const PAYROLL_ACCOUNTANT: CoreRole = CoreRole::new("payroll_accountant");
    pub const HR_OFFICER: CoreRole = CoreRole::new("hr_officer");
    pub const VAT_ACCOUNTANT: CoreRole = CoreRole::new("vat_accountant");
    pub const TAX_ACCOUNTANT: CoreRole = CoreRole::new("tax_accountant");
    pub const ASSETS_ACCOUNTANT: CoreRole = CoreRole::new("assets_accountant");
    pub const INVENTORY_ACCOUNTANT: CoreRole = CoreRole::new("inventory_accountant");
}

/// View access to a processor of the core screens.
const fn screen(code: &'static str) -> Part {
    Part::Perm(Perm::processor(code, ProcAction::View))
}

/// The `base` brick. The chart of accounts, the norms, the settings, the rates and the policy are
/// read by everybody (their methods are public); the screens are here.
const BASE: Brick = Brick::new(
    bricks::BASE.code(),
    "Базовий доступ",
    &[
        screen("main.dashboard"),
        screen("main.journal"),
        screen("main.policy"),
        screen("main.accounts"),
        // Grants view access to the core's rates in «Банк і каса».
        Part::Perm(Perm::processor("cash.rates", ProcAction::View)),
        screen("catalogs.norms"),
        screen("admin.interface"),
        screen("admin.programSettings"),
        screen("admin.numbering"),
        screen("admin.referenceData"),
        screen("admin.developer"),
        screen("admin.help"),
        screen("admin.agentConnectScreen"),
        screen("admin.bugReportScreen"),
        screen("admin.apiDocsScreen"),
        // Choosing, reading and printing (when the build prints the card).
        Part::cat::<Organization>(Level::View),
        Part::Perm(Perm::report(
            crate::accounting::reports::policy_order::ACCOUNTING_POLICY,
        )),
    ],
);

/// The brick `gl_reports`: the reports of the general ledger and the registers of the journal-order
/// form. The report builder adds itself (its crate).
const GL_REPORTS: Brick = Brick::new(
    bricks::GL_REPORTS.code(),
    "Звіти ГК",
    &[
        Part::Perm(Perm::report(TrialBalance::CODE)),
        Part::Perm(Perm::report(AccountCard::CODE)),
        Part::Perm(Perm::report(AccountAnalysis::CODE)),
        Part::Perm(Perm::report(SubcontoAnalysis::CODE)),
        Part::Perm(Perm::report(SubcontoCard::CODE)),
        Part::Perm(Perm::report(ChessSheet::CODE)),
        Part::Perm(Perm::report(
            crate::accounting::reports::cost_objects::WipByCostObject::CODE,
        )),
        Part::Perm(Perm::report(
            crate::accounting::reports::cost_objects::TurnoversByCostObject::CODE,
        )),
        Part::Perm(Perm::report(EntriesJournal::CODE)),
        Part::Perm(Perm::report(JournalOrder::CODE)),
        Part::Perm(Perm::report(Register356::CODE)),
        Part::Perm(Perm::report(GeneralLedger::CODE)),
        Part::Perm(Perm::report("register_report")),
        Part::Perm(Perm::report(crate::report::REGISTER_RECONCILIATION)),
    ],
);

/// The `manual_entries` brick: the opening balances and manual operations; modules add their own
/// openings (`Grant::into_brick`).
const MANUAL_ENTRIES: Brick = Brick::new(
    bricks::MANUAL_ENTRIES.code(),
    "Ручні операції й введення залишків",
    &[
        Part::doc::<crate::accounting::docs::OpeningBalance>(Level::Work),
        Part::doc::<crate::accounting::docs::ManualOperation>(Level::Work),
        Part::doc::<crate::accounting::docs::PreStartTurnovers>(Level::Work),
    ],
);

/// The `period_closing` brick: the documents of «Закриття», closing and reopening months and
/// closing the year (`RUN` of «Закриття місяця і року», which the bricks of «Закриття» do not
/// grant: `restricted_run`), and the version of a norm in a closed period.
const PERIOD_CLOSING: Brick = Brick::new(
    bricks::PERIOD_CLOSING.code(),
    "Закриття періоду",
    &[
        Part::Section(Section::Closing, Level::Work),
        Part::Perm(Perm::processor(
            crate::accounting::closing::sections::MONTH_PROCESSOR,
            ProcAction::Run,
        )),
        Part::Perm(Perm::special(&NORM_CLOSED_PERIOD)),
    ],
);

/// The brick `period_lock`.
const PERIOD_LOCK_BRICK: Brick = Brick::new(
    bricks::PERIOD_LOCK.code(),
    "Дата заборони змін",
    &[Part::Perm(Perm::special(&PERIOD_LOCK))],
);

/// The brick `setup`: the policy, the versions of the norms, the settings of the program, the
/// organizations and the wizard.
const SETUP_BRICK: Brick = Brick::new(
    bricks::SETUP.code(),
    "Налаштування обліку",
    &[
        Part::Perm(Perm::special(&SETUP)),
        Part::Perm(Perm::special(&SETTINGS)),
        Part::cat::<Organization>(Level::Work),
        screen("main.setup"),
        // The draft of the wizard is written by its method (`setup.draft.set`).
        Part::Perm(Perm::processor("main.setup", ProcAction::Run)),
    ],
);

/// The brick `audit`.
const AUDIT_BRICK: Brick = Brick::new(
    bricks::AUDIT.code(),
    "Журнал змін і цілісність",
    &[
        Part::Perm(Perm::special(&AUDIT)),
        Part::Perm(Perm::report("audit_journal")),
        screen("admin.auditScreen"),
    ],
);

/// The brick `admin_users`.
const ADMIN_USERS_BRICK: Brick = Brick::new(
    bricks::ADMIN_USERS.code(),
    "Користувачі й ролі",
    &[
        Part::Perm(Perm::special(&ADMIN_USERS)),
        screen("admin.usersScreen"),
    ],
);

/// The brick `admin_bases` (the network access too).
const ADMIN_BASES_BRICK: Brick = Brick::new(
    bricks::ADMIN_BASES.code(),
    "Ця база",
    &[
        Part::Perm(Perm::special(&ADMIN_BASES)),
        screen("admin.bases"),
        screen("admin.networkScreen"),
    ],
);

/// A core brick in a role.
const fn core(b: crate::platform::access::CoreBrick) -> Part {
    Part::Core(b)
}

/// A core section brick in a role.
const fn section(s: Section, l: Level) -> Part {
    Part::Section(s, l)
}

/// The core's seed roles (following the common practice of dividing accounting into areas). Every
/// build, the open program included, seeds the open ones («Адміністратор», «Бухгалтер», «Лише
/// перегляд»); only a build with the Enterprise role set (`access::RoleSets`) seeds the roles of
/// the areas.
const SEEDS: &[RoleSeed] = &[
    RoleSeed::new(roles::ADMINISTRATOR.code(), "Адміністратор", &[])
        .description("Усі права, зокрема ті, що з'являться в нових версіях програми")
        .everything()
        .open(),
    // Grants all of accounting and no administration: every section at work level (documents with
    // their posting, catalogs, reports, processors, reporting forms), the GL reports, manual
    // operations and opening balances, closing and the period lock date, the change journal and
    // integrity, and the accounting setup (the policy, norm versions, organizations, the wizard).
    // It grants no users and roles, not this database, not the program settings (`SETTINGS`, which
    // the `setup` brick includes, so this role lists that brick's parts, not the brick).
    RoleSeed::new(
        roles::ACCOUNTANT.code(),
        "Бухгалтер",
        &[
            core(bricks::GL_REPORTS),
            core(bricks::MANUAL_ENTRIES),
            core(bricks::PERIOD_CLOSING),
            core(bricks::PERIOD_LOCK),
            core(bricks::AUDIT),
            Part::Perm(Perm::special(&SETUP)),
            Part::cat::<Organization>(Level::Work),
            screen("main.setup"),
            Part::Perm(Perm::processor("main.setup", ProcAction::Run)),
        ],
    )
    .description("Увесь облік: робота в усіх розділах, звіти ГК, ручні операції, закриття, налаштування обліку — без користувачів, бази й налаштувань програми")
    .every_section(Level::Work)
    .open(),
    // Grants read access to every accounting object and no write access at all (manual entries
    // included): every section at «перегляд» (read, choose, print the documents and catalogs, run
    // the section's reports, view the processors), the GL reports, and every other read permission
    // of «Бухгалтер» (manual operations and opening balances, the change journal, the
    // organizations).
    RoleSeed::new(
        roles::VIEWER.code(),
        "Лише перегляд",
        &[core(bricks::GL_REPORTS)],
    )
    .description("Перегляд і друк усього обліку: розділи, звіти ГК, ручні операції й початкові залишки, журнал змін — без змін і проведення")
    .every_section(Level::View)
    .reads_of(roles::ACCOUNTANT)
    .open(),
    RoleSeed::new(
        roles::CHIEF_ACCOUNTANT.code(),
        "Головний бухгалтер",
        &[
            core(bricks::GL_REPORTS),
            core(bricks::MANUAL_ENTRIES),
            core(bricks::PERIOD_CLOSING),
            core(bricks::PERIOD_LOCK),
            core(bricks::SETUP),
            core(bricks::AUDIT),
        ],
    )
    .description("Робота в усіх розділах, звіти ГК, ручні операції, закриття, налаштування")
    .every_section(Level::Work),
    RoleSeed::new(
        roles::SYSTEM_ADMINISTRATOR.code(),
        "Адміністратор системи",
        &[
            core(bricks::ADMIN_USERS),
            core(bricks::ADMIN_BASES),
            core(bricks::AUDIT),
        ],
    )
    .description("Користувачі, ролі, ця база й журнал змін — без облікових даних"),
    RoleSeed::new(
        roles::MANAGER.code(),
        "Керівник",
        &[core(bricks::GL_REPORTS)],
    )
    .description("Перегляд усіх розділів і звітів ГК")
    .every_section(Level::View),
    RoleSeed::new(
        roles::SALES_ACCOUNTANT.code(),
        "Бухгалтер з продажу",
        &[
            section(Section::Sales, Level::Work),
            section(Section::Inventory, Level::View),
        ],
    )
    .description("Робота з продажем, перегляд складу"),
    RoleSeed::new(
        roles::PURCHASES_ACCOUNTANT.code(),
        "Бухгалтер із закупівель",
        &[
            section(Section::Purchases, Level::Work),
            section(Section::Inventory, Level::View),
        ],
    )
    .description("Робота із закупівлею, перегляд складу"),
    RoleSeed::new(
        roles::TREASURER.code(),
        "Казначей (банк і каса)",
        &[
            section(Section::Cash, Level::Work),
            // Salary payments can be viewed and printed, never changed or posted. The grant goes by
            // capability, not by the type code.
            Part::by_cap::<crate::accounting::caps::refs::SalaryPayout>(DocAction::Read),
            Part::by_cap::<crate::accounting::caps::refs::SalaryPayout>(DocAction::Print),
        ],
    )
    .description("Робота в банку й касі; виплату зарплати — лише перегляд і друк"),
    RoleSeed::new(
        roles::PAYROLL_ACCOUNTANT.code(),
        "Бухгалтер із зарплати",
        &[
            section(Section::Payroll, Level::Work),
            section(Section::Hr, Level::View),
        ],
    )
    .description("Робота із зарплатою, перегляд кадрів"),
    RoleSeed::new(
        roles::HR_OFFICER.code(),
        "Кадровик",
        &[section(Section::Hr, Level::Work)],
    )
    .description("Робота з кадрами"),
    RoleSeed::new(
        roles::VAT_ACCOUNTANT.code(),
        "Бухгалтер з ПДВ",
        &[
            section(Section::Vat, Level::Work),
            section(Section::Sales, Level::View),
            section(Section::Purchases, Level::View),
        ],
    )
    .description("Робота з ПДВ, перегляд продажу й закупівлі"),
    RoleSeed::new(
        roles::TAX_ACCOUNTANT.code(),
        "Податковий бухгалтер",
        &[
            section(Section::Vat, Level::Work),
            section(Section::Reporting, Level::Work),
            core(bricks::GL_REPORTS),
            // Grants reading of the fixed asset cards (the card belongs to the core): for taking a
            // land or real estate tax object from an asset card (`localtax.taxObject.new`) and for
            // the tax base of the assets. As in BAS, this needs no work access to «Необоротні
            // активи».
            Part::Perm(Perm::catalog::<FixedAsset>(CatAction::Read)),
            // Grants view access to the organization's «Податковий статус», which the tax panels
            // open; entering it still requires work access to «Головне».
            Part::doc::<crate::accounting::tax_profile::status_doc::TaxStatus>(Level::View),
        ],
    )
    .description("Робота з ПДВ і звітністю, звіти ГК, перегляд карток основних засобів і податкового статусу"),
    RoleSeed::new(
        roles::ASSETS_ACCOUNTANT.code(),
        "Бухгалтер з ОЗ",
        &[section(Section::Assets, Level::Work)],
    )
    .description("Робота з основними засобами й нематеріальними активами"),
    RoleSeed::new(
        roles::INVENTORY_ACCOUNTANT.code(),
        "Бухгалтер складу",
        &[section(Section::Inventory, Level::Work)],
    )
    .description("Робота зі складом"),
];

/// The cards of individuals are listed only in «Довідники», and that listing grants no permission
/// for them: the «Кадри» and «Зарплата» bricks grant it, and the menu does not change.
const PERSON_TO_HR_WORK: Grant = Grant::into_section(
    Section::Hr,
    Level::Work,
    &[Part::cat::<crate::accounting::people::person::Person>(
        Level::Work,
    )],
);
const PERSON_TO_HR_VIEW: Grant = Grant::into_section(
    Section::Hr,
    Level::View,
    &[Part::cat::<crate::accounting::people::person::Person>(
        Level::View,
    )],
);
const PERSON_TO_PAYROLL_VIEW: Grant = Grant::into_section(
    Section::Payroll,
    Level::View,
    &[Part::cat::<crate::accounting::people::person::Person>(
        Level::View,
    )],
);

/// Registers the permissions of the core: its special permissions, bricks, roles of the seed and
/// grants.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    for s in [
        PERIOD_LOCK,
        SETUP,
        AUDIT,
        ADMIN_USERS,
        ADMIN_BASES,
        NORM_CLOSED_PERIOD,
        SETTINGS,
        REPORT_VARIANTS,
    ] {
        app.contribute::<Specials>(s);
    }
    for b in [
        BASE,
        GL_REPORTS,
        MANUAL_ENTRIES,
        PERIOD_CLOSING,
        PERIOD_LOCK_BRICK,
        SETUP_BRICK,
        AUDIT_BRICK,
        ADMIN_USERS_BRICK,
        ADMIN_BASES_BRICK,
    ] {
        app.contribute::<Bricks>(b);
    }
    for r in SEEDS {
        app.contribute::<RoleSeeds>(*r);
    }
    for g in [PERSON_TO_HR_WORK, PERSON_TO_HR_VIEW, PERSON_TO_PAYROLL_VIEW] {
        app.contribute::<Grants>(g);
    }
}
