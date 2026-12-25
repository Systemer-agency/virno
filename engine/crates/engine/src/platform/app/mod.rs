//! Application registry: modules register their metadata and behaviour into an [`AppBuilder`];
//! the resulting immutable [`App`] is shared by the server and the test harness.

use std::any::{Any, TypeId};
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use chrono::{DateTime, NaiveDate, Utc};
use indexmap::IndexMap;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use store::Migration;

use crate::calc::Calculator;
use crate::catalog::CatalogType;
use crate::choice::ChoicePredicate;
use crate::ctx::WriteCtx;
use crate::document::DocumentType;
use crate::error::{Error, Result};
use crate::info_meta::InfoRegisterDef;
use crate::meta::{
    CatalogTypeMeta, ChoiceParam, DocumentTypeMeta, EnumValue, FieldKind, FieldMeta, RefKind,
    ReportMeta,
};
use crate::platform::closing::ClosingStep;
use crate::platform::declare;
use crate::platform::integrity::Invariant;
use crate::platform::ledger::registers::{RegisterDef, ResourceKind};
use crate::platform::meta::sections::{ItemKind, ProcessorMeta, SectionMeta};
use crate::platform::policy::{
    ClauseRef, NumberedOption, PolicyClause, PolicyOption, PolicyOrderSection, PolicyStatement,
    StatementKind,
};
use crate::platform::print::{PrintForm, PrintFormMeta, PrintFormRef, PrintTarget};
use crate::platform::report::Report;
use crate::platform::setup::SetupStep;

mod builder;
mod core;
mod declared_schema;
mod module;
mod point;
mod revision;
mod schema_drift;

pub use self::core::*;
pub use builder::*;
pub use module::*;
pub use point::*;

/// The handler and the registered method of the engine: the types of the engine as a service of
/// `rpc-kit` (`crate::usecase`).
pub use crate::platform::api::usecase::{RpcHandler, RpcMethod};

/// A check of a catalog extension. It pushes errors (the item is not saved) and warnings (returned
/// with the saved item) for the fields and tables the extension added.
pub type CatalogValidateHook = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &crate::catalog::CatalogItem,
            &mut Vec<crate::error::FieldError>,
            &mut Vec<crate::error::FieldError>,
        ) -> Result<()>
        + Send
        + Sync,
>;

/// The class of a field an extension adds to a classified card ([`App::card_field_classes`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CardFieldClass {
    /// The catalog code.
    pub catalog: &'static str,
    /// The module that declares the extension.
    pub module: String,
    /// The JSON key of the field.
    pub key: &'static str,
    /// Its class.
    pub class: crate::typed::DataClass,
}

/// Fields and tables a module adds to a catalog type of another module or of the core. `App::build`
/// merges them into the type's [`CatalogTypeMeta`], so the generic form, choice parameters,
/// versions and diffs see them. `validate` runs after the type's own rules when the item is saved.
#[derive(Clone, Default)]
pub struct CatalogExtension {
    /// Module of the extension (filled with the registering module when empty).
    pub module: String,
    pub fields: Vec<FieldMeta>,
    pub tables: Vec<crate::meta::TableMeta>,
    pub validate: Option<CatalogValidateHook>,
    /// The readers of the fields the extension adds (`CatalogTypeMeta::data_checks`): the save
    /// refuses a value of them its structure cannot read.
    pub data_checks: Vec<crate::meta::DataCheck>,
}

/// Normalizes items of a catalog type that another module (or the core) registered, after the
/// type's own `before_save`. It fills derived data of the fields a module added; an error rejects
/// the item before the generic checks (with all the module's messages at once).
pub type CatalogBeforeSaveFn = Arc<
    dyn Fn(&crate::ctx::ReadCtx<'_>, &mut crate::catalog::CatalogItem) -> Result<()> + Send + Sync,
>;

/// Warnings a module adds to the documents of types registered by another module or by the core
/// ([`AppBuilder::document_warnings`]).
pub type DocumentWarningFn = Arc<
    dyn Fn(
            &dyn crate::posting::BoundedReads,
            &crate::document::Document,
        ) -> Result<Vec<crate::error::FieldError>>
        + Send
        + Sync,
>;

/// The warnings a module adds to the items of a catalog type of another module or of the core.
pub type CatalogWarningFn = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &crate::catalog::CatalogItem,
        ) -> Result<Vec<crate::error::FieldError>>
        + Send
        + Sync,
>;

/// A module's rules for items of a catalog type that another module or the core registered
/// (`AppBuilder::catalog_validate`). Like [`crate::catalog::CatalogType::validate`], they run on
/// save only, after the type's own rules.
pub type CatalogValidateFn =
    Arc<dyn Fn(&crate::ctx::ReadCtx<'_>, &crate::catalog::CatalogItem) -> Result<()> + Send + Sync>;

/// Field states a module adds to cards of a catalog type that another module or the core registered
/// (`AppBuilder::catalog_field_states`): `(path, state)` as in
/// [`crate::catalog::CatalogType::field_states`], merged after the type's own.
pub type CatalogFieldStatesFn = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &crate::catalog::CatalogItem,
        ) -> Result<Vec<(String, crate::field_states::FieldState)>>
        + Send
        + Sync,
>;

/// Computes fields of catalog items as the API returns them (`AppBuilder::catalog_computed`):
/// receives the stored item and the data shown so far.
pub type CatalogComputedFn = Arc<
    dyn Fn(
            &crate::ctx::ReadCtx<'_>,
            &crate::catalog::CatalogItem,
            &mut serde_json::Map<String, Value>,
        ) -> Result<()>
        + Send
        + Sync,
>;

/// Where the fields of a catalog extension go in the card (`AppBuilder::catalog_extension_after`
/// / `catalog_extension_before`); without one they are appended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FieldAnchor {
    After(String),
    Before(String),
}

/// The tables whose rows are typed sides ([`AppBuilder::typed_side_rows`]): (document type,
/// table).
#[derive(Default)]
struct TypedSideRows(Vec<(String, String)>);

/// A catalog extension waiting for `App::build`: the type it extends and where its fields go.
pub(crate) struct PendingExtension {
    pub(crate) catalog_type: String,
    anchor: Option<FieldAnchor>,
    pub(crate) ext: CatalogExtension,
}

/// The core's typed slots, keyed by type ([`AppBuilder::slot_mut`], `pub(crate)`): chart patches,
/// typed bodies, contributions to extension points … Nothing outside the engine can reach them:
/// platform crates and modules contribute through the extension points.
type Extensions = HashMap<TypeId, Box<dyn Any + Send + Sync>>;

/// Seeder function: fills default data into a new database.
pub type SeedFn = Arc<dyn Fn(&mut WriteCtx<'_>) -> Result<()> + Send + Sync>;

/// The currency of a document's amounts and totals, as a letter code (`UAH` for the hryvnia):
/// [`AppBuilder::document_currency`]. The accounting layer supplies
/// `engine::fx::document_currency`, the single rule shared by print and the journal.
pub type DocumentCurrencyFn =
    fn(&dyn crate::posting::BoundedReads, &crate::document::Document) -> Result<String>;

/// Whether the analytics of an account of the chart is derived from its subconto
/// ([`CoreBuilder::derived_analytics`]).
pub type DerivedAnalyticsFn = fn(&crate::platform::ledger::accounts::Chart, &str) -> bool;

/// Computes the revision of the data a revised seeder keeps up to date
/// ([`AppBuilder::revised_seeder`], e.g. a digest of the reference chart of accounts). `build`
/// computes it once over the whole application, so it sees what every module registered.
pub type RevisionFn = Arc<dyn Fn(&App) -> String + Send + Sync>;

/// A registered seeder. Every seeder runs once per database (tracked in `sys_core_seeders` by its
/// [`Seeder::key`]), and a revised one once per revision of its data. A seeder that reads sets of
/// reference data also runs once more when such a set first arrives in the database
/// ([`Seeder::reads_sets`]).
#[derive(Clone)]
pub struct Seeder {
    pub name: String,
    pub run: SeedFn,
    /// [`AppBuilder::revised_seeder`]: the revision of the data the seeder brings up to date.
    pub revision: Option<RevisionFn>,
    /// The name `sys_core_seeders` tracks: `name`, or `name@revision` of a revised seeder (filled by
    /// `build`).
    pub key: String,
    /// [`Seed::reading`]: the codes of the reference data sets the seeder reads. A database made without the pack ran it with nothing to read, so it runs again after the pack application that first brings one of those sets to the database ([`App::seed_from_new_sets`]).
    pub reads_sets: &'static [&'static str],
}

/// How a subconto kind keeps its values (1C «Вид учёта субконто»). It is declared with the kind and
/// has no default: whoever adds a kind must say whether a balance per value makes sense. Every
/// report reads it the same way: the core's trial balance and analytics analysis, the account card
/// and the report builder (`report-builder`, `gl.balances`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubcontoMode {
    /// A balance and turnovers per value: a counterparty, an item, a bank account.
    BalanceAndTurnover,
    /// Turnovers only (1C «Только обороты»): the kind classifies movements and keeps no balance,
    /// e.g. a cash flow item, an equity movement or an income item. Reports show only turnovers at
    /// a level of such a kind and at every level below it, while the balance stays on the levels
    /// above. A condition on it leaves the balance out.
    TurnoverOnly,
}

impl SubcontoMode {
    fn keeps_balance(&self) -> bool {
        *self == SubcontoMode::BalanceAndTurnover
    }

    /// A kind read back without the flag keeps a balance (the flag is written only when set).
    fn absent() -> Self {
        SubcontoMode::BalanceAndTurnover
    }
}

/// The wire form of [`SubcontoMode`]: `turnoverOnly: true`, absent for a kind with a balance.
mod subconto_mode_wire {
    use super::SubcontoMode;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(m: &SubcontoMode, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_bool(*m == SubcontoMode::TurnoverOnly)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<SubcontoMode, D::Error> {
        Ok(if bool::deserialize(d)? {
            SubcontoMode::TurnoverOnly
        } else {
            SubcontoMode::BalanceAndTurnover
        })
    }
}

/// Subconto kind (analytics type of an account), e.g. `counterparty`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SubcontoKind {
    pub code: String,
    pub label: String,
    /// Catalog type whose items are the values (or `None` when values are documents).
    pub ref_type: Option<String>,
    /// Whether the kind keeps a balance ([`SubcontoMode`]); on the wire `turnoverOnly: true`
    /// for [`SubcontoMode::TurnoverOnly`].
    #[serde(
        rename = "turnoverOnly",
        with = "subconto_mode_wire",
        default = "SubcontoMode::absent",
        skip_serializing_if = "SubcontoMode::keeps_balance"
    )]
    #[schemars(with = "bool")]
    pub mode: SubcontoMode,
}

pub(crate) struct CatalogEntry {
    pub ty: Arc<dyn CatalogType>,
    pub meta: CatalogTypeMeta,
}

