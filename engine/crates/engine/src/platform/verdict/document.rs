//! The verdict of a document: one mechanism answers the question «the stored document is behind the
//! data it reads». A type that judges its saved versions
//! ([`crate::document::DocumentType::judges`]) gives one judgement
//! ([`crate::document::DocumentType::judge`] → [`DocJudgement`]) per saved version and state of its
//! inputs:
//!
//! * the judgement runs under [`super::capture::capturing`]: the input classes it read are fixed by
//!   construction, as for the verdict of a closed month, with no hand-written list of sources;
//! * it is kept (`drv_core_document_verdicts`, [`super::store::DocumentVerdict`]) with the document
//!   version and the counter stamp, and taken again while the version is the same and no class of
//!   its input has changed **at any date** ([`super::Bound::Any`]): a sick leave dated in July
//!   changes the payroll of June;
//! * its readers are the form warnings (`doc.get`, [`crate::document::hooks::check_edit`]) and the
//!   closing step «Перевірка зарплати» (the documents paid by the average), which show the same
//!   text.
//!
//! The judgement covers the **stored** version: the form of an unsaved state recalculates its sums
//! itself (`doc.recalculate`), and «Заповнити» is judged by the type's cheap declared check
//! (`DocumentType::fill_check`) on the form state, with no trial fill there.

use kernel::Id;
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use super::store::{DocumentVerdict, Remembered};
use super::{Bound, Build, Stamp, Validity};
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::platform::ledger::writer::Seq;
use crate::platform::storage::tables;

/// The judgement of a saved version of a document: what the form warns with and the
/// closing names, from one trial computation.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocJudgement {
    /// The rejection that posting will return while the stored values are behind their data
    /// (payroll taxes that the cards and the month's other documents no longer produce; store rows
    /// without the markup): the exact text of the posting invariant, shown as the warning
    /// `engine.document_stale` before «Провести».
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub posting_refusal: Option<String>,
    /// The calculation of the stored document is behind its data (the Порядок № 100 average
    /// computed on incomplete months): a catalog notice on its field, as the judgement produced it
    /// (`Notice::into_field_error`: its code, message and action), shown as kept.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stale_calculation: Option<FieldError>,
    /// What the type reads back from its judgement besides the warning, in its JSON format (the
    /// closing check of an average: an underpayment or an overpayment). It is kept with the
    /// verdict, so the reader does not judge again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<serde_json::Value>,
}

impl DocJudgement {
    /// Nothing to warn about.
    pub fn is_clear(&self) -> bool {
        self.posting_refusal.is_none() && self.stale_calculation.is_none()
    }
}

/// The stored row of the verdict of `doc`.
struct Stored {
    version: i64,
    stamp: Stamp,
    inputs: String,
    result: String,
}

fn stored(ctx: &ReadCtx<'_>, doc: &Id) -> Result<Option<Stored>> {
    let conn = ctx.capture_key();
    if !store::table_exists(conn, tables::DOCUMENT_VERDICTS)? {
        return Ok(None);
    }
    Ok(conn
        .prepare_cached(
            "SELECT doc_version, seq_org, seq_global, inputs, result, build
               FROM drv_core_document_verdicts WHERE doc_id = ?1",
        )?
        .query_row([doc], |r| {
            Ok(Stored {
                version: r.get(0)?,
                stamp: Stamp {
                    org: Seq::from_stored(r.get(1)?),
                    global: Seq::from_stored(r.get(2)?),
                    build: Build::from_stored(r.get(5)?),
                },
                inputs: r.get(3)?,
                result: r.get(4)?,
            })
        })
        .optional()?)
}

