//! The draft of the wizard «Нове підприємство» as a type, the single source: the schema that
//! `org.create {draft}` and `setup.preview {draft}` publish, the check of the input and what the
//! steps read are all [`OrgSetupDraft`].
//!
//! * **Keys and nesting are the type's.** The draft the steps get (`SetupDraft::raw`) is the draft
//!   read as this type and written back: a key the type does not name is not there, so a step
//!   cannot read a key that the schema does not show. A draft whose structure is not the type's
//!   (`balances: 5`, a row that is not an object) is rejected before the handler runs, with every
//!   error at its field (`ParsedObject`, 1001).
//! * **A value of a cell is the domain's.** Dates, sums, codes and marks of the rows are [`Cell`]s:
//!   the type carries their schema (`Date`, `Amount`, the codes allowed), and `parse_draft` judges
//!   them with texts for the accountant («Гроші, рядок 1: вкажіть суму або 0, якщо залишку немає»), all together, as the
//!   rows of a document are read (`engine::typed`: a blank value is absent, a sum is a number or a
//!   string with a comma).
//! * **What is defined by the metadata stays open, and says so:** the details of the organization
//!   (`catalog:organization`), of a bank account, of a new counterparty, item or employee, of the
//!   cash desk and the warehouse go to their catalogs as they are; the parts of the modules
//!   (`modules.<module>`) are the types of the modules (`SetupPart`). Their schemas that depend on
//!   the build (the parts of the modules, the details of a counterparty) are the components
//!   `OrgSetupModules` and `OrgSetupNewCounterparty` that the service registers
//!   (`accounting::usecases::setup`).
//! * The keys of the client that the server does not read (the version of the draft, the state of
//!   the steps) are allowed only in the draft kept between the steps (`OrgSetupDraftPart`); here an
//!   unknown key is an error.

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::platform::api::openrpc::extensions::Ext;

/// A value of the draft judged by `parse_draft` with the texts of the accountant (see the module
/// docs): any JSON for the type, its schema is that of the field.
#[derive(Debug, Clone, PartialEq, Deserialize, Serialize)]
#[serde(transparent)]
pub struct Cell(pub Value);

/// A cell carries no schema; its field declares one (`#[schemars(with = …)]`).
impl JsonSchema for Cell {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Cell".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({})
    }
}

/// The fields of a catalog, as its metadata defines them, kept as they are.
type CatalogData = Map<String, Value>;

/// The draft of the «Нове підприємство» wizard.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    title = "Чернетка майстра «Нова організація»",
    description = "Що збирає майстер і створює org.create {draft} одним викликом: організація з профілем, облікова політика з дати початку обліку, банківські рахунки, каса, склад, субрахунки, залишки (проведене «Введення залишків»), статус Дія Сіті і частини модулів (modules.<код модуля>). Невідомий ключ — помилка 1001 UNKNOWN_FIELD"
)]
pub struct OrgSetupDraft {
    /// Юридична особа або ФОП; типово LEGAL
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<DraftKind>")]
    pub kind: Option<Cell>,
    /// Реквізити організації
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(required)]
    pub organization: Option<DraftOrganization>,
    /// Ознаки профілю: від них залежать розділи й кроки закриття
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "profile_schema")]
    pub profile: Option<Map<String, Value>>,
    /// Облікова політика з дати початку обліку (лише юридична особа)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::usecase::refs::Policy>")]
    pub policy: Option<Cell>,
    /// Перше число місяця початку обліку; залишки — на день раніше
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::usecase::refs::Date", required)]
    pub accounting_start_date: Option<Cell>,
    /// Банківські рахунки організації
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bank_accounts: Option<Vec<DraftBankAccount>>,
    /// Каса
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cash_desk: Option<DraftNamedPlace>,
    /// Склад
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub warehouse: Option<DraftNamedPlace>,
    /// Нові субрахунки плану рахунків
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subaccounts: Option<Vec<DraftSubaccount>>,
    /// Залишки на день перед початком обліку
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub balances: Option<DraftBalances>,
    /// Заборонити зміни до дати залишків
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub lock_opening: Option<Cell>,
    /// Статус резидента Дія Сіті (лише юридична особа)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub diia_city: Option<DraftDiiaCity>,
    /// Частини модулів: modules.<код модуля>; кожну описує модуль, що її читає
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "modules_schema")]
    pub modules: Option<Map<String, Value>>,
}

