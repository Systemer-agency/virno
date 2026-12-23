//! `doc.repost {org, from, to}` — reposts the posted documents of a period in timeline order. It is
//! a long write ([`crate::platform::steps`]): each step reposts part of the documents within the
//! budget of [`Hold::Step`], and the cursor is the moment of the last document passed. The months
//! of the range are reserved while it runs (closing them waits).

use serde::{Deserialize, Serialize};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{FieldError, Result};
use crate::posting::{RepostAfter, RepostError, RepostResult};
use crate::usecase::{
    Budget, ErrorCode, Hold, Job, Messages, Next, Plan, Scope, StopReason, WriteEffect,
};

crate::input! {
    #[derive(Debug)]
    pub struct DocRepostInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

crate::receipt! {
    /// What `doc.repost` did: how many documents it reposted, and the ones it could not repost,
    /// with the reason (`params.id` names the document). The answer cannot read these again.
    pub struct Reposted {
        pub reposted: i64,
        pub errors: Messages,
    }
}

/// The params of a notice of a document not reposted: the document; the answer reads it back.
#[derive(serde::Serialize, serde::Deserialize)]
struct OfDocument {
    id: kernel::Id,
}

pub struct DocRepost;

/// Where a repost is: after which document, and what it came to so far.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepostCursor {
    after: Option<RepostAfter>,
    result: RepostResult,
}

impl Job for DocRepost {
    const NAME: &'static str = "doc.repost";
    /// reposting a range needs `special:audit`
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str = "Перепроведення документів за період";
    const DETAILS: &'static str = "Довга операція: документи перепроводяться частинами в хронологічному порядку, кожна частина — окрема транзакція в межах бюджету кроку; між частинами інші люди бази працюють. Місяці періоду на час перепроведення зарезервовано: закрити чи відкрити їх іншим не можна. Стан — job.get.";
    const TITLE: Option<&'static str> =
        Some("Перепроведення документів[ за {from:date} – {to:date}]");
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const AUDIT_KIND: Option<crate::audit::AuditKind> = Some(crate::audit::AuditKind::Document);
    const STEP_HOLD: Hold = Hold::Step;
    /// A posted document of the period has a type the build does not register (1006
    /// `UNREGISTERED_DOCUMENT_TYPES`, the documents in `data.documents`).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::Refused("UNREGISTERED_DOCUMENT_TYPES")];
    type Input = DocRepostInput;
    type Cursor = RepostCursor;
    type Output = Reposted;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<RepostResult>()
    }

    fn respond(
        &self,
        done: &Reposted,
        _ctx: &dyn crate::InteractiveReads,
    ) -> Result<serde_json::Value> {
        let errors = done
            .errors
            .iter()
            .map(|e| {
                let OfDocument { id } = e.params_as()?;
                Ok(RepostError {
                    id,
                    message: e.message.clone(),
                })
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(serde_json::to_value(RepostResult {
            reposted: done.reposted,
            errors,
        })?)
    }

    fn scope(&self, input: &DocRepostInput) -> Scope {
        let (from, to) = (
            kernel::Period::of(*input.from),
            kernel::Period::of(*input.to),
        );
        Scope {
            org: Some(*input.org),
            months: if from <= to {
                from.through(to).collect()
            } else {
                Vec::new()
            },
        }
    }

    fn plan(&self, input: &DocRepostInput, ctx: &ReadCtx<'_>) -> Result<Plan<RepostCursor>> {
        Ok(Plan {
            total: ctx.repost_count(&input.org, *input.from, *input.to)?,
            start: RepostCursor {
                after: None,
                result: RepostResult::default(),
            },
        })
    }

    fn precheck(
        &self,
        _input: &DocRepostInput,
        _at: &RepostCursor,
        _ctx: &ReadCtx<'_>,
    ) -> Result<std::result::Result<(), StopReason>> {
        // A document posted, changed or unposted between the parts is reposted in its turn or not
        // at all, as a repost in one transaction would have seen it a moment later.
        Ok(Ok(()))
    }

    fn step(
        &self,
        input: &DocRepostInput,
        mut at: RepostCursor,
        ctx: &mut WriteCtx<'_>,
        budget: &Budget,
    ) -> Result<Next<RepostCursor, Reposted>> {
        let next = ctx.repost_part(
            &input.org,
            *input.from,
            *input.to,
            at.after,
            &mut at.result,
            // saturate: a part never takes u64::MAX documents
            &|taken| budget.enough(u64::try_from(taken).unwrap_or(u64::MAX)),
        )?;
        Ok(match next {
            Some(after) => {
                at.after = Some(after);
                Next::More(at)
            }
            None => Next::Done(Reposted {
                reposted: at.result.reposted,
                errors: Messages::new(
                    at.result
                        .errors
                        .into_iter()
                        .map(|e| {
                            Ok(FieldError::new("documents", e.message)
                                .with_params(&OfDocument { id: e.id })?)
                        })
                        .collect::<Result<_>>()?,
                ),
            }),
        })
    }

    fn progress(&self, at: &RepostCursor) -> Option<u64> {
        // saturate: the errors of a repost never reach i64::MAX
        let n = at.result.reposted + i64::try_from(at.result.errors.len()).unwrap_or(i64::MAX);
        // saturate: the counts are never negative
        u64::try_from(n).ok()
    }
}
