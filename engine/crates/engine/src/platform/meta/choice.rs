//! Choice parameters and field links (1C «параметри вибору» / «зв'язки параметрів вибору»).
//!
//! One resolver serves three consumers:
//! * picker lists: [`list_conds`] turns the conditions of a field into a [`ListConds`] for
//!   `catalog.list` / `doc.list` / `meta.accounts`;
//! * field links: [`apply_links_document`] (`doc.recalculate {changed}`, `doc.new`) and [`links`]
//!   (`choice.links.calculate`) clear a dependent field that no longer satisfies its strict
//!   conditions, and fill a blank one from `fillFrom` or with the only candidate (`autoFill`);
//! * save-time checks: [`validate_document`], [`validate_catalog_item`],
//!   [`validate_report_params`]; strict violations are errors when posting and warnings in a draft.
//!
//! Implicit rules I1–I6 are added to the metadata by `App::build` ([`add_implicit_rules`]);
//! [`choice_errors`] checks the declarations. The client never evaluates conditions itself.

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use chrono::NaiveDate;
use indexmap::IndexMap;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use kernel::Period;

use crate::app::App;
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::{DocFilter, DocStatus, Document};
use crate::error::{Error, FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::{
    CatalogTypeMeta, ChoiceContextKey, ChoiceParam, ChoiceSource, FieldKind, FieldMeta, RefKind,
    TableMeta,
};
use crate::platform::analytics::resolve::TypeFacts;
use crate::platform::ledger::accounts::Chart;

/// Form of a choice request: `"document:<type>"`, `"catalog:<type>"`, `"report:<code>"`,
/// `"policy:<module>"` (the module's section of the accounting policy, `meta.policyOptions`),
/// `"register:<code>"` (a record of an information register entered by hand: its dimensions and
/// values, `meta.infoRegisters`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChoiceForm {
    Document(String),
    Catalog(String),
    Report(String),
    Policy(String),
    Register(String),
}

impl ChoiceForm {
    /// Parses `"document:<type>"` / `"catalog:<type>"` / `"report:<code>"`.
    pub fn parse(s: &str) -> Option<Self> {
        let (kind, code) = s.split_once(':')?;
        if code.is_empty() {
            return None;
        }
        match kind {
            "document" => Some(ChoiceForm::Document(code.to_string())),
            "catalog" => Some(ChoiceForm::Catalog(code.to_string())),
            "report" => Some(ChoiceForm::Report(code.to_string())),
            "policy" => Some(ChoiceForm::Policy(code.to_string())),
            "register" => Some(ChoiceForm::Register(code.to_string())),
            _ => None,
        }
    }

    /// `"document:<type>"` etc.
    pub fn code(&self) -> String {
        match self {
            ChoiceForm::Document(c) => format!("document:{c}"),
            ChoiceForm::Catalog(c) => format!("catalog:{c}"),
            ChoiceForm::Report(c) => format!("report:{c}"),
            ChoiceForm::Policy(m) => format!("policy:{m}"),
            ChoiceForm::Register(c) => format!("register:{c}"),
        }
    }
}

/// Context of one choice request: which field of which form, with the form's current values.
#[derive(Debug, Clone, PartialEq)]
pub struct ChoiceRequest {
    pub form: ChoiceForm,
    pub field: String,
    pub table: Option<String>,
    pub org: Option<Id>,
    pub date: Option<NaiveDate>,
    /// Header (documents), `data` (catalog items) or params (reports).
    pub values: Map<String, Value>,
    /// The current row when the field is in a table part.
    pub row: Option<Map<String, Value>>,
}

/// The form a choice is made for: the `choice` param of `doc.list`, `catalog.list`, `catalog.new`
/// and `meta.accounts`. This type is the single source: it is the schema of the param, the input is
/// checked by it, and [`ChoiceRequest::from_json`] reads it.
#[derive(Debug, Clone, PartialEq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
#[schemars(
    title = "Звідки вибір",
    description = "Форма й поле, для якого вибирають значення: список фільтрується за залежними полями форми (договір — за контрагентом і організацією)"
)]
pub struct ChoiceContext {
    /// Форма: document:<вид документа>, catalog:<вид довідника>, report:<код звіту>, policy:<модуль> або register:<код регістру>
    #[schemars(example = "document:trade.sales_invoice")]
    pub form: String,
    /// Поле форми, яке заповнюють
    pub field: String,
    /// Таблична частина, якщо поле — у рядку
    #[serde(default)]
    pub table: Option<String>,
    /// Організація форми
    #[serde(default)]
    pub org: Option<Id>,
    /// Дата форми
    #[serde(default)]
    #[schemars(with = "Option<crate::usecase::refs::Date>")]
    pub date: Option<NaiveDate>,
    /// Значення полів форми (шапки) за їхніми кодами
    #[serde(default)]
    pub values: Option<Map<String, Value>>,
    /// Значення полів рядка таблиці
    #[serde(default)]
    pub row: Option<Map<String, Value>>,
}

impl crate::usecase::ParsedObject for ChoiceContext {}

impl ChoiceRequest {
    /// Reads the `choice` input of an RPC as [`ChoiceContext`] (errors at `choice.*`, 1001), then
    /// checks what the type cannot express: the form is one of the five kinds, and the form and the
    /// field are not blank.
    pub fn from_json(v: &Value) -> Result<Self> {
        Self::from_context(crate::usecase::read_object::<ChoiceContext>(v, "choice")?)
    }

    /// Builds a choice request from its context.
    pub fn from_context(c: ChoiceContext) -> Result<Self> {
        let mut errors = Vec::new();
        let blank = |path: &str, errors: &mut Vec<FieldError>| {
            errors.push(FieldError::new(path, format!("Не заповнено поле «{path}»")));
        };
        let form = c.form.trim();
        let parsed = ChoiceForm::parse(form);
        if form.is_empty() {
            blank("choice.form", &mut errors);
        } else if parsed.is_none() {
            errors.push(FieldError::new(
                "choice.form",
                format!(
                    "Поле «choice.form»: «{form}» — очікується «document:<тип>», «catalog:<тип>», «report:<код>», «policy:<модуль>» або «register:<код>»"
                ),
            ));
        }
        let field = c.field.trim().to_string();
        if field.is_empty() {
            blank("choice.field", &mut errors);
        }
        let Some(form) = parsed else {
            return Err(Error::Validation { messages: errors });
        };
        Error::check(errors)?;
        Ok(ChoiceRequest {
            form,
            field,
            table: c
                .table
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty()),
            org: c.org,
            date: c.date,
            // saturate: an optional parameter: no values means none
            values: c.values.unwrap_or_default(),
            row: c.row,
        })
    }
}

/// A condition applied to a list, shown as a chip above the picker.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ChoiceApplied {
    /// `param` of the condition (`counterparty`, `$org`, `@employedOn`).
    pub param: String,
    /// «Контрагент», «Організація», «Працює на дату».
    pub label: String,
    /// Display text of the expected value(s): «ТОВ «Офіс-Центр»», «З постачальником або Інший».
    pub value: String,
    pub strict: bool,
    /// «не» condition (`not`).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub negate: bool,
}

/// Resolved conditions for a list (`catalog.list`, `doc.list`, `meta.accounts`).
///
/// Catalog targets: `org` → `org_id`, `data_in` / `data_not_in` → `json_extract(data, '$.f')`,
/// `ids` / `ids_not` → `id`, `is_group` → `is_group`. Document targets: `org`, `data_in` /
/// `data_not_in` over header fields, `ids`, `status`, `date_to`. A field missing in the stored
/// object compares as its `data_defaults` value (metadata default) when one is given.
#[derive(Debug, Clone, Default, PartialEq)]
// Independent conditions of a choice list (three of them tri-state), each from its own parameter.
pub struct ListConds {
    pub org: Option<Id>,
    pub data_in: IndexMap<String, Vec<Value>>,
    pub data_not_in: IndexMap<String, Vec<Value>>,
    /// Defaults of the target fields named in `data_in` / `data_not_in`
    /// (`COALESCE(json_extract(..), default)`).
    pub data_defaults: IndexMap<String, Value>,
    pub ids: Option<HashSet<Id>>,
    pub ids_not: HashSet<Id>,
    pub is_group: Option<bool>,
    /// Documents.
    pub status: Option<DocStatus>,
    pub date_to: Option<NaiveDate>,
    /// Accounts.
    pub account_prefixes: Vec<String>,
    /// Accounts under these prefixes are not offered (`$account` with `not`).
    pub account_prefixes_not: Vec<String>,
    pub leaf_only: bool,
    pub account_quantitative: Option<bool>,
    pub account_currency: Option<bool>,
    /// Kinds allowed for the first subconto of the account.
    pub account_subconto1: Option<Vec<String>>,
    /// Chips: `{param, label, value, strict}`.
    pub applied: Vec<ChoiceApplied>,
    /// Soft conditions were dropped (`choiceAll`).
    pub relaxed: bool,
    /// No value can satisfy the strict conditions (an empty expected list): the list is empty.
    pub nothing: bool,
    /// The document type the field refers to (`customer_return.sale` → `trade.sales_invoice`):
    /// `doc.list {choice}` keeps only it, regardless of the `types` the client sends.
    pub doc_type: Option<String>,
    /// Catalog type the field refers to: `catalog.list {type, choice}` of another type is an
    /// error ([`ListConds::check_catalog_type`]).
    pub catalog_type: Option<String>,
    /// The type within the subtyped catalog the field refers to (the own list of an analytic type
    /// of R, `analytic_object` of `user.t1`): `catalog.list {choice}` keeps only its items.
    pub catalog_subtype: Option<String>,
}

/// One change of `choice.links.calculate`: the new value (`null` if cleared) and its display text.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ChoiceLinkChange")]
pub struct LinkChange {
    /// Path relative to `values` of the request: `counterparty`, `division`,
    /// `materials[1].item`.
    pub path: String,
    pub value: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub repr: Option<String>,
}

/// Result of [`links`] (`choice.links.calculate`); notice paths are relative to `values` too.
#[derive(Debug, Clone, Default, PartialEq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ChoiceLinksCalculate")]
pub struct LinksResult {
    pub changes: Vec<LinkChange>,
    /// The notices from the platform notice catalogue about the fields that the links cleared or
    /// filled («Поле «Договір» очищено: …»).
    pub notices: crate::notice::Notices,
    /// The states of the fields that the links control, for the values after the changes (the
    /// standard `name` of an employee is read-only while an individual is chosen). The client
    /// overlays them on the states it has, path by path. Absent if no state changed.
    #[serde(
        rename = "fieldStates",
        default,
        skip_serializing_if = "IndexMap::is_empty"
    )]
    pub field_states: crate::field_states::FieldStates,
}

/// Evaluator of a module predicate: the ids of the target that satisfy it for `(org, arg, date)`.
/// `date` is the date of the form (the document date, today for a catalog item, `date` / `to` /
/// `on` of report params), or `None` if the form has none. It computes the set of candidates for a
/// picker list (`choice.list`, F4) over the catalog or the documents of the target. The check of
/// one value of a form ([`HoldsFn`]) never reads it.
pub type PredicateFn = fn(&ReadCtx<'_>, &Id, &Value, Option<NaiveDate>) -> Result<HashSet<Id>>;

/// Whether every check of one value ([`HoldsFn`]) is compared with the set ([`PredicateFn`]); a
/// mismatch with `holds(id) ⇔ id ∈ eval(…)` is an error. On in the runner of the accounting
/// scenarios ([`verify_predicates`]), off in the server and in the budget measurements (computing
/// the set is the scan the check avoids).
static VERIFY_PREDICATES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Turns on or off, for the process ([`VERIFY_PREDICATES`]), the comparison of every single-value
/// check of a choice predicate with its set. The runner of the accounting scenarios turns it on.
pub fn verify_predicates(on: bool) {
    VERIFY_PREDICATES.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Whether one value `id` of the target satisfies a module predicate for `(org, arg, date)`. This
/// is the check of a filled field of a form (`doc.get`, `doc.save`, the validation of the choice),
/// a bounded read of that one value: the state of this card, the head of this document, its own
/// entries, a page with a limit. The type gives no scan: the set of all candidates is
/// [`PredicateFn`], for the picker only. Both are the same predicate: `holds(id)` ⇔ `id ∈ eval(…)`
/// (the property test of each module says so).
pub type HoldsFn = fn(&dyn crate::InteractiveReads, &ChoiceHolds<'_>) -> Result<bool>;

/// What [`HoldsFn`] judges: one value `id` of the target for the organization `org` of the form,
/// the argument `arg` of the predicate and the date `on` of the form. The fields are named rather
/// than five positional ones because the organization and the value are both ids and must not be
/// swapped (`raw-id-params`).
#[derive(Debug, Clone, Copy)]
pub struct ChoiceHolds<'a> {
    /// The organization of the form.
    pub org: &'a Id,
    /// The argument of the predicate (a date, a period, a list).
    pub arg: &'a Value,
    /// The form date.
    pub on: Option<NaiveDate>,
    /// The value judged.
    pub id: &'a Id,
}

/// A predicate contributed by a module (the point `ChoicePredicates`), used as `@<code>` in
/// [`crate::meta::ChoiceParam::param`].
#[derive(Clone, Copy)]
pub struct ChoicePredicate {
    /// `employedOn` (used as `@employedOn`).
    pub code: &'static str,
    /// Catalog (or document) type of the target: `employee`.
    pub target: &'static str,
    /// The label for the chip and the message («Працює на дату»).
    pub label: &'static str,
    /// The ids of the target that satisfy the predicate for `arg` (a date, a period, a list) on the
    /// date of the form: the candidates of a picker.
    pub eval: PredicateFn,
    /// Whether one value satisfies the predicate: the bounded check of a filled field.
    pub holds: HoldsFn,
}

impl std::fmt::Debug for ChoicePredicate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChoicePredicate")
            .field("code", &self.code)
            .field("target", &self.target)
            .field("label", &self.label)
            .finish()
    }
}

/// A choice predicate that the core names over one of its own catalogs and that one module provides
/// (`uses`): `@employedOn` over the card `employee` of the core, evaluated by the personnel records
/// of payroll (the handle `EMPLOYED_ON` of the card).
///
/// A module refers to the predicate through this handle, not by its code, so it does not name the
/// provider. The conditions of [`CorePredicate::by_context`] and [`CorePredicate::by_field`] are
/// the same in the metadata as `ChoiceParam::context("@<code>", …)`, but in a build without the
/// provider they are inactive instead of an error of `build`: the field is not filtered, like a
/// field that the `field_choice` of the provider does not reach. The provider registers it with
/// [`CorePredicate::provide`]; the code, the target and the label are the core's.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CorePredicate {
    /// `employedOn` (used as `@employedOn`).
    pub code: &'static str,
    /// The catalog of the core that the predicate selects from: `employee`.
    pub target: &'static str,
    /// The label for the chip and the message («Працює на дату»).
    pub label: &'static str,
}

impl CorePredicate {
    /// `@<code>`, the param of a condition.
    pub fn param(&self) -> String {
        format!("@{}", self.code)
    }

    /// The condition with the argument from the context of the form (the date, the month);
    /// inactive without the provider.
    pub fn by_context(&self, key: ChoiceContextKey) -> ChoiceParam {
        ChoiceParam::context(&self.param(), key).provider_optional()
    }

    /// The condition with the argument from the field `field` of the form; inactive without the
    /// provider.
    pub fn by_field(&self, field: impl AsRef<str>) -> ChoiceParam {
        ChoiceParam::field(&self.param(), field).provider_optional()
    }

    /// The predicate of the provider: the code, the target and the label of the core, the
    /// evaluation `eval` of the module (its contribution to the point `ChoicePredicates`).
    pub const fn provide(self, eval: PredicateFn, holds: HoldsFn) -> ChoicePredicate {
        ChoicePredicate {
            code: self.code,
            target: self.target,
            label: self.label,
            eval,
            holds,
        }
    }
}

// =============================================================================================
// Forms and scopes
// =============================================================================================

/// Fields of a form: header (document header, catalog `data`, report params) and tables.
#[derive(Clone, Copy)]
struct FormMeta<'a> {
    /// The code of the document type, catalog type or report (empty for a policy section and a
    /// register: they have no derived fields).
    code: &'a str,
    header: &'a [FieldMeta],
    tables: &'a [TableMeta],
    /// Catalog form of an `orgScoped` type: the organization is `data.org`.
    org_field: bool,
    kind: FormKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormKind {
    Document,
    Catalog,
    Report,
    Policy,
    Register,
}

fn form_meta<'a>(app: &'a App, form: &ChoiceForm) -> Result<FormMeta<'a>> {
    let unknown = |what: &str, code: &str| {
        Error::field(
            "choice.form",
            format!("Параметр «choice.form»: невідомий {what} «{code}»"),
        )
    };
    Ok(match form {
        ChoiceForm::Document(t) => {
            let m = app
                .document_meta(t)
                .ok_or_else(|| unknown("тип документа", t))?;
            FormMeta {
                code: &m.code,
                header: &m.fields,
                tables: &m.tables,
                org_field: false,
                kind: FormKind::Document,
            }
        }
        ChoiceForm::Catalog(t) => {
            let m = app
                .catalog_meta(t)
                .ok_or_else(|| unknown("тип довідника", t))?;
            FormMeta {
                code: &m.code,
                header: &m.fields,
                tables: &m.tables,
                org_field: m.org_scoped,
                kind: FormKind::Catalog,
            }
        }
        ChoiceForm::Report(c) => {
            let m = app.report_meta(c).ok_or_else(|| unknown("звіт", c))?;
            FormMeta {
                code: &m.code,
                header: &m.params,
                tables: &[],
                org_field: true,
                kind: FormKind::Report,
            }
        }
        ChoiceForm::Policy(module) => FormMeta {
            code: "",
            header: app
                .policy_form(module)
                .ok_or_else(|| unknown("розділ облікової політики", module))?,
            tables: &[],
            org_field: false,
            kind: FormKind::Policy,
        },
        ChoiceForm::Register(code) => FormMeta {
            code: "",
            header: app
                .register_form(code)
                .ok_or_else(|| unknown("регістр відомостей", code))?,
            tables: &[],
            org_field: false,
            kind: FormKind::Register,
        },
    })
}

