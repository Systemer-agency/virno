//! Versions of documents and catalog items and their comparison.
//!
//! * [`diff_documents`] / [`diff_catalog_items`] compare two snapshots by the envelope and header
//!   fields in metadata order, and the rows of table parts by the longest common subsequence of
//!   equal rows: an inserted row is one `added`, not a cascade of `changed`. The engine formats
//!   value texts: references show the **current** name of the item (the engine has no historical
//!   names), enums their label, sums with spaces and a decimal comma.
//! * The summary of a change (`{fields, tables: {goods: {added, removed, changed}}}`) goes to the
//!   journal; the movements of versions are not compared (the history keeps the content of a
//!   document, not its entries).
//! * [`conflict_error`] is the 1005 error for a stale form, with the author of the newer version.

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use kernel::Id;
use kernel::business_time;
use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::Serialize;
use serde_json::{Map, Value, json};

use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{Error, Result};
use crate::fields::Row;
use crate::meta::{FieldKind, FieldMeta, RefKind, TableMeta};

/// The author of a version (the shared schema `UserRef`).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserRef {
    pub id: Id,
    pub name: String,
}

impl JsonSchema for UserRef {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ref:UserRef".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        schemars::json_schema!({"$ref": "#/components/schemas/UserRef"})
    }
}

/// One side of a comparison.
#[derive(Debug, Clone, PartialEq, Serialize, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct VersionRef {
    /// `None` for the unsaved form.
    pub version: Option<i64>,
    pub user: Option<UserRef>,
    pub changed_at: Option<String>,
    pub action: Option<String>,
}

/// A value before and after a change.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BeforeAfter_{T}")]
pub struct BeforeAfter<T> {
    pub before: T,
    pub after: T,
}

/// A changed field.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VersionFieldChange")]
pub struct FieldChange {
    pub path: String,
    pub label: String,
    pub before: Value,
    pub after: Value,
    pub before_text: String,
    pub after_text: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub computed: bool,
}

/// A value of an added or removed row.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[schemars(rename = "VersionCellText")]
pub struct CellText {
    pub label: String,
    pub text: String,
}

/// What happened to a row of a table part ([`RowChange::change`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum RowChangeKind {
    #[value(code = "added")]
    Added,
    #[value(code = "removed")]
    Removed,
    #[value(code = "changed")]
    Changed,
}

/// A changed row of a table part. Row numbers are 1-based, as in the form.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VersionRowChange")]
pub struct RowChange {
    /// `added`, `removed`, `changed`.
    #[schemars(extend("enum" = <RowChangeKind as crate::codes::CodeEnum>::CODES))]
    pub change: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub before: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub after: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<FieldChange>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<CellText>,
}

/// Changes to a table part.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VersionTableDiff")]
pub struct TableDiff {
    pub table: String,
    pub label: String,
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
    pub rows: Vec<RowChange>,
}

/// The difference between two versions of a document.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct DocDiff {
    pub entity: String,
    pub id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub from: VersionRef,
    pub to: VersionRef,
    pub status: Option<BeforeAfter<String>>,
    pub deletion_mark: Option<BeforeAfter<bool>>,
    pub fields: Vec<FieldChange>,
    pub tables: Vec<TableDiff>,
    pub totals: Vec<FieldChange>,
    /// Nothing but the version changed (a repost without changes).
    pub unchanged: bool,
}

/// The difference between two versions of a catalog item.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct CatalogDiff {
    pub entity: String,
    pub id: Id,
    #[serde(rename = "type")]
    pub catalog_type: String,
    pub from: VersionRef,
    pub to: VersionRef,
    pub deletion_mark: Option<BeforeAfter<bool>>,
    pub fields: Vec<FieldChange>,
    pub tables: Vec<TableDiff>,
    pub unchanged: bool,
}

