//! `engine.repost`: checks the purity of the posting, in the heavy review only. It reposts the
//! documents of the month in a dry run and compares their rows by source, the same check as
//! `integrity.repost.start`. A difference or a rejected repost is a defect of the program.

use serde_json::json;

use crate::error::Result;
use crate::platform::api::rpc::usecases::engine::{
    RepostCheckOutput, RepostDifference, RepostRefusal, repost_check,
};
use crate::platform::closing::{Link, Severity};
use crate::platform::review::remark::{Remark, RemarkObject};
use crate::platform::review::{
    Identity, MarkRule, Review, ReviewCtx, ReviewMeta, ReviewScope, Source,
};

use super::rules::SINCE;

/// Adapter code.
pub(crate) const CODE: &str = "engine.repost";

/// The remarks of a repost check: one per document with a difference and one per document whose
/// repost was rejected. Each carries the totals of the run, `ok`, `reposted` and `recorders`, in
/// its details.
pub(crate) fn remarks_of(
    out: &RepostCheckOutput,
    titles: &std::collections::HashMap<kernel::Id, String>,
) -> Vec<Remark> {
    let RepostCheckOutput {
        ok,
        reposted,
        recorders,
        differences,
        errors,
    } = out;
    let run = json!({"ok": ok, "reposted": reposted, "recorders": recorders});
    let mut remarks = Vec::new();
    for d in differences {
        let RepostDifference {
            document,
            document_title,
            date,
            sources,
        } = d;
        let mut r = Remark::of(
            Severity::Error,
            "engine.repost_difference",
            format!(
                "Перепроведення документа «{document_title}» змінює рухи (джерела: {})",
                sources.join(", ")
            ),
        )
        .label_as("Чистота проведення")
        .object(RemarkObject::document(*document, document_title.clone()))
        .key(json!({"document": document}))
        .link(Link::Document { id: *document })
        .why(format!(
            "Рухи документа відрізняються від його перепроведення за джерелами: {}",
            sources.join(", ")
        ))
        .fix("Повідомте про помилку програми (Ctrl+Shift+B)")
        .details(json!({"document": document, "document$": document_title, "date": date, "sources": sources, "run": run}))
        .defect(true);
        if let Some(date) = date {
            r = r.at(*date);
        }
        remarks.push(r);
    }
    for e in errors {
        let RepostRefusal { document, message } = e;
        let title = match titles.get(document) {
            Some(t) => t.clone(),
            None => document.to_string(),
        };
        remarks.push(
            Remark::of(Severity::Error, "engine.repost_refused", message.clone())
                .label_as("Чистота проведення")
                .object(RemarkObject::document(*document, title))
                .key(json!({"document": document, "refused": true}))
                .link(Link::Document { id: *document })
                .fix("Повідомте про помилку програми (Ctrl+Shift+B)")
                .details(json!({"document": document, "message": message, "run": run}))
                .defect(true),
        );
    }
    remarks
}

/// The adapter `engine.repost` (heavy).
pub(crate) struct Repost;

impl Review for Repost {
    fn meta(&self) -> ReviewMeta {
        ReviewMeta::new(
            CODE,
            "Чистота проведення",
            "Документи місяця, перепроведення яких без запису дає інші рухи чи відмову",
            Identity::AcrossPeriods,
            MarkRule::Same,
            // The source is `integrity.repost.start`, seen with `special:audit`.
            Source::audit(),
        )
        .recalculation()
        .area("Цілісність обліку")
        .norm(crate::platform::integrity::Basis::new("Закон № 996-XIV", "ст. 9 ч. 1"))
        .since(SINCE)
        // A difference of a repost is a defect of the program: the public API cannot make it.
        .violation_test("engine/crates/engine/src/platform/review/sources/tests.rs::every_field_of_a_check_of_the_repost_is_in_the_remarks")
    }

    fn run(&self, ctx: &ReviewCtx<'_>, scope: &ReviewScope, out: &mut Vec<Remark>) -> Result<()> {
        let read = ctx.read();
        let check = repost_check(&read, scope.org, scope.from, scope.to)?;
        let mut titles = std::collections::HashMap::new();
        for e in &check.errors {
            if let Some(t) = read.document_title(&e.document)? {
                titles.insert(e.document, t);
            }
        }
        out.extend(remarks_of(&check, &titles));
        Ok(())
    }
}