pub(crate) struct DocEntry {
    pub ty: Arc<dyn DocumentType>,
    pub meta: DocumentTypeMeta,
    /// Search keys of the type's rows (`#[field(key)]` on a table field that references a catalog),
    /// as paths (`assets.asset`). They are kept in the document reference index and resolved and
    /// checked by `build` (`resolve_keys`).
    pub row_keys: Vec<String>,
    /// Search keys of the type's rows that are not references (`#[field(key)]` on a date, month,
    /// code or string field of a table), as paths (`travellers.to`). They are kept in the row key
    /// index (`drv_core_document_keys`, form B).
    pub row_value_keys: Vec<String>,
}

pub(crate) struct ReportEntry {
    pub ty: Arc<dyn Report>,
    pub meta: ReportMeta,
}

pub(crate) struct PrintFormEntry {
    pub form: Arc<dyn PrintForm>,
    pub meta: PrintFormMeta,
}

/// A registered closing step as listed by `meta.closingSteps` (CONS-1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClosingStepInfo {
    pub code: String,
    pub label: String,
    pub order: u32,
    pub scope: crate::platform::closing::StepScope,
    /// Module that registered the step.
    pub module: String,
    /// Accounts (or account groups) the step declares it may post to
    /// ([`ClosingStep::posts_to`]); used by the order checks of CONS-1.
    pub posts_to: Vec<String>,
    /// Processors the closing screen opens for the step ([`ClosingStep::processors`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub processors: Vec<String>,
    /// Processors the closing screen offers for the year ([`ClosingStep::year_processors`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub year_processors: Vec<String>,
}

/// The assembled application: registries of everything the modules provided.
pub struct App {
    pub(crate) version: String,
    /// [`App::revision`], computed by `build`.
    pub(crate) revision: String,
    /// [`App::revision_key`]: the first 64 bits of the revision digest.
    pub(crate) revision_key: u64,
    /// [`AppBuilder::server_build`].
    pub(crate) server_build: String,
    /// [`App::standard_accounts`]: the chart the accounting layer declares
    /// (`CoreBuilder::standard_chart`).
    pub(crate) standard_chart: Option<fn() -> Vec<crate::platform::ledger::accounts::Account>>,
    pub(crate) modules: Vec<ModuleInfo>,
    /// [`App::platform_modules`].
    pub(crate) platform_modules: Vec<String>,
    pub(crate) migrations: Vec<Migration>,
    /// [`App::tables`].
    pub(crate) tables: Vec<crate::platform::storage::DeclaredTable>,
    /// [`App::derived`].
    pub(crate) derived: Vec<crate::platform::storage::DeclaredDerived>,
    /// The modules' document marks ([`crate::platform::marks`]), in registration order.
    pub(crate) document_marks: Vec<&'static crate::platform::marks::DocMark>,
    /// [`App::card_field_classes`].
    pub(crate) card_field_classes: Vec<CardFieldClass>,
    pub(crate) seeders: Vec<Seeder>,
    pub(crate) catalogs: IndexMap<String, CatalogEntry>,
    pub(crate) documents: IndexMap<String, DocEntry>,
    /// [`App::doc_header_keys`].
    pub(crate) doc_header_keys: Vec<store::keys::DocHeaderKey>,
    /// Form A keys of card data: [`App::card_field_keys`].
    pub(crate) card_field_keys: Vec<store::keys::CardFieldKey>,
    pub(crate) registers: IndexMap<String, RegisterDef>,
    pub(crate) info_registers: IndexMap<String, InfoRegisterDef>,
    pub(crate) calculators: Vec<Arc<dyn Calculator>>,
    /// The module of each calculator, in the order of `calculators`.
    pub(crate) calculator_modules: Vec<String>,
    pub(crate) closing_steps: Vec<Arc<dyn ClosingStep>>,
    pub(crate) invariants: Vec<(Arc<dyn Invariant>, String)>,
    /// The rules with their metadata and the index of the commit check.
    pub(crate) rule_registry: crate::platform::integrity::Registry,
    /// The ledger mirrors of the registers, in declaration order (the core first).
    pub(crate) mirrors: Vec<Arc<crate::platform::integrity::Mirror>>,
    pub(crate) negative_floors: IndexMap<String, NegativeFloor>,
    pub(crate) reports: IndexMap<String, ReportEntry>,
    pub(crate) print_forms: IndexMap<String, PrintFormEntry>,
    pub(crate) rpc: rpc_kit::Registry<crate::usecase::Engine>,
    pub(crate) subconto_kinds: IndexMap<String, SubcontoKind>,
    pub(crate) closing_step_modules: Vec<String>,
    pub(crate) sections: IndexMap<String, SectionMeta>,
    pub(crate) processors: IndexMap<String, ProcessorMeta>,
    pub(crate) setup_steps: Vec<Arc<dyn SetupStep>>,
    pub(crate) policy_options: Vec<PolicyOption>,
    /// Sections of the order on the accounting policy, by number.
    pub(crate) policy_sections: Vec<PolicyOrderSection>,
    pub(crate) policy_statements: Vec<PolicyStatement>,
    /// Keys of the policy record that are not fields of the form, in registration order.
    pub(crate) policy_keys: Vec<crate::platform::policy::PolicyKey>,
    pub(crate) policy_readers: Vec<module::SectionReader>,
    pub(crate) catalog_warnings: Vec<(String, CatalogWarningFn)>,
    pub(crate) document_warnings: Vec<(String, DocumentWarningFn)>,
    pub(crate) catalog_before_save: Vec<(String, CatalogBeforeSaveFn)>,
    pub(crate) catalog_validate: Vec<(String, CatalogValidateFn)>,
    pub(crate) catalog_field_states: Vec<(String, CatalogFieldStatesFn)>,
    pub(crate) catalog_computed: Vec<(String, CatalogComputedFn)>,
    pub(crate) catalog_extensions: IndexMap<String, Vec<CatalogExtension>>,
    pub(crate) choice_predicates: IndexMap<String, ChoicePredicate>,
    choice_predicate_modules: HashMap<String, crate::platform::manifest::ModuleId>,
    choice_predicate_values: PredicateValueLabels,
    /// Option fields of each module's section of the accounting policy (`policy:<module>`).
    pub(crate) policy_forms: IndexMap<String, Vec<FieldMeta>>,
    /// Record fields of each hand-entered information register (`register:<code>`).
    pub(crate) register_forms: IndexMap<String, Vec<FieldMeta>>,
    pub(crate) extensions: Extensions,
    pub(crate) hooks: PlatformHooks,
    pub(crate) manifests: Vec<crate::platform::manifest::Manifest>,
    pub(crate) register_modules: IndexMap<String, String>,
    pub(crate) info_register_modules: IndexMap<String, String>,
    pub(crate) today: Option<NaiveDate>,
    pub(crate) now: Option<DateTime<Utc>>,
    pub(crate) db_path: Option<String>,
    /// The packs of reference data and the sets of them this application applies
    /// ([`App::set_reference_packs`], `platform::reference`): replaced at run time when a pack
    /// is loaded from a file.
    pub(crate) reference: std::sync::RwLock<Arc<crate::platform::reference::ReferenceState>>,
    /// Charts of accounts of the databases this application works with, one per database
    /// ([`crate::platform::ledger::accounts::ChartCache`]).
    pub(crate) chart_cache: crate::platform::ledger::accounts::ChartCache,
    /// Table owners used by the guard of every connection ([`App::prepare_connection`], the rule
    /// for module tables).
    pub(crate) table_owners: Arc<crate::platform::write_guard::TableOwners>,
    /// The tables that a database's applied migrations create ([`App::schema_drift`]), keyed by the
    /// set of migrations.
    pub(crate) expected_schemas: schema_drift::ExpectedSchemas,
}

/// What the opening of a database finds ([`App::init`]).
enum Opening {
    /// The database is of this build: nothing to do.
    Current,
    /// It is of this build but has no trigger ([`App::restore_schema`]).
    Unguarded,
    /// It is brought up to this build.
    NotCurrent,
}

impl App {
    pub fn builder() -> AppBuilder {
        AppBuilder::new()
    }

    pub fn version(&self) -> &str {
        &self.version
    }

    /// The build of the server ([`AppBuilder::server_build`]; the version by default).
    pub fn server_build(&self) -> &str {
        &self.server_build
    }

    /// The build's standard chart of accounts: the one the accounting layer declares
    /// (`CoreBuilder::standard_chart`) with the modules' patches
    /// ([`crate::platform::ledger::accounts::ChartPatches`]). A database is seeded with it, and the
    /// platform shows it when there is no database (`meta.accounts`). `None` if the application
    /// declares no chart.
    pub fn standard_accounts(&self) -> Option<Vec<crate::platform::ledger::accounts::Account>> {
        let chart = self.standard_chart?;
        let mut accounts = chart();
        if let Some(p) = self.slot::<crate::platform::ledger::accounts::ChartPatches>() {
            p.apply(&mut accounts);
        }
        Some(accounts)
    }

    pub fn modules(&self) -> &[ModuleInfo] {
        &self.modules
    }

    /// Codes of the crates the composition root registered as platform-level
    /// ([`AppBuilder::add_platform_module`]), in registration order.
    pub fn platform_modules(&self) -> &[String] {
        &self.platform_modules
    }

    /// Every declared database table, of the core and of the modules, with its declaring module, in
    /// registration order.
    pub fn tables(&self) -> &[crate::platform::storage::DeclaredTable] {
        &self.tables
    }

    /// The application's migrations in run order: the core's, then the modules' in registration
    /// order (the schema test generates the missing texts of generated migrations,
    /// `store::schema::missing_generated`).
    pub fn migrations(&self) -> &[Migration] {
        &self.migrations
    }

    /// Every declared table of the application, the core's and the modules' (the guard triggers
    /// and the test «схема = оголошення» are generated from them).
    pub fn declared_tables(&self) -> Vec<crate::platform::storage::Table> {
        self.tables.iter().map(|d| d.table).collect()
    }

    /// Data classes of the fields that extensions add to a classified card (the organization card):
    /// the `closing_input` fields join the closing fingerprint together with the card's own
    /// ([`crate::typed::FieldSet::field_classes`]).
    pub fn card_field_classes(&self, catalog: &str) -> impl Iterator<Item = &CardFieldClass> {
        self.card_field_classes
            .iter()
            .filter(move |c| c.catalog == catalog)
    }

    /// The declared tables of one tier; `Tier::Derived` is what `ledgerd bases derived clear`
    /// deletes.
    pub fn tables_of(
        &self,
        tier: crate::platform::storage::Tier,
    ) -> impl Iterator<Item = &crate::platform::storage::Table> {
        self.tables
            .iter()
            .map(|t| &t.table)
            .filter(move |t| t.tier() == tier)
    }

    /// Declarations of the database's derived data ([`crate::platform::storage::tiers`]), of the
    /// core and of the modules, in registration order. Exactly one covers each `drv_*` table of
    /// [`App::tables`] (`build` checks this).
    pub fn derived(&self) -> &[crate::platform::storage::DeclaredDerived] {
        &self.derived
    }

