//! The «Аналітика» block of a document and of a card: analytics values by type code, one platform
//! field for a header, a table row and a card. The metadata know only the block
//! (`FieldKind::Analytics`, `FieldMeta::split` of a row); which types a block shows is data, namely
//! the organization's rules at the document date (`analytics.field.list`).
//!
//! The values reach an entry side through one core mechanism ([`super::resolve`]): a posting says
//! which row an entry comes from ([`LineRef`], `GlEntry::from_line`), and the core takes the row's
//! values over the header's and puts each where it belongs: a subconto slot of the account, the
//! cost object, a pair of the dimension set, or nowhere.

use std::collections::BTreeMap;

use kernel::Id;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::AnalyticTypeCode;
use super::address::CostAddress;
use crate::error::{Error, Result};
use crate::meta::{FieldKind, FieldMeta};
use crate::platform::typed::FieldValue;

/// The analytics values that a header, a table row or a card carries: type code → item of the
/// type's catalog. Stored in the body as
/// `{"analytics": {"projects.project": "<id>", "division": "<id>"}}`; the order of types does not
/// matter (a map keyed by code).
#[derive(
    Debug, Clone, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
)]
#[serde(transparent)]
// inline: the schema is the reference to the shared component itself, because a separate definition
// named `Analytics` (`{"$ref": "Analytics"}`) differs from the shared one (`component_conflicts`)
#[schemars(inline)]
pub struct Analytics(
    // The shared component, not a separate map under the same name (`component_conflicts`).
    #[schemars(with = "crate::platform::api::openrpc::refs::Analytics")]
    BTreeMap<AnalyticTypeCode, Id>,
);

impl Analytics {
    /// No value.
    pub fn new() -> Self {
        Analytics(BTreeMap::new())
    }

    /// The values of `pairs`; a pair without a value is left out. A code outside the type code
    /// space is an internal error: the codes come from the program code (a subconto kind,
    /// `Division::CODE`) or from a stored body that was read with them.
    pub fn of<'a>(pairs: impl IntoIterator<Item = impl KindValue<'a>>) -> Result<Self> {
        let mut out = BTreeMap::new();
        for pair in pairs {
            let (code, value) = pair.kind_value();
            let Some(value) = value else {
                continue;
            };
            let code = AnalyticTypeCode::parse(code).map_err(Error::internal)?;
            out.insert(code, value);
        }
        Ok(Analytics(out))
    }

    /// Whether there is no value.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The value of the type `code`.
    pub fn get(&self, code: &str) -> Option<Id> {
        self.0
            .iter()
            .find(|(c, _)| c.as_str() == code)
            .map(|(_, v)| *v)
    }

    /// Sets the value of a type, replacing the previous one.
    pub fn set(&mut self, code: AnalyticTypeCode, value: Id) {
        self.0.insert(code, value);
    }

    /// Removes the value of a type (the type's field is empty).
    pub fn remove(&mut self, code: &AnalyticTypeCode) {
        self.0.remove(code);
    }

    /// The pairs in the order of the codes.
    pub fn iter(&self) -> impl Iterator<Item = (&AnalyticTypeCode, &Id)> {
        self.0.iter()
    }

    /// The values of the pairs that the slot step left over (`resolve::fill_slots`).
    pub(crate) fn of_left(pairs: Vec<(&AnalyticTypeCode, Id)>) -> Analytics {
        Analytics(pairs.into_iter().map(|(c, v)| (c.clone(), v)).collect())
    }

    /// The values of `self` over those of `under`, type by type: a row without a value of a type
    /// takes the header's, and a row value overrides it.
    pub fn over(&self, under: &Analytics) -> Analytics {
        let mut out = under.0.clone();
        out.extend(self.0.iter().map(|(c, v)| (c.clone(), *v)));
        Analytics(out)
    }

    /// The block `key` of a body as stored (`v` is its value). An absent or `null` block means no
    /// values (a header or row without one carries none); a value that does not have the block
    /// shape is an error of the field `key`.
    pub fn read_block(key: &str, v: Option<&Value>) -> Result<Analytics> {
        match v {
            None | Some(Value::Null) => Ok(Analytics::new()),
            Some(v) => Analytics::read_json(key, v),
        }
    }

    /// The JSON of the block as a body stores it: `{"<код виду>": "<id>"}` (the serde shape).
    pub(crate) fn to_json(&self) -> Value {
        Value::Object(
            self.0
                .iter()
                .map(|(code, id)| (code.as_str().to_string(), Value::String(id.to_string())))
                .collect(),
        )
    }

    /// The JSON of the block as stored in a body.
    fn read_json(key: &str, v: &Value) -> Result<Self> {
        let Value::Object(map) = v else {
            return Err(Error::field(
                key,
                "аналітика — це перелік «вид аналітики → значення»",
            ));
        };
        let mut out = BTreeMap::new();
        for (code, value) in map {
            let path = format!("{key}.{code}");
            let code = AnalyticTypeCode::parse(code).map_err(|e| Error::field(&path, e))?;
            match value {
                Value::Null => {}
                Value::String(s) if s.trim().is_empty() => {}
                Value::String(s) => {
                    let id = Id::parse(s.trim()).map_err(|_| {
                        Error::field(&path, "значення аналітики — елемент довідника виду")
                    })?;
                    out.insert(code, id);
                }
                Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_) => {
                    return Err(Error::field(
                        &path,
                        "значення аналітики — елемент довідника виду",
                    ));
                }
            }
        }
        Ok(Analytics(out))
    }
}

/// A pair «code of the kind → value» as a posting has it: `(Division::CODE, division)` or a
/// reference to one in a list the posting built (`&(&str, Id)`).
pub trait KindValue<'k> {
    /// The kind code and the value id (`None` if there is no value).
    fn kind_value(self) -> (&'k str, Option<Id>);
}

impl<'k, V: AnalyticValue> KindValue<'k> for (&'k str, V) {
    fn kind_value(self) -> (&'k str, Option<Id>) {
        (self.0, self.1.value_id())
    }
}

impl<'k, V: AnalyticValue + Copy> KindValue<'k> for &(&'k str, V) {
    fn kind_value(self) -> (&'k str, Option<Id>) {
        (self.0, self.1.value_id())
    }
}

