//! The API representation of a document (`doc.get`, `doc.save`, …): the stored shape with the
//! display values of references, the warnings and the authors.

use kernel::Id;
use serde_json::{Value, json};

use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::validation;

use super::pipeline::row_label;

impl ReadCtx<'_> {
    /// Warnings of a document: the field checks of the metadata plus
    /// [`DocumentType::check`](crate::document::DocumentType::check) in `Phase::Edit`. They never
    /// block saving or posting.
    ///
    /// The checks read in one pass with the memo of the call ([`super::memo::CallMemo`]), so a
    /// value from the database that they need many times (the share of ст. 199 ПКУ of every
    /// purchase walked by the warnings of an incoming tax invoice) is computed once.
    pub fn document_warnings(&self, doc: &Document) -> Result<Vec<FieldError>> {
        let _memo = super::memo::CallMemo::enter(self);
        let mut out = Vec::new();
        if let Some(meta) = self.app().document_meta(&doc.doc_type) {
            validation::check_warnings(self.app(), &meta.fields, &doc.header, "", None, &mut out);
            for t in &meta.tables {
                for (i, row) in doc.rows(&t.name).iter().enumerate() {
                    let label = row_label(&t.label, i);
                    validation::check_warnings(
                        self.app(),
                        &t.fields,
                        row,
                        &format!("{}[{i}]", t.name),
                        Some(&label),
                        &mut out,
                    );
                }
            }
        }
        if let Ok(ty) = self.app().document_type(&doc.doc_type) {
            out.extend(
                store::perf::span_with("doc:warnings:check", &doc.doc_type)
                    .run(|| crate::document::hooks::check_edit(self, ty, doc))?,
            );
        }
        for hook in self.app().document_warning_hooks(&doc.doc_type) {
            out.extend(hook(self, doc)?);
        }
        // «Розподілити рядок»: a split without its base, or overheads split by a row
        if let Some(meta) = self.app().document_meta(&doc.doc_type) {
            out.extend(crate::platform::analytics::split::warnings(
                self, meta, doc,
            )?);
        }
        // Choice parameters: strict violations block posting only, here they are warnings.
        let mut choice = Vec::new();
        crate::choice::validate_document(self, doc, false, &mut Vec::new(), &mut choice)?;
        for w in choice {
            if !out
                .iter()
                .any(|o| o.field == w.field && o.message == w.message)
            {
                out.push(w);
            }
        }
        Ok(out)
    }

    /// [`ReadCtx::document_json`] plus `choiceNotices: [{field, message}]` (what the field
    /// links cleared or filled) when there are any. Not stored: `doc.save` ignores the field.
    pub fn document_json_with_notices(
        &self,
        doc: &Document,
        notices: &[FieldError],
    ) -> Result<Value> {
        let mut v = self.document_json(doc)?;
        if !notices.is_empty() {
            v["choiceNotices"] = serde_json::to_value(notices)?;
        }
        Ok(v)
    }

    /// API representation of a document: the stored shape plus `typeLabel`, `org$`, `basedOn$`,
    /// `field$` display values for references, `currency` of a document in a foreign currency
    /// ([`crate::app::App::document_currency`]), the roles of the parties (`field$role`,
    /// `field$role$`, `parties`: `crate::document::party::decorate`) and, if there are any,
    /// `warnings: [{field, message}]`.
    ///
    /// The response of a method called from code (`WriteCtx::call_handler`: the demo templates, the
    /// print samples) has no `warnings`: code does not read them, and the checks of the edit phase
    /// read the history of the party (the first event of the purchases of an incoming tax invoice
    /// took 70 % of a late month of the full `demo_trade`). Code that needs the warnings of a
    /// document calls [`ReadCtx::document_warnings`].
    pub fn document_json(&self, doc: &Document) -> Result<Value> {
        let warnings = if crate::platform::api::call::in_code_call() {
            Vec::new()
        } else {
            store::perf::span("doc:warnings").run(|| self.document_warnings(doc))?
        };
        let original = doc;
        let mut doc = doc.clone();
        let meta = self.app().document_meta(&doc.doc_type).cloned();
        if let Some(meta) = &meta {
            // Load the names for every reference of the document in one query (`CallMemo`).
            let mut ids = std::collections::HashSet::new();
            crate::platform::memo::ref_ids(&meta.fields, &doc.header, &mut ids);
            for t in &meta.tables {
                for r in doc.tables.get(&t.name).into_iter().flatten() {
                    crate::platform::memo::ref_ids(&t.fields, r, &mut ids);
                }
            }
            ids.insert(doc.org.to_string());
            self.prefetch_names(&ids)?;
            self.enrich_row(&meta.fields, &mut doc.header)?;
            for t in &meta.tables {
                if let Some(rows) = doc.tables.get_mut(&t.name) {
                    for r in rows.iter_mut() {
                        self.enrich_row(&t.fields, r)?;
                    }
                }
            }
        }
        let mut v = serde_json::to_value(&doc)?;
        crate::document::party::decorate(self, original, &mut v)?;
        let Some(obj) = v.as_object_mut() else {
            return Err(Error::internal(format!(
                "Документ {} не подається об'єктом JSON",
                doc.id
            )));
        };
        obj.insert(
            "typeLabel".into(),
            // saturate: a stored document of a type no module registers has no label; the API shows its code only
            json!(meta.as_ref().map(|m| m.label.clone()).unwrap_or_default()),
        );
        obj.insert("org$".into(), json!(self.repr(&doc.org.to_string())?));
        if let Some(b) = doc.based_on {
            obj.insert("basedOn$".into(), json!(self.repr(&b.to_string())?));
        }
        if let Ok(ty) = self.app().document_type(&doc.doc_type) {
            if let Some(extra) = ty.extra_json(self, &doc)? {
                obj.insert("extra".into(), extra);
            }
            // The state in the books, shown next to the posting status.
            if let Some(state) = ty.business_state(self, &doc)? {
                obj.insert("businessState".into(), serde_json::to_value(&state)?);
            }
        }
        // The foreign currency of the amounts and the totals, by the rule shared with the journal
        // and the print (`engine::fx::document_currency`); the form shows it next to `total`.
        let currency = self.app().document_currency(self, original)?;
        if currency != crate::platform::ledger::info::UAH {
            obj.insert("currency".into(), json!(currency));
        }
        if !warnings.is_empty() {
            obj.insert("warnings".into(), serde_json::to_value(&warnings)?);
        }
        let authors: Option<(Option<Id>, Option<Id>)> = rusqlite::OptionalExtension::optional(
            self.conn()
                .prepare_cached(
                    "SELECT created_by, updated_by FROM pri_core_documents WHERE id = ?1",
                )?
                .query_row([doc.id], |r| Ok((r.get(0)?, r.get(1)?))),
        )?;
        if let Some((created, updated)) = authors {
            obj.insert("createdBy".into(), self.author_json(created.as_ref())?);
            obj.insert("updatedBy".into(), self.author_json(updated.as_ref())?);
        }
        Ok(v)
    }
}