impl<'a> FormMeta<'a> {
    fn table(&self, name: &str) -> Option<&'a TableMeta> {
        self.tables.iter().find(|t| t.name == name)
    }
    fn field(&self, table: Option<&str>, name: &str) -> Option<&'a FieldMeta> {
        match table {
            None => self.header.iter().find(|f| f.name == name),
            Some(t) => self.table(t)?.fields.iter().find(|f| f.name == name),
        }
    }
}

/// Context of the form: organization, date, period.
#[derive(Debug, Clone, Copy, Default)]
struct Context {
    org: Option<Id>,
    date: Option<NaiveDate>,
    period: Option<Period>,
    /// The document the form is entered «на підставі» (a derived field may follow it).
    based_on: Option<Id>,
}

impl Context {
    fn of_document(doc: &Document) -> Self {
        let period = doc
            .header
            .get_period("period")
            // saturate(input): a damaged period of the context is no period (the field is checked when saved)
            .ok()
            .flatten()
            .unwrap_or_else(|| Period::of(doc.date));
        Context {
            org: Some(doc.org),
            date: Some(doc.date),
            period: Some(period),
            based_on: doc.based_on,
        }
    }

    /// Catalog item: `data.org` of an org-scoped type (else `fallback`), today.
    fn of_catalog(form: &FormMeta<'_>, data: &Row, fallback: Option<Id>, today: NaiveDate) -> Self {
        let org = if form.org_field {
            // saturate(input): a damaged organization of the context is none (the field is checked when saved)
            data.get_id("org").ok().flatten()
        } else {
            fallback
        };
        Context {
            org,
            date: Some(today),
            period: None,
            based_on: None,
        }
    }

    /// Report params: `org`, `date` / `to` / `on`, `period`.
    fn of_report(params: &Row, fallback_org: Option<Id>, fallback_date: Option<NaiveDate>) -> Self {
        let date = ["date", "to", "on"]
            .iter()
            // saturate(input): a damaged date of the context is no date (the fields are checked when saved)
            .find_map(|k| params.get_date(k).ok().flatten())
            .or(fallback_date);
        Context {
            // saturate(input): a damaged organization of the params is none (the field is checked when saved)
            org: params.get_id("org").ok().flatten().or(fallback_org),
            date,
            // saturate(input): a damaged period of the params is no period (the field is checked when saved)
            period: params.get_period("period").ok().flatten(),
            based_on: None,
        }
    }

    fn value(&self, key: ChoiceContextKey) -> Option<Value> {
        match key {
            ChoiceContextKey::Org => self.org.map(|o| Value::String(o.to_string())),
            ChoiceContextKey::Date => self.date.map(|d| Value::String(d.to_string())),
            ChoiceContextKey::Period => self.period.map(|p| Value::String(p.to_string())),
        }
    }
}

/// Values a condition reads: the row (when the field is in a table part), then the header.
#[derive(Clone, Copy)]
struct Scope<'a> {
    ctx: Context,
    header: &'a Row,
    row: Option<(&'a Row, &'a [FieldMeta])>,
    /// Fields of the list the field lives in (the table, or the header).
    fields: &'a [FieldMeta],
}

fn blank(v: &Value) -> bool {
    match v {
        Value::Null => true,
        Value::String(s) => s.trim().is_empty(),
        Value::Array(a) => a.is_empty(),
        Value::Bool(_) | Value::Number(_) | Value::Object(_) => false,
    }
}

/// JSON text of a value (ids, account codes): strings as is, others by JSON.
fn text(v: &Value) -> String {
    match v {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => v.to_string(),
    }
}

impl<'a> Scope<'a> {
    fn get(&self, name: &str) -> Option<&'a Value> {
        if let Some((row, fields)) = self.row
            && fields.iter().any(|f| f.name == name)
        {
            return row.get(name).filter(|v| !blank(v));
        }
        self.header.get(name).filter(|v| !blank(v))
    }

    /// `visibleWhen` / `ChoiceParam.when`: a [`crate::meta::Condition`] over the scope.
    fn holds(&self, c: &crate::meta::Condition) -> bool {
        c.holds(&|name: &str| self.get(name))
    }

    fn visible(&self, f: &FieldMeta) -> bool {
        f.visible_when.as_ref().is_none_or(|w| self.holds(w))
    }
}

// =============================================================================================
// Objects and caches
// =============================================================================================

enum Obj {
    Item(CatalogItem),
    Doc(Document),
}

impl Obj {
    fn attr(&self, name: &str) -> Option<&Value> {
        match self {
            Obj::Item(i) => i.data.get(name),
            Obj::Doc(d) => d.header.get(name),
        }
    }
    fn name(&self, ctx: &ReadCtx<'_>) -> String {
        match self {
            Obj::Item(i) => i.name.clone(),
            // saturate: a document that is gone shows no name in the choice
            Obj::Doc(d) => ctx.repr(&d.id.to_string()).unwrap_or_default(),
        }
    }
    fn deleted(&self) -> bool {
        match self {
            Obj::Item(i) => i.deletion_mark,
            Obj::Doc(d) => d.deletion_mark,
        }
    }
}

/// `(predicate code, organization, argument as JSON text, date of the form)`.
type PredKey = (String, Id, String, Option<NaiveDate>);

/// Per-call caches: objects, predicate results, the chart of accounts.
struct Cache<'a> {
    ctx: ReadCtx<'a>,
    objs: RefCell<HashMap<String, Option<Rc<Obj>>>>,
    preds: RefCell<HashMap<PredKey, Rc<HashSet<Id>>>>,
    holds: RefCell<HashMap<(PredKey, Id), bool>>,
    chart: OnceCell<Chart>,
    /// The facts about the analytic types of R read during the call (`None` if the code is not a
    /// type in the database).
    types: RefCell<HashMap<String, Option<TypeFacts>>>,
}

impl<'a> Cache<'a> {
    fn new(ctx: &ReadCtx<'a>) -> Self {
        Cache {
            ctx: *ctx,
            objs: RefCell::new(HashMap::new()),
            preds: RefCell::new(HashMap::new()),
            holds: RefCell::new(HashMap::new()),
            chart: OnceCell::new(),
            types: RefCell::new(HashMap::new()),
        }
    }

    fn app(&self) -> &'a App {
        self.ctx.app()
    }

    fn chart(&self) -> Result<&Chart> {
        if let Some(chart) = self.chart.get() {
            return Ok(chart);
        }
        let chart = self.ctx.chart()?;
        Ok(self.chart.get_or_init(|| chart))
    }

    /// The facts about the analytic type `code` of R (its card of «Види аналітики», read through
    /// the analytics port of the accounting core). `None` if the build has no port, the code is not
    /// that of a type, or there is no such card. Memoized for the call.
    fn type_facts(&self, code: &str) -> Result<Option<TypeFacts>> {
        if let Some(f) = self.types.borrow().get(code) {
            return Ok(f.clone());
        }
        let facts = match (
            crate::platform::analytics::resolve::port_of(self.app()),
            crate::platform::analytics::AnalyticTypeCode::parse(code),
        ) {
            (Some(port), Ok(ty)) => (port.type_facts)(&self.ctx, &ty)?,
            (None, _) | (_, Err(_)) => None,
        };
        self.types
            .borrow_mut()
            .insert(code.to_string(), facts.clone());
        Ok(facts)
    }

    /// The name of the kind `code` for the accountant: of a subconto kind, else of an analytic
    /// type of R («Проєкт»), else the code itself.
    fn kind_label(&self, code: &str) -> Result<String> {
        if let Some(sk) = self.app().subconto_kind(code) {
            return Ok(sk.label.clone());
        }
        Ok(match self.type_facts(code)? {
            Some(f) => f.name,
            None => code.to_string(),
        })
    }

    fn obj(&self, id: &str) -> Result<Option<Rc<Obj>>> {
        if let Some(o) = self.objs.borrow().get(id) {
            return Ok(o.clone());
        }
        let found = match Id::parse(id) {
            // saturate: a value that is not an id is not found
            Err(_) => None,
            Ok(parsed) => match self.ctx.catalog_item_opt(&parsed)? {
                Some(item) => Some(Rc::new(Obj::Item(item))),
                None => self
                    .ctx
                    .document_opt(&parsed)?
                    .map(|d| Rc::new(Obj::Doc(d))),
            },
        };
        self.objs.borrow_mut().insert(id.to_string(), found.clone());
        Ok(found)
    }

    fn repr(&self, id: &str) -> String {
        match self.obj(id) {
            Ok(Some(o)) => o.name(&self.ctx),
            _ => id.to_string(),
        }
    }

    fn predicate(
        &self,
        code: &str,
        org: Id,
        arg: &Value,
        date: Option<NaiveDate>,
    ) -> Result<Rc<HashSet<Id>>> {
        let key = (code.to_string(), org, arg.to_string(), date);
        if let Some(v) = self.preds.borrow().get(&key) {
            return Ok(v.clone());
        }
        let p = self.app().choice_predicate(code).ok_or_else(|| {
            Error::internal(format!("предикат вибору «@{code}» не зареєстровано"))
        })?;
        let ids = Rc::new(
            self.app()
                .eval_choice_predicate(p, &self.ctx, &org, arg, date)?,
        );
        self.preds.borrow_mut().insert(key, ids.clone());
        Ok(ids)
    }

    /// Whether the value `id` satisfies the predicate `@code` ([`ChoicePredicate::holds`]): a
    /// bounded read of that one value, memoized for the call.
    fn holds(&self, code: &str, q: &ChoiceHolds<'_>) -> Result<bool> {
        let ChoiceHolds { org, arg, on, id } = *q;
        let key = ((code.to_string(), *org, arg.to_string(), on), *id);
        if let Some(v) = self.holds.borrow().get(&key) {
            return Ok(*v);
        }
        let p = self.app().choice_predicate(code).ok_or_else(|| {
            Error::internal(format!("предикат вибору «@{code}» не зареєстровано"))
        })?;
        let ok = self.app().holds_choice_predicate(p, &self.ctx, q)?;
        if VERIFY_PREDICATES.load(std::sync::atomic::Ordering::Relaxed) {
            let in_set = self.predicate(code, *org, arg, on)?.contains(id);
            if in_set != ok {
                return Err(Error::internal(format!(
                    "предикат вибору «@{code}»: перевірка одного значення ({ok}) не збігається з множиною ({in_set}) для {id}, аргумент {arg}, дата {on:?}"
                )));
            }
        }
        self.holds.borrow_mut().insert(key, ok);
        Ok(ok)
    }

    /// Currency code of an object (`UAH` when blank); the code of a currency item is its own.
    fn currency_code(&self, obj: &Obj) -> Result<String> {
        if let Obj::Item(i) = obj
            && i.catalog_type == "currency"
        {
            return Ok(i.code.clone());
        }
        match obj.attr("currency").filter(|v| !blank(v)) {
            None => Ok(crate::platform::ledger::info::UAH.to_string()),
            Some(v) => Ok(match self.obj(&text(v))? {
                Some(c) => match c.as_ref() {
                    Obj::Item(i) => i.code.clone(),
                    Obj::Doc(_) => text(v),
                },
                None => text(v),
            }),
        }
    }
}

// =============================================================================================
// Targets
// =============================================================================================

/// What the values of a field are.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Target {
    /// Items of a catalog, or, for a subtyped catalog, of one type within it (the values of the own
    /// list of an analytic type of R: `analytic_object` of the subtype `user.t1`).
    Catalog {
        catalog: String,
        subtype: Option<String>,
    },
    /// Documents (of a type, or any).
    Document(Option<String>),
    Account,
    /// Not determined yet (subconto with a blank account) or not a reference.
    Unknown,
    /// The account has no subconto at this position: no value fits.
    None,
}

/// The subconto kind of a subconto field: `None` if the account is blank (nothing to check yet);
/// `Some(None)` if the account has no subconto at that position.
fn subconto_kind(
    cache: &Cache<'_>,
    f: &FieldMeta,
    scope: &Scope<'_>,
) -> Result<Option<Option<String>>> {
    let Some(sub) = &f.subconto_of else {
        return Ok(None);
    };
    let Some(acc) = scope.get(&sub.account_field) else {
        return Ok(None);
    };
    let chart = cache.chart()?;
    Ok(Some(chart.get(text(acc).trim()).and_then(|a| {
        a.subconto.get(usize::from(sub.index.max(1)) - 1).cloned()
    })))
}

/// What the values of the kind `kind` are: the catalog (or the documents) of a subconto kind, or
/// else the values of an analytic type of R («Картка аналітики» of a type of R), that is, the items
/// of its catalog or of its own list (`analytic_object` in the type's subtype). `Target::None`: no
/// kind, or a kind that has no values.
fn kind_target(cache: &Cache<'_>, kind: Option<&str>) -> Result<Target> {
    let Some(k) = kind else {
        return Ok(Target::None);
    };
    if let Some(sk) = cache.app().subconto_kind(k) {
        return Ok(match &sk.ref_type {
            Some(t) => Target::catalog(t),
            None => Target::Document(None),
        });
    }
    let Some(port) = crate::platform::analytics::resolve::port_of(cache.app()) else {
        return Ok(Target::None);
    };
    Ok(match cache.type_facts(k)? {
        None => Target::None,
        Some(facts) => Target::Catalog {
            catalog: facts.values_catalog(port).to_string(),
            subtype: facts.catalog.is_none().then(|| k.to_string()),
        },
    })
}

fn target_of(cache: &Cache<'_>, f: &FieldMeta, scope: &Scope<'_>) -> Result<Target> {
    if f.kind == FieldKind::Account {
        return Ok(Target::Account);
    }
    if f.kind != FieldKind::Ref {
        return Ok(Target::Unknown);
    }
    if f.subconto_of.is_some() {
        return Ok(match subconto_kind(cache, f, scope)? {
            None => Target::Unknown,
            Some(k) => kind_target(cache, k.as_deref())?,
        });
    }
    if let Some(kind_field) = &f.ref_type_of {
        return Ok(match scope.get(kind_field) {
            None => Target::Unknown,
            Some(k) => kind_target(cache, Some(&text(k)))?,
        });
    }
    let Some(t) = f.ref_type.as_deref() else {
        return Ok(Target::Unknown);
    };
    if f.ref_kind == Some(RefKind::Document) || t == "document" {
        return Ok(Target::Document((t != "document").then(|| t.to_string())));
    }
    Ok(Target::catalog(t))
}

impl Target {
    /// The items of the catalog `t` (any type within it).
    fn catalog(t: &str) -> Self {
        Target::Catalog {
            catalog: t.to_string(),
            subtype: None,
        }
    }

    /// Metadata of a data field (catalog) or header field (document) of the target.
    fn field<'a>(&self, app: &'a App, name: &str) -> Option<&'a FieldMeta> {
        match self {
            Target::Catalog { catalog, .. } => app
                .catalog_meta(catalog)?
                .fields
                .iter()
                .find(|f| f.name == name),
            Target::Document(Some(t)) => app.document_meta(t)?.header_field(name),
            Target::Document(None) | Target::Account | Target::Unknown | Target::None => None,
        }
    }
    fn org_scoped(&self, app: &App) -> bool {
        match self {
            Target::Catalog { catalog, .. } => {
                app.catalog_meta(catalog).is_some_and(|m| m.org_scoped)
            }
            Target::Document(_) => true,
            Target::Account | Target::Unknown | Target::None => false,
        }
    }
    fn hierarchical(&self, app: &App) -> bool {
        match self {
            Target::Catalog { catalog, .. } => {
                app.catalog_meta(catalog).is_some_and(|m| m.hierarchical)
            }
            Target::Document(_) | Target::Account | Target::Unknown | Target::None => false,
        }
    }
}

// =============================================================================================
// Resolved conditions
// =============================================================================================

#[derive(Debug, Clone)]
enum CondKind {
    Org(Id),
    IsGroup(bool),
    Ids(Rc<HashSet<Id>>),
    /// A module predicate `@code` of the organization `org`. A filled value is checked by itself
    /// ([`ChoicePredicate::holds`], a bounded read); the candidates of a picker are the set of the
    /// predicate ([`ChoicePredicate::eval`]), computed only when a list is asked for.
    Pred {
        code: String,
        org: Id,
        arg: Value,
        date: Option<NaiveDate>,
    },
    Data {
        field: String,
        values: Vec<Value>,
        default: Option<Value>,
    },
    CurrencyCode(Vec<String>),
    Status(Vec<DocStatus>),
    DateBefore(NaiveDate),
    Prefix(Vec<String>),
    Leaf(bool),
    Quantitative(bool),
    CurrencyAccount(bool),
    Subconto1(Vec<String>),
    /// `$type`: the value must be of the subconto kind that the source field determines.
    Type(Target, String),
}