/// The text of a decimal string with grouped thousands and a comma; at least `min_frac` decimals.
fn number_text(s: &str, min_frac: usize) -> String {
    let s = s.trim();
    let (sign, digits) = match s.strip_prefix('-') {
        Some(rest) => ("-", rest),
        None => ("", s),
    };
    // saturate: a number without a fraction has none
    let (int, frac) = digits.split_once('.').unwrap_or((digits, ""));
    if int.is_empty() || !int.bytes().all(|b| b.is_ascii_digit()) {
        return s.to_string();
    }
    let mut frac = frac.trim_end_matches('0').to_string();
    while frac.len() < min_frac {
        frac.push('0');
    }
    let mut grouped = String::new();
    for (i, c) in int.chars().enumerate() {
        if i > 0 && (int.len() - i) % 3 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    if frac.is_empty() {
        format!("{sign}{grouped}")
    } else {
        format!("{sign}{grouped},{frac}")
    }
}

/// The text of a value for a field whose kind has no separate text form: an «Аналітика» or «Адреса
/// витрат» block by the names of its values, a split by the number of its parts, a list by its
/// items. `None` for a value of any other kind.
fn composed_text(ctx: &ReadCtx<'_>, meta: &FieldMeta, v: &Value) -> Option<String> {
    match (meta.kind, v) {
        (FieldKind::Analytics | FieldKind::CostAddress, Value::Object(_)) => {
            // saturate: a block of an old version out of its shape is shown as it is stored
            crate::platform::analytics::doc::block_text(ctx, meta.kind, v).ok()
        }
        (FieldKind::AnalyticsSplit, Value::Object(_)) => {
            Some(crate::platform::analytics::split::text(v))
        }
        (_, Value::Array(items)) if !items.iter().any(|i| i.is_object() || i.is_array()) => Some(
            items
                .iter()
                .map(|i| value_text(ctx, Some(meta), i))
                .collect::<Vec<_>>()
                .join(", "),
        ),
        _ => None,
    }
}

/// How the history shows a value of a field.
pub fn value_text(ctx: &ReadCtx<'_>, meta: Option<&FieldMeta>, v: &Value) -> String {
    if let Some(text) = meta.and_then(|m| composed_text(ctx, m, v)) {
        return text;
    }
    let raw = match v {
        Value::Null => return String::new(),
        Value::String(s) => s.clone(),
        Value::Bool(b) => return if *b { "так".into() } else { "ні".into() },
        Value::Number(n) => n.to_string(),
        // A composite value (an address, a person's name: `typed::composite`) is shown by its
        // one-line form, not by its JSON («Складене значення в загальному коді»).
        Value::Object(o) => {
            return match o.get(crate::typed::composite::PRESENTATION) {
                Some(Value::String(p)) => p.clone(),
                _ => v.to_string(),
            };
        }
        other => return other.to_string(),
    };
    let Some(meta) = meta else {
        return raw;
    };
    match meta.kind {
        FieldKind::Amount | FieldKind::Price | FieldKind::Decimal | FieldKind::Rate => {
            number_text(&raw, 2)
        }
        FieldKind::Qty | FieldKind::Int => number_text(&raw, 0),
        FieldKind::Date => raw
            .parse::<chrono::NaiveDate>()
            // saturate: a value of a date field that is not a date is shown as it is
            .map_or(raw.clone(), kernel::format_date_ua),
        FieldKind::Period => match raw.split_once('-') {
            Some((y, m)) => format!("{m}.{y}"),
            None => raw,
        },
        FieldKind::Bool => match raw.as_str() {
            "true" => "так".into(),
            "false" => "ні".into(),
            _ => raw,
        },
        FieldKind::Enum => meta
            .enum_values
            .as_ref()
            .and_then(|vs| vs.iter().find(|e| e.value == raw))
            // saturate: a value of an enumeration without its label is shown as it is
            .map_or(raw.clone(), |e| e.label.clone()),
        FieldKind::Ref => {
            let Ok(id) = Id::parse(&raw) else {
                return raw;
            };
            let as_doc = meta.ref_kind == Some(RefKind::Document);
            if !as_doc && let Ok(Some(item)) = ctx.catalog_item_opt(&id) {
                return if item.deletion_mark {
                    format!("{} (вилучено)", item.name)
                } else {
                    item.name
                };
            }
            match ctx.document_opt(&id) {
                Ok(Some(d)) => ctx.document_label(&d),
                _ => raw,
            }
        }
        // A line of text, an account code and a composite stored as text read as written.
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => raw,
    }
}

fn clean(row: &Row) -> Row {
    row.iter()
        .filter(|(k, _)| !k.ends_with('$'))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn is_empty(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => true,
        Some(Value::String(s)) => s.is_empty(),
        _ => false,
    }
}

fn same(a: Option<&Value>, b: Option<&Value>) -> bool {
    (is_empty(a) && is_empty(b)) || a == b
}

/// Field changes between two objects: metadata fields in order, then unknown keys.
fn field_changes(
    ctx: &ReadCtx<'_>,
    prefix: &str,
    fields: &[FieldMeta],
    skip: &[&str],
    old: &Row,
    new: &Row,
) -> Vec<FieldChange> {
    let mut out = Vec::new();
    let mut keys: Vec<(String, Option<&FieldMeta>)> =
        fields.iter().map(|f| (f.name.clone(), Some(f))).collect();
    for k in old.keys().chain(new.keys()) {
        if !k.ends_with('$') && !skip.contains(&k.as_str()) && !keys.iter().any(|(n, _)| n == k) {
            keys.push((k.clone(), None));
        }
    }
    for (k, meta) in keys {
        if skip.contains(&k.as_str()) {
            continue;
        }
        let (a, b) = (old.get(&k), new.get(&k));
        if same(a, b) {
            continue;
        }
        // saturate: a field present on one side only is null on the other (added or removed)
        let a = a.cloned().unwrap_or(Value::Null);
        // saturate: a field present on one side only is null on the other (added or removed)
        let b = b.cloned().unwrap_or(Value::Null);
        out.push(FieldChange {
            path: format!("{prefix}{k}"),
            // saturate: a field the metadata does not describe is named by its key
            label: meta.map_or(k.clone(), |m| m.label.clone()),
            before_text: value_text(ctx, meta, &a),
            after_text: value_text(ctx, meta, &b),
            before: a,
            after: b,
            computed: false,
        });
    }
    out
}

/// Pairs of equal rows (indexes into `a` and `b`) by the longest common subsequence.
pub fn lcs_pairs(a: &[Row], b: &[Row]) -> Vec<(usize, usize)> {
    let (n, m) = (a.len(), b.len());
    if n == 0 || m == 0 {
        return Vec::new();
    }
    if n.saturating_mul(m) > 4_000_000 {
        // Huge tables: match only equal rows at the same positions.
        return (0..n.min(m))
            .filter(|&i| a[i] == b[i])
            .map(|i| (i, i))
            .collect();
    }
    let mut dp = vec![vec![0u32; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            dp[i][j] = if a[i] == b[j] {
                dp[i + 1][j + 1] + 1
            } else {
                dp[i + 1][j].max(dp[i][j + 1])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < n && j < m {
        if a[i] == b[j] {
            out.push((i, j));
            i += 1;
            j += 1;
        } else if dp[i + 1][j] >= dp[i][j + 1] {
            i += 1;
        } else {
            j += 1;
        }
    }
    out
}

fn row_values(ctx: &ReadCtx<'_>, fields: &[FieldMeta], row: &Row) -> Vec<CellText> {
    let mut out: Vec<CellText> = fields
        .iter()
        .filter(|f| !is_empty(row.get(&f.name)))
        .map(|f| CellText {
            label: f.label.clone(),
            text: value_text(ctx, Some(f), &row[&f.name]),
        })
        .collect();
    for (k, v) in row {
        if !k.ends_with('$') && !fields.iter().any(|f| f.name == *k) && !is_empty(Some(v)) {
            out.push(CellText {
                label: k.clone(),
                text: value_text(ctx, None, v),
            });
        }
    }
    out
}

/// The row differences of one table part.
pub fn diff_rows(
    ctx: &ReadCtx<'_>,
    name: &str,
    label: &str,
    fields: &[FieldMeta],
    old: &[Row],
    new: &[Row],
) -> TableDiff {
    let a: Vec<Row> = old.iter().map(clean).collect();
    let b: Vec<Row> = new.iter().map(clean).collect();
    let pairs = lcs_pairs(&a, &b);
    let mut rows = Vec::new();
    let (mut i, mut j) = (0, 0);
    let gap = |i0: usize, i1: usize, j0: usize, j1: usize, rows: &mut Vec<RowChange>| {
        let paired = (i1 - i0).min(j1 - j0);
        for k in 0..paired {
            rows.push(RowChange {
                change: RowChangeKind::Changed.code().into(),
                before: Some(i0 + k + 1),
                after: Some(j0 + k + 1),
                fields: field_changes(ctx, "", fields, &[], &a[i0 + k], &b[j0 + k]),
                values: Vec::new(),
            });
        }
        for (k, row) in a.iter().enumerate().take(i1).skip(i0 + paired) {
            rows.push(RowChange {
                change: RowChangeKind::Removed.code().into(),
                before: Some(k + 1),
                after: None,
                fields: Vec::new(),
                values: row_values(ctx, fields, row),
            });
        }
        for (k, row) in b.iter().enumerate().take(j1).skip(j0 + paired) {
            rows.push(RowChange {
                change: RowChangeKind::Added.code().into(),
                before: None,
                after: Some(k + 1),
                fields: Vec::new(),
                values: row_values(ctx, fields, row),
            });
        }
    };
    for &(pi, pj) in &pairs {
        gap(i, pi, j, pj, &mut rows);
        i = pi + 1;
        j = pj + 1;
    }
    gap(i, a.len(), j, b.len(), &mut rows);
    let count = |c: RowChangeKind| rows.iter().filter(|r| r.change == c.code()).count();
    TableDiff {
        table: name.to_string(),
        label: label.to_string(),
        added: count(RowChangeKind::Added),
        removed: count(RowChangeKind::Removed),
        changed: count(RowChangeKind::Changed),
        rows,
    }
}

fn table_diffs(
    ctx: &ReadCtx<'_>,
    tables: &[TableMeta],
    old: &IndexMap<String, Vec<Row>>,
    new: &IndexMap<String, Vec<Row>>,
) -> Vec<TableDiff> {
    let mut names: Vec<(String, String, &[FieldMeta], &[String])> = tables
        .iter()
        .map(|t| {
            (
                t.name.clone(),
                t.label.clone(),
                t.fields.as_slice(),
                t.service_keys.as_slice(),
            )
        })
        .collect();
    for k in old.keys().chain(new.keys()) {
        if !names.iter().any(|(n, ..)| n == k) {
            names.push((k.clone(), k.clone(), &[], &[]));
        }
    }
    // The rows of a side without the keys the program writes for itself; a table present in one
    // version only is empty in the other.
    let rows_of = |side: &IndexMap<String, Vec<Row>>, name: &str, service: &[String]| {
        side.get(name)
            .into_iter()
            .flatten()
            .map(|row| {
                row.iter()
                    .filter(|(k, _)| !service.contains(k))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect()
            })
            .collect::<Vec<Row>>()
    };
    names
        .into_iter()
        .map(|(name, label, fields, service)| {
            diff_rows(
                ctx,
                &name,
                &label,
                fields,
                &rows_of(old, &name, service),
                &rows_of(new, &name, service),
            )
        })
        .filter(|t| !t.rows.is_empty())
        .collect()
}

fn envelope_row(doc: &Document) -> Row {
    let mut r = Map::new();
    r.insert("number".into(), json!(doc.number));
    r.insert("date".into(), json!(doc.date));
    r.insert("comment".into(), json!(doc.comment));
    r.insert("basedOn".into(), json!(doc.based_on));
    r
}

fn envelope_fields() -> Vec<FieldMeta> {
    vec![
        FieldMeta::string("number", crate::meta::NUMBER_LABEL),
        FieldMeta::date("date", "Дата"),
        FieldMeta::string("comment", "Коментар"),
        FieldMeta::document_ref("basedOn", "Документ-підстава", "document"),
    ]
}

/// `doc` without its cost columns ([`crate::meta::DocumentTypeMeta::cost_column`]): without the
/// column in every row of the cost table, and without its total.
fn without_cost_columns(meta: Option<&crate::meta::DocumentTypeMeta>, doc: &Document) -> Document {
    let mut doc = doc.clone();
    for c in meta.into_iter().flat_map(|m| &m.cost_columns) {
        for row in doc.tables.get_mut(&c.table).into_iter().flatten() {
            row.remove(&c.column);
        }
        if let Some(total) = &c.total {
            doc.totals.remove(total);
        }
    }
    doc
}

/// The totals of a document as fields, named as the line under the form names them
/// ([`crate::meta::DocumentTypeMeta::total_labels`]); a total is an amount unless its label says
/// otherwise. A total of a type the build does not have is an amount named by its key.
fn total_fields(
    meta: Option<&crate::meta::DocumentTypeMeta>,
    old: &Document,
    new: &Document,
) -> Vec<FieldMeta> {
    let mut out: Vec<FieldMeta> = meta
        .into_iter()
        .flat_map(|m| &m.total_labels)
        // saturate: a total without its own kind is an amount (`TotalLabel::kind`)
        .map(|t| FieldMeta::new(&t.key, &t.label, t.kind.unwrap_or(FieldKind::Amount)))
        .collect();
    for k in old.totals.keys().chain(new.totals.keys()) {
        if !out.iter().any(|f| f.name == *k) {
            out.push(FieldMeta::amount(k, k));
        }
    }
    out
}

/// The difference between two snapshots of a document.
pub fn diff_documents(
    ctx: &dyn crate::InteractiveReads,
    old: &Document,
    new: &Document,
    from: VersionRef,
    to: VersionRef,
) -> Result<DocDiff> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let meta = ctx.app().document_meta(&new.doc_type);
    // The cost columns are figures from the books: a posted document shows those of its entries, a
    // stored version the estimate made when it was filled. Neither is a change the accountant made.
    let (old, new) = (
        &without_cost_columns(meta, old),
        &without_cost_columns(meta, new),
    );
    // saturate: a type the build does not have compares its fields by their keys
    let header_fields = meta.map_or(&[][..], |m| m.fields.as_slice());
    // saturate: a type the build does not have compares its fields by their keys
    let tables = meta.map_or(&[][..], |m| m.tables.as_slice());
    let env = envelope_fields();
    let mut fields = field_changes(ctx, "", &env, &[], &envelope_row(old), &envelope_row(new));
    // The keys the program writes for itself (`service_keys`) are no field of the form: they have
    // no name and the accountant changed none of them.
    let service: Vec<&str> = meta
        .into_iter()
        .flat_map(|m| &m.service_keys)
        .map(String::as_str)
        .collect();
    fields.extend(field_changes(
        ctx,
        "header.",
        header_fields,
        &service,
        &clean(&old.header),
        &clean(&new.header),
    ));
    let tables = table_diffs(ctx, tables, &old.tables, &new.tables);
    let mut totals = field_changes(
        ctx,
        "totals.",
        &total_fields(meta, old, new),
        &[],
        &clean(&old.totals),
        &clean(&new.totals),
    );
    for t in &mut totals {
        t.computed = true;
    }
    let status = (old.status != new.status).then(|| BeforeAfter {
        before: old.status.code().to_string(),
        after: new.status.code().to_string(),
    });
    let deletion_mark = (old.deletion_mark != new.deletion_mark).then_some(BeforeAfter {
        before: old.deletion_mark,
        after: new.deletion_mark,
    });
    let unchanged = fields.is_empty()
        && tables.is_empty()
        && totals.is_empty()
        && status.is_none()
        && deletion_mark.is_none();
    Ok(DocDiff {
        entity: super::AuditEntity::Document.code().into(),
        id: new.id,
        doc_type: new.doc_type.clone(),
        from,
        to,
        status,
        deletion_mark,
        fields,
        tables,
        totals,
        unchanged,
    })
}

fn item_envelope(item: &CatalogItem) -> Row {
    let mut r = Map::new();
    r.insert("code".into(), json!(item.code));
    r.insert("name".into(), json!(item.name));
    r.insert("parent".into(), json!(item.parent));
    r.insert("isGroup".into(), json!(item.is_group));
    r
}

fn item_tables(item: &CatalogItem, tables: &[TableMeta]) -> IndexMap<String, Vec<Row>> {
    tables
        .iter()
        .map(|t| {
            let rows = item
                .data
                .get(&t.name)
                .and_then(Value::as_array)
                .map(|rows| rows.iter().filter_map(|r| r.as_object().cloned()).collect())
                // saturate: a version without the table has no rows
                .unwrap_or_default();
            (t.name.clone(), rows)
        })
        .collect()
}

/// The difference between two snapshots of a catalog item.
pub fn diff_catalog_items(
    ctx: &dyn crate::InteractiveReads,
    old: &CatalogItem,
    new: &CatalogItem,
    from: VersionRef,
    to: VersionRef,
) -> Result<CatalogDiff> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let meta = ctx.app().catalog_meta(&new.catalog_type);
    // saturate: a catalog the build does not have compares its fields by their keys
    let data_fields = meta.map_or(&[][..], |m| m.fields.as_slice());
    // saturate: a catalog the build does not have compares its fields by their keys
    let tables = meta.map_or(&[][..], |m| m.tables.as_slice());
    // The standard fields as the card names them (`codeLabel`, `nameLabel`).
    let env = vec![
        FieldMeta::string(
            "code",
            // saturate: a catalog without metadata gets the standard code label
            meta.map_or(crate::meta::CODE_LABEL, |m| m.code_label_text()),
        ),
        FieldMeta::string(
            "name",
            // saturate: a catalog without metadata gets the standard name label
            meta.map_or(crate::meta::NAME_LABEL, |m| m.name_label_text()),
        ),
        FieldMeta::reference("parent", "Група", &new.catalog_type),
        FieldMeta::boolean("isGroup", "Група"),
    ];
    let mut fields = field_changes(ctx, "", &env, &[], &item_envelope(old), &item_envelope(new));
    let skip: Vec<&str> = tables.iter().map(|t| t.name.as_str()).collect();
    fields.extend(field_changes(
        ctx,
        "data.",
        data_fields,
        &skip,
        &clean(&old.data),
        &clean(&new.data),
    ));
    let tables = table_diffs(
        ctx,
        tables,
        &item_tables(old, tables),
        &item_tables(new, tables),
    );
    let deletion_mark = (old.deletion_mark != new.deletion_mark).then_some(BeforeAfter {
        before: old.deletion_mark,
        after: new.deletion_mark,
    });
    let unchanged = fields.is_empty() && tables.is_empty() && deletion_mark.is_none();
    Ok(CatalogDiff {
        entity: super::AuditEntity::Catalog.code().into(),
        id: new.id,
        catalog_type: new.catalog_type.clone(),
        from,
        to,
        deletion_mark,
        fields,
        tables,
        unchanged,
    })
}

/// How many rows of a table part a change added, removed and changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "VersionTableCounts")]
pub struct TableCounts {
    pub added: usize,
    pub removed: usize,
    pub changed: usize,
}

/// `{fields, tables}` of a change: the number of changed fields and the rows of each table part.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "VersionChangeSummary")]
pub struct ChangeSummary {
    pub fields: usize,
    /// By the code of the table part.
    pub tables: IndexMap<String, TableCounts>,
}

impl ChangeSummary {
    /// The summary of the difference between two versions of a document.
    pub fn of(d: &DocDiff) -> ChangeSummary {
        summary_of(d.fields.len(), &d.tables)
    }
}

fn summary_of(fields: usize, tables: &[TableDiff]) -> ChangeSummary {
    ChangeSummary {
        fields,
        tables: tables
            .iter()
            .map(|d| {
                (
                    d.table.clone(),
                    TableCounts {
                        added: d.added,
                        removed: d.removed,
                        changed: d.changed,
                    },
                )
            })
            .collect(),
    }
}

/// `{fields, tables}` of a change of a document.
pub fn document_change(ctx: &ReadCtx<'_>, old: &Document, new: &Document) -> Result<ChangeSummary> {
    let d = diff_documents(ctx, old, new, VersionRef::default(), VersionRef::default())?;
    Ok(summary_of(d.fields.len(), &d.tables))
}

/// `{fields, tables}` of a change of a catalog item.
pub fn catalog_change(
    ctx: &dyn crate::InteractiveReads,
    old: &CatalogItem,
    new: &CatalogItem,
) -> Result<ChangeSummary> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let d = diff_catalog_items(ctx, old, new, VersionRef::default(), VersionRef::default())?;
    Ok(summary_of(d.fields.len(), &d.tables))
}

/// `{fields, tables}` of a change of a document for the journal.
pub fn document_summary(ctx: &ReadCtx<'_>, old: &Document, new: &Document) -> Result<Value> {
    Ok(serde_json::to_value(document_change(ctx, old, new)?)?)
}

/// `{fields, tables}` of a change of a catalog item for the journal.
pub fn catalog_summary(ctx: &ReadCtx<'_>, old: &CatalogItem, new: &CatalogItem) -> Result<Value> {
    Ok(serde_json::to_value(catalog_change(ctx, old, new)?)?)
}

/// A stored version: who, when, what.
#[derive(Debug, Clone, PartialEq)]
pub struct VersionInfo {
    pub version: i64,
    pub action: String,
    pub status: Option<String>,
    pub user_id: Option<Id>,
    pub changed_at: String,
    pub restored_from: Option<i64>,
    pub same_as: Option<i64>,
    /// The module, with its version, that wrote a document version (the authorship of a write,
    /// `ledger::writer::author`); `None` for a card version.
    pub module: Option<ModuleRef>,
}

pub use crate::platform::ledger::writer::author::ModuleRef;

impl VersionInfo {
    pub fn version_ref(&self, ctx: &dyn crate::InteractiveReads) -> Result<VersionRef> {
        let ctx = crate::platform::api::interactive::platform_reads(ctx);
        Ok(VersionRef {
            version: Some(self.version),
            user: Some(user_ref(ctx, self.user_id.as_ref())?),
            changed_at: Some(self.changed_at.clone()),
            action: Some(self.action.clone()),
        })
    }
}

/// `{id, name}` of an author (`«Система»` for legacy rows).
pub fn user_ref(ctx: &dyn crate::InteractiveReads, id: Option<&Id>) -> Result<UserRef> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    Ok(UserRef {
        // saturate: a version without an author is of the system user
        id: id.copied().unwrap_or(crate::users::SYSTEM_USER),
        name: ctx.user_name(id)?,
    })
}

