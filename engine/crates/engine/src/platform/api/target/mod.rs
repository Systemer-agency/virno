//! Interface targets: a screen of the program named as data rather than as an address. An agent
//! says «the journal of the sales invoices», «the report «Оборотно-сальдова відомість» for October,
//! formed», «the option of the accounting policy `inventory.costMethod`», and the client knows
//! which of its routes that is. The server knows just one client route, `/#/open?t=<target>`
//! ([`link`]), and the rules «does it exist» and «may the caller see it» ([`resolve`]); it does not
//! know the client's table of addresses.
//!
//! [`Target`] is a closed set of kinds, each with exactly the fields the client needs to open its
//! screen. A new kind does not compile until [`Target::kind`] names it, [`Kind::fields`] declares
//! its fields (the single table the validation, the API schema and the labels come from) and
//! [`resolve`] decides whether it exists and is visible (every `match` here is exhaustive).
//!
//! Some screens have an address but are not targets: the login and the first user (outside a
//! database) with the list of databases and a new database (the server level), and the pages of the
//! API description below its overview. The module screens (`/vat?tab=registry`, `/hr/staffing`) are
//! the processors that open them ([`Target::Processor`], `ProcessorMeta::route`).

pub mod link;
pub mod resolve;
pub mod screens;

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Id, Period};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::app::App;
use crate::error::FieldError;
use crate::usecase::InputCtx;

/// A screen of the program (the API's `Target`: a union tagged by `kind`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
pub enum Target {
    /// «Робочий стіл».
    Dashboard,
    /// The document journal of one type, or of every type in a section that the caller can read
    /// (`section`); without either, «Журнал операцій» (all of them). It is filtered by state
    /// (`status`), dates (`from`, `to`), postable types (`postable: true`) and the deletion mark
    /// (`includeDeleted: false` leaves out the marked ones) when these are given. The filters are
    /// optional, and a target without them is the plain journal. A section's «Непроведені
    /// документи» is `{section, status: DRAFT, postable: true, includeDeleted: false, from, to}`,
    /// the same documents that closing names as not posted.
    DocumentJournal {
        #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
        doc_type: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        status: Option<JournalStatus>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from: Option<NaiveDate>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        to: Option<NaiveDate>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        postable: Option<bool>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        include_deleted: Option<bool>,
    },
    /// A stored document.
    Document { id: Id },
    /// The form of a new document of a type, also «ввести на підставі» of a document.
    NewDocument {
        #[serde(rename = "type")]
        doc_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        based_on: Option<Id>,
    },
    /// A catalog's list.
    Catalog {
        #[serde(rename = "type")]
        catalog_type: String,
    },
    /// A catalog item's card.
    CatalogItem {
        #[serde(rename = "type")]
        catalog_type: String,
        id: Id,
    },
    /// The card of a new item of a catalog: in a group, a new group, a copy of an item.
    NewCatalogItem {
        #[serde(rename = "type")]
        catalog_type: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<Id>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        group: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        copy_of: Option<Id>,
    },
    /// A report with its params (scalars, named as in `api.schema {ref: "report:<code>"}`); with
    /// `run`, it is formed at once.
    Report {
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        params: Option<BTreeMap<String, Value>>,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        run: bool,
    },
    /// The page of a section of the menu (`meta.sections`).
    Section { code: String },
    /// A section's processor (`meta.sections`, items `PROCESSOR`): its screen, or the form of its
    /// method. It takes a month (`period`) only when the screen shows one
    /// (`ProcessorMeta::on_month`, `onMonth` of the item); for example, «Розрахувати зарплату»
    /// opens on the first month of «Зарплату не нараховано», not on the working period. A month for
    /// any other processor makes a target that does not exist ([`resolve`]).
    Processor {
        code: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        period: Option<Period>,
    },
    /// «Регламентована звітність» on a form, for a period, in a state, of a document.
    Regform {
        form: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        period: Option<Period>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        state: Option<RegformState>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        document: Option<Id>,
    },
    /// «Закриття місяця і року» on a month or a year.
    Closing {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        period: Option<Period>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        year: Option<i32>,
    },
    /// «План рахунків».
    ChartOfAccounts,
    /// A tab of «Налаштування», on an option of the policy, a norm or a setting.
    Settings(Settings),
    /// A page of «Можливості програми», at a heading.
    HelpPage {
        page: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        anchor: Option<String>,
    },
    /// «Журнал змін» filtered by a user or an object.
    AuditJournal {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        user: Option<Id>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        entity_id: Option<String>,
    },
}

/// The state of the documents a journal shows (`doc.list {status}`): the codes of
/// [`DocStatus`](crate::document::DocStatus).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum JournalStatus {
    /// Not posted («Непроведені»).
    #[value(code = crate::document::DocStatus::Draft.code())]
    Draft,
    /// Posted.
    #[value(code = crate::document::DocStatus::Posted.code())]
    Posted,
}

/// The state of a package of a regulated report the client opens (the state of a declaration of
/// the ДПС: the codes `regforms` builds the package by).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, crate::CodeEnum)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RegformState {
    /// «Звітний».
    #[value(code = "ORIGINAL", label = "Звітний")]
    Original,
    /// «Звітний новий».
    #[value(code = "NEW", label = "Звітний новий")]
    New,
    /// «Уточнюючий».
    #[value(code = "CLARIFYING", label = "Уточнюючий")]
    Clarifying,
}

/// A «Налаштування» tab (`tab`) with what it opens at.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "tab",
    rename_all = "SCREAMING_SNAKE_CASE",
    rename_all_fields = "camelCase"
)]
pub enum Settings {
    /// «Період і облікова політика», on an option (`<section>.<option>` of `meta.policyOptions`).
    Accounting {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        option: Option<String>,
    },
    /// «Курси валют» of a currency (`USD`).
    Rates {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        currency: Option<String>,
    },
    /// «Норми законодавства» on a norm (`norms.list`), on a date.
    Norms {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        norm: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        date: Option<NaiveDate>,
    },
    /// «Налаштування програми» on a setting (`settings.list`).
    Program {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        setting: Option<String>,
    },
    /// «Інтерфейс».
    Interface,
    /// «Мережевий доступ».
    Network,
    /// «Повідомлення про проблему».
    BugReports,
    /// «Довідкові дані»: the reference data packs and their sets in the database.
    ReferenceData,
    /// «База даних» (and «Для розробника»).
    General,
}