/// An analytics value as a posting holds it: an id, an item reference, or nothing.
pub trait AnalyticValue {
    /// The value's id, or `None` if there is no value.
    fn value_id(self) -> Option<Id>;
}

impl AnalyticValue for Id {
    fn value_id(self) -> Option<Id> {
        Some(self)
    }
}

impl AnalyticValue for &Id {
    fn value_id(self) -> Option<Id> {
        Some(*self)
    }
}

impl<V: AnalyticValue> AnalyticValue for Option<V> {
    fn value_id(self) -> Option<Id> {
        self.and_then(AnalyticValue::value_id)
    }
}

impl<T: crate::typed::Kind> AnalyticValue for crate::typed::Ref<T> {
    fn value_id(self) -> Option<Id> {
        Some(self.id())
    }
}

impl<T: crate::typed::Kind> AnalyticValue for &crate::typed::Ref<T> {
    fn value_id(self) -> Option<Id> {
        Some(self.id())
    }
}

/// The «Аналітика» block: a header or a card declares `analytics: Analytics`, a row
/// `#[field(split)] analytics: Analytics` (the columns of the enabled types and «Розподілити
/// рядок»). A blank block is an empty map and is never required.
impl FieldValue for Analytics {
    const NEVER_REQUIRED: bool = true;
    const KINDS: &'static [FieldKind] = &[FieldKind::Analytics];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::new(name, label, FieldKind::Analytics)
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Analytics::read_block(key, v).map(|a| (!a.is_empty()).then_some(a))
    }
    fn write_value(&self) -> Value {
        self.to_json()
    }
    fn blank() -> Option<Self> {
        Some(Analytics::new())
    }
}

/// The document table row an entry comes from: a hint on the write path, never stored (like
/// `element_hint`). The core takes that row's analytics values over the header's; an entry without
/// it takes the header's. `index` is the row position counted from 0, the same index as in a field
/// error path (`services[3].analytics.projects.project`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct LineRef {
    table: &'static str,
    index: usize,
}

impl LineRef {
    /// The row `index` (from 0) of the table `table` (its JSON key).
    pub fn new(table: &'static str, index: usize) -> Self {
        LineRef { table, index }
    }

    /// The JSON key of the table.
    pub fn table(&self) -> &'static str {
        self.table
    }

    /// The position of the row, from 0.
    pub fn index(&self) -> usize {
        self.index
    }

    /// The path of a row field in a document field error: `services[3].<field>` (the form used for
    /// every row field, `meta::validation::path`).
    pub fn path(&self, field: &str) -> String {
        format!("{}[{}].{field}", self.table, self.index)
    }
}

/// A value block found in a form: its path, the cost address field with its account (`None` for an
/// «Аналітика» block) and the values.
type Found<'m> = (
    String,
    Option<(&'m crate::meta::FieldMeta, String)>,
    Analytics,
);

/// The blocks and the cost addresses of `row` (the fields `fields`, paths under `prefix`).
fn collect<'m>(
    fields: &'m [crate::meta::FieldMeta],
    row: &crate::fields::Row,
    prefix: Option<&str>,
    found: &mut Vec<Found<'m>>,
) {
    for f in fields {
        let path = match prefix {
            Some(p) => format!("{p}.{}", f.name),
            None => f.name.clone(),
        };
        let value = row.get(&f.name);
        match f.kind {
            FieldKind::Analytics => {
                if let Ok(Some(a)) = Analytics::read_value(&path, value) {
                    found.push((path, None, a));
                }
            }
            FieldKind::CostAddress => {
                if let Ok(Some(c)) = CostAddress::read_value(&path, value)
                    && !c.analytics.is_empty()
                {
                    found.push((
                        format!("{path}.analytics"),
                        Some((f, c.account.code().to_string())),
                        c.analytics,
                    ));
                }
            }
            FieldKind::String
            | FieldKind::Text
            | FieldKind::Int
            | FieldKind::Decimal
            | FieldKind::Amount
            | FieldKind::Qty
            | FieldKind::Price
            | FieldKind::Rate
            | FieldKind::Date
            | FieldKind::Period
            | FieldKind::Bool
            | FieldKind::Enum
            | FieldKind::Ref
            | FieldKind::Account
            | FieldKind::Composite
            | FieldKind::AnalyticsSplit => {}
        }
    }
}

/// The values in the blocks of `doc` that the organization does not accept at the document date: a
/// type that its rules do not enable, or a value outside the type's catalog. A cost address also
/// takes the subconto kinds of its account (the chart checks their values at posting). A value of a
/// chart subconto kind beyond the account's slots, where the organization has no type of that kind,
/// is an error of its part, or goes nowhere when the account follows the rule of its cost centre
/// ([`crate::meta::FieldMeta::account_by_rule`]). Nothing is read for a document without values.
pub(crate) fn block_errors(
    ctx: &crate::ctx::ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
) -> Result<Vec<crate::error::FieldError>> {
    let mut found = Vec::new();
    collect(&meta.fields, &doc.header, None, &mut found);
    for t in &meta.tables {
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            collect(
                &t.fields,
                row,
                Some(&format!("{}[{i}]", t.name)),
                &mut found,
            );
        }
    }
    // The parts of «Розподілити рядок»: the place of each is checked as that of its row (a body out
    // of shape is reported by `split::errors`).
    if let Ok(rows) = super::split::rows_of(meta, doc) {
        for r in rows {
            for (p, part) in r.split.parts.iter().enumerate() {
                if part.place.analytics().is_empty() {
                    continue;
                }
                found.push((
                    r.block_path(p),
                    part.place
                        .account()
                        .map(|a| (r.target.field, a.to_string())),
                    part.place.analytics().clone(),
                ));
            }
        }
    }
    judge(ctx, found, Some(&doc.org), doc.date)
}