#[derive(Debug, Clone)]
struct Cond<'m> {
    param: &'m ChoiceParam,
    kind: CondKind,
    strict: bool,
    /// Chip / message label of the param.
    label: String,
    /// Display text of the expected values.
    expected: String,
    /// Shown as a chip above the picker.
    chip: bool,
}

/// Label of a system attribute or predicate param.
fn param_label(app: &App, target: &Target, param: &str) -> String {
    match param {
        "$org" => "Організація".into(),
        "$isGroup" => "Група".into(),
        "$id" => "Елемент".into(),
        "$status" => "Стан".into(),
        "$dateBefore" => "Дата не пізніше".into(),
        "$currencyCode" => "Валюта".into(),
        "$account" => "Рахунок".into(),
        "$leaf" => "Лише субрахунки".into(),
        "$quantitative" => "Кількісний облік".into(),
        "$currency" => "Валютний облік".into(),
        "$subconto1" => "Аналітика 1".into(),
        "$type" => "Вид аналітики".into(),
        "$owner" => "Власник".into(),
        p => match p.strip_prefix('@') {
            Some(predicate) => app
                .choice_predicate(predicate)
                .map(|pr| pr.label.to_string())
                .unwrap_or_else(|| p.to_string()),
            None => target
                .field(app, p)
                .map(|f| f.label.clone())
                .unwrap_or_else(|| p.to_string()),
        },
    }
}

fn bool_text(b: bool) -> &'static str {
    if b { "так" } else { "ні" }
}

/// Display text of one value of a target field.
fn display(cache: &Cache<'_>, meta: Option<&FieldMeta>, v: &Value) -> String {
    if blank(v) {
        return "не заповнено".into();
    }
    if let Value::Bool(b) = v {
        return bool_text(*b).into();
    }
    let t = text(v);
    let Some(meta) = meta else {
        return t;
    };
    match meta.kind {
        FieldKind::Ref => cache.repr(&t),
        FieldKind::Enum => meta.enum_label(&t).to_string(),
        FieldKind::Date => NaiveDate::parse_from_str(&t, "%Y-%m-%d")
            .map(kernel::format_date_ua)
            // saturate: a text that is not a date is shown as it is
            .unwrap_or(t),
        // Shown as stored: text, numbers, a month, an account code.
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Int
        | FieldKind::Decimal
        | FieldKind::Amount
        | FieldKind::Qty
        | FieldKind::Price
        | FieldKind::Rate
        | FieldKind::Period
        | FieldKind::Bool
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => t,
    }
}

fn display_all(cache: &Cache<'_>, meta: Option<&FieldMeta>, values: &[Value]) -> String {
    values
        .iter()
        .map(|v| display(cache, meta, v))
        .collect::<Vec<_>>()
        .join(" або ")
}

/// The expected values of a source; `None` if the condition is not applied (blank source, unmapped
/// key).
fn expected_values(
    cache: &Cache<'_>,
    p: &ChoiceParam,
    scope: &Scope<'_>,
) -> Result<Option<Vec<Value>>> {
    let as_list = |v: &Value| match v {
        Value::Array(a) => a.clone(),
        Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_) => {
            vec![v.clone()]
        }
    };
    Ok(match &p.source {
        ChoiceSource::Value { value } => Some(as_list(value)),
        ChoiceSource::Field { field } => scope.get(field).map(|v| vec![v.clone()]),
        ChoiceSource::Context { context } => scope.ctx.value(*context).map(|v| vec![v]),
        ChoiceSource::Map { field, map } => scope
            .get(field)
            .and_then(|k| map.get(&text(k)))
            .map(as_list),
        ChoiceSource::Attr { field, attr } => {
            let Some(id) = scope.get(field) else {
                return Ok(None);
            };
            let Some(obj) = cache.obj(&text(id))? else {
                return Ok(None);
            };
            if attr == "$currencyCode" {
                Some(vec![Value::String(cache.currency_code(&obj)?)])
            } else {
                obj.attr(attr)
                    .filter(|v| !blank(v))
                    .map(|v| vec![v.clone()])
            }
        }
    })
}

fn bool_of(values: &[Value]) -> bool {
    values
        .first()
        .is_none_or(|v| matches!(v, Value::Bool(true)) || text(v) == "true")
}

fn strings_of(values: &[Value]) -> Vec<String> {
    values.iter().map(text).filter(|s| !s.is_empty()).collect()
}

/// Resolves one param of `f` (whose values are `target`) in `scope`; `None` if it is not applied.
fn resolve_param<'m>(
    cache: &Cache<'_>,
    f: &FieldMeta,
    target: &Target,
    p: &'m ChoiceParam,
    scope: &Scope<'_>,
) -> Result<Option<Cond<'m>>> {
    if p.when.as_ref().is_some_and(|w| !scope.holds(w)) {
        return Ok(None);
    }
    let app = cache.app();
    // A predicate of the core without its provider in the build: not applied ([`CorePredicate`]).
    if p.provider_optional
        && p.param
            .strip_prefix('@')
            .is_some_and(|code| app.choice_predicate(code).is_none())
    {
        return Ok(None);
    }
    let mut chip = true;
    let mut strict = p.strict;
    // Subconto links (I3 б, в) and the subconto type (I3 а, I4) depend on the resolved kinds.
    if p.param == "$type" {
        let Some(src) = p.source.form_field() else {
            return Ok(None);
        };
        if scope.get(src).is_none() {
            return Ok(None);
        }
        let kind_label = match (&f.subconto_of, scope.get(src)) {
            (Some(_), _) => match subconto_kind(cache, f, scope)? {
                Some(Some(k)) => app
                    .subconto_kind(&k)
                    .map(|sk| sk.label.clone())
                    // saturate: a kind of subconto without a label is shown by its code
                    .unwrap_or(k),
                _ => String::new(),
            },
            // A subconto kind or an analytic type of R («Вид аналітики» of a report).
            (None, Some(k)) => cache.kind_label(&text(k))?,
            (None, None) => String::new(),
        };
        return Ok(Some(Cond {
            param: p,
            kind: CondKind::Type(target.clone(), kind_label.clone()),
            strict,
            label: param_label(app, target, "$type"),
            expected: kind_label,
            chip: false,
        }));
    }
    if p.param == "$owner" {
        let Some(sibling_name) = p.source.form_field() else {
            return Ok(None);
        };
        let Some(sibling) = scope.fields.iter().find(|s| s.name == sibling_name) else {
            return Ok(None);
        };
        let Some(value) = scope.get(sibling_name) else {
            return Ok(None);
        };
        let (Some(Some(mine)), Some(Some(theirs))) = (
            subconto_kind(cache, f, scope)?,
            subconto_kind(cache, sibling, scope)?,
        ) else {
            return Ok(None);
        };
        let field = match (mine.as_str(), theirs.as_str()) {
            ("contract", "counterparty") => "counterparty",
            ("settlement_document", "counterparty") => {
                strict = false;
                "counterparty"
            }
            ("settlement_document", "contract") => {
                strict = false;
                "contract"
            }
            _ => return Ok(None),
        };
        let label = match target {
            Target::Catalog { .. } => param_label(app, target, field),
            Target::Document(_) | Target::Account | Target::Unknown | Target::None => app
                .subconto_kind(&theirs)
                .map(|k| k.label.clone())
                .unwrap_or_else(|| field.to_string()),
        };
        let meta = target.field(app, field);
        return Ok(Some(Cond {
            param: p,
            kind: CondKind::Data {
                field: field.to_string(),
                values: vec![value.clone()],
                default: None,
            },
            strict,
            label,
            expected: display(cache, meta.or(Some(sibling)), value),
            chip: true,
        }));
    }
    let Some(values) = expected_values(cache, p, scope)? else {
        return Ok(None);
    };
    let label = param_label(app, target, &p.param);
    let kind = match p.param.as_str() {
        "$org" => {
            if !target.org_scoped(app) {
                return Ok(None);
            }
            // saturate(input): choice context: an organization that is not an id does not narrow
            // the choice (it is a filter, not a right; the save checks the field)
            let Some(org) = values.first().and_then(|v| Id::parse(&text(v)).ok()) else {
                return Ok(None);
            };
            CondKind::Org(org)
        }
        "$isGroup" => {
            // `$isGroup ∈ {true, false}`: groups and items alike (1С «Выбор групп и элементов»):
            // declared, it only keeps the implicit I2 away
            let group = |v: &Value| bool_of(std::slice::from_ref(v));
            let both = values.iter().any(group) && !values.iter().all(group);
            if !target.hierarchical(app) || both {
                return Ok(None);
            }
            chip = false;
            CondKind::IsGroup(bool_of(&values))
        }
        "$id" => CondKind::Ids(Rc::new(
            values
                .iter()
                // saturate(input): choice context: a condition value that is not an id matches none
                // of the list's ids (a filter of the choice; the save checks the field)
                .filter_map(|v| Id::parse(&text(v)).ok())
                .collect(),
        )),
        "$status" => CondKind::Status(
            strings_of(&values)
                .iter()
                .map(|s| {
                    if s == "POSTED" {
                        DocStatus::Posted
                    } else {
                        DocStatus::Draft
                    }
                })
                .collect(),
        ),
        "$dateBefore" => {
            let Some(d) = values
                .first()
                // saturate: a value of a condition that is not a date is no date
                .and_then(|v| NaiveDate::parse_from_str(&text(v), "%Y-%m-%d").ok())
            else {
                return Ok(None);
            };
            CondKind::DateBefore(d)
        }
        "$currencyCode" => CondKind::CurrencyCode(strings_of(&values)),
        "$account" => CondKind::Prefix(strings_of(&values)),
        "$leaf" => {
            chip = false;
            CondKind::Leaf(bool_of(&values))
        }
        "$quantitative" => CondKind::Quantitative(bool_of(&values)),
        "$currency" => CondKind::CurrencyAccount(bool_of(&values)),
        "$subconto1" => CondKind::Subconto1(strings_of(&values)),
        name => match name.strip_prefix('@') {
            Some(pred) => {
                let Some(org) = scope.ctx.org else {
                    return Ok(None);
                };
                let arg = if values.len() == 1 {
                    values[0].clone()
                } else {
                    Value::Array(values.clone())
                };
                CondKind::Pred {
                    code: pred.to_string(),
                    org,
                    arg,
                    date: scope.ctx.date,
                }
            }
            None => {
                let field = name;
                // A data field of a target known only at run time (subconto) may be missing.
                let meta = target.field(app, field);
                if meta.is_none() && matches!(target, Target::Unknown | Target::None) {
                    return Ok(None);
                }
                CondKind::Data {
                    field: field.to_string(),
                    values: values.clone(),
                    default: meta.and_then(|m| m.default.clone()),
                }
            }
        },
    };
    let expected = expected_text(cache, target, p, &kind, &values);
    Ok(Some(Cond {
        param: p,
        kind,
        strict,
        label,
        expected,
        chip,
    }))
}

fn expected_text(
    cache: &Cache<'_>,
    target: &Target,
    p: &ChoiceParam,
    kind: &CondKind,
    values: &[Value],
) -> String {
    let app = cache.app();
    match kind {
        CondKind::Org(o) => cache.repr(&o.to_string()),
        CondKind::IsGroup(b)
        | CondKind::Leaf(b)
        | CondKind::Quantitative(b)
        | CondKind::CurrencyAccount(b) => bool_text(*b).into(),
        CondKind::Status(st) => st
            .iter()
            .map(|s| match s {
                DocStatus::Posted => "проведено",
                DocStatus::Draft => "не проведено",
            })
            .collect::<Vec<_>>()
            .join(" або "),
        CondKind::DateBefore(d) => kernel::format_date_ua(*d),
        CondKind::Data { field, .. } => display_all(cache, target.field(app, field), values),
        CondKind::Ids(_) | CondKind::Pred { .. } => match p.param.strip_prefix('@') {
            Some(pred) => values
                .iter()
                .map(|v| predicate_value_text(cache, pred, v))
                .collect::<Vec<_>>()
                .join(", "),
            None => display_all(cache, Some(&FieldMeta::reference("", "", "")), values),
        },
        CondKind::Subconto1(kinds) => kinds
            .iter()
            .map(|k| {
                app.subconto_kind(k)
                    .map(|sk| sk.label.clone())
                    .unwrap_or_else(|| k.clone())
            })
            .collect::<Vec<_>>()
            .join(" або "),
        CondKind::CurrencyCode(v) | CondKind::Prefix(v) => v.join(" або "),
        CondKind::Type(_, label) => label.clone(),
    }
}

/// Readable argument of a predicate for chips and messages: the label the module registered
/// (`in_use` → «в експлуатації»), «так» / «ні», a date «20.03.2025», a month «березень 2025»,
/// the name of a document or catalog item, otherwise the value itself.
fn predicate_value_text(cache: &Cache<'_>, code: &str, v: &Value) -> String {
    if let Value::Bool(b) = v {
        return bool_text(*b).into();
    }
    let t = text(v);
    if let Some(label) = cache.app().choice_predicate_value_label(code, &t) {
        return label.to_string();
    }
    if let Ok(d) = NaiveDate::parse_from_str(&t, "%Y-%m-%d") {
        return kernel::format_date_ua(d);
    }
    if t.len() == 7
        && let Ok(p) = t.parse::<Period>()
    {
        return p.label_ua();
    }
    if Id::parse(&t).is_ok() {
        return cache.repr(&t);
    }
    t
}

/// All conditions of `f` in `scope` (`include_soft = false` drops the soft ones; the second
/// value tells whether any was dropped).
fn resolve<'m>(
    cache: &Cache<'_>,
    f: &'m FieldMeta,
    scope: &Scope<'_>,
    include_soft: bool,
) -> Result<(Target, Vec<Cond<'m>>, bool)> {
    let target = target_of(cache, f, scope)?;
    let mut out = Vec::new();
    let mut relaxed = false;
    for p in &f.choice {
        if let Some(c) = resolve_param(cache, f, &target, p, scope)? {
            if !c.strict && !include_soft {
                relaxed = true;
                continue;
            }
            out.push(c);
        }
    }
    Ok((target, out, relaxed))
}

// =============================================================================================
// Checking one value
// =============================================================================================

fn data_matches(
    obj: &Obj,
    field: &str,
    values: &[Value],
    default: Option<&Value>,
) -> (bool, Value) {
    let actual = obj
        .attr(field)
        .filter(|v| !blank(v))
        .or(default)
        .cloned()
        // saturate: a parameter without a value is null
        .unwrap_or(Value::Null);
    let t = text(&actual);
    (values.iter().any(|v| text(v) == t), actual)
}

