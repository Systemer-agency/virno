//! Inputs that carry a document or a catalog item, validated by the LIVR rules of their type
//! ([`meta_schema`](super::meta_schema)).
//!
//! The structure of the object (`id`, `org`, `date`, `header` as an object, rows as objects…) must
//! be valid for the use case to run at all: those errors are returned immediately, together with
//! the format errors of the fields. If only fields have format errors, the use case runs its engine
//! operation in a dry run and reports both sets of errors together. The engine adds what needs the
//! database (references, accounts, fields required on posting, the type's own rules), as the API
//! promises for posting.

use serde_json::{Map, Value, json};

use super::messages::{FieldLabel, Seg, translate_with};
use super::meta_schema::{
    catalog_data_fields, catalog_envelope, document_envelope, document_fields, nested_object_schema,
};
use super::rules::validator;
use super::{InputCtx, Validate};
use crate::catalog::CatalogItemInput;
use crate::ctx::WriteCtx;
use crate::document::Document;
use crate::error::{Error, FieldError, PointerForm, Result, invalid_params_text};
use crate::meta::{CatalogTypeMeta, DocumentTypeMeta, FieldMeta};

/// Labels of a document's fields outside its header and tables.
fn envelope_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "id" => "Ідентифікатор",
        "type" => "Вид документа",
        "org" => "Організація",
        "number" => crate::meta::NUMBER_LABEL,
        "date" => "Дата",
        "seq" => "Порядок у межах дати",
        "status" => "Стан",
        "deletionMark" => "Позначка на вилучення",
        "version" => "Версія",
        "basedOn" => "Документ-підстава",
        "comment" => "Коментар",
        "header" => "Шапка документа",
        "tables" => "Табличні частини",
        "totals" => "Підсумки",
        _ => return None,
    })
}

/// Labels of a catalog item's fields outside its data.
fn item_label(name: &str) -> Option<&'static str> {
    Some(match name {
        "id" => "Ідентифікатор",
        "parent" => "Група",
        "isGroup" => "Група (ознака)",
        "data" => "Реквізити",
        _ => return None,
    })
}

fn meta_label(f: &FieldMeta, row: Option<String>) -> FieldLabel {
    FieldLabel {
        label: Some(f.label.clone()),
        row,
        kind: Some(f.kind),
    }
}

fn field_of(seg: Option<&Seg>) -> Option<&str> {
    match seg {
        Some(Seg::Field(name)) => Some(name.as_str()),
        _ => None,
    }
}

/// How messages name a path in the params of a document input.
fn document_label(
    ctx: &InputCtx<'_>,
    meta: Option<&DocumentTypeMeta>,
    key: &str,
    path: &[Seg],
) -> FieldLabel {
    let plain = |label: Option<String>| FieldLabel {
        label,
        row: None,
        kind: None,
    };
    if field_of(path.first()) != Some(key) {
        return plain(ctx.label(&super::messages::path_text(path)));
    }
    let rest = &path[1..];
    match (field_of(rest.first()), meta) {
        (None, _) => plain(Some("Документ".to_string())),
        (Some("header"), Some(meta)) if rest.len() > 1 => {
            match field_of(rest.get(1)).and_then(|n| meta.header_field(n)) {
                Some(f) => meta_label(f, None),
                None => plain(None),
            }
        }
        (Some("tables"), Some(meta)) if rest.len() > 1 => {
            let Some(table) = field_of(rest.get(1)).and_then(|n| meta.table_meta(n)) else {
                return plain(None);
            };
            match (rest.get(2), field_of(rest.get(3))) {
                (Some(Seg::Index(i)), Some(name)) => {
                    let row = format!("{}, рядок {}", table.label, i + 1);
                    match table.fields.iter().find(|f| f.name == name) {
                        Some(f) => meta_label(f, Some(row)),
                        None => plain(None),
                    }
                }
                (Some(Seg::Index(i)), None) => FieldLabel {
                    label: Some("Рядок".to_string()),
                    row: Some(format!("{}, рядок {}", table.label, i + 1)),
                    kind: None,
                },
                _ => plain(Some(table.label.clone())),
            }
        }
        (Some(name), _) if rest.len() == 1 => plain(envelope_label(name).map(str::to_string)),
        _ => plain(None),
    }
}

