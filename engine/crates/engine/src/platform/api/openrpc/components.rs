//! The shared schemas of `components.schemas` and the catalogue of errors: `components.errors`, the
//! schemas of their `data` and what an agent should do next.
//!
//! The value types of the kernel (`Amount`, `Qty`, `Price`, `Rate`, `Id`, `Period`, `Moment`) come
//! from their `schemars::JsonSchema` implementations; the rest is described here, next to the
//! shared structures of the API they describe.

use crate::codes::CodeEnum;
use crate::document::DocStatus;
use crate::error::{AuthErrorKind, BusyKind};
use crate::meta::PartySide;
use crate::platform::api::access::ForbiddenReason;
use crate::platform::api::openrpc::extensions::Ext;
use crate::usecase::{codes_or_null, labelled_codes_schema};
use schemars::JsonSchema;
use serde_json::{Map, Value, json};

use super::livr::component;

/// The reasons of the business error `NO_EXPLANATION` (`reason`): the codes of
/// `NoExplanationReason` of the module of the explanations of Enterprise (`ee-explanations`, its
/// tests compare them), which presents the explanations; the open build names them for the
/// catalogue of errors only.
const NO_EXPLANATION_REASONS: &[&str] = &["NOT_CALCULATED", "NOT_REPRODUCED"];

/// The `reason` of 1007 `SESSION_ENDED` (`sys_core_auth_sessions.end_reason` and the reasons of the
/// agent tokens): the client tells the user why the session ended.
const SESSION_END_REASONS: &[&str] = &[
    "LOGOUT",
    "IDLE",
    "ENDED_BY",
    "USER_DISABLED",
    "PASSWORD_CHANGED",
    "BASE_RESET",
    "BASE_RESTORE",
    "BASE_DELETE",
    "BASE_ADOPTED",
    "BASE_CHANGED",
    "ACCESS_CHANGED",
    "TOKEN_REVOKED",
    "TOKEN_EXPIRED",
    "TOKEN_STALE",
];

/// The causes of `NO_EXPLANATION` (`cause`): the codes of `Cause` of the same module.
const NO_EXPLANATION_CAUSES: &[&str] = &[
    "TYPE_NOT_EXPLAINED",
    "SUBJECT_NOT_EXPLAINED",
    "VERSION_WITHOUT_SET",
    "NOT_IN_SET",
    "NO_VALUE",
    "CHANGED_AFTER_FILL",
];

/// The schema of a kernel value type as a named component.
fn kernel<T: JsonSchema>() -> Value {
    let schema = schemars::generate::SchemaSettings::draft07()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<T>();
    // saturate: a schema of schemars always serializes to JSON
    let mut v = serde_json::to_value(schema).unwrap_or(Value::Null);
    if let Some(m) = v.as_object_mut() {
        m.remove("$schema");
    }
    v
}