/// The kind of a target: the value of `kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Dashboard,
    DocumentJournal,
    Document,
    NewDocument,
    Catalog,
    CatalogItem,
    NewCatalogItem,
    Report,
    Section,
    Processor,
    Regform,
    Closing,
    ChartOfAccounts,
    Settings,
    HelpPage,
    AuditJournal,
}

/// The rule for the value of a target field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rule {
    /// A code of the model (`trade.sales_invoice`, `J0200126`, `admin.usersScreen`): Latin
    /// letters, digits, `_` and `.`, at most [`CODE_MAX`] characters.
    Code,
    /// A letter code of a currency (ISO 4217, `USD`).
    Currency,
    /// A help page id (`sales`, `19-admin`).
    Page,
    /// An anchor of a heading of the help (`doc-trade.sales_invoice`, `нарахування-зарплати`):
    /// letters (Cyrillic too), digits, `.`, `_`, `-`.
    Anchor,
    /// An object kind in the journal of changes (`document`).
    Entity,
    /// An object id in the journal of changes (a UUID or a code).
    EntityId,
    /// A UUID (`Id`).
    Id,
    /// A month `YYYY-MM` (`Period`).
    Period,
    /// A date `YYYY-MM-DD` (`Date`).
    Date,
    /// `true` / `false`.
    Flag,
    /// A calendar year.
    Year,
    /// An object of scalars: the params of a report.
    Params,
    /// One of the values.
    OneOf(&'static [&'static str]),
}

/// A field of a target kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Field {
    pub name: &'static str,
    pub rule: Rule,
    pub required: bool,
    /// What it is, in Ukrainian (the schema of the API).
    pub description: &'static str,
    /// The «Налаштування» tab the field belongs to (`SETTINGS`); `None` for any.
    pub tab: Option<&'static str>,
}

/// The maximum length of a code in a field.
pub const CODE_MAX: u64 = 100;

/// The maximum length of the text in a report param.
pub const PARAM_MAX: usize = 200;

/// The longest link of a target (`/#/open?t=…`): longer ones break in proxies and messengers.
pub const LINK_MAX: usize = 2000;

/// The code patterns (LIVR `like`, JSON Schema `pattern`).
const CODE_PATTERN: &str = "^[A-Za-z][A-Za-z0-9_.]*$";
const CURRENCY_PATTERN: &str = "^[A-Za-z]{3}$";
const PAGE_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9_.-]*$";
// The Cyrillic block by its letters (the `like` of LIVR has no classes of Unicode).
const ANCHOR_PATTERN: &str = "^[0-9A-Za-zЀ-ӿ][0-9A-Za-zЀ-ӿ._-]*$";
const ENTITY_PATTERN: &str = "^[A-Z][A-Z_]*$";
const ENTITY_ID_PATTERN: &str = "^[A-Za-z0-9][A-Za-z0-9._:-]*$";

/// The most targets one call resolves.
pub const MAX_TARGETS: usize = 50;

/// The method params whose schema is a list of [`Target`] (`(method, param)`).
pub const TARGET_PARAMS: &[(&str, &str)] = &[("ui.target.resolve", "targets")];

/// A [`Settings`] tab without what it opens at: the values of `tab` in `SETTINGS`, in the order of
/// the «Налаштування» tabs (the serialization tag of [`Settings`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum SettingsTab {
    #[value(code = "GENERAL")]
    General,
    #[value(code = "ACCOUNTING")]
    Accounting,
    #[value(code = "NORMS")]
    Norms,
    #[value(code = "PROGRAM")]
    Program,
    #[value(code = "RATES")]
    Rates,
    #[value(code = "INTERFACE")]
    Interface,
    #[value(code = "NETWORK")]
    Network,
    #[value(code = "BUG_REPORTS")]
    BugReports,
    #[value(code = "REFERENCE_DATA")]
    ReferenceData,
}

impl Settings {
    /// The tab the target opens.
    pub fn tab(&self) -> SettingsTab {
        match self {
            Settings::General => SettingsTab::General,
            Settings::Accounting { .. } => SettingsTab::Accounting,
            Settings::Norms { .. } => SettingsTab::Norms,
            Settings::Program { .. } => SettingsTab::Program,
            Settings::Rates { .. } => SettingsTab::Rates,
            Settings::Interface => SettingsTab::Interface,
            Settings::Network => SettingsTab::Network,
            Settings::BugReports => SettingsTab::BugReports,
            Settings::ReferenceData => SettingsTab::ReferenceData,
        }
    }
}

const fn req(name: &'static str, rule: Rule, description: &'static str) -> Field {
    Field {
        name,
        rule,
        required: true,
        description,
        tab: None,
    }
}

const fn opt(name: &'static str, rule: Rule, description: &'static str) -> Field {
    Field {
        name,
        rule,
        required: false,
        description,
        tab: None,
    }
}

const fn of_tab(name: &'static str, rule: Rule, tab: &'static str, d: &'static str) -> Field {
    Field {
        name,
        rule,
        required: false,
        description: d,
        tab: Some(tab),
    }
}

impl Kind {
    /// All kinds, in schema order.
    pub const ALL: [Kind; 16] = [
        Kind::Dashboard,
        Kind::DocumentJournal,
        Kind::Document,
        Kind::NewDocument,
        Kind::Catalog,
        Kind::CatalogItem,
        Kind::NewCatalogItem,
        Kind::Report,
        Kind::Section,
        Kind::Processor,
        Kind::Regform,
        Kind::Closing,
        Kind::ChartOfAccounts,
        Kind::Settings,
        Kind::HelpPage,
        Kind::AuditJournal,
    ];