/// Whether `value` (an id or an account code) satisfies `cond`; the second value is the
/// display text of the actual attribute for the message.
fn check(cache: &Cache<'_>, cond: &Cond<'_>, value: &Value) -> Result<(bool, String)> {
    let app = cache.app();
    let negate = cond.param.negate;
    let flip = |ok: bool| ok != negate;
    let code = text(value);
    // Accounts.
    let account =
        |pred: &dyn Fn(&crate::platform::ledger::accounts::Account, &Chart) -> bool| -> Result<(bool, String)> {
            let chart = cache.chart()?;
            Ok(match chart.get(code.trim()) {
                None => (true, code.clone()),
                Some(a) => (flip(pred(a, chart)), code.clone()),
            })
        };
    match &cond.kind {
        CondKind::Prefix(ps) => {
            return account(&|a, _| ps.iter().any(|p| a.code.starts_with(p.as_str())));
        }
        CondKind::Leaf(b) => return account(&|a, c| c.is_leaf(&a.code) == *b),
        CondKind::Quantitative(b) => return account(&|a, _| a.quantitative == *b),
        CondKind::CurrencyAccount(b) => return account(&|a, _| a.currency == *b),
        CondKind::Subconto1(kinds) => {
            return account(&|a, _| a.subconto.first().is_some_and(|k| kinds.contains(k)));
        }
        // The conditions on an object: below.
        CondKind::Org(_)
        | CondKind::IsGroup(_)
        | CondKind::Ids(_)
        | CondKind::Pred { .. }
        | CondKind::Data { .. }
        | CondKind::CurrencyCode(_)
        | CondKind::Status(_)
        | CondKind::DateBefore(_)
        | CondKind::Type(..) => {}
    }
    let Some(obj) = cache.obj(&code)? else {
        // A missing object is reported by the generic validation of references.
        return Ok((true, String::new()));
    };
    Ok(match &cond.kind {
        CondKind::Org(o) => {
            let actual = match obj.as_ref() {
                Obj::Item(i) => i.org,
                Obj::Doc(d) => Some(d.org),
            };
            let shown = actual
                .map(|a| cache.repr(&a.to_string()))
                // saturate: no account means no name
                .unwrap_or_default();
            (flip(actual.is_none_or(|a| a == *o)), shown)
        }
        CondKind::IsGroup(b) => match obj.as_ref() {
            Obj::Item(i) => (flip(i.is_group == *b), bool_text(i.is_group).into()),
            Obj::Doc(_) => (true, String::new()),
        },
        CondKind::Ids(ids) => {
            let ok = Id::parse(&code).is_ok_and(|id| ids.contains(&id));
            (flip(ok), String::new())
        }
        CondKind::Pred {
            code: pred,
            org,
            arg,
            date,
        } => {
            let ok = match Id::parse(&code) {
                Ok(id) => cache.holds(
                    pred,
                    &ChoiceHolds {
                        org,
                        arg,
                        on: *date,
                        id: &id,
                    },
                )?,
                // saturate: a value that is not an id is no value of the target (as `$id`); the
                // generic validation of the references reports it
                Err(_) => false,
            };
            (flip(ok), String::new())
        }
        CondKind::Data {
            field,
            values,
            default,
        } => {
            let (ok, actual) = data_matches(&obj, field, values, default.as_ref());
            let meta = match obj.as_ref() {
                Obj::Item(i) => app
                    .catalog_meta(&i.catalog_type)
                    .and_then(|m| m.fields.iter().find(|f| &f.name == field)),
                Obj::Doc(d) => app
                    .document_meta(&d.doc_type)
                    .and_then(|m| m.header_field(field)),
            };
            (flip(ok), display(cache, meta, &actual))
        }
        CondKind::CurrencyCode(codes) => {
            let c = cache.currency_code(&obj)?;
            (flip(codes.contains(&c)), c)
        }
        CondKind::Status(st) => match obj.as_ref() {
            Obj::Doc(d) => (
                flip(st.contains(&d.status)),
                if d.is_posted() {
                    "проведено"
                } else {
                    "не проведено"
                }
                .into(),
            ),
            Obj::Item(_) => (true, String::new()),
        },
        CondKind::DateBefore(limit) => match obj.as_ref() {
            Obj::Doc(d) => (flip(d.date <= *limit), kernel::format_date_ua(d.date)),
            Obj::Item(_) => (true, String::new()),
        },
        CondKind::Type(target, _) => {
            let ok = match (target, obj.as_ref()) {
                // The kind's catalog belongs to a module that is not part of the application.
                (Target::Catalog { catalog, .. }, _) if app.catalog_meta(catalog).is_none() => true,
                // A value of an own list belongs to its type, given by the subtype of the item (an
                // object of «Канал продажу» is not a value of «Проєкт», as `resolve::value_problem`
                // says).
                (Target::Catalog { catalog, subtype }, Obj::Item(i)) => {
                    &i.catalog_type == catalog
                        && subtype
                            .as_ref()
                            .is_none_or(|s| i.subtype.as_ref() == Some(s))
                }
                (Target::Document(None), Obj::Doc(_)) => true,
                (Target::Document(Some(t)), Obj::Doc(d)) => &d.doc_type == t,
                (Target::Unknown, _) => true,
                (Target::Catalog { .. }, Obj::Doc(_))
                | (Target::Document(_), Obj::Item(_))
                | (Target::Account | Target::None, _) => false,
            };
            let actual = match obj.as_ref() {
                // An analytics object is named by its type («Канал продажу»), not by the catalog
                // shared by all own lists («Об'єкти аналітики»).
                Obj::Item(i) => match &i.subtype {
                    Some(ty) => cache.kind_label(ty)?,
                    None => app
                        .catalog_meta(&i.catalog_type)
                        .map(|m| m.label.clone())
                        // saturate: a type without metadata shows no label
                        .unwrap_or_default(),
                },
                Obj::Doc(_) => "документ".into(),
            };
            (flip(ok), actual)
        }
        // The conditions on an account: checked above against the chart.
        CondKind::Prefix(_)
        | CondKind::Leaf(_)
        | CondKind::Quantitative(_)
        | CondKind::CurrencyAccount(_)
        | CondKind::Subconto1(_) => (true, String::new()),
    })
}

fn lowercase_first(s: &str) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(c) => c.to_lowercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// A broken condition of a field value.
#[derive(Debug, Clone)]
struct Violation {
    strict: bool,
    /// Text without the row label.
    message: String,
}

/// Fills `{name}` with `value`. A value with its own quotes (`ТОВ «Альфа»`, `ТОВ "Альфа"`) replaces
/// `«{name}»` without the outer «», so the text has no doubled quotes («ТОВ «Альфа»»). Module texts
/// that must equal these messages quote the same way (`mod-vat::control::quoted`,
/// `mod-trade::common::load_deal`).
pub fn fill_placeholder(text: &str, name: &str, value: &str) -> String {
    let placeholder = format!("{{{name}}}");
    let text = if value.contains(['«', '»', '"', '“', '”', '„']) {
        text.replace(&format!("«{placeholder}»"), value)
    } else {
        text.to_string()
    };
    text.replace(&placeholder, value)
}

fn violation_text(
    cond: &Cond<'_>,
    field_label: &str,
    value_repr: &str,
    actual: &str,
    org_repr: &str,
) -> String {
    let fill = |t: &str| {
        [
            ("field", field_label),
            ("value", value_repr),
            ("actual", actual),
            ("expected", cond.expected.as_str()),
            ("org", org_repr),
        ]
        .iter()
        .fold(t.to_string(), |t, (name, v)| fill_placeholder(&t, name, v))
    };
    if let Some(m) = &cond.param.message {
        return fill(m);
    }
    let text = match (&cond.kind, cond.param.negate) {
        (CondKind::Org(_), _) => {
            "Поле «{field}»: «{value}» належить іншій організації. Оберіть елемент організації «{org}»."
                .to_string()
        }
        (CondKind::IsGroup(false), false) => "Поле «{field}»: «{value}» — група, оберіть елемент".into(),
        (CondKind::IsGroup(_), _) => "Поле «{field}»: «{value}» — не група, оберіть групу".into(),
        // A subconto of an account that has no subconto at that position (no kind is named).
        (CondKind::Type(Target::None, _), _) if cond.expected.is_empty() => {
            "Поле «{field}»: рахунок не має аналітики на цій позиції, значення «{value}» зайве".into()
        }
        // A value of a kind chosen in a field («Вид аналітики» of a report) that has no values.
        (CondKind::Type(Target::None, _), _) => {
            "Поле «{field}»: вид аналітики «{expected}» не має значень, «{value}» зайве".into()
        }
        (CondKind::Type(..), _) => {
            "Поле «{field}»: «{value}» не є значенням аналітики «{expected}» ({actual})".into()
        }
        (CondKind::Ids(_) | CondKind::Pred { .. }, false) if cond.param.param.starts_with('@') => format!(
            "Поле «{{field}}»: «{{value}}» не підходить — умова «{}» не виконується ({{expected}}).",
            cond.label
        ),
        (CondKind::Ids(_) | CondKind::Pred { .. }, true) if cond.param.param.starts_with('@') => format!(
            "Поле «{{field}}»: «{{value}}» не підходить — не повинна виконуватися умова «{}» ({{expected}}).",
            cond.label
        ),
        (CondKind::Ids(_), false) => "Поле «{field}»: «{value}» не підходить, оберіть «{expected}»".into(),
        (CondKind::Ids(_), true) => "Поле «{field}»: «{value}» не може бути вибрано тут".into(),
        (CondKind::Leaf(true), _) => {
            "Поле «{field}»: рахунок «{value}» має субрахунки, оберіть субрахунок".into()
        }
        (_, false) => format!(
            "Поле «{{field}}»: «{{value}}» не підходить — {}: «{{actual}}», потрібно «{{expected}}».",
            lowercase_first(&cond.label)
        ),
        (_, true) => format!(
            "Поле «{{field}}»: «{{value}}» не підходить — {}: «{{actual}}», не може бути «{{expected}}».",
            lowercase_first(&cond.label)
        ),
    };
    fill(&text)
}

/// The violations of the conditions of `f` by `value` (strict ones and, with `soft`, soft ones),
/// plus the deletion mark of the chosen object (I5: a warning; I6: strict for documents).
fn violations(
    cache: &Cache<'_>,
    f: &FieldMeta,
    scope: &Scope<'_>,
    value: &Value,
    soft: bool,
) -> Result<Vec<Violation>> {
    let (_, conds, _) = resolve(cache, f, scope, soft)?;
    let code = text(value);
    let value_repr = if f.kind == FieldKind::Account {
        code.clone()
    } else {
        cache.repr(&code)
    };
    let org_repr = scope
        .ctx
        .org
        .map(|o| cache.repr(&o.to_string()))
        // saturate: no organization means no name
        .unwrap_or_default();
    let mut out = Vec::new();
    for c in &conds {
        let (ok, actual) = check(cache, c, value)?;
        if !ok {
            out.push(Violation {
                strict: c.strict,
                message: violation_text(c, &f.label, &value_repr, &actual, &org_repr),
            });
        }
    }
    if f.kind == FieldKind::Ref
        && let Some(obj) = cache.obj(&code)?
        && obj.deleted()
    {
        let is_doc = matches!(obj.as_ref(), Obj::Doc(_));
        if is_doc || soft {
            out.push(Violation {
                strict: is_doc,
                message: format!("Поле «{}»: «{value_repr}» позначено на вилучення", f.label),
            });
        }
    }
    Ok(out)
}

// =============================================================================================
// Lists
// =============================================================================================

fn intersect_values(a: &[Value], b: &[Value]) -> Vec<Value> {
    a.iter()
        .filter(|x| b.iter().any(|y| text(x) == text(y)))
        .cloned()
        .collect()
}

fn intersect_prefixes(a: &[String], b: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in a.iter().chain(b) {
        let in_a = a.iter().any(|x| p.starts_with(x.as_str()));
        let in_b = b.iter().any(|x| p.starts_with(x.as_str()));
        if in_a && in_b && !out.contains(p) {
            out.push(p.clone());
        }
    }
    out
}

impl ListConds {
    fn restrict_ids(&mut self, ids: &HashSet<Id>) {
        self.ids = Some(match self.ids.take() {
            None => ids.clone(),
            Some(old) => old.intersection(ids).copied().collect(),
        });
    }

    fn add(&mut self, cache: &Cache<'_>, target: &Target, c: &Cond<'_>) -> Result<()> {
        let negate = c.param.negate;
        match &c.kind {
            CondKind::Org(o) => match self.org {
                Some(old) if old != *o => self.nothing = true,
                _ => self.org = Some(*o),
            },
            CondKind::IsGroup(b) => self.is_group = Some(*b != negate),
            CondKind::Ids(ids) => {
                if negate {
                    self.ids_not.extend(ids.iter().copied());
                } else {
                    self.restrict_ids(ids);
                }
            }
            CondKind::Pred {
                code,
                org,
                arg,
                date,
            } => {
                // The candidates of a picker: the set of the predicate.
                let ids = cache.predicate(code, *org, arg, *date)?;
                if negate {
                    self.ids_not.extend(ids.iter().copied());
                } else {
                    self.restrict_ids(&ids);
                }
            }
            CondKind::Data {
                field,
                values,
                default,
            } => {
                if let Some(d) = default {
                    self.data_defaults.insert(field.clone(), d.clone());
                }
                if negate {
                    let e = self.data_not_in.entry(field.clone()).or_default();
                    for v in values {
                        if !e.iter().any(|x| text(x) == text(v)) {
                            e.push(v.clone());
                        }
                    }
                } else {
                    let merged = match self.data_in.get(field) {
                        Some(old) => intersect_values(old, values),
                        None => values.clone(),
                    };
                    if merged.is_empty() {
                        self.nothing = true;
                    }
                    self.data_in.insert(field.clone(), merged);
                }
            }
            CondKind::CurrencyCode(codes) => {
                // Not expressible over `data`: resolved to the ids of the matching items.
                if let Target::Catalog { catalog, .. } = target {
                    let mut ids = HashSet::new();
                    for item in cache.ctx.catalog_items(catalog, self.org.as_ref())? {
                        let code = cache.currency_code(&Obj::Item(item.clone()))?;
                        if codes.contains(&code) != negate {
                            ids.insert(item.id);
                        }
                    }
                    self.restrict_ids(&ids);
                }
            }
            CondKind::Status(st) => {
                if st.len() == 1 && !negate {
                    self.status = Some(st[0]);
                }
            }
            CondKind::DateBefore(d) => {
                // saturate: without an earlier bound, the bound of the condition applies
                self.date_to = Some(self.date_to.map_or(*d, |old| old.min(*d)));
            }
            CondKind::Prefix(ps) => {
                if negate {
                    self.account_prefixes_not.extend(ps.iter().cloned());
                } else {
                    self.restrict_prefixes(ps);
                }
            }
            CondKind::Leaf(b) => self.leaf_only = *b != negate,
            CondKind::Quantitative(b) => self.account_quantitative = Some(*b != negate),
            CondKind::CurrencyAccount(b) => self.account_currency = Some(*b != negate),
            CondKind::Subconto1(k) => self.account_subconto1 = Some(k.clone()),
            CondKind::Type(Target::None, _) => self.nothing = true,
            CondKind::Type(..) => {}
        }
        if c.chip {
            self.applied.push(ChoiceApplied {
                param: c.param.param.clone(),
                label: c.label.clone(),
                value: c.expected.clone(),
                strict: c.strict,
                negate,
            });
        }
        Ok(())
    }

    /// Narrows the accounts to the prefixes `ps` (`$account`, or `prefixes` of `meta.accounts` on
    /// top of the field's conditions) by intersecting them with the prefixes already set. If none
    /// are left, nothing can be chosen.
    pub fn restrict_prefixes(&mut self, ps: &[String]) {
        if self.account_prefixes.is_empty() {
            self.account_prefixes = ps.to_vec();
        } else {
            self.account_prefixes = intersect_prefixes(&self.account_prefixes, ps);
            if self.account_prefixes.is_empty() {
                self.nothing = true;
            }
        }
    }

    /// `catalog.list {type, choice}`: the list must be of the catalog the field refers to,
    /// otherwise the conditions of another catalog would be applied to it (1001 at
    /// `choice.field`).
    pub fn check_catalog_type(&self, app: &App, list_type: &str) -> Result<()> {
        let label = |t: &str| {
            app.catalog_meta(t)
                .map_or_else(|| t.to_string(), |m| m.label_plural.clone())
        };
        match &self.catalog_type {
            Some(t) if t != list_type => Err(Error::field(
                "choice.field",
                format!(
                    "Поле «Контекст вибору»: значення поля обирають з довідника «{}», а список запитано з довідника «{}»",
                    label(t),
                    label(list_type)
                ),
            )),
            _ => Ok(()),
        }
    }

    /// Whether an account passes the account conditions (for `meta.accounts`).
    pub fn account_matches(&self, account: &crate::platform::ledger::accounts::Account) -> bool {
        (self.account_prefixes.is_empty()
            || self
                .account_prefixes
                .iter()
                .any(|p| account.code.starts_with(p.as_str())))
            && !self
                .account_prefixes_not
                .iter()
                .any(|p| account.code.starts_with(p.as_str()))
            && self
                .account_quantitative
                .is_none_or(|q| account.quantitative == q)
            && self.account_currency.is_none_or(|c| account.currency == c)
            && self
                .account_subconto1
                .as_ref()
                .is_none_or(|k| account.subconto.first().is_some_and(|s| k.contains(s)))
    }
}

/// Header and row of a request, with the field list the field lives in.
fn request_scope<'a>(
    app: &App,
    form: &FormMeta<'a>,
    req: &'a ChoiceRequest,
    empty: &'a Row,
    address: &'a Row,
) -> Result<(Scope<'a>, &'a FieldMeta)> {
    let table = req.table.as_deref();
    // A part of a cost address belongs to its own form: the parts, over the address of the row or
    // header.
    let part = match table {
        Some(t) => form
            .table(t)
            .and_then(|tm| address_part(&tm.fields, &req.field)),
        None => address_part(form.header, &req.field),
    };
    let f = part
        .map(|(_, p)| p)
        .or_else(|| form.field(table, &req.field))
        .ok_or_else(|| {
            Error::field(
                "choice.field",
                format!(
                    "Параметр «choice.field»: поле «{}» не знайдено у формі «{}»",
                    match table {
                        Some(t) => format!("{t}.{}", req.field),
                        None => req.field.clone(),
                    },
                    req.form.code()
                ),
            )
        })?;
    let ctx = match form.kind {
        FormKind::Document => Context {
            org: req.org,
            date: req.date,
            period: req
                .values
                .get_period("period")
                // saturate(input): a damaged period of the header is no period (the field is checked when saved)
                .ok()
                .flatten()
                .or(req.date.map(Period::of)),
            // The links of a form (`choice.links.calculate`) do not know the base document; the
            // recalculation of the document that follows does.
            based_on: None,
        },
        FormKind::Catalog => {
            let mut c = Context::of_catalog(form, &req.values, req.org, app.today());
            if c.org.is_none() {
                c.org = req.org;
            }
            c
        }
        FormKind::Report => Context::of_report(&req.values, req.org, req.date),
        // A record from a date: the organization and the date of the record.
        FormKind::Policy | FormKind::Register => Context {
            org: req.org,
            date: req.date.or(Some(app.today())),
            period: req.date.map(Period::of),
            based_on: None,
        },
    };
    let row = match (part, table) {
        (Some((a, _)), _) => Some((address, a.parts.as_slice())),
        (None, Some(t)) => form
            .table(t)
            // saturate: a request of a header field has no row (the empty one)
            .map(|tm| (req.row.as_ref().unwrap_or(empty), tm.fields.as_slice())),
        (None, None) => None,
    };
    let fields = match row {
        Some((_, fs)) => fs,
        None => form.header,
    };
    Ok((
        Scope {
            ctx,
            header: &req.values,
            row,
            fields,
        },
        f,
    ))
}