/// The shared schemas: value types, envelopes of documents and catalog items, the structures
/// of errors.
pub fn shared() -> Map<String, Value> {
    let mut m = Map::new();
    let mut put = |name: &str, schema: Value| {
        m.insert(name.to_string(), schema);
    };
    put("Id", kernel::<kernel::Id>());
    put("Amount", kernel::<kernel::Amount>());
    put("Qty", kernel::<kernel::Qty>());
    put("Price", kernel::<kernel::Price>());
    put("Rate", kernel::<kernel::Rate>());
    put("Period", kernel::<kernel::Period>());
    put("Moment", kernel::<kernel::Moment>());
    put(
        "Date",
        json!({
            "type": "string", "format": "date", "title": "Дата",
            "description": "Дата «РРРР-ММ-ДД»; рік від 1900 до 2200",
            "pattern": "^(19|20|21|22)\\d{2}-(0[1-9]|1[0-2])-(0[1-9]|[12]\\d|3[01])$",
            "examples": ["2026-03-15"],
        }),
    );
    put(
        "Timestamp",
        json!({
            "type": "string", "format": "date-time", "title": "Момент часу",
            "description": "Дата й час в UTC (ISO 8601, «…Z»): коли змінено об'єкт, коли почався сеанс",
            "examples": ["2026-03-15T10:00:00.000Z"],
        }),
    );
    put(
        "Decimal",
        json!({
            "type": "string", "title": "Десяткове число",
            "description": "Десяткове число довільної точності рядком із крапкою",
            "pattern": "^-?\\d+(\\.\\d+)?$", "examples": ["0.125"],
        }),
    );
    put(
        "Account",
        json!({
            "type": "string", "title": "Рахунок",
            "description": "Код рахунку плану рахунків (2–6 цифр); перелік — meta.accounts",
            "pattern": "^\\d{2,6}$", (Ext::Ref.key()): {"kind": "ACCOUNT"}, "examples": ["361"],
        }),
    );
    put(
        "AnalyticTypeCode",
        json!({
            "type": "string", "title": "Вид аналітики",
            "description": "Код виду аналітики: ядра (`cost_object`), модуля (`<модуль>.<код>`) або користувача (`user.t<номер>`); перелік — catalog.list {type: analytic_type}",
            "pattern": "^(user\\.t[1-9][0-9]*|[a-z][a-z0-9_]*(\\.[a-z][a-z0-9_]*)?)$",
            "examples": ["cost_object", "user.t1"],
        }),
    );
    put(
        "Analytics",
        json!({
            "type": "object", "title": "Аналітика",
            "description": "Блок «Аналітика»: код виду аналітики → id значення (елемента довідника виду або об'єкта аналітики виду); порожнє значення відкидається. Чи вид ведеться в організації на дату документа й чи значення з довідника виду, перевіряє сервер; види — analytics.field.list",
            "propertyNames": component("AnalyticTypeCode"),
            "additionalProperties": {"anyOf": [component("Id"), {"type": "null"}, {"const": ""}]},
            "examples": [{"user.t1": "0193a6f0-0000-7000-8000-000000000001"}],
        }),
    );
    put(
        "File",
        json!({
            "type": "string", "contentEncoding": "base64", "title": "Файл",
            "description": "Вміст файлу в base64",
        }),
    );
    put(
        "UserRef",
        json!({
            "type": "object", "title": "Користувач",
            "required": ["id", "name"],
            "properties": {"id": component("Id"), "name": {"type": "string"}},
        }),
    );
    put("Document", document());
    put("DocumentInput", document_input());
    put("CatalogItem", catalog_item());
    put("CatalogItemInput", catalog_item_input());
    put("ReportParams", report_params());
    put("FieldError", field_error());
    put("Target", crate::platform::api::target::schema());
    put("FieldWarning", field_warning());
    put("ClosingStepError", closing_step_error());
    for (name, schema) in notice_fix() {
        put(&name, schema);
    }
    put("Shortage", shortage());
    put("Violation", violation());
    for e in ERRORS {
        put(e.data_schema, (e.data)());
    }
    m
}

/// The suffix of the text of a reference next to it (`"counterparty$": "ТОВ «Альфа»"`): the single
/// source of the `patternProperties` of the answers ([`display_companions`]) and of the companions
/// a client may send back in an envelope ([`Envelope::knows`]).
pub(crate) const COMPANION: &str = "$";

/// The display value of a reference next to it: `"counterparty$": "ТОВ «Альфа»"`.
fn display_companions() -> Value {
    json!({(format!("\\{COMPANION}$")): {"type": ["string", "null"], "readOnly": true,
                    "description": "Текст посилання (лише у відповідях)"}})
}

/// [`display_companions`] of a document, plus the role of a party field (`x-party`):
/// `"counterparty$role": "BUYER"` (its label `"counterparty$role$": "Покупець"` ends with `$`).
fn document_companions() -> Value {
    let mut v = display_companions();
    v["\\$role$"] = json!({"type": ["string", "null"], "readOnly": true,
        "description": "Код ролі сторони (x-party): BUYER…; null — без ролі (лише у відповідях)"});
    v
}

/// `status` of the `Document` envelope: the codes of [`DocStatus`] with their names.
fn doc_status() -> Value {
    labelled_codes_schema(DocStatus::ALL.iter().map(|s| (s.code(), s.label()))).to_value()
}

/// The kinds of 1007 `NOT_LOGGED_IN`: every [`AuthErrorKind`] but `FORBIDDEN`, its own case.
fn not_logged_in_kinds() -> Vec<&'static str> {
    AuthErrorKind::ALL
        .iter()
        .filter(|k| **k != AuthErrorKind::Forbidden)
        .map(|k| k.code())
        .collect()
}