    /// The value of `kind`.
    pub const fn code(self) -> &'static str {
        match self {
            Kind::Dashboard => "DASHBOARD",
            Kind::DocumentJournal => "DOCUMENT_JOURNAL",
            Kind::Document => "DOCUMENT",
            Kind::NewDocument => "NEW_DOCUMENT",
            Kind::Catalog => "CATALOG",
            Kind::CatalogItem => "CATALOG_ITEM",
            Kind::NewCatalogItem => "NEW_CATALOG_ITEM",
            Kind::Report => "REPORT",
            Kind::Section => "SECTION",
            Kind::Processor => "PROCESSOR",
            Kind::Regform => "REGFORM",
            Kind::Closing => "CLOSING",
            Kind::ChartOfAccounts => "CHART_OF_ACCOUNTS",
            Kind::Settings => "SETTINGS",
            Kind::HelpPage => "HELP_PAGE",
            Kind::AuditJournal => "AUDIT_JOURNAL",
        }
    }

    /// The kind for a value of `kind`.
    pub fn parse(code: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|k| k.code() == code)
    }

    /// What the screen is, in Ukrainian (the title of its branch of the schema).
    pub const fn label(self) -> &'static str {
        match self {
            Kind::Dashboard => "Робочий стіл",
            Kind::DocumentJournal => {
                "Журнал документів типу чи розділу (без type і section — «Журнал операцій»)"
            }
            Kind::Document => "Документ",
            Kind::NewDocument => "Новий документ типу, також «на підставі»",
            Kind::Catalog => "Довідник",
            Kind::CatalogItem => "Елемент довідника",
            Kind::NewCatalogItem => "Новий елемент довідника",
            Kind::Report => "Звіт з параметрами; run — сформувати одразу",
            Kind::Section => "Розділ меню (meta.sections)",
            Kind::Processor => "Обробка розділу (meta.sections, пункт PROCESSOR)",
            Kind::Regform => "Регламентована звітність: форма за період",
            Kind::Closing => "Закриття місяця і року",
            Kind::ChartOfAccounts => "План рахунків",
            Kind::Settings => "Вкладка налаштувань: опція політики, норма, налаштування програми",
            Kind::HelpPage => "Сторінка довідки «Можливості програми» з якорем",
            Kind::AuditJournal => "Журнал змін з фільтром",
        }
    }

    /// The kind's fields besides `kind`: the single table that validation, the API schema and the
    /// message labels come from.
    pub const fn fields(self) -> &'static [Field] {
        match self {
            Kind::Dashboard | Kind::ChartOfAccounts => const { &[] },
            Kind::DocumentJournal => {
                const {
                    &[
                        opt(
                            "type",
                            Rule::Code,
                            "Код типу документа (meta.documentTypes)",
                        ),
                        opt(
                            "section",
                            Rule::Code,
                            "Код розділу (meta.sections): документи всіх його типів, які викликач може читати; не разом з type",
                        ),
                        opt(
                            "status",
                            Rule::OneOf(<JournalStatus as crate::codes::CodeEnum>::CODES),
                            "Стан документів: DRAFT — непроведені, POSTED — проведені",
                        ),
                        opt("from", Rule::Date, "Документи з дати"),
                        opt("to", Rule::Date, "Документи по дату"),
                        opt(
                            "postable",
                            Rule::Flag,
                            "true — лише види документів, що проводяться (postable у meta.documentTypes)",
                        ),
                        opt(
                            "includeDeleted",
                            Rule::Flag,
                            "false — без документів з позначкою на вилучення (як doc.list)",
                        ),
                    ]
                }
            }
            Kind::Document => const { &[req("id", Rule::Id, "Документ")] },
            Kind::NewDocument => {
                const {
                    &[
                        req(
                            "type",
                            Rule::Code,
                            "Код типу документа (meta.documentTypes)",
                        ),
                        opt(
                            "basedOn",
                            Rule::Id,
                            "Документ-підстава («ввести на підставі»)",
                        ),
                    ]
                }
            }
            Kind::Catalog => {
                const {
                    &[req(
                        "type",
                        Rule::Code,
                        "Код типу довідника (meta.catalogTypes)",
                    )]
                }
            }
            Kind::CatalogItem => {
                const {
                    &[
                        req("type", Rule::Code, "Код типу довідника (meta.catalogTypes)"),
                        req("id", Rule::Id, "Елемент довідника"),
                    ]
                }
            }
            Kind::NewCatalogItem => {
                const {
                    &[
                        req("type", Rule::Code, "Код типу довідника (meta.catalogTypes)"),
                        opt("parent", Rule::Id, "Група, у якій створити"),
                        opt("group", Rule::Flag, "Створити групу, а не елемент"),
                        opt("copyOf", Rule::Id, "Елемент, копію якого створити"),
                    ]
                }
            }
            Kind::Report => {
                const {
                    &[
                        req("code", Rule::Code, "Код звіту (meta.reports)"),
                        opt(
                            "params",
                            Rule::Params,
                            "Параметри звіту — скаляри за іменами api.schema {ref: \"report:<code>\"}",
                        ),
                        opt("run", Rule::Flag, "Сформувати одразу"),
                    ]
                }
            }
            Kind::Section => {
                const { &[req("code", Rule::Code, "Код розділу (meta.sections)")] }
            }
            Kind::Processor => {
                const {
                    &[
                        req("code", Rule::Code, "Код обробки (meta.sections)"),
                        opt(
                            "period",
                            Rule::Period,
                            "Місяць, на якому відкрити екран обробки (лише обробки з onMonth у meta.sections; без нього — робочий період)",
                        ),
                    ]
                }
            }
            Kind::Regform => {
                const {
                    &[
                        req("form", Rule::Code, "Код форми (regforms.form.list)"),
                        opt("period", Rule::Period, "Звітний період"),
                        opt(
                            "state",
                            Rule::OneOf(<RegformState as crate::codes::CodeEnum>::CODES),
                            "Стан: звітний, звітний новий, уточнюючий",
                        ),
                        opt(
                            "document",
                            Rule::Id,
                            "Документ форми, що подається за документом",
                        ),
                    ]
                }
            }
            Kind::Closing => {
                const {
                    &[
                        opt("period", Rule::Period, "Місяць"),
                        opt("year", Rule::Year, "Рік (без period)"),
                    ]
                }
            }
            Kind::Settings => {
                const {
                    &[
                        req(
                            "tab",
                            Rule::OneOf(<SettingsTab as crate::codes::CodeEnum>::CODES),
                            "Вкладка налаштувань",
                        ),
                        of_tab(
                            "option",
                            Rule::Code,
                            "ACCOUNTING",
                            "Опція облікової політики <section>.<option> (meta.policyOptions)",
                        ),
                        of_tab(
                            "currency",
                            Rule::Currency,
                            "RATES",
                            "Літерний код валюти (USD)",
                        ),
                        of_tab("norm", Rule::Code, "NORMS", "Код норми (norms.list)"),
                        of_tab("date", Rule::Date, "NORMS", "Дата, на яку показати норму"),
                        of_tab(
                            "setting",
                            Rule::Code,
                            "PROGRAM",
                            "Код налаштування програми (settings.list)",
                        ),
                    ]
                }
            }
            Kind::HelpPage => {
                const {
                    &[
                        req("page", Rule::Page, "Ідентифікатор сторінки довідки"),
                        opt("anchor", Rule::Anchor, "Якір заголовка на сторінці"),
                    ]
                }
            }
            Kind::AuditJournal => {
                const {
                    &[
                        opt("user", Rule::Id, "Користувач"),
                        opt("entity", Rule::Entity, "Вид об'єкта"),
                        opt("entityId", Rule::EntityId, "Ідентифікатор об'єкта"),
                    ]
                }
            }
        }
    }

    /// The field `name` of the kind.
    pub fn field(self, name: &str) -> Option<&'static Field> {
        self.fields().iter().find(|f| f.name == name)
    }
}

