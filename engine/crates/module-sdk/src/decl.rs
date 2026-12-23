//! What an over-ledger module declares, as data. Registration is declarative metadata; a module's
//! code consists only of its handlers. Every type is `Serialize + Deserialize` with a JSON Schema.
//! The host translates the declarations into the core registries when it assembles the application
//! (`module-host`). A reference that does not resolve there (the catalog of a reference field, the
//! section of a placement) fails the assembly, and all findings are reported together.
//!
//! By construction there is no way to declare a regulated analytic type, a document that posts to
//! the ledger, a closing step, a section of the accounting policy, a rule over the entries or a
//! movement in a core register (see the `registrar` docs).

use serde::{Deserialize, Serialize};

use crate::code::{FieldCode, HelpSlug, MethodName, ObjectCode};

/// Where the values of a module's analytic type come from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", tag = "kind")]
pub enum AnalyticValues {
    /// The type's own list: its objects in «Об'єкти аналітики».
    OwnList,
    /// The items of one of the module's catalogs (`catalog` is an object code of the module).
    Catalog { catalog: ObjectCode },
}

/// A place in the menu: a section and the order in it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Place {
    /// The section: the module's own ([`SectionDecl`]) or a core section by its code
    /// (`management`).
    pub section: String,
    pub order: u32,
}

/// A module's analytic type: a row of «Види аналітики» with the source «модуль»
/// (`ModuleBuilder::analytic_type` of the core). It is never regulated: only the open core declares
/// regulated types, so there is no such option here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AnalyticTypeDecl {
    pub code: ObjectCode,
    pub label: String,
    pub values: AnalyticValues,
    /// «Може бути об'єктом витрат»: objects of this type may act as cost objects. The regulated
    /// group on the card and the closing remain the core's responsibility.
    #[serde(default)]
    pub cost_object: bool,
    /// Its objects form a hierarchy.
    #[serde(default)]
    pub hierarchy: bool,
    /// The shortcut to its values in the menu.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// A value of an enumeration of a field: `UPPER_SNAKE_CASE` code and its label.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct EnumValue {
    pub code: String,
    pub label: String,
}

/// What a field holds.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE", tag = "type")]
pub enum FieldKind {
    /// A line of text.
    String,
    /// Several lines of text.
    Text,
    Date,
    /// Money in hryvnias (`kernel::Amount`).
    Amount,
    /// A quantity (`kernel::Qty`).
    Qty,
    Int,
    Bool,
    /// A reference to a catalog item: a catalog of the module (`<module>.<snake>`) or a core
    /// catalog by its code (`counterparty`, `employee`, `analytic_object`). The host rejects a
    /// catalog that the build does not have.
    Ref {
        catalog: String,
    },
    /// One of the listed values.
    Enum {
        values: Vec<EnumValue>,
    },
}

/// A field of a catalog, a register or the parameters of a report or method.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct FieldDecl {
    pub code: FieldCode,
    pub label: String,
    pub kind: FieldKind,
    #[serde(default)]
    pub required: bool,
}

/// A module's catalog.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDecl {
    pub code: ObjectCode,
    pub label: String,
    pub label_plural: String,
    #[serde(default)]
    pub hierarchical: bool,
    /// Its items belong to an organization.
    #[serde(default)]
    pub org_scoped: bool,
    pub fields: Vec<FieldDecl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// A module's information register (no balance, no ledger mirror): records keyed by dimensions,
/// dated when `periodic` («Ставки з дати»). Only the module's methods write it; no core document
/// does, and it writes nothing to the core.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegisterDecl {
    pub code: ObjectCode,
    pub label: String,
    /// Dated records: the value on a date is the last record not after it.
    #[serde(default)]
    pub periodic: bool,
    pub dimensions: Vec<FieldDecl>,
    pub resources: Vec<FieldDecl>,
}

/// A report of the module: its parameters; its handler builds the table
/// ([`crate::registrar::ReportHandler`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportDecl {
    pub code: ObjectCode,
    pub label: String,
    pub params: Vec<FieldDecl>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub place: Option<Place>,
}

/// A module's JSON-RPC method: its name, label and parameters. The host validates the parameters
/// before the handler runs and reports all field errors together.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MethodDecl {
    pub name: MethodName,
    pub label: String,
    pub params: Vec<FieldDecl>,
}

/// A module's menu section («Управлінський облік → Проєкти»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct SectionDecl {
    pub code: ObjectCode,
    pub label: String,
    pub order: u32,
}

/// A page of help of the module, served by the program from the module itself (not from
/// `engine/docs/help/`): Markdown with the blocks «Як перевірити результат» and «Обмеження».
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct HelpPage {
    pub slug: HelpSlug,
    pub title: String,
    pub markdown: String,
}
