//! Strict input: `doc.save`, `catalog.save` and «на підставі» reject a key that is not a field of
//! the type with 1001 «Невідоме поле «…»», bound to the key's path (`code: UNKNOWN_FIELD`). All
//! such keys are reported at once, together with the other field errors. A misspelt name (`amout`
//! next to `amount`) shows up immediately instead of lying silently in the body.
//!
//! **What is known.**
//! * the keys of a typed document type's structure that the form does not show
//!   (`#[field(no_meta)]`: `sourceDocuments` of a consolidated tax invoice, the periods of an
//!   accrual row that the calculation writes): the `service_keys` in the metadata of the type and
//!   of its tables (not serialized), filled from the structures (`header_of`, `data_of`,
//!   `TableMeta::of`, `#[derive(DocTables)]`), and the header of a registered typed type;
//! * the fields of the type: those of its structure and those other modules add
//!   (`document_extension_after` / `document_extension_fields`, `catalog_extension*`; after
//!   `App::build` they are fields of the type metadata, so a registered extension passes and an
//!   extension of a module outside the build does not);
//! * the table parts of the type (`tables.<name>` of a document, `data.<name>` of a card) and, in
//!   their rows, the table's fields;
//! * in a row of a table that «Заповнити» fills (`DocumentType::filled_tables`), the row's origin
//!   (`rowOrigin`: kept, because the fill merge reads it);
//! * the service keys, listed here: the display values the server adds to a response (`<field>$`)
//!   and the party roles (`<field>$role`, `<field>$role$`), which input drops
//!   (`catalog::strip_display`); the `org` of a card in a catalog kept by organization is a field
//!   of its metadata (`App::build` requires it). The envelope of a document (`id`, `number`,
//!   `date`, `comment`, `basedOn`, …) and of a card (`code`, `name`, `parent`, `isGroup`) is not
//!   part of the body and is not checked here: the strict params of the call check it against its
//!   published schemas (`access::check_params`, `openrpc::own_body`: `DocumentInput` ∪ `Document`,
//!   `CatalogItemInput` ∪ `CatalogItem`). A document's `totals` are computed by the recalculation
//!   and are not checked.
//! * the parts of a composite value (an address) are checked by its own normalization: an unknown
//!   part gives «Невідома частина адреси «…»» under `<field>.<part>`.
//!
//! **Previously saved bodies** (an earlier program version stored any key): saving a stored
//! document or card drops the unknown keys it already holds with the same value, since the client
//! sends back what it read and such a key is not a new input mistake ([`drop_document_keys`],
//! [`drop_catalog_keys`]); a copy and a restored version drop every unknown key. The integrity rule
//! «тіло відповідає структурі» names the unknown keys in stored bodies (`typed::bodies`).

use serde_json::Value;

use crate::app::App;
use crate::document::Document;
use crate::error::FieldError;
use crate::fields::Row;
use crate::meta::{CatalogTypeMeta, DocumentTypeMeta, FieldMeta, TableMeta};

/// The error code for an unknown key.
pub const UNKNOWN_FIELD: &str = "UNKNOWN_FIELD";

/// Whether a body key is a service key that the server writes into responses (the display value
/// `<field>$`, a party role `<field>$role`, `<field>$role$`): input drops it, so it is never an
/// unknown field.
pub fn is_service_key(key: &str) -> bool {
    key.ends_with('$')
        || key.ends_with(crate::document::party::ROLE_SUFFIX)
        // The marks of derived fields, including those of fields that an extension adds.
        || key == crate::platform::meta::derived::MANUAL
        || key == crate::platform::meta::derived::DERIVED
}

fn error(path: String, pointer: String, row_label: Option<&str>, key: &str) -> FieldError {
    let message = match row_label {
        Some(l) => format!("{l}: невідоме поле «{key}»"),
        None => format!("Невідоме поле «{key}»"),
    };
    let mut e = FieldError::new(path, message).with_code(UNKNOWN_FIELD);
    e.pointer = Some(pointer);
    e
}