/// Target field labels for validation messages ([`InputCtx`]).
const FIELD_LABELS: &[(&str, &str)] = &[
    ("kind", "Вид цілі"),
    ("type", "Тип"),
    ("id", "Ідентифікатор"),
    ("basedOn", "Документ-підстава"),
    ("parent", "Група"),
    ("group", "Група замість елемента"),
    ("copyOf", "Копія елемента"),
    ("code", "Код"),
    ("params", "Параметри звіту"),
    ("run", "Сформувати одразу"),
    ("form", "Форма"),
    ("period", "Період"),
    ("state", "Стан"),
    ("document", "Документ"),
    ("year", "Рік"),
    ("tab", "Вкладка"),
    ("option", "Опція політики"),
    ("currency", "Валюта"),
    ("norm", "Норма"),
    ("date", "Дата"),
    ("setting", "Налаштування"),
    ("page", "Сторінка довідки"),
    ("anchor", "Якір"),
    ("user", "Користувач"),
    ("entity", "Вид об'єкта"),
    ("entityId", "Ідентифікатор об'єкта"),
    ("section", "Розділ"),
    ("status", "Стан документів"),
    ("from", "Початок періоду"),
    ("to", "Кінець періоду"),
    ("postable", "Лише ті, що проводяться"),
    ("includeDeleted", "З позначкою на вилучення"),
];

impl Rule {
    /// The LIVR rules of the value (after `required`); `Code` is also the rule for the document
    /// type code in `meta.documentTypes {code}`.
    pub(crate) fn livr(self) -> Value {
        match self {
            Rule::Code => json!(["string", {"max_length": CODE_MAX}, {"like": CODE_PATTERN}]),
            Rule::Currency => json!(["string", {"like": CURRENCY_PATTERN}]),
            Rule::Page => json!(["string", {"max_length": CODE_MAX}, {"like": PAGE_PATTERN}]),
            Rule::Anchor => {
                json!(["string", {"max_length": 2 * CODE_MAX}, {"like": ANCHOR_PATTERN}])
            }
            Rule::Entity => json!(["string", {"max_length": 50}, {"like": ENTITY_PATTERN}]),
            Rule::EntityId => {
                json!(["string", {"max_length": CODE_MAX}, {"like": ENTITY_ID_PATTERN}])
            }
            Rule::Id => json!("uuid"),
            Rule::Period => json!("period"),
            Rule::Date => json!("date"),
            Rule::Flag => json!("boolean"),
            Rule::Year => json!(["integer", {"number_between": [1990, 2200]}]),
            Rule::Params => json!("any_object"),
            Rule::OneOf(values) => json!({"one_of": values}),
        }
    }

    /// The JSON Schema (draft-07) of the value.
    fn schema(self) -> Value {
        let component = crate::platform::api::openrpc::livr::component;
        match self {
            Rule::Code => json!({"type": "string", "maxLength": CODE_MAX, "pattern": CODE_PATTERN}),
            Rule::Currency => json!({"type": "string", "pattern": CURRENCY_PATTERN}),
            Rule::Page => json!({"type": "string", "maxLength": CODE_MAX, "pattern": PAGE_PATTERN}),
            Rule::Anchor => {
                json!({"type": "string", "maxLength": 2 * CODE_MAX, "pattern": ANCHOR_PATTERN})
            }
            Rule::Entity => json!({"type": "string", "maxLength": 50, "pattern": ENTITY_PATTERN}),
            Rule::EntityId => {
                json!({"type": "string", "maxLength": CODE_MAX, "pattern": ENTITY_ID_PATTERN})
            }
            Rule::Id => component("Id"),
            Rule::Period => component("Period"),
            Rule::Date => component("Date"),
            Rule::Flag => json!({"type": "boolean"}),
            Rule::Year => json!({"type": "integer", "minimum": 1990, "maximum": 2200}),
            Rule::Params => json!({
                "type": "object",
                "description": "за схемою параметрів звіту api.schema {ref: \"report:<code>\"}",
                "additionalProperties": {"type": ["string", "number", "boolean"], "maxLength": PARAM_MAX},
            }),
            Rule::OneOf(values) => json!({"type": "string", "enum": values}),
        }
    }
}

impl Field {
    /// The LIVR rules of the field.
    fn livr(&self) -> Value {
        let rules = self.rule.livr();
        if !self.required {
            return rules;
        }
        let mut out = vec![json!("required")];
        if let Value::Array(list) = rules {
            out.extend(list);
        } else {
            out.push(rules);
        }
        Value::Array(out)
    }
}

impl Kind {
    /// The LIVR schema of a target of the kind (without `kind`).
    fn livr(self) -> Value {
        Value::Object(
            self.fields()
                .iter()
                .map(|f| (f.name.to_string(), f.livr()))
                .collect(),
        )
    }