/// The check of the input of `org.create` and `setup.preview`: the structure by the type, the cells
/// by the rules worded for the accountant and the parts of the modules by their types, with every
/// error reported at once ([`super::draft::draft_errors`]). What needs the database is left to the
/// handler ([`super::parse_draft`]).
impl crate::usecase::ParsedObject for OrgSetupDraft {
    /// Without the build: the parts of the modules aside.
    fn errors(value: &Value, path: &str) -> Vec<rpc_kit::FieldError> {
        super::draft::draft_errors(None, value, path)
    }

    /// With the build of the program the input is checked for: the parts of its modules too.
    fn errors_in(
        value: &Value,
        path: &str,
        ctx: &rpc_kit::InputCtx<'_>,
    ) -> Vec<rpc_kit::FieldError> {
        super::draft::draft_errors(ctx.host::<crate::app::App>(), value, path)
    }
}

/// A draft that the wizard keeps while it is being filled (`setup.draft.set {draft}`,
/// `setup.draft.get`): the type [`OrgSetupDraft`] with nothing required, a part filled in step by
/// step. The check of the input covers its structure (`balances: 5` or a row that is not an object
/// is rejected at its field); the values of the cells and the keys of the client are kept as they
/// are, and `org.create` judges them. Its schema is the component `OrgSetupDraftPart`
/// (`usecases::setup::org_setup_draft_part_schema`: the schema of [`OrgSetupDraft`] without
/// `required`).
#[derive(Debug, Clone, Deserialize)]
#[serde(transparent)]
pub struct OrgSetupDraftPart(pub OrgSetupDraft);

/// The name of the [`OrgSetupDraftPart`] component.
pub const DRAFT_PART: &str = "OrgSetupDraftPart";

impl JsonSchema for OrgSetupDraftPart {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        DRAFT_PART.into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"$ref": format!("#/components/schemas/{DRAFT_PART}")})
    }
}

impl crate::usecase::ParsedObject for OrgSetupDraftPart {
    /// The structure by the type [`OrgSetupDraft`]; nothing is required in a part, and the other
    /// keys are the state of the client's wizard (its own form: `requisites`, `legalForm`,
    /// `version`), kept as they are. The draft is checked strictly when it is used (`org.create`,
    /// `setup.preview`: [`OrgSetupDraft`] rejects an unknown key).
    fn errors(value: &Value, path: &str) -> Vec<rpc_kit::FieldError> {
        rpc_kit::shape::errors_of::<OrgSetupDraft>(value, path)
            .into_iter()
            .filter(|e| !matches!(e.code.as_deref(), Some("REQUIRED" | rpc_kit::UNKNOWN_FIELD)))
            .collect()
    }
}

/// `LEGAL` or `FOP`.
#[derive(JsonSchema)]
#[schemars(inline)]
#[expect(
    dead_code,
    reason = "the schema of the cell `kind`; parse_draft reads the code"
)]
enum DraftKind {
    #[serde(rename = "LEGAL")]
    Legal,
    #[serde(rename = "FOP")]
    Fop,
}

/// The details of the organization (`catalog:organization`).
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    inline,
    description = "Реквізити організації: name — скорочене найменування (≤ 150), решта — поля довідника organization (api.schema {ref: \"catalog:organization\"}, data)",
    transform = body_of_organization
)]
pub struct DraftOrganization {
    /// Скорочене найменування
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", length(max = 150), required)]
    pub name: Option<Cell>,
    /// Повне найменування
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>", length(max = 500))]
    pub full_name: Option<Cell>,
    /// Види діяльності; перший рядок — основний
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub activities: Option<Vec<DraftActivity>>,
    /// Поля довідника organization
    #[serde(flatten)]
    pub data: CatalogData,
}

