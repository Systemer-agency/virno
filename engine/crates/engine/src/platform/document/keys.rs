//! Derived keys of documents: index reads of the documents of one party or of one accounting month,
//! backed by two projections of the document (`DerivedKind::Projection`). The generic projection
//! writer (`storage::projection::write_object`) writes them in the transaction of the body; they
//! are rebuilt and checked by projecting every document (compared after every case).
//!
//! - `drv_core_document_refs`: one row per catalog item that a party field of the document names
//!   ([`crate::platform::document::party::party_fields`]: the header and the rows of the tables,
//!   such as the travellers of a business trip or the rows of a payment; `party = 1`) or that a key
//!   of a row names (`#[field(key)]` of a field of a table, [`App::row_keys_of`]: the asset of a
//!   row; `party = 0`), which is form B of the keys of search, with the date and the sequence of
//!   the document. «the documents of one employee in a window of dates» is a read by the key
//!   `(item_id, org_id, type, date, seq)`, and «the documents of a type that name the item in a
//!   field» is a read by `(item_id, org_id, type)`. A key of the header is of form A (its own
//!   index, `store::keys::DocHeaderKey`) and is not here.
//! - the accounting month of the header (`period`): a key of search of form A of the types that
//!   have one (`#[field(key)]`, `store::keys::DocHeaderKey`). The accrual, the time sheet and the
//!   payment are dated outside their month, so «the documents of a month» is a read of its index by
//!   `(type, org_id, period)`.
//!
//! Neither stores the status: a read joins the documents (posted, not marked for deletion).

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::{Id, Period};
use rusqlite::params_from_iter;
use rusqlite::types::Value as SqlValue;
use serde_json::Value;

use crate::app::App;
use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::document::{DocStatus, Document};
use crate::error::Result;
use crate::platform::document::Read;
use crate::platform::sql;
use crate::platform::storage::projection::{Object, Source};
use crate::platform::storage::{Derived, DerivedKind, Projection, tables};
use crate::typed::AnyItemRef;

/// The header field of the accounting month of a document.
pub const PERIOD_FIELD: &str = "period";

/// The references of the documents: a projection of the document ([`refs_of`]).
pub static REFS: Derived = Derived {
    tables: &[tables::DOCUMENT_REFS],
    version: 4,
    title: "Ключі документів: сторони, посилання на довідники й зв'язки документів",
    kind: DerivedKind::Projection(&RefsOf),
};

/// The projection of [`REFS`]: a row `(item_id, org_id, type, date, seq, doc_id, field, party,
/// role)` per item of [`refs_of`].
#[derive(Debug)]
struct RefsOf;

impl Projection for RefsOf {
    fn source(&self) -> Source {
        Source::Documents
    }

    fn object_column(&self) -> &'static str {
        "doc_id"
    }

    fn project(&self, app: &App, object: Object<'_>) -> Result<Vec<Vec<SqlValue>>> {
        let Object::Document(doc) = object else {
            return Ok(Vec::new());
        };
        Ok(refs_of(app, doc)
            .into_iter()
            .map(|(item, field, party, role)| {
                vec![
                    SqlValue::Text(item.to_string()),
                    SqlValue::Text(doc.org.to_string()),
                    SqlValue::Text(doc.doc_type.clone()),
                    SqlValue::Text(doc.date.to_string()),
                    SqlValue::Integer(doc.seq),
                    SqlValue::Text(doc.id.to_string()),
                    SqlValue::Text(field),
                    SqlValue::Integer(i64::from(party)),
                    SqlValue::Text(role),
                ]
            })
            .collect())
    }
}

/// The keys of the rows that are not references (form B): a projection of the document
/// ([`row_values_of`]).
pub static KEYS: Derived = Derived {
    tables: &[tables::DOCUMENT_KEYS],
    version: 1,
    title: "Ключі рядків документів: дати, місяці й коди табличних частин",
    kind: DerivedKind::Projection(&KeysOf),
};

/// The projection of [`KEYS`]: a row `(org_id, type, field, value, doc_id, date, seq)` per value
/// of [`row_values_of`].
#[derive(Debug)]
struct KeysOf;

impl Projection for KeysOf {
    fn source(&self) -> Source {
        Source::Documents
    }