    /// The kind's branch in the `Target` schema.
    fn schema(self) -> Value {
        let mut properties = Map::new();
        properties.insert("kind".into(), json!({"const": self.code()}));
        let mut required = vec![json!("kind")];
        for f in self.fields() {
            let mut s = f.rule.schema();
            let description = match f.tab {
                Some(tab) => format!("{} (лише з tab: {tab})", f.description),
                None => f.description.to_string(),
            };
            if let Some(m) = s.as_object_mut() {
                if m.contains_key("$ref") {
                    s = json!({"allOf": [s], "description": description});
                } else {
                    m.insert("description".into(), json!(description));
                }
            }
            properties.insert(f.name.to_string(), s);
            if f.required {
                required.push(json!(f.name));
            }
        }
        json!({
            "type": "object",
            "title": self.label(),
            "required": required,
            "properties": properties,
            "additionalProperties": false,
        })
    }
}

/// The component `Target` of the OpenRPC document: the tagged union by `kind`.
pub fn schema() -> Value {
    json!({
        "title": "Ціль інтерфейсу",
        "description": "Екран програми як дані: kind і поля, потрібні клієнтові, щоб його відкрити. Чи існує, чи доступний викликачеві, підпис і посилання <адреса сервера>/#/open?t=… — ui.target.resolve; знайдені api.search мають target",
        "oneOf": Kind::ALL.iter().map(|k| k.schema()).collect::<Vec<_>>(),
    })
}

impl Target {
    /// The document journal of type `doc_type` (without it, «Журнал операцій»), unfiltered.
    pub fn journal(doc_type: Option<String>) -> Target {
        Target::DocumentJournal {
            doc_type,
            section: None,
            status: None,
            from: None,
            to: None,
            postable: None,
            include_deleted: None,
        }
    }

    /// The kind of the target.
    pub fn kind(&self) -> Kind {
        match self {
            Target::Dashboard => Kind::Dashboard,
            Target::DocumentJournal { .. } => Kind::DocumentJournal,
            Target::Document { .. } => Kind::Document,
            Target::NewDocument { .. } => Kind::NewDocument,
            Target::Catalog { .. } => Kind::Catalog,
            Target::CatalogItem { .. } => Kind::CatalogItem,
            Target::NewCatalogItem { .. } => Kind::NewCatalogItem,
            Target::Report { .. } => Kind::Report,
            Target::Section { .. } => Kind::Section,
            Target::Processor { .. } => Kind::Processor,
            Target::Regform { .. } => Kind::Regform,
            Target::Closing { .. } => Kind::Closing,
            Target::ChartOfAccounts => Kind::ChartOfAccounts,
            Target::Settings(_) => Kind::Settings,
            Target::HelpPage { .. } => Kind::HelpPage,
            Target::AuditJournal { .. } => Kind::AuditJournal,
        }
    }

    /// The target as JSON (`{kind, …}`, the fields in the order of the type, the unset ones
    /// left out): what the API returns and [`link`] encodes.
    pub fn to_json(&self) -> Value {
        // saturate: a closed type of strings, ids, dates and maps of JSON values, so serialization
        // cannot fail
        serde_json::to_value(self).unwrap_or(Value::Null)
    }

    /// Parses a target from its JSON, reporting every problem at once (paths relative to the
    /// target: `type`, `params`): not an object, a missing or unknown `kind`, an unknown field, a
    /// field of another tab, a value in the wrong format.
    pub fn parse(value: &Value, app: &App) -> Result<Target, Vec<FieldError>> {
        let Some(map) = value.as_object() else {
            return Err(vec![FieldError::new(
                "",
                "Ціль має бути об'єктом {kind, …}",
            )]);
        };
        let kind = match map.get("kind") {
            None | Some(Value::Null) => {
                return Err(vec![FieldError::new(
                    "kind",
                    format!("Не заповнено поле «Вид цілі». Види: {}", kinds_text()),
                )]);
            }
            Some(Value::String(code)) => match Kind::parse(code) {
                Some(k) => k,
                None => {
                    return Err(vec![FieldError::new(
                        "kind",
                        format!("Невідомий вид цілі «{code}». Види: {}", kinds_text()),
                    )]);
                }
            },
            Some(_) => {
                return Err(vec![FieldError::new(
                    "kind",
                    format!(
                        "Поле «Вид цілі»: очікується текст, один з: {}",
                        kinds_text()
                    ),
                )]);
            }
        };
        let mut errors: Vec<FieldError> = Vec::new();
        let names: Vec<&str> = kind.fields().iter().map(|f| f.name).collect();
        for key in map.keys().filter(|k| *k != "kind") {
            if kind.field(key).is_none() {
                let known = if names.is_empty() {
                    "полів немає".to_string()
                } else {
                    format!("поля: {}", names.join(", "))
                };
                errors.push(FieldError::new(
                    key.as_str(),
                    format!("Невідоме поле «{key}» цілі {}: {known}", kind.code()),
                ));
            }
        }
        let schema = kind.livr();
        let mut data = map.clone();
        data.remove("kind");
        let data = Value::Object(data);
        match crate::usecase::rules::validator(&schema) {
            Ok(v) => {
                if let Err(e) = v.validate(&data) {
                    errors.extend(
                        InputCtx::new(app, FIELD_LABELS)
                            .field_errors(&e, &schema, &data)
                            .into_iter()
                            .map(|fe| expected_format(kind, fe)),
                    );
                }
            }
            Err(e) => errors.push(FieldError::new("", e.to_string())),
        }
        if kind == Kind::Settings
            && let Some(tab) = map.get("tab").and_then(Value::as_str)
        {
            for f in kind.fields() {
                if let Some(own) = f.tab
                    && own != tab
                    && map.get(f.name).is_some_and(|v| !v.is_null())
                {
                    errors.push(FieldError::new(
                        f.name,
                        format!("Поле «{}» — лише з вкладкою tab: {own}", label_of(f.name)),
                    ));
                }
            }
        }
        let given = |k: &str| map.get(k).is_some_and(|v| !v.is_null());
        if kind == Kind::DocumentJournal && given("type") && given("section") {
            errors.push(FieldError::new(
                "section",
                "Журнал відкривається за типом документа (type) або за розділом (section), не за обома",
            ));
        }
        if kind == Kind::DocumentJournal
            && let (Some(from), Some(to)) = (
                map.get("from").and_then(Value::as_str),
                map.get("to").and_then(Value::as_str),
            )
            && from > to
        {
            errors.push(FieldError::new(
                "to",
                "Кінець періоду журналу не може бути раніше за початок",
            ));
        }
        if kind == Kind::Closing && given("period") && given("year") {
            errors.push(FieldError::new(
                "year",
                "Закриття відкривається на місяці (period) або на році (year), не на обох",
            ));
        }
        let mut params_out: Option<Map<String, Value>> = None;
        if kind == Kind::Report
            && let Some(Value::Object(params)) = map.get("params")
        {
            let code = map.get("code").and_then(Value::as_str);
            params_out = report_params(app, code, params, &mut errors);
        }
        if !errors.is_empty() {
            return Err(errors);
        }
        let mut value = value.clone();
        // The params as the schema of the report reads them (`1.0` and `1` are one value).
        if let (Some(p), Some(m)) = (params_out, value.as_object_mut()) {
            m.insert("params".into(), Value::Object(p));
        }
        let target = serde_json::from_value::<Target>(value)
            .map_err(|e| {
                vec![FieldError::new(
                    "",
                    format!(
                        "Ціль {}: {}",
                        kind.code(),
                        crate::error::invalid_params_text(&e)
                    ),
                )]
            })?
            .normalized();
        let length = link::link(&target).len();
        if length > LINK_MAX {
            return Err(vec![FieldError::new(
                "",
                format!("Ціль задовга: посилання {length} символів, межа {LINK_MAX}"),
            )]);
        }
        Ok(target)
    }