/// A kind of activity of the organization.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct DraftActivity {
    /// Вид діяльності (КВЕД): id або код класу («62.01»)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(schema_with = "kved_schema", required)]
    pub kved: Option<Cell>,
    /// Основний вид діяльності
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub main: Option<Cell>,
}

/// A bank account: the fields of the `bank_account` catalog (`iban`, `kind`, `currency`,
/// `bankName`, …), as they are.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[schemars(
    inline,
    description = "Банківський рахунок: поля довідника bank_account (api.schema {ref: \"catalog:bank_account\"}, data); name — назва рахунку",
    transform = body_of_bank_account
)]
pub struct DraftBankAccount {
    /// IBAN
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", required)]
    pub iban: Option<Cell>,
    /// Поля довідника bank_account
    #[serde(flatten)]
    pub data: CatalogData,
}

/// The cash desk or the warehouse: its name and the fields of its catalog.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[schemars(inline)]
pub struct DraftNamedPlace {
    /// Назва
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<String>")]
    pub name: Option<Cell>,
    /// Інші поля довідника
    #[serde(flatten)]
    pub data: CatalogData,
}

/// A new subaccount of the chart.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(inline)]
pub struct DraftSubaccount {
    /// Код субрахунку
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::usecase::refs::Account", required)]
    pub code: Option<Cell>,
    /// Рахунок, до якого додається субрахунок
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "crate::usecase::refs::Account", required)]
    pub parent: Option<Cell>,
    /// Назва
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "String", required)]
    pub name: Option<Cell>,
    /// Види субконто (meta.subcontoKinds), не більше трьох
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<Vec<String>>", length(max = 3))]
    pub subconto: Option<Cell>,
    /// Кількісний облік; типово — як у рахунку
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub quantitative: Option<Cell>,
    /// Валютний облік; типово — як у рахунку
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub currency: Option<Cell>,
}

/// The balance tabs.
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(inline)]
pub struct DraftBalances {
    /// Гроші: каса й банківські рахунки
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cash: Option<Vec<CashRow>>,
    /// Покупці
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub customers: Option<Vec<SettlementRow>>,
    /// Постачальники
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub suppliers: Option<Vec<SettlementRow>>,
    /// Запаси
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stock: Option<Vec<StockRow>>,
    /// Зарплата: борг (додатний) чи переплата (від'ємна) працівникові
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payroll: Option<Vec<PayrollRow>>,
    /// Інші залишки: капітал, податки, інші рахунки
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub accounts: Option<Vec<AccountRow>>,
    /// Обороти доходів і витрат з 1 січня до початку обліку (лише юридична особа, облік не з 1 січня)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pre_start: Option<Vec<TurnoverRow>>,
}