    pub fn db_path(&self) -> Option<&str> {
        self.db_path.as_deref()
    }

    /// The current business date: fixed in tests, otherwise the date in Kyiv regardless of the
    /// machine's time zone (`kernel::business_time`).
    pub fn today(&self) -> NaiveDate {
        // A calculator must not depend on the business date.
        crate::platform::ledger::derived::note_today();
        self.today.unwrap_or_else(kernel::business_time::today)
    }

    /// The current time for timestamps shown to the user: the value fixed by [`AppBuilder::now`],
    /// otherwise the clock.
    pub fn now(&self) -> DateTime<Utc> {
        self.now.unwrap_or_else(Utc::now)
    }

    /// A [`crate::Stamp`] for an operation happening now, by the application clock ([`App::now`]).
    pub fn stamp(&self) -> crate::Stamp {
        crate::Stamp::at(self.now())
    }

    pub fn catalog_meta(&self, code: &str) -> Option<&CatalogTypeMeta> {
        self.catalogs.get(code).map(|e| &e.meta)
    }

    pub fn catalog_type(&self, code: &str) -> Result<&dyn CatalogType> {
        self.catalog_type_with_meta(code).map(|(ty, _)| ty)
    }

    /// The catalog type `code` and its metadata, or «Невідомий тип довідника».
    pub fn catalog_type_with_meta(
        &self,
        code: &str,
    ) -> Result<(&dyn CatalogType, &CatalogTypeMeta)> {
        self.catalogs
            .get(code)
            .map(|e| (e.ty.as_ref(), &e.meta))
            .ok_or_else(|| {
                Error::not_found(
                    "catalogType",
                    code,
                    format!("Невідомий тип довідника «{code}»"),
                )
            })
    }

    pub fn catalog_metas(&self) -> impl Iterator<Item = &CatalogTypeMeta> {
        self.catalogs.values().map(|e| &e.meta)
    }

    /// The label of a field of a `doc_type` document (a header field if `table` is `None`,
    /// otherwise a table part column; [`DocumentTypeMeta::field_label`]): the name that a strict
    /// read of a stored value of any document type shows the accountant.
    pub fn doc_field_label(&self, doc_type: &str, table: Option<&str>, field: &str) -> String {
        match self.document_meta(doc_type) {
            Some(meta) => meta.field_label(table, field),
            None => field.to_string(),
        }
    }

    pub fn document_meta(&self, code: &str) -> Option<&DocumentTypeMeta> {
        self.documents.get(code).map(|e| &e.meta)
    }

    /// The paths of a document type's row keys (`#[field(key)]` on a table field that references a
    /// catalog; the document reference index, `document::keys`). Empty for an unknown type or one
    /// without such fields.
    pub fn row_keys_of(&self, code: &str) -> &[String] {
        // saturate: a type that is not registered names no fields (as documented above)
        self.documents
            .get(code)
            .map(|e| e.row_keys.as_slice())
            .unwrap_or_default() // saturate: an unknown type, no fields
    }

    /// The paths of a document type's row keys that are not references (a date, month or code field
    /// of a table; the row key index, `document::keys::KEYS`). Empty for an unknown type or one
    /// without such fields.
    pub fn row_value_keys_of(&self, code: &str) -> &[String] {
        // saturate: a type that is not registered names no fields (as documented above)
        self.documents
            .get(code)
            .map(|e| e.row_value_keys.as_slice())
            .unwrap_or_default() // saturate: an unknown type, no fields
    }

    /// Form A keys of document headers (`#[field(key)]`). The database opening frame creates their
    /// indexes (`storage::key_indexes`), and key queries take their SQL text from them.
    pub fn doc_header_keys(&self) -> &[store::keys::DocHeaderKey] {
        &self.doc_header_keys
    }

    /// The form A key of header field `field`, if a type declared it.
    pub fn doc_header_key(&self, field: &str) -> Option<&store::keys::DocHeaderKey> {
        self.doc_header_keys.iter().find(|k| k.field == field)
    }

    /// Form A keys of card data (`#[field(key)]` on a catalog field). The database opening frame
    /// creates their indexes (`storage::key_indexes`), and key queries (`catalog.list {dataIn}`,
    /// the choice) take their SQL text from them.
    pub fn card_field_keys(&self) -> &[store::keys::CardFieldKey] {
        &self.card_field_keys
    }

    /// The key of form A of the field `field` of the catalog `catalog`, when it declared it.
    pub fn card_field_key(&self, catalog: &str, field: &str) -> Option<&store::keys::CardFieldKey> {
        self.card_field_keys
            .iter()
            .find(|k| k.field == field && k.types.iter().any(|t| t == catalog))
    }

    pub fn document_type(&self, code: &str) -> Result<&dyn DocumentType> {
        self.documents
            .get(code)
            .map(|e| e.ty.as_ref())
            .ok_or_else(|| {
                Error::not_found(
                    "documentType",
                    code,
                    format!("Невідомий тип документа «{code}»"),
                )
            })
    }

    pub fn document_metas(&self) -> impl Iterator<Item = &DocumentTypeMeta> {
        self.documents.values().map(|e| &e.meta)
    }

    pub fn register_def(&self, code: &str) -> Result<&RegisterDef> {
        self.registers
            .get(code)
            .ok_or_else(|| Error::internal(format!("регістр «{code}» не зареєстровано")))
    }

    pub fn register_defs(&self) -> impl Iterator<Item = &RegisterDef> {
        self.registers.values()
    }

    /// Declared periodic information registers, in registration order.
    pub fn info_register_defs(&self) -> impl Iterator<Item = &InfoRegisterDef> {
        self.info_registers.values()
    }

    pub fn info_register_def(&self, code: &str) -> Option<&InfoRegisterDef> {
        self.info_registers.get(code)
    }

    /// The module that registered an accumulation register (`meta.registers`).
    pub fn register_module(&self, code: &str) -> Option<&str> {
        self.register_modules.get(code).map(String::as_str)
    }

    /// The module that registered an information register.
    pub fn info_register_module(&self, code: &str) -> Option<&str> {
        self.info_register_modules.get(code).map(String::as_str)
    }

    /// The check-digit check for values of fields with `semantic` ([`AppBuilder::field_check`]).
    pub fn field_check(&self, semantic: crate::meta::FieldSemantic) -> Option<FieldCheckFn> {
        self.hooks.field_checks.get(&semantic).copied()
    }

    pub(crate) fn org_profile_hooks(&self) -> &[OrgProfileHook] {
        &self.hooks.org_profile_hooks
    }

    /// The hook that gives the profile on a date ([`crate::ReadCtx::profile_facts`]).
    pub(crate) fn profile_on_hook(&self) -> Option<&crate::platform::app::builder::ProfileOnHook> {
        self.hooks.profile_on_hook.as_ref()
    }

    /// The change journal group of a method without an explicit `AUDIT_KIND`: first the platform
    /// rules of `crate::audit::kinds::kind_of` (the namespace, then the verb, which is the last
    /// segment of the name), then the longest matching prefix in `PlatformHooks::audit_kinds`, else
    /// [`AuditKind::Other`](crate::audit::AuditKind::Other).
    pub fn audit_kind_of(&self, method: &str) -> crate::audit::AuditKind {
        if let Some(kind) = crate::audit::kinds::kind_of(method) {
            return kind;
        }
        self.hooks
            .audit_kinds
            .iter()
            .filter(|(prefix, _)| method.starts_with(prefix.as_str()))
            .max_by_key(|(prefix, _)| prefix.len())
            // saturate: a method no rule names is of the group «Інше»
            .map_or(crate::audit::AuditKind::Other, |(_, kind)| *kind)
    }

    pub fn calculators(&self) -> &[Arc<dyn Calculator>] {
        &self.calculators
    }

    /// The registered rules of the books, in registration order.
    pub fn invariants(&self) -> Vec<Arc<dyn Invariant>> {
        self.invariants.iter().map(|(r, _)| r.clone()).collect()
    }

    /// The floor of the negative balance control of a register ([`AppBuilder::negative_floor`]).
    pub fn negative_floor(&self, register: &str) -> Option<NegativeFloor> {
        self.negative_floors.get(register).copied()
    }

    /// The registered rules of the books with their modules (catalogue order).
    pub fn invariant_infos(&self) -> Vec<crate::platform::integrity::InvariantInfo> {
        self.invariants
            .iter()
            .zip(self.rule_registry.metas())
            .map(
                |((r, module), meta)| crate::platform::integrity::InvariantInfo {
                    code: r.code().to_string(),
                    label: r.label().to_string(),
                    norm: r.norm().to_string(),
                    kind: r.kind(),
                    module: module.clone(),
                    meta: meta.clone(),
                },
            )
            .collect()
    }

    /// The ledger rule registry: metadata ([`crate::invariants::RuleMeta`], the `meta.invariants`
    /// catalogue), the commit check index and the rule set hash.
    pub fn rule_registry(&self) -> &crate::platform::integrity::Registry {
        &self.rule_registry
    }

    /// The ledger mirrors of the registers ([`AppBuilder::mirror`]), in declaration order.
    pub fn mirrors(&self) -> &[Arc<crate::platform::integrity::Mirror>] {
        &self.mirrors
    }

    /// Closing steps sorted by `order` (unique: `build` refuses two steps with one order).
    pub fn closing_steps(&self) -> &[Arc<dyn ClosingStep>] {
        &self.closing_steps
    }

    /// The module that registered the calculator `code`.
    pub fn calculator_module(&self, code: &str) -> Option<&str> {
        self.calculators
            .iter()
            .zip(&self.calculator_modules)
            .find(|(c, _)| c.code() == code)
            .map(|(_, m)| m.as_str())
    }

    /// Whether the registered step `code` belongs to the accounting of a legal entity
    /// ([`crate::closing::ClosingStep::legal_entity_only`]).
    pub fn closing_step_legal_entity_only(&self, code: &str) -> bool {
        self.closing_steps
            .iter()
            .any(|s| s.code() == code && s.legal_entity_only())
    }

    /// The module that registered the closing step `code`.
    pub fn closing_step_module(&self, code: &str) -> Option<&str> {
        self.closing_steps
            .iter()
            .zip(&self.closing_step_modules)
            .find(|(s, _)| s.code() == code)
            .map(|(_, m)| m.as_str())
    }

    /// The closing step registry with modules and declared accounts, sorted by `order`
    /// (`meta.closingSteps`, CONS-1).
    pub fn closing_step_infos(&self) -> Vec<ClosingStepInfo> {
        self.closing_steps
            .iter()
            .zip(&self.closing_step_modules)
            .map(|(s, module)| ClosingStepInfo {
                code: s.code().to_string(),
                label: s.label().to_string(),
                order: s.order(),
                scope: s.scope(),
                module: module.clone(),
                posts_to: s.posts_to().iter().map(|a| a.to_string()).collect(),
                processors: s.processors().iter().map(|p| p.to_string()).collect(),
                year_processors: s.year_processors().iter().map(|p| p.to_string()).collect(),
            })
            .collect()
    }

