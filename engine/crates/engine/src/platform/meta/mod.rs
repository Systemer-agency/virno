//! Metadata used by the Flutter client to build forms, and by the engine for generic validation.

pub mod actions;
pub mod base_date;
pub mod base_side;
pub mod capabilities;
pub mod choice;
pub mod command_marks;
pub mod derived;
pub mod field_states;
pub mod fields;
pub mod info_meta;
pub mod matrix;
pub mod party;
pub mod relations;
pub mod sections;
pub mod unknown_keys;
pub(crate) mod validation;
pub(crate) mod value_access;
pub mod workspace;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::platform::meta::capabilities::{Capability, OptionalSource};
use crate::platform::meta::sections::Visibility;
use crate::platform::print::PrintFormRef;

pub use matrix::{MatrixInfo, MatrixShape, ValueTone};
pub use party::{BLANK_VALUE, PartyMeta, PartyRole, PartySide};

/// Kind of a field (`FieldMeta.kind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldKind {
    String,
    Text,
    Int,
    Decimal,
    Amount,
    Qty,
    Price,
    Rate,
    Date,
    /// Month `"YYYY-MM"` (payroll month, period of action, report period).
    Period,
    Bool,
    Enum,
    Ref,
    Account,
    /// A value object with parts (an address, a full name): a JSON object of the parts plus the
    /// read-only `presentation` (`engine::typed::composite`).
    Composite,
    /// A block «Аналітика»: `{"<код виду>": "<id>"}`.
    // [`crate::analytics::Analytics`]: of a header, a row or a card
    Analytics,
    /// «Адреса витрат»: `{"account": "92", "analytics": {…}}`.
    // [`crate::analytics::CostAddress`]
    CostAddress,
    /// The parts of «Розподілити рядок»: `{"share": "WEIGHT", "parts": [{"<ціль>": …, "value": "1"}]}`.
    // [`crate::analytics::split::AnalyticsSplit`]: added by the platform next to the
    // split target of a row, never declared by a module
    AnalyticsSplit,
}

/// The part «рахунок» of a cost address ([`FieldMeta::address_account`]).
pub const ADDRESS_ACCOUNT: &str = "account";

/// The key of the analytics of a cost address: `{"account": "23", "analytics": {"<kind>": id}}`.
pub const ADDRESS_ANALYTICS: &str = "analytics";

/// The default of a cost address field: the address with only the account `account`,
/// `{"account": "92"}` (the card fills in the rest from the analytics of the account).
pub fn address_default(account: &str) -> Value {
    Value::Object(serde_json::Map::from_iter([(
        ADDRESS_ACCOUNT.to_string(),
        Value::String(account.to_string()),
    )]))
}

/// The name of the part of a cost address that holds the value of the kind `kind`:
/// `analytics.<kind>`, which is the path of the value in the address and of its error.
pub fn address_part_name(kind: &str) -> String {
    format!("analytics.{kind}")
}

/// What a `ref` field points to (`FieldMeta.refKind`); absent means a catalog item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RefKind {
    /// A catalog item: the client picks it with `catalog.list {type: refType}`.
    Catalog,
    /// A document: the client picks it with `doc.list {types: [refType]}`.
    Document,
}

/// Option of an `enum` field; `fieldStates.<field>.options` lists those of the organization.
// A value that a module adds to a list of the core follows the profile of the organization:
// `fieldStates.<field>.options` lists only the values visible for it (and the saved one), and
// saving a new hidden value is a 1001 error on the field. Values of an open list also follow the
// profile: a value that a module adds to a list of the core (a contract kind of «Комісія і
// переробка») carries the [`Visibility`] of that module
// ([`crate::field_states::hidden_value_errors`]).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EnumValue {
    pub value: String,
    pub label: String,
    /// What the value means as a status (of a closing step, a reservation, a filing): the client
    /// maps it to its tone.
    // No colours or icons on the server.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<ValueOutcome>,
    /// A short explanation of the value for the accountant: its meaning and the norm («переробка
    /// давальницької сировини: субрахунок 206, ПКУ пп. 14.1.41»). The client shows it next to
    /// the option.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The organizations the value is offered to; absent — every one.
    // The profile condition of the module that added it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<Visibility>,
    /// Why the value is not offered: the reason of the save error.
    // When [`Self::visible`] does not hold («організація не веде облік запасів»).
    #[serde(
        default,
        rename = "hiddenHint",
        skip_serializing_if = "Option::is_none"
    )]
    pub hidden_hint: Option<String>,
    /// Fields of the same form that this value fills when it is chosen (`{kind: "PURCHASE"}` of
    /// «Операційна оренда — орендар»): applied by the field links (`choice.links.calculate`,
    /// `doc.recalculate {changed}`) and to a new item from a picker (`catalog.new`). The accountant
    /// may change the filled field afterwards.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub sets: std::collections::BTreeMap<String, Value>,
    /// The value is offered and accepted only while the [`Condition`] over the other fields of the
    /// same form holds (for the tax group of an intangible asset, only the groups of intangible
    /// assets for an account 12x). This is one rule for the options of the instance
    /// (`fieldStates.<field>.options`) and for the save check, so the list offers only what the
    /// server accepts. [`EnumValue::hidden_hint`] is the reason for the rejection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    /// The permission needed to choose the value ([`Self::requires`]). Not serialized: the metadata
    /// are the same for everybody, and the state of the instance tells the caller.
    #[serde(skip)]
    pub requires: Option<ValueRequires>,
}

/// The permission that an `enum` value needs: an action on the documents of the types with a
/// capability. For example, «Виплата заробітної плати» of «Списання з банківського рахунку» needs
/// the posting of a «Виплата зарплати» (`Cap::SalaryPayout`), so the treasurer cannot pay the
/// salary around it. A caller who has the action on none of these types sees the value disabled
/// with the reason (`fieldStates.<field>.disabledOptions`), and a write that sets it is rejected
/// with 1007 ([`value_access`]). A build without a type of that capability does not restrict the
/// value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValueRequires {
    pub capability: Capability,
    pub action: crate::platform::access::DocAction,
}

impl EnumValue {
    pub fn new(value: &str, label: &str) -> Self {
        EnumValue {
            value: value.to_string(),
            label: label.to_string(),
            ..EnumValue::default()
        }
    }

    /// See [`Self::hint`].
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }

    /// Offers the value only to the organizations of `visible`; `hidden_hint` is the reason
    /// shown when a hidden value is saved (see [`Self::visible`]).
    pub fn visible(mut self, visible: Visibility, hidden_hint: &str) -> Self {
        self.visible = Some(visible);
        self.hidden_hint = Some(hidden_hint.to_string());
        self
    }

    /// Offers and accepts the value only while `when` holds over the form (see [`Self::when`]);
    /// `refusal` is the error text of a save that sets it otherwise.
    pub fn offered_when(mut self, when: Condition, refusal: &str) -> Self {
        self.when = Some(when);
        self.hidden_hint = Some(refusal.to_string());
        self
    }

    /// The value is offered only to a caller with `action` on a document type with the
    /// capability `cap` ([`ValueRequires`]).
    pub fn requires(
        mut self,
        cap: impl Into<Capability>,
        action: crate::platform::access::DocAction,
    ) -> Self {
        self.requires = Some(ValueRequires {
            capability: cap.into(),
            action,
        });
        self
    }

    /// See [`Self::sets`].
    pub fn sets(mut self, field: &str, value: Value) -> Self {
        self.sets.insert(field.to_string(), value);
        self
    }

    /// Whether the value is offered to an organization with `profile` (`None`, no organization:
    /// every value is).
    pub fn offered_to(&self, profile: Option<&dyn sections::ProfileFacts>) -> bool {
        profile.is_none_or(|p| self.visible.as_ref().is_none_or(|v| v.holds(p)))
    }
}

/// Meaning of an enum value that is a status ([`EnumValue::outcome`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ValueOutcome {
    /// Finished successfully (a step done, a declaration filed, a reservation granted).
    Done,
    /// Finished, but needs the accountant's attention.
    Attention,
    /// Failed (a step with an error).
    Failed,
    /// Not finished yet (open, submitted, not run).
    Pending,
    /// Neither success nor failure (skipped, cancelled).
    Neutral,
}

/// What the value of a field means (`FieldMeta.semantic`). The client chooses the editor and the
/// formatting by it; the server keeps validating by `kind`, `constraints` and `check`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldSemantic {
    /// The IBAN of a bank account, checked by the single IBAN rule of the program
    /// (`kernel::requisites::check_iban`): a failure is an **error** on every such field; spaces
    /// and case are ignored (UA: 29 characters).
    Iban,
    /// 8-digit ЄДРПОУ code of a legal entity.
    Edrpou,
    /// 10-digit РНОКПП of an individual.
    Rnokpp,
    /// ЄДРПОУ (8 digits) or РНОКПП (10 digits), chosen by length.
    EdrpouOrRnokpp,
    /// ІПН of a VAT payer: 12 digits (legal entity) or 10 digits (ФОП).
    Ipn,
    Email,
    Phone,
    Url,
    /// A calendar year (`2026`), written without thousands separators.
    Year,
    /// A code of a classifier or a numeric code, written as is (`1701`, `46.37`, `01`).
    Code,
    /// A percentage (`20` means 20 %).
    Percent,
    /// ISO 4217 currency code (`980`, `USD`).
    CurrencyCode,
    /// A time of day «ГГ:ХВ» (`08:30`, `20:00`) in a `string` field. `App::build` gives the
    /// field the pattern [`TIME_PATTERN`] unless the module set one.
    Time,
    /// An address (a composite field, `engine::typed::composite`).
    Address,
    /// A person's full name: surname, name, patronymic (a composite field).
    PersonName,
}

/// The format of a field with the semantic [`FieldSemantic::Time`]: hours `00`–`23` and minutes
/// `00`–`59`, two digits each («ГГ:ХВ»). Checked by LIVR `like` (`usecase::meta_schema`); the
/// message is in `usecase::messages`.
pub const TIME_PATTERN: &str = r"^([01]\d|2[0-3]):[0-5]\d$";

impl FieldSemantic {
    /// The semantic that `check`, a check-digit validation, implies.
    pub fn of_check(check: FieldCheck) -> Self {
        match check {
            FieldCheck::Edrpou => FieldSemantic::Edrpou,
            FieldCheck::Rnokpp => FieldSemantic::Rnokpp,
            FieldCheck::EdrpouOrRnokpp => FieldSemantic::EdrpouOrRnokpp,
            FieldCheck::Ipn => FieldSemantic::Ipn,
        }
    }
}

/// The condition of choice of an account without subaccounts ([`FieldMeta::posting_account`]).
pub const LEAF_PARAM: &str = "$leaf";

/// The condition of choice of an account by its code or the code of its parent (`$account`:
/// a prefix of the code, [`FieldMeta::posting_account`]).
pub const ACCOUNT_PARAM: &str = "$account";

/// Constraints of a field value, the single source of the limits: the LIVR schemas of `doc.save`,
/// `doc.recalculate`, document commands and `catalog.save` are built from them (`maxLength` →
/// `max_length`, `min` → `min_number`, `max` → `max_number`, `pattern` → `like`).
// `FieldMeta.constraints`; `usecase::meta_schema`. When a module's own rule reports the same field,
// its specific message is kept (the engine's message wins).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldConstraints {
    /// Most characters of a `string` / `text` value (after trimming).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_length: Option<u32>,
    /// Least value of a number field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min: Option<i64>,
    /// Greatest value of a number field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max: Option<i64>,
    // A plausibility bound on an input that the accountant may change: the metadata names the
    // setting instead of a number that would go stale; it is used in place of `max`, not together
    // with it. The greatest value is the value of this setting of the program (its code). This is
    // not a doc comment because the description would go into the schema of `api.module meta` (its
    // budget).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub max_setting: Option<String>,
    /// Regular expression the whole `string` value matches (JavaScript syntax without flags,
    /// as LIVR `like`): `^\d{8}$`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

impl FieldConstraints {
    pub fn is_empty(&self) -> bool {
        self.max_length.is_none()
            && self.min.is_none()
            && self.max.is_none()
            && self.max_setting.is_none()
            && self.pattern.is_none()
    }
}

/// Role of a standard header field of a document (`FieldMeta.role`): the same meaning in every
/// document type, so the client lays them out and finds them alike.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldRole {
    /// Number of the document.
    Number,
    /// Date of the document.
    Date,
    /// Organization of the document.
    Org,
    /// Comment of the document.
    Comment,
    /// The counterparty of the operation.
    Counterparty,
    /// The contract with the counterparty.
    Contract,
    /// The warehouse of the operation.
    Warehouse,
    /// The amount of the document (entered in the header).
    Amount,
    /// The document currency.
    Currency,
    /// The kind of the operation («Вид операції»), a column of the journals.
    // An operation field (`#[field(op)]`) or an enum that a module marks this way
    // (`meta = |f| f.role(FieldRole::Operation)`); `doc.list` shows its value in the «Вид операції»
    // column of the journals. A plain comment, because the doc of a variant is its description in
    // `rpc.discover`, within the budget of `api.module meta` (`MODULE_FULL_BUDGET`).
    Operation,
}

/// Check-digit validation of a field. A failed check is a **warning** in the `warnings` of the API
/// object, never an error: the item is saved as entered. The IBAN is not here: its checksum is an
/// error on every field with the semantic [`FieldSemantic::Iban`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FieldCheck {
    /// 8-digit ЄДРПОУ code of a legal entity.
    Edrpou,
    /// 10-digit РНОКПП of an individual.
    Rnokpp,
    /// ЄДРПОУ (8 digits) or РНОКПП (10 digits), chosen by length.
    EdrpouOrRnokpp,
    /// ІПН of a VAT payer: 12 digits (legal entity) or 10 digits (ФОП).
    Ipn,
}

/// Where a document type, catalog type or report appears in the sections of the client
/// (`meta.sections`). One type may have several placements (`counterparty` in «Продаж» and
/// «Закупівля»).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Placement {
    /// Section code (`sales`, `purchases`, …; see `sections::STANDARD_SECTIONS`).
    pub section: String,
    /// Group of the section page: `documents`, `catalogs`, `reports`, `processors`,
    /// `regulatory`.
    pub group: String,
    /// Order within the group (ascending).
    pub order: u32,
    /// Label shown instead of the type label (e.g. «Стан розрахунків з покупцями»).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// Preset report parameters passed by the link (`{"side": "CUSTOMER"}`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub params_preset: Option<Value>,
    /// Hidden items are left out of `meta.sections` unless `all` is requested.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible: Option<Visibility>,
    /// The label by the organization's profile: the first whose `applies` holds, else `label`.
    // «Декларація з ПДВ (F0200126)» of a ФОП, «(J0200126)» of a legal entity
    // ([`Placement::label_for`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels_by: Vec<PlacementLabel>,
    // The placement shows the object in the section but gives no permission through the bricks of
    // the section (`Placement::without_grant`); not serialized.
    #[serde(skip)]
    pub(crate) without_grant: bool,
}

impl Placement {
    pub fn new(section: &str, group: &str, order: u32) -> Self {
        Placement {
            section: section.to_string(),
            group: group.to_string(),
            order,
            label: None,
            params_preset: None,
            visible: None,
            labels_by: Vec::new(),
            without_grant: false,
        }
    }
    /// The label `label` for the organizations whose profile meets `when` ([`Placement::labels_by`]).
    pub fn label_when(mut self, when: Visibility, label: &str) -> Self {
        self.labels_by.push(PlacementLabel {
            applies: when,
            label: label.to_string(),
        });
        self
    }
    /// The label of the item for `profile`: the first of [`Placement::labels_by`] whose condition
    /// holds, else [`Placement::label`]. Without a profile it is [`Placement::label`].
    pub fn label_for(&self, profile: Option<&dyn sections::ProfileFacts>) -> Option<&str> {
        profile
            .and_then(|p| self.labels_by.iter().find(|l| l.applies.holds(p)))
            .map(|l| l.label.as_str())
            .or(self.label.as_deref())
    }
    /// The placement shows the object in its section, but the bricks of the section give no
    /// permission on it: for an object with personal data whose permission comes from another
    /// placement or a brick (D13).
    pub fn without_grant(mut self) -> Self {
        self.without_grant = true;
        self
    }
    /// Whether the placement gives no permission to the bricks of its section.
    pub fn gives_no_grant(&self) -> bool {
        self.without_grant
    }
    pub fn label(mut self, label: &str) -> Self {
        self.label = Some(label.to_string());
        self
    }
    pub fn params_preset(mut self, params: Value) -> Self {
        self.params_preset = Some(params);
        self
    }
    pub fn visible(mut self, visible: Visibility) -> Self {
        self.visible = Some(visible);
        self
    }
}

// A label of a placement for the organizations whose profile meets `applies`
// ([`Placement::labels_by`]). A condition over the profile is called `applies` / `visible`
// everywhere; `when` is the form condition `Condition` of meta.model.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct PlacementLabel {
    pub applies: Visibility,
    pub label: String,
}

/// For subconto fields whose reference type depends on the selected account: the name of the
/// account field in the same row/header and the subconto position (1..=3).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubcontoOf {
    pub account_field: String,
    pub index: u8,
}

/// The tag in the ДПС XML that a card field goes into ([`FieldMeta::xml_tag`]).
#[derive(Clone, Copy)]
pub struct XmlTag {
    /// The tag (`RXXXXG105_2S`, `HKATOTTG`).
    pub tag: &'static str,
    /// The simple type of `common_types.xsd` the value has ([`kernel::XmlCode::XSD_TYPE`]).
    pub xsd_type: &'static str,
    /// The check of the field type ([`kernel::XmlCode::problem`]): it gives the error of the field
    /// when the card is saved ([`crate::meta::validation`]).
    pub problem: fn(&str) -> Option<String>,
}

impl PartialEq for XmlTag {
    fn eq(&self, other: &Self) -> bool {
        self.tag == other.tag && self.xsd_type == other.xsd_type
    }
}

impl Eq for XmlTag {}

impl std::fmt::Debug for XmlTag {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("XmlTag")
            .field("tag", &self.tag)
            .field("xsd_type", &self.xsd_type)
            .finish_non_exhaustive()
    }
}