/// An optional cell of a row with its schema.
macro_rules! row {
    ($(#[$m:meta])* $name:ident { $($(#[doc = $doc:literal])* $field:ident : $schema:literal),* $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
        #[serde(rename_all = "camelCase", deny_unknown_fields)]
        #[schemars(inline)]
        pub struct $name {
            $(
                $(#[doc = $doc])*
                #[serde(default, skip_serializing_if = "Option::is_none")]
                #[schemars(with = $schema)]
                pub $field: Option<Cell>,
            )*
        }
    };
}

row!(
    /// A row of «Гроші» ([`super::model::CashBalance`]).
    CashRow {
        /// Каса (CASH) чи банківський рахунок (BANK)
        kind: "Option<CashKind>",
        /// Сума в гривнях; для валюти — порожньо (еквівалент за курсом НБУ на дату залишків)
        amount: "Option<kernel::Amount>",
        /// Сума у валюті рахунку
        cur_amount: "Option<kernel::Amount>",
        /// Валюта: код («USD») або id довідника «Валюти»
        currency: "Option<String>",
        /// Каса (id)
        cash_desk: "Option<kernel::Id>",
        /// Банківський рахунок: id, IBAN або номер рядка bankAccounts
        bank_account: "Option<Value>",
        /// Рахунок обліку
        account: "Option<crate::usecase::refs::Account>",
    }
);

row!(
    /// A row of «Покупці» or «Постачальники» ([`super::model::SettlementBalance`]).
    SettlementRow {
        /// Контрагент: id або новий контрагент
        counterparty: "Option<NewCounterparty>",
        /// Договір (id); порожньо — основний договір, який створює майстер
        contract: "Option<kernel::Id>",
        /// ПДВ постачань рядка: WITH_VAT, EXEMPT, WITHOUT_VAT; порожньо — з ПДВ
        vat_regime: "Option<super::model::VatRegime>",
        /// Заборгованість
        debt: "Option<kernel::Amount>",
        /// У т. ч. ПДВ
        debt_vat: "Option<kernel::Amount>",
        /// Аванс
        advance: "Option<kernel::Amount>",
        /// ПДВ з авансу
        advance_vat: "Option<kernel::Amount>",
        /// Борг у валюті договору
        cur_amount: "Option<kernel::Amount>",
        /// Валюта: код («USD») або id довідника «Валюти»
        currency: "Option<String>",
        /// Вхідну ПН на аванс зареєстровано до початку обліку (лише постачальники): без advanceVat сервер рахує ПК = аванс × 20/120 (ПКУ п. 198.6, 193.1)
        vat_registered: "Option<bool>",
    }
);

row!(
    /// A row of «Запаси» ([`super::model::StockBalance`]).
    StockRow {
        /// Номенклатура: id або нова номенклатура
        item: "Option<NewItem>",
        /// Кількість
        qty: "Option<kernel::Qty>",
        /// Сума
        amount: "Option<kernel::Amount>",
        /// Рахунок обліку; порожньо — за видом номенклатури
        account: "Option<crate::usecase::refs::Account>",
        /// Склад: id або назва; порожньо — склад майстра
        warehouse: "Option<String>",
    }
);

row!(
    /// A row of «Зарплата» ([`super::model::PayrollBalance`]).
    PayrollRow {
        /// Працівник: id або новий працівник (name, rnokpp, employmentType — поля довідника employee)
        employee: "Option<NewEmployee>",
        /// Борг (додатний) чи переплата (від'ємна)
        amount: "Option<kernel::Amount>",
        /// Рахунок; порожньо — 661
        account: "Option<crate::usecase::refs::Account>",
    }
);

row!(
    /// A row of «Інші залишки» ([`super::model::AccountBalance`]).
    AccountRow {
        /// Рахунок
        account: "Option<crate::usecase::refs::Account>",
        /// Дебет
        dr: "Option<kernel::Amount>",
        /// Кредит
        cr: "Option<kernel::Amount>",
        /// Аналітика 1
        sub1: "Option<Value>",
        /// Аналітика 2
        sub2: "Option<Value>",
        /// Аналітика 3
        sub3: "Option<Value>",
        /// Кількість
        qty: "Option<kernel::Qty>",
        /// Валюта (id)
        currency: "Option<kernel::Id>",
        /// Сума у валюті
        cur_amount: "Option<kernel::Amount>",
        /// У т. ч. ЄСВ у кредитовому залишку 471 (з акта інвентаризації); немає — 0
        esv: "Option<kernel::Amount>",
    }
);

row!(
    /// A row of the turnovers before the start (the table `turnovers` of the document
    /// `pre_start_turnovers`).
    TurnoverRow {
        /// Рахунок доходів чи витрат
        account: "Option<crate::usecase::refs::Account>",
        /// Аналітика 1
        sub1: "Option<Value>",
        /// Аналітика 2
        sub2: "Option<Value>",
        /// Аналітика 3
        sub3: "Option<Value>",
        /// Дт
        dr: "Option<kernel::Amount>",
        /// Кт
        cr: "Option<kernel::Amount>",
    }
);

/// The status of a resident of Дія Сіті (`crate::diia_city::DiiaCityStatus` and «Особливі умови
/// з»).
#[derive(Debug, Clone, Default, Deserialize, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(inline)]
pub struct DraftDiiaCity {
    /// Резидент Дія Сіті
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub resident: Option<Cell>,
    /// Дата внесення до реєстру резидентів
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::usecase::refs::Date>")]
    pub status_date: Option<Cell>,
    /// Режим оподаткування прибутку: GENERAL — загальний, SPECIAL — особливі умови
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::diia_city::ProfitRegime>")]
    pub profit_regime: Option<Cell>,
    /// Особливі умови з (перше число кварталу); порожньо — з кварталу після внесення до реєстру
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<crate::usecase::refs::Date>")]
    pub special_from: Option<Cell>,
    /// Частку кваліфікаційних доходів дотримано (позначка бухгалтера)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub qualified_income_ok: Option<Cell>,
    /// Статус набуто як новостворена компанія (ч. 3 ст. 5 Закону № 1667-IX)
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub startup: Option<Cell>,
    /// Одночасно резидент Дефенс Сіті
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<bool>")]
    pub defence_city: Option<Cell>,
}

/// The codes of the cells with a closed set of values (the schema; `parse_draft` reads the codes).
#[derive(JsonSchema)]
#[schemars(inline)]
#[expect(dead_code, reason = "the schema of a cell")]
enum CashKind {
    #[serde(rename = "CASH")]
    Cash,
    #[serde(rename = "BANK")]
    Bank,
}

/// The name of the component of a new counterparty: its fields are those of the build's
/// `counterparty` catalog (`usecases::setup`).
pub const NEW_COUNTERPARTY: &str = "OrgSetupNewCounterparty";
/// The name of the component for the parts of the modules (`usecases::setup`).
pub const MODULES: &str = "OrgSetupModules";

/// The counterparty of a row: an id or a new card ([`NEW_COUNTERPARTY`]).
struct NewCounterparty;

impl JsonSchema for NewCounterparty {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NewCounterpartyOrId".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(g: &mut SchemaGenerator) -> Schema {
        json_schema!({"anyOf": [g.subschema_for::<kernel::Id>(), {"$ref": format!("#/components/schemas/{NEW_COUNTERPARTY}")}]})
    }
}

/// The item of a row: an id or a new card of the `item` catalog.
struct NewItem;

impl JsonSchema for NewItem {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NewItemOrId".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(g: &mut SchemaGenerator) -> Schema {
        json_schema!({"anyOf": [g.subschema_for::<kernel::Id>(), {
            "type": "object", "title": "Нова номенклатура",
            "description": "Нова номенклатура: найменування і реквізити довідника item (api.schema {ref: \"catalog:item\"}, data): одиниця виміру, вид номенклатури, рахунок обліку запасів",
            "required": ["name"], "properties": {"name": {"type": "string", "title": "Найменування"}},
            "additionalProperties": true, (Ext::BodyRef.key()): "catalog:item",
        }]})
    }
}