/// The `Document` envelope a method returns (`doc.get`, `doc.save`, form commands): the details of
/// every type, `header` and `tables` by the type (`x-bodyRef`).
fn document() -> Value {
    json!({
        "type": "object",
        "title": "Документ",
        "description": "Документ, як його повертає сервер: тіло — api.schema {ref: \"doc:<type>\"}; поруч із посиланням — його текст «<поле>$»",
        "required": ["type", "org", "date", "header", "tables"],
        "properties": {
            "id": component("Id"),
            "type": {"type": "string", "description": "Код типу документа (meta.documentTypes)", (Ext::Ref.key()): {"kind": "DOCUMENT_TYPE"}},
            "typeLabel": {"type": "string"},
            "org": component("Id"),
            "number": {"type": "string"},
            "date": component("Date"),
            "seq": {"type": ["integer", "null"]},
            "status": doc_status(),
            "deletionMark": {"type": "boolean"},
            "version": {"type": ["integer", "null"]},
            "basedOn": {"anyOf": [component("Id"), {"type": "null"}]},
            "comment": {"type": ["string", "null"]},
            "header": {"type": "object", (Ext::BodyRef.key()): "doc:{type}", "patternProperties": document_companions()},
            "tables": {"type": "object", (Ext::BodyRef.key()): "doc:{type}",
                       "additionalProperties": {"type": "array", "items": {"type": "object", "patternProperties": document_companions()}}},
            "totals": {"type": ["object", "null"]},
            "currency": {"type": "string", "readOnly": true,
                         "description": "Іноземна валюта сум і підсумків документа; немає — гривня"},
            "availableActions": {"type": "array", "items": {"type": "object",
                "required": ["id", "enabled"],
                "properties": {"id": {"type": "string"}, "enabled": {"type": "boolean"}, "reason": {"type": "string"}}}},
            "fieldStates": {"type": "object"},
            "analyticsDefaults": {"type": "object", "description": "Шлях типового значення «Аналітики» → {source: RULE | FIELD | COST_OBJECT, label}"},
            // The numbers of the grid of the MATRIX tables by the table code.
            "matrixInfo": {"type": "object"},
            // The parts of the split rows by the table («Розподілити рядок»), as the server splits
            // them.
            "splitAmounts": {"type": "object"},
            // The notices of the catalogues (`engine::notice`): the warnings of the document; what
            // the links of the choice parameters cleared or filled (`doc.save` does not take it).
            "warnings": {"type": "array", "items": component("FieldWarning")},
            "choiceNotices": {"type": "array", "items": component("FieldWarning")},
            "parties": doc_parties(),
            // What the answers give besides (the known keys of the envelope a client sends back are
            // the properties here, `Envelope`): the access of the references of the form, the state
            // in the books, the data of a module beyond the fields (`extra`), what `doc.new` took
            // of its base, the summary of a command «Заповнити» (`fill`), the authors; bare — the
            // budgets of `api.module` and `api.method` (a command answers with the whole envelope).
            "refAccess": {},
            "businessState": {},
            // The damaged stored values `doc.get` names (`crate::document::damage`).
            "damaged": {},
            "extra": {},
            "basedOnTake": {},
            "fill": {},
            "createdBy": {},
            "updatedBy": {},
        },
        "patternProperties": display_companions(),
    })
}

/// `parties` of the `Document` envelope: the filled parties of the document — the
/// header by the order of its fields, then the tables, the rows by their index.
fn doc_parties() -> Value {
    json!({"type": "array", "readOnly": true,
        "description": "Заповнені сторони документа (поля з x-party; лише у відповідях)",
        "items": {"type": "object",
            "required": ["field", "table", "row", "role", "role$", "side", "settles", "id", "name"],
            "properties": {
                "field": {"type": "string"},
                "table": {"type": ["string", "null"]},
                "row": {"type": ["integer", "null"]},
                "role": {"type": ["string", "null"]},
                "role$": {"type": ["string", "null"]},
                "side": {"type": ["string", "null"], "enum": codes_or_null::<PartySide>()},
                "settles": {"type": "boolean"},
                "id": component("Id"),
                "name": {"type": "string"}}}})
}

/// The document a client sends (`doc.save {doc}`, `doc.recalculate {doc}`, form commands).
fn document_input() -> Value {
    json!({
        "type": "object",
        "title": "Документ для запису",
        "description": "Документ, який надсилає клієнт: `doc.new` дає заготовку, клієнт заповнює шапку й таблиці (поля типу — api.schema {ref: \"doc:<type>\"}) і передає її в doc.save; `version` — з останнього doc.get (інакше 1005). Поля з $ не потрібні",
        "required": ["type", "org", "date"],
        "properties": {
            "id": {"anyOf": [component("Id"), {"type": "null"}]},
            "type": {"type": "string", (Ext::Ref.key()): {"kind": "DOCUMENT_TYPE"}},
            "org": component("Id"),
            "number": {"type": ["string", "null"]},
            "date": component("Date"),
            "seq": {"type": ["integer", "null"]},
            "status": {"type": "string", "enum": DocStatus::CODES},
            "deletionMark": {"type": "boolean"},
            "version": {"type": ["integer", "null"]},
            "basedOn": {"anyOf": [component("Id"), {"type": "null"}]},
            "comment": {"type": ["string", "null"]},
            "header": {"type": "object", "description": "Поля шапки за видом документа", (Ext::BodyRef.key()): "doc:{type}"},
            "tables": {"type": "object", "description": "Табличні частини: код таблиці → список рядків", (Ext::BodyRef.key()): "doc:{type}"},
            "totals": {"type": "object", "description": "Підсумки документа", (Ext::BodyRef.key()): "doc:{type}"},
        },
        (Ext::BodyRef.key()): "doc:{type}",
    })
}