fn doc_info_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<VersionInfo> {
    Ok(VersionInfo {
        version: r.get(0)?,
        action: r.get(1)?,
        status: r.get(2)?,
        user_id: r.get(3)?,
        changed_at: r.get(4)?,
        restored_from: r.get(5)?,
        same_as: r.get(6)?,
        module: match (
            r.get::<_, Option<String>>(7)?,
            r.get::<_, Option<String>>(8)?,
        ) {
            (Some(code), Some(version)) => Some(ModuleRef {
                label: r
                    .get::<_, Option<String>>(9)?
                    .unwrap_or_else(|| code.clone()),
                code,
                version,
            }),
            _ => None,
        },
    })
}

const DOC_INFO_COLS: &str = "version, action, status, user_id, changed_at, restored_from, same_as,
     (SELECT v.code FROM sys_core_module_versions v WHERE v.id = author),
     (SELECT v.version FROM sys_core_module_versions v WHERE v.id = author),
     (SELECT m.label FROM sys_core_module_versions v JOIN sys_core_modules m ON m.code = v.code
       WHERE v.id = author)";

/// All versions of a document, oldest first.
pub fn doc_versions(ctx: &dyn crate::InteractiveReads, id: &Id) -> Result<Vec<VersionInfo>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut stmt = ctx.conn().prepare_cached(&format!(
        "SELECT {DOC_INFO_COLS} FROM pri_core_document_versions WHERE doc_id = ?1 ORDER BY version"
    ))?;
    let rows = stmt.query_map([id], doc_info_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// One version of a document.
pub fn doc_version_info(
    ctx: &dyn crate::InteractiveReads,
    id: &Id,
    version: i64,
) -> Result<Option<VersionInfo>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    Ok(ctx
        .conn()
        .prepare_cached(&format!(
            "SELECT {DOC_INFO_COLS} FROM pri_core_document_versions WHERE doc_id = ?1 AND version = ?2"
        ))?
        .query_row(params![id, version], doc_info_row)
        .optional()?)
}