/// The employee of a row: an id or a new card of the `employee` catalog.
struct NewEmployee;

impl JsonSchema for NewEmployee {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "NewEmployeeOrId".into()
    }
    fn inline_schema() -> bool {
        true
    }
    fn json_schema(g: &mut SchemaGenerator) -> Schema {
        json_schema!({"anyOf": [g.subschema_for::<kernel::Id>(), {
            "type": "object", "title": "Новий працівник",
            "description": "Новий працівник: name, rnokpp, employmentType — поля довідника employee (api.schema {ref: \"catalog:employee\"}, data)",
            "required": ["name"], "properties": {"name": {"type": "string", "title": "ПІБ"}},
            "additionalProperties": true, (Ext::BodyRef.key()): "catalog:employee",
        }]})
    }
}

/// Adds the fields from a catalog's metadata (`x-bodyRef`).
fn body_of(schema: &mut Schema, body: &str) {
    schema.insert(Ext::BodyRef.key().into(), Value::String(body.to_string()));
}

fn body_of_organization(schema: &mut Schema) {
    body_of(schema, "catalog:organization");
}

fn body_of_bank_account(schema: &mut Schema) {
    body_of(schema, "catalog:bank_account");
}

/// The kind of activity: a classifier id or a class code.
fn kved_schema(g: &mut SchemaGenerator) -> Schema {
    json_schema!({
        "anyOf": [g.subschema_for::<kernel::Id>(), {"type": "string", "pattern": "^\\d{2}\\.\\d{2}$", "description": "Код класу КВЕД (\"62.01\")"}],
        "title": "Вид діяльності (КВЕД): id або код",
    })
}