/// What a row may hold: its metadata fields, the table parts (in a card's data) and the other keys
/// of its structure (`no_meta`, the extensions).
#[derive(Clone, Copy)]
struct Known<'a> {
    fields: &'a [FieldMeta],
    tables: &'a [TableMeta],
    extra: &'a [String],
}

impl<'a> Known<'a> {
    fn of(fields: &'a [FieldMeta], extra: &'a [String]) -> Self {
        Known {
            fields,
            tables: &[],
            extra,
        }
    }

    fn contains(&self, key: &str) -> bool {
        is_service_key(key)
            || self.fields.iter().any(|f| f.name == key)
            || self.extra.iter().any(|k| k == key)
            || self.tables.iter().any(|t| t.name == key)
    }
}

/// The unknown keys of a row: `path` and `pointer` are the prefixes of the row (`goods[1]` /
/// `/tables/goods/1`, `""` / `/header` for a header).
fn row_errors(
    known: Known<'_>,
    row: &Row,
    path: &str,
    pointer: &str,
    row_label: Option<&str>,
    out: &mut Vec<FieldError>,
) {
    for key in row.keys() {
        if known.contains(key) {
            continue;
        }
        let (p, ptr) = (
            crate::validation::path(path, key),
            format!("{pointer}/{}", escape(key)),
        );
        out.push(error(p, ptr, row_label, key));
    }
}

/// A key as a token of a JSON Pointer (RFC 6901).
fn escape(key: &str) -> String {
    key.replace('~', "~0").replace('/', "~1")
}

/// Whether an error of a field is an error of a key (unknown): the rules of the type do not read
/// such a key, they run with it.
pub fn is_key_error(e: &FieldError) -> bool {
    e.code.as_deref() == Some(UNKNOWN_FIELD)
}

/// A document type's header keys besides its metadata fields: the keys of its structure that the
/// form does not show (`no_meta`, [`DocumentTypeMeta::service_keys`], the registration of a typed
/// type) and those of the extensions of its capabilities.
fn header_keys(app: &App, meta: &DocumentTypeMeta) -> Vec<String> {
    let mut out = meta.service_keys.clone();
    out.extend(
        crate::typed::bodies::structure_keys(app, meta)
            .header
            .into_iter()
            .map(str::to_string),
    );
    out
}

/// Keys of a row of table `t` in document type `doc_type` besides its fields: the table's service
/// keys and, in a table that «Заповнити» fills (`DocumentType::filled_tables`), the row's origin
/// (kept, because the fill merge reads it).
fn table_keys(app: &App, doc_type: &str, t: &TableMeta) -> Vec<String> {
    let mut keys = t.service_keys.clone();
    let filled = app
        .document_type(doc_type)
        .is_ok_and(|ty| ty.filled_tables().iter().any(|f| f.table == t.name));
    if filled {
        keys.push(crate::document::fill::ORIGIN.to_string());
    }
    keys
}

/// A document's unknown keys in the header and in table part rows, and the table parts that the
/// type does not have.
pub fn document_errors(app: &App, meta: &DocumentTypeMeta, doc: &Document) -> Vec<FieldError> {
    let header = header_keys(app, meta);
    let mut out = Vec::new();
    row_errors(
        Known::of(&meta.fields, &header),
        &doc.header,
        "",
        "/header",
        None,
        &mut out,
    );
    for (name, rows) in &doc.tables {
        let Some(t) = meta.table_meta(name) else {
            // An empty unknown table is still a mistake of the name.
            out.push(error(
                name.clone(),
                format!("/tables/{}", escape(name)),
                None,
                name,
            ));
            continue;
        };
        let keys = table_keys(app, &doc.doc_type, t);
        let known = Known::of(&t.fields, &keys);
        for (i, row) in rows.iter().enumerate() {
            let label = format!("{}, рядок {}", t.label, i + 1);
            row_errors(
                known,
                row,
                &format!("{name}[{i}]"),
                &format!("/tables/{}/{i}", escape(name)),
                Some(&label),
                &mut out,
            );
        }
    }
    out
}