/// Field description.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a field of the metadata, each declared by its own attribute (the JSON of the client)"
)]
pub struct FieldMeta {
    pub name: String,
    pub label: String,
    pub kind: FieldKind,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_type: Option<String>,
    /// `ref_type` is the first registered document type with this capability
    /// ([`FieldMeta::document_ref_with`]); `App::build` resolves it. Not serialized.
    #[serde(skip)]
    pub ref_capability: Option<Capability>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_values: Option<Vec<EnumValue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default: Option<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Set for subconto fields (`kind = ref`, `refType` resolved from the account's subconto).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subconto_of: Option<SubcontoOf>,
    /// `document` for references to documents.
    // `App::build` sets it for every `ref` field whose `refType` is a registered document type (or
    // `document`). A plain comment, to stay within the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_kind: Option<RefKind>,
    // The link kind of a field that refers to a document (`PAYS`: «оплачує»). Every field of a
    // document, of its table part and of an extension with `refKind: DOCUMENT` has one
    // (`App::build` D21). It is not in the metadata of the API because no reader of `meta.*` needs
    // it and it would cost bytes of the `meta` budget: the client and an agent get every node of
    // «Пов'язані документи» with its kind from `links.get` / `links.group.list`.
    #[serde(skip)]
    pub link: Option<crate::platform::links::LinkKind>,
    // The document types that a link by a capability names (`Link<K, ByCap<C>>`), by code;
    // `refType` is that type if there is only one, `document` otherwise. Not in the metadata of the
    // API, like `link`.
    #[serde(skip)]
    pub ref_types: Vec<String>,
    /// The tag in the ДПС XML that the field value goes into, and the XSD simple type whose format
    /// the type of the field has (`#[field(xml_tag = "…")]`, [`kernel::XmlCode`]). Not in the
    /// metadata of the API.
    #[serde(skip)]
    pub xml_tag: Option<XmlTag>,
    /// The field of the form that holds the subconto kind whose catalog (`meta.subcontoKinds`) the
    /// `ref` field takes; documents if the kind has none.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ref_type_of: Option<String>,
    /// The subtype of the items of a subtyped catalog that the `ref` field takes
    /// (`catalog.list {subtype}`).
    // [`CatalogTypeMeta::subtyped`]; `catalog.new {subtype}` as well: the objects of one analytic
    // type (the order of production → its object «Виробниче замовлення»). The document or the card
    // checks the value it posts. A plain comment, to stay within the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    /// `enumValues` are the registered subconto kinds; `App::build` fills them in.
    #[serde(skip)]
    pub subconto_kinds: bool,
    /// `enumValues` are the analytic types (`analytic_type`), not only the subconto kinds.
    // The subconto kinds, «Об'єкт витрат» and the types of the modules: a report that reads a type
    // by `Expr::Analytic`; `App::build` fills them in. A plain comment: the budget of
    // `api.module meta`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub analytic_types: bool,
    /// Check-digit validation reported as a warning.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check: Option<FieldCheck>,
    /// Shown only while the condition over the fields of the form (the row first, then the
    /// header) holds; the value is stored as usual.
    // A module clears the value in `recalc` when it must not stay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub visible_when: Option<Condition>,
    // The condition of the field over the profile of the organization on the date of the instance:
    // the field is not shown to an organization it does not apply to (the VAT rate of an item to a
    // non-payer; the profile fact is `vatPayer`, not «the VAT module», because the core knows no
    // module). A field that a module adds takes the applicability of the module.
    // `fieldStates.<field>.visible` reports it for the instance.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    /// The wordings of the field by the profile of the organization: the first whose condition
    /// holds replaces the label and the hint.
    // For example, a legal entity on the single tax is told about J0103509, a ФОП about F0103309,
    // and a ФОП of groups 1–2 about its annual declaration; if none applies, the label and the hint
    // of the field are used. An instance reports it in `fieldStates.<field>.label` / `.help` (the
    // server knows the profile on its date); the wizard of a new organization, which has no profile
    // yet, applies the conditions to its draft. No text of a field that depends on the kind of the
    // payer is written in the code of a form or of the client.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wordings: Vec<FieldWording>,
    /// A service field: stored and returned by the API, never shown on the form.
    // `purposeAuto` of a payment keeps the generated purpose, print-cash #3.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hidden: bool,
    /// Choice parameters (1C «параметри вибору») of a `ref` / `account` field, applied by the
    /// server; `implicit: true` means the program added it.
    // The picker lists, the links, the checks of saving.
    // `engine::choice`; `App::build` appends the implicit rules I1–I6.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choice: Vec<ChoiceParam>,
    /// Filling links: when this field is blank and `field` gets a value, take `attr` of the
    /// object chosen there (`counterparty ← contract.counterparty`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fill_from: Vec<FillFrom>,
    /// A derived field ([`derived`]): the server derives its value by a rule from other
    /// fields of the form until the accountant changes it by hand (`manualFields` of the map
    /// that holds it); the client shows the mark and derives nothing itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub derive: Option<derived::Derive>,
    /// The value of the field decides the postings of the documents that name the object («Платник
    /// ПДВ» of a counterparty decides the VAT of its rows), so the quick card of a new item always
    /// holds it ([`CatalogTypeMeta::complete_quick`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub affects_posting: bool,
    /// A blank field is filled in if exactly one value satisfies the strict conditions.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub auto_fill: bool,
    /// The code of the rule that gives a blank header field of a document its value when the
    /// document is saved (`doc.save`). A higher layer registers the rule with
    /// [`crate::app::AppBuilder::save_fill`] ([`FieldMeta::fill_on_save`]; for a contract field,
    /// the «Основний договір», `engine::settlements::main_contract`). Not serialized: the server
    /// applies it, and the form shows the hint of the field.
    #[serde(skip)]
    pub fill_on_save: Option<&'static str>,
    /// The error of the required field left blank, instead of «Не заповнено поле «…»».
    // [`FieldMeta::when_blank`]; the client that checks the form itself writes the same text.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blank_text: Option<String>,
    /// Tab skips the column (computed amounts of a row). Display only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skip_on_tab: bool,
    /// A number shown without thousands separators (a year, a numeric code).
    // Display only (client and print); the value is stored and validated as usual for its kind.
    // A plain comment: the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plain: bool,
    /// `enumValues` are filled by `App::build` from a registry.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enum_source: Option<EnumSource>,
    /// For an enum of register dimensions: the field of the form holding the register code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dim_of: Option<String>,
    /// For an enum of subconto kinds: the `account` field of the form whose kinds it offers.
    // While it is empty, all kinds are offered; the client shows no more such fields than the
    // account has kinds. See [`FieldMeta::subconto_detail`]; the kinds are the `subconto` of the
    // account in the chart, in order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subconto_kinds_of: Option<String>,
    /// The value is a list of values of the kind (a filter «у списку»).
    // A quick filter of a report builder variant: the client picks several values and shows them as
    // chips. A plain comment: the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub multiple: bool,
    /// The row block «Аналітика» offers «Розподілити рядок».
    // The row amount split between parts, each with its cost address.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub split: bool,
    /// For a block «Аналітика» of one side (`FieldKind::Analytics`): the `account` field of the
    /// same form to whose side the block belongs (`drAnalytics` → `dr` of the manual operation,
    /// `analytics` → `account` of a row of «Введення залишків»). A default value goes into the
    /// block only where the rules allow its type on that account. Not serialized: the server fills
    /// the defaults.
    #[serde(skip)]
    pub analytics_of: Option<String>,
    /// A `string` field holding the `code` of an item of this catalog type (picked from it).
    // For example, the timesheet letter «Р» with `hr.time_code`: F4 and typing work; the text stays
    // a plain code (no id, no data migration). Whether the code must exist is the module's rule
    // (`validate`). A plain comment, to stay within the budget of `api.module meta`
    // (`MODULE_FULL_BUDGET`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_of: Option<String>,
    /// What the value means; derived by the program when the module gives none.
    // [`FieldSemantic`]; `App::build` derives it from `check`, from `plain` (a year or a code),
    // and by the conventional names (`iban`, `email`, `phone`, `year`, `percent`, a `%` in the
    // label of a number).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic: Option<FieldSemantic>,
    /// Limits of the value (see [`FieldConstraints`]); the LIVR rules are built from them.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub constraints: Option<FieldConstraints>,
    /// The server computes the value (`doc.recalculate`, filling commands, `doc.new`): the client
    /// does not expect it to be typed.
    // `App::build` sets it for `skipOnTab` columns and for read-only measures (amounts,
    // quantities, prices, rates, decimals) of documents.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub computed: bool,
    /// A service field: stored with the object but not part of the form (mirrors `hidden`, which
    /// stays for the current client).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub service: bool,
    /// Role of a standard header field of a document (`number`, `date`, `org`, `comment`:
    /// `standardFields`).
    // [`FieldRole`]; `App::build` sets it on the conventional names (`counterparty`, `contract`,
    // `warehouse`, `currency`, `amount`) and adds the four standard fields.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<FieldRole>,
    /// Set if the field is a party of the document (`x-party` in the API schema has the same
    /// shape).
    // [`party::PartyMeta`]: its role (declared, by the operation, or `null`), the deal party
    // (`settles`) or an additional one (`extra`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<party::PartyMeta>,
    /// The field characterizes a catalog item in lists and pickers (ЄДРПОУ of a counterparty,
    /// unit of an item), next to its code and name.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub summary: bool,
    /// A search key: `doc.list {where}` filters by it; filtering by any other field is 1001.
    // `#[field(key)]`: the filter reads its index. A plain comment: the budget of
    // `api.module meta`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub key: bool,
    /// A yes/no column set in one row at most, as a radio button: setting it clears the others.
    // For «Основний» in the kinds of activity of an organization: one main КВЕД. The client
    // enforces this as the value is set; the server checks of the type still reject two rows. A
    // plain comment, to stay within the budget of `api.module meta` (`MODULE_FULL_BUDGET`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub exclusive: bool,
    /// The group of the field on a form («Оплата», «Податки»); absent: the main one.
    // The client groups without knowing the type.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facet: Option<String>,
    /// For an amount (price) field: the field of the form (row, then header) with its currency.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub currency_of: Option<String>,
    /// For a quantity field: the field of the same form that holds its unit of measure.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit_of: Option<String>,
    /// The field must be filled while the condition holds (see [`Condition`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub required_when: Option<Condition>,
    /// The field cannot be changed while the condition holds (see [`Condition`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_only_when: Option<Condition>,
    /// Why the field is read-only while `read_only_when` holds: `fieldStates.<field>.hint`
    /// ([`FieldMeta::read_only_when_hint`]). Not serialized: the text reaches the client only
    /// in the state of an instance.
    #[serde(skip)]
    pub read_only_when_hint: Option<String>,
    /// Values given to [`FieldMeta::outcomes`] that are not options of the enum; `App::build`
    /// reports them. Not serialized.
    #[serde(skip)]
    pub unknown_outcomes: Vec<String>,
    /// The fields of the document a read-only field is computed from
    /// ([`FieldMeta::computed_from`]): a header field (`employee`) or a column of a table part
    /// (`accruals.employee`). Not serialized: the engine reads it
    /// ([`FieldMeta::derived_from`]).
    #[serde(skip)]
    pub computed_from: Vec<String>,
    /// The parts of a `COMPOSITE` field (its dialog) or of a `COST_ADDRESS`: `account` and
    /// `analytics.<код виду>`.
    // See `engine::typed::composite`. For a cost address: the values of analytics by their kind
    // (the item of expenses, the division, the product) with their labels, hints and choice. These
    // are the same fields a document or card would have without the address, checked by the server
    // as fields of the address ([`FieldMeta::address_account`], [`FieldMeta::address_part`]). A
    // plain comment, to stay within the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<FieldMeta>,
    /// What the typed structure the field was generated from tells `App::build` (the marker of a
    /// typed reference, the problems of the declaration, `engine::typed::origin`). Not
    /// serialized, not compared.
    #[serde(skip)]
    pub typed: crate::typed::TypedOrigin,
    /// A cost address whose account follows the rule of its cost centre while the accountant keeps
    /// it (the item of expenses and the division give the account, [`FieldMeta::account_by_rule`]).
    /// A value of a chart subconto kind that the account has no slot for and the organization keeps
    /// no type of (an input of the rule) then goes nowhere. Without this flag, such a value is an
    /// error of its part. Server-side, not serialized.
    #[serde(skip)]
    pub account_by_rule: bool,
    /// A cost address of wages (the card of an employee, its transfer, a civil contract): a value
    /// of a type that may be the cost object, on an account that carries one (23, 24), is an error
    /// of its part, because wages reach the cost objects only through the allocation step
    /// ([`FieldMeta::no_cost_object`]). Server-side, not serialized.
    #[serde(skip)]
    pub no_cost_object: bool,
}

/// The registry that an enum takes its values from ([`FieldMeta::enum_source`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EnumSource {
    /// `(code, label)` of every registered accumulation register, in registration order.
    Registers,
    /// `(name, label)` of the dimensions of all registers, without duplicate names; the field
    /// [`FieldMeta::dim_of`] names the register field.
    RegisterDims,
}

/// Condition on the values offered for a `ref` (or `account`) field (1C «параметр вибору»).
// Module predicates: [`crate::choice::ChoicePredicate`].
///
/// `param` — what is filtered on the target:
/// * a data field of the target catalog item (`counterparty`, `kind`, `currency`) or a header
///   field of the target document type;
/// * a system attribute: `$org`, `$isGroup`, `$id` (with `not` — «не той самий»), `$status`
///   (documents: `posted` / `draft`), `$dateBefore` (documents: date ≤ value),
///   `$currencyCode` (code of the target's currency, `UAH` when blank);
/// * for `account` fields: `$account` (code prefixes), `$leaf` (true), `$quantitative`,
///   `$currency`, `$subconto1` (kind of the first subconto);
/// * a predicate registered by a module: `@employedOn`, `@assetState`, …
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a parameter of a choice, each declared by its own attribute"
)]
pub struct ChoiceParam {
    pub param: String,
    /// Where the expected value comes from.
    #[serde(flatten)]
    pub source: ChoiceSource,
    /// `true` (default): the picker cannot show other values, posting reports an error.
    /// `false`: the picker filters by default but «Показати всі» lifts it; a violation is a
    /// warning, never an error.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub strict: bool,
    /// Negation: the target value must NOT be among the expected ones.
    #[serde(default, rename = "not", skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
    /// The condition applies only while the [`Condition`] over the fields of the form holds
    /// (the same language as `visibleWhen`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Condition>,
    /// Error / warning text instead of the generated one. Placeholders: `{field}` (label of
    /// the field), `{value}` (chosen element), `{actual}` (its attribute), `{expected}`,
    /// `{org}` (organization of the form).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    /// Added by `App::build` (implicit rules I1–I6), shown in meta for the client.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub implicit: bool,
    /// Set for a condition on a predicate that the core names and a module provides
    /// ([`crate::choice::CorePredicate`]): without the provider in the build it is inactive (the
    /// field is not filtered) instead of an error of `build`. Not in the metadata: the condition
    /// looks the same to the client.
    #[serde(skip)]
    pub(crate) provider_optional: bool,
}

/// Source of the expected value of a [`ChoiceParam`]. JSON is flat: the keys of the variant
/// sit next to `param`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum ChoiceSource {
    /// `{"field": "operation", "map": {"CUSTOMER_PAYMENT": ["SALE", "OTHER"]}}`; an unmapped
    /// value of `field` → the condition is not applied.
    Map {
        field: String,
        map: IndexMap<String, Value>,
    },
    /// `{"field": "bankAccount", "attr": "currency"}`: attribute `attr` of the item (data field) or
    /// document (header field) chosen in `field`; `$currencyCode` is the code of its currency
    /// (`UAH` when blank).
    Attr { field: String, attr: String },
    /// `{"field": "counterparty"}`: a field of the same table row, else of the header (for
    /// catalog items: of `data`; for reports: of the params).
    Field { field: String },
    /// `{"context": "ORG" | "DATE" | "PERIOD"}`.
    Context { context: ChoiceContextKey },
    /// `{"value": "SERVICE"}` or `{"value": ["SALE", "OTHER"]}`.
    Value { value: Value },
}

impl ChoiceSource {
    /// The field of the same form that the source reads, if any.
    pub fn form_field(&self) -> Option<&str> {
        match self {
            ChoiceSource::Map { field, .. }
            | ChoiceSource::Attr { field, .. }
            | ChoiceSource::Field { field } => Some(field),
            ChoiceSource::Context { .. } | ChoiceSource::Value { .. } => None,
        }
    }
}

/// Context values of a form: document `org` / `date` / `header.period` (else the
/// month of the date); catalog item `data.org` / today; report `params.org` / `params.date|to|on`
/// / `params.period`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ChoiceContextKey {
    Org,
    Date,
    Period,
}

/// `fillFrom`: when this field is blank and `field` gets a value, take `attr` of that object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FillFrom {
    pub field: String,
    pub attr: String,
}

pub(crate) fn yes() -> bool {
    true
}

pub(crate) fn is_true(v: &bool) -> bool {
    *v
}

fn strings(values: &[&str]) -> Value {
    Value::Array(
        values
            .iter()
            .map(|v| Value::String(v.to_string()))
            .collect(),
    )
}