/// The resolved conditions of the field of `req` for a list; `include_soft = false` drops the soft
/// ones (`choiceAll`) and sets `relaxed` if there were any.
pub fn list_conds(
    ctx: &dyn crate::InteractiveReads,
    req: &ChoiceRequest,
    include_soft: bool,
) -> Result<ListConds> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let app = ctx.app();
    let form = form_meta(app, &req.form)?;
    let empty = Row::new();
    // A part of a cost address (`expense.analytics.expense_item`) chooses over the address.
    let flat = match req.table.as_deref() {
        Some(t) => form
            .table(t)
            .and_then(|tm| address_part(&tm.fields, &req.field))
            // saturate: a request without its row chooses in a new, empty row of the table
            .map(|(a, _)| address_row(&a.name, req.row.as_ref().unwrap_or(&empty))),
        None => {
            address_part(form.header, &req.field).map(|(a, _)| address_row(&a.name, &req.values))
        }
    };
    // saturate: a field outside a cost address has no values of an address to choose over
    let flat = flat.unwrap_or_default();
    let (scope, f) = request_scope(app, &form, req, &empty, &flat)?;
    let cache = Cache::new(ctx);
    let (target, conds, relaxed) = resolve(&cache, f, &scope, include_soft)?;
    let mut out = ListConds {
        relaxed,
        ..ListConds::default()
    };
    match &target {
        Target::Document(Some(t)) => out.doc_type = Some(t.clone()),
        Target::Catalog { catalog, subtype } => {
            out.catalog_type = Some(catalog.clone());
            out.catalog_subtype = subtype.clone();
        }
        Target::Document(None) | Target::Account | Target::Unknown | Target::None => {}
    }
    for c in &conds {
        out.add(&cache, &target, c)?;
    }
    Ok(out)
}

// =============================================================================================
// Links: clearing and filling
// =============================================================================================

/// Where a field lives: the header or a row of a table part.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) enum Loc {
    Header,
    Row(String, usize),
}

/// The table of the row of a location (`None` for the header).
fn table_of(loc: &Loc) -> Option<&str> {
    match loc {
        Loc::Row(t, _) => Some(t),
        Loc::Header => None,
    }
}

/// The index of the row of a location (`None` for the header).
fn row_index_of(loc: &Loc) -> Option<usize> {
    match loc {
        Loc::Row(_, i) => Some(*i),
        Loc::Header => None,
    }
}

/// Parses `goods[2].item` → (`Row("goods", 2)`, `item`); `counterparty` → header.
pub(crate) fn parse_path(path: &str) -> Option<(Loc, String)> {
    // saturate: a path without «data.» is the field itself
    let path = path.strip_prefix("data.").unwrap_or(path);
    match path.split_once('[') {
        None => Some((Loc::Header, path.to_string())),
        Some((table, rest)) => {
            let (idx, field) = rest.split_once("].")?;
            Some((
                Loc::Row(table.to_string(), idx.parse().ok()?),
                field.to_string(),
            ))
        }
    }
}

fn path_of(loc: &Loc, field: &str) -> String {
    match loc {
        Loc::Header => field.to_string(),
        Loc::Row(t, i) => format!("{t}[{i}].{field}"),
    }
}

/// Whether field `f` depends on the form value named `name` (or on the context key `name`:
/// `org`, `date`, `period`).
fn depends_on(f: &FieldMeta, name: &str) -> bool {
    f.choice.iter().any(|p| {
        p.source.form_field() == Some(name)
            || p.when
                .as_ref()
                .is_some_and(|c| c.comparisons().iter().any(|(f, _)| *f == name))
            || matches!(
                (&p.source, name),
                (
                    ChoiceSource::Context {
                        context: ChoiceContextKey::Org
                    },
                    "org"
                ) | (
                    ChoiceSource::Context {
                        context: ChoiceContextKey::Date
                    },
                    "date"
                ) | (
                    ChoiceSource::Context {
                        context: ChoiceContextKey::Period
                    },
                    "date" | "period"
                )
            )
    }) || f.fill_from.iter().any(|r| r.field == name)
        || f.derive
            .as_ref()
            .is_some_and(|d| d.from.iter().any(|s| s == name))
        || f.subconto_of
            .as_ref()
            .is_some_and(|s| s.account_field == name)
        || f.ref_type_of.as_deref() == Some(name)
}

/// The values of a form being linked.
struct FormValues<'v> {
    header: &'v mut Row,
    tables: &'v mut IndexMap<String, Vec<Row>>,
}

impl FormValues<'_> {
    fn get(&self, loc: &Loc, field: &str) -> Option<&Value> {
        match loc {
            Loc::Header => self.header.get(field),
            Loc::Row(t, i) => self.tables.get(t)?.get(*i)?.get(field),
        }
        .filter(|v| !blank(v))
    }
    /// Stamps a value that a rule derived (`derived::write_derived`): the value, its stamp and no
    /// manual mark (the presentation was set together with the value).
    fn stamp(&mut self, loc: &Loc, f: &FieldMeta, value: &Value) {
        let row = match loc {
            Loc::Header => Some(&mut *self.header),
            Loc::Row(t, i) => self.tables.get_mut(t).and_then(|rows| rows.get_mut(*i)),
        };
        if let Some(row) = row {
            let key = format!("{}$", f.name);
            let repr = row.remove(&key);
            let part = f.derive.as_ref().is_some_and(|d| d.part.is_some());
            super::derived::write_derived(row, f, value.clone());
            // The presentation of a whole value is kept. A derived part changes the value, so its
            // presentation is dropped.
            if let Some(r) = repr.filter(|_| !part) {
                row.insert(key, r);
            }
        }
    }

    /// The value of the whole field at `loc` (with a derived part set into it).
    fn whole(&self, loc: &Loc, field: &str) -> Option<Value> {
        self.get(loc, field).cloned()
    }

    /// Removes a derived value that its rule no longer gives.
    fn clear_derived(&mut self, loc: &Loc, f: &FieldMeta) {
        let row = match loc {
            Loc::Header => Some(&mut *self.header),
            Loc::Row(t, i) => self.tables.get_mut(t).and_then(|rows| rows.get_mut(*i)),
        };
        if let Some(row) = row {
            super::derived::clear_derived(row, f);
        }
    }

    /// Marks a derived field typed by hand: it keeps its value.
    fn mark_manual(&mut self, loc: &Loc, f: &FieldMeta) {
        let row = match loc {
            Loc::Header => Some(&mut *self.header),
            Loc::Row(t, i) => self.tables.get_mut(t).and_then(|rows| rows.get_mut(*i)),
        };
        if let Some(row) = row {
            super::derived::mark_typed(row, f);
        }
    }

    fn set(&mut self, loc: &Loc, field: &str, value: Option<Value>, repr: Option<String>) {
        let row = match loc {
            Loc::Header => Some(&mut *self.header),
            Loc::Row(t, i) => self.tables.get_mut(t).and_then(|rows| rows.get_mut(*i)),
        };
        let Some(row) = row else { return };
        let key = format!("{field}$");
        match value {
            None => {
                row.remove(field);
                row.remove(&key);
            }
            Some(v) => {
                row.insert(field.to_string(), v);
                match repr {
                    Some(r) => row.insert(key, Value::String(r)),
                    None => row.remove(&key),
                };
            }
        }
    }
}

/// Up to `limit` values satisfying the strict conditions of `f` (for `autoFill`).
fn candidates(
    cache: &Cache<'_>,
    f: &FieldMeta,
    scope: &Scope<'_>,
    limit: usize,
) -> Result<Vec<Value>> {
    let (target, conds, _) = resolve(cache, f, scope, false)?;
    let mut lc = ListConds::default();
    for c in &conds {
        lc.add(cache, &target, c)?;
    }
    if lc.nothing {
        return Ok(Vec::new());
    }
    let app = cache.app();
    let pool: Vec<Value> = match &target {
        Target::Catalog { catalog, subtype } => {
            let org = if target.org_scoped(app) { lc.org } else { None };
            if target.org_scoped(app) && org.is_none() {
                return Ok(Vec::new());
            }
            cache
                .ctx
                .catalog_items(catalog, org.as_ref())?
                .into_iter()
                .filter(|i| subtype.is_none() || i.subtype == *subtype)
                .filter(|i| lc.ids.as_ref().is_none_or(|ids| ids.contains(&i.id)))
                .map(|i| Value::String(i.id.to_string()))
                .collect()
        }
        Target::Document(Some(t)) => {
            let Some(org) = lc.org else {
                return Ok(Vec::new());
            };
            let filter = DocFilter {
                org: Some(org),
                types: Some(vec![t.clone()]),
                status: lc.status,
                to: lc.date_to,
                include_deleted: Some(false),
                ..DocFilter::default()
            };
            cache
                .ctx
                .all_documents(&filter)?
                .into_iter()
                .map(|d| Value::String(d.id.to_string()))
                .collect()
        }
        Target::Document(None) | Target::Account | Target::Unknown | Target::None => {
            return Ok(Vec::new());
        }
    };
    let mut out = Vec::new();
    'pool: for v in pool {
        for c in &conds {
            if !check(cache, c, &v)?.0 {
                continue 'pool;
            }
        }
        out.push(v);
        if out.len() >= limit {
            break;
        }
    }
    Ok(out)
}

/// Whether a strict condition of `f` reads a form field that is still blank (the contract before
/// the counterparty is chosen). `autoFill` waits for it, just as 1C takes the «основний договір»
/// only for a chosen owner. Otherwise the only contract of the organization would be filled in and
/// would then fill the counterparty through `fillFrom`.
fn owner_blank(f: &FieldMeta, scope: &Scope<'_>) -> bool {
    f.choice.iter().any(|p| {
        p.strict
            && p.when.as_ref().is_none_or(|w| scope.holds(w))
            && p.source
                .form_field()
                .is_some_and(|src| scope.get(src).is_none())
    })
}

/// One change made by the links (for `choice.links.calculate`).
struct Applied {
    loc: Loc,
    field: String,
    value: Option<Value>,
    repr: Option<String>,
}

/// The algorithm of choice over a form. Returns notices and the changes made.
fn apply_links_form(
    cache: &Cache<'_>,
    form: &FormMeta<'_>,
    values: &mut FormValues<'_>,
    context: &dyn Fn(&Row) -> Context,
    changed: &[String],
    previous: &Row,
    row_label: &dyn Fn(&str, usize) -> String,
) -> Result<(Vec<FieldError>, Vec<Applied>)> {
    // A derived field that the accountant typed is manual from now on; one that they cleared is
    // derived again (`derived::mark_changed`).
    super::derived::mark_changed(
        form.header,
        form.tables,
        values.header,
        values.tables,
        changed,
    );
    let mut queue: std::collections::VecDeque<(Loc, String)> =
        changed.iter().filter_map(|p| parse_path(p)).collect();
    let mut touched: HashSet<(Loc, String)> = queue.iter().cloned().collect();
    let mut notices = Vec::new();
    let mut applied: Vec<Applied> = Vec::new();
    let mut steps = 0usize;
    while let Some((xloc, x)) = queue.pop_front() {
        steps += 1;
        if steps > 10_000 {
            break;
        }
        // The fields the new value of X fills (`EnumValue::sets`: «Операційна оренда —
        // орендар» → «Вид договору» = «З постачальником»), in the same list as X.
        let (list, xmeta) = match &xloc {
            Loc::Header => (Some(form.header), form.field(None, &x)),
            Loc::Row(t, _) => (
                form.table(t).map(|tm| tm.fields.as_slice()),
                form.field(Some(t.as_str()), &x),
            ),
        };
        let sets = xmeta
            .zip(values.get(&xloc, &x))
            .and_then(|(f, v)| {
                f.enum_values
                    .as_ref()?
                    .iter()
                    .find(|e| e.value == text(v))
                    .map(|e| e.sets.clone())
            })
            // saturate: no restrictions means none
            .unwrap_or_default();
        for (target, set) in sets {
            let Some(tf) = list.and_then(|l| l.iter().find(|f| f.name == target)) else {
                continue;
            };
            let key = (xloc.clone(), target.clone());
            if touched.contains(&key)
                || values
                    .get(&xloc, &target)
                    .is_some_and(|cur| text(cur) == text(&set))
            {
                continue;
            }
            let repr = tf
                .enum_values
                .iter()
                .flatten()
                .find(|e| e.value == text(&set))
                .map(|e| e.label.clone());
            values.set(&xloc, &target, Some(set.clone()), repr.clone());
            applied.push(Applied {
                loc: xloc.clone(),
                field: target.clone(),
                value: Some(set),
                repr,
            });
            touched.insert(key);
            queue.push_back((xloc.clone(), target));
        }
        // The dependents of X: for a header X, the header fields and every row; for a row X, the
        // same row.
        let mut deps: Vec<(Loc, &FieldMeta, &[FieldMeta])> = Vec::new();
        match &xloc {
            Loc::Header => {
                for f in form.header.iter().filter(|f| depends_on(f, &x)) {
                    deps.push((Loc::Header, f, form.header));
                }
                for t in form.tables {
                    if t.fields.iter().any(|f| f.name == x) {
                        continue; // the row's own field shadows the header one
                    }
                    // saturate: a table missing from the values has no rows
                    let n = values.tables.get(&t.name).map_or(0, Vec::len);
                    for i in 0..n {
                        for f in t.fields.iter().filter(|f| depends_on(f, &x)) {
                            deps.push((Loc::Row(t.name.clone(), i), f, &t.fields));
                        }
                    }
                }
            }
            Loc::Row(tname, i) => {
                if let Some(t) = form.table(tname) {
                    for f in t.fields.iter().filter(|f| depends_on(f, &x)) {
                        deps.push((Loc::Row(tname.clone(), *i), f, &t.fields));
                    }
                }
            }
        }
        for (loc, f, fields) in deps {
            let key = (loc.clone(), f.name.clone());
            if touched.contains(&key) {
                continue;
            }
            // Evaluate in the scope of the current values.
            let header_snapshot = values.header.clone();
            let row_snapshot = match &loc {
                Loc::Row(t, i) => values.tables.get(t).and_then(|r| r.get(*i)).cloned(),
                Loc::Header => None,
            };
            let ctx = context(&header_snapshot);
            let scope = Scope {
                ctx,
                header: &header_snapshot,
                row: row_snapshot.as_ref().map(|r| (r, fields)),
                fields,
            };
            if !scope.visible(f) {
                continue; // hidden fields are left as they are
            }
            // A derived field follows its source until it is set by hand.
            if f.derive.is_some() {
                let tables_snapshot = values.tables.clone();
                // saturate: a header field: its map is the header
                let map = row_snapshot.as_ref().unwrap_or(&header_snapshot);
                let forced = {
                    let fs = super::derived::DeriveScope {
                        form: form.code,
                        id: None,
                        org: scope.ctx.org,
                        based_on: scope.ctx.based_on,
                        date: scope.ctx.date,
                        header: &header_snapshot,
                        row: row_snapshot.as_ref(),
                        row_index: row_index_of(&loc),
                        table: table_of(&loc),
                        code: None,
                        tables: Some(&tables_snapshot),
                        field: &f.name,
                    };
                    super::derived::forced_value(&cache.ctx, f, &fs)?
                };
                if forced.is_none() && super::derived::is_manual_slot(map, f) {
                    continue;
                }
                let ds = super::derived::DeriveScope {
                    form: form.code,
                    // The derive pass of the following recalculation knows the id.
                    id: None,
                    org: scope.ctx.org,
                    based_on: scope.ctx.based_on,
                    date: scope.ctx.date,
                    header: &header_snapshot,
                    row: row_snapshot.as_ref(),
                    row_index: row_index_of(&loc),
                    table: table_of(&loc),
                    code: None,
                    tables: Some(&tables_snapshot),
                    field: &f.name,
                };
                let derived_value = match forced {
                    Some(v) => Some(v),
                    None => super::derived::derive_value(&cache.ctx, f, &ds)?,
                };
                // No value now: a value that the rule gave before and nobody has touched since is
                // removed (the same rule as in the derive pass); otherwise the field is filled like
                // any other (the only contract of the counterparty, `autoFill`) until its rule
                // gives a value.
                if derived_value.is_none() && super::derived::untouched(map, f) {
                    values.clear_derived(&loc, f);
                    applied.push(Applied {
                        loc: loc.clone(),
                        field: f.name.clone(),
                        value: values.whole(&loc, &f.name),
                        repr: None,
                    });
                    touched.insert(key);
                    queue.push_back((loc, f.name.clone()));
                    continue;
                }
                if let Some(v) = derived_value {
                    // A forced value overwrites a typed one; otherwise the rule of the derive pass
                    // applies: if equal, stamp it; if untouched (equal to its stamp), follow the
                    // source; if typed (no stamp or another value), it is manual. A value that
                    // breaks a strict condition of the field (an account in a currency other than
                    // that of the contract) is not a choice worth keeping: the rule replaces it.
                    let broken = match values.get(&loc, &f.name) {
                        Some(current) if f.derive.as_ref().is_some_and(|d| d.part.is_none()) => {
                            violations(cache, f, &scope, current, false)?
                                .iter()
                                .any(|v| v.strict)
                        }
                        _ => false,
                    };
                    let forced_now = super::derived::forced_value(&cache.ctx, f, &ds)?.is_some();
                    let judged = if forced_now {
                        if super::derived::slot_value(map, f).is_some_and(|c| text(c) == text(&v)) {
                            super::derived::Judgement::Same
                        } else {
                            super::derived::Judgement::Follow
                        }
                    } else if broken {
                        super::derived::Judgement::Follow
                    } else {
                        super::derived::judge(map, f, &v)
                    };
                    match judged {
                        super::derived::Judgement::Same => {
                            values.stamp(&loc, f, &v);
                            continue;
                        }
                        super::derived::Judgement::Typed => {
                            values.mark_manual(&loc, f);
                            continue;
                        }
                        super::derived::Judgement::Follow => {}
                    }
                    // A derived part: the whole value with the part set, its presentation by the
                    // form.
                    let part = f.derive.as_ref().is_some_and(|d| d.part.is_some());
                    let repr = if part {
                        None
                    } else {
                        let repr = derived_repr(cache, f, &v);
                        values.set(&loc, &f.name, Some(v.clone()), repr.clone());
                        repr
                    };
                    values.stamp(&loc, f, &v);
                    applied.push(Applied {
                        loc: loc.clone(),
                        field: f.name.clone(),
                        value: values.whole(&loc, &f.name),
                        repr,
                    });
                    touched.insert(key);
                    queue.push_back((loc, f.name.clone()));
                    continue;
                }
            }
            let label_prefix = match &loc {
                Loc::Row(t, i) => form
                    .table(t)
                    .map(|tm| format!("{}: ", row_label(&tm.label, *i))),
                Loc::Header => None,
            };
            let mut changed_here = false;
            // The notice of a cleared value, rewritten when the field is filled again below.
            let mut cleared: Option<(usize, String, Value)> = None;
            if let Some(current) = values.get(&loc, &f.name).cloned() {
                let broken: Vec<Violation> = violations(cache, f, &scope, &current, false)?
                    .into_iter()
                    .filter(|v| v.strict)
                    .collect();
                if let Some(v) = broken.first() {
                    values.set(&loc, &f.name, None, None);
                    let own = format!("Поле «{}»: ", f.label);
                    let reason = match v.message.strip_prefix(&own) {
                        Some(rest) => rest.to_string(),
                        None => lowercase_first(&v.message),
                    };
                    let text = format!("Поле «{}» очищено: {reason}", f.label);
                    notices.push(
                        crate::platform::notice::Notice::new(
                            crate::platform::notices::PlatformNotice::FieldClearedByLink,
                            with_row_prefix(label_prefix.as_deref(), text),
                        )
                        .at(path_of(&loc, &f.name))
                        .into_field_error(),
                    );
                    cleared = Some((notices.len() - 1, v.message.clone(), current.clone()));
                    applied.push(Applied {
                        loc: loc.clone(),
                        field: f.name.clone(),
                        value: None,
                        repr: None,
                    });
                    changed_here = true;
                }
            }
            // A value still taken from the object chosen before the change (`previous` of the
            // header field X) follows the new one, like a blank field; a typed one stays.
            let derived = loc == Loc::Header
                && xloc == Loc::Header
                && match (
                    values.get(&loc, &f.name),
                    previous.get(&x).filter(|v| !blank(v)),
                ) {
                    (Some(current), Some(old)) => {
                        let mut same = false;
                        for r in f.fill_from.iter().filter(|r| r.field == x) {
                            if let Some(obj) = cache.obj(&text(old))?
                                && obj.attr(&r.attr).is_some_and(|v| text(v) == text(current))
                            {
                                same = true;
                                break;
                            }
                        }
                        same
                    }
                    _ => false,
                };
            if values.get(&loc, &f.name).is_none() || derived {
                let mut filled: Option<Value> = None;
                for r in f.fill_from.iter().filter(|r| r.field == x) {
                    let Some(src) = scope.get(&x) else { continue };
                    let Some(obj) = cache.obj(&text(src))? else {
                        continue;
                    };
                    let Some(v) = obj.attr(&r.attr).filter(|v| !blank(v)).cloned() else {
                        continue;
                    };
                    if violations(cache, f, &scope, &v, false)?
                        .iter()
                        .all(|v| !v.strict)
                    {
                        filled = Some(v);
                        break;
                    }
                }
                if filled.is_none()
                    && f.auto_fill
                    && f.kind == FieldKind::Ref
                    && !owner_blank(f, &scope)
                {
                    let mut c = candidates(cache, f, &scope, 2)?;
                    if c.len() == 1 {
                        filled = c.pop();
                    }
                }
                if let Some(v) = filled {
                    let repr = Some(cache.repr(&text(&v)));
                    if let Some((i, message, old)) = &cleared {
                        // Cleared and filled in the same pass (the only contract of the new
                        // counterparty): the notice says what was put there instead of advising the
                        // accountant to choose what is already chosen.
                        // saturate: a field without a presentation shows it as empty
                        let new = repr.clone().unwrap_or_default();
                        let text =
                            replaced_notice(&f.label, message, &cache.repr(&text(old)), &new);
                        notices[*i].message = with_row_prefix(label_prefix.as_deref(), text);
                    }
                    values.set(&loc, &f.name, Some(v.clone()), repr.clone());
                    applied.push(Applied {
                        loc: loc.clone(),
                        field: f.name.clone(),
                        value: Some(v),
                        repr,
                    });
                    changed_here = true;
                }
            }
            if changed_here {
                touched.insert(key);
                queue.push_back((loc, f.name.clone()));
            }
        }
    }
    Ok((notices, applied))
}

