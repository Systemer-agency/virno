//! `migration.import {org, date?, files, sheets?, accounts?, options?, expectedHash?}` migrates
//! catalogs and balances from the files of BAS / 1С: the run of `migration.preview`, kept for real.
//! If there are errors, nothing is written (1006, with the errors in `data`); a locked period gives
//! 1002, and a plan that differs from the previewed one (`expectedHash`) gives 1005. A successful
//! import is recorded in the migration journal, even if nothing changed. The change journal gets
//! one operation of the group `import`; its params carry the names, sizes and hashes of the files,
//! never their contents.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Consent;
use engine::usecase::{Access, DryRun};

use super::MigrationInput;
use crate::access::PROCESSOR;
use crate::report::errors_text;

pub struct Import;

impl Command for Import {
    const NAME: &'static str = "migration.import";
    const DESCRIPTION: &'static str = "Перенесення довідників і залишків з файлів BAS / 1С";
    /// The writing run of the «Перенесення з BAS / 1С» processor takes its `RUN` (the processor is
    /// restricted, and the brick `setup` grants it: `crate::access`).
    const ACCESS: Access = Access::processor(PROCESSOR, ProcAction::Run);
    /// The data changed after the preview (`expectedHash`); a closed period; errors of the run.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::Conflict,
        engine::usecase::ErrorCode::PeriodLocked,
        engine::usecase::ErrorCode::Refused("MIGRATION_ERRORS"),
    ];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["migration.analyze"],
        next: &["migration.batch.list"],
        preview: Some("migration.preview"),
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    const AUDIT_KIND: Option<engine::audit::AuditKind> = Some(engine::audit::AuditKind::Import);
    /// The journal of changes keeps the names, sizes and hashes of the imported files, never
    /// their contents.
    const AUDIT_FILES: Option<(&'static [&'static str], &'static str)> =
        Some((&["org", "date", "options"], "files"));
    const CONSENT: Consent = Consent::Ask(
        "Перенести дані з BAS / 1С у базу: буде створено довідники й проведено документи",
    );
    type Input = crate::request::Files<MigrationInput>;
    /// It creates the catalogs and posts the documents of the balances.
    const EFFECT: WriteEffect = WriteEffect::Ledger;
    const DRY_RUN: DryRun = DryRun::Person;
    /// The receipt: the migration journal record and the number of documents it wrote; the full
    /// report of the plan comes from `migration.preview`.
    type Output = Imported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<crate::batches::Batch>()
    }

    /// The migration journal record, as `migration.batch.list` shows it.
    fn respond(&self, done: &Imported, ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(crate::batches::get(
            ctx,
            &done.batch,
        )?)?)
    }

    fn execute(
        &self,
        crate::request::Files(input): crate::request::Files<MigrationInput>,
        ctx: &mut WriteCtx<'_>,
    ) -> Result<Imported> {
        let expected = input.expected_hash.clone();
        let req = super::request(&ctx.read(), input, false)?;
        let out = crate::run::run(ctx, &req)?;
        let hash = out.json.hash.clone();
        let summary = json!(out.json.summary);
        if let Some(e) = expected
            && !e.trim().is_empty()
            && e.trim() != hash
        {
            return Err(Error::conflict(
                "Дані в базі змінилися після попереднього перегляду — перегляньте ще раз",
            ));
        }
        if let Some(lock) = out.report.period_lock.clone() {
            return Err(lock);
        }
        let errors = &out.report.errors;
        if !errors.is_empty() {
            let first: Vec<_> = errors.iter().take(200).cloned().collect();
            return Err(Error::refused(
                format!(
                    "Перенесення не виконано: {}. Виправте їх (див. попередній перегляд)",
                    errors_text(errors.len())
                ),
                serde_json::to_value(RefusedData {
                    kind: "MIGRATION_ERRORS",
                    errors: first,
                    summary,
                })
                .map_err(Error::internal)?,
            ));
        }
        crate::batches::record(ctx, &out.batch, &req, &summary, &out.documents, &hash)?;
        // `migration.import_idempotent`: the same request repeated right after itself (in a dry
        // run, which is always rolled back) creates and changes nothing.
        let second = ctx.probe(|c| crate::run::run(c, &req).map(|o| o.report))?;
        let breaks = crate::invariants::breaks(&second);
        if !breaks.is_empty() {
            ctx.report_rule_violation(
                crate::invariants::IMPORT_IDEMPOTENT,
                crate::invariants::finding(&req.org, &breaks),
                Error::internal("повторне перенесення тих самих файлів змінило б базу"),
            )?;
        }
        Ok(Imported {
            batch: out.batch,
            documents: out.documents.len(),
        })
    }

    fn audit_title(&self, input: &crate::request::Files<MigrationInput>) -> Option<String> {
        Some(super::title(&input.0))
    }
}

engine::receipt! {
    /// What `migration.import` wrote: the migration journal record and the number of balance
    /// documents it saved.
    pub struct Imported {
        pub batch: Id,
        pub documents: usize,
    }
}

/// The data of the rejection of an import with errors (`error.data`; the client shows them).
#[derive(serde::Serialize)]
struct RefusedData {
    kind: &'static str,
    errors: Vec<crate::report::Issue>,
    summary: Value,
}