impl ChoiceParam {
    fn with(param: &str, source: ChoiceSource) -> Self {
        ChoiceParam {
            param: param.to_string(),
            source,
            strict: true,
            negate: false,
            when: None,
            message: None,
            implicit: false,
            provider_optional: false,
        }
    }
    /// `param` equals the value of `field` of the same form (row, then header):
    /// `ChoiceParam::field("counterparty", "counterparty")`.
    pub fn field(param: &str, field: impl AsRef<str>) -> Self {
        Self::with(
            param,
            ChoiceSource::Field {
                field: field.as_ref().to_string(),
            },
        )
    }
    /// `param` is one of the constant values: `ChoiceParam::values("kind", &["SALE", "OTHER"])`.
    pub fn values(param: &str, values: &[&str]) -> Self {
        Self::with(
            param,
            ChoiceSource::Value {
                value: strings(values),
            },
        )
    }
    /// `param` equals a constant JSON value (`true`, a number).
    pub fn value(param: &str, value: Value) -> Self {
        Self::with(param, ChoiceSource::Value { value })
    }
    /// `param` equals attribute `attr` of the object chosen in `field`:
    /// `ChoiceParam::attr("currency", "bankAccount", "currency")`.
    pub fn attr(param: &str, field: impl AsRef<str>, attr: &str) -> Self {
        Self::with(
            param,
            ChoiceSource::Attr {
                field: field.as_ref().to_string(),
                attr: attr.to_string(),
            },
        )
    }
    /// `param` is one of the values mapped from the enum `field`; an unmapped value lifts the
    /// condition: `ChoiceParam::map("kind", "operation", &[("CUSTOMER_PAYMENT", &["SALE"])])`.
    pub fn map(param: &str, field: impl AsRef<str>, map: &[(&str, &[&str])]) -> Self {
        Self::with(
            param,
            ChoiceSource::Map {
                field: field.as_ref().to_string(),
                map: map
                    .iter()
                    .map(|(k, v)| (k.to_string(), strings(v)))
                    .collect(),
            },
        )
    }
    /// `param` takes a context value of the form: `ChoiceParam::context("@employedOn",
    /// ChoiceContextKey::Date)`.
    pub fn context(param: &str, key: ChoiceContextKey) -> Self {
        Self::with(param, ChoiceSource::Context { context: key })
    }
    /// The system attribute `$isGroup` of a hierarchical catalog: groups only (`true`) or
    /// elements only (`false`).
    pub fn is_group(group: bool) -> Self {
        Self::value("$isGroup", Value::Bool(group))
    }
    /// The system attribute `$id`: the object chosen in `field` itself (with [`Self::negate`]: «не
    /// той самий»).
    pub fn same_as(field: impl AsRef<str>) -> Self {
        Self::field("$id", field)
    }
    /// The system attribute `$status` of a document: its status is one of `statuses`.
    pub fn status_in(statuses: &[crate::DocStatus]) -> Self {
        let codes: Vec<&str> = statuses.iter().map(|s| s.code()).collect();
        Self::values("$status", &codes)
    }
    /// The system attribute `$dateBefore` of a document: its date is not later than the context
    /// value `key` of the form.
    pub fn dated_before(key: ChoiceContextKey) -> Self {
        Self::context("$dateBefore", key)
    }
    /// A soft condition: filters the picker by default, «Показати всі» lifts it; a violation
    /// is a warning.
    pub fn soft(mut self) -> Self {
        self.strict = false;
        self
    }
    /// The target value must NOT be among the expected ones.
    pub fn negate(mut self) -> Self {
        self.negate = true;
        self
    }
    /// Applies only while `condition` over the fields of the form holds:
    /// `.when(Condition::field_in("operation", &["SALE"]))`.
    pub fn when(mut self, condition: Condition) -> Self {
        self.when = Some(condition);
        self
    }
    /// Error / warning text (placeholders `{field}`, `{value}`, `{actual}`, `{expected}`,
    /// `{org}`).
    pub fn message(mut self, text: &str) -> Self {
        self.message = Some(text.to_string());
        self
    }
    pub(crate) fn implicit(mut self) -> Self {
        self.implicit = true;
        self
    }
    pub(crate) fn provider_optional(mut self) -> Self {
        self.provider_optional = true;
        self
    }
}

/// A condition on the values of a form (`visibleWhen`, `requiredWhen`, `readOnlyWhen`, `when`):
/// exactly one of `{field, in: [..]}`, `{field, notIn: [..]}`, `{and: [..]}`, `{or: [..]}`. The
/// value of `field` (in a table row, the row's own field, else the header's) is compared by its
/// string form (`true` / `false`, numbers without a trailing `.0`); an empty value (missing,
/// `null`, blank, an empty list) is `""`, so `in: ["", "true"]` means «not set or true». `notIn` is
/// the negation of `in`; an object value is never `in`.
// The single language of `visibleWhen`, `requiredWhen`, `readOnlyWhen` and `ChoiceParam.when` (the
// model has no other shape of a condition). It follows the semantics of LIVR 2.5 `required_if` /
// `when`; a list means «any of». The empty value `""` is the one extension (for the existing
// `visibleWhen` of flags that default to «так»): LIVR cannot name `""` as a value, so its emitter
// writes such a condition as an `or`. An empty value is «not in» unless the list has `""`; an
// object value has no string form, so `in` is false and `notIn` true. Because of
// `deny_unknown_fields`, the retired shape `{field, values}` is no condition.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Condition {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    #[serde(default, rename = "in", skip_serializing_if = "Option::is_none")]
    pub any_of: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub not_in: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub and: Vec<Condition>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub or: Vec<Condition>,
}

impl Condition {
    /// `field` has one of `values`: `Condition::field_in("operation", &["SALE"])`.
    pub fn field_in(field: impl AsRef<str>, values: &[&str]) -> Self {
        Condition {
            field: Some(field.as_ref().to_string()),
            any_of: Some(values.iter().map(|v| v.to_string()).collect()),
            ..Condition::default()
        }
    }

    /// `field` has none of `values`.
    pub fn field_not_in(field: impl AsRef<str>, values: &[&str]) -> Self {
        Condition {
            field: Some(field.as_ref().to_string()),
            not_in: Some(values.iter().map(|v| v.to_string()).collect()),
            ..Condition::default()
        }
    }

    /// All of the conditions hold.
    pub fn all(conditions: Vec<Condition>) -> Self {
        Condition {
            and: conditions,
            ..Condition::default()
        }
    }

    /// At least one of the conditions holds.
    pub fn any(conditions: Vec<Condition>) -> Self {
        Condition {
            or: conditions,
            ..Condition::default()
        }
    }

    /// `self` and `other`.
    pub fn and(self, other: Condition) -> Self {
        Condition::all(vec![self, other])
    }

    /// `self` or `other`.
    pub fn or(self, other: Condition) -> Self {
        Condition::any(vec![self, other])
    }

    /// Whether the condition holds; `get` gives the value of a field of the form (for a table row:
    /// the row first, then the header). A malformed condition (matching no shape or several) is
    /// false; `App::build` rejects it.
    pub fn holds<'v>(&self, get: &dyn Fn(&str) -> Option<&'v Value>) -> bool {
        match (
            &self.field,
            &self.any_of,
            &self.not_in,
            self.and.is_empty(),
            self.or.is_empty(),
        ) {
            (Some(f), Some(values), None, true, true) => {
                condition_text(get(f)).is_some_and(|t| values.contains(&t))
            }
            (Some(f), None, Some(values), true, true) => {
                condition_text(get(f)).is_none_or(|t| !values.contains(&t))
            }
            (None, None, None, false, true) => self.and.iter().all(|c| c.holds(get)),
            (None, None, None, true, false) => self.or.iter().any(|c| c.holds(get)),
            _ => false,
        }
    }

    /// What is wrong with the shape of the condition (exactly one form, a non-empty list of
    /// values), `None` when it is well-formed (nested conditions included).
    pub fn shape_problem(&self) -> Option<String> {
        let forms = [
            self.any_of.is_some(),
            self.not_in.is_some(),
            !self.and.is_empty(),
            !self.or.is_empty(),
        ]
        .iter()
        .filter(|x| **x)
        .count();
        if forms != 1 {
            return Some("a condition needs exactly one of `in`, `notIn`, `and`, `or`".into());
        }
        let values = self.any_of.as_ref().or(self.not_in.as_ref());
        match (&self.field, values) {
            (None, Some(_)) => return Some("`in` / `notIn` needs `field`".into()),
            (Some(_), None) => return Some("`field` goes with `in` / `notIn` only".into()),
            (Some(_), Some(v)) if v.is_empty() => {
                return Some("the list of values must not be empty".into());
            }
            _ => {}
        }
        self.and
            .iter()
            .chain(&self.or)
            .find_map(Condition::shape_problem)
    }

    /// `(field, values)` of every comparison of the condition, nested ones included.
    pub fn comparisons(&self) -> Vec<(&str, &[String])> {
        let mut out = Vec::new();
        if let (Some(f), Some(values)) =
            (&self.field, self.any_of.as_ref().or(self.not_in.as_ref()))
        {
            out.push((f.as_str(), values.as_slice()));
        }
        for c in self.and.iter().chain(&self.or) {
            out.extend(c.comparisons());
        }
        out
    }
}

/// The string form a [`Condition`] compares: `""` for an empty value, the LIVR 2.5 string
/// form of a primitive value, `None` for an object or a non-empty list.
fn condition_text(value: Option<&Value>) -> Option<String> {
    match value {
        None | Some(Value::Null) => Some(String::new()),
        Some(Value::String(s)) if s.trim().is_empty() => Some(String::new()),
        Some(Value::Array(a)) if a.is_empty() => Some(String::new()),
        Some(v) => string_form(v).map(|s| s.into_owned()),
    }
}

/// The LIVR 2.5 string form of a primitive value, which [`Condition`]s compare the way `when` and
/// `required_if` do; `None` for `null`, objects and lists.
///
/// An integral number is written as an integer without a decimal point (`1.0` → `"1"`, `-0.0` →
/// `"0"`); any other number as the shortest decimal that reads back as the same double, without an
/// exponent. Rust's `Display` of `f64` gives exactly that in the range the draft defines. This is
/// the project's own helper because the one in the `livr` crate is not part of its public API.
pub(crate) fn string_form(value: &Value) -> Option<std::borrow::Cow<'_, str>> {
    use std::borrow::Cow;
    match value {
        Value::String(s) => Some(Cow::Borrowed(s)),
        Value::Bool(true) => Some(Cow::Borrowed("true")),
        Value::Bool(false) => Some(Cow::Borrowed("false")),
        Value::Number(n) => Some(Cow::Owned(number_string(n))),
        Value::Null | Value::Array(_) | Value::Object(_) => None,
    }
}

/// LIVR 2.5, §2.2: the string form of a JSON number.
fn number_string(number: &serde_json::Number) -> String {
    if let Some(i) = number.as_i64() {
        return i.to_string();
    }
    if let Some(u) = number.as_u64() {
        return u.to_string();
    }
    // saturate: a JSON number always has an f64 value
    let float = number.as_f64().unwrap_or(0.0);
    if float == 0.0 {
        // -0.0 too
        "0".to_owned()
    } else {
        format!("{float}")
    }
}

#[cfg(test)]
mod string_form_tests {
    use super::string_form;
    use serde_json::json;

    #[test]
    fn string_form_test_vectors_of_the_draft() {
        // LIVR 2.5, §2.2 test vectors
        for (number, form) in [
            (json!(1.0), "1"),
            (json!(-0.0), "0"),
            (json!(100), "100"),
            (json!(1e3), "1000"),
            (json!(0.1), "0.1"),
            (json!(-12.25), "-12.25"),
            (json!(123456789012345_u64), "123456789012345"),
            (json!(-3.0), "-3"),
            (json!(0.5), "0.5"),
        ] {
            assert_eq!(string_form(&number).as_deref(), Some(form), "{number}");
        }
        assert_eq!(string_form(&json!(true)).as_deref(), Some("true"));
        assert_eq!(string_form(&json!(null)), None);
        assert_eq!(string_form(&json!([])), None);
    }
}

/// Files attached to the objects of a type (scans of contracts and primary documents, kept in the
/// database, `attachment.*`): the client shows the tab «Файли».
// `attachments`; [`crate::platform::attachments`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AttachmentsMeta {
    /// For a catalog: the documents whose header references an item show its files too, with this
    /// label («з договору»).
    // `App::build` gives those document types the attachments.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub in_documents: Option<String>,
    /// For a document: the header fields whose items bring their files.
    // Set by `App::build` from the catalogs with [`AttachmentsMeta::in_documents`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub from_fields: Vec<String>,
}

/// The owner of the items of a subordinate catalog (a contract belongs to a counterparty):
/// `field` — the data field that references the owner, `types` — the catalog types it may
/// reference.
// `CatalogTypeMeta.owner`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct OwnerMeta {
    pub field: String,
    pub types: Vec<String>,
}

/// What a related link points to ([`RelatedMeta::kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum RelatedKind {
    /// Items of the catalog `type` whose field `field` references this object.
    Catalog,
    /// Documents of the type `type` whose header field `field` references this object.
    Document,
    /// Movements of the accumulation register `code` (documents: the movements of this
    /// document).
    Register,
    /// The report `code` with the parameter `param` set to this object.
    Report,
}

/// A related object of a document or catalog type (`related`): reverse references («Договори» on a
/// counterparty card), the register movements of a document, a report about this object.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RelatedMeta {
    pub kind: RelatedKind,
    /// Catalog or document type (`CATALOG`, `DOCUMENT`).
    #[serde(default, rename = "type", skip_serializing_if = "Option::is_none")]
    pub type_code: Option<String>,
    /// The field of `type` that references this object (`CATALOG`, `DOCUMENT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Register or report code (`REGISTER`, `REPORT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The report parameter that gets this object (`REPORT`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub param: Option<String>,
    pub label: String,
}

impl RelatedMeta {
    fn of(kind: RelatedKind, label: &str) -> Self {
        RelatedMeta {
            kind,
            type_code: None,
            field: None,
            code: None,
            param: None,
            label: label.to_string(),
        }
    }
    /// Items of the catalog `type_code` whose data field `field` references this object.
    pub fn catalog(type_code: &str, field: &str, label: &str) -> Self {
        RelatedMeta {
            type_code: Some(type_code.to_string()),
            field: Some(field.to_string()),
            ..Self::of(RelatedKind::Catalog, label)
        }
    }
    /// Documents of the type `type_code` whose header field `field` references this object.
    pub fn document(type_code: &str, field: &str, label: &str) -> Self {
        RelatedMeta {
            type_code: Some(type_code.to_string()),
            field: Some(field.to_string()),
            ..Self::of(RelatedKind::Document, label)
        }
    }
    /// Movements of the register `code`; `App::build` uses the label of the register.
    pub fn register(code: &str) -> Self {
        RelatedMeta {
            code: Some(code.to_string()),
            ..Self::of(RelatedKind::Register, "")
        }
    }
    /// The report `code` with the parameter `param` set to this object; an empty label means the
    /// label of the report.
    pub fn report(code: &str, param: &str, label: &str) -> Self {
        RelatedMeta {
            code: Some(code.to_string()),
            param: Some(param.to_string()),
            ..Self::of(RelatedKind::Report, label)
        }
    }
}

/// Where a command applies ([`CommandMeta::scope`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CommandScope {
    /// One object (an open form or the current row of a list).
    Item,
    /// The list as a whole (create).
    List,
    /// Several selected objects.
    Batch,
    /// A table part of the open form.
    Table,
}

/// A standard command of every document or catalog type ([`CommandMeta::standard`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum StandardCommand {
    Create,
    Copy,
    Edit,
    MarkDeletion,
    Post,
    Unpost,
    Print,
}

/// A command of a document, a catalog or a processor (`actions`): the standard commands of every
/// type and the form commands of the module ([`DocumentCommand`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CommandMeta {
    /// Stable id (`post`, `copy`, `trade.fillByBalances`).
    pub id: String,
    pub label: String,
    pub scope: CommandScope,
    /// RPC method the command calls.
    pub method: String,
    /// Fields that must be filled before the command can run.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<String>,
    /// The command removes or cancels something (marks for deletion, unposts).
    #[serde(default)]
    pub destructive: bool,
    /// The result cannot be undone by another command.
    #[serde(default)]
    pub irreversible: bool,
    /// Ukrainian question the client asks before running the command.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standard: Option<StandardCommand>,
    /// Permission of the method (`rpc.discover`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub permission: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// What the command asks before it runs ([`DocumentCommand::params`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<FieldMeta>,
}

impl FieldMeta {
    pub fn new(name: &str, label: &str, kind: FieldKind) -> Self {
        FieldMeta {
            name: name.to_string(),
            label: label.to_string(),
            kind,
            required: false,
            read_only: false,
            ref_type: None,
            ref_capability: None,
            enum_values: None,
            default: None,
            hint: None,
            subconto_of: None,
            ref_kind: None,
            link: None,
            ref_types: Vec::new(),
            xml_tag: None,
            ref_type_of: None,
            subtype: None,
            subconto_kinds: false,
            analytic_types: false,
            check: None,
            visible_when: None,
            applies: None,
            wordings: Vec::new(),
            hidden: false,
            choice: Vec::new(),
            fill_from: Vec::new(),
            derive: None,
            affects_posting: false,
            auto_fill: false,
            fill_on_save: None,
            blank_text: None,
            skip_on_tab: false,
            plain: false,
            enum_source: None,
            dim_of: None,
            subconto_kinds_of: None,
            multiple: false,
            split: false,
            analytics_of: None,
            code_of: None,
            semantic: None,
            constraints: None,
            computed: false,
            service: false,
            role: None,
            party: None,
            summary: false,
            key: false,
            exclusive: false,
            facet: None,
            currency_of: None,
            unit_of: None,
            required_when: None,
            read_only_when: None,
            read_only_when_hint: None,
            unknown_outcomes: Vec::new(),
            computed_from: Vec::new(),
            parts: Vec::new(),
            typed: crate::typed::TypedOrigin::default(),
            account_by_rule: false,
            no_cost_object: false,
        }
    }