/// The presentation of a derived value: the label of an option, the name of a chosen object.
fn derived_repr(cache: &Cache<'_>, f: &FieldMeta, v: &Value) -> Option<String> {
    if f.kind == FieldKind::Ref {
        Some(cache.repr(&text(v)))
    } else {
        f.enum_values
            .iter()
            .flatten()
            .find(|e| e.value == text(v))
            .map(|e| e.label.clone())
    }
}

/// `Товари, рядок 2: ` + the notice with a lowercase first letter; header notices as they are.
fn with_row_prefix(prefix: Option<&str>, text: String) -> String {
    match prefix {
        Some(p) => format!("{p}{}", lowercase_first(&text)),
        None => text,
    }
}

/// `«name»`, unless the name already carries its own quotes (`ТОВ «Солодкий світ»`).
fn quoted(name: &str) -> String {
    let name = name.trim();
    if name.contains(['«', '»', '"', '“', '”', '„']) {
        name.to_string()
    } else {
        format!("«{name}»")
    }
}

/// The reason for a violation without the advice to choose another value: «Договір «О-1» укладено з
/// іншим контрагентом. Оберіть договір контрагента …» → «Договір «О-1» укладено з іншим
/// контрагентом». `None` if the advice cannot be separated from the reason.
fn reason_without_advice(message: &str) -> Option<String> {
    const SEPARATORS: &[&str] = &[". ", "; ", " — ", ": ", ", "];
    let advice = |rest: &str| rest.starts_with("Оберіть") || rest.starts_with("оберіть");
    let mut reason = message;
    for sep in SEPARATORS {
        // The first separator of this kind followed by the advice; `at` is a char boundary.
        let head = message.match_indices(sep).find_map(|(at, _)| {
            let (head, tail) = message.split_at_checked(at)?;
            advice(tail.strip_prefix(sep)?).then_some(head)
        });
        if let Some(head) = head
            && head.len() < reason.len()
        {
            reason = head;
        }
    }
    let reason = reason.trim().trim_end_matches('.').trim_end();
    (!reason.is_empty() && !reason.to_lowercase().contains("оберіть")).then(|| reason.to_string())
}

/// The notice for a value cleared and filled again by `fillFrom` / `autoFill` in the same pass:
/// «Договір «О-1» укладено з іншим контрагентом — замінено на «Договір № З-1»».
fn replaced_notice(label: &str, message: &str, old: &str, new: &str) -> String {
    match reason_without_advice(message) {
        Some(reason) => format!("{reason} — замінено на {}", quoted(new)),
        None => format!(
            "Поле «{label}»: {} не відповідає умовам вибору — замінено на {}",
            quoted(old),
            quoted(new)
        ),
    }
}

fn row_label(table_label: &str, index: usize) -> String {
    format!("{table_label}, рядок {}", index + 1)
}

/// `doc.recalculate {changed}` / `doc.new`: clears and fills dependent fields and returns notices
/// («Поле «Договір» очищено: …»; if the only fitting value is filled in right away, «Договір «О-1»
/// укладено з іншим контрагентом — замінено на «З-1»»). Without `changed` nothing happens (saved
/// data is never changed silently).
pub fn apply_links_document(
    ctx: &ReadCtx<'_>,
    doc: &mut Document,
    changed: &[String],
) -> Result<Vec<FieldError>> {
    if changed.is_empty() {
        return Ok(Vec::new());
    }
    let app = ctx.app();
    let form = form_meta(app, &ChoiceForm::Document(doc.doc_type.clone()))?;
    let cache = Cache::new(ctx);
    let base = Context::of_document(doc);
    let context = |header: &Row| Context {
        // saturate(input): a damaged period of the header is no period (the field is checked when saved)
        period: header.get_period("period").ok().flatten().or(base.period),
        ..base
    };
    let mut values = FormValues {
        header: &mut doc.header,
        tables: &mut doc.tables,
    };
    let (notices, _) = apply_links_form(
        &cache,
        &form,
        &mut values,
        &context,
        changed,
        &Row::new(),
        &row_label,
    )?;
    Ok(notices)
}

/// Splits the table parts of a catalog item out of `data` (they live in `data.<table>`).
fn take_tables(form: &FormMeta<'_>, data: &mut Row) -> IndexMap<String, Vec<Row>> {
    let mut tables = IndexMap::new();
    for t in form.tables {
        if let Some(Value::Array(rows)) = data.remove(&t.name) {
            tables.insert(
                t.name.clone(),
                rows.into_iter()
                    // saturate: a row that is not an object is an empty row
                    .map(|r| r.as_object().cloned().unwrap_or_default())
                    .collect(),
            );
        }
    }
    tables
}

/// `choice.links.calculate` for catalog items and report params: the field links of `values` after
/// the user changed `changed` (paths relative to `values`). `previous` holds the values of the
/// changed header fields before the change: a field still filled from the previously chosen object
/// follows the new one. The values of a catalog item form may carry its standard `code` and `name`.
///
/// A catalog item form also gets what saving would write, without saving:
/// * the read-only fields that the type and its extensions compute (`fill`, `card_preview`), such
///   as «Рахунок зносу» of a fixed asset after «Рахунок обліку», or «МФО банку» after the IBAN;
///   `id` is the stored item being edited (its own `fill` may read it), `None` for a new one;
/// * the name that a filling link of the type gives (`nameFillFrom`: the full name of an employee
///   from the chosen person, change path `name`) and the state of `name` (`fieldStates.name`:
///   read-only while the link gives it, editable again once its field is cleared) when `changed`
///   touches the field of a link.
pub fn links(
    ctx: &dyn crate::InteractiveReads,
    req: &ChoiceRequest,
    id: Option<Id>,
    changed: &[String],
    previous: &Row,
) -> Result<LinksResult> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let app = ctx.app();
    let form = form_meta(app, &req.form)?;
    if matches!(form.kind, FormKind::Document | FormKind::Policy) {
        return Err(Error::field(
            "form",
            "Зв'язки полів документа застосовує «doc.recalculate» з параметром «changed»; для облікової політики зв'язків немає",
        ));
    }
    let cache = Cache::new(ctx);
    let mut header = req.values.clone();
    let mut tables = take_tables(&form, &mut header);
    let today = app.today();
    let (org, date) = (req.org, req.date);
    let kind = form.kind;
    let context = |h: &Row| match kind {
        FormKind::Catalog => {
            let mut c = Context::of_catalog(&form, h, org, today);
            if c.org.is_none() {
                c.org = org;
            }
            c
        }
        // A document and the policy are refused above.
        FormKind::Report | FormKind::Register | FormKind::Document | FormKind::Policy => {
            Context::of_report(h, org, date)
        }
    };
    let mut values = FormValues {
        header: &mut header,
        tables: &mut tables,
    };
    let (notices, applied) = apply_links_form(
        &cache,
        &form,
        &mut values,
        &context,
        changed,
        previous,
        &row_label,
    )?;
    // The derived fields of a card that are not manual: a source outside the changed field (the
    // card it reads) may have changed too.
    let derived = if kind == FormKind::Catalog {
        let c = context(values.header);
        let stored = match id {
            Some(id) => ctx.catalog_item_opt(&id)?,
            None => None,
        };
        let stored_tables = stored.as_ref().map(|s| {
            let mut data = s.data.clone();
            take_tables(&form, &mut data)
        });
        // The code in the form, or else that of the stored card.
        let card_code = values
            .header
            .get("code")
            .and_then(Value::as_str)
            .map(str::to_string)
            .or_else(|| stored.as_ref().map(|s| s.code.clone()))
            .filter(|c| !c.is_empty());
        super::derived::derive_form(
            ctx,
            super::derived::FormOf {
                form: form.code,
                id,
                based_on: c.based_on,
                org: c.org,
                date: c.date,
                code: card_code.as_deref(),
            },
            form.header,
            form.tables,
            values.header,
            values.tables,
            super::derived::StoredForm::of_card(
                stored.as_ref().map(|s| &s.data),
                stored_tables.as_ref(),
            ),
        )?
    } else {
        Vec::new()
    };
    // The last change of a path wins.
    let mut changes: Vec<LinkChange> = Vec::new();
    let mut push = |change: LinkChange| {
        changes.retain(|c| c.path != change.path);
        changes.push(change);
    };
    for a in applied {
        push(LinkChange {
            path: path_of(&a.loc, &a.field),
            // saturate: an assignment without a value clears the field (null)
            value: a.value.unwrap_or(Value::Null),
            repr: a.repr,
        });
    }
    for d in derived {
        let meta = match parse_path(&d.path) {
            Some((Loc::Header, f)) => form.field(None, &f),
            Some((Loc::Row(t, _), f)) => form.field(Some(t.as_str()), &f),
            None => None,
        };
        push(LinkChange {
            repr: meta.and_then(|m| derived_repr(&cache, m, &d.value)),
            path: d.path,
            value: d.value,
        });
    }
    // The manual marks and stamps of the card and of its rows, as the form must send them back;
    // only those that differ from what the form sent.
    if super::derived::has_derived(form.header, form.tables) {
        let mut sent = req.values.clone();
        let sent_tables = take_tables(&form, &mut sent);
        for key in [super::derived::MANUAL, super::derived::DERIVED] {
            if header.get(key) != sent.get(key) {
                push(LinkChange {
                    path: key.into(),
                    // saturate: a key the card no longer has is cleared (null)
                    value: header.get(key).cloned().unwrap_or(Value::Null),
                    repr: None,
                });
            }
            for t in form.tables {
                if !t.fields.iter().any(|f| f.derive.is_some()) {
                    continue;
                }
                for (i, row) in tables.get(&t.name).into_iter().flatten().enumerate() {
                    let before = sent_tables.get(&t.name).and_then(|r| r.get(i));
                    if row.get(key) != before.and_then(|r| r.get(key)) {
                        push(LinkChange {
                            path: format!("{}[{i}].{key}", t.name),
                            // saturate: a key the row no longer has is cleared (null)
                            value: row.get(key).cloned().unwrap_or(Value::Null),
                            repr: None,
                        });
                    }
                }
            }
        }
    }
    let mut field_states = crate::field_states::FieldStates::new();
    if let ChoiceForm::Catalog(t) = &req.form
        && let Some(meta) = app.catalog_meta(t)
    {
        for c in card_preview(ctx, meta, id, &header, &tables)? {
            push(c);
        }
        // Show «Змінено вручну» under the manual derived fields immediately.
        field_states.extend(crate::field_states::derived_card_states(
            &meta.fields,
            &meta.tables,
            &header,
            &tables,
        ));
        if meta
            .name_fill_from
            .iter()
            .any(|l| changed.iter().any(|c| c == &l.field))
        {
            let current = text_of(&header, "name");
            match crate::catalog::linked_name(ctx, meta, &header)? {
                Some((link, name)) => {
                    if name != current.trim() {
                        push(LinkChange {
                            path: "name".into(),
                            value: Value::String(name),
                            repr: None,
                        });
                    }
                    field_states.insert("name".into(), crate::catalog::name_link_state(meta, link));
                }
                // The field of the link is cleared: the name stays and can be typed again.
                None => {
                    field_states.insert(
                        "name".into(),
                        crate::field_states::FieldState {
                            read_only: Some(false),
                            ..crate::field_states::FieldState::default()
                        },
                    );
                }
            }
        }
    }
    Ok(LinksResult {
        changes,
        // Every link notice is from the platform notice catalogue (`apply_links_form`:
        // `FieldClearedByLink`; a filled value changes only its text).
        notices: crate::notice::Notices::made(notices),
        field_states,
    })
}

/// The text of `key` in a form row; empty if the form does not send the key.
fn text_of(row: &Row, key: &str) -> String {
    match row.get(key) {
        Some(v) => text(v),
        None => String::new(),
    }
}