fn version_not_found(entity: &str, id: &Id, version: i64) -> Error {
    Error::not_found(entity, id, format!("Версію {version} не знайдено"))
}

/// A document's snapshot at a version, with `same_as` resolved.
pub fn load_doc_version(
    ctx: &dyn crate::InteractiveReads,
    id: &Id,
    version: i64,
) -> Result<Document> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let row: Option<(String, Option<i64>, String)> = ctx
        .conn()
        .prepare_cached(
            "SELECT body, same_as, status FROM pri_core_document_versions WHERE doc_id = ?1 AND version = ?2",
        )?
        .query_row(params![id, version], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    let (body, same_as, status) =
        row.ok_or_else(|| version_not_found("docVersion", id, version))?;
    let body = match (body.is_empty(), same_as) {
        (true, Some(src)) => ctx.conn().query_row(
            "SELECT body FROM pri_core_document_versions WHERE doc_id = ?1 AND version = ?2",
            params![id, src],
            |r| r.get::<_, String>(0),
        )?,
        _ => body,
    };
    let mut doc: Document = serde_json::from_str(&body)?;
    doc.version = version;
    if let Ok(s) = serde_json::from_value(json!(status)) {
        doc.status = s;
    }
    Ok(doc)
}

/// The last version of a document.
pub fn last_doc_version(ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<VersionInfo>> {
    Ok(ctx
        .conn()
        .prepare_cached(&format!(
                "SELECT {DOC_INFO_COLS} FROM pri_core_document_versions WHERE doc_id = ?1 ORDER BY version DESC LIMIT 1"
            ))?
        .query_row([id],
            doc_info_row,
        )
        .optional()?)
}

fn catalog_info_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<VersionInfo> {
    Ok(VersionInfo {
        version: r.get(0)?,
        action: r.get(1)?,
        status: None,
        user_id: r.get(2)?,
        changed_at: r.get(3)?,
        restored_from: r.get(4)?,
        same_as: None,
        module: None,
    })
}

const CATALOG_INFO_COLS: &str = "version, action, user_id, changed_at, restored_from";

/// All versions of a catalog item, oldest first.
pub fn catalog_versions(ctx: &dyn crate::InteractiveReads, id: &Id) -> Result<Vec<VersionInfo>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut stmt = ctx.conn().prepare_cached(&format!(
        "SELECT {CATALOG_INFO_COLS} FROM pri_core_catalog_versions WHERE item_id = ?1 ORDER BY version"
    ))?;
    let rows = stmt.query_map([id], catalog_info_row)?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The last version of a catalog item.
pub fn last_catalog_version(ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<VersionInfo>> {
    Ok(ctx
        .conn()
        .prepare_cached(&format!(
                "SELECT {CATALOG_INFO_COLS} FROM pri_core_catalog_versions WHERE item_id = ?1 ORDER BY version DESC LIMIT 1"
            ))?
        .query_row([id],
            catalog_info_row,
        )
        .optional()?)
}

/// One version of a catalog item.
pub fn catalog_version_info(
    ctx: &dyn crate::InteractiveReads,
    id: &Id,
    version: i64,
) -> Result<Option<VersionInfo>> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    Ok(ctx
        .conn()
        .prepare_cached(&format!(
            "SELECT {CATALOG_INFO_COLS} FROM pri_core_catalog_versions WHERE item_id = ?1 AND version = ?2"
        ))?
        .query_row(params![id, version], catalog_info_row)
        .optional()?)
}

/// The snapshot of a catalog item at a version. An item without versions has only its current
/// state, which is version 1 for `version = 1`.
pub fn load_catalog_version(
    ctx: &dyn crate::InteractiveReads,
    id: &Id,
    version: i64,
) -> Result<CatalogItem> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let body: Option<String> = ctx
        .conn()
        .prepare_cached(
            "SELECT body FROM pri_core_catalog_versions WHERE item_id = ?1 AND version = ?2",
        )?
        .query_row(params![id, version], |r| r.get(0))
        .optional()?;
    match body {
        Some(b) => {
            let mut item: CatalogItem = serde_json::from_str(&b)?;
            item.version = version;
            Ok(item)
        }
        None => {
            let current = ctx.catalog_item_opt(id)?;
            match current {
                Some(c) if c.version == version => Ok(c),
                _ => Err(version_not_found("catalogVersion", id, version)),
            }
        }
    }
}