    /// The canonical form of a target (an empty `params` counts as none, a currency code is in
    /// capitals), so the same screen gives the same link.
    fn normalized(mut self) -> Target {
        if let Target::Report { params, .. } = &mut self
            && params.as_ref().is_some_and(BTreeMap::is_empty)
        {
            *params = None;
        }
        if let Target::Settings(Settings::Rates {
            currency: Some(c), ..
        }) = &mut self
        {
            *c = c.to_uppercase();
        }
        self
    }
}

/// For a value in the wrong format, names the format the field takes (the LIVR text says only «не
/// відповідає формату»).
fn expected_format(kind: Kind, e: FieldError) -> FieldError {
    if e.code.as_deref() != Some("WRONG_FORMAT") {
        return e;
    }
    let Some(rule) = kind.field(&e.field).map(|f| f.rule) else {
        return e;
    };
    let Some(expected) = rule.expected() else {
        return e;
    };
    FieldError {
        message: format!("Поле «{}»: очікується {expected}", label_of(&e.field)),
        ..e
    }
}

impl Rule {
    /// What a value of the rule looks like, used in the message for a wrong one; `None` if the rule
    /// has its own message (a date, a period, an id, a choice of values).
    fn expected(self) -> Option<&'static str> {
        Some(match self {
            Rule::Code => {
                "код латиницею: з літери, далі літери, цифри, «_» і «.», до 100 символів (trade.sales_invoice)"
            }
            Rule::Currency => "літерний код валюти з трьох латинських літер (USD)",
            Rule::Page => {
                "ідентифікатор сторінки латиницею: літери, цифри, «_», «.» і «-», до 100 символів"
            }
            Rule::Anchor => {
                "якір заголовка: літери (зокрема кирилиця), цифри, «_», «.» і «-», до 200 символів"
            }
            Rule::Entity => "вид об'єкта великими латинськими літерами й «_» (DOCUMENT)",
            Rule::EntityId => {
                "ідентифікатор латиницею й цифрами, також «.», «_», «:» і «-», до 100 символів"
            }
            Rule::Id
            | Rule::Period
            | Rule::Date
            | Rule::Flag
            | Rule::Year
            | Rule::Params
            | Rule::OneOf(_) => return None,
        })
    }
}

/// A target field's label for messages.
fn label_of(name: &str) -> &'static str {
    match FIELD_LABELS.iter().find(|(n, _)| *n == name) {
        Some((_, l)) => l,
        None => "поле",
    }
}

/// Checks a report's params against its schema (`meta.reports[].params`): every name must be a
/// param of the report, every value a scalar that passes its rules, with text at most [`PARAM_MAX`]
/// characters. Returns the cleaned values or the problems (`params.<name>`). For an unknown report,
/// returns the params as given ([`resolve`] says the report is not there).
fn report_params(
    app: &App,
    code: Option<&str>,
    params: &Map<String, Value>,
    errors: &mut Vec<FieldError>,
) -> Option<Map<String, Value>> {
    let before = errors.len();
    for (k, v) in params {
        let scalar = match v {
            Value::String(t) => t.chars().count() <= PARAM_MAX,
            Value::Number(_) | Value::Bool(_) => true,
            Value::Null | Value::Array(_) | Value::Object(_) => false,
        };
        if !scalar {
            errors.push(FieldError::new(
                format!("params.{k}"),
                format!(
                    "Параметр звіту «{k}»: очікується текст до {PARAM_MAX} символів, число чи так/ні (посилання — id)"
                ),
            ));
        }
    }
    let meta = app.report_meta(code?)?;
    let names: Vec<&str> = meta.params.iter().map(|p| p.name.as_str()).collect();
    for k in params.keys() {
        if !names.contains(&k.as_str()) {
            errors.push(FieldError::new(
                format!("params.{k}"),
                format!(
                    "У звіту «{}» немає параметра «{k}»; параметри: {}",
                    meta.label,
                    names.join(", ")
                ),
            ));
        }
    }
    if errors.len() > before {
        return None;
    }
    let schema = Value::Object(crate::usecase::meta_schema::object_schema(
        &meta.params,
        false,
    ));
    let data = Value::Object(params.clone());
    match crate::usecase::rules::validator(&schema) {
        Ok(v) => match v.validate(&data) {
            Ok(Value::Object(out)) => Some(out),
            Ok(_) => Some(params.clone()),
            Err(e) => {
                for fe in InputCtx::new(app, &[]).field_errors(&e, &schema, &data) {
                    let message = format!("Параметри звіту «{}»: {}", meta.label, fe.message);
                    errors.push(FieldError {
                        field: format!("params.{}", fe.field),
                        message,
                        pointer: None,
                        ..fe
                    });
                }
                None
            }
        },
        Err(e) => {
            errors.push(FieldError::new("params", e.to_string()));
            None
        }
    }
}