/// `doc.header.counterparty` → `counterparty`, `doc.tables.goods[1].qty` → `goods[1].qty`,
/// `doc.date` → `date`: the paths of the engine's document messages.
fn document_path(key: &str, path: &str) -> String {
    let Some(rest) = path.strip_prefix(key).and_then(|r| r.strip_prefix('.')) else {
        return path.to_string();
    };
    for part in ["header.", "tables."] {
        if let Some(field) = rest.strip_prefix(part) {
            return field.to_string();
        }
    }
    rest.to_string()
}

/// The JSON Pointer of a LIVR path of `{doc, …}` in the document (`doc.tables.goods[1].qty` →
/// `/tables/goods/1/qty`, `doc.header.counterparty` → `/header/counterparty`, `doc` → `""`); a
/// path outside the document (`changed[0]`) addresses the params.
fn document_pointer(key: &str, path: &str) -> String {
    if path == key {
        return String::new();
    }
    match path.strip_prefix(key).and_then(|r| r.strip_prefix('.')) {
        Some(rest) => PointerForm::Params.pointer(rest),
        None => PointerForm::Params.pointer(path),
    }
}

/// `item.data.inn` → `data.inn`, `item.name` → `name`: the paths of the engine's catalog
/// messages.
fn item_path(key: &str, path: &str) -> String {
    path.strip_prefix(key)
        .and_then(|r| r.strip_prefix('.'))
        .map_or_else(|| path.to_string(), str::to_string)
}

/// Sorts a document's messages as the engine's own validation does: header and other fields first,
/// then table rows by table (in metadata order) and row number.
pub(super) fn sort_document_messages(messages: &mut [FieldError], tables: &[String]) {
    let key = |m: &FieldError| -> (u8, usize, usize) {
        match m.field.split_once('[') {
            Some((table, rest)) => {
                let t = tables
                    .iter()
                    .position(|t| t == table)
                    // saturate: a table the type does not declare orders last
                    .unwrap_or(tables.len());
                let row = rest
                    .split(']')
                    .next()
                    // saturate: a path without a row index is the first row (0)
                    .and_then(|i| i.parse().ok())
                    // saturate: a path without a row index is the first row (0)
                    .unwrap_or(0);
                (1, t, row)
            }
            None => (0, 0, 0),
        }
    };
    messages.sort_by_key(|m| key(m));
}

/// Merges the format errors found by the LIVR rules into the errors of the engine: the engine's
/// message wins for a field both report.
pub(super) fn merge(mut engine: Vec<FieldError>, pending: Vec<FieldError>) -> Vec<FieldError> {
    for m in pending {
        if !engine.iter().any(|e| e.field == m.field) {
            engine.push(m);
        }
    }
    engine
}