/// The read-only fields of a catalog item form that saving computes (`fill` of the type and of its
/// extensions, [`crate::catalog::fill_card`] in [`crate::catalog::FillRun::Preview`]) and that
/// differ from `header` now, compared as `catalog.get` shows them (with the computed values,
/// [`crate::catalog::shown_data`]). The form shows them before saving, after a change
/// (`choice.links.calculate`) and in the template of a new item (`catalog.new`: the account of a
/// new fixed asset is 104 from the start, and its «Рахунок зносу» is filled in just as early). Only
/// the fields that are read-only in the metadata count: the user cannot type there, so nothing
/// typed is ever replaced. A field the user can type into, including a `computed` one without
/// `readOnly` (a `skipOnTab` column), is left to saving, as are the table parts.
pub(crate) fn card_preview(
    ctx: &dyn crate::InteractiveReads,
    meta: &CatalogTypeMeta,
    id: Option<Id>,
    header: &Row,
    tables: &IndexMap<String, Vec<Row>>,
) -> Result<Vec<LinkChange>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let shown: Vec<&FieldMeta> = meta
        .fields
        .iter()
        .filter(|f| f.read_only && !f.hidden && !f.service)
        .collect();
    if shown.is_empty() {
        return Ok(Vec::new());
    }
    let ty = ctx.app().catalog_type(&meta.code)?;
    let mut data = header.clone();
    let (name, code) = (text_of(&data, "name"), text_of(&data, "code"));
    data.remove("name");
    data.remove("code");
    crate::catalog::strip_display(&mut data);
    let before = data.clone();
    for (t, rows) in tables {
        data.insert(
            t.clone(),
            Value::Array(rows.iter().cloned().map(Value::Object).collect()),
        );
    }
    // The stored item being edited: its own `fill` may compare with it (the history of the
    // estimates of a fixed asset), so the form is that item with the changes applied.
    let mut item = match id {
        Some(id) => ctx
            .catalog_item_opt(&id)?
            .filter(|i| i.catalog_type == meta.code && !i.is_group),
        None => None,
    }
    .unwrap_or_else(|| {
        let mut i = CatalogItem::new(&meta.code, "");
        if let Some(id) = id {
            i.id = id;
        }
        i
    });
    item.name = name.trim().to_string();
    item.code = code.trim().to_string();
    item.data = data;
    // The organization of an org-scoped card mirrors `data.org`, as on a save
    // (`Catalogs::validate_item`): the steps of `fill` and the computed values read it.
    item.org = if meta.org_scoped {
        // saturate(input): a damaged organization of a half-typed form is the error of the save
        item.data.get_id("org").ok().flatten()
    } else {
        None
    };
    crate::catalog::fill_card(ctx, ty, &mut item, crate::catalog::FillRun::Preview)?;
    // What `catalog.get` would show after saving: the data with the computed values (the method of
    // the accounting policy for a card that has become 112). The form compares a value that the
    // card does not store with what it shows, so the value is not taken away.
    let after = match crate::catalog::shown_data(ctx, &item) {
        Ok(d) => d,
        Err(e) if crate::catalog::refuses_card(&e) => item.data.clone(),
        Err(e) => return Err(e),
    };
    let mut reprs = after.clone();
    ctx.enrich_row(&meta.fields, &mut reprs)?;
    let mut out = Vec::new();
    for f in shown {
        let (old, new) = (before.get(&f.name), after.get(&f.name));
        let same = match (old, new) {
            (None, None) => true,
            (Some(v), None) | (None, Some(v)) => blank(v),
            (Some(a), Some(b)) => a == b || (blank(a) && blank(b)),
        };
        if same {
            continue;
        }
        out.push(LinkChange {
            path: f.name.clone(),
            value: match new {
                Some(v) if !blank(v) => v.clone(),
                Some(_) | None => Value::Null,
            },
            repr: reprs
                .get(&format!("{}$", f.name))
                .and_then(Value::as_str)
                .map(str::to_string),
        });
    }
    Ok(out)
}

// =============================================================================================
// Save-time checks
// =============================================================================================

#[expect(
    clippy::too_many_arguments,
    reason = "the separate inputs of one step; grouping them is a separate refactor"
)]
fn validate_fields(
    cache: &Cache<'_>,
    fields: &[FieldMeta],
    scope: &Scope<'_>,
    values: &Row,
    prefix: &str,
    row_label: Option<&str>,
    as_errors: bool,
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    for f in fields {
        // A cost address with its parts: the parts are the fields of the address (its account, its
        // values by kind), checked over the address as a separate row.
        if f.kind == FieldKind::CostAddress
            && !f.parts.is_empty()
            && !f.read_only
            && scope.visible(f)
        {
            let flat = address_row(&f.name, values);
            let inner = Scope {
                ctx: scope.ctx,
                header: scope.header,
                row: Some((&flat, &f.parts)),
                fields: &f.parts,
            };
            validate_fields(
                cache,
                &f.parts,
                &inner,
                &flat,
                &format!("{prefix}{}.", f.name),
                row_label,
                as_errors,
                errors,
                warnings,
            )?;
            continue;
        }
        // The module fills read-only fields from another field (the tax rows of payroll from the
        // accrual rows). The source is checked, so a second message would only repeat it, and the
        // accountant cannot change these fields anyway.
        if !matches!(f.kind, FieldKind::Ref | FieldKind::Account)
            || f.read_only
            || !scope.visible(f)
        {
            continue;
        }
        let Some(v) = values.get(&f.name).filter(|v| !blank(v)) else {
            continue;
        };
        if f.choice.is_empty() && f.kind == FieldKind::Account {
            continue;
        }
        for viol in violations(cache, f, scope, v, true)? {
            let message = match row_label {
                Some(l) => format!("{l}: {}", lowercase_first(&viol.message)),
                None => viol.message,
            };
            let path = format!("{prefix}{}", f.name);
            // A rejection is an error of the field; a warning is a notice from the platform notice
            // catalogue (there is no warning without a code).
            let (e, out) = if viol.strict && as_errors {
                (FieldError::new(path, message), &mut *errors)
            } else {
                (
                    crate::notice::Notice::new(
                        crate::platform::notices::PlatformNotice::ChoiceConditionUnmet,
                        message,
                    )
                    .at(path)
                    .into_field_error(),
                    &mut *warnings,
                )
            };
            if !out.iter().any(|o| o.field == e.field) {
                out.push(e);
            }
        }
    }
    Ok(())
}

/// The cost address `name` of `values` as a row of its parts: `account` and `analytics.<код виду>`
/// ([`crate::meta::address_part_name`]). A form of the client may give the parts flat
/// (`<name>.account`, `<name>.analytics.<код>`), and those are taken as well.
fn address_row(name: &str, values: &Row) -> Row {
    let mut out = Row::new();
    if let Some(Value::Object(a)) = values.get(name) {
        if let Some(v) = a.get(crate::meta::ADDRESS_ACCOUNT) {
            out.insert(crate::meta::ADDRESS_ACCOUNT.to_string(), v.clone());
        }
        if let Some(Value::Object(block)) = a.get("analytics") {
            for (kind, v) in block {
                out.insert(crate::meta::address_part_name(kind), v.clone());
            }
        }
    }
    let flat = format!("{name}.");
    for (k, v) in values {
        if let Some(part) = k.strip_prefix(&flat) {
            out.insert(part.to_string(), v.clone());
        }
    }
    out
}

/// The address field and its part named by `name` (`expense.analytics.expense_item`) among
/// `fields`.
fn address_part<'a>(fields: &'a [FieldMeta], name: &str) -> Option<(&'a FieldMeta, &'a FieldMeta)> {
    let (address, part) = name.split_once('.')?;
    let a = fields
        .iter()
        .find(|f| f.name == address && f.kind == FieldKind::CostAddress)?;
    a.parts.iter().find(|p| p.name == part).map(|p| (a, p))
}

/// Save-time checks: strict violations → `errors` when `as_errors`, else → `warnings`;
/// soft ones always → `warnings`. One message per field (the first broken condition).
pub fn validate_document(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    as_errors: bool,
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    let cache = Cache::new(ctx);
    let context = Context::of_document(doc);
    let scope = Scope {
        ctx: context,
        header: &doc.header,
        row: None,
        fields: &meta.fields,
    };
    validate_fields(
        &cache,
        &meta.fields,
        &scope,
        &doc.header,
        "",
        None,
        as_errors,
        errors,
        warnings,
    )?;
    for t in &meta.tables {
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            let scope = Scope {
                ctx: context,
                header: &doc.header,
                row: Some((row, &t.fields)),
                fields: &t.fields,
            };
            validate_fields(
                &cache,
                &t.fields,
                &scope,
                row,
                &format!("{}[{i}].", t.name),
                Some(&row_label(&t.label, i)),
                as_errors,
                errors,
                warnings,
            )?;
        }
    }
    Ok(())
}

/// Whether the header field `field` of `doc` is shown and `value` satisfies its strict conditions
/// (the soft ones are hints). A rule that fills a blank field itself checks this before it puts a
/// value (`crate::meta::FieldMeta::fill_on_save`), so that it never puts one that posting would
/// reject.
pub fn header_value_fits(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    field: &str,
    value: &Value,
) -> Result<bool> {
    let Some(meta) = ctx.app().document_meta(&doc.doc_type) else {
        return Ok(false);
    };
    let Some(f) = meta.fields.iter().find(|f| f.name == field) else {
        return Ok(false);
    };
    let cache = Cache::new(ctx);
    let scope = Scope {
        ctx: Context::of_document(doc),
        header: &doc.header,
        row: None,
        fields: &meta.fields,
    };
    if !scope.visible(f) {
        return Ok(false);
    }
    Ok(violations(&cache, f, &scope, value, true)?
        .iter()
        .all(|v| !v.strict))
}

/// Save-time checks of a catalog item (paths `data.<field>`, `data.<table>[i].<field>`):
/// strict violations are errors, soft ones warnings. Groups are not checked.
pub fn validate_catalog_item(
    ctx: &ReadCtx<'_>,
    item: &CatalogItem,
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    let app = ctx.app();
    if item.is_group {
        return Ok(());
    }
    // A card of a type no module of the build declares (a module over the books it lacks): read as
    // stored, no parameters of choice to check.
    if app.catalog_meta(&item.catalog_type).is_none() {
        return Ok(());
    }
    let form = form_meta(app, &ChoiceForm::Catalog(item.catalog_type.clone()))?;
    let cache = Cache::new(ctx);
    let mut header = item.data.clone();
    let tables = take_tables(&form, &mut header);
    let context = Context::of_catalog(&form, &header, item.org, app.today());
    let scope = Scope {
        ctx: context,
        header: &header,
        row: None,
        fields: form.header,
    };
    validate_fields(
        &cache,
        form.header,
        &scope,
        &header,
        "data.",
        None,
        true,
        errors,
        warnings,
    )?;
    for t in form.tables {
        for (i, row) in tables.get(&t.name).into_iter().flatten().enumerate() {
            let scope = Scope {
                ctx: context,
                header: &header,
                row: Some((row, &t.fields)),
                fields: &t.fields,
            };
            validate_fields(
                &cache,
                &t.fields,
                &scope,
                row,
                &format!("data.{}[{i}].", t.name),
                Some(&row_label(&t.label, i)),
                true,
                errors,
                warnings,
            )?;
        }
    }
    Ok(())
}

/// Strict violations of report params (paths `params.<name>`); soft ones are not reported.
pub fn validate_report_params(
    ctx: &ReadCtx<'_>,
    code: &str,
    params: &Value,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let app = ctx.app();
    let Some(meta) = app.report_meta(code) else {
        return Ok(());
    };
    let empty = Row::new();
    // saturate: params that are not an object are empty
    let values = params.as_object().unwrap_or(&empty);
    let cache = Cache::new(ctx);
    let scope = Scope {
        ctx: Context::of_report(values, None, None),
        header: values,
        row: None,
        fields: &meta.params,
    };
    let mut warnings = Vec::new();
    validate_fields(
        &cache,
        &meta.params,
        &scope,
        values,
        "params.",
        None,
        true,
        errors,
        &mut warnings,
    )
}

/// Strict violations of the choice conditions of the options of a section of the accounting policy
/// (`policy.set`; paths `<prefix>.<name>`). An account option that the postings go to must have no
/// subaccounts (`$leaf`): an account with subaccounts is rejected when the policy is written, not
/// when a document is posted. Only an option that declares its conditions is checked; an element of
/// a list (`FieldMeta::multiple`) is checked by the conditions of the field. Soft violations go to
/// `warnings`. `at` is the organization and the first day of the edition.
pub fn validate_policy_options(
    ctx: &ReadCtx<'_>,
    fields: &[FieldMeta],
    values: &Row,
    prefix: &str,
    at: (Id, NaiveDate),
    errors: &mut Vec<FieldError>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    let declared: Vec<FieldMeta> = fields
        .iter()
        .filter(|f| !f.choice.is_empty())
        .cloned()
        .collect();
    if declared.is_empty() {
        return Ok(());
    }
    let cache = Cache::new(ctx);
    let (org, date) = at;
    let scope = Scope {
        ctx: Context {
            org: Some(org),
            date: Some(date),
            period: Some(Period::of(date)),
            based_on: None,
        },
        header: values,
        row: None,
        fields,
    };
    for f in &declared {
        let items: Vec<&Value> = match values.get(&f.name) {
            Some(Value::Array(items)) if f.multiple => items.iter().collect(),
            Some(v) => vec![v],
            None => continue,
        };
        for v in items.into_iter().filter(|v| !blank(v)) {
            let mut one = Row::new();
            one.insert(f.name.clone(), v.clone());
            let mut single = f.clone();
            single.multiple = false;
            validate_fields(
                &cache,
                std::slice::from_ref(&single),
                &scope,
                &one,
                &format!("{prefix}."),
                None,
                true,
                errors,
                warnings,
            )?;
        }
    }
    Ok(())
}

// =============================================================================================
// A new item from a picker
// =============================================================================================

/// A new item of a catalog created from a picker ([`new_item`]): its data and the values the
/// picker allows for its `enum` fields.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NewItemTemplate {
    pub data: Row,
    /// `enum` field → the values the strict conditions of the picker allow, in the order of
    /// the field's metadata (`fieldStates.<field>.options` of `catalog.new`).
    pub options: IndexMap<String, Vec<String>>,
}

/// `data` of a new item of `catalog_type` created from a picker (`catalog.new`); nothing is
/// saved. See [`new_item`], which also gives the narrowed options of the `enum` fields.
pub fn new_item_data(
    ctx: &ReadCtx<'_>,
    catalog_type: &str,
    org: Option<Id>,
    req: Option<&ChoiceRequest>,
    is_group: bool,
) -> Result<Row> {
    new_item(ctx, catalog_type, org, req, is_group).map(|t| t.data)
}