/// A catalog item as the server returns it (`catalog.get`, `catalog.save`).
fn catalog_item() -> Value {
    json!({
        "type": "object",
        "title": "Елемент довідника",
        "description": "Елемент довідника: код, найменування, група і поля типу в data (api.schema {ref: \"catalog:<type>\"})",
        "required": ["id", "name"],
        "properties": {
            "id": component("Id"),
            "type": {"type": "string"},
            "code": {"type": ["string", "null"]},
            "internalCode": {"type": "boolean", "description": "Код — службове слово програми (наперед заданий елемент «Неплатник»): людині його не показують, за ним елемент знаходить програма"},
            "name": {"type": "string"},
            "parent": {"anyOf": [component("Id"), {"type": "null"}]},
            "isGroup": {"type": "boolean"},
            "subtype": {"type": "string", "description": "Вид усередині довідника (лише analytic_object: код виду аналітики)"},
            "deletionMark": {"type": "boolean"},
            "version": {"type": ["integer", "null"]},
            "data": {"type": "object", (Ext::BodyRef.key()): "catalog:{type}", "patternProperties": display_companions()},
            "fieldStates": {"type": "object"},
            // What the answers give besides (the organization of a catalog kept by organization,
            // the form, the authors): known keys of the envelope a client sends back (`Envelope`).
            "org": {},
            "availableActions": {},
            "refAccess": {},
            // The warnings of the card, notices of the catalogues (`engine::notice`).
            "warnings": {"type": "array", "items": component("FieldWarning")},
            "createdAt": {},
            "updatedAt": {},
            "createdBy": {},
            "updatedBy": {},
        },
        "patternProperties": display_companions(),
    })
}

/// The keys of the envelope of a document or a card a client may send (`doc.save {doc}`,
/// `catalog.save {item}`): the properties of the envelope it writes
/// (`DocumentInput`, `CatalogItemInput`) and of the one it read (`Document`, `CatalogItem` — a
/// client sends back what it read), and the text of a known reference next to it (`org$`). Read
/// from the published schemas: a key is known exactly when the description says it is.
#[derive(Debug)]
pub(crate) struct Envelope {
    /// The properties of the envelope a client writes, sorted: what a message names.
    input: Vec<String>,
    /// Every known property: written and read.
    known: std::collections::BTreeSet<String>,
}

impl Envelope {
    fn of(input: &Value, read: &Value) -> Self {
        let keys = |v: &Value| -> Vec<String> {
            v["properties"]
                .as_object()
                .map(|m| m.keys().cloned().collect())
                // saturate: a schema without properties (not an object) declares no keys of the envelope
                .unwrap_or_default()
        };
        let mut input_keys = keys(input);
        input_keys.sort_unstable();
        let mut known: std::collections::BTreeSet<String> = input_keys.iter().cloned().collect();
        known.extend(keys(read));
        Envelope {
            input: input_keys,
            known,
        }
    }

    /// Whether a client may send `key` in the envelope.
    pub(crate) fn knows(&self, key: &str) -> bool {
        self.known.contains(key)
            || key
                .strip_suffix(COMPANION)
                .is_some_and(|base| self.known.contains(base))
    }

    /// The keys of the envelope a client writes (for a message).
    pub(crate) fn input(&self) -> &[String] {
        &self.input
    }

    /// Every known key (for the near names of a misspelt one).
    pub(crate) fn known(&self) -> impl Iterator<Item = &str> {
        self.known.iter().map(String::as_str)
    }
}

/// [`Envelope`] of a document: `DocumentInput` ∪ `Document`.
pub(crate) fn document_envelope() -> &'static Envelope {
    static ENVELOPE: std::sync::OnceLock<Envelope> = std::sync::OnceLock::new();
    ENVELOPE.get_or_init(|| Envelope::of(&document_input(), &document()))
}

/// [`Envelope`] of a catalog item: `CatalogItemInput` ∪ `CatalogItem`.
pub(crate) fn catalog_envelope() -> &'static Envelope {
    static ENVELOPE: std::sync::OnceLock<Envelope> = std::sync::OnceLock::new();
    ENVELOPE.get_or_init(|| Envelope::of(&catalog_item_input(), &catalog_item()))
}