    pub fn string(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::String)
    }
    pub fn text(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Text)
    }
    pub fn int(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Int)
    }
    pub fn decimal(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Decimal)
    }
    pub fn amount(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Amount)
    }
    pub fn qty(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Qty)
    }
    pub fn price(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Price)
    }
    pub fn rate(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Rate)
    }
    pub fn date(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Date)
    }
    /// Month in the `"YYYY-MM"` format.
    pub fn period(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Period)
    }
    pub fn boolean(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Bool)
    }
    pub fn account(name: &str, label: &str) -> Self {
        Self::new(name, label, FieldKind::Account)
    }

    /// An account that entries go to: one without subaccounts (the choice condition `$leaf`;
    /// `engine::typed::PostingAccount`). Entries are posted only to accounts without subaccounts
    /// (Інструкція № 291), so the picker offers only such accounts and saving the form rejects any
    /// other.
    pub fn posting_account(name: &str, label: &str) -> Self {
        Self::account(name, label).choice(ChoiceParam::value(LEAF_PARAM, Value::Bool(true)))
    }

    /// Reference to a catalog item (or a document when `ref_type` is a document type code).
    pub fn reference(name: &str, label: &str, ref_type: &str) -> Self {
        let mut f = Self::new(name, label, FieldKind::Ref);
        f.ref_type = Some(ref_type.to_string());
        f
    }

    /// Reference to a document of type `doc_type` (`refKind = document`).
    pub fn document_ref(name: &str, label: &str, doc_type: &str) -> Self {
        let mut f = Self::reference(name, label, doc_type);
        f.ref_kind = Some(RefKind::Document);
        f
    }

    /// Sets the link kind of a field that refers to a document ([`FieldMeta::link`]): a form built
    /// by hand states it; a typed field gets it from its type (`Link<K, T>`).
    pub fn link(mut self, kind: crate::platform::links::LinkKind) -> Self {
        self.link = Some(kind);
        self
    }

    /// A reference to a document of the type (of another module) that declares the capability.
    /// `App::build` sets `refType` to the only type that has it, or to any document if none is
    /// registered; two types with the capability are a D05 error of `build` (a reference names one
    /// type, so declare a narrower capability).
    pub fn document_ref_with(name: &str, label: &str, cap: impl Into<Capability>) -> Self {
        let mut f = Self::document_ref(name, label, "document");
        f.ref_capability = Some(cap.into());
        f
    }

    /// A reference to an item of the catalog type (of another module) that declares the capability
    /// ([`CatalogTypeMeta::capability`]). `App::build` sets `refType` to the only type that has it;
    /// none or two types with the capability are a D05 error of `build` (a reference names one
    /// catalog).
    pub fn catalog_ref_with(name: &str, label: &str, cap: impl Into<Capability>) -> Self {
        let mut f = Self::reference(name, label, "catalog");
        f.ref_capability = Some(cap.into());
        f
    }

    /// Enumeration with `(value, label)` options.
    pub fn enumeration(name: &str, label: &str, values: &[(&str, &str)]) -> Self {
        let mut f = Self::new(name, label, FieldKind::Enum);
        f.enum_values = Some(values.iter().map(|(v, l)| EnumValue::new(v, l)).collect());
        f
    }

    /// Subconto value whose type follows the account in `account_field` (position 1..=3).
    pub fn subconto(name: &str, label: &str, account_field: impl AsRef<str>, index: u8) -> Self {
        let mut f = Self::new(name, label, FieldKind::Ref);
        f.subconto_of = Some(SubcontoOf {
            account_field: account_field.as_ref().to_string(),
            index,
        });
        f
    }

    /// Choice of a subconto kind: an enumeration of the kinds registered in the application
    /// (`meta.subcontoKinds`), filled in by `App::build`.
    pub fn subconto_kind(name: &str, label: &str) -> Self {
        let mut f = Self::new(name, label, FieldKind::Enum);
        f.subconto_kinds = true;
        f
    }

    /// Choice of an analytic type: the subconto kinds, «Об'єкт витрат» and the types of the
    /// modules ([`FieldMeta::analytic_types`]), filled in by `App::build`.
    pub fn analytic_type(name: &str, label: &str) -> Self {
        let mut f = Self::subconto_kind(name, label);
        f.analytic_types = true;
        f
    }

    /// A detail level of a report by subconto (BAS «Деталізація»): a subconto kind of the account
    /// in `account_field` ([`FieldMeta::subconto_kinds_of`]); the fields `detail1…detail3` give the
    /// kinds and their order.
    pub fn subconto_detail(name: &str, label: &str, account_field: &str) -> Self {
        let mut f = Self::subconto_kind(name, label);
        f.subconto_kinds_of = Some(account_field.to_string());
        f
    }

    /// A detail level of a report by analytics: a [`FieldMeta::subconto_detail`] whose kinds are
    /// the analytic types, that is, the subconto kinds, «Об'єкт витрат» and the types of the
    /// modules ([`FieldMeta::analytic_types`]).
    pub fn analytic_detail(name: &str, label: &str, account_field: &str) -> Self {
        let mut f = Self::subconto_detail(name, label, account_field);
        f.analytic_types = true;
        f
    }

    /// Value of the subconto kind chosen in the field `kind_field` (see [`FieldMeta::ref_type_of`]).
    pub fn subconto_value(name: &str, label: &str, kind_field: &str) -> Self {
        let mut f = Self::new(name, label, FieldKind::Ref);
        f.ref_type_of = Some(kind_field.to_string());
        f
    }

    pub fn required(mut self) -> Self {
        self.required = true;
        self
    }
    pub fn read_only(mut self) -> Self {
        self.read_only = true;
        self
    }
    pub fn default_value(mut self, value: Value) -> Self {
        self.default = Some(value);
        self
    }
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }
    /// Changes the option `value` of an `enum` field (its [`EnumValue::hint`], visibility,
    /// [`EnumValue::sets`]): `FieldMeta::enumeration(..).with_value("LEASE_IN_OPERATING", |v|
    /// v.hint("…").sets("kind", json!("PURCHASE")))`. An unknown value is left as it is (the
    /// metadata lint reports `sets` of unknown fields).
    pub fn with_value(mut self, value: &str, change: impl FnOnce(EnumValue) -> EnumValue) -> Self {
        if let Some(values) = self.enum_values.as_mut()
            && let Some(v) = values.iter_mut().find(|v| v.value == value)
        {
            *v = change(std::mem::take(v));
        }
        self
    }
    /// Check-digit validation with a warning: `FieldMeta::string("edrpou", "Код")
    /// .check(FieldCheck::Edrpou)`.
    /// Also sets the matching [`FieldSemantic`] unless one is given.
    pub fn check(mut self, check: FieldCheck) -> Self {
        self.check = Some(check);
        self.semantic.get_or_insert(FieldSemantic::of_check(check));
        self
    }

    /// Sets the XML tag that the value goes into, with the simple type of the XSD that the type of
    /// the field has. The derives write it for `#[field(xml_tag = "…")]` and require the type of
    /// the field to be a [`kernel::XmlCode`] (a free-text card field does not compile).
    pub fn xml_tag(
        mut self,
        tag: &'static str,
        xsd_type: &'static str,
        problem: fn(&str) -> Option<String>,
    ) -> Self {
        self.xml_tag = Some(XmlTag {
            tag,
            xsd_type,
            problem,
        });
        self
    }

    /// What the value means: `.semantic(FieldSemantic::Percent)`.
    pub fn semantic(mut self, semantic: FieldSemantic) -> Self {
        self.semantic = Some(semantic);
        self
    }

    fn constraints_mut(&mut self) -> &mut FieldConstraints {
        self.constraints
            .get_or_insert_with(FieldConstraints::default)
    }

    /// At most `n` characters (`string`, `text`).
    pub fn max_length(mut self, n: u32) -> Self {
        self.constraints_mut().max_length = Some(n);
        self
    }

    /// The value is at least `min` (number kinds).
    pub fn min(mut self, min: i64) -> Self {
        self.constraints_mut().min = Some(min);
        self
    }

    /// The value is at most `max` (number kinds).
    pub fn max(mut self, max: i64) -> Self {
        self.constraints_mut().max = Some(max);
        self
    }

    /// Caps the value at the program setting `setting` (number kinds):
    /// `.max_setting(&UNION_DUES_MAX_PERCENT.def())`. The accountant may change this bound
    /// (`FieldConstraints::max_setting`); `policy.set` checks the bound with the setting's value
    /// from the database.
    pub fn max_setting(mut self, setting: &crate::platform::settings::SettingDef) -> Self {
        let c = self.constraints_mut();
        c.max = None;
        c.max_setting = Some(setting.code.to_string());
        self
    }

    /// The value is within `min..=max` (number kinds): `.range(0, 100)` for a share in percent.
    pub fn range(self, min: i64, max: i64) -> Self {
        self.min(min).max(max)
    }

    /// The whole value matches the regular expression (LIVR `like`): `.pattern(r"^\d{8}$")`.
    pub fn pattern(mut self, pattern: &str) -> Self {
        self.constraints_mut().pattern = Some(pattern.to_string());
        self
    }

    /// The server computes the value (see [`FieldMeta::computed`]).
    pub fn computed(mut self) -> Self {
        self.computed = true;
        self
    }

    /// Role of a standard header field of a document (see [`FieldRole`]).
    pub fn role(mut self, role: FieldRole) -> Self {
        self.role = Some(role);
        self
    }

    /// The field takes items of the type `subtype` from its subtyped catalog (see
    /// [`FieldMeta::subtype`]).
    pub fn subtype(mut self, subtype: &str) -> Self {
        self.subtype = Some(subtype.to_string());
        self
    }

    /// The field characterizes a catalog item in lists and pickers.
    pub fn summary(mut self) -> Self {
        self.summary = true;
        self
    }

    /// The value decides the postings of the documents that name the object
    /// ([`FieldMeta::affects_posting`]), so the quick card holds the field.
    pub fn affects_posting(mut self) -> Self {
        self.affects_posting = true;
        self
    }

    /// A yes/no column set in one row of the table at most (see [`FieldMeta::exclusive`]).
    pub fn exclusive(mut self) -> Self {
        self.exclusive = true;
        self
    }

    /// Semantic group of the field (see [`FieldMeta::facet`]): `.facet("Оплата")`.
    pub fn facet(mut self, facet: &str) -> Self {
        self.facet = Some(facet.to_string());
        self
    }

    /// The field holding the currency of this amount (see [`FieldMeta::currency_of`]).
    pub fn currency_of(mut self, field: impl AsRef<str>) -> Self {
        self.currency_of = Some(field.as_ref().to_string());
        self
    }

    /// The field holding the unit of this quantity (see [`FieldMeta::unit_of`]).
    pub fn unit_of(mut self, field: impl AsRef<str>) -> Self {
        self.unit_of = Some(field.as_ref().to_string());
        self
    }

    /// The field is required while `condition` holds (see [`Condition`]).
    pub fn required_when(mut self, condition: Condition) -> Self {
        self.required_when = Some(condition);
        self
    }

    /// The field is read-only while `condition` holds (see [`Condition`]).
    pub fn read_only_when(mut self, condition: Condition) -> Self {
        self.read_only_when = Some(condition);
        self
    }

    /// Why the field is read-only while its `readOnlyWhen` holds, for the user
    /// (`fieldStates.<field>.hint`); without it, «Поле не змінюється в цьому стані».
    pub fn read_only_when_hint(mut self, hint: &str) -> Self {
        self.read_only_when_hint = Some(hint.to_string());
        self
    }

    /// Status meanings of enum values: `.outcomes(&[("DONE", ValueOutcome::Done)])`. A value
    /// that is not among the options is a configuration error of `App::build`
    /// ([`FieldMeta::outcome_errors`]).
    pub fn outcomes(mut self, outcomes: &[(&str, ValueOutcome)]) -> Self {
        for (value, outcome) in outcomes {
            match self
                .enum_values
                .as_mut()
                .and_then(|vals| vals.iter_mut().find(|v| v.value == *value))
            {
                Some(v) => v.outcome = Some(*outcome),
                None => self.unknown_outcomes.push(value.to_string()),
            }
        }
        self
    }

    /// The field takes the condition `when` of the module that adds it to a type of another module;
    /// its own condition, if any, narrows it.
    pub(crate) fn inherit_applies(&mut self, when: &Visibility) {
        self.applies = Some(match self.applies.take() {
            None => when.clone(),
            Some(own) => Visibility::all([when.clone(), own]),
        });
    }

    /// The field applies to the organizations whose profile meets `when` ([`Self::applies`]).
    pub fn applies(mut self, when: Visibility) -> Self {
        self.applies = Some(when);
        self
    }

    /// The label and hint shown to organizations whose profile meets `when` ([`Self::wordings`]);
    /// `None` keeps the text of the field. Wordings are tried in the order they are added.
    pub fn worded(mut self, when: Visibility, label: Option<&str>, hint: Option<&str>) -> Self {
        self.wordings.push(FieldWording {
            applies: when,
            label: label.map(str::to_string),
            hint: hint.map(str::to_string),
        });
        self
    }

    /// The wording of the field for an organization whose profile `holds` the conditions: the label
    /// and the hint, falling back to those of the field where no wording says otherwise.
    pub fn wording_for(&self, holds: impl Fn(&Visibility) -> bool) -> (&str, Option<&str>) {
        match self.wordings.iter().find(|w| holds(&w.applies)) {
            Some(w) => (
                // saturate: a wording of the hint alone keeps the field label
                w.label.as_deref().unwrap_or(&self.label),
                w.hint.as_deref().or(self.hint.as_deref()),
            ),
            None => (&self.label, self.hint.as_deref()),
        }
    }

    /// Shows the field only while `condition` over the fields of the same form holds:
    /// `.visible_when(Condition::field_in("operation", &["ACQUIRING_SETTLEMENT"]))`.
    pub fn visible_when(mut self, condition: Condition) -> Self {
        self.visible_when = Some(condition);
        self
    }

    /// The block of analytics of a row offers «Розподілити рядок» ([`FieldMeta::split`]).
    pub fn split(mut self) -> Self {
        self.split = true;
        self
    }

    /// The block of analytics belongs to the side of the `account` field `field` of the same form
    /// ([`FieldMeta::analytics_of`]).
    pub fn analytics_of(mut self, field: impl AsRef<str>) -> Self {
        self.analytics_of = Some(field.as_ref().to_string());
        self
    }

    /// The value is a list of values (see [`FieldMeta::multiple`]).
    pub fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    /// The value is the code of an item of the catalog `catalog` (see [`FieldMeta::code_of`]).
    pub fn code_of(mut self, catalog: impl AsRef<str>) -> Self {
        self.code_of = Some(catalog.as_ref().to_string());
        self
    }

    /// A service field kept with the object but not shown on the form (also `service`).
    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self.service = true;
        self
    }

    /// The account of a cost address (the part `account`): `part` sets its hint and choice; its
    /// label is that of the address.
    pub fn address_account(mut self, part: impl FnOnce(FieldMeta) -> FieldMeta) -> Self {
        let account = part(FieldMeta::new(
            ADDRESS_ACCOUNT,
            &self.label,
            FieldKind::Account,
        ));
        self.parts.retain(|p| p.name != ADDRESS_ACCOUNT);
        self.parts.insert(0, account);
        self
    }

    /// The account of the cost address follows the rule of its cost centre
    /// ([`FieldMeta::account_by_rule`] the field).
    pub fn account_by_rule(mut self) -> Self {
        self.account_by_rule = true;
        self
    }

    /// The cost address takes no cost object (sets the field [`FieldMeta::no_cost_object`]).
    pub fn no_cost_object(mut self) -> Self {
        self.no_cost_object = true;
        self
    }

    /// A value of a cost address by the kind `K` (a subconto kind of its account or a type of
    /// analytics; the part `analytics.<K::CODE>`): `part` sets its label («Стаття витрат»,
    /// «Продукція»), hint and choice. The client shows it where the account has the kind; the
    /// server checks its choice when the form is saved.
    pub fn address_part<K: crate::typed::Kind>(
        mut self,
        label: &str,
        part: impl FnOnce(FieldMeta) -> FieldMeta,
    ) -> Self {
        let mut f = FieldMeta::new(&address_part_name(K::CODE), label, FieldKind::Ref);
        f.ref_type = Some(K::CODE.to_string());
        let f = part(f);
        self.parts.retain(|p| p.name != f.name);
        self.parts.push(f);
        self
    }

    /// Adds a choice parameter (see [`ChoiceParam`]).
    pub fn choice(mut self, param: ChoiceParam) -> Self {
        self.choice.push(param);
        self
    }

    /// A derived field ([`derived`]): the rule `rule` (registered with
    /// [`crate::app::AppBuilder::derive_rule`]) derives its value from the fields `from` of the
    /// same form until the accountant changes it by hand. A change to a field in `from`, and every
    /// recalculation, derives it again. No `default_value`, not read-only, no `fillFrom`
    /// (`App::build` and the field derive reject them).
    pub fn derived<N: AsRef<str>>(mut self, rule: &str, from: &[N]) -> Self {
        self.derive = Some(derived::Derive {
            rule: rule.to_string(),
            from: from.iter().map(|f| f.as_ref().to_string()).collect(),
            module: None,
            part: None,
        });
        self
    }

    /// A derived part of a composite field ([`derived::Derive::part`]): the rule derives
    /// the part `part` (`account`, `analytics.<kind>` of a cost address) and the accountant types
    /// the others. The same restrictions as [`Self::derived`].
    pub fn derived_part<N: AsRef<str>>(mut self, rule: &str, part: &str, from: &[N]) -> Self {
        self = self.derived(rule, from);
        if let Some(d) = self.derive.as_mut() {
            d.part = Some(part.to_string());
        }
        self
    }

    /// When the field is blank and `field` gets a value, it takes `attr` of that object.
    pub fn fill_from(mut self, field: impl AsRef<str>, attr: impl AsRef<str>) -> Self {
        self.fill_from.push(FillFrom {
            field: field.as_ref().to_string(),
            attr: attr.as_ref().to_string(),
        });
        self
    }

    /// The server computes the read-only field from these fields of the document: a header field
    /// (`"employee"`) or a column of a table part (`"accruals.employee"`; for the field's own
    /// table, the same row). For example, the withholdings of a vacation are of its employee, and
    /// those of a payroll are of the employees of its accruals. The accountant changes the value
    /// only through these fields ([`FieldMeta::derived_from`]).
    pub fn computed_from<N: AsRef<str>>(mut self, fields: &[N]) -> Self {
        self.computed_from
            .extend(fields.iter().map(|f| f.as_ref().to_string()));
        self
    }

    /// The document fields that a read-only field takes its value from: its
    /// [`FieldMeta::fill_from`] links and [`FieldMeta::computed_from`]. The accountant changes such
    /// a value only through them (the performer of an act through its contract). Empty for a field
    /// that is typed or picked directly, even when another field fills it first.
    pub fn derived_from(&self) -> Vec<&str> {
        if !self.read_only {
            return Vec::new();
        }
        let mut out: Vec<&str> = Vec::new();
        for f in self
            .fill_from
            .iter()
            .map(|f| f.field.as_str())
            .chain(self.computed_from.iter().map(String::as_str))
        {
            if !out.contains(&f) {
                out.push(f);
            }
        }
        out
    }

    /// Fills the blank field when exactly one value satisfies the strict conditions.
    pub fn auto_fill(mut self) -> Self {
        self.auto_fill = true;
        self
    }

    /// On saving the document, the rule `rule` of a higher layer fills the field if it is blank
    /// ([`FieldMeta::fill_on_save`], [`crate::app::AppBuilder::save_fill`]).
    pub fn fill_on_save(mut self, rule: &'static str) -> Self {
        self.fill_on_save = Some(rule);
        self
    }

    /// The error of the required field left blank says `text` («вкажіть суму або 0, якщо залишку
    /// немає»): what to enter, where «Не заповнено поле «…»» leaves the accountant guessing.
    pub fn when_blank(mut self, text: &'static str) -> Self {
        self.blank_text = Some(text.to_string());
        self
    }

    /// The client's Tab skips the column (computed amounts); the value is `computed`.
    pub fn skip_on_tab(mut self) -> Self {
        self.skip_on_tab = true;
        self.computed = true;
        self
    }

    /// A key of search ([`FieldMeta::key`]): the derives set it for `#[field(key)]`.
    pub fn key(mut self) -> Self {
        self.key = true;
        self
    }

    /// Shown without thousands separators (a year, a numeric code), see [`FieldMeta::plain`].
    pub fn plain(mut self) -> Self {
        self.plain = true;
        self
    }

    /// Choice of an accumulation register: an enum filled by `App::build` with the codes and
    /// labels of the registered registers.
    pub fn register(name: &str, label: &str) -> Self {
        let mut f = Self::new(name, label, FieldKind::Enum);
        f.enum_source = Some(EnumSource::Registers);
        f
    }

    /// A choice among the dimensions of the register selected in `register_field`: an enum of the
    /// dimensions of all registers (`App::build`), with `dimOf` for the client.
    pub fn register_dim(name: &str, label: &str, register_field: &str) -> Self {
        let mut f = Self::new(name, label, FieldKind::Enum);
        f.enum_source = Some(EnumSource::RegisterDims);
        f.dim_of = Some(register_field.to_string());
        f
    }

    /// Fills the descriptive attributes the module left out (`App::build`); an explicit value is
    /// never replaced.
    ///
    /// * `semantic`: from `check`; `IBAN` for `iban` / `…Iban` strings, `IPN` for `ipn`, `RNOKPP`
    ///   for `rnokpp` / `…Rnokpp`, `EMAIL` for `email`, `PHONE` for `phone`; `YEAR` for integers
    ///   named `year` / `…Year` and for `plain` ones labelled «Рік…», `CODE` for other `plain`
    ///   numbers and for `codeOf` strings; `PERCENT` for numbers named `percent` / `…Percent` or
    ///   with «%» in the label;
    /// * `constraints`: for a `YEAR`, the years the engine accepts in dates
    ///   (`kernel::MIN_YEAR..=kernel::MAX_YEAR`); for a `TIME`, the pattern [`TIME_PATTERN`];
    /// * `computed`: `skipOnTab` columns and the read-only measures of documents (amounts,
    ///   quantities, prices, rates, decimals; the server fills them);
    /// * `service`: `hidden`;
    /// * `role` of a document header field: `COUNTERPARTY` for the deal party (a declared
    ///   `party(…, settles)`), and by name for `contract`, `warehouse`, `currency` (references) or
    ///   `amount` (an amount).
    pub fn derive_descriptive(&mut self, place: FieldPlace) {
        use FieldKind as K;
        let name = self.name.as_str();
        let number = matches!(self.kind, K::Int | K::Decimal | K::Rate);
        if self.semantic.is_none() {
            self.semantic = if let Some(check) = self.check {
                Some(FieldSemantic::of_check(check))
            } else if self.kind == K::String && (name == "iban" || name.ends_with("Iban")) {
                Some(FieldSemantic::Iban)
            } else if self.kind == K::String && name == "ipn" {
                Some(FieldSemantic::Ipn)
            } else if self.kind == K::String && (name == "rnokpp" || name.ends_with("Rnokpp")) {
                Some(FieldSemantic::Rnokpp)
            } else if self.kind == K::String && name == "email" {
                Some(FieldSemantic::Email)
            } else if self.kind == K::String && name == "phone" {
                Some(FieldSemantic::Phone)
            } else if self.kind == K::Int
                && (name == "year"
                    || name.ends_with("Year")
                    || (self.plain && self.label.starts_with("Рік")))
            {
                Some(FieldSemantic::Year)
            } else if self.plain || (self.kind == K::String && self.code_of.is_some()) {
                Some(FieldSemantic::Code)
            } else if number
                && (name == "percent" || name.ends_with("Percent") || self.label.contains('%'))
            {
                Some(FieldSemantic::Percent)
            } else {
                None
            };
        }
        if self.semantic == Some(FieldSemantic::Year) && self.constraints.is_none() {
            self.constraints = Some(FieldConstraints {
                min: Some(i64::from(kernel::MIN_YEAR)),
                max: Some(i64::from(kernel::MAX_YEAR)),
                ..FieldConstraints::default()
            });
        }
        if self.semantic == Some(FieldSemantic::Time) {
            let c = self
                .constraints
                .get_or_insert_with(FieldConstraints::default);
            c.pattern.get_or_insert_with(|| TIME_PATTERN.to_string());
        }
        let document = matches!(
            place,
            FieldPlace::DocumentHeader | FieldPlace::DocumentTable
        );
        if self.skip_on_tab
            || (document
                && self.read_only
                && !self.hidden
                && matches!(
                    self.kind,
                    K::Amount | K::Qty | K::Price | K::Rate | K::Decimal
                ))
        {
            self.computed = true;
        }
        if self.hidden {
            self.service = true;
        }
        if place == FieldPlace::DocumentHeader && self.role.is_none() && !self.hidden {
            // The deal party is the one the metadata declare (`party(…, settles)`), not one
            // recognized by the field name.
            let settles = self.kind == K::Ref && self.party.as_ref().is_some_and(|p| p.settles);
            self.role = match (name, self.kind) {
                _ if settles => Some(FieldRole::Counterparty),
                ("contract", K::Ref) => Some(FieldRole::Contract),
                ("warehouse", K::Ref) => Some(FieldRole::Warehouse),
                ("currency", K::Ref) => Some(FieldRole::Currency),
                ("amount", K::Amount) => Some(FieldRole::Amount),
                _ => None,
            };
        }
    }

    /// Label of an enum value (falls back to the value itself).
    pub fn enum_label<'a>(&'a self, value: &'a str) -> &'a str {
        self.enum_values
            .as_ref()
            .and_then(|vals| vals.iter().find(|v| v.value == value))
            .map(|v| v.label.as_str())
            // saturate: a value of an enumeration without its label shows the code itself
            .unwrap_or(value)
    }
}

