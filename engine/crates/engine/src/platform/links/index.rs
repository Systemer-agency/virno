//! Links between documents: one for each document that a field of a document names (`field` is its
//! path, `payments.act`) and one for its base «на підставі» (`field` is empty, the kind is
//! `BASED_ON`). They are derived from the body and the declarations of the type
//! (`meta.documentTypes[].links.outgoing`, [`super::meta`]).
//!
//! **Where they are stored.** In the references of the documents, `drv_core_document_refs`
//! (`platform::document::keys`, a projection of the document). [`rows_of`] gives part of its rows
//! (`party = 0`): the single writer of the projections writes them in the same transaction as the
//! body, and they are rebuilt and checked together with the projections. The kind of a link is not
//! stored: it comes from the declaration of the referring field of the type ([`kind_of`]). «Who
//! refers to the document» is a read by the `(item_id)` key of the references; «what the document
//! refers to» is a read by `(doc_id)`.

use std::collections::BTreeSet;

use kernel::Id;
use rusqlite::{OptionalExtension, params};
use serde_json::Value;

use super::LinkKind;
use crate::app::App;
use crate::codes::CodeEnum;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::Result;

/// The `field` of the row for the base «на підставі» (the column `based_on_id`).
pub const BASED_ON_FIELD: &str = "";

/// A row of the index: the document that refers names `to` in the field `field` with the kind
/// `kind`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct LinkRow {
    /// The field path (`invoice`, `payments.act`; empty for the base «на підставі»).
    pub field: String,
    pub to: Id,
    pub kind: LinkKind,
}

/// The ids a stored value of a field names: a UUID or an array of them (`Vec<Link<…>>`).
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

/// The rows that the body of `doc` yields by the declarations of its type: one for each document a
/// field names (a document does not link to itself) and one for the base «на підставі», in key
/// order.
pub fn rows_of(app: &App, doc: &Document) -> Vec<LinkRow> {
    let mut rows: BTreeSet<LinkRow> = BTreeSet::new();
    if let Some(meta) = app.document_meta(&doc.doc_type) {
        for l in &meta.links.outgoing {
            let mut ids = Vec::new();
            match &l.table {
                None => ids_of(doc.header.get(&l.field), &mut ids),
                Some(t) => {
                    for row in doc.rows(t) {
                        ids_of(row.get(&l.field), &mut ids);
                    }
                }
            }
            let path = l.path();
            for to in ids {
                if to != doc.id {
                    rows.insert(LinkRow {
                        field: path.clone(),
                        to,
                        kind: l.kind,
                    });
                }
            }
        }
    }
    if let Some(base) = doc.based_on
        && base != doc.id
    {
        rows.insert(LinkRow {
            field: BASED_ON_FIELD.to_string(),
            to: base,
            kind: LinkKind::BasedOn,
        });
    }
    rows.into_iter().collect()
}

/// The kind of the link that a document of type `doc_type` makes through its field `field` (its
/// path; [`BASED_ON_FIELD`] is the base «на підставі»), taken from the declaration of the type.
/// `None` if the field is not a link (a reference to a catalog item stored alongside the links).
pub fn kind_of(app: &App, doc_type: &str, field: &str) -> Option<LinkKind> {
    if field == BASED_ON_FIELD {
        return Some(LinkKind::BasedOn);
    }
    app.document_meta(doc_type)?
        .links
        .outgoing
        .iter()
        .find(|l| l.path() == field)
        .map(|l| l.kind)
}

/// A link of the index read from the side of a document: the other document, the field (of the
/// document that refers) and the kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// The other document.
    pub doc: Id,
    /// The path of the referring document's field (empty for the base «на підставі»).
    pub field: String,
    pub kind: LinkKind,
}

/// The documents that refer to `id` (its children in the tree), with the field and the kind of
/// each link.
pub fn referring(ctx: &ReadCtx<'_>, id: &Id) -> Result<Vec<Edge>> {
    edges(
        ctx,
        "SELECT doc_id, field, type FROM drv_core_document_refs WHERE item_id = ?1 AND party = 0",
        id,
    )
}

/// The documents `id` refers to (its parents in the tree), with the field and the kind.
pub fn referred(ctx: &ReadCtx<'_>, id: &Id) -> Result<Vec<Edge>> {
    edges(
        ctx,
        "SELECT item_id, field, type FROM drv_core_document_refs WHERE doc_id = ?1 AND party = 0",
        id,
    )
}

/// The posted documents not marked for deletion that refer to `id`, each with the kinds of its
/// links to it, in book order, in one query (the documents that took from a base,
/// `engine::typed::Taken`).
pub(crate) fn referring_posted(
    ctx: &ReadCtx<'_>,
    id: &Id,
) -> Result<Vec<(Document, Vec<LinkKind>)>> {
    use crate::platform::document::DOC_COLS_OF_D;
    let mut stmt = ctx.conn().prepare_cached(&format!(
        "SELECT {DOC_COLS_OF_D}, r.field FROM drv_core_document_refs r JOIN pri_core_documents d \
         ON d.id = r.doc_id WHERE r.item_id = ?1 AND r.party = 0 AND d.status = ?2 \
         AND d.deletion_mark = 0 ORDER BY d.date, d.seq, d.id"
    ))?;
    let rows = stmt.query_map(params![id, crate::DocStatus::Posted.sql()], |r| {
        let doc = crate::platform::document::row_to_doc(r)?;
        let field: String = r.get(12)?;
        Ok((doc, field))
    })?;
    let app = ctx.app();
    let mut out: Vec<(Document, Vec<LinkKind>)> = Vec::new();
    for r in rows {
        let (doc, field) = r?;
        let Some(kind) = kind_of(app, &doc.doc_type, &field) else {
            continue;
        };
        match out.iter_mut().find(|(d, _)| d.id == doc.id) {
            Some((_, kinds)) => kinds.push(kind),
            None => out.push((doc, vec![kind])),
        }
    }
    Ok(out)
}