/// The catalog item a client sends (`catalog.save {type, item}`).
fn catalog_item_input() -> Value {
    json!({
        "type": "object",
        "title": "Елемент довідника для запису",
        "description": "Елемент, який надсилає клієнт: catalog.new дає заготовку; поля типу — у data (api.schema {ref: \"catalog:<type>\"}); version — з останнього catalog.get",
        "properties": {
            "id": {"anyOf": [component("Id"), {"type": "null"}]},
            "code": {"type": ["string", "null"]},
            "name": {"type": "string"},
            "parent": {"anyOf": [component("Id"), {"type": "null"}]},
            "isGroup": {"type": "boolean"},
            "subtype": {"type": ["string", "null"], "description": "Вид усередині довідника: лише для analytic_object — код виду аналітики; незмінний після вжитку"},
            "data": {"type": "object", "description": "Поля елемента за видом довідника", (Ext::BodyRef.key()): "catalog:{type}"},
            "version": {"type": ["integer", "null"], "minimum": 1},
        },
        (Ext::BodyRef.key()): "catalog:{type}",
    })
}

/// The params of a report (`report.run {code, params}`).
fn report_params() -> Value {
    json!({
        "type": "object",
        "title": "Параметри звіту",
        "description": "Параметри звіту за його метаданими (meta.reports[].params): api.schema {ref: \"report:<code>\"}",
        (Ext::BodyRef.key()): "report:{code}",
    })
}

/// A warning or a notice of a field (`warnings`, `notices` of a response, `engine::notice::Notices`)
/// as the API gives it: the schema of [`rpc_kit::FieldError`], the type the server serializes, so
/// a field of the type is in the schema by construction (the test
/// `the_messages_of_a_response_match_their_schemas` of the server checks the JSON against it).
/// The kit knows no catalogue of notices and types `fix` as an object; its schema is
/// `NoticeFix` ([`notice_fix`]), given a level deeper — `api.schema {ref: "schema:NoticeFix"}` —
/// because every answer with notices would carry its 2,6 КБ (the budgets of `api.module`).
fn field_warning() -> Value {
    let mut v = kernel::<rpc_kit::FieldError>();
    if let Some(m) = v.as_object_mut() {
        m.remove("description");
    }
    v["title"] = json!("Попередження поля");
    v["properties"]["fix"]["description"] =
        json!("How to fix it: api.schema {ref: \"schema:NoticeFix\"}");
    v
}

/// The message of a 1001 error (`data.details[]`, [`rpc_kit::FieldError::details_json`]): a
/// [`field_warning`] whose `code` and `pointer` are always there.
fn field_error() -> Value {
    json!({
        "type": "object",
        "title": "Помилка поля",
        "allOf": [component("FieldWarning")],
        "required": ["field", "message", "code", "pointer"],
    })
}

/// An error of a step of a failed closing of a month (`notices` of `MonthClosed`: the answer of
/// `closing.month.close`, a month of `closing.plan.step` and of `closing.year.close`;
/// `MonthCloseDone::of`): a [`field_warning`] about a step, not about a value of the request —
/// `field` is the step code, `code` that of its diagnostic, and no `pointer`, which only a value of
/// a request has ([`field_error`]).
fn closing_step_error() -> Value {
    json!({
        "type": "object",
        "title": "Помилка кроку закриття",
        "description": "field — код кроку (closing.month.get: steps[].code), code — код діагностики; поля запиту за помилкою немає, тож і pointer немає",
        "allOf": [component("FieldWarning")],
        "required": ["field", "message", "code"],
    })
}

/// `NoticeFix`, the action of a code of a catalogue ([`crate::notice::Fix`]), with the components
/// it points to: made as the schema of a result makes it (`rpc_kit::result_schema_of`), so the
/// component is the one `notices.list` brings, not a second description.
fn notice_fix() -> Map<String, Value> {
    let schema = rpc_kit::result_schema_of::<Option<crate::notice::Fix>>();
    match schema
        .as_ref()
        .and_then(|s| s.pointer("/components/schemas"))
        .and_then(Value::as_object)
    {
        Some(defs) => defs.clone(),
        // The test of the components names a `NoticeFix` that is missing.
        None => Map::new(),
    }
}

fn shortage() -> Value {
    json!({
        "type": "object",
        "title": "Нестача",
        "required": ["key", "resource", "balance", "dims"],
        "properties": {
            "key": {"type": "string", "description": "Ключ залишку: «Склад: Основний; Номенклатура: Цукор»"},
            "resource": {"type": "string", "description": "Ресурс: «Кількість», «Сума»"},
            "balance": {"type": "string", "description": "Залишок після документа (від'ємний)"},
            "dims": {"type": "object", "description": "Значення вимірів за іменами"},
            "document": {"type": "object", "required": ["id", "title"],
                         "properties": {"id": component("Id"), "title": {"type": "string"}, "date": component("Date")}},
        },
    })
}