    fn object_column(&self) -> &'static str {
        "doc_id"
    }

    fn project(&self, app: &App, object: Object<'_>) -> Result<Vec<Vec<SqlValue>>> {
        let Object::Document(doc) = object else {
            return Ok(Vec::new());
        };
        Ok(row_values_of(app, doc)
            .into_iter()
            .map(|(field, value)| {
                vec![
                    SqlValue::Text(doc.org.to_string()),
                    SqlValue::Text(doc.doc_type.clone()),
                    SqlValue::Text(field),
                    SqlValue::Text(value),
                    SqlValue::Text(doc.id.to_string()),
                    SqlValue::Text(doc.date.to_string()),
                    SqlValue::Integer(doc.seq),
                ]
            })
            .collect())
    }
}

/// The distinct values of the non-reference row keys of `doc` ([`App::row_value_keys_of`]) as
/// `(path, value)`, where `value` is the stored text (an ISO date, a month, a code) and a blank
/// value is no key. In the order of the key.
pub fn row_values_of(app: &App, doc: &Document) -> Vec<(String, String)> {
    let mut out: BTreeSet<(String, String)> = BTreeSet::new();
    for path in app.row_value_keys_of(&doc.doc_type) {
        let Some((table, field)) = path.split_once('.') else {
            continue;
        };
        for row in doc.rows(table) {
            if let Some(v) = row
                .get(field)
                .and_then(Value::as_str)
                .filter(|v| !v.is_empty())
            {
                out.insert((path.clone(), v.to_string()));
            }
        }
    }
    out.into_iter().collect()
}

/// The ids a stored value names: a UUID or an array of them.
fn ids_of(v: Option<&Value>, out: &mut Vec<Id>) {
    match v {
        Some(Value::String(s)) => {
            if let Ok(id) = Id::parse(s.trim()) {
                out.push(id);
            }
        }
        Some(Value::Array(a)) => {
            for x in a {
                ids_of(Some(x), out);
            }
        }
        _ => {}
    }
}

/// The code of the role of a party field in the form `form` (the header, or the row of the field
/// for a role that depends on the operation of the row, [`crate::meta::PartyMeta::role_in_row`]).
/// `""` means no role, or a role read through another document ([`crate::meta::PartyMeta::via`]): a
/// projection does not read other objects, so the query of the role reads that document
/// (`party::party_sql`).
fn role_in(p: &crate::meta::PartyMeta, form: &crate::fields::Row) -> String {
    if p.via.is_some() {
        return String::new();
    }
    let op = p
        .operation_field
        .as_deref()
        .and_then(|f| form.get(f))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty());
    // saturate: a party without a role is the empty code of the column `role` (NOT NULL)
    p.role_code(op).unwrap_or_default().to_string()
}

/// The party rows of `doc` as `(party, field, role)`: `field` is its path (`employee`,
/// `travellers.employee`), `role` its code (`""` if there is none or it comes from another
/// document). In the order of the key.
pub fn parties_of(app: &App, doc: &Document) -> Vec<(Id, String, String)> {
    let mut out: BTreeSet<(Id, String, String)> = BTreeSet::new();
    if let Some(meta) = app.document_meta(&doc.doc_type) {
        for (table, f, pm) in crate::platform::document::party::party_fields(meta) {
            match table {
                None => {
                    let mut ids = Vec::new();
                    ids_of(doc.header.get(&f.name), &mut ids);
                    let role = role_in(pm, &doc.header);
                    for id in ids {
                        out.insert((id, f.name.clone(), role.clone()));
                    }
                }
                Some(t) => {
                    let path = format!("{t}.{}", f.name);
                    for row in doc.rows(t) {
                        let mut ids = Vec::new();
                        ids_of(row.get(&f.name), &mut ids);
                        let role = role_in(pm, if pm.role_in_row { row } else { &doc.header });
                        for id in ids {
                            out.insert((id, path.clone(), role.clone()));
                        }
                    }
                }
            }
        }
    }
    out.into_iter().collect()
}