/// [`block_errors`] for a card's data (a cost address of an employee, a fixed asset, a vehicle…),
/// by today's rules of the card's organization. For a card without an organization, only the values
/// beyond the account's slots are judged.
pub(crate) fn card_block_errors(
    ctx: &crate::ctx::ReadCtx<'_>,
    fields: &[crate::meta::FieldMeta],
    data: &crate::fields::Row,
    org: Option<&Id>,
) -> Result<Vec<crate::error::FieldError>> {
    let mut found = Vec::new();
    collect(fields, data, Some("data"), &mut found);
    judge(ctx, found, org, ctx.today())
}

/// The output of the input rule `analytics` (`crate::usecase::rules::analytics`): the block as a
/// body stores it ([`Analytics::read_block`]); the rule has checked its shape already.
impl livr::FromLivrRef for Analytics {
    fn from_livr_ref(value: &Value) -> std::result::Result<Self, livr::ConvertError> {
        Analytics::read_block("analytics", Some(value))
            .map_err(|_| livr::ConvertError::new("analytics"))
    }
}

impl livr::FromLivr for Analytics {
    fn from_livr(value: Value) -> std::result::Result<Self, livr::ConvertError> {
        <Analytics as livr::FromLivrRef>::from_livr_ref(&value)
    }
}

/// [`block_errors`] for the values of a record that is neither a document nor a card (the cost
/// address of a row of «Відповідність витрат класу 8»), by the rules of `org` on `date`, the date
/// the record applies from. The error paths are those of the fields of `data`.
pub(crate) fn address_errors(
    ctx: &crate::ctx::ReadCtx<'_>,
    fields: &[crate::meta::FieldMeta],
    data: &crate::fields::Row,
    org: &Id,
    date: chrono::NaiveDate,
) -> Result<Vec<crate::error::FieldError>> {
    let mut found = Vec::new();
    collect(fields, data, None, &mut found);
    // The record writes no entry whose check would reject a type that the rules do not allow on the
    // address account, so the record rejects it itself, naming the date it applies from.
    let mut beyond = Vec::new();
    if let Some(port) = super::resolve::port_of(ctx.app()) {
        let rules = super::resolve::OrgAnalytics::read(ctx, port, org, date)?;
        let chart = ctx.chart()?;
        for (path, address, values) in &found {
            let Some((_, account)) = address else {
                continue;
            };
            for (ty, value) in values.iter() {
                // A type not enabled, or a value outside its catalog, is reported by [`judge`].
                if !super::resolve::beyond_slots(&chart, account, ty.as_str())
                    || rules.allows(ty, &chart, account)
                    || rules.value_problem_at(ctx, port, ty, value)?.is_some()
                {
                    continue;
                }
                let name = match (port.type_facts)(ctx, ty)? {
                    Some(f) => f.name,
                    None => ty.as_str().to_string(),
                };
                beyond.push(
                    crate::error::FieldError::new(
                        format!("{path}.{}", ty.as_str()),
                        format!(
                            "Рахунок {account}: правила аналітики організації на {} не ведуть на ньому вид «{name}» — очистіть поле або змініть правила аналітики",
                            kernel::format_date_ua(date)
                        ),
                    )
                    .with_code(super::rules::ANALYTICS_ENABLED),
                );
            }
        }
    }
    let mut out = judge(ctx, found, Some(org), date)?;
    out.extend(beyond);
    Ok(out)
}

/// Errors of the `found` values under the rules of `org` at `date`.
fn judge(
    ctx: &crate::ctx::ReadCtx<'_>,
    found: Vec<Found<'_>>,
    org: Option<&Id>,
    date: chrono::NaiveDate,
) -> Result<Vec<crate::error::FieldError>> {
    if found.is_empty() {
        return Ok(Vec::new());
    }
    let Some(port) = super::resolve::port_of(ctx.app()) else {
        return Ok(Vec::new());
    };
    let rules = match org {
        Some(org) => Some(super::resolve::OrgAnalytics::read(ctx, port, org, date)?),
        None => None,
    };
    let chart = ctx.chart()?;
    let mut out = Vec::new();
    for (path, address, values) in found {
        for (ty, value) in values.iter() {
            let field = format!("{path}.{}", ty.as_str());
            // A cost address of the wages: no cost object: the wages reach the cost objects only by
            // the step of the allocation.
            if let (Some((f, a)), Some(r)) = (&address, &rules)
                && f.no_cost_object
                && (port.ceiling)(&chart, a).cost_object()
                && r.may_be_cost_object(ty.as_str())
            {
                out.push(
                    crate::error::FieldError::new(
                        field,
                        format!(
                            "Рахунок {a}: оплату праці на об'єкт витрат з адреси витрат не відносять — лише розподілом за відпрацьованим часом: очистіть поле"
                        ),
                    )
                    .with_code(super::rules::COST_OBJECT_VALUE),
                );
                continue;
            }
            // A value of a part that the address declares hidden is an error of that part. The
            // address does not take that kind (the wages' division is the personnel one; a product
            // reaches the wages only through the allocation). The form shows no field for it, so
            // only an API call writes it, and posting would drop it silently or carry it into its
            // account slot past the allocation (Дт 23 by the product).
            if let Some((f, _)) = &address
                && let Some(p) = f
                    .parts
                    .iter()
                    .find(|p| p.hidden && p.name == crate::meta::address_part_name(ty.as_str()))
            {
                // The part's hint says where the value comes from («З кадрових даних»).
                let hint = p.hint.as_deref().and_then(|h| {
                    let mut rest = h.chars();
                    rest.next().map(|first| (first, rest))
                });
                let why = match hint {
                    Some((first, rest)) => format!(" — {}{}", first.to_lowercase(), rest.as_str()),
                    None => String::new(),
                };
                out.push(
                    crate::error::FieldError::new(
                        field,
                        format!(
                            "«{}»: «{}» в адресі витрат не заповнюють{why}: очистіть поле",
                            f.label, p.label
                        ),
                    )
                    .with_code(super::rules::ANALYTICS_ENABLED),
                );
                continue;
            }
            if address
                .as_ref()
                .is_some_and(|(_, a)| !super::resolve::beyond_slots(&chart, a, ty.as_str()))
            {
                continue;
            }
            let problem = match &rules {
                Some(r) => r.value_problem_at(ctx, port, ty, value)?,
                // No organization: a type of R is not judged, a kind of the chart beyond the
                // account is.
                None if address.is_some() && chart_kind(&chart, ty.as_str()) => {
                    Some((super::rules::ANALYTICS_ENABLED, String::new()))
                }
                None => None,
            };
            let Some((rule, text)) = problem else {
                continue;
            };
            // For an address whose account follows the rule of its cost centre, a value of a chart
            // subconto kind of which the organization has no type (a division on 92) is input to
            // the rule and goes nowhere on an account without its slot. For an address whose
            // account the accountant enters, or for a type of R that is not enabled, it is an
            // error.
            let text = match &address {
                Some((f, a))
                    if rule == super::rules::ANALYTICS_ENABLED
                        && chart_kind(&chart, ty.as_str()) =>
                {
                    if f.account_by_rule {
                        continue;
                    }
                    let part = crate::meta::address_part_name(ty.as_str());
                    let label = f
                        .parts
                        .iter()
                        .find(|p| p.name == part)
                        // saturate: a type without a part in the address is named by its code
                        .map_or(ty.as_str(), |p| p.label.as_str());
                    format!(
                        "Рахунок {a} не веде аналітики «{label}» (Інструкція № 291): очистіть поле"
                    )
                }
                _ => text,
            };
            out.push(crate::error::FieldError::new(field, text).with_code(rule));
        }
    }
    Ok(out)
}