fn violation() -> Value {
    json!({
        "type": "object",
        "title": "Порушення правила цілісності",
        "required": ["code", "label", "norm", "message", "details"],
        "properties": {
            "code": {"type": "string"},
            "label": {"type": "string"},
            "norm": {"type": "string"},
            "message": {"type": "string"},
            "org": component("Id"),
            "document": component("Id"),
            "document$": {"type": "string"},
            "details": {},
        },
    })
}

/// One error case of the catalogue: a component of `components.errors` (keyed by `key`), the
/// schema of its `data` and the next step for an agent.
pub struct ErrorCase {
    /// The key in `components.errors` (`UPPER_SNAKE_CASE`).
    pub key: &'static str,
    pub code: i64,
    /// The name of the case (`message` of the component; the real `error.message` is concrete).
    pub message: &'static str,
    /// `data.kind` the server sends today.
    pub kind: &'static str,
    /// The component of the schema of `data`.
    pub data_schema: &'static str,
    pub data: fn() -> Value,
    /// What it means and what to do next (Ukrainian).
    pub next: &'static str,
    /// Returned by any method (protocol, session): marked `global` in `x-errors`, not listed per method.
    pub global: bool,
}

fn kind_only(kind: &str) -> Value {
    json!({"type": "object", "required": ["kind"], "properties": {"kind": {"const": kind}}})
}