/// A field's wording for an organization profile; where it is absent, the field's own applies.
// [`FieldMeta::wordings`]: the label and the hint the organizations of the profile read.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct FieldWording {
    // The organizations the wording is for: a condition over the profile, as in
    // [`FieldMeta::applies`] (in the model, `when` is a condition on the form). A plain comment,
    // because the condition is one component of the schema (`Visibility`).
    pub applies: Visibility,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

/// Table part of a document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TableMeta {
    pub name: String,
    pub label: String,
    pub fields: Vec<FieldMeta>,
    /// The shape of the data: always present, `{"kind": "ROWS"}` unless the module describes a
    /// matrix. Both shapes are stored as the same rows.
    #[serde(default)]
    pub shape: TableShape,
    /// JSON keys of the structure that are not form fields (`#[field(no_meta)]`, written and read
    /// by the program). They are kept with the body and are not unknown keys on input (strict
    /// input, [`unknown_keys`]). Not serialized: the API knows only the fields.
    #[serde(skip)]
    pub service_keys: Vec<String>,
    /// The profiles the table part applies to; for an instance, see its
    /// `fieldStates.<table>.visible`.
    // A condition over the organization profile on the instance date. An organization it does not
    // apply to does not see the table: «ЄСВ за себе» of a ФОП, for example, is not a table of a
    // legal entity on the single tax.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    /// Rows left blank at the end of the table are not stored, and are not an error.
    // The type drops them in `DocumentType::fill_on_save`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub skips_blank_rows: bool,
}

impl TableMeta {
    pub fn new(name: &str, label: &str, fields: Vec<FieldMeta>) -> Self {
        TableMeta {
            name: name.to_string(),
            label: label.to_string(),
            fields,
            shape: TableShape::Rows,
            service_keys: Vec::new(),
            applies: None,
            skips_blank_rows: false,
        }
    }

    /// The table part applies to the organizations whose profile meets `when`
    /// ([`Self::applies`]).
    pub fn applies(mut self, when: Visibility) -> Self {
        self.applies = Some(when);
        self
    }

    /// Describes the rows as a matrix (see [`MatrixShape`]).
    pub fn matrix(mut self, shape: MatrixShape) -> Self {
        self.shape = TableShape::Matrix(Box::new(shape));
        self
    }
}

// The data shape of a table part: `{"kind": "ROWS"}` or
// `{"kind": "MATRIX", "rowsBy": …, "colsBy": …, "value": …, …}`. It affects only the meaning: the
// client chooses between a list of rows and a grid, while the rows are stored, validated and sent
// as usual.
/// Shape of a table part.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TableShape {
    // A list of rows (every table unless described otherwise).
    #[default]
    Rows,
    // One row per cell of a matrix: `rowsBy` × `colsBy`, the cell shows `value`.
    Matrix(Box<MatrixShape>),
}

/// The default label of a catalog item's standard field `code`, unless the type sets its own
/// ([`CatalogTypeMeta::code_label`]).
pub const CODE_LABEL: &str = "Код";
/// The default label of a catalog item's standard field `name`, unless the type sets its own
/// ([`CatalogTypeMeta::name_label`]).
pub const NAME_LABEL: &str = "Назва";

/// Catalog type description (`meta.catalogTypes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a type of catalog, each declared by its own attribute (the JSON of the client)"
)]
pub struct CatalogTypeMeta {
    pub code: String,
    pub label: String,
    pub label_plural: String,
    pub hierarchical: bool,
    /// An item names its type within the catalog in `subtype` (`catalog.save`, `catalog.list`).
    // The type of an object of the analytics (`analytic_object`);
    // another catalog refuses the column.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub subtyped: bool,
    /// The catalog whose codes serve as the types (`analytic_type`). The response names an item's
    /// type by its item in that catalog (`subtype$`: «Проєкт», the title of the card).
    #[serde(skip)]
    pub subtype_catalog: Option<String>,
    /// Items belong to an organization (stored in the `org` data field, which is added
    /// automatically when missing).
    pub org_scoped: bool,
    /// JSON keys of the structure that are not form fields (`#[field(no_meta)]`, written and read
    /// by the program). They are kept with the body and are not unknown keys on input (strict
    /// input, [`unknown_keys`]). Not serialized: the API knows only the fields.
    #[serde(skip)]
    pub service_keys: Vec<String>,
    pub fields: Vec<FieldMeta>,
    // Written only by the verb that registers the object (crate-private), read with `module()`; a
    // plain comment, not a doc one: the doc of a field is its description in `rpc.discover`.
    /// Module that defines the type.
    #[serde(default)]
    pub(crate) module: String,
    // The type's condition over the organization profile. It narrows where the type's module
    // applies (`App::applicability`); without it the type applies wherever its module does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    // The handle of the registration call places the object (`m.<verb>(X).place(..)`); if it does
    // not, the default layout does (`Menu::place`). Crate-private, read with `placements()`. A
    // plain comment, because a field's doc is its description in `rpc.discover`.
    /// Placements in the client sections besides «Довідники», which lists every catalog type.
    /// Filled from the engine's default layout when the module gives none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) placements: Vec<Placement>,
    /// Table parts of an item (e.g. children of a `person`), stored in `data.<table>` as arrays
    /// of objects and validated row by row like document tables (paths `data.<table>[i].<f>`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<TableMeta>,
    /// Whether a new item can be created from the picker of a reference field (`Ins`). If `false`,
    /// items come from a classifier or a dedicated flow (`org.create`).
    // Tax offices come from SPR_STI, but their own list can still create items.
    #[serde(default = "crate::meta::yes")]
    pub creatable: bool,
    /// The server composes `name` from the card fields on save; the client does not ask for it.
    // Composed in `before_save` (for «Фізична особа», «Прізвище Ім'я По батькові»). A new item's
    // quick card omits the name; the full card shows it read-only.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_computed: bool,
    /// The name may be left blank: the server composes it from the card fields on save. A typed
    /// name is kept.
    // For example, `fill` composes «Гіг-контракт № 12 від 01.11.2026». Unlike
    // [`Self::name_computed`], the client does not require the name and shows [`Self::name_hint`]
    // under it. A plain comment, to stay within the budget of `api.module meta`
    // (`MODULE_FULL_BUDGET`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub name_optional: bool,
    /// Tells the accountant where the computed name comes from (with [`Self::name_computed`] or
    /// [`Self::name_optional`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_hint: Option<String>,
    /// The label of the standard field `code` where «Код» does not describe what it holds (for an
    /// employee, «Табельний номер»); «Код» if absent.
    // The card, the list and picker columns and the check messages use it to name the field (for a
    // currency, «Літерний код»). `None` means [`CODE_LABEL`] ([`Self::code_label_text`]). A plain
    // comment, to stay within the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub code_label: Option<String>,
    /// The label of the standard field `name` (for a person, «Прізвище, ім'я, по батькові»);
    /// «Назва» if absent.
    // Like [`Self::code_label`]; `None` means [`NAME_LABEL`] ([`Self::name_label_text`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name_label: Option<String>,
    /// Fill links of the standard field `name`: the name takes `attr` (`name`, `code` or a data
    /// field) of the object chosen in `field`, such as an employee's full name from the chosen
    /// individual. While `field` holds an object, the name is read-only.
    // One source for `fieldStates.name`: `crate::catalog::linked_name`. The screen gets the name
    // through `choice.links.calculate` and `catalog.save` writes it; without a link the name is
    // typed. (This continues the description for the developer, kept here because of the budget of
    // `meta` FULL.)
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub name_fill_from: Vec<FillFrom>,
    /// Fields searched as the user types in a picker or a list (1C «введення за рядком»): `code`,
    /// `name`, data fields (`edrpou`, `article`) and references, which are matched by the code and
    /// name of the referenced item (for `currency`, «USD»). See `catalog.list {search}`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search_by: Vec<String>,
    /// The fields of a new item's quick card (`Ins` in a field of another form), in card order:
    /// `code`, `name`, then the fields the type names and the required, summary and searched ones.
    // The server declares this list; the client does not guess it. The fields the type names
    // ([`Self::quick`]) are those its print forms and reports need (a person's patronymic for П-1
    // and Д1, a counterparty's «Платник ПДВ»), never a computed or a service field. `App::build`
    // completes the list once the extensions of other modules are in place
    // ([`Self::complete_quick`]), so every catalog type has one. A plain comment, to stay within
    // the budget of `api.module meta` (`MODULE_FULL_BUDGET`).
    #[serde(default)]
    pub quick: Vec<String>,
    /// Template of the item's presentation: `"{code} {name}"`, `"{name} ({edrpou})"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub presentation: Option<String>,
    /// The owner of the items of a subordinate catalog (see [`OwnerMeta`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub owner: Option<OwnerMeta>,
    /// Related objects (see [`RelatedMeta`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedMeta>,
    /// Field names given to [`CatalogTypeMeta::facet`] that are not fields of the type;
    /// `App::build` reports them. Not serialized.
    #[serde(skip)]
    pub unknown_facet_fields: Vec<String>,
    /// Commands of the type (see [`CommandMeta`]); `App::build` adds the standard ones.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<CommandMeta>,
    /// Item codes are program identifiers: lists and pickers leave «Код» out, search keeps it.
    // Such as `overhead_variable` and `fx_loss`: modules and test cases refer to the seeded items
    // by these codes, which are not details the accountant reads.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal_codes: bool,
    /// The items keep attached files (see [`AttachmentsMeta`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<AttachmentsMeta>,
    /// What the catalog is in accounting terms (`UPPER_SNAKE` codes): a field of another module
    /// names the catalog by its capability, not by its code.
    // [`Capability`], declared by its module; [`FieldMeta::catalog_ref_with`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
    /// Reference fields by whose value a posting finds a card of this catalog (e.g. a store, found
    /// by its warehouse; [`CatalogTypeMeta::found_by`]): documents name the value, not the card. A
    /// calculator that reads the cards its documents name (`Reads::ANY_POSTED`) finds such a card
    /// by a value the documents name, and changing the card replays the keys of the documents that
    /// name that value (`platform::ledger::calc_reads`). Not part of the metadata the client reads.
    #[serde(skip)]
    pub found_by: Vec<String>,
    /// Readers of a card's data through its typed structures: the type's structure
    /// (`CatalogTypeMeta::data_of`) and those of the extensions (`AppBuilder::catalog_extension`).
    /// `catalog.save` rejects a value they cannot read (a code or a year that the metadata keeps as
    /// text), just as `posting::pipeline::validate_document` rejects it in a document
    /// (`typed::bodies::unreadable_values`). They are declared with the structure, not by the type.
    #[serde(skip)]
    #[schemars(skip)]
    pub data_checks: Vec<DataCheck>,
}

/// A reader of a card's data through a typed structure ([`CatalogTypeMeta::data_checks`]). It adds
/// to the list an error for every value its field cannot read, named by the card path
/// (`data.<field>`, `data.<table>[i].<field>`); a blank required field is not an error here.
#[derive(Clone, Copy, Debug)]
pub struct DataCheck(
    pub  fn(
        &crate::fields::Row,
        &crate::platform::typed::Currencies<'_>,
        &mut Vec<crate::error::FieldError>,
    ),
);

impl PartialEq for DataCheck {
    fn eq(&self, other: &Self) -> bool {
        std::ptr::fn_addr_eq(self.0, other.0)
    }
}

impl CatalogTypeMeta {
    /// Metadata of the catalog type `code` of the module that registers it: the owner is not set
    /// here, the registration fills it in.
    pub fn of(code: &str, label: &str, label_plural: &str) -> Self {
        CatalogTypeMeta {
            code: code.to_string(),
            label: label.to_string(),
            label_plural: label_plural.to_string(),
            hierarchical: false,
            subtyped: false,
            subtype_catalog: None,
            service_keys: Vec::new(),
            org_scoped: false,
            fields: Vec::new(),
            module: String::new(),
            placements: Vec::new(),
            applies: None,
            tables: Vec::new(),
            creatable: true,
            name_computed: false,
            name_optional: false,
            name_hint: None,
            code_label: None,
            name_label: None,
            name_fill_from: Vec::new(),
            search_by: Vec::new(),
            quick: Vec::new(),
            presentation: None,
            owner: None,
            related: Vec::new(),
            unknown_facet_fields: Vec::new(),
            actions: Vec::new(),
            internal_codes: false,
            attachments: None,
            capabilities: Vec::new(),
            found_by: Vec::new(),
            data_checks: Vec::new(),
        }
    }

    /// Declares that a posting finds a card of this catalog by the value of its reference field
    /// `field` (for a store found by its warehouse, documents name the warehouse, not the store).
    /// See [`CatalogTypeMeta::found_by`].
    pub fn found_by(mut self, field: &str) -> Self {
        if !self.found_by.iter().any(|f| f == field) {
            self.found_by.push(field.to_string());
        }
        self
    }

    /// Declares a capability of the catalog type (in accounting terms, `engine::caps::Cap`); a
    /// reference field of another module finds the catalog by it ([`FieldMeta::catalog_ref_with`]).
    /// Only one catalog type in the application may declare it: two are error D05 of `build`.
    pub fn capability(mut self, cap: impl Into<Capability>) -> Self {
        let cap = cap.into();
        if !self.capabilities.contains(&cap) {
            self.capabilities.push(cap);
        }
        self
    }