/// Whether `kind` is a subconto kind of an account of the chart (a division, a product, an item
/// of expenses), not a type of R alone.
fn chart_kind(chart: &crate::platform::ledger::accounts::Chart, kind: &str) -> bool {
    chart.all().any(|a| a.subconto.iter().any(|k| k == kind))
}

/// A value that a block of `doc` takes by default: the place (the header or a row), the block key,
/// the type, the value and its source.
struct TakenDefault {
    /// `None` for the header, otherwise a table row.
    row: Option<(String, usize)>,
    key: String,
    ty: AnalyticTypeCode,
    /// `None` if the block's cost object gives no value of the type at the date, so the field is
    /// empty (only with [`DefaultSource::CostObject`]).
    value: Option<Id>,
    source: DefaultValue,
}

impl TakenDefault {
    /// A value derived from the cost object follows it (it is not a suggestion that the accountant
    /// overrides). It replaces a stored value and removes it when the object gives none, so a
    /// changed object leaves no value derived from the previous one. The other defaults fill only
    /// an empty field.
    fn replaces(&self) -> bool {
        self.source.source == DefaultSource::CostObject
    }
}

/// Where a default value goes: the row (`None` for the header), the block key and the type.
type DefaultPlace = (Option<(String, usize)>, String, AnalyticTypeCode);

/// An «Аналітика» block in a `doc` form that takes default values.
struct Target<'m> {
    /// `None` for the header, otherwise a table row.
    row: Option<(String, usize)>,
    field: &'m crate::meta::FieldMeta,
    /// The fields of the block's form (its row's fields, then the header's).
    fields: &'m [crate::meta::FieldMeta],
    /// Whether the block takes the rule and field defaults: the header, a row with blocks by side,
    /// and a row whose header has no block (if the header has one, the row takes them from the
    /// header at posting).
    defaults: bool,
}