/// The catalogue.
pub const ERRORS: &[ErrorCase] = &[
    ErrorCase {
        key: "PARSE_ERROR",
        code: -32700,
        message: "Тіло запиту не є JSON",
        kind: "",
        data_schema: "NoErrorData",
        data: || json!({"not": {}}),
        next: "Виправте серіалізацію запиту",
        global: true,
    },
    ErrorCase {
        key: "INVALID_REQUEST",
        code: -32600,
        message: "Некоректний запит JSON-RPC",
        kind: "",
        data_schema: "NoErrorData",
        data: || json!({"not": {}}),
        next: "Надішліть {jsonrpc: \"2.0\", id, method, params}",
        global: true,
    },
    ErrorCase {
        key: "METHOD_NOT_FOUND",
        code: -32601,
        message: "Метод не знайдено",
        kind: "METHOD_NOT_FOUND",
        data_schema: "MethodNotFoundErrorData",
        data: || kind_only("METHOD_NOT_FOUND"),
        next: "Знайдіть назву через api.search; не повторюйте",
        global: true,
    },
    ErrorCase {
        key: "INVALID_PARAMS",
        code: -32602,
        message: "Некоректні параметри",
        kind: "INVALID_PARAMS",
        data_schema: "InvalidParamsErrorData",
        data: || kind_only("INVALID_PARAMS"),
        next: "params — об'єкт з іменованими полями, не масив",
        global: true,
    },
    ErrorCase {
        key: "INTERNAL",
        code: -32603,
        message: "Внутрішня помилка",
        kind: "INTERNAL",
        data_schema: "InternalErrorData",
        data: || kind_only("INTERNAL"),
        next: "Дефект програми, відкочено: не повторюйте, повідомте людину",
        global: true,
    },
    ErrorCase {
        key: "VALIDATION",
        code: 1001,
        message: "Помилка перевірки полів",
        kind: "VALIDATION",
        data_schema: "ValidationErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "messages"],
                   "properties": {"kind": {"const": "VALIDATION"},
                                  "messages": {"type": "array", "items": component("FieldError")}}})
        },
        next: "Виправте поля з data.messages (pointer) і повторіть",
        global: false,
    },
    ErrorCase {
        key: "PERIOD_LOCKED",
        code: 1002,
        message: "Період закрито",
        kind: "PERIOD_LOCKED",
        data_schema: "PeriodLockedErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "date", "lockDate"],
                   "properties": {"kind": {"const": "PERIOD_LOCKED"}, "date": component("Date"),
                                  "lockDate": component("Date"), "lockedBy": {"type": ["string", "null"]}, "hint": {"type": "string"}}})
        },
        next: "Період закрито (data.lockDate): не змінюйте, спитайте людину",
        global: false,
    },
    ErrorCase {
        key: "INSUFFICIENT_STOCK",
        code: 1003,
        message: "Недостатньо залишку",
        kind: "INSUFFICIENT_STOCK",
        data_schema: "InsufficientStockErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "register", "shortages"],
                   "properties": {"kind": {"const": "INSUFFICIENT_STOCK"}, "register": {"type": "string"},
                                  "shortages": {"type": "array", "items": component("Shortage")}}})
        },
        next: "Бракує залишку (data.shortages): перевірте надходження й дати",
        global: false,
    },
    ErrorCase {
        key: "NOT_FOUND",
        code: 1004,
        message: "Не знайдено",
        kind: "NOT_FOUND",
        data_schema: "NotFoundErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "entity", "id"],
                   "properties": {"kind": {"const": "NOT_FOUND"}, "entity": {"type": "string"}, "id": {"type": "string"}}})
        },
        next: "Знайдіть id через *.list; не вигадуйте id",
        global: false,
    },
    ErrorCase {
        key: "CONFLICT",
        code: 1005,
        message: "Конфлікт версії",
        kind: "CONFLICT",
        data_schema: "ConflictErrorData",
        data: || {
            json!({"type": "object", "required": ["kind"],
                   "properties": {"kind": {"const": "CONFLICT"}, "entity": {"type": "string"}, "id": {"type": "string"},
                                  "currentVersion": {"type": "integer"}, "yourVersion": {"type": ["integer", "null"]},
                                  "changedBy": component("UserRef"), "changedAt": component("Timestamp"),
                                  "action": {"type": "string"}}})
        },
        next: "Прочитайте знову (get) і повторіть зміну з новою version",
        global: false,
    },
    ErrorCase {
        key: "BUSINESS",
        code: 1006,
        message: "Порушено правило обліку",
        kind: "BUSINESS",
        data_schema: "BusinessErrorData",
        data: || {
            json!({"type": "object", "required": ["kind"],
                   "properties": {"kind": {"type": "string", "description": "BUSINESS; випадки з даними — OTHER_SESSIONS, NOT_HIRED, MIGRATION_ERRORS, NO_BASE; UNREGISTERED_DOCUMENT_TYPES — перепроведення неможливе: у періоді є проведені документи типів, яких немає в програмі (documents); NO_EXPLANATION — пояснення числа немає (reason, cause, hint, userHint), це стан, а не збій"},
                                  "reason": {"enum": NO_EXPLANATION_REASONS, "description": "NO_EXPLANATION: NOT_CALCULATED — пояснення числа у версії немає; NOT_REPRODUCED — заповнене значення змінено (expected — число розрахунку, actual — документа)"},
                                  "cause": {"enum": NO_EXPLANATION_CAUSES, "description": "NO_EXPLANATION — чому пояснення немає: TYPE_NOT_EXPLAINED — документи виду не пояснюються; SUBJECT_NOT_EXPLAINED — вид пояснюється, але жодне його правило не пояснює це число (його вводять, переносять з іншого документа чи складають без правила); VERSION_WITHOUT_SET — версію записано без пояснень (запишіть ще раз); NOT_IN_SET — число введено вручну; NO_VALUE — такого рядка чи значення у версії немає; CHANGED_AFTER_FILL — значення змінено після «Заповнити» (reason NOT_REPRODUCED)"},
                                  "hint": {"type": "string", "description": "NO_EXPLANATION: що робити, з методами API"},
                                  "userHint": {"type": "string", "description": "NO_EXPLANATION: те саме мовою бухгалтера, для картки"},
                                  "documents": {"type": "array", "description": "UNREGISTERED_DOCUMENT_TYPES: кожен документ періоду, тип якого програма не знає (тип перейменовано або модуль не входить до програми)",
                                                "items": {"type": "object", "required": ["id", "type", "number", "date"],
                                                          "properties": {"id": component("Id"), "type": {"type": "string", "description": "код типу, як його записано в базі"},
                                                                         "number": {"type": "string"}, "date": component("Date")}}}}})
        },
        next: "Правило обліку не дозволяє: прочитайте message, без змін не повторюйте",
        global: false,
    },
    ErrorCase {
        key: "NOT_LOGGED_IN",
        code: 1007,
        message: "Вхід не виконано або сеанс завершено",
        kind: "NOT_LOGGED_IN",
        data_schema: "AuthErrorData",
        data: || {
            json!({"type": "object", "required": ["kind"],
                   "properties": {"kind": {"enum": not_logged_in_kinds()},
                                  "reason": {"enum": SESSION_END_REASONS, "description": "SESSION_ENDED: чому. PASSWORD_CHANGED — пароль людини змінено; BASE_ADOPTED — базу відновлено з копії на цьому сервері; BASE_CHANGED, ACCESS_CHANGED — базу замінено чи права людини змінено після видачі делегованого токена; TOKEN_REVOKED — токен агента відкликано; TOKEN_EXPIRED — строк делегованого токена минув; TOKEN_STALE — сервер перезапущено"},
                                  "by": {"type": "object", "properties": {"name": {"type": "string"}}}}})
        },
        next: "Увійдіть: infobase.list → baseId (баз немає — infobase.create {firstUser} дає token); auth.user.list {baseId} → userId; auth.login → token",
        global: true,
    },
    ErrorCase {
        key: "FORBIDDEN",
        code: 1007,
        message: "Токен агента не дає доступу",
        kind: "FORBIDDEN",
        data_schema: "ForbiddenErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "method", "reason"],
                   "properties": {"kind": {"const": "FORBIDDEN"},
                                  "method": {"type": "string"},
                                  "reason": {"enum": ForbiddenReason::CODES,
                                             "description": "READ_ONLY — токен лише для читання, а метод записує; ADMIN — адміністрування чи дія поза програмою, лише для людини"},
                                  "effect": {"type": "string"},
                                  "need": {"const": "WRITE", "description": "для READ_ONLY: потрібен токен з доступом WRITE"}}})
        },
        next: "Доступ дає людина (data.reason)",
        global: true,
    },
    ErrorCase {
        key: "INTEGRITY",
        code: 1008,
        message: "Порушено правило цілісності обліку",
        kind: "INTEGRITY",
        data_schema: "IntegrityErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "violations"],
                   "properties": {"kind": {"const": "INTEGRITY"},
                                  "violations": {"type": "array", "items": component("Violation")}}})
        },
        next: "Дефект програми, відкочено: зупиніться, повідомте людину (data.violations)",
        global: false,
    },
    ErrorCase {
        key: "BUSY",
        code: 1009,
        message: "База зайнята іншою операцією",
        kind: "BUSY",
        data_schema: "BusyErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "retryAfterMs"],
                   "properties": {"kind": {"enum": BusyKind::CODES,
                                           "description": "BUSY — блокування запису бази тримає інша операція чи інший процес довше, ніж дозволено чекати; UPGRADING — базу оновлюють до версії програми; GAVE_WAY — пробний метод чи пробний запуск поступився записам інших користувачів (x-holdsWriter)"},
                                  "retryAfterMs": {"type": "integer", "minimum": 0, "description": "пауза перед повтором, мс"}}})
        },
        next: "Виклик нічого не змінив: зачекайте data.retryAfterMs і повторіть той самий виклик з тим самим requestId",
        global: true,
    },
    ErrorCase {
        key: "DAMAGED",
        code: 1010,
        message: "Збережене значення пошкоджено",
        kind: "DAMAGED",
        data_schema: "DamagedErrorData",
        data: || {
            json!({"type": "object", "required": ["kind", "messages"],
                   "properties": {"kind": {"const": "DAMAGED"},
                                  "document": component("Id"),
                                  "messages": {"type": "array", "items": component("FieldError"),
                                               "description": "поля, значення яких у базі не читається (code DAMAGED), з назвами полів"}}})
        },
        next: "doc.get data.document: виправте поля data.messages і запишіть",
        global: true,
    },
];

