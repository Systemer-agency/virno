//! `engine.document_warnings`: the warnings of the period's documents, as a document form shows
//! them in `warnings` (metadata field checks, `DocumentType::check` in `Phase::Edit`, module hooks,
//! choice parameters). They are not stored but computed on every call, so the light review runs
//! this adapter only on request. Seeing a warning requires the right to read its document type.

use kernel::Id;
use serde_json::json;

use crate::error::{FieldError, Result};
use crate::platform::access::{DocAction, PermCode};
use crate::platform::closing::{Link, Severity};
use crate::platform::review::remark::{Remark, RemarkObject};
use crate::platform::review::{
    Identity, MarkRule, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};

use super::rules::SINCE;

/// Adapter code.
pub(crate) const CODE: &str = "engine.document_warnings";

/// Turns a document warning into a remark, visible with `document:<type>:READ`.
pub(crate) fn remark_of(
    w: &FieldError,
    doc: Id,
    doc_type: &str,
    title: &str,
    date: chrono::NaiveDate,
) -> Remark {
    let FieldError {
        field,
        message,
        code,
        rule,
        params,
        pointer,
        cause,
        fix,
    } = w;
    let mut r = Remark::of(Severity::Info, CODE, message.clone())
        .label_as("Попередження документа")
        .object(RemarkObject::document(doc, title.to_string()))
        .key(json!({"document": doc, "field": field, "code": code}))
        .link(Link::Document { id: doc })
        .at(date)
        .details(json!({"code": code, "rule": rule, "params": params, "type": doc_type}))
        .essence(json!({"message": message, "params": params}))
        .requires_code(PermCode::document(doc_type, DocAction::Read));
    if !field.is_empty() {
        r = r.field(field.clone());
    }
    if let Some(p) = pointer {
        r = r.pointer(p.clone());
    }
    // A warning made from a notice of a catalogue: its cause and its action.
    if let Some(c) = cause {
        r = r.why(c.clone());
    }
    if let Some(how) = fix
        .as_ref()
        .and_then(|f| f.get("how"))
        .and_then(|h| h.as_str())
    {
        r = r.fix(how);
    }
    r
}

/// The adapter `engine.document_warnings` (light, on request).
pub(crate) struct DocumentWarnings;

impl Review for DocumentWarnings {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Попередження в документах",
            "Попередження, які форма документа показує в полях: незаповнені рекомендовані реквізити, сумнівні суми й дати",
            Identity::AcrossPeriods,
            MarkRule::Same,
            // The source is the document form (`doc.get`), seen with `document:<type>:READ`.
            Source::any_document(),
        )
        .on_request()
        .area("Документи")
        .norm(crate::platform::integrity::Basis::new("Закон № 996-XIV", "ст. 9 ч. 2"))
        .cost(crate::platform::integrity::Cost::PerRecorder)
        .since(SINCE)
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let mut ids: Vec<Id> = Vec::new();
        {
            let mut stmt = read.conn().prepare_cached(
                "SELECT id FROM pri_core_documents WHERE org_id = ?1 AND date >= ?2 AND date <= ?3
                   AND deletion_mark = 0
                 ORDER BY date, seq, id",
            )?;
            let rows = stmt.query_map(rusqlite::params![scope.org, scope.from, scope.to], |r| {
                r.get(0)
            })?;
            for r in rows {
                ids.push(r?);
            }
        }
        for id in ids {
            let Some(doc) = read.document_opt(&id)? else {
                continue;
            };
            let warnings = read.document_warnings(&doc)?;
            if warnings.is_empty() {
                continue;
            }
            let title = match read.document_title(&id)? {
                Some(t) => t,
                None => id.to_string(),
            };
            let mut remarks: Vec<Remark> = warnings
                .iter()
                .map(|w| remark_of(w, id, &doc.doc_type, &title, doc.date))
                .collect();
            // Two warnings of one field without a code: no subject to tell them apart.
            super::rules::ordinals(&mut remarks);
            out.extend(remarks);
        }
        Ok(())
    }
}