/// The default values of the «Аналітика» blocks of `doc`, block by block, in source order:
///
/// 1. **derived from the cost object**: for a type with `derived_from_cost_object` in a block with
///    a cost object, the object's `analytics_derived` value at the document date;
/// 2. **from a field**: the value of the type in the «Аналітика» block of the card that a document
///    field refers to (the contract → the project);
/// 3. **by the rule**: the value the rule gives.
///
/// A block on an account side (`FieldMeta::analytics_of`: the manual operation, «Введення
/// залишків») takes a type only where the rules allow it on the account of its row, and none while
/// the account is empty. Header blocks and rows with blocks by side take sources 2–3; a row with
/// one block takes them only when the header has none; source 1 applies to every block with its own
/// cost object. Nothing is read for a document type without a block.
fn defaults_of(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &crate::document::Document,
) -> Result<Vec<TakenDefault>> {
    use crate::meta::FieldMeta;
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(Vec::new());
    };
    fn blocks(fields: &[FieldMeta]) -> Vec<&FieldMeta> {
        fields
            .iter()
            .filter(|f| f.kind == FieldKind::Analytics)
            .collect()
    }
    let header_blocks = blocks(&meta.fields);
    let header_takes = header_blocks.iter().any(|f| f.analytics_of.is_none());
    let mut targets: Vec<Target<'_>> = header_blocks
        .iter()
        .map(|f| Target {
            row: None,
            field: f,
            fields: &meta.fields,
            defaults: true,
        })
        .collect();
    for t in &meta.tables {
        let row_blocks = blocks(&t.fields);
        if row_blocks.is_empty() {
            continue;
        }
        for i in 0..doc.rows(&t.name).len() {
            for f in &row_blocks {
                targets.push(Target {
                    row: Some((t.name.clone(), i)),
                    field: f,
                    fields: &t.fields,
                    defaults: f.analytics_of.is_some() || !header_takes,
                });
            }
        }
    }
    if targets.is_empty() {
        return Ok(Vec::new());
    }
    let Some(port) = super::resolve::port_of(app) else {
        return Ok(Vec::new());
    };
    let org = super::resolve::OrgAnalytics::read(ctx, port, &doc.org, doc.date)?;
    let rules: Vec<(AnalyticTypeCode, super::org_rules::DefaultSource)> = org
        .defaults()
        .map(|(t, d)| (t.clone(), d.clone()))
        .collect();
    let derived: Vec<AnalyticTypeCode> = org.derived_from_cost_object().cloned().collect();
    if rules.is_empty() && derived.is_empty() {
        return Ok(Vec::new());
    }
    let chart = if targets.iter().any(|t| t.field.analytics_of.is_some()) {
        Some(ctx.chart()?)
    } else {
        None
    };
    let row_of = |row: &Option<(String, usize)>| match row {
        None => Some(&doc.header),
        Some((table, i)) => doc.tables.get(table).and_then(|rows| rows.get(*i)),
    };
    // The label of a document field for the hint («з поля «Договір»»).
    let label_of = |fields: &[FieldMeta], name: &str| {
        fields
            .iter()
            .chain(&meta.fields)
            .find(|f| f.name == name)
            .map_or_else(|| name.to_string(), |f| f.label.clone())
    };
    // The rule or the field default of the type `ty` for a row (or the header) `row`.
    let value_of = |row: &crate::fields::Row,
                    fields: &[FieldMeta],
                    ty: &AnalyticTypeCode,
                    d: &super::org_rules::DefaultSource|
     -> Result<Option<(Id, DefaultValue)>> {
        match d {
            super::org_rules::DefaultSource::None => Ok(None),
            super::org_rules::DefaultSource::Value { value } => Ok(Some((
                *value,
                DefaultValue {
                    source: DefaultSource::Rule,
                    label: "за правилом організації".to_string(),
                },
            ))),
            super::org_rules::DefaultSource::Field { field } => {
                let raw = row.get(field).or_else(|| doc.header.get(field));
                let Some(id) = crate::platform::meta::fields::value::get_id(field, raw)? else {
                    return Ok(None);
                };
                let Some(card) = ctx.catalog_item_opt(&id)? else {
                    return Ok(None);
                };
                // The card's block (a card declares `analytics: Analytics`).
                let value = Analytics::read_block("analytics", card.data.get("analytics"))?
                    .get(ty.as_str());
                Ok(value.map(|v| {
                    (
                        v,
                        DefaultValue {
                            source: DefaultSource::Field,
                            label: format!("з поля «{}»", label_of(fields, field)),
                        },
                    )
                }))
            }
        }
    };
    let mut out = Vec::new();
    for target in &targets {
        let Some(row) = row_of(&target.row) else {
            continue;
        };
        let key = target.field.name.as_str();
        // The side account of a bound block: a type goes only where its rules allow it.
        let account = match (&target.field.analytics_of, &chart) {
            (Some(field), Some(chart)) => {
                let code = row
                    .get(field)
                    .and_then(serde_json::Value::as_str)
                    .filter(|c| !c.is_empty());
                match code {
                    Some(code) => Some((chart, code)),
                    // No account yet: the block takes nothing.
                    None => continue,
                }
            }
            _ => None,
        };
        let allowed =
            |ty: &AnalyticTypeCode| account.is_none_or(|(chart, code)| org.allows(ty, chart, code));
        let mut take = |ty: &AnalyticTypeCode, value: Option<Id>, source: DefaultValue| {
            out.push(TakenDefault {
                row: target.row.clone(),
                key: key.to_string(),
                ty: ty.clone(),
                value,
                source,
            });
        };
        let own = Analytics::read_block(key, row.get(key))?;
        if let Some(object) = org.cost_object_of(&own) {
            for ty in &derived {
                if own.get(ty.as_str()) == Some(object) || !allowed(ty) {
                    continue;
                }
                // The object is a value of its block (`cost_object_of` read it there).
                let Some(card) = ctx.catalog_item_opt(&object)? else {
                    return Err(Error::internal(format!(
                        "об'єкта витрат {object} блоку «{key}» немає в довіднику"
                    )));
                };
                // The object has no record at the date: the field stays empty, not the value
                // derived from the block's previous object and not a rule or field default (the
                // type follows the object). A required type is rejected at posting (`resolve_side`,
                // whose message names the object).
                take(
                    ty,
                    super::derived::value_at(
                        ctx,
                        &doc.org,
                        crate::typed::AnyItemRef(object),
                        ty,
                        doc.date,
                    )?,
                    DefaultValue {
                        source: DefaultSource::CostObject,
                        label: format!("з об'єкта витрат «{}»", card.name),
                    },
                );
            }
        }
        if !target.defaults {
            continue;
        }
        for (ty, d) in &rules {
            if !allowed(ty) {
                continue;
            }
            if let Some((value, source)) = value_of(row, target.fields, ty, d)? {
                take(ty, Some(value), source);
            }
        }
    }
    Ok(out)
}

/// Fills the default values of the «Аналітика» blocks of `doc` at input (`doc.new`,
/// `doc.recalculate`, `doc.save`). A block without a value of a type that has a default takes it. A
/// value derived from the block's cost object replaces the stored one, and an object without a
/// value at the date empties the field ([`defaults_of`]). The value is stored in the body, so
/// reposting reads only the body.
pub(crate) fn fill_defaults(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &mut crate::document::Document,
) -> Result<()> {
    // Already given by an earlier source.
    let mut given: Vec<DefaultPlace> = Vec::new();
    for d in defaults_of(ctx, doc)? {
        let at = (d.row.clone(), d.key.clone(), d.ty.clone());
        if given.contains(&at) {
            continue;
        }
        given.push(at);
        let row = match &d.row {
            None => &mut doc.header,
            Some((table, i)) => match doc.tables.get_mut(table).and_then(|rows| rows.get_mut(*i)) {
                Some(row) => row,
                None => continue,
            },
        };
        let mut block = Analytics::read_block(&d.key, row.get(&d.key))?;
        let stored = block.get(d.ty.as_str());
        if stored == d.value || (stored.is_some() && !d.replaces()) {
            continue;
        }
        match d.value {
            Some(value) => block.set(d.ty, value),
            None => block.remove(&d.ty),
        }
        row.insert(d.key.clone(), block.write_value());
    }
    Ok(())
}