/// The case of a declared error code.
pub fn case_of(code: crate::usecase::ErrorCode) -> &'static ErrorCase {
    use crate::usecase::ErrorCode as E;
    let key = match code {
        E::Validation => "VALIDATION",
        E::PeriodLocked => "PERIOD_LOCKED",
        E::InsufficientStock => "INSUFFICIENT_STOCK",
        E::NotFound => "NOT_FOUND",
        E::Conflict => "CONFLICT",
        E::Business | E::Refused(_) => "BUSINESS",
        E::Integrity => "INTEGRITY",
    };
    // saturate: every kind of an error is in ERRORS (the first is the fallback of a test of the table)
    ERRORS.iter().find(|e| e.key == key).unwrap_or(&ERRORS[0])
}

/// `components.errors`: one Error Object per case (the specification does not allow `x-`
/// extensions in it: the data schemas and the hints are in `x-errors`).
pub fn errors() -> Map<String, Value> {
    ERRORS
        .iter()
        .map(|e| {
            (
                e.key.to_string(),
                json!({"code": e.code, "message": e.message}),
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_code_of_the_engine_has_a_case() {
        for code in [
            -32700, -32600, -32601, -32602, -32603, 1001, 1002, 1003, 1004, 1005, 1006, 1007, 1008,
            1009,
        ] {
            assert!(ERRORS.iter().any(|e| e.code == code), "{code}");
        }
        // The kinds are those the engine sends today.
        use crate::error::Error;
        let probes = [
            Error::Validation { messages: vec![] },
            Error::not_found("document", "x", "нема"),
            Error::Business("ні".into()),
            Error::InvalidParams("x".into()),
            Error::MethodNotFound("x".into()),
            Error::Internal("x".into()),
            Error::busy(crate::error::BusyKind::Busy),
        ];
        for e in probes {
            let case = ERRORS.iter().find(|c| c.code == e.code()).unwrap();
            assert_eq!(case.kind, e.kind(), "{}", case.key);
        }
        let shared = shared();
        for e in ERRORS {
            assert!(shared.contains_key(e.data_schema), "{}", e.data_schema);
        }
    }
}