/// The reference rows of `doc` as `(item, field, party, role)`: its parties ([`parties_of`], with
/// `party` set and their roles), the items that the keys of its rows name ([`App::row_keys_of`])
/// and the documents it links ([`crate::platform::links::index::rows_of`]: its link fields and its
/// base «на підставі», with `field` empty). A field that is both is listed as a party. In the order
/// of the key.
pub fn refs_of(app: &App, doc: &Document) -> Vec<(Id, String, bool, String)> {
    let mut out: std::collections::BTreeMap<(Id, String, String), bool> = parties_of(app, doc)
        .into_iter()
        .map(|k| (k, true))
        .collect();
    let named: BTreeSet<(Id, String)> = out.keys().map(|(i, f, _)| (*i, f.clone())).collect();
    let mut add = |id: Id, field: String| {
        if !named.contains(&(id, field.clone())) {
            out.entry((id, field, String::new())).or_insert(false);
        }
    };
    for path in app.row_keys_of(&doc.doc_type) {
        let mut ids = Vec::new();
        match path.split_once('.') {
            None => ids_of(doc.header.get(path), &mut ids),
            Some((table, field)) => {
                for row in doc.rows(table) {
                    ids_of(row.get(field), &mut ids);
                }
            }
        }
        for id in ids {
            add(id, path.clone());
        }
    }
    // The links to other documents and the base «на підставі» (`platform::links::index`).
    for l in crate::platform::links::index::rows_of(app, doc) {
        add(l.to, l.field);
    }
    out.into_iter()
        .map(|((id, f, r), p)| (id, f, p, r))
        .collect()
}

/// The query of [`ReadCtx::posted_documents_of_party`] for `n` types. Parameters: the party, the
/// organization, the types, the date bounds (`''`/`'9999-12-31'` if open) and the status
/// «проведено».
pub(crate) fn of_party_sql(n: usize) -> String {
    let types: Vec<String> = (0..n).map(|i| sql::ph(i + 3).to_string()).collect();
    format!(
        "SELECT {} FROM pri_core_documents WHERE id IN (
             SELECT doc_id FROM drv_core_document_refs
              WHERE item_id = ?1 AND org_id = ?2 AND type IN ({}) AND date >= {} AND date <= {}
                AND party = 1)
           AND status = {} AND deletion_mark = 0
         ORDER BY date, seq, id",
        crate::platform::document::DOC_COLS,
        types.join(", "),
        sql::ph(n + 3),
        sql::ph(n + 4),
        sql::ph(n + 5)
    )
}

/// The query of [`ReadCtx::documents_naming`]: the item, the organization, the type, the field.
pub(crate) fn naming_sql() -> String {
    format!(
        "SELECT {} FROM pri_core_documents WHERE id IN (
             SELECT doc_id FROM drv_core_document_refs
              WHERE item_id = ?1 AND org_id = ?2 AND type = ?3 AND field = ?4)
           AND deletion_mark = 0
         ORDER BY date, seq, id",
        crate::platform::document::DOC_COLS
    )
}

/// The query of [`ReadCtx::posted_documents_of_period`] for `n` types by the key of the month `key`
/// (form A); with `heads`, it selects only the header and the totals of the body. Parameters: the
/// organization, the types, the month bounds and the status «проведено».
pub(crate) fn of_period_sql(key: &store::keys::DocHeaderKey, n: usize, heads: bool) -> String {
    let cols = if heads {
        crate::platform::document::DOC_HEAD_COLS
    } else {
        crate::platform::document::DOC_COLS
    };
    let types: Vec<String> = (0..n).map(|i| sql::ph(i + 2).to_string()).collect();
    format!(
        "SELECT {cols} FROM pri_core_documents INDEXED BY {} \
          WHERE org_id = ?1 AND {} AND type IN ({}) AND {e} >= {} AND {e} <= {} \
            AND status = {} AND deletion_mark = 0 \
          ORDER BY date, seq, id",
        sql::key_index(key).sql_text(),
        sql::key_condition(key).sql_text(),
        types.join(", "),
        sql::ph(n + 2),
        sql::ph(n + 3),
        sql::ph(n + 4),
        e = sql::key_expr(key).sql_text(),
    )
}

/// The query of [`ReadCtx::documents_naming`] by a key of the header (form A): the organization,
/// the item, the type.
pub(crate) fn naming_by_header_sql(key: &store::keys::DocHeaderKey) -> String {
    format!(
        "SELECT {} FROM pri_core_documents
          WHERE org_id = ?1 AND {} = ?2 AND {} AND type = ?3 AND deletion_mark = 0
          ORDER BY date, seq, id",
        crate::platform::document::DOC_COLS,
        sql::key_expr(key).sql_text(),
        sql::key_condition(key).sql_text()
    )
}

