//! The rule `engine.document_type_registered`: a posted document whose type the build does not
//! register (the type was renamed in the code, or its module left out of the program) stays in the
//! database with its movements and entries, but nothing reposts it, no rule of its type checks it
//! and no form opens it.
//!
//! `doc.repost` and `integrity.repost.start` reject such documents only within the period of the
//! repost (`WriteCtx::repost_range`): one outside it does not change the result, and rejecting over
//! the whole database would block the repost of every period. This rule makes the rest visible:
//! `integrity.start` (without parameters, over the whole database) names every one of them.

use chrono::NaiveDate;
use kernel::Id;
use serde_json::json;

use super::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::codes::CodeEnum;
use crate::error::Result;

/// Code of [`DocumentTypeRegistered`].
pub const DOCUMENT_TYPE_REGISTERED: &str = "engine.document_type_registered";

/// `engine.document_type_registered`.
pub struct DocumentTypeRegistered;

impl Invariant for DocumentTypeRegistered {
    fn code(&self) -> &str {
        DOCUMENT_TYPE_REGISTERED
    }

    fn label(&self) -> &str {
        "Тип кожного проведеного документа є в програмі"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 4 (повне висвітлення); ст. 9 ч. 7 (захист облікових даних від непомітного виправлення)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3, `In·Warn`: the program does not create such a document; the state comes from a type
    /// renamed in the code or a module left out. The movements of the document stay in the books
    /// and the accountant (or the developer) brings the type back, so the finding warns and blocks
    /// nothing (the repost of its period already rejects it).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Закон № 996-XIV", "ст. 4", 2026, 4, 1))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", 2026, 4, 1))
            .area("document")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.13.2")
            .cost(Cost::PerOrgPeriod)
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let app = ctx.read.app();
        // Read the stored types first (the index `pri_core_documents__ix_type`), then the documents
        // of the unknown types only: a consistent database reads one row per type.
        let types: Vec<String> = ctx
            .read
            .conn()
            .prepare_cached(
                "SELECT DISTINCT type FROM pri_core_documents
                  WHERE org_id = ?1 AND status = ?4
                    AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
                  ORDER BY type",
            )?
            .query_map(
                rusqlite::params![org, area.from, area.to, crate::DocStatus::Posted.sql()],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?;
        let unknown: Vec<String> = types
            .into_iter()
            .filter(|t| app.document_meta(t).is_none())
            .collect();
        for doc_type in unknown {
            let mut stmt = ctx.read.conn().prepare_cached(
                "SELECT id, number, date FROM pri_core_documents
                  WHERE org_id = ?1 AND type = ?2 AND status = ?5
                    AND (?3 IS NULL OR date >= ?3) AND (?4 IS NULL OR date <= ?4)
                  ORDER BY date, seq",
            )?;
            let rows = stmt.query_map(
                rusqlite::params![
                    org,
                    doc_type,
                    area.from,
                    area.to,
                    crate::DocStatus::Posted.sql()
                ],
                |r| {
                    Ok((
                        r.get::<_, Id>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, NaiveDate>(2)?,
                    ))
                },
            )?;
            for row in rows {
                let (id, number, date) = row?;
                out.push(
                    Finding::new(format!(
                        "Проведений документ «{doc_type}» № {number} від {}: такого типу немає в \
                         програмі (тип перейменовано або модуль не входить до програми), тож \
                         документ не перепровести і не перевірити правилами його типу. Поверніть \
                         тип або модуль до програми",
                        kernel::format_date_ua(date)
                    ))
                    .org(*org)
                    .document(id)
                    .at(date)
                    .details(json!({"type": doc_type, "number": number, "date": date})),
                );
            }
        }
        Ok(())
    }
}