impl ReadCtx<'_> {
    /// The documents of type `doc_type` that name `to` in the field `field` (its path in the
    /// references, `invoice`, `payments.act`; [`BASED_ON_FIELD`] is the base «на підставі»), not
    /// marked for deletion and of any status (drafts too), in book order. This is one query by the
    /// `item_id` key of the references: O(result) regardless of the database size. Like
    /// [`referring_posted`], but without the status condition.
    pub fn documents_referring(
        &self,
        to: &Id,
        doc_type: &str,
        field: &str,
    ) -> Result<Vec<Document>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "documents_referring");
        // Referrers belong to the organization of the target (a document or a card of an
        // organization); a target without an organization (a shared card) can be named from any.
        let org = self.target_org(to)?;
        // The class of the read for a verdict: the documents of the type in that organization (with
        // no organization, in every one, and such a verdict is never kept).
        crate::platform::verdict::capture::note_documents(
            self.capture_key(),
            Some(std::slice::from_ref(&doc_type.to_string())),
            org.as_ref(),
        );
        let mut stmt = self.conn().prepare_cached(&referring_sql())?;
        let rows = stmt.query_map(params![to, field, doc_type, org], |r| {
            crate::platform::document::row_to_doc(r)
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The organization of the object `id` that a reference names, taken from the document or else
    /// from the card (`None` if the card has no organization or nothing has this id). For a verdict
    /// it is recorded as a read of the document or card of its type.
    fn target_org(&self, id: &Id) -> Result<Option<Id>> {
        let conn = self.capture_key();
        let found: Option<(Option<Id>, String, bool)> = {
            let _own = crate::platform::verdict::capture::typed_none(conn);
            self.conn()
                .prepare_cached(
                    "SELECT org_id, type, 1 FROM pri_core_documents WHERE id = ?1 \
                     UNION ALL SELECT org_id, type, 0 FROM pri_core_catalog_items WHERE id = ?1 \
                     LIMIT 1",
                )?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?
        };
        match found {
            Some((org, ty, true)) => {
                if let Some(org) = &org {
                    self.documents_read(&ty, org);
                }
                Ok(org)
            }
            Some((org, ty, false)) => {
                self.cards_read(&ty, org.as_ref());
                Ok(org)
            }
            None => Ok(None),
        }
    }
}

/// The SQL of [`ReadCtx::documents_referring`]: `?1` is the target, `?2` the field, `?3` the type,
/// `?4` the organization of the referrers (`NULL`: any).
fn referring_sql() -> String {
    use crate::platform::document::DOC_COLS_OF_D;
    format!(
        "SELECT {DOC_COLS_OF_D} FROM drv_core_document_refs r JOIN pri_core_documents d \
         ON d.id = r.doc_id WHERE r.item_id = ?1 AND r.field = ?2 AND r.type = ?3 \
         AND (?4 IS NULL OR d.org_id = ?4) AND d.deletion_mark = 0 ORDER BY d.date, d.seq, d.id"
    )
}

fn edges(ctx: &ReadCtx<'_>, sql: &str, id: &Id) -> Result<Vec<Edge>> {
    let mut stmt = ctx.conn().prepare_cached(sql)?;
    let rows = stmt.query_map([id], |r| {
        Ok((
            r.get::<_, Id>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    })?;
    let mut out = Vec::new();
    for r in rows {
        // A row's type is that of the referring document, whichever side is read.
        let (doc, field, ty) = r?;
        if let Some(kind) = kind_of(ctx.app(), &ty, &field) {
            out.push(Edge { doc, field, kind });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod plan_tests {
    /// Documents referring to an object are read by the `item_id` key of the references and each
    /// document by its own key, never by a scan of the references or the documents.
    #[test]
    fn the_documents_referring_to_an_object_are_read_by_the_index_of_the_targets() {
        let t = crate::testing::TestApp::new();
        let plan: Vec<String> = t
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {}", super::referring_sql()))
            .unwrap()
            .query_map(rusqlite::params!["to", "f", "t", "o"], |r| {
                r.get::<_, String>(3)
            })
            .unwrap()
            .map(Result::unwrap)
            .collect();
        // `r`: the references (`drv_core_document_refs`), `d`: the documents
        assert!(
            plan.iter()
                .any(|l| l.contains("SEARCH r USING PRIMARY KEY (item_id=?)")),
            "{plan:?}"
        );
        assert!(
            plan.iter().any(|l| l.starts_with("SEARCH d USING")),
            "{plan:?}"
        );
        assert!(!plan.iter().any(|l| l.starts_with("SCAN")), "{plan:?}");
    }
}