    /// [`CatalogTypeMeta::of`] under its old name: only with the test features (module code
    /// uses `of`, the verb fills `module`).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn new(code: &str, label: &str, label_plural: &str) -> Self {
        Self::of(code, label, label_plural)
    }
    /// Items keep attached files (scans). `in_documents` labels those files in documents that
    /// reference an item («з договору», see [`AttachmentsMeta`]).
    pub fn attachments(mut self, in_documents: Option<&str>) -> Self {
        self.attachments = Some(AttachmentsMeta {
            in_documents: in_documents.map(str::to_string),
            from_fields: Vec::new(),
        });
        self
    }
    /// The codes of the items are identifiers of the program (see
    /// [`CatalogTypeMeta::internal_codes`]).
    pub fn internal_codes(mut self) -> Self {
        self.internal_codes = true;
        self
    }
    /// Items are not created from pickers (see [`CatalogTypeMeta::creatable`]).
    pub fn not_creatable(mut self) -> Self {
        self.creatable = false;
        self
    }
    /// Adds a table part (stored in `data.<name>`).
    pub fn table(mut self, table: TableMeta) -> Self {
        self.tables.push(table);
        self
    }
    /// Metadata of a table part.
    pub fn table_meta(&self, name: &str) -> Option<&TableMeta> {
        self.tables.iter().find(|t| t.name == name)
    }
    /// The module that defines the type (the verb that registers it sets it).
    pub fn module(&self) -> &str {
        &self.module
    }
    /// Where the type appears in the client sections. The registration handle and the default
    /// layout set the placements; `build` completes them.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }
    /// The catalog applies to organizations whose profile meets `when`, which narrows where its
    /// module applies (a core catalog narrows by a profile fact, since the core knows no module).
    pub fn applies(mut self, when: Visibility) -> Self {
        self.applies = Some(when);
        self
    }

    pub fn hierarchical(mut self) -> Self {
        self.hierarchical = true;
        self
    }
    /// The items carry their type within the catalog ([`CatalogTypeMeta::subtyped`]): the code of
    /// an item of `types` ([`CatalogTypeMeta::subtype_catalog`]).
    pub fn subtyped(mut self, types: &str) -> Self {
        self.subtyped = true;
        self.subtype_catalog = Some(types.to_string());
        self
    }
    pub fn org_scoped(mut self) -> Self {
        self.org_scoped = true;
        self
    }
    pub fn field(mut self, field: FieldMeta) -> Self {
        self.fields.push(field);
        self
    }
    pub fn fields(mut self, fields: Vec<FieldMeta>) -> Self {
        self.fields.extend(fields);
        self
    }
    /// The server composes the name on save; `hint` tells where it comes from (see
    /// [`CatalogTypeMeta::name_computed`]).
    pub fn name_computed(mut self, hint: &str) -> Self {
        self.name_computed = true;
        self.name_hint = Some(hint.to_string());
        self
    }
    /// The name may be left blank: `fill` composes it (see [`CatalogTypeMeta::name_optional`]).
    pub fn name_optional(mut self, hint: &str) -> Self {
        self.name_optional = true;
        self.name_hint = Some(hint.to_string());
        self
    }
    /// The label of the standard field `code` (see [`CatalogTypeMeta::code_label`]).
    pub fn code_label(mut self, label: &str) -> Self {
        self.code_label = Some(label.to_string());
        self
    }
    /// The label of the standard field `name` (see [`CatalogTypeMeta::name_label`]).
    pub fn name_label(mut self, label: &str) -> Self {
        self.name_label = Some(label.to_string());
        self
    }
    /// While `field` holds an object, the name is its `attr`, read-only (see
    /// [`CatalogTypeMeta::name_fill_from`]).
    pub fn name_fill_from(mut self, field: &str, attr: &str) -> Self {
        self.name_fill_from.push(FillFrom {
            field: field.to_string(),
            attr: attr.to_string(),
        });
        self
    }
    /// The label of `code` the accountant sees: [`CatalogTypeMeta::code_label`] or «Код».
    pub fn code_label_text(&self) -> &str {
        // saturate: a catalog without its own code label uses «Код»
        self.code_label.as_deref().unwrap_or(CODE_LABEL)
    }
    /// The label of `name` the accountant sees: [`CatalogTypeMeta::name_label`] or «Назва».
    pub fn name_label_text(&self) -> &str {
        // saturate: a catalog without its own name label uses «Назва»
        self.name_label.as_deref().unwrap_or(NAME_LABEL)
    }
    /// Fields searched by typing (see [`CatalogTypeMeta::search_by`]).
    pub fn search_by(mut self, fields: &[&str]) -> Self {
        self.search_by = fields.iter().map(|f| f.to_string()).collect();
        self
    }

    /// The fields the quick card of a new item shows besides the ones of the rule
    /// ([`Self::quick`]): what the print forms and the reports of the object need.
    pub fn quick(mut self, fields: &[&str]) -> Self {
        for f in fields {
            if !self.quick.iter().any(|q| q == f) {
                self.quick.push((*f).to_string());
            }
        }
        self
    }

    /// Builds the quick card list ([`Self::quick`]): `code` and `name` (unless the name is
    /// computed), then, in card order, the fields that the type names or that the rule picks.
    /// Naming a field that is not on the card is an `App::build` error.
    pub fn complete_quick(&mut self) -> Result<(), String> {
        if let Some(bad) = self.quick.iter().find(|q| {
            !matches!(q.as_str(), "code" | "name") && !self.fields.iter().any(|f| &f.name == *q)
        }) {
            return Err(format!(
                "catalog `{}`: the quick card names `{bad}`, which is not a field of the card",
                self.code
            ));
        }
        let mut out = vec!["code".to_string()];
        if !self.name_computed {
            out.push("name".to_string());
        }
        for f in &self.fields {
            let named = self.quick.iter().any(|q| q == &f.name);
            // A field that affects posting is never left out: a supplier created from a picker must
            // not silently become a non-payer.
            let by_rule = !f.computed
                && !f.service
                && (f.required
                    || f.summary
                    || f.affects_posting
                    || self.search_by.iter().any(|s| s == &f.name));
            if named || by_rule {
                out.push(f.name.clone());
            }
        }
        self.quick = out;
        Ok(())
    }
    /// Presentation template (see [`CatalogTypeMeta::presentation`]).
    pub fn presentation(mut self, template: &str) -> Self {
        self.presentation = Some(template.to_string());
        self
    }
    /// The owner of the items (see [`OwnerMeta`]).
    pub fn owner(mut self, field: &str, types: &[&str]) -> Self {
        self.owner = Some(OwnerMeta {
            field: field.to_string(),
            types: types.iter().map(|t| t.to_string()).collect(),
        });
        self
    }
    /// Adds a command of the card ([`CatalogCommand`]) after the standard ones.
    pub fn command(mut self, command: CatalogCommand) -> Self {
        self.actions.push(crate::actions::card_command(&command));
        self
    }
    /// Adds a related object (see [`RelatedMeta`]).
    pub fn related(mut self, related: RelatedMeta) -> Self {
        self.related.push(related);
        self
    }
    /// Puts the fields (already added) into the semantic group `facet` (see
    /// [`FieldMeta::facet`]): `.facet("Реквізити", &["edrpou", "ipn"])`.
    pub fn facet(mut self, facet: &str, fields: &[&str]) -> Self {
        set_facet(
            &mut self.fields,
            facet,
            fields,
            &mut self.unknown_facet_fields,
        );
        self
    }
}

/// Sets `facet` on the named fields; unknown names go to `unknown`.
fn set_facet(fields: &mut [FieldMeta], facet: &str, names: &[&str], unknown: &mut Vec<String>) {
    for name in names {
        match fields.iter_mut().find(|f| f.name == *name) {
            Some(f) => f.facet = Some(facet.to_string()),
            None => unknown.push(name.to_string()),
        }
    }
}

// `App::build` derives it from the type's declarations (`postable`, the registers it moves
// (`moves`) and [`DocumentTypeMeta::writes_entries`]), and the write API enforces it
// (`engine.movement_register_granted`): a document of a type with `None` writes neither an entry
// nor a movement, so the metadata cannot lie. Plain comments, to stay within the budget of
// `api.module`.
/// Records of a posted document of this type; `NONE` means there are never any.
#[derive(
    Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TypeMovements {
    // Entries or register movements: the panel «Дт/Кт» of the form has something to show.
    #[default]
    Records,
    // Never any: a declaration, an order on staff, a schedule, a type that is not posted.
    None,
}

impl TypeMovements {
    /// What a type with these declarations leaves in the books.
    pub fn of(meta: &DocumentTypeMeta) -> Self {
        if meta.may_write_entries() {
            TypeMovements::Records
        } else {
            TypeMovements::None
        }
    }
}

/// Document type description (`meta.documentTypes`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of a type of document, each declared by its own attribute (the JSON of the client)"
)]
pub struct DocumentTypeMeta {
    pub code: String,
    pub label: String,
    pub label_plural: String,
    // Written only by the verb that registers the object (crate-private), read with `module()`; a
    // plain comment, not a doc one: the doc of a field is its description in `rpc.discover`.
    pub(crate) module: String,
    /// Header fields.
    pub fields: Vec<FieldMeta>,
    pub tables: Vec<TableMeta>,
    /// Source document types for «ввести на підставі».
    pub based_on: Vec<String>,
    // [`Capability`], looked up with `App::documents_with`. Where this field and the ones below
    // come from is noted in plain comments, because a field's doc is its description in
    // `rpc.discover`, which counts against the budget of `api.module`.
    /// What the document is in accounting terms (`UPPER_SNAKE` codes), declared by its module:
    /// other modules find the documents they need by capability, not by code.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub capabilities: Vec<Capability>,
    pub postable: bool,
    // Derived by `App::build` from `postable`, the registers of `related` and
    // [`DocumentTypeMeta::writes_entries`]; read with `movements()`. It says whether a posted
    // document of the type has entries or register movements. `NONE` means never (a declaration, an
    // order on staff, a type that is not posted), and the form does not open the panel of entries.
    // A plain comment, because a field's description is in `rpc.discover`, within the budget of
    // `api.module` (the enum already says it).
    #[serde(default)]
    pub(crate) movements: TypeMovements,
    // Declared by the owner of the type ([`DocumentTypeMeta::writes_entries`]); not serialized.
    #[serde(skip)]
    pub(crate) entries_declared: bool,
    // set by `App::build`
    /// The type has print forms (`printForms` is not empty).
    pub printable: bool,
    // Filled by `App::build` from the registered forms (specific forms of the type, then the
    // generic ones).
    /// Print forms in menu order with exactly one default.
    #[serde(default)]
    pub print_forms: Vec<PrintFormRef>,
    /// Prefix of automatically assigned numbers (`"РН-"` → `РН-000001`).
    pub number_prefix: String,
    // Only the core marks a type this way (`system()` is crate-private outside the test features);
    // read with `is_system()`. A plain comment, because the doc is the description in
    // `rpc.discover`.
    /// Hidden from journals and creation menus (system documents such as `month_closing`).
    #[serde(default)]
    pub(crate) system: bool,
    /// Module-specific commands of the document form (fill, pick, suggest), see
    /// [`DocumentCommand`].
    #[serde(default)]
    pub commands: Vec<DocumentCommand>,
    /// Base sources that other modules define, given by type or by capability ([`OptionalSource`]).
    /// `App::build` moves the registered ones into `based_on` in this order and drops the rest, so
    /// the module works without them. Not serialized.
    #[serde(skip)]
    pub based_on_optional: Vec<OptionalSource>,
    // The type's condition over the organization profile. It narrows where the type's module
    // applies (`App::applicability`); without it the type applies wherever its module does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    // The handle of the registration call places the object (`m.<verb>(X).place(..)`); if it does
    // not, the default layout does (`Menu::place`). Crate-private, read with `placements()`. A
    // plain comment, because a field's doc is its description in `rpc.discover`.
    /// Placements in the client sections; filled from the engine's default layout when
    /// the module gives none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) placements: Vec<Placement>,
    // filled by `App::build` ([`standard_document_fields`])
    /// The standard details of every document that are outside `header` (`number`, `date`, `org`,
    /// `comment` of the `Document` object), with their roles; the same for every type.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub standard_fields: Vec<FieldMeta>,
    /// Related objects (see [`RelatedMeta`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub related: Vec<RelatedMeta>,
    // Filled by `App::build` (`platform::links::meta`): the fields of the type that refer to a
    // document (`outgoing`, with the kind of each link) and the fields of other types that refer to
    // this type (`incoming`). Like `FieldMeta::link`, not part of the API metadata.
    #[serde(skip)]
    pub links: crate::platform::links::meta::DocLinks,
    /// Field names given to [`DocumentTypeMeta::facet`] that are not header fields;
    /// `App::build` reports them. Not serialized.
    #[serde(skip)]
    pub unknown_facet_fields: Vec<String>,
    // The standard ones are added by `App::build`.
    /// Commands of the type (see [`CommandMeta`]): the standard ones and the form commands of
    /// `commands`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub actions: Vec<CommandMeta>,
    /// Labels for the document's own totals (`Document.totals`) whose keys the client does not know
    /// (`fxDifference`: «Курсова різниця»).
    // [`DocumentTypeMeta::total`].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub totals: Vec<TotalMeta>,
    // Declared by the owner of the type ([`DocumentTypeMeta::total_label`],
    // [`DocumentTypeMeta::total_labels`]); the labels of [`DocumentTypeMeta::totals`] are among
    // them.
    /// The label of every total the document fills (`Document.totals`), keyed by total: the line
    /// under the form names each amount with it. Unlike `totals`, this list is complete, so the
    /// client needs no hardcoded labels.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub total_labels: Vec<TotalLabel>,
    /// JSON keys of the structure that are not form fields (`#[field(no_meta)]`, written and read
    /// by the program). They are kept with the body and are not unknown keys on input (strict
    /// input, [`unknown_keys`]). Not serialized: the API knows only the fields.
    #[serde(skip)]
    pub service_keys: Vec<String>,
    /// The amounts of the document are always in hryvnias, regardless of the contract currency.
    /// This is for tax documents, whose source may be in a foreign currency (a tax invoice is made
    /// in hryvnias, п. 201.1 ПКУ; Порядок № 1307).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub hryvnia_only: bool,
    /// A document entered «на підставі» takes the date of its base when `doc.new {basedOn}` has no
    /// `date`; the client proposes that date.
    // A customs declaration is filed for the goods of its receipt, and its customs value is taken
    // at the NBU rate on the day of the declaration (Митний кодекс ст. 3¹ ч. 1; ПКУ п. 39¹.1,
    // 190.1). A plain comment, to stay within the budget of `api.module meta`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub dated_by_base: bool,
    /// Why a base normally has only one document of this type ([`DocumentTypeMeta::one_per_base`]),
    /// in the accountant's words. The menu «Ввести на підставі» marks the item `unique` with this
    /// `hint` (`doc.basedOnOption.list`), so the client asks before creating a second one. Not
    /// serialized in `meta.*`.
    #[serde(skip)]
    pub one_per_base: Option<String>,
    /// Document totals that are the sum of a table column ([`DocumentTypeMeta::lines_total`]); the
    /// rule `engine.document_lines_equal_totals` checks them for every posted document. Not
    /// serialized.
    #[serde(skip)]
    pub line_totals: Vec<LineTotal>,
    /// Cost columns: a posted document shows the cost from its entries, a draft the estimate made
    /// when it was filled.
    // A cost column ([`DocumentTypeMeta::cost_column`]): a table column holding the cost the
    // calculator `source` books for the row, and the total that sums it. A posted document is read
    // with the values from its entries (`platform::document::cost_columns`); the client marks the
    // estimate in a draft «орієнтовно».
    #[serde(default, rename = "costColumns", skip_serializing_if = "Vec::is_empty")]
    pub cost_columns: Vec<CostColumn>,
    /// The documents keep attached files.
    // Declared by the module ([`DocumentTypeMeta::attachments`]), or added by `App::build` to types
    // whose header references a catalog that shows its files in documents (a contract).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachments: Option<AttachmentsMeta>,
    /// Words an accountant searches with that are missing from the label («відпускні» for
    /// «Відпустка»); `api.search` looks in them (`x-model`). Not part of `meta.*`.
    #[serde(skip)]
    pub keywords: Vec<String>,
    /// The sides of a document entered «на підставі»: the fields that keep the base's side while
    /// the document is tied to it ([`DocumentTypeMeta::base_side`], [`base_side`]). Not serialized:
    /// the client sees the rule as 1001 errors and, for a fixed side, in `fieldStates`.
    #[serde(skip)]
    pub base_sides: Vec<base_side::BaseSide>,
    /// Explicit decisions that a base only fills the document
    /// ([`DocumentTypeMeta::base_side_none`]). Together with [`DocumentTypeMeta::base_sides`] they
    /// must cover every source in `based_on`, or `App::build` fails. Not serialized.
    #[serde(skip)]
    pub base_side_none: Vec<base_side::BaseSideNone>,
    /// Date rules of a document entered «на підставі» ([`DocumentTypeMeta::base_date`]): whether it
    /// consumes its base (and is never dated before it) or may precede it. Every source in
    /// `based_on` needs one, or `App::build` fails. Not serialized: the client sees the rule as
    /// 1001 errors and the hint of «Дата» (`fieldStates`).
    #[serde(skip)]
    pub base_dates: Vec<base_date::BaseDate>,
    /// Posting it may hold the database writer up to [`crate::usecase::Hold::Heavy`]
    /// ([`DocumentTypeMeta::heavy_posting`]) rather than [`crate::usecase::Hold::Click`]. Not
    /// serialized.
    #[serde(skip)]
    pub heavy_posting: bool,
}

/// A total of a document that is the sum of a column of its table part
/// ([`DocumentTypeMeta::lines_total`]): `totals.<key>` = Σ `<table>[].<column>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineTotal {
    pub key: String,
    pub table: String,
    pub column: String,
}

/// A cost column: `<table>[i].<column>` is the cost booked for the row, and `totals.<total>` is its
/// sum.
// The sum of the entries the calculator `source` writes for row `i` of the document
// ([`DocumentTypeMeta::cost_column`]; its lines, `platform::document::cost_columns::cost_line`; Т12
// `engine.cost_columns_equal_entries`). A rest ([`DocumentTypeMeta::cost_rest`]) is the column
// `rest_of` of the row less its cost.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CostColumn {
    pub table: String,
    pub column: String,
    /// The total of the column, if any.
    // None for the materials of a production report, whose total is the output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<String>,
    /// If set, the cost column holds the value of this column less the cost (a markup); if absent,
    /// it holds the cost itself.
    // The markup of a transfer into a store: the sale value − the cost.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rest_of: Option<String>,
    /// The source of the entries (the code of the calculator); not serialized.
    #[serde(skip, default = "crate::MovementSource::primary_default")]
    #[schemars(skip)]
    pub source: crate::MovementSource,
    /// Which rows the calculator values: every row ([`DocumentTypeMeta::cost_column`]) or only
    /// those a posting asks it for ([`DocumentTypeMeta::cost_column_of_valued_rows`]: a return row
    /// valued at a manually entered cost has no cost from the calculator, so its column is empty).
    /// Not serialized.
    #[serde(skip, default = "CostRows::every")]
    #[schemars(skip)]
    pub rows: CostRows,
}