/// Runs an engine operation for an input with pending format errors (see the module docs).
fn run_with_pending<R>(
    ctx: &mut WriteCtx<'_>,
    mut pending: Vec<FieldError>,
    tables: &[String],
    f: impl FnOnce(&mut WriteCtx<'_>) -> Result<R>,
) -> Result<R> {
    if pending.is_empty() {
        return f(ctx);
    }
    let mut messages = match ctx.probe(f) {
        // The rules are stricter than the engine for this value: report them.
        Ok(_) => std::mem::take(&mut pending),
        Err(Error::Validation { messages }) => merge(messages, std::mem::take(&mut pending)),
        // A period lock, a version conflict, an unknown type: as the engine reports it.
        Err(other) => return Err(other),
    };
    sort_document_messages(&mut messages, tables);
    Err(Error::Validation { messages })
}

/// Params with a document under a key (`{doc, …}`); the document is validated by the rules of its
/// type. `doc.recalculate` and document commands take it as is (`{doc}`); other inputs build on it
/// with [`DocInput::validate_with`].
#[derive(Debug, Clone)]
pub struct DocInput {
    pub doc: Document,
    /// The other params, validated and cleaned by the `extra` schema.
    pub params: Map<String, Value>,
    pending: Vec<FieldError>,
    tables: Vec<String>,
}

impl DocInput {
    /// Validates `{doc, …extra}`: `extra` is the LIVR object schema of the other params.
    pub fn validate_with(data: Value, ctx: &InputCtx<'_>, extra: &Value) -> Result<Self> {
        const KEY: &str = "doc";
        // saturate: a request without «doc» is validated as null (the required rule reports it)
        let raw = data.get(KEY).cloned().unwrap_or(Value::Null);
        let meta = raw
            .get("type")
            .and_then(Value::as_str)
            .and_then(|t| ctx.app().document_meta(t));
        let mut envelope = Map::new();
        envelope.insert(
            KEY.into(),
            json!(["required", {"nested_object": document_envelope()}]),
        );
        // saturate: no extra envelope rules, so nothing to add
        envelope.extend(extra.as_object().cloned().unwrap_or_default());
        let envelope = Value::Object(envelope);
        let fields = meta.map(|m| json!({ KEY: nested_object_schema(document_fields(m, false)) }));
        let label = |path: &[Seg]| document_label(ctx, meta, KEY, path);
        let to_errors = |errors: &livr::Errors, schema: &Value| -> Vec<FieldError> {
            translate_with(errors, schema, &data, &label)
                .into_iter()
                .map(|e| FieldError {
                    field: document_path(KEY, &e.field),
                    pointer: Some(document_pointer(KEY, &e.field)),
                    ..e
                })
                .collect()
        };
        let field_errors = match &fields {
            Some(schema) if raw.is_object() => validator(schema)?
                .validate(
                    &json!({ KEY: {"header": raw.get("header"), "tables": raw.get("tables")} }),
                )
                .err()
                .map(|e| to_errors(&e, schema))
                // saturate: a document that passes its schema has no errors
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        let mut out = match validator(&envelope)?.validate(&data) {
            Ok(out) => out,
            Err(errors) => {
                let mut messages = to_errors(&errors, &envelope);
                messages.extend(field_errors);
                return Err(Error::Validation { messages });
            }
        };
        // saturate: a valid envelope is always an object; otherwise there are no params
        let mut params = out.as_object_mut().map(std::mem::take).unwrap_or_default();
        let mut doc = match params.remove(KEY) {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        };
        // The header, tables and totals go to the engine as sent: the rules only checked them.
        for part in ["header", "tables", "totals"] {
            match raw.get(part) {
                Some(v) => doc.insert(part.into(), v.clone()),
                None => doc.remove(part),
            };
        }
        let doc: Document = serde_json::from_value(Value::Object(doc))
            .map_err(|e| Error::field(KEY, format!("Документ: {}", invalid_params_text(&e))))?;
        Ok(DocInput {
            doc,
            params,
            pending: field_errors,
            tables: meta
                .map(|m| m.tables.iter().map(|t| t.name.clone()).collect())
                // saturate: a type without metadata has no tables
                .unwrap_or_default(),
        })
    }

    /// The document, the format errors not yet reported and the order of the table parts (the
    /// runner of a read, `doc_read.rs`).
    pub(super) fn into_parts(self) -> (Document, Vec<FieldError>, Vec<String>) {
        (self.doc, self.pending, self.tables)
    }

    /// The format errors of the fields not yet reported (see [`DocInput::run`]).
    pub fn pending_errors(&self) -> &[FieldError] {
        &self.pending
    }

    /// Runs the engine operation `f` on the document. If there are no format errors, it just runs.
    /// If there are, it runs in a dry run and fails with them merged into the engine's validation
    /// errors (or with the engine's other error: period lock, version conflict…).
    pub fn run<R>(
        self,
        ctx: &mut WriteCtx<'_>,
        f: impl FnOnce(&mut WriteCtx<'_>, Document) -> Result<R>,
    ) -> Result<R> {
        let doc = self.doc;
        run_with_pending(ctx, self.pending, &self.tables, |c| f(c, doc))
    }

    /// Runs the form command «Заповнити» `method` of the document's type, like [`DocInput::run`],
    /// after the single check of its availability, which the command does not repeat: a blank field
    /// that the command needs, or the type's declared check
    /// ([`DocumentType::fill_check`](crate::document::DocumentType::fill_check)), rejects the press
    /// with the error that the form shows as the reason the command is unavailable. A type whose
    /// fill command is not `method` is passed to `f` as it is (`f` says which types it fills).
    pub fn fill<R>(
        self,
        ctx: &mut WriteCtx<'_>,
        method: &str,
        f: impl FnOnce(&mut WriteCtx<'_>, Document) -> Result<R>,
    ) -> Result<R> {
        let doc = self.doc;
        run_with_pending(ctx, self.pending, &self.tables, |c| {
            let read = c.read();
            if read.app().document_type(&doc.doc_type).is_ok() {
                crate::meta::actions::fill_press_check(&read, &doc, method)?;
            }
            f(c, doc)
        })
    }
}

impl Validate for DocInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        Self::validate_with(data, ctx, &json!({}))
    }

    fn schema() -> Value {
        json!({"doc": ["required", {"nested_object": document_envelope()}]})
    }
}

/// Params `{type, item}` of `catalog.save`: the item validated by the rules of the catalog type.
#[derive(Debug, Clone)]
pub struct CatalogInput {
    pub catalog_type: String,
    pub item: CatalogItemInput,
    pending: Vec<FieldError>,
    /// `data.<table>` of the table parts in the order of the metadata: the order of messages.
    tables: Vec<String>,
}

fn catalog_label(meta: Option<&CatalogTypeMeta>, path: &[Seg]) -> FieldLabel {
    let plain = |label: Option<&str>| FieldLabel {
        label: label.map(str::to_string),
        row: None,
        kind: None,
    };
    match (field_of(path.first()), field_of(path.get(1)), path.len()) {
        (Some("type"), _, 1) => plain(Some("Тип довідника")),
        (Some("item"), None, _) => plain(Some("Елемент довідника")),
        (Some("item"), Some("data"), 3) => match (meta, field_of(path.get(2))) {
            (Some(meta), Some(name)) => match meta.fields.iter().find(|f| f.name == name) {
                Some(f) => meta_label(f, None),
                None => plain(None),
            },
            _ => plain(None),
        },
        // A row of a table part: `item.data.<table>[i].<field>`.
        (Some("item"), Some("data"), 5) => {
            let table = meta
                .zip(field_of(path.get(2)))
                .and_then(|(m, t)| m.table_meta(t));
            match (table, path.get(3), field_of(path.get(4))) {
                (Some(t), Some(Seg::Index(i)), Some(name)) => {
                    match t.fields.iter().find(|f| f.name == name) {
                        Some(f) => meta_label(f, Some(format!("{}, рядок {}", t.label, i + 1))),
                        None => plain(None),
                    }
                }
                _ => plain(None),
            }
        }
        // The standard fields as the card names them (`codeLabel`, `nameLabel`).
        (Some("item"), Some("code"), 2) => plain(Some(
            // saturate: a catalog without metadata gets the standard code label
            meta.map_or(crate::meta::CODE_LABEL, |m| m.code_label_text()),
        )),
        (Some("item"), Some("name"), 2) => plain(Some(
            // saturate: a catalog without metadata gets the standard name label
            meta.map_or(crate::meta::NAME_LABEL, |m| m.name_label_text()),
        )),
        (Some("item"), Some(name), 2) => plain(item_label(name)),
        _ => plain(None),
    }
}

impl CatalogInput {
    /// The format errors of the data not yet reported.
    pub fn pending_errors(&self) -> &[FieldError] {
        &self.pending
    }

    /// Runs the engine operation `f` on the item, like [`DocInput::run`].
    pub fn run<R>(
        self,
        ctx: &mut WriteCtx<'_>,
        f: impl FnOnce(&mut WriteCtx<'_>, String, CatalogItemInput) -> Result<R>,
    ) -> Result<R> {
        let (catalog_type, item) = (self.catalog_type, self.item);
        run_with_pending(ctx, self.pending, &self.tables, |c| {
            f(c, catalog_type, item)
        })
    }
}

impl Validate for CatalogInput {
    fn validate(data: Value, ctx: &InputCtx<'_>) -> Result<Self> {
        // saturate: a request without «item» is validated as null (the required rule reports it)
        let raw = data.get("item").cloned().unwrap_or(Value::Null);
        let meta = data
            .get("type")
            .and_then(Value::as_str)
            .and_then(|t| ctx.app().catalog_meta(t));
        let envelope = Self::schema();
        let label = |path: &[Seg]| catalog_label(meta, path);
        let to_errors = |errors: &livr::Errors, schema: &Value| -> Vec<FieldError> {
            translate_with(errors, schema, &data, &label)
                .into_iter()
                .map(|e| {
                    let field = item_path("item", &e.field);
                    FieldError {
                        pointer: Some(PointerForm::Params.pointer(&field)),
                        field,
                        ..e
                    }
                })
                .collect()
        };
        let field_errors = match meta {
            Some(meta) if raw.is_object() => {
                let schema = json!({"item": nested_object_schema(
                    [("data".to_string(), nested_object_schema(catalog_data_fields(meta, false)))]
                        .into_iter()
                        .collect(),
                )});
                validator(&schema)?
                    .validate(&json!({"item": {"data": raw.get("data")}}))
                    .err()
                    .map(|e| to_errors(&e, &schema))
                    // saturate: an item that passes its schema has no errors
                    .unwrap_or_default()
            }
            _ => Vec::new(),
        };
        let out = match validator(&envelope)?.validate(&data) {
            Ok(out) => out,
            Err(errors) => {
                let mut messages = to_errors(&errors, &envelope);
                messages.extend(field_errors);
                return Err(Error::Validation { messages });
            }
        };
        let catalog_type = out
            .get("type")
            .and_then(Value::as_str)
            // saturate: an item without a type is reported by the rule of the type
            .unwrap_or_default()
            .to_string();
        let mut item = match out.get("item") {
            Some(Value::Object(m)) => m.clone(),
            _ => Map::new(),
        };
        match raw.get("data") {
            Some(v) => item.insert("data".into(), v.clone()),
            None => item.remove("data"),
        };
        // `version` of the form (optimistic lock) may also come next to the item.
        if let Some(v) = out.get("version").filter(|v| !v.is_null()) {
            item.entry("version").or_insert_with(|| v.clone());
        }
        let item: CatalogItemInput = serde_json::from_value(Value::Object(item)).map_err(|e| {
            Error::field(
                "item",
                format!("Елемент довідника: {}", invalid_params_text(&e)),
            )
        })?;
        let tables = meta
            .map(|m| {
                m.tables
                    .iter()
                    .map(|t| format!("data.{}", t.name))
                    .collect()
            })
            // saturate: a type without metadata has no tables
            .unwrap_or_default();
        Ok(CatalogInput {
            catalog_type,
            item,
            pending: field_errors,
            tables,
        })
    }

    fn schema() -> Value {
        json!({
            "type": ["required", "string"],
            "item": ["required", {"nested_object": catalog_envelope()}],
            "version": "positive_integer",
        })
    }
}

/// **The response of a writing call that returns a document is built after the commit**. The
/// representation of a document for its form ([`crate::actions::document_response`]: the warnings,
/// the actions, the states of the fields) only reads and writes nothing, and the warnings of an
/// incoming tax invoice walk the history of its goods: computed inside the transaction of
/// `doc.save`, they would hold the only writer of the database for 10 s while another user's
/// `ui.prefs.set` waits. So the answer is built by [`document_answer`]. Inside a call that the
/// dispatcher commits at the top level ([`AnswerAfterCommit`]), that is the document as committed,
/// left for later ([`PendingAnswer`]); the dispatcher completes it after the commit on a snapshot
/// (`App::call_as`), and the server does so on a read connection after it has given back the write
/// connection (`server::rpc`, `Handled`). The document in the response is the committed one (its
/// version): only what is computed around it is read later, so another user's save in between never
/// appears as your own.
const AFTER_COMMIT: &str = "$afterCommit";

thread_local! {
    /// The document answers of the current call wait for its commit ([`AnswerAfterCommit`]).
    static ANSWER_LATER: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// While the guard lives, [`document_answer`] leaves the document representation until after the
/// call commits (`true`) or builds it immediately (`false`). The dispatcher sets `true` around a
/// call it commits at the top level and `false` around everything else (a dry run, a nested call, a
/// call of a method from code), regardless of what the outer call set. Dropping the guard restores
/// the previous value.
pub(crate) struct AnswerAfterCommit {
    before: bool,
}

impl AnswerAfterCommit {
    pub(crate) fn set(later: bool) -> AnswerAfterCommit {
        AnswerAfterCommit {
            before: ANSWER_LATER.with(|c| c.replace(later)),
        }
    }
}

impl Drop for AnswerAfterCommit {
    fn drop(&mut self) {
        ANSWER_LATER.with(|c| c.set(self.before));
    }
}

/// Whether the response of the current call waits for its commit: the dispatcher allows it
/// ([`AnswerAfterCommit`]) and the call is not a call from code.
pub(crate) fn answer_later() -> bool {
    ANSWER_LATER.with(std::cell::Cell::get) && !crate::platform::api::call::in_code_call()
}

/// The key under which the response of a [`crate::usecase::Command`] is left for after the commit:
/// it holds the receipt, and the command's `respond` builds the full response from it on a
/// snapshot.
const RECEIPT: &str = "$receipt";

/// The response of command `method` with receipt `receipt`, left for after the commit. The seal
/// also keeps this for a repeat of its `requestId`.
pub(crate) fn receipt_answer(method: &str, receipt: Value) -> Value {
    json!({ RECEIPT: {"method": method, "receipt": receipt} })
}

/// The response of a writing method that returns the document `doc` it saved or changed without
/// posting it (a copy, an unposting, a deletion mark), with notices about the fields the call
/// filled itself (`choiceNotices`). It is the representation of
/// [`crate::actions::document_response`], built after the commit if the dispatcher allows it
/// ([`AnswerAfterCommit`]), immediately otherwise.
pub fn document_answer(
    ctx: &WriteCtx<'_>,
    doc: &Document,
    notices: &[FieldError],
) -> Result<Value> {
    answer(ctx, doc, notices, Vec::new())
}

/// [`document_answer`] for a method that saves `doc` with its posting: if `doc` is posted (this
/// call posted or reposted it), the response adds the warnings of its posting, i.e. what
/// `check(Commit)` and `check_books` of its type and the extensions reported (warnings that read
/// other documents, which the form does not show). They are computed here, inside the transaction,
/// on the sealed posting. A response read by code (the demo seeding,
/// [`crate::platform::api::call::in_code_call`]) has none and does not pay for them, and neither do
/// postings by code paths that return no form (`repost_range`, the closing, the imports).
pub fn posting_answer(ctx: &WriteCtx<'_>, doc: &Document, notices: &[FieldError]) -> Result<Value> {
    let posting = if doc.is_posted() && !crate::platform::api::call::in_code_call() {
        ctx.warnings_of_posting(doc)?
    } else {
        Vec::new()
    };
    answer(ctx, doc, notices, posting)
}

/// [`document_answer`] with the warnings of the posting `posting`.
fn answer(
    ctx: &WriteCtx<'_>,
    doc: &Document,
    notices: &[FieldError],
    posting: Vec<FieldError>,
) -> Result<Value> {
    if answer_later() {
        return Ok(json!({ AFTER_COMMIT: {
            "document": doc,
            "choiceNotices": notices,
            "postingWarnings": posting,
        }}));
    }
    respond(
        &ctx.read(),
        doc,
        &serde_json::to_value(notices)?,
        &serde_json::to_value(posting)?,
    )
}

/// The representation of `doc` with the notices `notices` and the warnings of its posting `posting`
/// (lists, possibly empty). The posting warnings follow those of the form, and a message the form
/// already has is not repeated.
fn respond(
    ctx: &crate::ctx::ReadCtx<'_>,
    doc: &Document,
    notices: &Value,
    posting: &Value,
) -> Result<Value> {
    let mut v = crate::actions::document_response(ctx, doc)?;
    if notices.as_array().is_some_and(|n| !n.is_empty()) {
        v["choiceNotices"] = notices.clone();
    }
    add_posting_warnings(&mut v, posting);
    Ok(v)
}

/// Appends the warnings of a posting to `warnings` of the representation `v` (a message the form
/// already has is not repeated).
pub(crate) fn add_posting_warnings(v: &mut Value, posting: &Value) {
    let Some(posting) = posting.as_array().filter(|p| !p.is_empty()) else {
        return;
    };
    let mut warnings = match v.get_mut("warnings").map(Value::take) {
        Some(Value::Array(w)) => w,
        // The representation leaves `warnings` out when the form has none.
        None | Some(Value::Null) => Vec::new(),
        Some(other) => vec![other],
    };
    for w in posting {
        if !warnings.contains(w) {
            warnings.push(w.clone());
        }
    }
    v["warnings"] = Value::Array(warnings);
}

/// A response left for after the commit (also the stored response for a repeat with the same
/// `requestId`): either the committed document with its notices ([`document_answer`]) or the
/// receipt of a [`crate::usecase::Command`] ([`receipt_answer`]).
#[derive(Debug, Clone)]
pub struct PendingAnswer {
    kind: Pending,
}

#[derive(Debug, Clone)]
enum Pending {
    Document {
        doc: Box<Document>,
        notices: Value,
        posting: Value,
    },
    Receipt {
        method: String,
        receipt: Value,
    },
}

impl PendingAnswer {
    /// The response left for later that `answer` holds, or `None` if `answer` is already complete.
    pub fn of(answer: &Value) -> Result<Option<PendingAnswer>> {
        if let Some(pending) = answer.get(RECEIPT) {
            let method = pending["method"]
                .as_str()
                .ok_or_else(|| crate::error::Error::internal("квитанція без назви методу"))?
                .to_string();
            return Ok(Some(PendingAnswer {
                kind: Pending::Receipt {
                    method,
                    receipt: pending["receipt"].clone(),
                },
            }));
        }
        let Some(pending) = answer.get(AFTER_COMMIT) else {
            return Ok(None);
        };
        let doc: Document = serde_json::from_value(pending["document"].clone())?;
        let notices = pending
            .get("choiceNotices")
            .cloned()
            .unwrap_or_else(|| json!([]));
        let posting = pending
            .get("postingWarnings")
            .cloned()
            .unwrap_or_else(|| json!([]));
        Ok(Some(PendingAnswer {
            kind: Pending::Document {
                doc: Box::new(doc),
                notices,
                posting,
            },
        }))
    }

    /// The answer completed on the read context `ctx` (a snapshot after the commit): the
    /// representation of the document, or the `respond` of the command over its receipt.
    pub fn complete(&self, ctx: &crate::ctx::ReadCtx<'_>) -> Result<Value> {
        match &self.kind {
            Pending::Document {
                doc,
                notices,
                posting,
            } => respond(ctx, doc, notices, posting),
            Pending::Receipt { method, receipt } => {
                let respond = ctx
                    .app()
                    .rpc_method(method)
                    .and_then(|m| m.ext().respond.clone())
                    .ok_or_else(|| {
                        crate::error::Error::internal(format!(
                            "квитанція методу «{method}», що не є командою"
                        ))
                    })?;
                (respond.0)(ctx, receipt)
            }
        }
    }

    /// The response used when it cannot be completed (the database is busy or closing after the
    /// commit): the document as committed, without the state of its form, or the receipt of the
    /// command. The call did succeed, and the form reads it again on its next change.
    pub fn bare(&self) -> Result<Value> {
        match &self.kind {
            Pending::Document {
                doc,
                notices,
                posting,
            } => {
                let mut v = serde_json::to_value(doc)?;
                if notices.as_array().is_some_and(|n| !n.is_empty()) {
                    v["choiceNotices"] = notices.clone();
                }
                add_posting_warnings(&mut v, posting);
                Ok(v)
            }
            Pending::Receipt { receipt, .. } => Ok(receipt.clone()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_follow_the_engine() {
        assert_eq!(
            document_path("doc", "doc.header.counterparty"),
            "counterparty"
        );
        assert_eq!(
            document_path("doc", "doc.tables.goods[1].qty"),
            "goods[1].qty"
        );
        assert_eq!(document_path("doc", "doc.date"), "date");
        assert_eq!(document_path("doc", "doc"), "doc");
        assert_eq!(document_path("doc", "timeSeq"), "timeSeq");
        assert_eq!(item_path("item", "item.data.inn"), "data.inn");
        assert_eq!(item_path("item", "type"), "type");
    }

    #[test]
    fn engine_messages_win_and_order_is_kept() {
        let engine = vec![
            FieldError::new("goods[0].qty", "рушій"),
            FieldError::new("counterparty", "рушій"),
        ];
        let pending = vec![
            FieldError::new("goods[0].qty", "правило"),
            FieldError::new("date", "правило"),
            FieldError::new("services[1].price", "правило"),
        ];
        let mut merged = merge(engine, pending);
        sort_document_messages(&mut merged, &["goods".into(), "services".into()]);
        let fields: Vec<(&str, &str)> = merged
            .iter()
            .map(|m| (m.field.as_str(), m.message.as_str()))
            .collect();
        assert_eq!(
            fields,
            vec![
                ("counterparty", "рушій"),
                ("date", "правило"),
                ("goods[0].qty", "рушій"),
                ("services[1].price", "правило"),
            ]
        );
    }
}