/// The Kyiv time of a stored UTC timestamp: `10:42` today, `29.10.2026 16:05` otherwise.
pub fn when_text(at: &str) -> String {
    when_text_on(at, business_time::now().date_naive())
}

/// [`when_text`] for a given business date `today`.
fn when_text_on(at: &str, today: chrono::NaiveDate) -> String {
    match at.parse::<DateTime<Utc>>() {
        Ok(t) => {
            let local = business_time::at(t);
            if local.date_naive() == today {
                local.format("%H:%M").to_string()
            } else {
                local.format("%d.%m.%Y %H:%M").to_string()
            }
        }
        Err(_) => at.to_string(),
    }
}

/// «05.11.2026 10:42:07» in Kyiv time: the full moment, for exports (the journal CSV / PDF,
/// where «10:42» of today would lose the date once the file is kept).
pub fn datetime_text(at: &str) -> String {
    match at.parse::<DateTime<Utc>>() {
        Ok(t) => business_time::at(t).format("%d.%m.%Y %H:%M:%S").to_string(),
        Err(_) => at.to_string(),
    }
}

/// A stale form: the object that the user is editing, its stored version, the form's version and
/// the last change of the stored one (`by` is `None` when the journal does not know the author).
pub struct StaleForm<'a> {
    /// `"document"` or `"catalog"`.
    pub entity: &'a str,
    pub id: &'a Id,
    pub label: &'a str,
    pub current: i64,
    pub yours: i64,
    pub by: Option<Id>,
    pub at: &'a str,
    pub action: &'a str,
}