/// Unknown keys in a card's data (`data.<key>`, and in table part rows `data.<table>[i].<key>`).
pub fn catalog_errors(meta: &CatalogTypeMeta, data: &Row) -> Vec<FieldError> {
    let mut out = Vec::new();
    let card = Known {
        fields: &meta.fields,
        tables: &meta.tables,
        extra: &meta.service_keys,
    };
    row_errors(card, data, "data", "/data", None, &mut out);
    for t in &meta.tables {
        let Some(Value::Array(rows)) = data.get(&t.name) else {
            continue;
        };
        for (i, row) in rows.iter().enumerate() {
            let Value::Object(row) = row else { continue };
            let label = format!("{}, рядок {}", t.label, i + 1);
            row_errors(
                Known::of(&t.fields, &t.service_keys),
                row,
                &format!("data.{}[{i}]", t.name),
                &format!("/data/{}/{i}", escape(&t.name)),
                Some(&label),
                &mut out,
            );
        }
    }
    out
}

/// Drops the unknown keys of `row` that `stored` holds with the same value on any row of the same
/// part, because rows move (`None`: every unknown key).
fn drop_row(known: Known<'_>, row: &mut Row, stored: Option<&[Row]>) {
    row.retain(|k, v| {
        known.contains(k) || stored.is_some_and(|s| !s.iter().any(|r| r.get(k) == Some(v)))
    });
}

/// Drops from the document being saved the unknown keys held by a body from an earlier version.
/// `old` is the stored version: the keys it holds with the same value are dropped (in the header,
/// in a row of the same table part, a whole table part the type does not have), and what is left is
/// new input and rejected. With `None` (a copy, a restored version) every unknown key is dropped.
pub fn drop_document_keys(
    app: &App,
    meta: &DocumentTypeMeta,
    doc: &mut Document,
    old: Option<&Document>,
) {
    let header = header_keys(app, meta);
    drop_row(
        Known::of(&meta.fields, &header),
        &mut doc.header,
        old.map(|o| std::slice::from_ref(&o.header)),
    );
    doc.tables.retain(|name, rows| {
        meta.table_meta(name).is_some() || old.is_some_and(|o| o.tables.get(name) != Some(&*rows))
    });
    for (name, rows) in doc.tables.iter_mut() {
        let Some(t) = meta.table_meta(name) else {
            continue;
        };
        // saturate: a table the old version does not have had no rows
        let before = old.map(|o| o.tables.get(name).map(Vec::as_slice).unwrap_or(&[]));
        let keys = table_keys(app, &doc.doc_type, t);
        let known = Known::of(&t.fields, &keys);
        for row in rows {
            drop_row(known, row, before);
        }
    }
}

/// [`drop_document_keys`] for a card's data: `old` is the stored data; `None` drops every unknown
/// key (a restored version).
pub fn drop_catalog_keys(meta: &CatalogTypeMeta, data: &mut Row, old: Option<&Row>) {
    let card = Known {
        fields: &meta.fields,
        tables: &meta.tables,
        extra: &meta.service_keys,
    };
    drop_row(card, data, old.map(std::slice::from_ref));
    for t in &meta.tables {
        let before: Option<Vec<Row>> = old.map(|o| match o.get(&t.name) {
            Some(Value::Array(rows)) => {
                rows.iter().filter_map(|r| r.as_object().cloned()).collect()
            }
            _ => Vec::new(),
        });
        if let Some(Value::Array(rows)) = data.get_mut(&t.name) {
            for row in rows.iter_mut().filter_map(Value::as_object_mut) {
                drop_row(
                    Known::of(&t.fields, &t.service_keys),
                    row,
                    before.as_deref(),
                );
            }
        }
    }
}
