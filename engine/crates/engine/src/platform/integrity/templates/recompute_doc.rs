//! Т10 `Recompute` for documents: posting a document is a deterministic function of the document
//! and of the books before it, so a dry run of its repost on the current data writes the same rows
//! it has recorded. The posting computes the taxes of a payroll, the markup of a transfer, the
//! interest of a loan, the cost of a disposal; a posting that reads the day of the call, a counter
//! or a table the document does not depend on gives other rows the next time. That means a defect
//! of the program, or data changed under a posted document (a dated norm added back in time), so
//! the document has to be reposted.
//!
//! Declared as data: the document types, the sources of the rows compared (`primary` is the posting
//! itself; empty means every source the repost rewrites, the calculators included) and the window
//! of a check without a period ([`Window`]). The rows are compared by their canonical digest per
//! source (`platform::ledger::digest`, the same one that the journal of the movements seals and
//! `integrity.repost.start` compares). The repost runs in a dry run with the period opened for the
//! verification (`PeriodOperation::Verification`), so nothing is kept. The rules that ask for a
//! document share one dry run of it per check ([`CheckCtx::shared`]).
//!
//! This is a state rule (the dry run cannot run inside the commit check): it runs in
//! `integrity.start` and, for a rule of the closing gate, in the closing step. The closing steps
//! have their own template (`engine::closing::StepRecompute`).
//!
//! The declaration: `template.operation_reposts_identically` of the module template
//! (`mod-template`).

use chrono::NaiveDate;
use kernel::Id;
use serde_json::{Value, json};

use super::super::meta::RuleMeta;
use super::super::{Area, CheckCtx, Finding, InvariantKind, PeriodKey};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::platform::document::{DocFilter, DocStatus};
use crate::platform::ledger::digest::recorder_digests;

/// Which documents a check without a period reposts (with a period, every posted document of the
/// types within it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    /// The documents in the month of the latest one (each dry run costs a posting).
    LastMonth,
    /// Every posted document of the types.
    All,
}

/// The result of a dry-run repost of one document.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recomputed {
    /// The sources whose rows differ.
    pub differs: Vec<String>,
    /// The error of the repost, if it failed.
    pub failure: Option<String>,
}