/// Clears the values derived from a cost object that the accountant removed from a block: a type
/// with `derived_from_cost_object` follows the object, so without the object its value has no
/// source. If a block has a cost object in `before` (the stored version: `doc.save`, or
/// `doc.recalculate` of a stored document) and none in `doc`, a derived type that still has its old
/// value is left over, and that value is removed. A value the accountant typed (a different one, or
/// one in a block that had no object) stays. Rows are compared by index, as the form keeps them. A
/// required type left empty is rejected at posting («вкажіть …»). Nothing is read for a document
/// without a block or without a stored version.
pub(crate) fn clear_left_derived(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &mut crate::document::Document,
    before: &crate::document::Document,
) -> Result<()> {
    use crate::meta::FieldMeta;
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    let keys = |fields: &[FieldMeta]| -> Vec<String> {
        fields
            .iter()
            .filter(|f| f.kind == FieldKind::Analytics)
            .map(|f| f.name.clone())
            .collect()
    };
    // (row, or `None` for the header; block key) that had a value in `before`
    let mut places: Vec<(Option<(String, usize)>, String)> = Vec::new();
    for key in keys(&meta.fields) {
        if before.header.get(&key).is_some_and(|v| !v.is_null()) {
            places.push((None, key));
        }
    }
    for t in &meta.tables {
        let row_keys = keys(&t.fields);
        if row_keys.is_empty() {
            continue;
        }
        for (i, row) in before.rows(&t.name).iter().enumerate() {
            for key in &row_keys {
                if row.get(key).is_some_and(|v| !v.is_null()) {
                    places.push((Some((t.name.clone(), i)), key.clone()));
                }
            }
        }
    }
    if places.is_empty() {
        return Ok(());
    }
    let Some(port) = super::resolve::port_of(app) else {
        return Ok(());
    };
    let org = super::resolve::OrgAnalytics::read(ctx, port, &doc.org, doc.date)?;
    let derived: Vec<AnalyticTypeCode> = org.derived_from_cost_object().cloned().collect();
    if derived.is_empty() {
        return Ok(());
    }
    for (row, key) in places {
        let was = match &row {
            None => before.header.get(&key),
            Some((table, i)) => before.rows(table).get(*i).and_then(|r| r.get(&key)),
        };
        let was = Analytics::read_block(&key, was)?;
        if org.cost_object_of(&was).is_none() {
            continue;
        }
        let target = match &row {
            None => Some(&mut doc.header),
            Some((table, i)) => doc.tables.get_mut(table).and_then(|rows| rows.get_mut(*i)),
        };
        let Some(target) = target else { continue };
        let mut now = Analytics::read_block(&key, target.get(&key))?;
        if has_cost_object_values(&org, &now) {
            continue;
        }
        let mut cleared = false;
        for ty in &derived {
            if let Some(v) = now.get(ty.as_str())
                && was.get(ty.as_str()) == Some(v)
            {
                now.remove(ty);
                cleared = true;
            }
        }
        if cleared {
            target.insert(key.clone(), now.write_value());
        }
    }
    Ok(())
}

/// A document table row (`None` for the header): the table and the index.
type RowAt = Option<(String, usize)>;

/// Clears the values derived from a cost object that the accountant has just removed in the form
/// (`doc.recalculate {changed}`), a draft not yet saved included. The form names the type that was
/// edited (`entries[0].drAnalytics.user.t1`, `analytics.projects.project`), not the whole block. If
/// a changed type may be a cost object and its block is left without any value of such a type, the
/// block's types with `derived_from_cost_object` lose their values, since those came from the
/// object ([`fill_defaults`] keeps them equal to the object's while it stands). A derived type also
/// named in `changed` is the accountant's value and stays. Nothing is read when `changed` names no
/// type of a block.
pub(crate) fn clear_dropped_derived(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &mut crate::document::Document,
    changed: &[String],
) -> Result<()> {
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(());
    };
    let blocks = |fields: &[FieldMeta]| -> Vec<String> {
        fields
            .iter()
            .filter(|f| f.kind == FieldKind::Analytics)
            .map(|f| f.name.clone())
            .collect()
    };
    // (row, or `None` for the header; block key; code of the changed type)
    let mut edits: Vec<(RowAt, String, String)> = Vec::new();
    let header = blocks(&meta.fields);
    let tables: Vec<(String, Vec<String>)> = meta
        .tables
        .iter()
        .map(|t| (t.name.clone(), blocks(&t.fields)))
        .filter(|(_, keys)| !keys.is_empty())
        .collect();
    for path in changed {
        let (row, rest) = match path.split_once('[') {
            None => (None, path.as_str()),
            Some((table, rest)) => {
                let Some((i, rest)) = rest.split_once("].") else {
                    continue;
                };
                let Ok(i) = i.parse::<usize>() else { continue };
                (Some((table.to_string(), i)), rest)
            }
        };
        let keys = match &row {
            None => Some(&header),
            Some((table, _)) => tables.iter().find(|(t, _)| t == table).map(|(_, k)| k),
        };
        let Some(keys) = keys else { continue };
        for key in keys {
            if let Some(code) = rest
                .strip_prefix(key.as_str())
                .and_then(|r| r.strip_prefix('.'))
            {
                edits.push((row.clone(), key.clone(), code.to_string()));
            }
        }
    }
    if edits.is_empty() {
        return Ok(());
    }
    let Some(port) = super::resolve::port_of(app) else {
        return Ok(());
    };
    let org = super::resolve::OrgAnalytics::read(ctx, port, &doc.org, doc.date)?;
    let derived: Vec<AnalyticTypeCode> = org.derived_from_cost_object().cloned().collect();
    if derived.is_empty() {
        return Ok(());
    }
    let named = |row: &RowAt, key: &str, ty: &str| {
        let path = match row {
            None => format!("{key}.{ty}"),
            Some((table, i)) => format!("{table}[{i}].{key}.{ty}"),
        };
        changed.contains(&path)
    };
    for (row, key, code) in &edits {
        if !org.is_cost_object_type(code) {
            continue;
        }
        let target = match row {
            None => Some(&mut doc.header),
            Some((table, i)) => doc.tables.get_mut(table).and_then(|rows| rows.get_mut(*i)),
        };
        let Some(target) = target else { continue };
        let mut now = Analytics::read_block(key, target.get(key))?;
        if has_cost_object_values(&org, &now) {
            continue;
        }
        let mut cleared = false;
        for ty in &derived {
            if now.get(ty.as_str()).is_some() && !named(row, key, ty.as_str()) {
                now.remove(ty);
                cleared = true;
            }
        }
        if cleared {
            target.insert(key.clone(), now.write_value());
        }
    }
    Ok(())
}

/// Whether `block` has any value of a type that may be a cost object. Two different values give no
/// [`OrgAnalytics::cost_object_of`], but the object has not been removed.
fn has_cost_object_values(org: &super::resolve::OrgAnalytics, block: &Analytics) -> bool {
    block
        .iter()
        .any(|(ty, _)| org.is_cost_object_type(ty.as_str()))
}