impl ReadCtx<'_> {
    /// The documents of the type `doc_type` of `org`, of any status (drafts too) but not marked for
    /// deletion, that name the catalog item `item` in the field `field`, in the order of the books.
    /// The field is a key of search of the type (`#[field(key)]`: for a header field its index of
    /// form A, `vehicle`; for a row field the index of the references, `assets.asset`) or a party
    /// field. The cost is O(result) whatever the size of the database. A field that is no key is an
    /// error, not an empty answer.
    pub fn documents_naming(
        &self,
        org: &Id,
        item: AnyItemRef,
        doc_type: &str,
        field: &str,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "documents_naming");
        let meta = self.app().document_meta(doc_type);
        let header_key = (!field.contains('.'))
            .then(|| self.app().doc_header_key(field))
            .flatten()
            .filter(|k| {
                meta.is_some_and(|m| m.fields.iter().any(|f| f.name == field && f.key))
                    && (k.is_reference() || k.types.iter().any(|t| t == doc_type))
            });
        // The read class for the judgement: the documents of this type of `org`.
        if let Some(key) = header_key {
            self.documents_read(doc_type, org);
            let mut stmt = self.conn().prepare_cached(&naming_by_header_sql(key))?;
            let rows = stmt.query_map(
                rusqlite::params![org, item.id(), doc_type],
                crate::platform::document::row_to_doc,
            )?;
            return self.as_shown(rows.collect::<rusqlite::Result<_>>()?, Read::Whole);
        }
        let keyed = self.app().row_keys_of(doc_type).iter().any(|p| p == field)
            || meta.is_some_and(|m| {
                crate::platform::document::party::party_fields(m).any(|(t, f, _)| match t {
                    None => f.name == field,
                    Some(t) => field.split_once('.') == Some((t, f.name.as_str())),
                })
            });
        if !keyed {
            return Err(crate::error::Error::Internal(format!(
                "Пошук документів за полем: поле «{field}» типу «{doc_type}» не є ключем \
                 пошуку і не є стороною"
            )));
        }
        self.documents_read(doc_type, org);
        let mut stmt = self.conn().prepare_cached(&naming_sql())?;
        let rows = stmt.query_map(
            rusqlite::params![item.id(), org, doc_type, field],
            crate::platform::document::row_to_doc,
        )?;
        self.as_shown(rows.collect::<rusqlite::Result<_>>()?, Read::Whole)
    }

    /// The posted documents of the types `types` of `org`, not marked for deletion, that name
    /// `party` in a party field (the header or a row) and are dated `from..=to` (`None` leaves that
    /// end open), in the order of the books. Reads by the index of the parties, so the cost is
    /// bounded by one party × the window of dates.
    pub fn posted_documents_of_party(
        &self,
        org: &Id,
        types: &[&str],
        party: AnyItemRef,
        from: Option<NaiveDate>,
        to: Option<NaiveDate>,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "posted_documents_of_party",
        );
        if types.is_empty() {
            return Ok(Vec::new());
        }
        self.documents_of_types_read(types, org);
        // A pass over many parties answers from one read of them all (`party_pass`).
        if let Some(docs) =
            crate::platform::document::party_pass::answer(self, org, types, party, from, to)?
        {
            return Ok(docs);
        }
        let mut args: Vec<String> = vec![party.to_string(), org.to_string()];
        args.extend(types.iter().map(|t| t.to_string()));
        args.push(from.map_or_else(String::new, |d| d.to_string()));
        args.push(to.map_or_else(|| "9999-12-31".to_string(), |d| d.to_string()));
        args.push(DocStatus::Posted.sql().to_string());
        let mut stmt = self.conn().prepare_cached(&of_party_sql(types.len()))?;
        let rows = stmt.query_map(
            params_from_iter(args),
            crate::platform::document::row_to_doc,
        )?;
        self.as_shown(rows.collect::<rusqlite::Result<_>>()?, Read::Whole)
    }

    /// The posted documents of the types `types` of `org`, not marked for deletion, whose
    /// accounting month (the header field `period`) is in `from..=to`, in the order of the books.
    /// Reads by the index of the months, so the cost is bounded by the organization × the types ×
    /// the months. It does not go by date, because an accrual, a time sheet and a payment are dated
    /// outside their month.
    pub fn posted_documents_of_period(
        &self,
        org: &Id,
        types: &[&str],
        from: Period,
        to: Period,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "posted_documents_of_period",
        );
        self.of_period(org, types, from, to, false)
    }

    /// [`Self::posted_documents_of_period`] with the header and the totals of the body only.
    pub fn posted_document_heads_of_period(
        &self,
        org: &Id,
        types: &[&str],
        from: Period,
        to: Period,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "posted_document_heads_of_period",
        );
        self.of_period(org, types, from, to, true)
    }

    fn of_period(
        &self,
        org: &Id,
        types: &[&str],
        from: Period,
        to: Period,
        heads: bool,
    ) -> Result<Vec<Document>> {
        if types.is_empty() {
            return Ok(Vec::new());
        }
        // The month is a key of search of every requested type (`#[field(key)]`): use its index.
        let key = self
            .app()
            .doc_header_key(PERIOD_FIELD)
            .filter(|k| types.iter().all(|t| k.types.iter().any(|x| x == t)))
            .ok_or_else(|| {
                crate::error::Error::Internal(format!(
                    "posted_documents_of_period: «{PERIOD_FIELD}» не є ключем пошуку типів {types:?} \
                     (#[field(key)])"
                ))
            })?;
        self.documents_of_types_read(types, org);
        let mut args: Vec<String> = vec![org.to_string()];
        args.extend(types.iter().map(|t| t.to_string()));
        args.push(from.to_string());
        args.push(to.to_string());
        args.push(DocStatus::Posted.sql().to_string());
        let mut stmt = self
            .conn()
            .prepare_cached(&of_period_sql(key, types.len(), heads))?;
        // Heads select other columns than whole documents, so each has its own row reader.
        let read = if heads {
            crate::platform::document::row_to_head
        } else {
            crate::platform::document::row_to_doc
        };
        let rows = stmt.query_map(params_from_iter(args), read)?;
        let shown = if heads { Read::Heads } else { Read::Whole };
        self.as_shown(rows.collect::<rusqlite::Result<_>>()?, shown)
    }

    /// The documents read with the cost columns of their entries.
    fn as_shown(&self, mut docs: Vec<Document>, read: Read) -> Result<Vec<Document>> {
        self.lay_posted_costs(&mut docs, read)?;
        Ok(docs)
    }
}