    /// Sections in display order.
    pub fn sections(&self) -> Vec<&SectionMeta> {
        let mut v: Vec<&SectionMeta> = self.sections.values().collect();
        v.sort_by_key(|s| s.order);
        v
    }

    /// Registered processors (those whose RPC method exists).
    pub fn processors(&self) -> impl Iterator<Item = &ProcessorMeta> {
        self.processors.values()
    }

    /// The options of the accounting policy, both of the accounting core and of the module
    /// sections, in registration order (`meta.policyOptions`).
    pub fn policy_options(&self) -> impl Iterator<Item = &PolicyOption> {
        self.policy_options.iter()
    }

    /// Sections of the order on the accounting policy, by their numbers.
    pub fn policy_sections(&self) -> impl Iterator<Item = &PolicyOrderSection> {
        self.policy_sections.iter()
    }

    /// Fixed clauses of the order on the accounting policy, in registration order.
    pub fn policy_statements(&self) -> impl Iterator<Item = &PolicyStatement> {
        self.policy_statements.iter()
    }

    /// Keys of the policy record that are not fields of the policy form (a list, a map, a nested
    /// structure, a key at the top level of the record), in registration order
    /// ([`crate::app::Policy::key`]).
    pub fn policy_keys(&self) -> impl Iterator<Item = &crate::platform::policy::PolicyKey> {
        self.policy_keys.iter()
    }

    /// Readers of the typed policy sections (`Policy::typed`).
    pub fn policy_readers(&self) -> impl Iterator<Item = &module::SectionReader> {
        self.policy_readers.iter()
    }