/// The profile flags ([`super::PROFILE_FLAGS`]).
fn profile_schema(_: &mut SchemaGenerator) -> Schema {
    let flags: Map<String, Value> = super::PROFILE_FLAGS
        .iter()
        .map(|f| ((*f).to_string(), serde_json::json!({"type": "boolean"})))
        .collect();
    json_schema!({
        "type": "object",
        "description": "Ознаки профілю: від них залежать розділи й кроки закриття",
        "properties": flags,
        "additionalProperties": true,
    })
}

/// The parts of the modules: the component the service registers by the steps of the build.
fn modules_schema(_: &mut SchemaGenerator) -> Schema {
    json_schema!({"$ref": format!("#/components/schemas/{MODULES}")})
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The steps read the draft as read into the type, with every value as the client sent it; a
    /// key the type does not know is rejected (`org.create`, `setup.preview`), not dropped.
    #[test]
    fn the_draft_is_read_and_written_back_as_it_was() {
        let draft = json!({
            "kind": "LEGAL",
            "organization": {"name": "ТОВ «Тест»", "edrpou": "14360570", "activities": [{"kved": "62.01", "main": true}]},
            "accountingStartDate": "2026-01-01",
            "bankAccounts": [{"iban": "UA21", "bankName": "Банк", "currency": "USD"}],
            "balances": {
                "cash": [{"kind": "CASH", "amount": "1 200,50"}],
                "customers": [{"counterparty": {"name": "ТОВ «Альфа»", "edrpou": "1"}, "debt": 5}],
                "preStart": [{"account": "702", "cr": "100"}],
            },
            "modules": {"vat": {"registeredOn": "2020-01-01"}},
        });
        let typed: OrgSetupDraft = serde_json::from_value(draft.clone()).unwrap();
        assert_eq!(serde_json::to_value(&typed).unwrap(), draft);
        // Client keys that the draft does not know, at the top level and in a row.
        for stray in [
            json!({"version": 7}),
            json!({"subaccounts": [{"code": "3111", "kod": 1}]}),
        ] {
            let mut with = draft.clone();
            with.as_object_mut()
                .unwrap()
                .extend(stray.as_object().unwrap().clone());
            assert!(
                serde_json::from_value::<OrgSetupDraft>(with).is_err(),
                "{stray}"
            );
        }
    }

    fn keys<T: JsonSchema>() -> Vec<String> {
        let schema = crate::usecase::inline_schema_of::<T>();
        let mut keys: Vec<String> = schema["properties"]
            .as_object()
            .map(|p| p.keys().cloned().collect())
            .unwrap_or_default();
        keys.sort();
        keys
    }

    /// The draft's `diiaCity` is read as the status of the register, so every key of the status
    /// must be a key of the draft (a key the draft does not name would be dropped before the step
    /// reads it).
    #[test]
    fn the_status_of_diia_city_names_every_key_of_the_register() {
        let draft = keys::<DraftDiiaCity>();
        let missing: Vec<String> = keys::<crate::diia_city::DiiaCityStatus>()
            .into_iter()
            .filter(|k| !draft.contains(k))
            .collect();
        assert!(missing.is_empty(), "{missing:?}");
    }

    #[test]
    fn a_structure_that_is_not_the_type_is_refused_at_its_field() {
        let errors = <OrgSetupDraft as crate::usecase::ParsedObject>::errors(
            &json!({"organization": {"name": "Т"}, "accountingStartDate": "2026-01-01", "balances": {"cash": 5}}),
            "draft",
        );
        let fields: Vec<&str> = errors.iter().map(|e| e.field.as_str()).collect();
        assert_eq!(fields, vec!["draft.balances.cash"], "{errors:?}");
    }
}