/// The kinds for a message.
fn kinds_text() -> String {
    Kind::ALL
        .iter()
        .map(|k| k.code())
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::testing::TestApp;

    const ID: &str = "0192f3a4-5b6c-7d8e-9f01-23456789abcd";

    fn id() -> Id {
        Id::parse(ID).expect("id")
    }

    /// A target of every kind with every field set (for `SETTINGS`, a tab with its fields). The
    /// match is exhaustive, so a new kind needs a sample before the code compiles.
    pub(crate) fn full(kind: Kind) -> Vec<Target> {
        match kind {
            Kind::Dashboard => vec![Target::Dashboard],
            Kind::DocumentJournal => vec![
                Target::DocumentJournal {
                    doc_type: Some("trade.sales_invoice".into()),
                    section: None,
                    status: Some(JournalStatus::Draft),
                    from: NaiveDate::from_ymd_opt(2026, 12, 1),
                    to: NaiveDate::from_ymd_opt(2026, 12, 31),
                    postable: None,
                    include_deleted: Some(false),
                },
                Target::DocumentJournal {
                    doc_type: None,
                    section: Some("sales".into()),
                    status: Some(JournalStatus::Posted),
                    from: None,
                    to: None,
                    postable: Some(true),
                    include_deleted: None,
                },
            ],
            Kind::Document => vec![Target::Document { id: id() }],
            Kind::NewDocument => vec![Target::NewDocument {
                doc_type: "trade.sales_invoice".into(),
                based_on: Some(id()),
            }],
            Kind::Catalog => vec![Target::Catalog {
                catalog_type: "counterparty".into(),
            }],
            Kind::CatalogItem => vec![Target::CatalogItem {
                catalog_type: "counterparty".into(),
                id: id(),
            }],
            Kind::NewCatalogItem => vec![Target::NewCatalogItem {
                catalog_type: "counterparty".into(),
                parent: Some(id()),
                group: true,
                copy_of: Some(id()),
            }],
            Kind::Report => vec![Target::Report {
                code: "trial_balance".into(),
                params: Some(BTreeMap::from([
                    ("from".to_string(), json!("2026-10-01")),
                    ("org".to_string(), json!(ID)),
                ])),
                run: true,
            }],
            Kind::Section => vec![Target::Section {
                code: "cash".into(),
            }],
            Kind::Processor => vec![Target::Processor {
                code: "payroll.calculate".into(),
                period: Some("2026-10".parse::<Period>().expect("period")),
            }],
            Kind::Regform => vec![Target::Regform {
                form: "J0200126".into(),
                period: Some("2026-10".parse::<Period>().expect("period")),
                state: Some(RegformState::Clarifying),
                document: Some(id()),
            }],
            Kind::Closing => vec![
                Target::Closing {
                    period: Some("2026-10".parse::<Period>().expect("period")),
                    year: None,
                },
                Target::Closing {
                    period: None,
                    year: Some(2026),
                },
            ],
            Kind::ChartOfAccounts => vec![Target::ChartOfAccounts],
            Kind::Settings => vec![
                Target::Settings(Settings::Accounting {
                    option: Some("inventory.costMethod".into()),
                }),
                Target::Settings(Settings::Rates {
                    currency: Some("USD".into()),
                }),
                Target::Settings(Settings::Norms {
                    norm: Some("pdfo_rate".into()),
                    date: NaiveDate::from_ymd_opt(2026, 1, 1),
                }),
                Target::Settings(Settings::Program {
                    setting: Some("cash.advance_report_window_days".into()),
                }),
                Target::Settings(Settings::Interface),
                Target::Settings(Settings::Network),
                Target::Settings(Settings::BugReports),
                Target::Settings(Settings::ReferenceData),
                Target::Settings(Settings::General),
            ],
            Kind::HelpPage => vec![Target::HelpPage {
                page: "sales".into(),
                anchor: Some("doc-trade.sales_invoice".into()),
            }],
            Kind::AuditJournal => vec![Target::AuditJournal {
                user: Some(id()),
                entity: Some("DOCUMENT".into()),
                entity_id: Some(ID.into()),
            }],
        }
    }

    #[test]
    fn every_kind_has_its_code_its_fields_and_comes_back_from_json() {
        let app = TestApp::new().app;
        let mut tabs = std::collections::BTreeSet::new();
        for kind in Kind::ALL {
            assert_eq!(Kind::parse(kind.code()), Some(kind));
            let mut seen = std::collections::BTreeSet::new();
            for t in full(kind) {
                assert_eq!(t.kind(), kind);
                let v = t.to_json();
                assert_eq!(v["kind"], kind.code(), "{v}");
                for key in v.as_object().unwrap().keys().filter(|k| *k != "kind") {
                    let f = kind
                        .field(key)
                        .unwrap_or_else(|| panic!("{}: «{key}» is not in the table", kind.code()));
                    if let Some(tab) = f.tab {
                        assert_eq!(v["tab"], tab, "{v}");
                    }
                    seen.insert(key.clone());
                }
                if kind == Kind::Settings {
                    tabs.insert(v["tab"].as_str().unwrap().to_string());
                }
                assert_eq!(Target::parse(&v, &app), Ok(t.clone()), "{v}");
            }
            // Every field of the table is a field of the type.
            for f in kind.fields() {
                assert!(seen.contains(f.name), "{}: «{}»", kind.code(), f.name);
            }
        }
        let all: std::collections::BTreeSet<String> = SettingsTab::ALL
            .iter()
            .map(|t| t.code().to_string())
            .collect();
        assert_eq!(tabs, all);
    }

    #[test]
    fn a_wrong_target_names_every_problem() {
        let app = TestApp::new().app;
        let errors = |v: Value| -> Vec<(String, String)> {
            Target::parse(&v, &app)
                .unwrap_err()
                .into_iter()
                .map(|e| (e.field, e.message))
                .collect()
        };
        let e = errors(json!({"kind": "SCREEN"}));
        assert_eq!(e[0].0, "kind");
        assert!(e[0].1.contains("Невідомий вид цілі «SCREEN»"), "{e:?}");
        let e = errors(json!({"kind": "NEW_DOCUMENT", "basedOn": "x", "route": "/x"}));
        let fields: Vec<&str> = e.iter().map(|(f, _)| f.as_str()).collect();
        assert!(fields.contains(&"route"), "{e:?}");
        assert!(fields.contains(&"type"), "{e:?}");
        assert!(fields.contains(&"basedOn"), "{e:?}");
        let e = errors(json!({"kind": "SETTINGS", "tab": "INTERFACE", "norm": "pdfo_rate"}));
        assert_eq!(e[0].0, "norm", "{e:?}");
        assert!(e[0].1.contains("tab: NORMS"), "{e:?}");
        let e = errors(json!({"kind": "REPORT", "code": "x", "params": {"org": {"id": 1}}}));
        assert_eq!(e[0].0, "params.org", "{e:?}");
        assert!(errors(json!("DASHBOARD"))[0].1.contains("об'єктом"));
    }

    #[test]
    fn every_text_of_a_target_has_its_rule() {
        let app = TestApp::new().app;
        let fails = |v: Value| -> Vec<String> {
            match Target::parse(&v, &app) {
                Ok(t) => panic!("accepted: {v} → {t:?}"),
                Err(e) => e.into_iter().map(|e| e.field).collect(),
            }
        };
        let ok = |v: Value| Target::parse(&v, &app).unwrap_or_else(|e| panic!("{v}: {e:?}"));
        // The wrong-format message says what the field takes.
        let e = Target::parse(
            &json!({"kind": "SETTINGS", "tab": "RATES", "currency": "долар"}),
            &app,
        )
        .unwrap_err();
        assert!(e[0].message.contains("літерний код валюти"), "{e:?}");
        // A code is a code, not a sentence.
        assert_eq!(
            fails(json!({"kind": "CATALOG", "type": "довідник контрагентів"})),
            ["type"]
        );
        assert_eq!(
            fails(json!({"kind": "SECTION", "code": "x".repeat(101)})),
            ["code"]
        );
        // A currency is a letter code, so no phrase gets into a label.
        assert_eq!(
            fails(
                json!({"kind": "SETTINGS", "tab": "RATES", "currency": "Термін дії пароля сплив"})
            ),
            ["currency"]
        );
        assert_eq!(
            ok(json!({"kind": "SETTINGS", "tab": "RATES", "currency": "usd"})),
            Target::Settings(Settings::Rates {
                currency: Some("USD".into())
            })
        );
        // An anchor of the help keeps Cyrillic, a page id does not take a space or a slash.
        ok(json!({"kind": "HELP_PAGE", "page": "payroll", "anchor": "нарахування-зарплати"}));
        assert_eq!(
            fails(json!({"kind": "HELP_PAGE", "page": "../x"})),
            ["page"]
        );
        assert_eq!(
            fails(json!({"kind": "AUDIT_JOURNAL", "entity": "../../x?y=<b>", "entityId": "\u{0}"})),
            ["entity", "entityId"]
        );
        // A report's params are scalars of bounded length.
        assert_eq!(
            fails(json!({"kind": "REPORT", "code": "x", "params": {"from": "я".repeat(201)}})),
            ["params.from"]
        );
        // An empty params is no params: one screen, one link.
        assert_eq!(
            ok(json!({"kind": "REPORT", "code": "x", "params": {}})),
            ok(json!({"kind": "REPORT", "code": "x"}))
        );
        // `null` is an absent field everywhere
        ok(json!({"kind": "CLOSING", "period": "2026-10", "year": null}));
        // A link longer than a proxy or a messenger keeps is refused.
        let long: Map<String, Value> = (0..12)
            .map(|i| (format!("p{i}"), json!("я".repeat(200))))
            .collect();
        assert_eq!(
            fails(json!({"kind": "REPORT", "code": "x", "params": long})),
            [""]
        );
    }

    /// The journal only adds fields and never renames or drops any: a target in the old form (from
    /// the assistant, its lessons or links already given) parses to the same journal and serializes
    /// and links byte for byte the same as before.
    #[test]
    fn the_old_form_of_a_journal_keeps_its_json_and_its_link() {
        let app = TestApp::new().app;
        for (v, t) in [
            (
                json!({"kind": "DOCUMENT_JOURNAL"}),
                "eyJraW5kIjoiRE9DVU1FTlRfSk9VUk5BTCJ9",
            ),
            (
                json!({"kind": "DOCUMENT_JOURNAL", "type": "trade.sales_invoice"}),
                "eyJraW5kIjoiRE9DVU1FTlRfSk9VUk5BTCIsInR5cGUiOiJ0cmFkZS5zYWxlc19pbnZvaWNlIn0",
            ),
        ] {
            let target = Target::parse(&v, &app).unwrap();
            assert_eq!(target.to_json(), v);
            assert_eq!(link::encode(&target), t);
        }
        assert_eq!(
            Target::parse(&json!({"kind": "DOCUMENT_JOURNAL", "type": "x"}), &app),
            Ok(Target::journal(Some("x".into())))
        );
        // One journal: by a type or by a section; the period in order.
        let fields = |v: Value| -> Vec<String> {
            Target::parse(&v, &app)
                .unwrap_err()
                .into_iter()
                .map(|e| e.field)
                .collect()
        };
        assert_eq!(
            fields(json!({"kind": "DOCUMENT_JOURNAL", "type": "x", "section": "sales"})),
            ["section"]
        );
        assert_eq!(
            fields(json!({"kind": "DOCUMENT_JOURNAL", "from": "2026-12-31", "to": "2026-12-01"})),
            ["to"]
        );
        assert_eq!(
            fields(json!({"kind": "DOCUMENT_JOURNAL", "status": "OPEN"})),
            ["status"]
        );
    }

    #[test]
    fn the_schema_names_every_kind_and_field() {
        let s = schema();
        let branches = s["oneOf"].as_array().unwrap();
        assert_eq!(branches.len(), Kind::ALL.len());
        for (b, k) in branches.iter().zip(Kind::ALL) {
            assert_eq!(b["properties"]["kind"]["const"], k.code());
            assert_eq!(
                b["properties"].as_object().unwrap().len(),
                k.fields().len() + 1
            );
        }
    }
}