/// A new item of `catalog_type` created from a picker (`catalog.new`, 1C «параметри вибору»);
/// nothing is saved. In this order:
/// 1. for an element, the defaults of the fields (`FieldMeta.default`); a default `enum` value that
///    the profile of the organization does not offer is dropped
///    ([`crate::meta::EnumValue::visible`]);
/// 2. the organization of an org-scoped type: from the conditions (`$org`), else `choice.org`, else
///    `org`;
/// 3. for an element, every **strict, non-negated** condition of the field of `req` on a data
///    field:
///    * exactly **one** value (`counterparty ← counterparty`, the implicit `$owner` of a subconto,
///      `currency ← bankAccount.currency`) becomes the value of that field;
///    * the values of an `enum` field, one or **several**
///      (`finKind ∈ {LEASE_IN_OPERATING, LEASE_IN_FINANCE}` of «Договір оренди»): the options of
///      the field are narrowed to them ([`NewItemTemplate::options`]), and a value outside them is
///      replaced by the first one that the organization is offered, in the order of the condition
///      (the declaring module puts the most common first);
///    * several values of another field fill nothing (the user chooses); a default that the
///      condition rejects is dropped, otherwise the new item could not be chosen in the field it
///      was created for;
/// 4. the [`crate::meta::EnumValue::sets`] of the filled `enum` values
///    (`finKind = LEASE_IN_OPERATING` → `kind = PURCHASE`), unless a condition of the picker on
///    that field rejects the value or the organization is not offered it.
///
/// 5. for an element, a data field that no strict condition names and whose value a **soft**
///    condition of the field of `req` does not admit gets the first value of that condition. The
///    filter of the list thus becomes the default of the new item, as a new element of a filtered
///    1C list gets the values of the filter (a new «Стаття витрат» from a row on 92 gets its
///    account). The declaring module puts the main value first (the account of the row:
///    `23 → [23, 92]`); an `enum` value that the organization is not offered is skipped.
///
/// Negated conditions only drop a default they reject. Conditions resolved for another kind of
/// value (a document, a blank subconto account) are ignored; a field of another catalog is an error
/// (1001 at `choice.field`).
pub fn new_item(
    ctx: &dyn crate::InteractiveReads,
    catalog_type: &str,
    org: Option<Id>,
    req: Option<&ChoiceRequest>,
    is_group: bool,
) -> Result<NewItemTemplate> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let app = ctx.app();
    // The same rejection as in `App::catalog_type`: both read the single registry of catalogs.
    let meta = app.catalog_meta(catalog_type).ok_or_else(|| {
        Error::not_found(
            "catalogType",
            catalog_type,
            format!("Невідомий тип довідника «{catalog_type}»"),
        )
    })?;
    let mut out = NewItemTemplate::default();
    let data = &mut out.data;
    // The fields describe elements: a group gets only its organization.
    for f in meta.fields.iter().filter(|_| !is_group) {
        if let Some(v) = &f.default {
            data.insert(f.name.clone(), v.clone());
        }
    }
    let conds = match req {
        Some(r) if !is_group => {
            let c = list_conds(ctx, r, false)?;
            c.check_catalog_type(app, catalog_type)?;
            (c.catalog_type.as_deref() == Some(catalog_type) && !c.nothing).then_some(c)
        }
        _ => None,
    };
    let mut item_org = None;
    if meta.org_scoped {
        item_org = conds
            .as_ref()
            .and_then(|c| c.org)
            .or(req.and_then(|r| r.org))
            .or(org);
        if let Some(o) = item_org {
            data.insert("org".into(), Value::String(o.to_string()));
        }
    }
    // The profile of the organization, read only when a value of the type depends on it.
    let profiled = meta
        .fields
        .iter()
        .flat_map(|f| f.enum_values.iter().flatten())
        .any(|v| v.visible.is_some());
    let profile = match item_org {
        Some(o) if profiled => ctx.profile_facts(&o, ctx.today())?,
        _ => None,
    };
    let enum_value = |field: &str, v: &Value| {
        meta.fields
            .iter()
            .find(|f| f.name == field)
            .and_then(|f| f.enum_values.as_ref())
            .and_then(|values| values.iter().find(|e| e.value == text(v)))
    };
    let offered = |field: &str, v: &Value| {
        enum_value(field, v).is_none_or(|e| e.offered_to(profile.as_deref()))
    };
    data.retain(|k, v| offered(k, v));
    // The derived fields of the new card: values given on purpose stay and blank ones are derived,
    // also for a card created without a picker (`catalog.new` from a list).
    let derive_new = |out: &mut NewItemTemplate| -> Result<()> {
        if !is_group {
            let mut item = crate::catalog::CatalogItem::new(catalog_type, "");
            item.org = org;
            item.data = std::mem::take(&mut out.data);
            crate::catalog::derive_card(ctx, meta, &mut item)?;
            out.data = item.data;
        }
        Ok(())
    };
    let Some(conds) = conds else {
        derive_new(&mut out)?;
        return Ok(out);
    };
    let is_data_field = |name: &str| name != "org" && meta.fields.iter().any(|f| f.name == name);
    let is_enum = |name: &str| {
        meta.fields
            .iter()
            .any(|f| f.name == name && f.enum_values.is_some())
    };
    let contains = |values: &[Value], v: &Value| values.iter().any(|x| text(x) == text(v));
    for (field, values) in &conds.data_in {
        if !is_data_field(field) {
            continue;
        }
        match values.as_slice() {
            several if is_enum(field) && several.iter().any(|v| !blank(v)) => {
                let allowed: Vec<&Value> = several
                    .iter()
                    .filter(|v| !blank(v) && offered(field, v))
                    .collect();
                let meta_order = meta
                    .fields
                    .iter()
                    .find(|f| &f.name == field)
                    .and_then(|f| f.enum_values.as_ref())
                    .map(|values| {
                        values
                            .iter()
                            .filter(|e| allowed.iter().any(|a| text(a) == e.value))
                            .map(|e| e.value.clone())
                            .collect()
                    })
                    // saturate: no restrictions means none
                    .unwrap_or_default();
                if !allowed.is_empty() {
                    out.options.insert(field.clone(), meta_order);
                }
                if !data.get(field).is_some_and(|v| contains(several, v)) {
                    match allowed.first() {
                        Some(first) => {
                            data.insert(field.clone(), (*first).clone());
                        }
                        None => {
                            data.remove(field);
                        }
                    }
                }
            }
            [one] if !blank(one) => {
                data.insert(field.clone(), one.clone());
            }
            _ => {
                if data.get(field).is_some_and(|v| !contains(values, v)) {
                    data.remove(field);
                }
            }
        }
    }
    for (field, values) in &conds.data_not_in {
        if is_data_field(field) && data.get(field).is_some_and(|v| contains(values, v)) {
            data.remove(field);
        }
    }
    // The soft conditions: the filter of the list is the default of what it names (5.)
    if let Some(r) = req {
        let soft = list_conds(ctx, r, true)?;
        if soft.catalog_type.as_deref() == Some(catalog_type) {
            for (field, values) in &soft.data_in {
                if !is_data_field(field)
                    || conds.data_in.contains_key(field)
                    || data.get(field).is_some_and(|v| contains(values, v))
                {
                    continue;
                }
                let first = values
                    .iter()
                    .find(|v| !blank(v) && (!is_enum(field) || offered(field, v)));
                if let Some(v) = first {
                    data.insert(field.clone(), v.clone());
                }
            }
        }
    }
    // What the filled values imply (`EnumValue::sets`).
    let mut implied: Vec<(String, Value)> = Vec::new();
    for f in &meta.fields {
        if let Some(e) = data.get(&f.name).and_then(|v| enum_value(&f.name, v)) {
            implied.extend(e.sets.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    for (field, v) in implied {
        let fits = conds.data_in.get(&field).is_none_or(|vs| contains(vs, &v))
            && conds
                .data_not_in
                .get(&field)
                .is_none_or(|vs| !contains(vs, &v));
        if fits && is_data_field(&field) && offered(&field, &v) {
            data.insert(field, v);
        }
    }
    // Derived from what the picker gave: the values of the conditions stay (the currency and the
    // VAT mode of a contract from its counterparty).
    derive_new(&mut out)?;
    Ok(out)
}

// =============================================================================================
// Implicit rules and metadata checks, used by `App::build`
// =============================================================================================

/// What `App::build` knows about the registered types.
pub(crate) struct TypeInfo<'a> {
    pub org_scoped: &'a dyn Fn(&str) -> bool,
    pub hierarchical: &'a dyn Fn(&str) -> bool,
}

fn has_param(f: &FieldMeta, param: &str) -> bool {
    f.choice.iter().any(|p| p.param == param)
}

/// Adds the implicit rules I1–I4 and I6 to a field list (I5, the deletion mark, needs no
/// declaration: it is checked for every reference). A rule that the field declares itself (`$org`,
/// `$isGroup`) is not added a second time.
pub(crate) fn add_implicit_rules(fields: &mut [FieldMeta], types: &TypeInfo<'_>) {
    let subconto_siblings: Vec<(String, String, u8)> = fields
        .iter()
        .filter_map(|f| {
            f.subconto_of
                .as_ref()
                .map(|s| (f.name.clone(), s.account_field.clone(), s.index))
        })
        .collect();
    for f in fields.iter_mut() {
        // The parts of a cost address are fields of a separate form (the account first).
        if f.kind == FieldKind::CostAddress {
            add_implicit_rules(&mut f.parts, types);
            continue;
        }
        if f.kind != FieldKind::Ref {
            continue;
        }
        let dynamic = f.subconto_of.is_some() || f.ref_type_of.is_some();
        // saturate: a field without a reference type (a dynamic one) has an empty static type
        let ref_type = f.ref_type.clone().unwrap_or_default();
        let is_doc = f.ref_kind == Some(RefKind::Document);
        let mut add: Vec<ChoiceParam> = Vec::new();
        // I1 (catalogs of an organization), I6 (documents of the organization).
        if !has_param(f, "$org") && (dynamic || is_doc || (types.org_scoped)(&ref_type)) {
            add.push(ChoiceParam::context("$org", ChoiceContextKey::Org).implicit());
        }
        // I2: elements, not groups, of a hierarchical catalog.
        if !has_param(f, "$isGroup") && !is_doc && (dynamic || (types.hierarchical)(&ref_type)) {
            add.push(ChoiceParam::value("$isGroup", Value::Bool(false)).implicit());
        }
        // I3 а / I4: the value is of the subconto kind of the account (of the kind field).
        if !has_param(f, "$type") {
            if let Some(s) = &f.subconto_of {
                add.push(ChoiceParam::field("$type", &s.account_field).implicit());
            } else if let Some(k) = &f.ref_type_of {
                add.push(ChoiceParam::field("$type", k).implicit());
            }
        }
        // I3 б, в: contract ← counterparty, settlement document ← counterparty / contract of
        // the other subconto of the same account.
        if let Some(s) = &f.subconto_of {
            for (name, acc, idx) in &subconto_siblings {
                if acc == &s.account_field
                    && *idx != s.index
                    && !f.choice.iter().any(|p| {
                        p.param == "$owner" && p.source.form_field() == Some(name.as_str())
                    })
                {
                    add.push(ChoiceParam::field("$owner", name).implicit());
                }
            }
        }
        // Implicit rules go first: the organization chip leads the picker («Організація ·
        // Контрагент · Вид») and its message is the most precise one.
        let declared = std::mem::take(&mut f.choice);
        let (owners, first): (Vec<ChoiceParam>, Vec<ChoiceParam>) =
            add.into_iter().partition(|p| p.param == "$owner");
        f.choice = first.into_iter().chain(declared).chain(owners).collect();
    }
}

const ACCOUNT_PARAMS: &[&str] = &[
    "$account",
    "$leaf",
    "$quantitative",
    "$currency",
    "$subconto1",
];
const REF_PARAMS: &[&str] = &[
    "$org",
    "$isGroup",
    "$id",
    "$status",
    "$dateBefore",
    "$currencyCode",
    "$type",
    "$owner",
];

/// Metadata of the referenced type: catalog fields or document header fields.
pub(crate) struct TargetFields<'a> {
    pub catalog: &'a dyn Fn(&str) -> Option<&'a [FieldMeta]>,
    pub document: &'a dyn Fn(&str) -> Option<&'a [FieldMeta]>,
    pub predicate_target: &'a dyn Fn(&str) -> Option<&'a str>,
}

impl<'a> TargetFields<'a> {
    fn of(&self, f: &FieldMeta) -> Option<&'a [FieldMeta]> {
        let t = f.ref_type.as_deref()?;
        if f.ref_kind == Some(RefKind::Document) {
            (self.document)(t)
        } else {
            (self.catalog)(t)
        }
    }
}

/// Checks the choice declarations of a field list: fields named by sources, `when` and `fillFrom`
/// exist in the same form (row, then header); params are known (a field of the target, a system
/// attribute that fits the field kind, or a registered predicate of the target type); attributes
/// exist on the type of the source; enum values are allowed; and `autoFill` is used only on
/// references.
pub(crate) fn choice_errors(
    what: &str,
    fields: &[FieldMeta],
    header: Option<&[FieldMeta]>,
    targets: &TargetFields<'_>,
    errors: &mut Vec<String>,
) {
    let find = |name: &str| -> Option<&FieldMeta> {
        fields
            .iter()
            .find(|o| o.name == name)
            .or_else(|| header.and_then(|h| h.iter().find(|o| o.name == name)))
    };
    for f in fields {
        if f.kind == FieldKind::CostAddress && !f.parts.is_empty() {
            // The parts read the account of the address, then the fields around it.
            choice_errors(
                &format!("{what}, address `{}`", f.name),
                &f.parts,
                Some(fields),
                targets,
                errors,
            );
        }
        let mut err = |text: String| errors.push(format!("{what}, field `{}`: {text}", f.name));
        if f.auto_fill && f.kind != FieldKind::Ref {
            err("autoFill is allowed only for ref fields".into());
        }
        if !f.choice.is_empty() && !matches!(f.kind, FieldKind::Ref | FieldKind::Account) {
            err("choice parameters are allowed only for ref and account fields".into());
        }
        for r in &f.fill_from {
            match find(&r.field) {
                None => err(format!("fillFrom reads unknown field `{}`", r.field)),
                Some(src) => {
                    if let Some(tf) = targets.of(src)
                        && !tf.iter().any(|t| t.name == r.attr)
                    {
                        err(format!(
                            "fillFrom attribute `{}` is not a field of `{}`",
                            r.attr,
                            // saturate: a message of a wrong attribute names an empty type for a field that is not a reference
                            src.ref_type.as_deref().unwrap_or_default()
                        ));
                    }
                }
            }
        }
        let target_fields = if f.subconto_of.is_some() || f.ref_type_of.is_some() {
            None
        } else {
            targets.of(f)
        };
        for p in &f.choice {
            let param = p.param.as_str();
            if let Some(src) = p.source.form_field()
                && find(src).is_none()
                && src != f.name
            {
                err(format!(
                    "choice param `{param}` reads unknown field `{src}`"
                ));
            }
            if let Some(c) = &p.when {
                if let Some(problem) = c.shape_problem() {
                    err(format!("choice param `{param}`, `when`: {problem}"));
                }
                for (name, _) in c.comparisons() {
                    if find(name).is_none() {
                        err(format!(
                            "choice param `{param}` applies when unknown field `{name}`"
                        ));
                    }
                }
            }
            if let ChoiceSource::Attr { field, attr } = &p.source
                && attr != "$currencyCode"
                && let Some(src) = find(field)
                && let Some(tf) = targets.of(src)
                && !tf.iter().any(|t| &t.name == attr)
            {
                err(format!(
                    "choice param `{param}`: attribute `{attr}` is not a field of `{}`",
                    // saturate: a message of a wrong attribute names an empty type for a field that is not a reference
                    src.ref_type.as_deref().unwrap_or_default()
                ));
            }
            if let Some(code) = param.strip_prefix('@') {
                match (targets.predicate_target)(code) {
                    // A core predicate whose provider is not in the build is inactive.
                    None if p.provider_optional => {}
                    None => err(format!("choice predicate `{param}` is not registered")),
                    Some(t) => {
                        // A predicate of any document holds for a field of one document type too: a
                        // link by a capability names the single type that has it.
                        let any_document =
                            t == "document" && f.ref_kind == Some(crate::meta::RefKind::Document);
                        if !any_document && f.ref_type.as_deref().is_some_and(|rt| rt != t) {
                            err(format!(
                                "choice predicate `{param}` is for `{t}`, the field refers to `{}`",
                                // saturate: a message names an empty type for a field that is not a reference
                                f.ref_type.as_deref().unwrap_or_default()
                            ));
                        }
                    }
                }
                continue;
            }
            if param.starts_with('$') {
                let ok = if f.kind == FieldKind::Account {
                    ACCOUNT_PARAMS.contains(&param)
                } else {
                    REF_PARAMS.contains(&param)
                };
                if !ok {
                    err(format!(
                        "system choice param `{param}` does not fit a {:?} field",
                        f.kind
                    ));
                }
                continue;
            }
            if f.kind == FieldKind::Account {
                err(format!(
                    "choice param `{param}` is not an account attribute"
                ));
                continue;
            }
            let Some(tf) = target_fields else { continue };
            // A picker filters documents and cards only by their search keys: a condition on a
            // non-key field would read the body of every document, or the data of every card of the
            // type.
            if tf.iter().any(|t| t.name == param && !t.key) {
                err(format!(
                    "choice param `{param}`: the field of the {} is no key of search — declare it `#[field(key)]`",
                    if f.ref_kind == Some(RefKind::Document) {
                        "document"
                    } else {
                        "card"
                    }
                ));
            }
            match tf.iter().find(|t| t.name == param) {
                None => err(format!(
                    "choice param `{param}` is not a field of `{}`",
                    // saturate: a message names an empty type for a field that is not a reference
                    f.ref_type.as_deref().unwrap_or_default()
                )),
                Some(tm) if tm.kind == FieldKind::Enum => {
                    let allowed: Vec<&str> = tm
                        .enum_values
                        .iter()
                        .flatten()
                        .map(|e| e.value.as_str())
                        .collect();
                    let mut check_value = |v: &Value| {
                        let t = text(v);
                        if !allowed.is_empty() && !allowed.contains(&t.as_str()) {
                            errors_push(&mut err, param, &t);
                        }
                    };
                    match &p.source {
                        ChoiceSource::Value { value } => match value.as_array() {
                            Some(a) => a.iter().for_each(&mut check_value),
                            None => check_value(value),
                        },
                        ChoiceSource::Map { map, .. } => {
                            for v in map.values() {
                                match v.as_array() {
                                    Some(a) => a.iter().for_each(&mut check_value),
                                    None => check_value(v),
                                }
                            }
                        }
                        // The value is known only on the form.
                        ChoiceSource::Attr { .. }
                        | ChoiceSource::Field { .. }
                        | ChoiceSource::Context { .. } => {}
                    }
                }
                Some(_) => {}
            }
        }
    }
}

fn errors_push(err: &mut dyn FnMut(String), param: &str, value: &str) {
    err(format!(
        "choice param `{param}`: value `{value}` is not allowed"
    ));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_advice_to_choose_is_cut_off_the_reason() {
        // The texts of mod-trade (`deal_contract`) and of the core `contract_ref`.
        assert_eq!(
            reason_without_advice(
                "Договір «О-1» укладено з іншим контрагентом. Оберіть договір контрагента ТОВ «Солодкий світ»."
            )
            .as_deref(),
            Some("Договір «О-1» укладено з іншим контрагентом")
        );
        assert_eq!(
            reason_without_advice("Договір «О-1» укладено з іншим контрагентом").as_deref(),
            Some("Договір «О-1» укладено з іншим контрагентом")
        );
        assert_eq!(
            reason_without_advice("Рахунок 36 має субрахунки — оберіть субрахунок").as_deref(),
            Some("Рахунок 36 має субрахунки")
        );
        assert_eq!(
            reason_without_advice("Рахунок «26» гривневий; оберіть валютний рахунок").as_deref(),
            Some("Рахунок «26» гривневий")
        );
        // The advice is the whole sentence: there is nothing to keep.
        assert_eq!(
            reason_without_advice("Для ПН типу 14 оберіть договір з постачальником-нерезидентом"),
            None
        );
    }

    #[test]
    fn a_replaced_value_names_the_new_one() {
        assert_eq!(
            replaced_notice(
                "Договір",
                "Договір «О-1» укладено з іншим контрагентом. Оберіть договір контрагента ТОВ «Солодкий світ».",
                "О-1",
                "Договір закупівлі № З-1",
            ),
            "Договір «О-1» укладено з іншим контрагентом — замінено на «Договір закупівлі № З-1»"
        );
        // A name with its own quotes is not quoted twice; if the advice cannot be separated, the
        // generic text with both values is used.
        assert_eq!(
            replaced_notice(
                "Постачальник",
                "Для ПН типу 14 оберіть постачальника-нерезидента",
                "ТОВ «Альфа»",
                "Saigon Coffee",
            ),
            "Поле «Постачальник»: ТОВ «Альфа» не відповідає умовам вибору — замінено на «Saigon Coffee»"
        );
    }
}
