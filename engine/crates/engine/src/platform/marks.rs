//! The marks of module documents by key (the mark mechanism of [`crate::platform::withdraw`], for a
//! rule a module declares): `drv_core_document_marks (mark, doc_id → org_id)` lists the documents
//! for which the mark's rule ([`DocMark::rule`]) currently holds, read by mark and organization (a
//! bounded read: O(marked documents), [`marked`]).
//!
//! This is derived data of the kind `Marks::Of`: the modules' rules form one
//! [`crate::storage::MarkRule`] ([`DocumentMarks`]), and the generic code of the kind
//! (`storage/marks.rs`) writes, rebuilds and checks the table. This file only says which documents
//! a write touched: a saved document of a marked type itself, the marked documents named by a saved
//! document of a source type ([`DocMark::of_document`]: the orders a notice to the ТЦК covers), the
//! marked documents that read a saved card ([`DocMark::of_card`]), and the recorders of marked
//! types whose movements the call wrote ([`DocMark::own_movements`]). The call's commit judges them
//! again ([`WriteCtx::refresh_marks`]).
//!
//! The first mark is «повідомлення до ТЦК не подано» on hires, dismissals and transfers
//! (`mod-payroll` `hr::documents::tck_notice::PENDING`, the indicator «Повідомлення до ТЦК»): an
//! order is overdue whatever its age, so its mark, not a window of dates, bounds the read.

use std::collections::BTreeSet;

use kernel::Id;
use rusqlite::OptionalExtension;

use crate::app::App;
use crate::catalog::CatalogItem;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::{DocStatus, Document};
use crate::error::{Error, Result};
use crate::platform::storage::{Derived, DerivedKind, MarkRule, Marks, tables};