/// The sources of the default values in the «Аналітика» blocks of `doc`: `analyticsDefaults` of
/// `doc.get` and `doc.recalculate`, keyed by value path (`analytics.<код>`,
/// `services[3].analytics.<код>`), for the field's grey hint. A value the accountant changed is not
/// listed; one equal to the default counts as the default (from the first source that gives it).
pub(crate) fn default_sources(
    ctx: &dyn crate::posting::BoundedReads,
    doc: &crate::document::Document,
) -> Result<BTreeMap<String, DefaultValue>> {
    let mut out = BTreeMap::new();
    for d in defaults_of(ctx, doc)? {
        let (row, prefix) = match &d.row {
            None => (Some(&doc.header), d.key.clone()),
            Some((table, i)) => (
                doc.tables.get(table).and_then(|rows| rows.get(*i)),
                format!("{table}[{i}].{}", d.key),
            ),
        };
        let Some(row) = row else { continue };
        let stored = Analytics::read_block(&d.key, row.get(&d.key))?;
        if d.value.is_some() && stored.get(d.ty.as_str()) == d.value {
            out.entry(format!("{prefix}.{}", d.ty.as_str()))
                .or_insert(d.source);
        }
    }
    Ok(out)
}

/// The links from a form's «Аналітика» blocks to their side accounts (`FieldMeta::analytics_of`,
/// checked by `App::build`): a link sits on a block and names an `account` field of the same form.
pub(crate) fn side_block_errors(
    what: &str,
    fields: &[crate::meta::FieldMeta],
    errors: &mut Vec<String>,
) {
    for f in fields {
        let Some(account) = &f.analytics_of else {
            continue;
        };
        if f.kind != FieldKind::Analytics {
            errors.push(format!(
                "{what}: field `{}` names the account of its side, but it is not a block «Аналітика»",
                f.name
            ));
        }
        if !fields
            .iter()
            .any(|a| a.name == *account && a.kind == FieldKind::Account)
        {
            errors.push(format!(
                "{what}: block `{}` is of the side of `{account}`, which is not an account field of the same form",
                f.name
            ));
        }
    }
}

/// The source of a block value that a document took without the accountant. The `doc.recalculate` /
/// `doc.get` response gives it by value path (`analyticsDefaults:
/// {"services.0.analytics.projects.project": {"source": "FIELD", "label": "з договору"}}`), and the
/// client shows it as the field's grey hint. The value itself is stored in the body, so reposting
/// reads only the body.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DefaultSource {
    /// The value given by the organization's rule.
    Rule,
    /// A field of the document a module declared as the source of the type (the contract → the
    /// project, the counterparty → the client).
    Field,
    /// Derived from the cost object of the row (`derived_from_cost_object`, `analytics_derived`).
    CostObject,
}

/// A value taken by default: its source and the words of the hint («з договору»).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct DefaultValue {
    pub source: DefaultSource,
    pub label: String,
}

/// The name of the only «Аналітика» block among `fields` (a header, a table row). `None` if there
/// is no block or there are several (the blocks by side of the manual operation, which its posting
/// reads itself).
fn one_block(fields: &[crate::meta::FieldMeta]) -> Option<&str> {
    let mut blocks = fields.iter().filter(|f| f.kind == FieldKind::Analytics);
    match (blocks.next(), blocks.next()) {
        (Some(f), None) => Some(f.name.as_str()),
        _ => None,
    }
}

/// What an «Аналітика» or «Адреса витрат» block shows the accountant: the account of an address and
/// the name of every value, by its path inside the block.
pub(crate) struct BlockNames {
    /// The account code of an address.
    account: Option<String>,
    /// `(path, name)`: `project` of a block, `analytics.expense_item` of an address.
    pub values: Vec<(String, String)>,
}