#[cfg(test)]
mod tests {
    fn plan(sql: &str, args: &[&str]) -> Vec<String> {
        let t = crate::testing::TestApp::new();
        t.conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    #[test]
    fn the_documents_of_a_party_are_read_by_its_key() {
        let p = plan(
            &super::of_party_sql(2),
            &["p", "o", "a", "b", "2026-01-01", "2026-12-31", "POSTED"],
        );
        assert!(
            p.iter()
                .any(|l| l.contains("drv_core_document_refs USING PRIMARY KEY")
                    || l.contains("drv_core_document_refs USING COVERING INDEX")),
            "{p:?}"
        );
        assert!(!p.iter().any(|l| l.starts_with("SCAN")), "{p:?}");
    }

    #[test]
    fn the_documents_of_a_month_are_read_by_its_key() {
        let key = store::keys::DocHeaderKey::typed("period", &["a", "b"]).unwrap();
        let t = crate::testing::TestApp::new();
        t.conn.execute_batch(&key.ddl()).unwrap();
        for heads in [false, true] {
            let p: Vec<String> = t
                .conn
                .prepare(&format!(
                    "EXPLAIN QUERY PLAN {}",
                    super::of_period_sql(&key, 1, heads)
                ))
                .unwrap()
                .query_map(
                    rusqlite::params_from_iter(["o", "a", "2026-01", "2026-03", "POSTED"]),
                    |r| r.get::<_, String>(3),
                )
                .unwrap()
                .map(Result::unwrap)
                .collect();
            assert!(
                p.iter()
                    .any(|l| l.contains("pri_core_documents__ix_k_period")),
                "{p:?}"
            );
            assert!(!p.iter().any(|l| l.starts_with("SCAN")), "{p:?}");
        }
    }

    #[test]
    fn the_documents_naming_an_item_are_read_by_its_key() {
        let p = plan(&super::naming_sql(), &["i", "o", "t", "f"]);
        assert!(
            p.iter().any(|l| l.contains(
                "drv_core_document_refs USING PRIMARY KEY (item_id=? AND org_id=? AND type=?)"
            )),
            "{p:?}"
        );
        assert!(!p.iter().any(|l| l.starts_with("SCAN")), "{p:?}");
    }
}