/// The stored version of the document `id` (`None` if it is not saved).
fn stored_version(ctx: &ReadCtx<'_>, id: &Id) -> Result<Option<i64>> {
    Ok(ctx
        .capture_key()
        .prepare_cached("SELECT version FROM pri_core_documents WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?)
}

/// The judgement of the stored version of `doc` (by its id): the kept verdict while it holds,
/// otherwise one new judgement, remembered by a snapshot read (module docs). A type that does not
/// judge, or a document not saved yet, gives nothing to warn about.
///
/// The posting rejection is shown only while the document can still be posted again, that is, while
/// it is dated after the stored lock date of its organization. A locked document is rejected by the
/// lock whatever its taxes, and a reopening or a new lock date moves the window at once. The lock
/// date is read at every call, outside the kept verdict.
pub(crate) fn judgement(ctx: &ReadCtx<'_>, doc: &Document) -> Result<DocJudgement> {
    // Read inside another judgement (a closing step reads the verdicts of the documents paid by the
    // average): the stored version is a document of its type.
    super::capture::note_documents(
        ctx.capture_key(),
        Some(std::slice::from_ref(&doc.doc_type)),
        Some(&doc.org),
    );
    let mut out = kept_or_judged(ctx, doc)?;
    if out.posting_refusal.is_some() && locked(ctx, doc)? {
        out.posting_refusal = None;
    }
    Ok(out)
}

/// Whether the stored lock date of the organization of `doc` covers it (a read of the class `Lock`
/// when inside another judgement).
fn locked(ctx: &ReadCtx<'_>, doc: &Document) -> Result<bool> {
    let _lock = super::capture::typed(
        ctx.capture_key(),
        super::Input::any_date(super::What::Class(
            crate::platform::ledger::writer::InputClass::Lock,
        )),
    );
    Ok(ctx
        .stored_lock_date(&doc.org)?
        .is_some_and(|lock| doc.date <= lock))
}

/// [`judgement`] before the window of the lock date.
fn kept_or_judged(ctx: &ReadCtx<'_>, doc: &Document) -> Result<DocJudgement> {
    let ty = ctx.app().document_type(&doc.doc_type)?;
    if !ty.judges() {
        return Ok(DocJudgement::default());
    }
    let Some(version) = stored_version(ctx, &doc.id)? else {
        return Ok(DocJudgement::default());
    };
    let conn = ctx.capture_key();
    if let Some(s) = stored(ctx, &doc.id)?
        && s.version == version
    {
        let inputs = super::inputs_of(&s.inputs)?;
        let kept = match super::check(ctx.app(), conn, &doc.org, s.stamp, &inputs, Bound::Any)? {
            Validity::Current => Some(None),
            Validity::Restamp(now) => Some(Some(now)),
            Validity::Changed(_) => None,
        };
        if let Some(restamp) = kept {
            let result: DocJudgement = serde_json::from_str(&s.result)?;
            // Taken inside another judgement: it read what this verdict read.
            super::capture::note_inputs(conn, &inputs);
            super::count(|st| st.verdict_hits += 1);
            if super::verify() {
                let full = super::verifying(|| {
                    compute(ctx, crate::typed::AnyDocRef(doc.id), &doc.org, version)
                })?;
                if full.0 != result {
                    return Err(Error::internal(format!(
                        "the kept verdict of the document {} differs from the judgement now: a class \
                         of its input changed without a mark (kept {result:?}, now {:?})",
                        doc.id, full.0
                    )));
                }
            }
            if let Some(now) = restamp {
                super::remember(
                    conn,
                    Remembered::Document(DocumentVerdict {
                        doc: doc.id,
                        version,
                        org: doc.org,
                        stamp: now,
                        inputs: s.inputs,
                        result: s.result,
                    }),
                );
            }
            return Ok(result);
        }
    }
    // Judging now makes the call a computation (the second phase of an escalating read).
    super::escalation::computing()?;
    let stamp = Stamp::now(ctx.app(), conn, &doc.org)?;
    let (result, inputs) = compute(ctx, crate::typed::AnyDocRef(doc.id), &doc.org, version)?;
    super::count(|st| st.document_judgements += 1);
    super::remember(
        conn,
        Remembered::Document(DocumentVerdict {
            doc: doc.id,
            version,
            org: doc.org,
            stamp,
            inputs: super::inputs_json(&inputs),
            result: serde_json::to_string(&result)?,
        }),
    );
    Ok(result)
}

/// One judgement of the stored version `version` of the document `document`, with the classes of the
/// input it read.
fn compute(
    ctx: &ReadCtx<'_>,
    document: crate::typed::AnyDocRef,
    org: &Id,
    version: i64,
) -> Result<(DocJudgement, std::collections::BTreeSet<super::Input>)> {
    let conn = ctx.capture_key();
    // A judgement only reads: each version of a norm is read once for the whole judgement, not once
    // per document row (without this, the judgement of a payroll of 200 people read the versions of
    // its norms 6 564 times).
    let _norms = crate::platform::ledger::norms::NormMemo::enter(ctx.conn());
    let (result, inputs) = super::capture::capturing(conn, org, || -> Result<DocJudgement> {
        // The document is its own input: its version is the key of the verdict.
        let doc = {
            let _own = super::capture::typed_none(conn);
            ctx.document(&document.id())?
        };
        if doc.version != version {
            return Err(Error::internal(
                "the stored document changed while it was judged",
            ));
        }
        let ty = ctx.app().document_type(&doc.doc_type)?;
        ty.judge(ctx, &doc)
    });
    Ok((result?, inputs))
}

/// Compares every kept verdict of the documents of `org` that holds now with the judgement now (the
/// rule `engine.verdicts_current`) and returns the documents whose kept verdict differs, with their
/// dates.
pub(crate) fn check_current(ctx: &ReadCtx<'_>, org: &Id) -> Result<Vec<(Id, chrono::NaiveDate)>> {
    let conn = ctx.capture_key();
    if !store::table_exists(conn, tables::DOCUMENT_VERDICTS)? {
        return Ok(Vec::new());
    }
    let rows: Vec<(Id, i64, chrono::NaiveDate)> = conn
        .prepare_cached(
            "SELECT v.doc_id, v.doc_version, d.date FROM drv_core_document_verdicts v
               JOIN pri_core_documents d ON d.id = v.doc_id AND d.version = v.doc_version
              WHERE v.org_id = ?1 ORDER BY v.doc_id",
        )?
        .query_map([org], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = Vec::new();
    for (id, version, date) in rows {
        let Some(s) = stored(ctx, &id)? else { continue };
        let inputs = super::inputs_of(&s.inputs)?;
        if matches!(
            super::check(ctx.app(), conn, org, s.stamp, &inputs, Bound::Any)?,
            Validity::Changed(_)
        ) {
            continue;
        }
        let kept: DocJudgement = serde_json::from_str(&s.result)?;
        let (now, _) =
            super::verifying(|| compute(ctx, crate::typed::AnyDocRef(id), org, version))?;
        if now != kept {
            out.push((id, date));
        }
    }
    Ok(out)
}