/// The rule of a document mark that a module declares ([`crate::ModuleBuilder::document_mark`]).
#[derive(Debug)]
pub struct DocMark {
    /// The code of the mark (`<module>.<snake_case>`).
    pub code: &'static str,
    /// The types of the documents that carry the mark.
    pub types: &'static [&'static str],
    /// Document types whose save may change the mark of other documents ([`DocMark::of_document`]).
    pub document_sources: &'static [&'static str],
    /// The catalog types whose save may change the mark of documents ([`DocMark::of_card`]).
    pub card_sources: &'static [&'static str],
    /// Whether the rule reads the document's own movements as a recorder. A call that writes or
    /// deletes them (its posting, or a calculator that rewrites its rows because of a document of
    /// another type, such as the first event of a contract recognizing the credit of an incoming
    /// tax invoice) touches the document ([`WriteCtx::refresh_marks`] takes the recorders of the
    /// call, `take_touched` of the commit).
    pub own_movements: bool,
    /// Whether `doc`, a posted document of [`DocMark::types`] not marked for deletion, carries the
    /// mark now.
    pub rule: fn(&ReadCtx<'_>, &Document) -> Result<bool>,
    /// The marked documents, besides `doc` itself, whose mark a save of `doc` may change. `doc` is
    /// a version (the stored one and the saved one) of a type in [`DocMark::document_sources`] or
    /// [`DocMark::types`].
    pub of_document: fn(&ReadCtx<'_>, &Document) -> Result<Vec<Id>>,
    /// The marked documents whose mark a save of the card `item` (of a type in
    /// [`DocMark::card_sources`]) may change.
    pub of_card: fn(&ReadCtx<'_>, &CatalogItem) -> Result<Vec<Id>>,
}

/// The documents a call touched; their marks are judged again at its commit.
#[derive(Debug, Default)]
pub(crate) struct MarkEvents(BTreeSet<Id>);

/// The document marks of all modules of an app: the single rule of the kind `Marks::Of` in
/// [`DERIVED`].
#[derive(Debug)]
pub struct DocumentMarks;

impl MarkRule for DocumentMarks {
    fn types(&self, app: &App) -> Vec<&'static str> {
        let types: BTreeSet<&'static str> = app
            .document_marks
            .iter()
            .flat_map(|m| m.types.iter().copied())
            .collect();
        types.into_iter().collect()
    }

    fn judge(&self, r: &ReadCtx<'_>, doc: &Document) -> Result<Vec<(&'static str, bool)>> {
        let ty = doc.doc_type.as_str();
        let mut out = Vec::new();
        for mark in r
            .app()
            .document_marks
            .iter()
            .filter(|m| m.types.contains(&ty))
        {
            out.push((mark.code, holds(r, mark, doc)?));
        }
        Ok(out)
    }
}

/// The derived data of the marks (`Marks::Of`), written, rebuilt and checked by the generic code of
/// the kind.
pub static DERIVED: Derived = Derived {
    tables: &[tables::DOCUMENT_MARKS],
    // 2: the marks from documents' own movements (`DocMark::own_movements`); the first such mark
    // (`vat.incoming_unconfirmed`) is missing from a database built with version 1
    version: 2,
    title: "Позначки документів модулів",
    kind: DerivedKind::Marks(Marks::Of(&DocumentMarks)),
};

/// The documents of `org` that carry the mark `mark` (a bounded read through the index on mark and
/// organization).
pub fn marked(read: &ReadCtx<'_>, mark: &DocMark, org: &Id) -> Result<Vec<Id>> {
    let mut stmt = read.conn().prepare_cached(
        "SELECT doc_id FROM drv_core_document_marks WHERE mark = ?1 AND org_id = ?2 ORDER BY doc_id",
    )?;
    let rows = stmt.query_map((mark.code, org.to_string()), |r| r.get::<_, Id>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Whether `doc` carries the mark now: it is posted, not marked for deletion and the rule holds. A
/// failing rule is an error of the call (the write that keeps the mark, the rebuild or the check),
/// never a silent «no mark»: a mark the rule cannot compute is not known to be absent.
fn holds(r: &ReadCtx<'_>, mark: &DocMark, doc: &Document) -> Result<bool> {
    if doc.status != DocStatus::Posted || doc.deletion_mark {
        return Ok(false);
    }
    (mark.rule)(r, doc).map_err(|e| {
        Error::internal(format!(
            "позначку «{}» документа {} не пораховано: {e}",
            mark.code, doc.id
        ))
    })
}

impl MarkEvents {
    fn add(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.0.extend(ids);
    }
}

impl WriteCtx<'_> {
    /// Records the documents whose marks a save of `doc` may change (`old` is its stored version):
    /// `doc` itself if it is of a marked type, and the documents its versions name.
    pub(crate) fn touch_marks_of_document(
        &mut self,
        old: Option<&Document>,
        doc: &Document,
    ) -> Result<()> {
        let app = self.app();
        let ty = doc.doc_type.as_str();
        let marks: Vec<&'static DocMark> = app
            .document_marks
            .iter()
            .copied()
            .filter(|m| m.types.contains(&ty) || m.document_sources.contains(&ty))
            .collect();
        for mark in marks {
            let mut ids = Vec::new();
            if mark.types.contains(&ty) {
                ids.push(doc.id);
            }
            let r = self.read();
            for d in old.into_iter().chain([doc]) {
                ids.extend((mark.of_document)(&r, d)?);
            }
            self.marks.add(ids);
        }
        Ok(())
    }

    /// Records the recorders of marked types among `recorders` for the marks that read their own
    /// movements: one type lookup by key per recorder, only if such a mark is declared.
    fn touch_marks_of_recorders(&mut self, recorders: &[Id]) -> Result<()> {
        let app = self.app();
        let marks: Vec<&'static DocMark> = app
            .document_marks
            .iter()
            .copied()
            .filter(|m| m.own_movements)
            .collect();
        if marks.is_empty() || recorders.is_empty() {
            return Ok(());
        }
        let mut touched = Vec::new();
        {
            let mut stmt = self
                .conn()
                .prepare_cached("SELECT type FROM pri_core_documents WHERE id = ?1")?;
            for id in recorders {
                let ty: Option<String> =
                    stmt.query_row([id.to_string()], |r| r.get(0)).optional()?;
                if ty
                    .as_deref()
                    .is_some_and(|t| marks.iter().any(|m| m.types.contains(&t)))
                {
                    touched.push(*id);
                }
            }
        }
        self.marks.add(touched);
        Ok(())
    }

    /// Records the documents whose marks a save of the card `item` may change.
    pub(crate) fn touch_marks_of_card(&mut self, item: &CatalogItem) -> Result<()> {
        let app = self.app();
        let ty = item.catalog_type.as_str();
        let marks: Vec<&'static DocMark> = app
            .document_marks
            .iter()
            .copied()
            .filter(|m| m.card_sources.contains(&ty))
            .collect();
        for mark in marks {
            let ids = (mark.of_card)(&self.read(), item)?;
            self.marks.add(ids);
        }
        Ok(())
    }

    /// Recomputes the marks of the documents this call touched. This is a commit stage after all
    /// writes of the call, so the rule reads the state the call left. `recorders` are the documents
    /// whose movements or entries the call wrote or deleted; those of marked types touch the marks
    /// whose rule reads them ([`DocMark::own_movements`]).
    pub(crate) fn refresh_marks(&mut self, recorders: &[Id]) -> Result<()> {
        self.touch_marks_of_recorders(recorders)?;
        let touched = std::mem::take(&mut self.marks).0;
        if touched.is_empty() {
            return Ok(());
        }
        let DerivedKind::Marks(Marks::Of(rule)) = DERIVED.kind else {
            return Err(Error::internal("позначки документів — не вид Marks::Of"));
        };
        crate::platform::storage::marks::write(self, &DERIVED.tables[0], rule, touched)
    }
}