/// Which table rows a cost column values ([`CostColumn::rows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CostRows {
    /// Every row is a request to the calculator: a row without its entries costs zero.
    #[default]
    Every,
    /// Only the rows that a posting values with the calculator: another row has no cost from it
    /// (the column is empty) and requests nothing from it.
    Valued,
}

impl CostRows {
    fn every() -> Self {
        CostRows::Every
    }
}

/// The label of a document total (`meta.documentTypes[].totals`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotalMeta {
    pub key: String,
    pub label: String,
}

/// The label of a total of a document by its key (`meta.documentTypes[].totalLabels`,
/// [`DocumentTypeMeta::total_labels`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct TotalLabel {
    pub key: String,
    pub label: String,
    /// This total repeats the amount of another total: the total of a payroll accrual is its
    /// accrued amount, and the total of the opening balances is their debit. The line under the
    /// form shows such an amount once when the two are equal and the document has no VAT.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub duplicates: Option<String>,
    /// The kind of a total that is not money (`INT`: the worked days of a timesheet, «134», not
    /// «134,00»), set by [`DocumentTypeMeta::total_of_kind`]; if absent, the total is an amount.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<FieldKind>,
}

/// Standard labels for totals that many documents fill under the same key (the line under the
/// form). A type labels its totals with these ([`DocumentTypeMeta::total_labels`]) and its own
/// amounts with [`DocumentTypeMeta::total_label`]. Pairs of `(key, label)`.
pub mod total_labels {
    /// The amount without VAT (trade, VAT, assets).
    pub const AMOUNT: (&str, &str) = ("amount", "Сума без ПДВ");
    pub const VAT: (&str, &str) = ("vat", "ПДВ");
    pub const TOTAL: (&str, &str) = ("total", "Усього");
    pub const QTY: (&str, &str) = ("qty", "Кількість");
    /// The totals of a document with VAT: the amount excluding VAT, the VAT and the total.
    pub const WITH_VAT: [(&str, &str); 3] = [AMOUNT, VAT, TOTAL];
}

/// The label of a document number (the standard detail `number`). «Внутрішній №» is the number the
/// program assigns, not the number on the other party's paper. Print forms keep «№».
pub const NUMBER_LABEL: &str = "Внутрішній №";

/// The hint on a document number: who assigns it and how to change it.
pub const NUMBER_HINT: &str = "Присвоює програма під час запису: наступний номер за префіксом виду документа. Змінити — «⋮» → «Змінити номер»";

/// The standard document details ([`DocumentTypeMeta::standard_fields`]): the fields of the
/// `Document` object, other than `header` and `tables`, that the accountant fills in.
pub fn standard_document_fields() -> Vec<FieldMeta> {
    vec![
        // «Внутрішній №»: the program assigns it on the first save. The form shows it read-only
        // (`fieldStates`, [`super::field_states`]) and changes it with the command «Змінити номер»
        // (`doc.number.set`). The API and the transfer from BAS still write it, so a document from
        // another program keeps its number. Manual numbers (the sequential number of a tax invoice,
        // an incoming number, a fiscal number, the number of an order) are separate fields and stay
        // editable.
        FieldMeta::string("number", NUMBER_LABEL)
            .role(FieldRole::Number)
            .hint(NUMBER_HINT),
        FieldMeta::date("date", "Дата")
            .required()
            .role(FieldRole::Date),
        FieldMeta::reference("org", "Організація", "organization")
            .required()
            .role(FieldRole::Org),
        FieldMeta::text("comment", "Коментар").role(FieldRole::Comment),
    ]
}

/// Where a field is, for [`FieldMeta::derive_descriptive`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FieldPlace {
    DocumentHeader,
    DocumentTable,
    Catalog,
    CatalogTable,
    /// Report parameters, policy options and other forms.
    Other,
}

/// A command on a document form («Заповнити за обліковими залишками»): the client sends
/// `{doc, …params}` (the unsaved document) to `method`. A query returns the filled `Document`,
/// which replaces the form; a command that writes returns the header values it set.
// A «Заповнити» is a [`crate::usecase::Query`], like `doc.recalculate`; nothing is saved. A command
// that writes (a [`crate::usecase::Command`], such as `retail.salesReport.reserveCashOrderNumber`,
// which reserves a number in a series) returns `{cashOrderNumber}`: the client puts the values into
// the form and recalculates it, as after typing. Listed in `DocumentTypeMeta.commands`; a command
// with [`DocumentCommand::params`] asks for them first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocumentCommand {
    /// RPC method: `{doc}` → the Document, or the header values a command gave.
    // `App::build` checks that it is registered.
    pub method: String,
    /// Button label.
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Header fields that must be filled before the command can run (the client disables the
    /// button and names the missing fields).
    #[serde(default)]
    pub needs: Vec<String>,
    /// Method parameters besides `doc` that the accountant provides. The client asks for them in a
    /// dialog made of these fields (filled from the document's `availableActions[].params` or the
    /// defaults) and sends them with the document.
    // For example, «Заповнити» of the staffing table needs the source. Initial values come from
    // [`crate::DocumentType::command_params`]. `App::build` checks that every required parameter of
    // the method is one of these and that each of these is a parameter of the method.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<FieldMeta>,
    /// The form runs it by itself on a new draft (after `doc.new`).
    // What a type proposes from the history of the books (the rows of «Заява зі скаргою (Д6)») is
    // filled by the command, a read of class [`crate::usecase::SlowOnLargeData`], not by `doc.new`,
    // whose hooks read only by key. Filling this way does not mark the draft as changed in the
    // form. The schema description is a single line because `api.module meta FULL` is at its budget
    // (discovery::MODULE_FULL_BUDGET).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_new: bool,
    /// Fields whose accepted change runs the command.
    // `date` is the document date; any other name is a header field. A change is accepted on Enter,
    // Tab or a choice, not on every keystroke. The form runs the command right after the
    // recalculation (`doc.recalculate`) that sent the change to the server, if the command is
    // available. This way, what a type computes from the history of the books over its inputs (the
    // period of «Уточнюючий розрахунок з ПДВ», the basis of «Операція з виведення капіталу»)
    // follows those inputs, by a read of class [`crate::usecase::SlowOnLargeData`]. The draft
    // filled this way belongs to the form.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub on_change: Vec<String>,
}

impl DocumentCommand {
    pub fn new(method: &str, label: &str) -> Self {
        DocumentCommand {
            method: method.to_string(),
            label: label.to_string(),
            hint: None,
            needs: Vec::new(),
            params: Vec::new(),
            on_new: false,
            on_change: Vec::new(),
        }
    }
    /// The form runs the command on a new draft (see [`DocumentCommand::on_new`]).
    pub fn on_new(mut self) -> Self {
        self.on_new = true;
        self
    }
    /// The form runs the command when one of `fields` changes (see [`DocumentCommand::on_change`]);
    /// `date` is the document date.
    pub fn on_change(mut self, fields: &[&str]) -> Self {
        self.on_change.extend(fields.iter().map(|f| f.to_string()));
        self
    }
    /// Whether the form runs the command by itself (on a new draft or on a change of a field).
    pub fn runs_by_itself(&self) -> bool {
        self.on_new || !self.on_change.is_empty()
    }
    /// A parameter the command asks for (see [`DocumentCommand::params`]).
    pub fn param(mut self, field: FieldMeta) -> Self {
        self.params.push(field);
        self
    }
    /// Parameters the command asks for, in order (see [`DocumentCommand::params`]).
    pub fn params(mut self, fields: Vec<FieldMeta>) -> Self {
        self.params.extend(fields);
        self
    }
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }
    pub fn needs(mut self, fields: &[&str]) -> Self {
        self.needs.extend(fields.iter().map(|f| f.to_string()));
        self
    }
}

/// A command a module adds to a catalog card («Створити бак» on the vehicle card): a button on the
/// card of a saved item. Its method is called with `{org, id}` (the organization the card is open
/// in and the item), and the card is reloaded afterwards. `App::build` checks that the method takes
/// `id` and requires nothing else but `org`. As a [`CommandMeta`] in `actions`, its `id` is the
/// method.
#[derive(Debug, Clone, PartialEq)]
pub struct CatalogCommand {
    /// RPC method: `{org, id}`.
    pub method: String,
    /// Button label.
    pub label: String,
    pub hint: Option<String>,
}

impl CatalogCommand {
    pub fn new(method: &str, label: &str) -> Self {
        CatalogCommand {
            method: method.to_string(),
            label: label.to_string(),
            hint: None,
        }
    }
    pub fn hint(mut self, hint: &str) -> Self {
        self.hint = Some(hint.to_string());
        self
    }
}

impl DocumentTypeMeta {
    /// The label of a header field (`table` is `None`) or of a table part column: the name that a
    /// strict read of a stored value shows the accountant. A field that is not on the form (a key
    /// used by the code, not declared) is named by its key, since it has no label.
    pub fn field_label(&self, table: Option<&str>, field: &str) -> String {
        let fields = match table {
            None => Some(self.fields.as_slice()),
            Some(t) => self
                .tables
                .iter()
                .find(|x| x.name == t)
                .map(|x| x.fields.as_slice()),
        };
        fields
            .and_then(|fs| fs.iter().find(|f| f.name == field))
            .map_or_else(|| field.to_string(), |f| f.label.clone())
    }

    /// Metadata of the document type `code` of the module that registers it: `module` is left empty
    /// and the registration fills it in.
    pub fn of(code: &str, label: &str, label_plural: &str) -> Self {
        DocumentTypeMeta {
            code: code.to_string(),
            label: label.to_string(),
            label_plural: label_plural.to_string(),
            module: String::new(),
            service_keys: Vec::new(),
            fields: Vec::new(),
            tables: Vec::new(),
            based_on: Vec::new(),
            capabilities: Vec::new(),
            postable: true,
            movements: TypeMovements::Records,
            entries_declared: false,
            printable: false,
            print_forms: Vec::new(),
            number_prefix: String::new(),
            system: false,
            commands: Vec::new(),
            based_on_optional: Vec::new(),
            placements: Vec::new(),
            applies: None,
            standard_fields: Vec::new(),
            related: Vec::new(),
            links: Default::default(),
            unknown_facet_fields: Vec::new(),
            actions: Vec::new(),
            totals: Vec::new(),
            total_labels: Vec::new(),
            hryvnia_only: false,
            dated_by_base: false,
            one_per_base: None,
            line_totals: Vec::new(),
            cost_columns: Vec::new(),
            attachments: None,
            keywords: Vec::new(),
            base_sides: Vec::new(),
            base_side_none: Vec::new(),
            base_dates: Vec::new(),
            heavy_posting: false,
        }
    }

    /// [`DocumentTypeMeta::of`] with the owner set explicitly, only with the test features (module
    /// code uses `of`, and the registration call fills `module`).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn new(code: &str, label: &str, label_plural: &str, module: &str) -> Self {
        let mut meta = Self::of(code, label, label_plural);
        meta.module = module.to_string();
        meta
    }
    /// Words an accountant searches with that are missing from the label, for `api.search` (the
    /// `keywords` field).
    pub fn keywords(mut self, words: &[&str]) -> Self {
        self.keywords = words.iter().map(|w| (*w).to_string()).collect();
        self
    }
    /// The documents keep attached files (scans of the signed primary document).
    pub fn attachments(mut self) -> Self {
        self.attachments
            .get_or_insert_with(AttachmentsMeta::default);
        self
    }
    /// Declares that the document total `key` (`Document.totals`) is the sum of column `column` of
    /// table `table`, so the document lines add up to its total (a primary document shows the total
    /// of its operation, ст. 9 ч. 2 Закону № 996-XIV; `engine.document_lines_equal_totals`).
    pub fn lines_total(mut self, key: &str, table: &str, column: &str) -> Self {
        self.line_totals.push(LineTotal {
            key: key.to_string(),
            table: table.to_string(),
            column: column.to_string(),
        });
        self
    }
    /// Declares a cost column: column `column` of table `table` is the cost the calculator `source`
    /// books for the row (its entries of the line `i + 1`), and total `total` is the column sum. A
    /// document shows the amounts of its entries: a posted document is read with them (doc.get, the
    /// list, the print form, the totals), so recalculating the cost retroactively changes the
    /// document along with the entries. A draft keeps the estimate made when it was filled. Each
    /// type has one cost table (`App::build`).
    pub fn cost_column(self, table: &str, column: &str, total: &str, source: &str) -> Self {
        self.push_cost_column(table, column, Some(total), None, source)
    }
    /// A cost column ([`DocumentTypeMeta::cost_column`]) with no document total, because the total
    /// of the type is a different amount (the output of a production report).
    pub fn cost_column_untotalled(self, table: &str, column: &str, source: &str) -> Self {
        self.push_cost_column(table, column, None, None, source)
    }
    /// A cost column without a total whose rows the calculator `source` values only when the
    /// posting asks it ([`CostRows::Valued`]): the cost at which a buyer's return comes back, as a
    /// share of the sale cost (`saleCost`). A row valued otherwise (a manually entered cost) shows
    /// none. The column is optional (`App::build`).
    pub fn cost_column_of_valued_rows(mut self, table: &str, column: &str, source: &str) -> Self {
        self = self.push_cost_column(table, column, None, None, source);
        if let Some(c) = self.cost_columns.last_mut() {
            c.rows = CostRows::Valued;
        }
        self
    }
    /// Column `column` of the cost table is the row's value in column `of` less its cost (markup =
    /// sale value − cost), and `total` is its sum. It is read from the entries along with the cost
    /// column declared before it ([`DocumentTypeMeta::cost_column`]).
    pub fn cost_rest(self, column: &str, of: &str, total: &str) -> Self {
        let (table, source) = self
            .cost_columns
            .iter()
            .find(|c| c.rest_of.is_none())
            .map(|c| (c.table.clone(), c.source.clone()))
            // saturate: a rest declared before its cost column is refused by `App::build`
            .unwrap_or_else(|| (String::new(), crate::MovementSource::PRIMARY));
        self.push_cost_column(&table, column, Some(total), Some(of), &source)
    }
    fn push_cost_column(
        mut self,
        table: &str,
        column: &str,
        total: Option<&str>,
        rest_of: Option<&str>,
        source: &str,
    ) -> Self {
        self.cost_columns.push(CostColumn {
            table: table.to_string(),
            column: column.to_string(),
            total: total.map(str::to_string),
            rest_of: rest_of.map(str::to_string),
            source: crate::MovementSource::from(source),
            rows: CostRows::Every,
        });
        self
    }
    /// The amounts of the document are always in hryvnias (see
    /// [`DocumentTypeMeta::hryvnia_only`]).
    pub fn hryvnia_only(mut self) -> Self {
        self.hryvnia_only = true;
        self
    }
    /// A document «на підставі» takes the date of its base (see
    /// [`DocumentTypeMeta::dated_by_base`]).
    pub fn dated_by_base(mut self) -> Self {
        self.dated_by_base = true;
        self
    }
    /// A base normally has one document of this type; `hint` says why (see
    /// [`DocumentTypeMeta::one_per_base`]): a second tax invoice on one first event doubles the
    /// tax liability.
    pub fn one_per_base(mut self, hint: &str) -> Self {
        self.one_per_base = Some(hint.to_string());
        self
    }
    /// The label of the total `key` of the document (`Document.totals`), shown under the form.
    pub fn total(mut self, key: &str, label: &str) -> Self {
        self.totals.push(TotalMeta {
            key: key.to_string(),
            label: label.to_string(),
        });
        self.put_total_label(key, label);
        self
    }

    /// Labels the total `key` that the document fills (`meta.documentTypes[].totalLabels`): its own
    /// amount, or what a shared key means in this type («Сума проводок» for the amount of a manual
    /// operation). Replaces any earlier label.
    pub fn total_label(mut self, key: &str, label: &str) -> Self {
        self.put_total_label(key, label);
        self
    }

    /// Labels for the totals the document fills, as `(key, label)` pairs ([`total_labels`]), both
    /// standard and its own. Each replaces any earlier label.
    pub fn total_labels(mut self, labels: &[(&str, &str)]) -> Self {
        for (key, label) in labels {
            self.put_total_label(key, label);
        }
        self
    }

    /// The label `(key, label)` and kind of a total that is not money (see [`TotalLabel::kind`]);
    /// the client formats the value by the kind.
    pub fn total_of_kind(mut self, (key, label): (&str, &str), kind: FieldKind) -> Self {
        self.put_total_label(key, label);
        if let Some(t) = self.total_labels.iter_mut().find(|t| t.key == key) {
            t.kind = Some(kind);
        }
        self
    }

    /// The label of total `key`, which repeats the amount of total `of` (see
    /// [`TotalLabel::duplicates`]): a payroll accrual's `total` is its `accrued`.
    pub fn total_duplicate(mut self, key: &str, label: &str, of: &str) -> Self {
        self.put_total_label(key, label);
        if let Some(t) = self.total_labels.iter_mut().find(|t| t.key == key) {
            t.duplicates = Some(of.to_string());
        }
        self
    }

    fn put_total_label(&mut self, key: &str, label: &str) {
        match self.total_labels.iter_mut().find(|t| t.key == key) {
            Some(t) => t.label = label.to_string(),
            None => self.total_labels.push(TotalLabel {
                key: key.to_string(),
                label: label.to_string(),
                duplicates: None,
                kind: None,
            }),
        }
    }
    /// The module that defines the type (the verb that registers it sets it).
    pub fn module(&self) -> &str {
        &self.module
    }
    /// Where the type appears in the client sections. The registration handle and the default
    /// layout set the placements; `build` completes them.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }
    /// A service document of the core ([`DocumentTypeMeta::system`]).
    pub fn is_system(&self) -> bool {
        self.system
    }
    pub fn field(mut self, field: FieldMeta) -> Self {
        self.fields.push(field);
        self
    }
    pub fn fields(mut self, fields: Vec<FieldMeta>) -> Self {
        self.fields.extend(fields);
        self
    }
    pub fn table(mut self, table: TableMeta) -> Self {
        self.tables.push(table);
        self
    }
    pub fn based_on(mut self, types: &[&str]) -> Self {
        self.based_on.extend(types.iter().map(|t| t.to_string()));
        self
    }
    /// Source types of other modules for «ввести на підставі»: kept only when registered in
    /// the application (the module does not depend on them).
    pub fn based_on_optional(mut self, types: &[&str]) -> Self {
        self.based_on_optional
            .extend(types.iter().map(|t| OptionalSource::Type(t.to_string())));
        self
    }
    /// Makes every registered type that declares the capability a source for «ввести на підставі»
    /// (in registration order, after the sources already given). The module names what its sources
    /// mean, not the types of other modules.
    pub fn based_on_capability(mut self, cap: impl Into<Capability>) -> Self {
        self.based_on_optional
            .push(OptionalSource::Capability(cap.into()));
        self
    }
    /// While a document is entered «на підставі», its side (the counterparty, the employee of a
    /// row, the contract) must match that of its base: the engine rejects any other value with a
    /// 1001 error on the field, and shows a [`base_side::BaseSide::fixed`] side read-only.
    pub fn base_side(mut self, side: base_side::BaseSide) -> Self {
        self.base_sides.push(side);
        self
    }
    /// The base only fills the document: accounting, print forms and lookups read the document's
    /// side, not the base's, so the side may differ from the base's. A reason is required: either a
    /// text (covering every source without a [`Self::base_side`]) or
    /// [`base_side::BaseSideNone::because`] narrowed to some sources. Every «на підставі» source
    /// needs a side or this decision, otherwise `App::build` fails.
    pub fn base_side_none(mut self, decision: impl Into<base_side::BaseSideNone>) -> Self {
        self.base_side_none.push(decision.into());
        self
    }
    /// The document date relative to its base. [`base_date::BaseDate::consumes`]: the document
    /// spends what the base accrued and is never dated before it (1001 on «Дата» on every save and
    /// posting). [`base_date::BaseDate::may_precede`]: an earlier date is legal (an advance set off
    /// on the date of the base). Every «на підставі» source needs one decision, otherwise
    /// `App::build` fails.
    pub fn base_date(mut self, decision: base_date::BaseDate) -> Self {
        self.base_dates.push(decision);
        self
    }
    /// Declares a capability of the type (see [`Capability`]).
    pub fn capability(mut self, cap: impl Into<Capability>) -> Self {
        let cap = cap.into();
        if !self.capabilities.contains(&cap) {
            self.capabilities.push(cap);
        }
        self
    }
    /// Whether the type declares the capability.
    pub fn has_capability(&self, cap: impl Into<Capability>) -> bool {
        self.capabilities.contains(&cap.into())
    }
    pub fn not_postable(mut self) -> Self {
        self.postable = false;
        self
    }
    /// The posting writes entries on the chart of accounts although the type moves no register (an
    /// accrual of dividends, a local tax). A type that moves a register posts its entries with it
    /// and needs no such declaration. Without either, a document of the type writes no entry
    /// (`engine.movement_register_granted`) and the type has [`TypeMovements::None`].
    pub fn writes_entries(mut self) -> Self {
        self.entries_declared = true;
        self
    }
    /// What a posted document of the type leaves in the books, derived by `App::build`
    /// ([`TypeMovements`]).
    pub fn movements(&self) -> TypeMovements {
        self.movements
    }
    /// Whether a document of the type may write entries on the chart of accounts: it is posted, and
    /// it moves a register or declared [`DocumentTypeMeta::writes_entries`]. The derivation of
    /// [`TypeMovements`] and the rule `engine.movement_register_granted` on an entry use it.
    pub fn may_write_entries(&self) -> bool {
        self.postable && (self.entries_declared || self.moves_registers())
    }
    /// Whether the type moves a register (`related` of kind `REGISTER`).
    pub fn moves_registers(&self) -> bool {
        self.related.iter().any(|r| r.kind == RelatedKind::Register)
    }
    /// Kept for compatibility: `printable` is computed by `App::build` from the registered
    /// print forms (`AppBuilder::print_form`).
    pub fn printable(self) -> Self {
        self
    }
    pub fn number_prefix(mut self, prefix: &str) -> Self {
        self.number_prefix = prefix.to_string();
        self
    }
    /// Marks a service document of the core (`month_closing`), hidden from journals and creation
    /// menus. Only the core marks a type this way: a module cannot hide its type from the menu.
    #[cfg(not(any(test, feature = "test-stubs")))]
    pub(crate) fn system(mut self) -> Self {
        self.system = true;
        self
    }
    /// [`DocumentTypeMeta::system`] for the tests of the other crates (the test features).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn system(mut self) -> Self {
        self.system = true;
        self
    }
    /// Posting a document of the type may hold the database writer up to
    /// [`crate::usecase::Hold::Heavy`] (≤ 1 s x86). This is for a document with a row per employee,
    /// whose posting computes the taxes of each: the call that posts, reposts or unposts it is
    /// judged by that class (`steps::note_heavy`). Declare it only after measuring more than
    /// [`crate::usecase::Hold::Click`] with the full staff; on a small database its repost still
    /// stays within the bound of a click.
    pub fn heavy_posting(mut self) -> Self {
        self.heavy_posting = true;
        self
    }
    /// Adds a form command (see [`DocumentCommand`]).
    pub fn command(mut self, command: DocumentCommand) -> Self {
        self.commands.push(command);
        self
    }

    /// Adds a related object (see [`RelatedMeta`]).
    pub fn related(mut self, related: RelatedMeta) -> Self {
        self.related.push(related);
        self
    }

    /// The registers the type's posting moves (`related` of kind `REGISTER`, in this order).
    pub fn moves(mut self, registers: &[&str]) -> Self {
        self.related
            .extend(registers.iter().map(|r| RelatedMeta::register(r)));
        self
    }

    /// Puts the header fields (already added) into the semantic group `facet` (see
    /// [`FieldMeta::facet`]): `.facet("Податки", &["vatRate", "vatAmount"])`.
    pub fn facet(mut self, facet: &str, fields: &[&str]) -> Self {
        set_facet(
            &mut self.fields,
            facet,
            fields,
            &mut self.unknown_facet_fields,
        );
        self
    }

    pub fn header_field(&self, name: &str) -> Option<&FieldMeta> {
        self.fields.iter().find(|f| f.name == name)
    }

    /// The header field holding the kind of operation (`FieldRole::Operation`, «Вид операції»),
    /// shown in the «Вид операції» column of journals; `None` if the type has none.
    pub fn operation_field(&self) -> Option<&FieldMeta> {
        self.fields
            .iter()
            .find(|f| f.role == Some(FieldRole::Operation) && f.enum_values.is_some())
    }

    pub fn table_meta(&self, name: &str) -> Option<&TableMeta> {
        self.tables.iter().find(|t| t.name == name)
    }
}