impl BlockNames {
    /// The names of the values, after the account of an address; empty text for an empty block.
    pub fn text(&self) -> String {
        self.account
            .iter()
            .chain(self.values.iter().map(|(_, name)| name))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// [`BlockNames`] for the value `v` of a field of kind `kind`. A value that does not match the
/// shape of the kind returns the shape error (a form leaves it to the field validation); `kind`
/// must be one of the two block kinds (any other is an internal error).
pub(crate) fn block_names(
    ctx: &crate::ctx::ReadCtx<'_>,
    kind: FieldKind,
    v: &Value,
) -> Result<BlockNames> {
    let (account, values) = match kind {
        FieldKind::Analytics => (None, Analytics::read_block("analytics", Some(v))?),
        FieldKind::CostAddress => match CostAddress::read_value("address", Some(v))? {
            Some(c) => (Some(c.account.code().to_string()), c.analytics),
            None => (None, Analytics::new()),
        },
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Int
        | FieldKind::Decimal
        | FieldKind::Amount
        | FieldKind::Qty
        | FieldKind::Price
        | FieldKind::Rate
        | FieldKind::Date
        | FieldKind::Period
        | FieldKind::Bool
        | FieldKind::Enum
        | FieldKind::Ref
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::AnalyticsSplit => {
            return Err(Error::internal(format!(
                "текст блоку аналітики для поля виду {kind:?}"
            )));
        }
    };
    let inside = if kind == FieldKind::CostAddress {
        "analytics."
    } else {
        ""
    };
    let mut named = Vec::new();
    for (code, value) in values.iter() {
        named.push((format!("{inside}{code}"), ctx.repr(&value.to_string())?));
    }
    Ok(BlockNames {
        account,
        values: named,
    })
}

/// [`BlockNames::text`] of a block: the display value `<field>$` of a form, the order of the
/// accounting policy.
pub(crate) fn block_text(
    ctx: &crate::ctx::ReadCtx<'_>,
    kind: FieldKind,
    v: &Value,
) -> Result<String> {
    Ok(block_names(ctx, kind, v)?.text())
}

/// Attaches the values of the «Аналітика» blocks of `doc` to the sides of its entries. An entry
/// with [`LineRef`] takes that row's block over the header's; an entry without one takes the
/// header's. Values that the posting gave a side win over them. The side also carries the path of
/// the block a value was entered in, so a required type left empty is an error of that field.
/// Nothing is read for a document type that has neither a block nor a split cost address.
pub(crate) fn attach_blocks(
    ctx: &crate::ctx::ReadCtx<'_>,
    meta: &crate::meta::DocumentTypeMeta,
    doc: &crate::document::Document,
    set: &mut crate::document::MovementSet,
) -> Result<()> {
    // A header or a row with one block; a row with blocks by side (the manual operation) gives its
    // values to its sides in its own posting.
    let header_key = one_block(&meta.fields);
    let row_keys: Vec<(&str, &str)> = meta
        .tables
        .iter()
        .filter_map(|t| one_block(&t.fields).map(|f| (t.name.as_str(), f)))
        .collect();
    let splits = meta
        .tables
        .iter()
        .any(|t| super::split::target_of(&t.fields).is_some());
    if header_key.is_none() && row_keys.is_empty() && !splits {
        return Ok(());
    }
    let header = match header_key {
        Some(k) => Analytics::read_block(k, doc.header.get(k))?,
        None => Analytics::new(),
    };
    // A value of one of the account's subconto kinds fills its slot now (`gl::place`).
    let chart = ctx.chart()?;
    // «Розподілити рядок»: the entries of a split row are those of its parts
    if splits {
        super::split::expand(ctx, meta, doc, &chart, set)?;
    }
    // A part of a split block: its values replace those of the row's block.
    let part_of = |hints: &crate::platform::ledger::gl::SideHints| {
        hints
            .part
            .as_ref()
            .filter(|p| p.of_block)
            .map(|p| (p.values.over(&header), Some(p.block.clone())))
    };
    for e in &mut set.gl {
        let row = e.hints.line.and_then(|line| {
            let (_, field) = row_keys.iter().find(|(t, _)| *t == line.table())?;
            Some((line, *field))
        });
        let (values, block) = match (part_of(&e.hints), row) {
            (Some(part), _) => part,
            (None, Some((line, field))) => {
                let path = line.path(field);
                let value = doc
                    .tables
                    .get(line.table())
                    .and_then(|rows| rows.get(line.index()))
                    .and_then(|r| r.get(field));
                let own = Analytics::read_block(&path, value)?;
                (own.over(&header), Some(path))
            }
            (None, None) => (header.clone(), header_key.map(str::to_string)),
        };
        // The values the posting gave win over those of the blocks.
        let h = &mut e.hints;
        let dr = h.dr.over(&values);
        let cr = h.cr.over(&values);
        h.dr = Analytics::new();
        h.cr = Analytics::new();
        crate::platform::ledger::gl::place(
            &chart,
            e.dr.code(),
            dr,
            &mut h.dr,
            &mut e.dr_sub,
            &mut h.dr_placed,
        );
        crate::platform::ledger::gl::place(
            &chart,
            e.cr.code(),
            cr,
            &mut h.cr,
            &mut e.cr_sub,
            &mut h.cr_placed,
        );
        if e.hints.dr_block.is_none() {
            e.hints.dr_block = block.clone();
        }
        if e.hints.cr_block.is_none() {
            e.hints.cr_block = block;
        }
    }
    // The costing requests: their debit is the side of the entry the calculator writes.
    for c in &mut set.costing {
        let row = c.hints.line.and_then(|line| {
            let (_, field) = row_keys.iter().find(|(t, _)| *t == line.table())?;
            Some((line, *field))
        });
        let (values, block) = match (part_of(&c.hints), row) {
            (Some(part), _) => part,
            (None, Some((line, field))) => {
                let path = line.path(field);
                let value = doc
                    .tables
                    .get(line.table())
                    .and_then(|rows| rows.get(line.index()))
                    .and_then(|r| r.get(field));
                let own = Analytics::read_block(&path, value)?;
                (own.over(&header), Some(path))
            }
            (None, None) => (header.clone(), header_key.map(str::to_string)),
        };
        let dr = c.hints.dr.over(&values);
        c.hints.dr = Analytics::new();
        crate::platform::ledger::gl::place(
            &chart,
            &c.dr_account,
            dr,
            &mut c.hints.dr,
            &mut c.dr_sub,
            &mut c.hints.dr_placed,
        );
        if c.hints.dr_block.is_none() {
            c.hints.dr_block = block;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(n: u128) -> Id {
        Id::from_u128(n)
    }

    #[test]
    fn a_row_takes_the_header_and_overrides_it_type_by_type() {
        let header =
            Analytics::of([("projects.project", Some(id(1))), ("division", Some(id(2)))]).unwrap();
        let row = Analytics::of([("projects.project", Some(id(3)))]).unwrap();
        let both = row.over(&header);
        assert_eq!(both.get("projects.project"), Some(id(3)));
        assert_eq!(both.get("division"), Some(id(2)));
        assert_eq!(Analytics::new().over(&header), header);
    }

    #[test]
    fn the_block_reads_its_json_and_names_the_bad_value() {
        let v = serde_json::json!({"division": id(2).to_string(), "user.t1": null, "projects.project": ""});
        let a = Analytics::read_value("analytics", Some(&v))
            .unwrap()
            .unwrap();
        assert_eq!(a.get("division"), Some(id(2)));
        assert_eq!(a.iter().count(), 1);
        assert_eq!(
            a.write_value(),
            serde_json::json!({"division": id(2).to_string()})
        );
        let bad = serde_json::json!({"division": "не id"});
        let e = Analytics::read_value("services.3.analytics", Some(&bad)).unwrap_err();
        assert!(e.to_string().contains("елемент довідника"), "{e}");
        let bad_code = serde_json::json!({"Division": id(2).to_string()});
        assert!(Analytics::read_value("analytics", Some(&bad_code)).is_err());
        assert_eq!(Analytics::read_value("analytics", None).unwrap(), None);
        assert!(Analytics::of([("Bad", Some(id(1)))]).is_err());
    }

    #[test]
    fn a_line_ref_names_the_path_of_its_row() {
        assert_eq!(
            LineRef::new("services", 3).path("analytics.projects.project"),
            "services[3].analytics.projects.project"
        );
    }
}