/// Reposts `id` in a dry run and compares the digests of its rows per source. Every rule of the
/// check that asks for the same document shares the result.
pub fn recompute_document(
    ctx: &CheckCtx<'_>,
    org: &Id,
    id: crate::platform::typed::AnyDocRef,
    date: NaiveDate,
) -> Result<Recomputed> {
    let id = &id.id();
    let value = ctx.shared(&format!("recompute_doc:{id}"), || {
        let read = ctx.read;
        let before = recorder_digests(read.conn(), id)?;
        let mut tx = WriteCtx::with_actor(read.app(), read.conn(), read.actor());
        let run = tx.probe(|c| {
            c.with_period_key(PeriodKey::verification(*org, date), |c| {
                c.post_document(id)?;
                recorder_digests(c.conn(), id)
            })
        });
        let (differs, failure) = match run {
            Ok(after) => {
                let mut differs: Vec<String> = before
                    .keys()
                    .chain(after.keys())
                    .filter(|s| before.get(*s) != after.get(*s))
                    .cloned()
                    .collect();
                differs.sort();
                differs.dedup();
                (differs, None)
            }
            // A busy lock is not a finding about the books: the check is repeated.
            Err(e @ crate::error::Error::Busy { .. }) => return Err(e),
            Err(e) => (Vec::new(), Some(e.to_string())),
        };
        Ok(json!({"differs": differs, "failure": failure}))
    })?;
    Ok(Recomputed {
        differs: value["differs"]
            .as_array()
            .map(|a| {
                a.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            // saturate: the shared value is written just above with `differs` as an array; no other shape is stored under its key
            .unwrap_or_default(),
        failure: value["failure"].as_str().map(str::to_string),
    })
}

/// What the finding's message is about.
#[derive(Debug, Clone)]
pub struct Unstable<'a> {
    pub document: Id,
    /// «Операція відповідального зберігання ВЗ-000001 від 05.03.2026».
    pub title: String,
    pub date: NaiveDate,
    /// The sources that differ (empty for a failure).
    pub sources: &'a [String],
    pub failure: Option<&'a str>,
}

/// The declaration of a recompute rule of documents (a constant). See the module documentation.
#[derive(Clone, Copy)]
pub struct DocRecompute {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    pub doc_types: &'static [&'static str],
    /// The sources compared; empty means every source.
    pub sources: &'static [&'static str],
    pub window: Window,
    pub message: fn(&Unstable<'_>) -> String,
    pub cause: &'static str,
    pub fix: &'static str,
    pub finish: Option<fn(Finding, &Unstable<'_>) -> Finding>,
    pub meta: fn(RuleMeta) -> RuleMeta,
}

fn no_meta(m: RuleMeta) -> RuleMeta {
    m
}

fn default_message(u: &Unstable<'_>) -> String {
    match u.failure {
        Some(e) => format!(
            "{}: перепроведення в режимі перегляду завершується помилкою: {e}",
            u.title
        ),
        None => format!(
            "{}: перепроведення на тих самих даних дає інші рухи ({})",
            u.title,
            u.sources.join(", ")
        ),
    }
}

impl DocRecompute {
    /// A rule that the documents of `doc_types` repost into the same rows they have now.
    pub const fn of(
        code: &'static str,
        label: &'static str,
        norm: &'static str,
        doc_types: &'static [&'static str],
    ) -> Self {
        DocRecompute {
            code,
            label,
            norm,
            doc_types,
            sources: &[],
            window: Window::LastMonth,
            message: default_message,
            cause: "",
            fix: "",
            finish: None,
            meta: no_meta,
        }
    }

    pub const fn sources(self, sources: &'static [&'static str]) -> Self {
        DocRecompute { sources, ..self }
    }

    pub const fn window(self, window: Window) -> Self {
        DocRecompute { window, ..self }
    }

    pub const fn message(self, message: fn(&Unstable<'_>) -> String) -> Self {
        DocRecompute { message, ..self }
    }

    pub const fn cause(self, cause: &'static str) -> Self {
        DocRecompute { cause, ..self }
    }

    pub const fn fix(self, fix: &'static str) -> Self {
        DocRecompute { fix, ..self }
    }

    pub const fn finish(self, finish: fn(Finding, &Unstable<'_>) -> Finding) -> Self {
        DocRecompute {
            finish: Some(finish),
            ..self
        }
    }

    /// The metadata of a hand-written rule that runs this template inside it (a rule of two parts,
    /// `vat.compensating_liabilities`). The rule recalculates in a dry run as the template does, so
    /// the light review of «Перевірка обліку» does not run it and the heavy one does. Only a
    /// template of the core sets this mark.
    pub fn recalculating(&self, meta: RuleMeta) -> RuleMeta {
        meta.recalculating()
    }

    pub const fn meta(self, meta: fn(RuleMeta) -> RuleMeta) -> Self {
        DocRecompute { meta, ..self }
    }

    /// The posted documents of the types a check reposts: `(id, date)` in their order.
    fn documents(&self, ctx: &CheckCtx<'_>, org: &Id, area: &Area) -> Result<Vec<(Id, NaiveDate)>> {
        let mut docs: Vec<(Id, NaiveDate)> = ctx
            .read
            .all_documents(&DocFilter {
                org: Some(*org),
                types: Some(self.doc_types.iter().map(|t| t.to_string()).collect()),
                from: area.from,
                to: area.to,
                status: Some(DocStatus::Posted),
                ascending: true,
                ..Default::default()
            })?
            .into_iter()
            .map(|d| (d.id, d.date))
            .collect();
        let open = area.from.is_none() && area.to.is_none();
        if open
            && self.window == Window::LastMonth
            && let Some((_, last)) = docs.last().copied()
        {
            let month = (
                chrono::Datelike::year(&last),
                chrono::Datelike::month(&last),
            );
            docs.retain(|(_, d)| (chrono::Datelike::year(d), chrono::Datelike::month(d)) == month);
        }
        Ok(docs)
    }
}

impl crate::platform::integrity::Invariant for DocRecompute {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> crate::platform::integrity::DeclaredNames {
        crate::platform::integrity::DeclaredNames::new().documents(self.doc_types)
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        // This rule does a dry-run repost of a document, so it runs only in the heavy review.
        (self.meta)(RuleMeta::of(self)).recalculating()
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        for (id, date) in self.documents(ctx, org, area)? {
            let r = recompute_document(ctx, org, crate::platform::typed::AnyDocRef(id), date)?;
            let sources: Vec<String> = r
                .differs
                .iter()
                .filter(|s| self.sources.is_empty() || self.sources.contains(&s.as_str()))
                .cloned()
                .collect();
            if r.failure.is_none() && sources.is_empty() {
                continue;
            }
            let u = Unstable {
                document: id,
                title: ctx
                    .read
                    .document_title(&id)?
                    .unwrap_or_else(|| id.to_string()),
                date,
                sources: &sources,
                failure: r.failure.as_deref(),
            };
            let mut f = Finding::new((self.message)(&u))
                .document(id)
                .at(date)
                .key(json!({"failure": u.failure.is_some(), "sources": sources}))
                .details(json!({"sources": sources, "failure": u.failure}));
            if !self.cause.is_empty() {
                f = f.cause(self.cause);
            }
            if !self.fix.is_empty() {
                f = f.fix(self.fix);
            }
            out.push(match self.finish {
                Some(finish) => finish(f, &u),
                None => f,
            });
        }
        Ok(())
    }
}