/// Report description (`meta.reports`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ReportMeta {
    pub code: String,
    pub label: String,
    // Written only by the verb that registers the object (crate-private), read with `module()`; a
    // plain comment, not a doc one: the doc of a field is its description in `rpc.discover`.
    pub(crate) module: String,
    pub params: Vec<FieldMeta>,
    /// Print forms of the report (the generic `generic_report` and the report's own forms);
    /// filled by `App::build`.
    #[serde(default)]
    pub print_forms: Vec<PrintFormRef>,
    // The type's condition over the organization profile. It narrows where the type's module
    // applies (`App::applicability`); without it the type applies wherever its module does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub applies: Option<Visibility>,
    // The handle of the registration call places the object (`m.<verb>(X).place(..)`); if it does
    // not, the default layout does (`Menu::place`). Crate-private, read with `placements()`. A
    // plain comment, because a field's doc is its description in `rpc.discover`.
    /// Placements in the client sections, with optional preset parameters; filled from
    /// the engine's default layout when the module gives none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) placements: Vec<Placement>,
    /// The client may sort the rows by a column click; chronological reports
    /// (`account_card`, `cash.book`, …) set `false`. Serialized only when `false`.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub sortable: bool,
    /// An accounting register (наказ МФУ № 356): its PDF and XLSX carry the details of a register.
    // The enterprise with its ЄДРПОУ, the time it was drawn up, «Склав» and «Головний
    // бухгалтер». Serialized only when `true`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub register_form: bool,
    /// A drill-down: opens only from a cell of another report, never from the menu.
    // Such reports are the movements of a document or the records under a cell of the report
    // builder: `build` rejects a placement of one, and the client's report list does not show it.
    // Serialized only when `true`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub drill_only: bool,
    /// Words an accountant searches with that are missing from the label («відпускні» for
    /// «Відпустка»); `api.search` looks in them (`x-model`). Not part of `meta.*`.
    #[serde(skip)]
    pub keywords: Vec<String>,
    /// Parameters a sample run of the report needs beyond those its form provides (for print
    /// samples and snapshots of the demo databases): a report builder spec, which the metadata
    /// cannot express. Not part of `meta.*`.
    #[serde(skip)]
    pub sample_params: Option<Value>,
}

impl ReportMeta {
    /// Metadata of the report `code` of the module that registers it: `module` is left empty and
    /// the registration fills it in.
    pub fn of(code: &str, label: &str) -> Self {
        ReportMeta {
            code: code.to_string(),
            label: label.to_string(),
            module: String::new(),
            params: Vec::new(),
            print_forms: Vec::new(),
            placements: Vec::new(),
            applies: None,
            sortable: true,
            register_form: false,
            drill_only: false,
            keywords: Vec::new(),
            sample_params: None,
        }
    }

    /// [`ReportMeta::of`] with the owner set explicitly, only with the test features (module code
    /// uses `of`, and the registration call fills `module`).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn new(code: &str, label: &str, module: &str) -> Self {
        let mut meta = Self::of(code, label);
        meta.module = module.to_string();
        meta
    }
    /// The report opens only by a drill-down from another report ([`ReportMeta::drill_only`]).
    pub fn drill_only(mut self) -> Self {
        self.drill_only = true;
        self
    }
    /// The params of a sample run besides those of the form ([`ReportMeta::sample_params`]).
    pub fn sample_params(mut self, params: Value) -> Self {
        self.sample_params = Some(params);
        self
    }
    /// Words an accountant searches with that are missing from the label, for `api.search` (the
    /// `keywords` field).
    pub fn keywords(mut self, words: &[&str]) -> Self {
        self.keywords = words.iter().map(|w| (*w).to_string()).collect();
        self
    }
    /// Marks the report as an accounting register (printed with register details and signatures).
    pub fn register_form(mut self) -> Self {
        self.register_form = true;
        self
    }
    /// Whether the client may sort the rows (`.sortable(false)` for chronological reports).
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }
    /// The module that defines the report (the verb that registers it sets it).
    pub fn module(&self) -> &str {
        &self.module
    }
    /// Where the report appears in the client sections. The registration handle and the default
    /// layout set the placements; `build` completes them.
    pub fn placements(&self) -> &[Placement] {
        &self.placements
    }
    /// Places a core report with a condition or preset parameters (the accounting policy order, for
    /// legal entities only). A module places its report with the registration handle
    /// (`m.report(R).place(section, order)`).
    pub(crate) fn place(mut self, placement: Placement) -> Self {
        self.placements.push(placement);
        self
    }
    pub fn param(mut self, field: FieldMeta) -> Self {
        self.params.push(field);
        self
    }
    pub fn params(mut self, fields: Vec<FieldMeta>) -> Self {
        self.params.extend(fields);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn field_meta_serializes_camel_case_and_skips_empty() {
        let f = FieldMeta::reference("counterparty", "Контрагент", "counterparty").required();
        assert_eq!(
            serde_json::to_value(&f).unwrap(),
            json!({"name":"counterparty","label":"Контрагент","kind":"REF","required":true,
                   "readOnly":false,"refType":"counterparty"})
        );
        let e =
            FieldMeta::enumeration("kind", "Вид", &[("GOODS", "Товар"), ("SERVICE", "Послуга")]);
        assert_eq!(e.enum_label("SERVICE"), "Послуга");
        assert_eq!(e.enum_label("other"), "other");
        let v = serde_json::to_value(&e).unwrap();
        assert_eq!(v["enumValues"][0], json!({"value":"GOODS","label":"Товар"}));
        let s = FieldMeta::subconto("drSub1", "Субконто Дт 1", "dr", 1);
        assert_eq!(
            serde_json::to_value(&s).unwrap()["subcontoOf"],
            json!({"accountField":"dr","index":1})
        );
    }

    #[test]
    fn descriptive_attributes_serialize_only_when_given() {
        let f = FieldMeta::string("ipn", "ІПН")
            .check(FieldCheck::Ipn)
            .max_length(12)
            .pattern(r"^\d{12}$")
            .summary();
        let v = serde_json::to_value(&f).unwrap();
        assert_eq!(v["semantic"], "IPN");
        assert_eq!(
            v["constraints"],
            json!({"maxLength": 12, "pattern": "^\\d{12}$"})
        );
        assert_eq!(v["summary"], true);
        for key in ["computed", "service", "role"] {
            assert!(v.get(key).is_none(), "{key}");
        }
        let share = FieldMeta::decimal("percent", "Відсоток").range(0, 100);
        assert_eq!(
            serde_json::to_value(&share).unwrap()["constraints"],
            json!({"min": 0, "max": 100})
        );
        let hidden = FieldMeta::boolean("auto", "Авто").hidden();
        let v = serde_json::to_value(&hidden).unwrap();
        assert_eq!(
            (v["hidden"].clone(), v["service"].clone()),
            (json!(true), json!(true))
        );
        let back: FieldMeta = serde_json::from_value(serde_json::to_value(&f).unwrap()).unwrap();
        assert_eq!(back, f);
        let status = FieldMeta::enumeration(
            "status",
            "Стан",
            &[("OPEN", "Відкрите"), ("DONE", "Готово")],
        )
        .outcomes(&[
            ("OPEN", ValueOutcome::Pending),
            ("DONE", ValueOutcome::Done),
            ("X", ValueOutcome::Failed),
        ]);
        let v = serde_json::to_value(&status).unwrap();
        assert_eq!(
            v["enumValues"][0],
            json!({"value": "OPEN", "label": "Відкрите", "outcome": "PENDING"})
        );
        assert_eq!(status.unknown_outcomes, vec!["X".to_string()]);
    }

    #[test]
    fn derived_descriptive_attributes() {
        let derive = |f: FieldMeta, place: FieldPlace| {
            let mut f = f;
            f.derive_descriptive(place);
            f
        };
        let year = derive(
            FieldMeta::int("year", "Рік").plain(),
            FieldPlace::DocumentHeader,
        );
        assert_eq!(year.semantic, Some(FieldSemantic::Year));
        let c = year.constraints.unwrap();
        assert_eq!((c.min, c.max), (Some(1900), Some(2200)));
        let code = derive(
            FieldMeta::int("cReg", "Код області").plain(),
            FieldPlace::Catalog,
        );
        assert_eq!(code.semantic, Some(FieldSemantic::Code));
        assert!(code.constraints.is_none());
        let iban = derive(
            FieldMeta::string("counterpartyIban", "Рахунок"),
            FieldPlace::DocumentHeader,
        );
        assert_eq!(iban.semantic, Some(FieldSemantic::Iban));
        let pct = derive(
            FieldMeta::decimal("dutyRate", "Ставка мита, %"),
            FieldPlace::DocumentTable,
        );
        assert_eq!(pct.semantic, Some(FieldSemantic::Percent));
        // An explicit semantic is kept.
        let kept = derive(
            FieldMeta::string("email", "Пошта").semantic(FieldSemantic::Url),
            FieldPlace::Catalog,
        );
        assert_eq!(kept.semantic, Some(FieldSemantic::Url));
        let total = derive(
            FieldMeta::amount("total", "Разом").read_only(),
            FieldPlace::DocumentTable,
        );
        assert!(total.computed);
        let card = derive(
            FieldMeta::amount("total", "Разом").read_only(),
            FieldPlace::Catalog,
        );
        assert!(!card.computed);
        // The role of the deal party comes from `party`, not from the name.
        let cp = derive(
            FieldMeta::reference("counterparty", "Покупець", "counterparty")
                .party(PartyMeta::of(PartyRole::BUYER).settles()),
            FieldPlace::DocumentHeader,
        );
        assert_eq!(cp.role, Some(FieldRole::Counterparty));
        let bare = derive(
            FieldMeta::reference("counterparty", "Покупець", "counterparty"),
            FieldPlace::DocumentHeader,
        );
        assert_eq!(bare.role, None);
        let customs = derive(
            FieldMeta::reference("customs", "Митниця", "counterparty")
                .party(PartyMeta::of(PartyRole::CUSTOMS).settles()),
            FieldPlace::DocumentHeader,
        );
        assert_eq!(customs.role, Some(FieldRole::Counterparty));
        let row = derive(
            FieldMeta::reference("counterparty", "Контрагент", "counterparty"),
            FieldPlace::DocumentTable,
        );
        assert_eq!(row.role, None);
        let roles: Vec<_> = standard_document_fields().iter().map(|f| f.role).collect();
        assert_eq!(
            roles,
            vec![
                Some(FieldRole::Number),
                Some(FieldRole::Date),
                Some(FieldRole::Org),
                Some(FieldRole::Comment)
            ]
        );
    }

    #[test]
    fn document_meta_builder() {
        let m = DocumentTypeMeta::new("x", "Ікс", "Ікси", "test")
            .number_prefix("X-")
            .field(FieldMeta::date("due", "Строк"))
            .table(TableMeta::new(
                "rows",
                "Рядки",
                vec![FieldMeta::qty("qty", "К-сть")],
            ))
            .based_on(&["y"]);
        assert!(m.postable);
        assert!(m.header_field("due").is_some());
        assert!(m.table_meta("rows").is_some());
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(v["labelPlural"], "Ікси");
        assert_eq!(v["basedOn"], json!(["y"]));
        assert_eq!(v["numberPrefix"], "X-");
        assert_eq!(v["commands"], json!([]));
    }

    #[test]
    fn document_commands_serialize_for_the_client() {
        let m = DocumentTypeMeta::new("x", "Ікс", "Ікси", "test").command(
            DocumentCommand::new("x.fill", "Заповнити")
                .hint("Підказка")
                .needs(&["warehouse"]),
        );
        let v = serde_json::to_value(&m).unwrap();
        assert_eq!(
            v["commands"],
            json!([{"method": "x.fill", "label": "Заповнити", "hint": "Підказка",
                    "needs": ["warehouse"]}])
        );
        let plain = serde_json::to_value(DocumentCommand::new("x.pick", "Підібрати")).unwrap();
        assert_eq!(
            plain,
            json!({"method": "x.pick", "label": "Підібрати", "needs": []})
        );
        let back: DocumentTypeMeta = serde_json::from_value(v).unwrap();
        assert_eq!(back.commands, m.commands);
    }
}