/// 1005 of a stale form: who changed the object and when, three variants of the text.
pub fn conflict_error(ctx: &ReadCtx<'_>, form: &StaleForm<'_>) -> Result<Error> {
    let StaleForm {
        entity,
        id,
        label,
        current,
        yours,
        by,
        at,
        action,
    } = *form;
    let who = user_ref(ctx, by.as_ref())?;
    let when = when_text(at);
    let changed = if who.id == ctx.actor().user_id && !ctx.actor().is_system() {
        format!("його змінено у вашому іншому вікні ({when})")
    } else if who.id == crate::users::SYSTEM_USER {
        format!(
            "його змінено під час службової операції (перепроведення або закриття місяця), {when}"
        )
    } else {
        format!("його змінено: {}, {when}", who.name)
    };
    let object = if entity == "document" {
        format!("документ «{label}»")
    } else {
        format!("«{label}»")
    };
    let message = format!(
        "Поки ви редагували {object}, {changed} (версія {current}, у вашій формі — {yours}). Ваші зміни ще не записано. Натисніть «Порівняти», щоб побачити зміни, або «Оновити», щоб завантажити актуальну версію"
    );
    Ok(Error::conflict_with(
        message,
        json!({"kind": "CONFLICT", "entity": entity, "id": id, "currentVersion": current,
               "yourVersion": yours, "changedBy": {"id": who.id, "name": who.name},
               "changedAt": at, "action": action}),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn row(v: Value) -> Row {
        v.as_object().unwrap().clone()
    }

    fn rows(xs: &[i64]) -> Vec<Row> {
        xs.iter().map(|x| row(json!({"x": x}))).collect()
    }

    #[test]
    fn times_of_the_journal_are_kyiv_time() {
        // 23:30 UTC on 31.12 is 01:30 on 01.01 in Kyiv (UTC+2), regardless of the machine's time
        // zone
        let at = "2025-12-31T23:30:00.000Z";
        let new_year = chrono::NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        assert_eq!(when_text_on(at, new_year), "01:30");
        assert_eq!(
            when_text_on(at, new_year.succ_opt().unwrap()),
            "01.01.2026 01:30"
        );
        assert_eq!(datetime_text(at), "01.01.2026 01:30:00");
        // Summer time: UTC+3 («з 10:12» of a change made at 07:12 UTC).
        let july = chrono::NaiveDate::from_ymd_opt(2026, 7, 15).unwrap();
        assert_eq!(when_text_on("2026-07-15T07:12:00.000Z", july), "10:12");
        assert_eq!(
            datetime_text("2026-07-15T07:12:05.000Z"),
            "15.07.2026 10:12:05"
        );
        // Not a timestamp: as is.
        assert_eq!(when_text_on("вчора", july), "вчора");
        assert_eq!(datetime_text("вчора"), "вчора");
    }

    #[test]
    fn numbers_are_shown_with_a_comma() {
        assert_eq!(number_text("120.0000", 2), "120,00");
        assert_eq!(number_text("1875.5", 2), "1 875,50");
        assert_eq!(number_text("15.000", 0), "15");
        assert_eq!(number_text("-1234567.125", 2), "-1 234 567,125");
        assert_eq!(number_text("abc", 2), "abc");
    }

    #[test]
    fn diff_rows_lcs() {
        let t = crate::testing::TestApp::new();
        t.read(|ctx| {
            // An inserted row is one `added`, not a cascade of `changed`.
            let d = diff_rows(
                ctx,
                "goods",
                "Товари",
                &[],
                &rows(&[1, 2, 3]),
                &rows(&[1, 9, 2, 3]),
            );
            assert_eq!((d.added, d.removed, d.changed), (1, 0, 0));
            assert_eq!(d.rows[0].after, Some(2));
            // The same table: no difference.
            let d = diff_rows(ctx, "goods", "Товари", &[], &rows(&[1, 2]), &rows(&[1, 2]));
            assert!(d.rows.is_empty());
            // a changed middle row
            let d = diff_rows(
                ctx,
                "goods",
                "Товари",
                &[],
                &rows(&[1, 2, 3]),
                &rows(&[1, 5, 3]),
            );
            assert_eq!((d.added, d.removed, d.changed), (0, 0, 1));
            assert_eq!(d.rows[0].fields[0].path, "x");
            assert_eq!(d.rows[0].before, Some(2));
            // a removed last row
            let d = diff_rows(
                ctx,
                "goods",
                "Товари",
                &[],
                &rows(&[1, 2, 3]),
                &rows(&[1, 2]),
            );
            assert_eq!((d.added, d.removed, d.changed), (0, 1, 0));
            Ok(())
        });
    }

    /// Applies a row difference to `a` (by row numbers) and returns the result.
    fn apply(a: &[Row], b: &[Row], d: &TableDiff) -> Vec<Row> {
        // Rows of `b` not reported as added or changed must be equal rows of `a`, in order.
        let mut kept: Vec<Row> = a.to_vec();
        let removed: Vec<usize> = d
            .rows
            .iter()
            .filter(|r| r.change == "removed" || r.change == "changed")
            .filter_map(|r| r.before)
            .collect();
        kept = kept
            .into_iter()
            .enumerate()
            .filter(|(i, _)| !removed.contains(&(i + 1)))
            .map(|(_, r)| r)
            .collect();
        let new_rows: Vec<usize> = d
            .rows
            .iter()
            .filter(|r| r.change == "added" || r.change == "changed")
            .filter_map(|r| r.after)
            .collect();
        let mut out = Vec::new();
        let mut k = kept.into_iter();
        for (j, r) in b.iter().enumerate() {
            if new_rows.contains(&(j + 1)) {
                out.push(r.clone());
            } else {
                out.push(k.next().expect("an unchanged row"));
            }
        }
        out
    }

    proptest! {
        #[test]
        fn applying_the_difference_gives_the_new_rows(
            a in proptest::collection::vec(0i64..5, 0..8),
            b in proptest::collection::vec(0i64..5, 0..8),
        ) {
            let t = crate::testing::TestApp::new();
            let (ra, rb) = (rows(&a), rows(&b));
            let d = t.read(|ctx| Ok(diff_rows(ctx, "t", "T", &[], &ra, &rb)));
            prop_assert_eq!(apply(&ra, &rb, &d), rb.clone());
            prop_assert_eq!(d.rows.is_empty(), ra == rb);
        }
    }
}