    /// What the policy record may hold: the options and the keys, for [`policy::unknown_keys`]
    /// (`policy.set` refuses any other key).
    ///
    /// [`policy::unknown_keys`]: crate::platform::policy::unknown_keys
    pub fn policy_known_keys(&self) -> crate::platform::policy::KnownKeys<'_> {
        crate::platform::policy::KnownKeys::new(
            self.policy_options.iter(),
            self.policy_keys.iter(),
            &self.policy_sections,
            self.modules
                .iter()
                .map(|m| (m.code.as_str(), m.label.as_str())),
        )
    }

    /// The clauses of a section of the accounting policy order, by number: its numbered options and
    /// its fixed clauses.
    pub fn policy_clauses(&self, section: &str) -> Vec<ClauseRef<'_>> {
        let mut out: Vec<ClauseRef<'_>> = self
            .policy_options
            .iter()
            .filter_map(ClauseRef::of_option)
            .filter(|c| matches!(c, ClauseRef::Option(_, cl) if cl.section == section))
            .chain(
                self.policy_statements
                    .iter()
                    .filter(|s| s.section == section)
                    .map(ClauseRef::Statement),
            )
            .collect();
        out.sort_by_key(ClauseRef::no);
        out
    }

    /// Extensions of a catalog type, in registration order.
    pub fn catalog_extensions(&self, catalog_type: &str) -> &[CatalogExtension] {
        self.catalog_extensions
            .get(catalog_type)
            .map(Vec::as_slice)
            // saturate: a catalog type without contributions has none
            .unwrap_or(&[])
    }

    pub(crate) fn catalog_before_save_hooks<'s>(
        &'s self,
        catalog_type: &'s str,
    ) -> impl Iterator<Item = &'s CatalogBeforeSaveFn> + 's {
        self.catalog_before_save
            .iter()
            .filter(move |(t, _)| t == catalog_type)
            .map(|(_, f)| f)
    }

    pub(crate) fn catalog_validate_hooks<'s>(
        &'s self,
        catalog_type: &'s str,
    ) -> impl Iterator<Item = &'s CatalogValidateFn> + 's {
        self.catalog_validate
            .iter()
            .filter(move |(t, _)| t == catalog_type)
            .map(|(_, f)| f)
    }

    pub(crate) fn catalog_field_states_hooks<'s>(
        &'s self,
        catalog_type: &'s str,
    ) -> impl Iterator<Item = &'s CatalogFieldStatesFn> + 's {
        self.catalog_field_states
            .iter()
            .filter(move |(t, _)| t == catalog_type)
            .map(|(_, f)| f)
    }

    pub(crate) fn catalog_computed_hooks<'s>(
        &'s self,
        catalog_type: &'s str,
    ) -> impl Iterator<Item = &'s CatalogComputedFn> + 's {
        self.catalog_computed
            .iter()
            .filter(move |(t, _)| t == catalog_type)
            .map(|(_, f)| f)
    }

    pub(crate) fn document_warning_hooks<'s>(
        &'s self,
        doc_type: &'s str,
    ) -> impl Iterator<Item = &'s DocumentWarningFn> + 's {
        self.document_warnings
            .iter()
            .filter(move |(t, _)| t == doc_type || t == "*")
            .map(|(_, f)| f)
    }

    pub(crate) fn catalog_warning_hooks<'s>(
        &'s self,
        catalog_type: &'s str,
    ) -> impl Iterator<Item = &'s CatalogWarningFn> + 's {
        self.catalog_warnings
            .iter()
            .filter(move |(t, _)| t == catalog_type)
            .map(|(_, f)| f)
    }

    /// The steps of `org.create`, sorted by `order`.
    pub fn setup_steps(&self) -> &[Arc<dyn SetupStep>] {
        &self.setup_steps
    }

    /// Non-system document types and reports without any placement in the sections (they are
    /// reachable only through the generic journals); empty in a complete build.
    pub fn unplaced_types(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .documents
            .values()
            .filter(|e| e.meta.placements.is_empty() && !e.meta.system)
            .map(|e| format!("document:{}", e.meta.code))
            .collect();
        out.extend(
            self.reports
                .values()
                // A report that opens only by a drill-down has no place in the menu.
                .filter(|e| e.meta.placements.is_empty() && !e.meta.drill_only)
                .map(|e| format!("report:{}", e.meta.code)),
        );
        out
    }

    pub fn report(&self, code: &str) -> Result<&dyn Report> {
        self.reports
            .get(code)
            .map(|e| e.ty.as_ref())
            .ok_or_else(|| Error::not_found("report", code, format!("Невідомий звіт «{code}»")))
    }

    pub fn report_metas(&self) -> impl Iterator<Item = &ReportMeta> {
        self.reports.values().map(|e| &e.meta)
    }

    pub fn report_meta(&self, code: &str) -> Option<&ReportMeta> {
        self.reports.get(code).map(|e| &e.meta)
    }

    /// Registered print forms in registration order.
    pub fn print_form_metas(&self) -> impl Iterator<Item = &PrintFormMeta> {
        self.print_forms.values().map(|e| &e.meta)
    }

    /// A print form by code (1004 when unknown).
    pub fn print_form_impl(&self, code: &str) -> Result<&dyn PrintForm> {
        self.print_forms
            .get(code)
            .map(|e| e.form.as_ref())
            .ok_or_else(|| {
                Error::not_found(
                    "printForm",
                    code,
                    format!("Друковану форму «{code}» не знайдено"),
                )
            })
    }

    /// Print forms of a document type in menu order (empty for unknown types).
    pub fn document_print_forms(&self, doc_type: &str) -> Vec<PrintFormRef> {
        self.document_meta(doc_type)
            .map(|m| m.print_forms.clone())
            // saturate: a type without metadata has no print forms
            .unwrap_or_default()
    }

    /// Print forms of a report in menu order (empty for unknown reports).
    pub fn report_print_forms(&self, code: &str) -> Vec<PrintFormRef> {
        self.report_meta(code)
            .map(|m| m.print_forms.clone())
            // saturate: a report without metadata has no print forms
            .unwrap_or_default()
    }

    /// Whether the analytics of `account` are derived from its subconto
    /// ([`CoreBuilder::derived_analytics`]); never if there is no rule.
    pub fn derived_analytics(
        &self,
        chart: &crate::platform::ledger::accounts::Chart,
        account: &str,
    ) -> bool {
        self.hooks
            .derived_analytics
            .is_some_and(|rule| rule(chart, account))
    }

    /// A document's currency by the accounting layer's rule ([`AppBuilder::document_currency`]);
    /// the hryvnia if there is no rule.
    pub fn document_currency(
        &self,
        ctx: &dyn crate::posting::BoundedReads,
        doc: &crate::document::Document,
    ) -> Result<String> {
        match self.hooks.document_currency {
            Some(rule) => rule(ctx, doc),
            None => Ok(crate::platform::ledger::info::UAH.to_string()),
        }
    }

    /// The seeder and the template list of the demo data module (the point `DemoMethods`), `None`
    /// without such a module.
    pub fn demo_methods(&self) -> Option<(&str, &str)> {
        self.demo_seeder()
            .map(|d| (d.seed.as_str(), d.templates.as_str()))
    }

    /// The methods of the demo data module ([`DemoMethods`]), `None` without such a module.
    pub fn demo_seeder(&self) -> Option<&DemoSeeder> {
        self.hooks.demo_methods.as_ref()
    }

    pub fn rpc_method(&self, name: &str) -> Option<&RpcMethod> {
        self.rpc.get(name)
    }

    pub fn rpc_methods(&self) -> impl Iterator<Item = &RpcMethod> {
        self.rpc.iter()
    }

    /// The notice catalogue of all modules, in registration order (`notices.list`).
    pub fn notices(&self) -> &[crate::platform::notice::NoticeInfo] {
        match self.slot::<crate::platform::notice::NoticeRegistry>() {
            Some(r) => &r.entries,
            None => &[],
        }
    }

    /// The slot of type `T` of the core filled during registration ([`AppBuilder::slot_mut`]).
    pub(crate) fn slot<T: Any + Send + Sync>(&self) -> Option<&T> {
        self.extensions
            .get(&TypeId::of::<T>())
            .and_then(|b| b.downcast_ref::<T>())
    }

    /// Option fields of the module's section of the accounting policy (the choice form
    /// `policy:<module>`).
    pub fn policy_form(&self, module: &str) -> Option<&[FieldMeta]> {
        self.policy_forms.get(module).map(Vec::as_slice)
    }

    /// Record fields of the hand-entered information register `code`: its dimensions, then the keys
    /// of its value (the choice form `register:<code>`).
    pub fn register_form(&self, code: &str) -> Option<&[FieldMeta]> {
        self.register_forms.get(code).map(Vec::as_slice)
    }

    /// A registered choice predicate by code (without `@`).
    pub fn choice_predicate(&self, code: &str) -> Option<&ChoicePredicate> {
        self.choice_predicates.get(code)
    }

    /// Evaluates the predicate `p` (`@code`) as the module that contributed it
    /// (the guard of the tables judges its raw SQL as that module's, not as the
    /// platform's that reads the point).
    pub(crate) fn eval_choice_predicate(
        &self,
        p: &ChoicePredicate,
        ctx: &crate::ctx::ReadCtx<'_>,
        org: &kernel::Id,
        arg: &serde_json::Value,
        date: Option<NaiveDate>,
    ) -> Result<std::collections::HashSet<kernel::Id>> {
        match self.choice_predicate_modules.get(p.code) {
            Some(m) => crate::platform::acting::as_module(*m, || (p.eval)(ctx, org, arg, date)),
            None => (p.eval)(ctx, org, arg, date),
        }
    }

    /// Whether one value satisfies predicate `p` ([`ChoicePredicate::holds`]). It runs as the
    /// module that contributed `p`, under the guard of that module's tables, like
    /// [`App::eval_choice_predicate`].
    pub(crate) fn holds_choice_predicate(
        &self,
        p: &ChoicePredicate,
        ctx: &dyn crate::InteractiveReads,
        q: &crate::choice::ChoiceHolds<'_>,
    ) -> Result<bool> {
        match self.choice_predicate_modules.get(p.code) {
            Some(m) => crate::platform::acting::as_module(*m, || (p.holds)(ctx, q)),
            None => (p.holds)(ctx, q),
        }
    }

    /// Registered choice predicates.
    pub fn choice_predicates(&self) -> impl Iterator<Item = &ChoicePredicate> {
        self.choice_predicates.values()
    }

    /// Display label of a coded argument of predicate `@code` (the point `ChoicePredicateLabels`).
    pub fn choice_predicate_value_label(&self, code: &str, value: &str) -> Option<&'static str> {
        self.choice_predicate_values
            .get(code)?
            .iter()
            .find(|(v, _)| *v == value)
            .map(|(_, label)| *label)
    }

    pub fn subconto_kind(&self, code: &str) -> Option<&SubcontoKind> {
        self.subconto_kinds.get(code)
    }

    /// The analytic types the modules declared (`ModuleBuilder::analytic_type`), in the order of
    /// the registration.
    pub fn declared_analytic_types(&self) -> &[crate::platform::analytics::decl::DeclaredType] {
        self.slot::<crate::platform::analytics::decl::DeclaredTypes>()
            // saturate: no module declared a type, so the registry does not exist
            .map_or(&[], |t| t.0.as_slice())
    }

    pub fn subconto_kinds(&self) -> impl Iterator<Item = &SubcontoKind> {
        self.subconto_kinds.values()
    }

    /// Whether the subconto kind keeps no balance ([`SubcontoMode::TurnoverOnly`]); an unknown
    /// kind keeps one.
    pub fn is_turnover_only(&self, code: &str) -> bool {
        self.subconto_kinds
            .get(code)
            .is_some_and(|k| k.mode == SubcontoMode::TurnoverOnly)
    }

    /// Prepares an application connection: installs the core table guard (an SQLite authorizer:
    /// only the platform's write API writes these tables, [`crate::platform::write_guard`]) and the
    /// SQL helper functions ([`crate::catalog::SQL_FUNCTIONS`]), through the connection profile
    /// (`store::profile`). [`App::open`], the server and the harness call it for every connection.
    pub fn prepare_connection(&self, conn: &mut Connection) -> Result<()> {
        crate::platform::acting::refuse_in_module_code("App::prepare_connection")?;
        crate::platform::write_guard::install(conn, Arc::clone(&self.table_owners))?;
        // Installs the SQL helper functions, once per connection.
        store::profile::install_functions(conn, crate::catalog::SQL_FUNCTIONS)?;
        Ok(())
    }

    /// The cache of the databases' charts of accounts.
    pub fn chart_cache(&self) -> &crate::platform::ledger::accounts::ChartCache {
        &self.chart_cache
    }

    /// Drops the cached chart of the database in file `path` (the server closes a database to
    /// replace, delete or rebuild its file).
    pub fn forget_chart(&self, path: &str) {
        self.chart_cache.forget(path);
    }

    /// Drops everything the process caches for the database in file `path`: its chart of accounts
    /// and its users' permission views (`access::ViewCache`). The server closes a database to
    /// replace, delete or rebuild its file, and a file put in its place is a different database
    /// regardless of its generation.
    pub fn forget_base(&self, path: &str) {
        self.forget_chart(path);
        if let Some(views) = self.access_view_cache() {
            views.forget(path);
        }
    }

    /// Applies pending migrations, runs seeders that have not run yet and rebuilds derived data
    /// that the database does not hold at its declared version. Returns `true` when at least one
    /// seeder ran (i.e. a new database was initialized).
    ///
    /// Migrations and seeders run in one transaction under the database's exclusive write lock
    /// (`store::with_exclusive`). What is applied is checked again under the lock, so two
    /// connections or processes that open the same old database at once upgrade it only once: the
    /// second waits, finds everything applied and does nothing (one «Оновлено дані бази» operation
    /// in the journal). A database that is already current ([`App::is_current`]) takes no lock,
    /// unless it is a file taken in from outside ([`App::restore_schema`]). A
    /// lock held longer than `busy_timeout` (another process is upgrading the database) gives 1009
    /// `UPGRADING`. Inside an open transaction (an atomic `system.reset`) everything runs in it.
    pub fn init(&self, conn: &mut Connection) -> Result<bool> {
        crate::platform::acting::refuse_in_module_code("App::init")?;
        match self.opening(conn)? {
            Opening::Current => Ok(false),
            Opening::Unguarded => store::with_exclusive(conn, |conn| self.restore_schema(conn))
                .map(|()| false)
                .map_err(Error::while_upgrading),
            Opening::NotCurrent => store::with_exclusive(conn, |conn| self.init_locked(conn))
                .map_err(Error::while_upgrading),
        }
    }

    /// Sets the triggers and the indexes of the program in a database at this revision that has no
    /// trigger at all: a file taken in from outside (`ledgerd bases adopt`, a catalog built from
    /// the files, a restored copy), whose triggers and views the server dropped before it wrote
    /// anything ([`store::drop_triggers_and_views`]). Its tables are compared first: a table with
    /// another declaration (a generated column, a default or a check of its own) is not a table of
    /// the program, and the database is rejected. The tables are found by the migrations the
    /// database names, so all migrations of this build must be there, and in the end the whole
    /// schema is compared with the declarations.
    fn restore_schema(&self, conn: &Connection) -> Result<()> {
        self.refuse_newer(conn)?;
        let missing = store::pending_migrations(conn, &self.migrations)?;
        if !missing.is_empty() {
            tracing::warn!(
                // saturate: an in-memory database has no file, so the journal names none
                base = conn.path().unwrap_or_default(),
                "база цієї версії не має позначок своїх змін схеми, базу не відкрито: {}",
                missing.join(", ")
            );
            return Err(store::Error::AlteredSchema.into());
        }
        self.refuse_altered_tables(conn)?;
        let set = crate::platform::storage::guards::set(conn, &self.declared_tables())?;
        self.restore_indexes(conn)?;
        self.refuse_altered(conn)?;
        tracing::info!(
            // saturate: an in-memory database has no file, so the journal names none
            base = conn.path().unwrap_or_default(),
            "захисні тригери бази, прийнятої з файлу, поставлено: {set}"
        );
        Ok(())
    }

    /// Whether the database is current for this build: the revision it stores equals this build's
    /// revision ([`App::revision`]). This takes one statement and reads nothing else. Otherwise the
    /// rejections are checked first ([`App::refuse_newer`]: an older format epoch, a migration this
    /// build does not know, a newer release) and the answer is `false`, so opening takes the full
    /// path. Read-only; used by the opening policy that does not upgrade databases itself and by
    /// the command that upgrades them.
    ///
    /// A database at this revision is also not current while the pack store has a set of reference
    /// data newer than the database (a small read of `pri_core_reference_sets`). Opening applies
    /// the set without rebuilding derived data: a new pack is not a new program.
    pub fn is_current(&self, conn: &Connection) -> Result<bool> {
        Ok(match self.opening(conn)? {
            Opening::Current | Opening::Unguarded => true,
            Opening::NotCurrent => false,
        })
    }

    /// What the opening of the database has to do ([`App::is_current`] gives the rules).
    fn opening(&self, conn: &Connection) -> Result<Opening> {
        // A current database takes one statement, which reads the revision and the reference data
        // sets.
        if let Some(meta) = crate::platform::base_meta::revision_release_and_sets(conn)?
            && meta.revision.as_deref() == Some(self.revision.as_str())
        {
            if !meta.plain {
                store::check_catalog(conn)?;
            }
            return Ok(
                if !crate::platform::reference::apply::pending_of(self, &meta.sets).is_empty() {
                    Opening::NotCurrent
                } else if meta.guarded {
                    Opening::Current
                } else {
                    Opening::Unguarded
                },
            );
        }
        self.refuse_newer(conn)?;
        Ok(Opening::NotCurrent)
    }

    /// Codes of the store's reference data sets that are newer than the database
    /// (`platform::reference::apply::pending`).
    pub fn pending_reference_sets(&self, conn: &Connection) -> Result<Vec<&'static str>> {
        crate::platform::reference::apply::pending(self, conn)
    }

    /// [`App::init`] for a database at this revision with pending reference data sets: applies them
    /// in one «Оновлено дані бази» operation and rebuilds nothing else.
    fn apply_reference_locked(&self, conn: &mut Connection) -> Result<()> {
        let folds = crate::platform::ledger::folds::Savepoint::opening(conn)?;
        let tx = conn.savepoint()?;
        {
            let mut ctx = WriteCtx::new(self, &tx);
            ctx.begin_op(crate::audit::OpScope {
                method: "migrate".into(),
                kind: crate::audit::AuditKind::Base,
                title: Some("Оновлено дані бази".into()),
                params: "{}".into(),
                description: "Оновлено дані бази".into(),
                request_id: None,
            });
            let report = crate::platform::reference::apply::apply_pending(&mut ctx, None)?;
            self.seed_from_new_sets(&mut ctx, &report)?;
            ctx.check_invariants()?;
            if !report.sets.is_empty() {
                ctx.finish_audit()?;
            }
        }
        folds.kept(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// Reruns the seeders that read a set which `report` brought to the database for the first time
    /// ([`Seeder::reads_sets`]): they ran once, when the database was made without the pack. Only
    /// those the database has already run are rerun, since opening the database runs the others
    /// itself. A set the database already had is not a reason to rerun, so whatever the user has
    /// since done to the seeded cards is kept.
    pub(crate) fn seed_from_new_sets(
        &self,
        ctx: &mut WriteCtx<'_>,
        report: &crate::platform::reference::ApplyReport,
    ) -> Result<()> {
        let new: Vec<&str> = report
            .sets
            .iter()
            .filter(|s| s.from.is_none())
            .map(|s| s.code.as_str())
            .collect();
        for seeder in &self.seeders {
            if !seeder.reads_sets.iter().any(|s| new.contains(s)) {
                continue;
            }
            let done: bool = ctx
                .conn()
                .prepare_cached("SELECT EXISTS(SELECT 1 FROM sys_core_seeders WHERE name = ?1)")?
                .query_row([&seeder.key], |r| r.get(0))?;
            if done {
                (seeder.run)(ctx).map_err(|e| {
                    Error::internal(format!(
                        "заповнення «{}» з довідкових даних завершилося помилкою: {e}",
                        seeder.name
                    ))
                })?;
            }
        }
        Ok(())
    }

    /// Rejects, before anything is written, a database that this build must not upgrade: one of an
    /// older format epoch (`store::Error::OldFormat`, which gets «створіть нову базу») or of a
    /// newer one, one with a migration this build does not know (`store::Error::NewerSchema`), one
    /// brought up to date by a newer release (`store::Error::NewerRelease`: an older build never
    /// runs its older norm revision over a newer one or rewrites its guards; the way back is the
    /// `before-upgrade` copy), or one made by an earlier test build of this epoch (its tables do
    /// not match its migrations in this build, [`App::schema_drift`]:
    /// `store::Error::EarlierTestBuild`).
    ///
    /// Migrations of an over-ledger module that the database saw and this build lacks are not a
    /// newer schema ([`crate::platform::modules_seen`]): the database opens, and they are kept as
    /// they are.
    pub fn refuse_newer(&self, conn: &Connection) -> Result<()> {
        self.refuse_newer_keeping(conn).map(|_| ())
    }

    /// [`App::refuse_newer`], answering the applied migrations it keeps (those of a module over
    /// the books absent from this build).
    fn refuse_newer_keeping(&self, conn: &Connection) -> Result<Vec<String>> {
        // Check the epoch first: an older database has migrations this build does not know, and it
        // should get «створіть нову базу», not «створено новішою версією».
        store::check_format(conn)?;
        store::check_catalog(conn)?;
        let opening = crate::platform::modules_seen::opening(conn, self)?;
        if !opening.newer.is_empty() {
            return Err(store::Error::NewerSchema {
                unknown: opening.newer,
            }
            .into());
        }
        if let Some((_, Some(release))) = crate::platform::base_meta::revision_and_release(conn)?
            && crate::platform::base_meta::release_is_newer(&release, Self::release())?
        {
            return Err(store::Error::NewerRelease {
                base: release,
                build: Self::release().to_string(),
            }
            .into());
        }
        // A database from an earlier test build of this epoch (the tables from its migrations
        // differ from this build's) is not upgraded.
        if let Some(difference) = self.schema_drift(conn)? {
            tracing::warn!(
                // saturate: an in-memory database has no file, so the journal names none
                base = conn.path().unwrap_or_default(),
                "таблиці бази не збігаються з таблицями її міграцій у цій версії (база попередньої тестової збірки епохи {}), базу не відкрито:\n{difference}",
                store::FORMAT_EPOCH
            );
            return Err(store::Error::EarlierTestBuild.into());
        }
        Ok(opening.kept)
    }

    /// Over-ledger modules that the database saw and this build lacks: their data is read-only,
    /// «модуль … не підключено» (`system.info.get` → `absentModules`).
    pub fn absent_modules(
        &self,
        conn: &Connection,
    ) -> Result<Vec<crate::platform::modules_seen::AbsentModule>> {
        crate::platform::modules_seen::absent(conn, self)
    }

    /// Whether the build has the module `code`.
    pub fn has_module(&self, code: &str) -> bool {
        self.manifests.iter().any(|m| m.code == code)
    }

    /// The version of module `code` in this build, recorded as the author of a write
    /// ([`crate::platform::ledger::writer::author`]): the version its manifest declares, otherwise
    /// the build version ([`App::release`], shared by the workspace modules). `None` if the build
    /// has no such module.
    pub fn module_version(&self, code: &str) -> Option<&str> {
        self.manifests
            .iter()
            .find(|m| m.code == code)
            .map(App::version_of)
    }

    /// The module's version from `manifest`: its own, otherwise the build version.
    pub(crate) fn version_of(manifest: &crate::platform::manifest::Manifest) -> &str {
        // saturate: a workspace module declares no version: its crate has the workspace version,
        // which is the build version
        manifest.version.as_deref().unwrap_or(App::release())
    }

    /// Keys ([`Seeder::key`]) of this build's seeders that have not run on the database, in order
    /// (all of them for a new database).
    pub fn pending_seeders(&self, conn: &Connection) -> Result<Vec<&str>> {
        if !store::table_exists(conn, store::table::tables::SEEDERS)? {
            return Ok(self.seeders.iter().map(|s| s.key.as_str()).collect());
        }
        let done: std::collections::HashSet<String> = conn
            .prepare_cached("SELECT name FROM sys_core_seeders")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(self
            .seeders
            .iter()
            .map(|s| s.key.as_str())
            .filter(|n| !done.contains(*n))
            .collect())
    }

    /// [`App::init`] under the write lock, in one transaction: the migrations, every derived table
    /// recreated, the seeders that have not run, the rebuild of every derived declaration, then
    /// this build's revision and release. The state is read again under the lock, so a second
    /// opening that waited for the first finds the database current and does nothing.
    fn init_locked(&self, conn: &mut Connection) -> Result<bool> {
        if self.is_current(conn)? {
            return Ok(false);
        }
        if let Some((Some(revision), _)) = crate::platform::base_meta::revision_and_release(conn)?
            && revision == self.revision
        {
            if !crate::platform::storage::guards::any(conn)? {
                self.restore_schema(conn)?;
            }
            // Only a set of reference data is pending.
            self.apply_reference_locked(conn)?;
            return Ok(false);
        }
        // Migrations of an over-ledger module this build lacks: kept, and nothing runs over its
        // tables.
        let kept = self.refuse_newer_keeping(conn)?;
        // A file taken in from outside: its triggers were dropped ([`App::restore_schema`]).
        let taken_in = !crate::platform::storage::guards::any(conn)?;
        // A database an earlier version took in may still have the triggers of its file: they go
        // before the first write.
        let declared = self.declared_tables();
        let dropped = crate::platform::storage::guards::drop_other(conn, &declared)?;
        if !dropped.extra.is_empty() {
            tracing::warn!(
                // saturate: an in-memory database has no file, so the journal names none
                base = conn.path().unwrap_or_default(),
                triggers = %dropped.extra.join(", "),
                "тригери, яких програма не оголошує, прибрано"
            );
        }
        // The platform and module migrations create and fill the schema. A module's migration runs
        // as that module and touches only its tables (D03 reads its DDL, and the module table guard
        // checks every statement). A migration that declares what it changes runs inside a frame:
        // the generated guard triggers of the `Touches::Schema` / `Touches::Inputs` tables are
        // removed around it and set again from the declarations (SQLite rewrites triggers on
        // `RENAME COLUMN`, refuses `DROP COLUMN` of a column a trigger names, and loses them when a
        // table is rebuilt). `store` rejects a migration that changed the DDL of a table it does
        // not name.
        let owners = Arc::clone(&self.table_owners);
        let scope =
            |conn: &Connection, m: &Migration, run: &mut dyn FnMut() -> rusqlite::Result<()>| {
                let mut framed = || match m.touches.schema() {
                    Some(tables) => {
                        crate::platform::storage::guards::around_ddl(conn, tables, |_| run())
                    }
                    None => run(),
                };
                match owners.migration_module(m.id) {
                    Some(module) => crate::platform::acting::as_module(module, &mut framed),
                    None => framed(),
                }
            };
        let applied = crate::platform::write_guard::platform_write(|| {
            store::migrate_in(conn, &self.migrations, &scope, &kept)
        })?;
        // Record this build's modules, so a database opened later by a build without one of them
        // knows that module's tier.
        crate::platform::modules_seen::record(conn, self)?;
        // A migration writes without going through the writers: the chart of accounts, which it may
        // have changed, gets a new version, and the process cache drops it.
        if !applied.is_empty() {
            crate::platform::base_meta::bump_chart_version(conn)?;
            if let Some(path) = conn.path().filter(|p| !p.is_empty()) {
                self.forget_chart(path);
            }
        }
        // The seeder tracking table is declared like any other table, so its DDL is generated.
        conn.execute_batch(&store::table::tables::SEEDERS.create_table(true))?;
        let mut ran = false;
        // A savepoint inside the transaction of the lock (or of an atomic `system.reset`).
        let folds = crate::platform::ledger::folds::Savepoint::opening(conn)?;
        let tx = conn.savepoint()?;
        let fresh: bool = tx
            .prepare_cached("SELECT NOT EXISTS(SELECT 1 FROM sys_core_seeders)")?
            .query_row([], |r| r.get(0))?;
        // The database is not current for this build: it is new, from another build (a program
        // update: the build is part of the revision), or its revision was forgotten by
        // `derived clear`. Every derived table is recreated from its declaration, and on a database
        // with data the counter floor is raised (every update rebuilds every derived declaration).
        // This happens before the seeders write ledger rows and save documents and cards, and
        // before the guards are set on the new tables.
        crate::platform::storage::tiers::recreate(self, &tx, !fresh)?;
        // The guard triggers of every declared table, generated from its mutability: set before the
        // seeders write, so a seeder passes the guards like any other write.
        crate::platform::storage::guards::set(&tx, &declared)?;
        // Creates the document search key indexes (form A), generated from module metadata, before
        // the seeders write, so every document has its keys.
        crate::platform::storage::key_indexes::set(&tx, self)?;
        if taken_in && !fresh {
            self.restore_indexes(&tx)?;
            self.refuse_altered(&tx)?;
        }
        {
            let mut ctx = WriteCtx::new(self, &tx);
            // The seeders of one opening form one change journal operation: «Створено базу» for a
            // new database, «Оновлено дані бази» when a newer version adds seeders.
            let title = if fresh {
                "Створено базу"
            } else {
                "Оновлено дані бази"
            };
            ctx.begin_op(crate::audit::OpScope {
                method: "migrate".into(),
                kind: crate::audit::AuditKind::Base,
                title: Some(title.into()),
                params: "{}".into(),
                description: title.into(),
                request_id: None,
            });
            // The sets of reference data of the store, before the seeders: a seeder that reads a
            // set finds it.
            let reference = crate::platform::reference::apply::apply_pending(&mut ctx, None)?;
            if !fresh {
                self.seed_from_new_sets(&mut ctx, &reference)?;
            }
            for seeder in &self.seeders {
                let done: bool = tx
                    .prepare_cached(
                        "SELECT EXISTS(SELECT 1 FROM sys_core_seeders WHERE name = ?1)",
                    )?
                    .query_row([&seeder.key], |r| r.get(0))?;
                if done {
                    continue;
                }
                (seeder.run)(&mut ctx).map_err(|e| {
                    Error::internal(format!(
                        "початкове заповнення «{}» завершилося помилкою: {e}",
                        seeder.name
                    ))
                })?;
                tx.execute(
                    "INSERT INTO sys_core_seeders(name) VALUES (?1)",
                    [&seeder.key],
                )?;
                ran = true;
            }
            // A seeder that writes movements keeps the rules of the books like any RPC call.
            ctx.check_invariants()?;
            // Every derived declaration is rebuilt from the ledger and the objects in this
            // transaction (no lazy rebuild later and no second way to read). On the server, opening
            // a database from another build is a queued job, and calls to that database wait for it
            // and get its progress (`server::upgrade`, 1009 `UPGRADING`).
            crate::platform::storage::tiers::build_opened(&mut ctx)?;
            if ran && !fresh {
                replay_seeded(&mut ctx)?;
            }
            if ran {
                ctx.audit_op_id()?;
                ctx.audit_entry(crate::audit::AuditEntry {
                    action: if fresh { "CREATE" } else { "MIGRATE" },
                    entity: crate::audit::AuditEntity::Base.into(),
                    entity_id: String::new(),
                    object_type: String::new(),
                    label: "База".into(),
                    org: None,
                    version: None,
                    details: serde_json::json!({"version": self.version}),
                })?;
            }
            if ran || !reference.sets.is_empty() {
                ctx.finish_audit()?;
            }
        }
        // The database is now current for this build: the next opening runs a single statement.
        crate::platform::base_meta::set_revision(&tx, &self.revision, Self::release())?;
        folds.kept(&tx)?;
        tx.commit()?;
        Ok(ran)
    }

    /// Opens (creating if needed) a database file, prepares the connection and initializes it.
    pub fn open(&self, path: impl AsRef<Path>) -> Result<Connection> {
        let mut conn = store::open(path)?;
        self.prepare_connection(&mut conn)?;
        self.init(&mut conn)?;
        Ok(conn)
    }

    /// Opens an initialized in-memory database.
    pub fn open_in_memory(&self) -> Result<Connection> {
        let mut conn = store::open_in_memory()?;
        self.prepare_connection(&mut conn)?;
        self.init(&mut conn)?;
        Ok(conn)
    }

    /// Drops all data and re-creates the schema and seed data (used by `system.reset`).
    /// Atomic: when re-initialization fails the database keeps its previous content.
    pub fn reset(&self, conn: &mut Connection) -> Result<()> {
        self.reset_then(conn, |_, _| Ok(()))
    }

    /// [`App::reset`] followed by `then` (e.g. the demo data) in the same savepoint: either
    /// everything succeeds, or the database is left exactly as it was.
    ///
    /// The database users survive the reset (same ids, names and password hashes); `then` receives
    /// the head of the previous journal (`{id, hash}` or `null`) for the first operation of the new
    /// one.
    pub(crate) fn reset_then<T>(
        &self,
        conn: &mut Connection,
        then: impl FnOnce(&mut Connection, Value) -> Result<T>,
    ) -> Result<T> {
        crate::platform::acting::refuse_in_module_code("App::reset")?;
        let users = crate::users::export_users(conn)?;
        // The database's roles and its users' roles survive the reset along with the users.
        let access = crate::platform::access::store::export(conn)?;
        let head = crate::audit::chain::head(conn)?;
        // Dropping referenced tables needs foreign keys off, and the pragma is a no-op inside a
        // transaction: switch it before the savepoint, verify integrity explicitly at the end.
        store::set_foreign_keys(conn, false)?;
        let folds = crate::platform::ledger::folds::Savepoint::opening(conn)?;
        conn.execute_batch("SAVEPOINT ledger_reset;")?;
        let result = self
            .rebuild(conn)
            .and_then(|()| crate::users::import_users(conn, &users))
            .and_then(|()| crate::platform::access::store::import(conn, &access))
            .and_then(|()| then(conn, head))
            .and_then(|v| {
                let violations = store::foreign_key_violations(conn)?;
                if violations > 0 {
                    return Err(Error::internal(format!(
                        "після перестворення бази порушено цілісність посилань ({violations})"
                    )));
                }
                Ok(v)
            });
        let result = match result {
            Ok(v) => folds.kept(conn).map(|()| v),
            Err(e) => {
                drop(folds);
                Err(e)
            }
        };
        let finish = match &result {
            Ok(_) => conn.execute_batch("RELEASE ledger_reset;"),
            Err(_) => conn.execute_batch("ROLLBACK TO ledger_reset; RELEASE ledger_reset;"),
        };
        let restore = store::set_foreign_keys(conn, true);
        let value = result?;
        finish?;
        restore?;
        Ok(value)
    }

    fn rebuild(&self, conn: &mut Connection) -> Result<()> {
        // Dropping a table deletes its rows: SQLite authorizes `DROP TABLE` as a `DELETE`.
        crate::platform::write_guard::platform_write(|| store::drop_objects(conn))?;
        self.init(conn)?;
        Ok(())
    }
}

/// The recalculation that the records written by the new seeders of an update ask for (the start of
/// a changed rule, `accounting::rule_start`): the calculators replay the keys of the open days,
/// now that the derived data are built. It runs under a savepoint: a database whose books the new
/// rules cannot recalculate still opens, with its rows as they were, and «Перевірка цілісності»
/// names the calculator (`<calculator>.incremental_equals_full`).
fn replay_seeded(ctx: &mut WriteCtx<'_>) -> Result<()> {
    let replayed = ctx.try_savepoint(|ctx| {
        ctx.run_calculators()?;
        ctx.check_invariants()
    })?;
    if let Err(e) = replayed {
        tracing::error!(
            error = %e,
            "відкриті місяці не перераховано за зміненими правилами програми; проводки лишились як були"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meta::{CatalogTypeMeta, DocumentTypeMeta};
    use crate::testing::FnDocument;

    struct M;
    impl Module for M {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("m", "m")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            assert_eq!(app.app().current_module(), "m");
            app.catalog(CatalogTypeMeta::of("m_item", "Е", "Е").org_scoped());
            app.document(FnDocument::new(
                DocumentTypeMeta::new("m_doc", "Д", "Д", "").based_on(&["missing_type"]),
                |_, _| Ok(crate::document::MovementSet::new()),
            ));
        }
    }

    #[test]
    fn builder_reports_configuration_errors() {
        let err = match AppBuilder::new().module(M).build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("basedOn type `missing_type` is not registered"),
            "{err}"
        );
    }

    #[test]
    fn a_currency_amount_of_a_register_names_its_currency_dimension() {
        let mut app = AppBuilder::new();
        app.core().register(
            RegisterDef::balance("money", "Гроші")
                .dim("currency", "Валюта", None)
                .resource("amount", "Сума, грн", ResourceKind::Amount)
                .resource("curAmount", "Сума у валюті", ResourceKind::Amount)
                .currency_of("valuta")
                .resource("qty", "Кількість", ResourceKind::Qty)
                .currency_of("currency"),
        );
        let err = match app.build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains(
                "register `money`: `curAmount` has `currencyOf` unknown dimension `valuta`"
            ),
            "{err}"
        );
        assert!(
            err.contains("register `money`: `currencyOf` on `qty` that is not an amount"),
            "{err}"
        );
    }

    /// A test calculator that declares its order and writes.
    struct Calc {
        code: &'static str,
        after: &'static [&'static str],
        writes: crate::calc::Writes,
    }

    impl Calculator for Calc {
        fn code(&self) -> &str {
            self.code
        }
        fn watches(&self) -> &[&str] {
            &["stock"]
        }
        fn after(&self) -> &[&'static str] {
            self.after
        }
        fn writes(&self) -> crate::calc::Writes {
            self.writes
        }
        fn recalc(
            &self,
            _: &mut crate::DerivedTx<'_, '_>,
            _: &kernel::Id,
            _: &[crate::calc::DimKey],
            _: kernel::Moment,
        ) -> Result<()> {
            Ok(())
        }
    }

    struct CalcModule(&'static str, &'static [Calc]);

    impl Module for CalcModule {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            for c in self.1 {
                app.calculator(Calc { ..*c });
            }
        }
    }

    const COSTING: Calc = Calc {
        code: "inventory.costing",
        after: &[],
        writes: crate::calc::Writes {
            registers: &["stock"],
            accounts: &[],
            request_accounts: true,
            reposts: false,
        },
    };
    const MARKUP: Calc = Calc {
        code: "retail.markup",
        after: &["inventory.costing"],
        writes: crate::calc::Writes::NOTHING,
    };

    fn build_error(b: AppBuilder) -> String {
        match b.build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        }
    }

    #[test]
    fn build_orders_the_calculators_by_their_declarations_not_by_the_modules() {
        let app = AppBuilder::new()
            .platform(crate::EngineModule)
            .module(CalcModule("inventory", &[COSTING]))
            .module(CalcModule("retail", &[MARKUP]))
            .build()
            .expect("consistent order");
        // The core's calculators (`settlement_split`, `fx_money`, `fx_settlement`, the last after
        // `settlement_split` per its `Calculator::after`) come first, then the modules in order;
        // the core's share of transport costs (`stock.transport_costs`) runs after the costing it
        // reads (`after_if_registered`).
        let codes: Vec<&str> = app.calculators().iter().map(|c| c.code()).collect();
        assert_eq!(
            codes,
            [
                "settlement_split",
                "fx_money",
                "fx_settlement",
                "inventory.costing",
                "stock.transport_costs",
                "retail.markup"
            ]
        );
        // The modules in the other order: the run order is the same (D12), and each calculator
        // keeps its module.
        let app = AppBuilder::new()
            .platform(crate::EngineModule)
            .module(CalcModule("retail", &[MARKUP]))
            .module(CalcModule("inventory", &[COSTING]))
            .build()
            .expect("the calculators are sorted");
        let codes: Vec<(&str, &str)> = app
            .calculators()
            .iter()
            .zip(&app.calculator_modules)
            .map(|(c, m)| (c.code(), m.as_str()))
            .collect();
        assert_eq!(
            codes,
            [
                ("settlement_split", "engine"),
                ("fx_money", "engine"),
                // `fx_settlement` after `settlement_split` (its `Calculator::after`)
                ("fx_settlement", "engine"),
                ("inventory.costing", "inventory"),
                ("stock.transport_costs", "engine"),
                ("retail.markup", "retail")
            ]
        );
        // A required predecessor that is not registered.
        let err = build_error(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(CalcModule("retail", &[MARKUP])),
        );
        assert!(
            err.contains("попередник «inventory.costing» (Calculator::after) не існує"),
            "{err}"
        );
        // Declared writes to an unknown register.
        const WRONG: Calc = Calc {
            code: "wrong",
            after: &[],
            writes: crate::calc::Writes {
                registers: &["no_such_register"],
                ..crate::calc::Writes::NOTHING
            },
        };
        let err = build_error(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(CalcModule("m", &[WRONG])),
        );
        assert!(
            err.contains(
                "D05 [m] калькулятор «wrong»: регістр запису «no_such_register» (Writes) не існує"
            ),
            "{err}"
        );
    }

    /// A module with its own register and a calculator.
    struct RegModule(&'static str, &'static str, &'static [Calc]);

    impl Module for RegModule {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.register(
                RegisterDef::balance(self.1, "Свій регістр")
                    .dim("item", "Предмет", None)
                    .resource("amount", "Сума", ResourceKind::Amount),
            );
            for c in self.2 {
                app.calculator(Calc { ..*c });
            }
        }
    }

    /// A calculator declares in `Writes` only the registers of its module and of the core, and
    /// `Writes::reposts` is reserved for the core. Without this check both builds would pass: the
    /// `retail` calculator would write rows from its source into the `fop` register, and the one
    /// declaring `reposts` would silently get nothing.
    #[test]
    fn a_calculator_writes_only_its_own_and_the_core_registers() {
        const INTO_FOREIGN: Calc = Calc {
            code: "retail.into_foreign",
            after: &[],
            writes: crate::calc::Writes {
                registers: &["fop.own"],
                ..crate::calc::Writes::NOTHING
            },
        };
        const INTO_OWN: Calc = Calc {
            code: "retail.into_own",
            after: &[],
            writes: crate::calc::Writes {
                registers: &["retail.own"],
                ..crate::calc::Writes::NOTHING
            },
        };
        const REPOSTS: Calc = Calc {
            code: "retail.reposting",
            after: &[],
            writes: crate::calc::Writes {
                reposts: true,
                ..crate::calc::Writes::NOTHING
            },
        };
        // Its own register and a register of the core (`stock` of COSTING): fine.
        AppBuilder::new()
            .platform(crate::EngineModule)
            .module(RegModule("fop", "fop.own", &[]))
            .module(RegModule("retail", "retail.own", &[INTO_OWN]))
            .module(CalcModule("inventory", &[COSTING]))
            .build()
            .expect("own and core registers");
        let err = build_error(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(RegModule("fop", "fop.own", &[]))
                .module(RegModule("retail", "retail.own", &[INTO_FOREIGN, REPOSTS])),
        );
        assert!(
            err.contains(
                "D06 [retail] калькулятор «retail.into_foreign» оголошує запис регістру «fop.own» \
                 модуля «fop» (Writes): калькулятор пише лише регістри свого модуля і ядра"
            ),
            "{err}"
        );
        assert!(
            err.contains(
                "D06 [retail] калькулятор «retail.reposting» оголошує Writes::reposts: переписувати \
                 власне проведення документа може лише ядро"
            ),
            "{err}"
        );
    }

    /// A module with registers of the dimension `order`: `(register, label of the dimension)`.
    struct DimModule(&'static str, &'static [(&'static str, &'static str)]);

    impl Module for DimModule {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            for (code, label) in self.1 {
                app.register(
                    RegisterDef::balance(code, code)
                        .dim("order", label, None)
                        .resource("amount", "Сума", ResourceKind::Amount),
                );
            }
        }
    }

    /// D12: a dimension name in the `register_report` enum does not take the label of the module
    /// registered first; the module with more registers wins.
    #[test]
    fn the_label_of_a_shared_dimension_does_not_depend_on_the_order_of_the_modules() {
        static PRODUCTION: DimModule = DimModule(
            "production",
            &[
                ("prod_a", "Виробниче замовлення"),
                ("prod_b", "Виробниче замовлення"),
            ],
        );
        static ONE: DimModule = DimModule("production", &[("prod_a", "Виробниче замовлення")]);
        static PAYROLL: DimModule = DimModule("payroll", &[("deductions", "Документ утримання")]);
        let label = |modules: &[&'static DimModule]| {
            let mut b = AppBuilder::new().platform(crate::EngineModule);
            for m in modules {
                b.add_module(*m);
            }
            let app = b.build().expect("builds");
            let meta = app
                .report_meta("register_report")
                .expect("the core's report");
            let group = meta
                .params
                .iter()
                .find(|p| p.name == "group1")
                .expect("group1");
            group
                .enum_values
                .as_ref()
                .expect("dims")
                .iter()
                .find(|e| e.value == "order")
                .expect("order")
                .label
                .clone()
        };
        // Two registers with «Виробниче замовлення», one with «Документ утримання»: by the count.
        assert_eq!(label(&[&PRODUCTION, &PAYROLL]), "Виробниче замовлення");
        assert_eq!(label(&[&PAYROLL, &PRODUCTION]), "Виробниче замовлення");
        // One each: the first module by its code («payroll» < «production»), in either order.
        assert_eq!(label(&[&ONE, &PAYROLL]), "Документ утримання");
        assert_eq!(label(&[&PAYROLL, &ONE]), "Документ утримання");
    }

    struct Step(&'static str, u32, &'static [&'static str]);

    impl ClosingStep for Step {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            self.0
        }
        fn label(&self) -> &str {
            self.0
        }
        fn order(&self) -> u32 {
            self.1
        }
        fn scope(&self) -> crate::platform::closing::StepScope {
            crate::platform::closing::StepScope::EveryMonth
        }
        fn run(
            &self,
            _: &mut crate::platform::closing::StepCtx<'_, '_>,
            _: &kernel::Id,
            _: kernel::Period,
        ) -> Result<crate::platform::closing::StepOutcome> {
            Ok(crate::platform::closing::StepOutcome::skipped())
        }
        fn posts_to(&self) -> &[&str] {
            self.2
        }
    }

    /// A module `0` with the closing step `1` (`<module>.<name>`, epoch 8) of order `2`.
    struct StepModule(&'static str, &'static str, u32, &'static [&'static str]);

    impl Module for StepModule {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new(self.0, self.0)
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.closing_step(Step(self.1, self.2, self.3));
        }
    }

    #[test]
    fn build_refuses_closing_steps_with_one_order_or_against_the_order_rules() {
        let app = AppBuilder::new()
            .module(StepModule("cash", "cash.step", 5, &[]))
            .module(StepModule("closing", "closing.step", 6, &[]))
            .build()
            .expect("unique orders");
        assert_eq!(app.closing_steps().len(), 2);
        let err = build_error(
            AppBuilder::new()
                .module(StepModule("cash", "cash.step", 5, &[]))
                .module(StepModule("closing", "closing.step", 5, &[])),
        );
        assert!(
            err.contains(
                "closing steps `cash.step` (module `cash`), `closing.step` (module `closing`) \
                 have the same order 5"
            ),
            "{err}"
        );
        // A step posting to 949 after the closing of 7x/9x (step 70): the order rule of the
        // accounting core.
        let err = build_error(
            AppBuilder::new()
                .platform(crate::EngineModule)
                .module(StepModule("late", "late.step", 82, &["949"])),
        );
        assert!(
            err.contains(
                "closing step order (CONS-1): крок «late.step» (order 82) проводить рахунок 949"
            ),
            "{err}"
        );
    }

    #[test]
    fn document_commands_must_name_registered_methods_and_header_fields() {
        use crate::meta::{DocumentCommand, FieldMeta};
        let doc = |cmd: DocumentCommand| {
            FnDocument::new(
                DocumentTypeMeta::new("c_doc", "Д", "Д", "")
                    .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
                    .command(cmd),
                |_, _| Ok(crate::document::MovementSet::new()),
            )
        };
        let mut b = AppBuilder::new();
        b.core().document(doc(
            DocumentCommand::new("c.fill", "Заповнити").needs(&["warehouse", "nope"])
        ));
        let err = match b.build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("document `c_doc`: command method `c.fill` is not registered"),
            "{err}"
        );
        assert!(
            err.contains("command `c.fill` needs unknown header field `nope`"),
            "{err}"
        );
        assert!(!err.contains("`warehouse`"), "{err}");

        let mut b = AppBuilder::new();
        b.core().rpc(
            "c.fill",
            "Заповнити",
            crate::usecase::Access::Public,
            |_, _| Ok(Value::Null),
        );
        b.core().document(doc(
            DocumentCommand::new("c.fill", "Заповнити").needs(&["warehouse"])
        ));
        let app = b.build().unwrap();
        let meta = app.document_meta("c_doc").unwrap();
        assert_eq!(meta.commands[0].method, "c.fill");
        assert_eq!(meta.commands[0].needs, vec!["warehouse".to_string()]);
    }

    #[test]
    fn a_command_the_form_runs_by_itself_names_header_fields_and_does_not_write() {
        use crate::meta::{DocumentCommand, FieldMeta};
        let mut b = AppBuilder::new();
        b.core().rpc(
            "c.fill",
            "Заповнити",
            crate::usecase::Access::Public,
            |_, _| Ok(Value::Null),
        );
        b.core().document(FnDocument::new(
            DocumentTypeMeta::new("c_doc", "Д", "Д", "")
                .field(FieldMeta::reference("warehouse", "Склад", "warehouse"))
                .command(DocumentCommand::new("c.fill", "Заповнити").on_change(&[
                    "date",
                    "warehouse",
                    "nope",
                ])),
            |_, _| Ok(crate::document::MovementSet::new()),
        ));
        let err = match b.build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("must fail"),
        };
        assert!(
            err.contains("command `c.fill` runs on a change of unknown header field `nope`"),
            "{err}"
        );
        assert!(!err.contains("field `date`"), "{err}");
        assert!(!err.contains("field `warehouse`"), "{err}");
        // A raw method may write: the form never runs such a one by itself.
        assert!(
            err.contains("command `c.fill` the form runs by itself (onNew, onChange) writes"),
            "{err}"
        );
    }

    #[test]
    fn org_scoped_catalogs_get_an_org_field_and_module_defaults() {
        struct Ok1;
        impl Module for Ok1 {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("ok1", "Модуль")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                let mut app = m.app().core();
                app.catalog(CatalogTypeMeta::of("ok_item", "Е", "Е").org_scoped());
                app.rpc(
                    "ok1.ping",
                    "Пінг",
                    crate::usecase::Access::Public,
                    |_, _| Ok(Value::Null),
                );
                app.rpc(
                    "ok1.ping",
                    "Двічі",
                    crate::usecase::Access::Public,
                    |_, _| Ok(Value::Null),
                );
            }
        }
        let err = match AppBuilder::new().module(Ok1).build() {
            Err(e) => e.to_string(),
            Ok(_) => panic!("duplicate rpc must fail"),
        };
        assert!(err.contains("D02 [ok1] метод «ok1.ping» оголошено двічі: модулями «ok1» і «ok1»"));
        let mut b = AppBuilder::new();
        b.core()
            .catalog(CatalogTypeMeta::of("x", "Х", "Х").org_scoped());
        let app = b.build().unwrap();
        let meta = app.catalog_meta("x").unwrap();
        assert_eq!(meta.fields[0].name, "org");
        assert!(meta.fields[0].required);
        assert!(app.catalog_type("nope").is_err());
        assert!(app.document_type("nope").is_err());
        assert!(app.report("nope").is_err());
    }

    #[test]
    fn fixed_today() {
        let d = NaiveDate::from_ymd_opt(2026, 1, 2).unwrap();
        let app = AppBuilder::new().today(d).version("9.9").build().unwrap();
        assert_eq!(app.today(), d);
        assert_eq!(app.version(), "9.9");
    }
}
