//! The posting pipeline: one explicit sequence of named stages for posting, reposting, unposting
//! and the deletion mark of a stored document ([`Transition`]). [`WriteCtx::transition`] runs the
//! stages 1–7, the dispatcher runs the rules of the books (8) before the commit, and
//! [`WriteCtx::seal`] records the result (9). The negative balance control of stage 7 checks the
//! primary posting here; the keys the calculators changed are checked before the commit
//! (`platform::ledger::derived`), where the totals and the journal of the movements are sealed too.
//! The structural rules of an entry (stage 4) have no stage of their own: they are checked as the
//! entry is written (`gl::check_entry`) and by the rules of the books.
//!
//! The helpers of the validation stage (normalization, generic validation by metadata) are here
//! too: saving a draft uses them without posting.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use kernel::{Id, Moment};
use serde_json::Value;

use super::PostingCap;
use crate::calc::{DimKey, Span};
use crate::catalog::strip_display;
use crate::ctx::{DirtyEntry, ReadCtx, WriteCtx};
use crate::document::{DocStatus, DocVersionAction, Document, Event, MovementSet};
use crate::error::{Error, FieldError, Result};
use crate::gl::GlEntry;
use crate::meta::DocumentTypeMeta;
use crate::platform::explain::store::SetWrite;
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::norm_usage::NormUsage;
use crate::platform::ledger::registers::Recorder;
use crate::platform::ledger::source::MovementSource;
use crate::platform::ledger::writer::LedgerCap;
use crate::platform::withdraw;
use crate::validation;

use super::PostingCtx;

/// The source of a document's own movements.
pub(crate) const PRIMARY: MovementSource = MovementSource::PRIMARY;

/// What a run of the pipeline does to a stored document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Transition {
    /// Posting or reposting (`doc.post`, `doc.save {post}`, a save of a posted document,
    /// `doc.repost`): the movements are rebuilt.
    Post,
    /// `doc.unpost`: the movements are removed.
    Unpost,
    /// `doc.markDeleted {mark}`: setting the mark unposts a posted document first.
    MarkDeleted(bool),
}

/// What [`WriteCtx::seal`] records for a stored document: the version, the record of the journal of
/// changes and the notification.
pub(crate) struct Seal<'s> {
    /// Action of the version (`pri_core_document_versions.action`: `save`, `post`, `unpost`, …).
    pub version_action: DocVersionAction,
    /// The version this one restores (`doc.version.restore`).
    pub restored_from: Option<i64>,
    /// The action in the journal of changes (`CREATE`, `POST`, `REPOST`, `MARK_DELETED`, …).
    pub entry: &'s str,
    /// The stored document before the change, for the summary of the change.
    pub old: Option<&'s Document>,
    pub details: Value,
    /// Action of `notify.changed` (`saved`, `posted`, `unposted`, `deleted`, …).
    pub notify: &'s str,
    /// The set of explanations of the new version:
    /// computed by a save, carried by a transition that keeps the body.
    pub explain: SetWrite,
}

/// Adds the validation messages of a type's own rules to a generic validation error; fields
/// already reported are not repeated. Other errors are returned unchanged.
pub(crate) fn with_type_errors(generic: Error, own: Result<()>) -> Error {
    let Error::Validation { mut messages } = generic else {
        return generic;
    };
    if let Err(Error::Validation { messages: extra }) = own {
        for m in extra {
            if !messages.iter().any(|g| g.field == m.field) {
                messages.push(m);
            }
        }
    }
    // Document order: header fields, then table rows by table and row number.
    let mut tables: Vec<String> = Vec::new();
    let mut keyed: Vec<((u8, usize, usize), FieldError)> = messages
        .into_iter()
        .map(|m| {
            let key = match m.field.split_once('[') {
                Some((table, rest)) => {
                    let row = rest
                        .split(']')
                        .next()
                        // saturate: a field path without a numeric row index sorts as row 0; the key only orders the messages
                        .and_then(|i| i.parse().ok())
                        // saturate: a field path without a numeric row index sorts as row 0; the key only orders the messages
                        .unwrap_or(0);
                    let t = tables.iter().position(|t| t == table).unwrap_or_else(|| {
                        tables.push(table.to_string());
                        tables.len() - 1
                    });
                    (1, t, row)
                }
                None => (0, 0, 0),
            };
            (key, m)
        })
        .collect();
    keyed.sort_by_key(|(k, _)| *k);
    Error::Validation {
        messages: keyed.into_iter().map(|(_, m)| m).collect(),
    }
}

/// Sorts the messages of each row of a table part into the order of the fields its table declares
/// (the rejections of the values and the messages of the probe without them are merged); the header
/// and the order of the rows stay as [`with_type_errors`] put them.
pub(crate) fn rows_in_field_order(meta: &DocumentTypeMeta, err: Error) -> Error {
    use crate::platform::meta::choice::{Loc, parse_path};
    let Error::Validation { mut messages } = err else {
        return err;
    };
    let position = |m: &FieldError| -> Option<(String, usize, usize)> {
        let (Loc::Row(table, row), field) = parse_path(&m.field)? else {
            return None;
        };
        let key = match field.split_once('.') {
            Some((whole, _)) => whole,
            None => &field,
        };
        let index = meta
            .tables
            .iter()
            .find(|t| t.name == table)?
            .fields
            .iter()
            .position(|f| f.name == key)?;
        Some((table, row, index))
    };
    // A run of messages of one row is sorted in place (a stable sort of the run only).
    let mut i = 0;
    while i < messages.len() {
        let Some((table, row, _)) = position(&messages[i]) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        while j < messages.len()
            && position(&messages[j]).is_some_and(|(t, r, _)| t == table && r == row)
        {
            j += 1;
        }
        // Every message of the run has a position (the loop above).
        messages[i..j].sort_by_key(|m| position(m).map(|(_, _, f)| f));
        i = j;
    }
    Error::Validation { messages }
}

/// Removes from `doc` every value that a generic validation error names (`refused`). The probe of a
/// rejected save (`WriteCtx::all_field_errors`, for drafts and postings alike) recalculates and
/// judges the document without them, so the type's own rules of the other fields and rows are
/// reported together with the errors of the fields (code 1001). The recalculation reads the values
/// strictly and would stop on a value the validation rejects anyway.
pub(crate) fn without_refused(doc: &mut Document, refused: &Error) {
    use crate::platform::meta::choice::{Loc, parse_path};
    let Error::Validation { messages } = refused else {
        return;
    };
    for m in messages {
        let Some((loc, field)) = parse_path(&m.field) else {
            continue;
        };
        // For a part of a composite field (`address.city`), leave out the whole field; for a value
        // of one kind in the analytics of a cost address (`expense.analytics.division`), only that
        // value, so the account and the other values stay for the checks of the probe.
        let (key, kind) = match field.split_once('.') {
            Some((whole, rest)) => (whole, rest.strip_prefix("analytics.")),
            None => (field.as_str(), None),
        };
        let target = match loc {
            Loc::Header => Some(&mut doc.header),
            Loc::Row(table, i) => doc.tables.get_mut(&table).and_then(|rows| rows.get_mut(i)),
        };
        let Some(target) = target else {
            continue;
        };
        let analytics = target
            .get_mut(key)
            .and_then(|v| v.get_mut("analytics"))
            .and_then(serde_json::Value::as_object_mut);
        match (kind, analytics) {
            (Some(kind), Some(values)) if !kind.contains('.') => {
                values.remove(kind);
            }
            _ => {
                target.remove(key);
            }
        }
    }
}

/// Adds the errors of the unknown keys of the input (strict input, [`crate::meta::unknown_keys`])
/// to the result of the generic validation, so all the errors of the fields come at once, in the
/// order of the document.
pub(crate) fn with_unknown(unknown: &[FieldError], res: Result<()>) -> Result<()> {
    if unknown.is_empty() {
        return res;
    }
    let mut messages = match res {
        Ok(()) => Vec::new(),
        Err(Error::Validation { messages }) => messages,
        Err(other) => return Err(other),
    };
    for m in unknown {
        if !messages.iter().any(|g| g.field == m.field) {
            messages.push(m.clone());
        }
    }
    Err(with_type_errors(Error::Validation { messages }, Ok(())))
}

pub(super) fn row_label(table_label: &str, index: usize) -> String {
    format!("{table_label}, рядок {}", index + 1)
}

/// Normalizes a document to its metadata: removes display fields, creates missing tables,
/// canonicalizes numbers.
pub(super) fn normalize(meta: &DocumentTypeMeta, doc: &mut Document) {
    strip_display(&mut doc.header);
    validation::normalize_values(&meta.fields, &mut doc.header);
    for t in &meta.tables {
        let rows = doc.tables.entry(t.name.clone()).or_default();
        for r in rows.iter_mut() {
            strip_display(r);
            validation::normalize_values(&t.fields, r);
        }
    }
    doc.comment = doc.comment.trim().to_string();
}

/// Numeric limits of a recalculated document (see [`validation::check_number_limits`]).
pub(super) fn check_document_limits(meta: &DocumentTypeMeta, doc: &Document) -> Result<()> {
    let mut errors: Vec<FieldError> = Vec::new();
    validation::check_number_limits(&meta.fields, &doc.header, "", None, &mut errors);
    for t in &meta.tables {
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            let label = row_label(&t.label, i);
            validation::check_number_limits(
                &t.fields,
                row,
                &format!("{}[{i}]", t.name),
                Some(&label),
                &mut errors,
            );
        }
    }
    Error::check(errors)
}

/// Generic validation of a document by metadata.
pub(crate) fn validate_document(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
    check_required: bool,
) -> Result<()> {
    let mut errors: Vec<FieldError> = Vec::new();
    validation::validate_values(
        ctx,
        &meta.fields,
        &doc.header,
        "",
        None,
        check_required,
        &mut errors,
    )?;
    for t in &meta.tables {
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            let label = row_label(&t.label, i);
            validation::validate_values(
                ctx,
                &t.fields,
                row,
                &format!("{}[{i}]", t.name),
                Some(&label),
                check_required,
                &mut errors,
            )?;
        }
    }
    // A value that does not parse by the structure of the type (a code or a fraction the metadata
    // keeps as a string: «1//3» of «Частка») is rejected here too, not stored, because a stored one
    // would damage the document (`crate::document::damage`); one message per field. The check of a
    // draft before its recalculation leaves the blank account of a cost address with values to the
    // rule that gives it (`CostAddress::check_shape`); the posting reads the recalculated body and
    // rejects it.
    for e in crate::platform::typed::bodies::unreadable_values(
        ctx.app(),
        doc,
        &crate::platform::typed::Currencies::of(ctx),
    ) {
        if !check_required && crate::analytics::CostAddress::is_blank_account(&e) {
            continue;
        }
        if !errors.iter().any(|g| g.field == e.field) {
            errors.push(e);
        }
    }
    // Choice parameters: on posting a value that does not satisfy the strict conditions of its
    // field is an error (one per field); in a draft it is a warning of `document_warnings`.
    if check_required {
        let mut choice_errors = Vec::new();
        crate::choice::validate_document(ctx, doc, true, &mut choice_errors, &mut Vec::new())?;
        for e in choice_errors {
            if !errors.iter().any(|g| g.field == e.field) {
                errors.push(e);
            }
        }
    }
    // The «Аналітика» blocks and the cost addresses: a type the organization does not use on the
    // date, a value that is not from the catalog of its type.
    for e in crate::platform::analytics::doc::block_errors(ctx, meta, doc)? {
        if !errors.iter().any(|g| g.field == e.field) {
            errors.push(e);
        }
    }
    // «Розподілити рядок»: the parts of the split rows
    for e in crate::platform::analytics::split::errors(ctx, meta, doc, check_required)? {
        if !errors.iter().any(|g| g.field == e.field) {
            errors.push(e);
        }
    }
    // On posting, a document that consumes its base must not be dated before it
    // (`platform::meta::base_date`). This is reported with the other errors, after the choice
    // conditions, so a field picked wrong for another reason keeps that message (one per field).
    if check_required {
        for e in crate::platform::meta::base_date::errors(ctx, meta, doc)? {
            if !errors.iter().any(|g| g.field == e.field) {
                errors.push(e);
            }
        }
    }
    Error::check(errors)
}

/// What stage 1 lets a transition do ([`WriteCtx::stage_guard`]); a withdrawal carries the
/// [`withdraw::Permit`] of its rule, and only the permit changes the document.
enum Go {
    /// `repost`: the stored document is already posted, so its rows are rewritten
    /// (`platform::ledger::cutoff`).
    Post {
        repost: bool,
    },
    Unpost(withdraw::Permit),
    Mark(withdraw::Permit),
    Unmark,
}

impl WriteCtx<'_> {
    /// The warnings of a user's posting of `doc` for the response of the call
    /// ([`crate::usecase::document_answer`]). They are computed after the document is sealed as
    /// posted, so the reads see its movements and its status, and the scans of other posted
    /// documents count it too. Only the response of a method that returns the document to a form
    /// asks for them; the reposts of other documents (`repost_range`), the closing, the imports and
    /// the methods called from code ([`crate::platform::api::call::in_code_call`]: the demo
    /// seeding) never pay for them.
    pub(crate) fn warnings_of_posting(&self, doc: &Document) -> Result<Vec<FieldError>> {
        // The hooks of the type and of the extensions share one read-only window.
        let _hold = super::ReadOnlyPhase::begin(self.conn());
        let app = self.app();
        let ty = app.document_type(&doc.doc_type)?;
        let mut warnings = store::perf::span("post:warnings")
            .run(|| crate::document::hooks::posting_warnings(&self.read(), ty, doc))?;
        warnings.extend(
            crate::platform::extension::runtime::document_warnings_of_posting(&self.read(), doc)?,
        );
        Ok(warnings)
    }

    /// Runs the stages 1–7 of the pipeline for a transition of `doc` (the stored document, or the
    /// version being saved). Returns `false` if there is nothing to do (unposting a draft, a
    /// deletion mark that is already set), and then the caller seals nothing. On success `doc` has
    /// its new status and deletion mark, and the caller seals it ([`WriteCtx::seal`]).
    pub(crate) fn transition(&mut self, doc: &mut Document, t: Transition) -> Result<bool> {
        let app = self.app();
        use store::perf::span;
        let _perf = span("post:transition");
        // 1 guard
        let Some(go) = span("post:guard").run(|| self.stage_guard(doc, t))? else {
            return Ok(false);
        };
        self.note_transited(doc);
        // A heavy document type holds the writer under its own class (`Hold::Heavy`).
        if app
            .document_meta(&doc.doc_type)
            .is_some_and(|m| m.heavy_posting)
        {
            crate::platform::steps::note_heavy();
        }
        // The norms the posting reads (the derived totals, the rules, the build, the calculators,
        // the hooks after it) are used by the month of the document.
        let usage = (t == Transition::Post)
            .then(|| NormUsage::begin(doc.org, kernel::Period::of(doc.date)));
        // 2 validate, after the derived totals of the posting are computed again
        // ([`DocumentType::derive_totals`]), so a document reposted after the books they derive
        // from have changed (the group repost of an advance changed later) is sealed with the
        // totals of the movements written below
        if t == Transition::Post {
            span("post:derive_totals").run(|| {
                app.document_type(&doc.doc_type)?
                    .derive_totals(&self.read(), doc)
            })?;
            span("post:validate").run(|| self.stage_validate(doc))?;
        }
        let replaces = match t {
            Transition::Post | Transition::Unpost => true,
            Transition::MarkDeleted(mark) => mark && doc.is_posted(),
        };
        if replaces {
            // The movements of the stored version are removed first (all sources), and their keys
            // become dirty. What later documents spent of its receipts is remembered for stage 7.
            // On a repost the calculators first replay the keys it makes dirty up to and including
            // its moment, and go further only if its rows come out different.
            if matches!(go, Go::Post { repost: true }) {
                span("post:cutoff").run(|| self.begin_cutoff(&doc.id))?;
            }
            let receipts = span("post:receipt_snapshot").run(|| self.receipt_snapshot(&doc.id))?;
            span("post:clear").run(|| self.clear_movements(&PostingCap::new(), &doc.id))?;
            // 3 build
            let set = match t {
                Transition::Post => {
                    let ty = app.document_type(&doc.doc_type)?;
                    let _perf = store::perf::span_with("post:build", &doc.doc_type);
                    Some(PostingCtx::new(self.read(), doc).build(ty)?)
                }
                Transition::Unpost | Transition::MarkDeleted(_) => None,
            };
            // 4 structural: no stage of its own; the structural rules of an entry (L1 of leaf
            // accounts, required subconto, their kinds and organizations) are checked as it is
            // written (`gl::check_entry`, stage 5) and by the rules of the books before the commit
            // (8).
            //
            // 5 write
            if let Some(set) = set {
                // Note the type of the recorder for `engine.movement_register_granted`, without a
                // read.
                self.note_recorder_type(&doc.id, &doc.doc_type);
                span("post:write").run(|| {
                    self.write_movements(&PostingCap::new(), &doc.recorder(), &PRIMARY, set)
                })?;
            }
            // 6 derive
            span("post:calculators").run(|| self.run_calculators())?;
            // 7 control: the negative balance control checks only the primary posting; the receipts
            // spent by other documents are checked on every replacement
            if t == Transition::Post {
                span("post:negative").run(|| self.check_negative(doc, &receipts))?;
            }
            span("post:receipts").run(|| self.check_receipts(receipts))?;
        }
        match go {
            Go::Post { .. } => doc.status = DocStatus::Posted,
            Go::Unpost(permit) => permit.unpost(doc),
            Go::Mark(permit) => permit.mark_deleted(doc, replaces),
            Go::Unmark => doc.deletion_mark = false,
        }
        // The data the type derives from its posted documents outside the books.
        if replaces {
            let ty = app.document_type(&doc.doc_type)?;
            // The type and its metadata are one entry of the application (`document_type`).
            let module = app
                .document_meta(&doc.doc_type)
                .map(|m| m.module.clone())
                .ok_or_else(|| {
                    Error::internal(format!(
                        "тип документа «{}» не має опису в програмі",
                        doc.doc_type
                    ))
                })?;
            // The hook is code of the type's module (`engine.info_written_by_owner`).
            let _perf = span("post:after_transition");
            // `replaces`: posting, unposting, the deletion mark of a posted document
            let event = match t {
                Transition::Post => Event::Posted,
                Transition::Unpost => Event::Unposted,
                Transition::MarkDeleted(_) => Event::Deleted,
            };
            // `after` works from «Система»
            crate::platform::acting::as_system(|| {
                self.as_module(&module, |c| ty.after(c, doc, event))
            })?;
        }
        // `after` of the extensions of the type runs after the hook of the owner
        let event = match t {
            Transition::Post => Some(Event::Posted),
            Transition::Unpost => Some(Event::Unposted),
            Transition::MarkDeleted(true) => Some(Event::Deleted),
            Transition::MarkDeleted(false) => None,
        };
        if let Some(event) = event {
            crate::platform::acting::as_system(|| {
                crate::platform::extension::runtime::after_document(self, doc, event)
            })?;
        }
        if let Some(usage) = usage {
            usage.finish(self)?;
        }
        Ok(true)
    }

    /// Stage 1: whether the transition may run (`Ok(None)` means there is nothing to do). Unposting
    /// and setting the deletion mark check the closed period, then the rule of withdrawal
    /// ([`withdraw::document`]), the same function by which `availableActions` disables «Скасувати
    /// проведення» and «Позначити на вилучення».
    fn stage_guard(&self, doc: &Document, t: Transition) -> Result<Option<Go>> {
        let app = self.app();
        match t {
            Transition::Post => {
                let (_, meta) = super::registered(app, &doc.doc_type)?;
                if !meta.postable {
                    return Err(Error::validation(format!(
                        "Документ «{}» не проводиться",
                        meta.label
                    )));
                }
                if doc.deletion_mark {
                    return Err(Error::validation(
                        "Документ позначено на вилучення; зніміть позначку, щоб провести його",
                    ));
                }
                // Checks the period of the day the document is booked on
                // (`DocumentType::booked_on`: for a notice of offset, the day it was received).
                self.check_document_period_open(doc)?;
                // Movements of the stored version (possibly with another date) are replaced:
                // the old date is checked as well.
                let stored = self.stored_document_opt(&doc.id)?;
                let repost = stored.as_ref().is_some_and(Document::is_posted);
                if let Some(stored) = stored.filter(Document::is_posted) {
                    self.check_document_period_open(&stored)?;
                }
                Ok(Some(Go::Post { repost }))
            }
            Transition::Unpost => {
                if !doc.is_posted() {
                    return Ok(None);
                }
                self.check_document_period_open(doc)?;
                let permit = withdraw::document(&self.read(), doc)?.permit()?;
                Ok(Some(Go::Unpost(permit)))
            }
            Transition::MarkDeleted(mark) => {
                self.check_document_period_open(doc)?;
                if doc.deletion_mark == mark {
                    return Ok(None);
                }
                if !mark {
                    return Ok(Some(Go::Unmark));
                }
                let permit = withdraw::document(&self.read(), doc)?.permit()?;
                Ok(Some(Go::Mark(permit)))
            }
        }
    }

    /// Stage 2: all errors at once, from the generic checks (required fields, formats) and the
    /// type's own rules; a field already reported by the generic checks is not repeated.
    /// `requiredWhen` (crate::field_states) applies after the type's rules, so a field the type
    /// reported keeps its more specific message.
    ///
    /// On success it returns the warnings of the posting, those added by the type's `check(Commit)`
    /// and `check_books` (warnings that read other documents are reported when the document is
    /// posted, not in its form).
    fn stage_validate(&self, doc: &Document) -> Result<Vec<FieldError>> {
        let app = self.app();
        let (ty, meta) = super::registered(app, &doc.doc_type)?;
        // The type's own checks and the invariants of its structure (`typed::aggregate`), then
        // `check(Commit)` of its extensions.
        let (rules, mut warnings) =
            match crate::typed::aggregate::document_rules(&self.read(), ty, doc) {
                Ok(warnings) => (Ok(()), warnings),
                Err(e) => (Err(e), Vec::new()),
            };
        let own = crate::field_states::with_required_when(
            meta,
            doc,
            crate::platform::extension::runtime::with_commit_errors(
                &self.read(),
                doc,
                rules,
                &mut warnings,
            ),
        );
        let checked = match validate_document(&self.read(), meta, doc, true) {
            Err(generic) => Err(with_type_errors(generic, own)),
            Ok(()) => own,
        };
        // A field the save left blank on purpose says why (`fill_on_save`: the «Основний договір»
        // is not filled in while the counterparty has settlements under another contract), ahead of
        // the generic «не заповнено» and the type's message for that field.
        let reasons = crate::document::blank_reasons(&self.read(), meta, doc)?;
        if reasons.is_empty() {
            return checked.map(|()| warnings);
        }
        Err(with_type_errors(
            Error::Validation { messages: reasons },
            checked,
        ))
    }

    /// Stage 9: a new version of a stored document: the row, `pri_core_document_versions`, its set
    /// of explanations, the record in the journal of changes and `notify.changed`.
    pub(crate) fn seal(&mut self, doc: &mut Document, s: Seal<'_>) -> Result<()> {
        use store::perf::span;
        let _perf = span("seal");
        // The modules' marks on the documents that a save of this one may change: the stored
        // version is read only if some mark reads this type.
        let ty = doc.doc_type.as_str();
        let marked = self
            .app()
            .document_marks
            .iter()
            .any(|m| m.types.contains(&ty) || m.document_sources.contains(&ty));
        let old_for_marks = match marked {
            true => self.read().stored_document_opt(&doc.id)?,
            false => None,
        };
        doc.version += 1;
        span("seal:row").run(|| self.update_document_row(doc))?;
        if marked {
            self.touch_marks_of_document(old_for_marks.as_ref(), doc)?;
        }
        span("seal:dependents").run(|| self.mark_seal_dependents(doc, s.old))?;
        span("seal:version")
            .run(|| self.insert_version_from(doc, s.version_action, s.restored_from))?;
        span("seal:explanations").run(|| self.write_explanation_set(doc, s.explain))?;
        span("seal:audit").run(|| self.document_entry(doc, s.entry, s.old, s.details))?;
        self.notify(crate::audit::AuditEntity::Document, doc.id, s.notify);
        Ok(())
    }
}

impl WriteCtx<'_> {
    /// The movement keys of the documents that the sealed `doc` changes without writing to them
    /// ([`crate::document::SealDependentsFn`]) become dirty for every calculator, and the
    /// calculators recalculate them at the end of the call.
    fn mark_seal_dependents(&mut self, doc: &Document, old: Option<&Document>) -> Result<()> {
        let app = self.app();
        let Some(rules) = app.slot::<crate::document::SealDependents>() else {
            return Ok(());
        };
        let mut ids: Vec<Id> = Vec::new();
        {
            let read = self.read();
            for rule in &rules.0 {
                for id in rule(&read, doc, old)? {
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
        }
        let watched: BTreeSet<&str> = app
            .calculators()
            .iter()
            .flat_map(|c| crate::platform::ledger::calc::watched(app, c.as_ref()))
            .collect();
        let watched: Vec<&str> = watched.into_iter().collect();
        for id in ids {
            self.mark_recorder_keys(&id, &watched, None)?;
        }
        Ok(())
    }

    /// Removes every movement of a document: GL entries, register movements, costing requests
    /// and information records (all sources). Keys become dirty.
    pub(crate) fn clear_movements(&mut self, cap: &impl LedgerCap, recorder_id: &Id) -> Result<()> {
        let mut books = self.ledger(cap);
        books.delete_gl_entries(recorder_id, None, None)?;
        books.delete_movements_marked(recorder_id, None, None, true)?;
        books.delete_costing_requests(recorder_id)?;
        self.delete_info_by_recorder(recorder_id)?;
        Ok(())
    }

    /// Writes a movement set on behalf of a recorder with the given source. Entries and
    /// movements with `line_no == 0` are numbered 1..n (separately for GL, registers and
    /// costing requests). Used for primary movements, closing steps and calculators.
    pub(crate) fn write_movements(
        &mut self,
        cap: &impl LedgerCap,
        recorder: &Recorder,
        source: &MovementSource,
        set: MovementSet,
    ) -> Result<()> {
        let chart: Chart = self.chart()?;
        // The author of the rows is the module of whoever writes the set, never a value in the set
        // (`ledger::writer::author`); a row contributed by an extension belongs to the extension.
        let author = self.writer_author(&recorder.id, source)?;
        let mut line = 0;
        for mut e in set.gl {
            if e.line_no == 0 {
                line += 1;
                e.line_no = line;
            }
            let own = entry_source(&e, source)?;
            // A calculator's rows are its alone: a posting that named a calculator's code would
            // pass off its own entries as the calculator's (the exchange differences of
            // `fx_settlement`, `fx_money`).
            if own != source
                && self
                    .app()
                    .calculators()
                    .iter()
                    .any(|c| c.code() == own.as_str())
            {
                return Err(Error::internal(format!(
                    "проведення документа задало проводці джерело «{own}» — це код калькулятора: \
                     його рядки пише лише калькулятор"
                )));
            }
            self.ledger(cap)
                .insert_gl_entry(recorder, own, &e, &chart, author)?;
        }
        let mut line = 0;
        for mut m in set.regs {
            if m.line_no == 0 {
                line += 1;
                m.line_no = line;
            }
            // A movement an extension contributed keeps its module (`insert_movement`).
            self.ledger(cap)
                .insert_movement(recorder, source, &m, author)?;
        }
        let mut line = 0;
        for mut c in set.costing {
            if c.line_no == 0 {
                line += 1;
                c.line_no = line;
            }
            self.ledger(cap).insert_costing_request(recorder, &c)?;
        }
        if !set.info.is_empty() {
            // The records belong to the owner of the register: the module of the document type, of
            // the calculator or of the closing step (`engine.info_written_by_owner`).
            let writer = self.movement_info_writer(&recorder.id, source)?;
            // `info_by` names the authors of the first records (`Extension::contribute`): more
            // names than records means the set was changed bypassing the platform, and no record
            // may go in under the wrong author
            if set.info_by.len() > set.info.len() {
                return Err(Error::internal(format!(
                    "набір рухів «{source}»: авторів записів регістрів відомостей ({}) більше, \
                     ніж записів ({})",
                    set.info_by.len(),
                    set.info.len()
                )));
            }
            let mut contributed = set.info_by.into_iter();
            for i in set.info {
                let by = match contributed.next().flatten() {
                    Some(module) => self.author_of(&module)?,
                    None => author,
                };
                let dims: Vec<&str> = i.dims.iter().map(String::as_str).collect();
                self.judge_info_writer(
                    &i.register,
                    i.org.as_ref(),
                    i.period,
                    Some(&recorder.id),
                    &writer,
                )?;
                self.write_info(
                    crate::platform::ledger::info::InfoWrite {
                        register: &i.register,
                        org: i.org.as_ref(),
                        period: i.period,
                        dims: &dims,
                        recorder: Some(crate::typed::AnyDocRef(recorder.id)),
                        author: by,
                        replays: true,
                    },
                    i.value,
                )?;
            }
        }
        Ok(())
    }

    /// Replaces the movements of `source` for a recorder (e.g. a closing step's movements on the
    /// `month_closing` document) and runs calculators.
    pub(crate) fn replace_movements(
        &mut self,
        cap: &impl LedgerCap,
        recorder: &Recorder,
        source: &MovementSource,
        set: MovementSet,
    ) -> Result<()> {
        let mut books = self.ledger(cap);
        books.delete_gl_entries(&recorder.id, Some(source), None)?;
        books.delete_movements(&recorder.id, Some(source), None)?;
        self.write_movements(cap, recorder, source, set)?;
        self.run_calculators()
    }

    /// Builds the posting of the posted document `doc` again, replaces its own rows (source
    /// `primary`) with it and runs the calculators. A use case of the type's module uses it to book
    /// what changed the posting outside the document: registering a tax invoice in the ЄРПН dates
    /// the entries of the tax credit by the day of registration. The set is the one that
    /// `DocumentType::post` of the registered type builds (stage 3 of a repost, under
    /// `query_only`), and the recorder (its id, organization and moment) is taken from the
    /// document. The module passes neither, so it rewrites only the posting of its own document, as
    /// a repost would. Unlike `doc.repost`, the body, the version and the journal of changes are
    /// left as they are; the movement grants (`engine.movement_register_granted`), the period lock
    /// and the rules of the commit judge the rows as usual.
    ///
    /// The engine reads the document `id` itself: a `Document` is an open data type, and a value
    /// passed by the module could carry any id, type and status (with its own type on the id of
    /// another module's document it would rewrite that posting). The stored type must be registered
    /// by the module of the call (the module of the method the dispatcher runs) and the stored
    /// document must be posted; otherwise it is an internal error.
    pub fn repost_primary(&mut self, id: &Id) -> Result<()> {
        let stored = self.stored_document(id)?;
        let doc = &stored;
        // A damaged posted document is not reposted from blanks.
        crate::document::damage::ensure_intact(&self.read(), doc)?;
        let app = self.app();
        let owner = app.document_meta(&doc.doc_type).map(|m| m.module.as_str());
        let caller = self.integrity_state().ledger.modules.last().cloned();
        match (owner, caller.as_deref()) {
            (Some(owner), Some(caller)) if owner == caller => {}
            (owner, caller) => {
                let named = |m: Option<&str>| match m {
                    Some(m) => format!("модуль «{m}»"),
                    None => "невідомий модуль".to_string(),
                };
                return Err(Error::internal(format!(
                    "тип документа «{}» зареєстрував {}, а перепроводить {}: власні рухи документа \
                     перепроводить лише модуль його типу",
                    doc.doc_type,
                    named(owner),
                    named(caller)
                )));
            }
        }
        if !doc.is_posted() {
            return Err(Error::internal(format!(
                "документ `{}` ({}) не проведено: перепровести можна лише рухи проведеного документа",
                doc.doc_type, doc.id
            )));
        }
        let ty = app.document_type(&doc.doc_type)?;
        // The norms the build reads are used by the month of the document.
        let usage = NormUsage::begin(doc.org, kernel::Period::of(doc.date));
        let set = PostingCtx::new(self.read(), doc).build(ty)?;
        self.replace_movements(&PostingCap::new(), &doc.recorder(), &PRIMARY, set)?;
        usage.finish(self)
    }

    /// Every key of the `watched` registers that has movements or costing requests of the
    /// organization on or after `from`, marked dirty from the start of `from` (as though the engine
    /// had removed them): what a full recalculation of the calculators that watch them goes
    /// through.
    pub(crate) fn calculated_keys(
        &self,
        org: &Id,
        from: NaiveDate,
        watched: &BTreeSet<&str>,
    ) -> Result<Vec<DirtyEntry>> {
        let app = self.app();
        let moment = Moment::start_of(from);
        let mut entries = Vec::new();
        for register in watched.iter().copied() {
            let Ok(def) = app.register_def(register) else {
                continue;
            };
            let mut stmt = self.conn().prepare_cached(
                "SELECT DISTINCT d1, d2, d3, d4, d5, d6 FROM led_core_reg_movements
                 WHERE register = ?1 AND org_id = ?2 AND date >= ?3",
            )?;
            let rows = stmt.query_map(rusqlite::params![register, org, from], |r| {
                (0..6)
                    .map(|i| r.get::<_, Option<String>>(i))
                    .collect::<rusqlite::Result<Vec<_>>>()
            })?;
            for dims in rows {
                let mut dims = dims?;
                dims.truncate(def.dims.len());
                entries.push(DirtyEntry {
                    register: register.to_string(),
                    org: *org,
                    dims,
                    moment,
                    part: "primary".into(),
                    by_engine: true,
                    for_calculator: None,
                    recorder: None,
                });
            }
            let mut stmt = self.conn().prepare_cached(
                "SELECT DISTINCT warehouse, item FROM led_core_costing_requests
                 WHERE register = ?1 AND org_id = ?2 AND date >= ?3",
            )?;
            // The key of a request: its location, its item, no batch (`Loc::key_dims`).
            let rows = stmt.query_map(rusqlite::params![register, org, from], |r| {
                let location = crate::platform::document::Loc::decode(&r.get::<_, String>(0)?);
                let mut dims: Vec<Option<String>> =
                    location.values().iter().cloned().map(Some).collect();
                dims.push(Some(r.get::<_, String>(1)?));
                dims.push(None);
                Ok(dims)
            })?;
            for dims in rows {
                entries.push(DirtyEntry {
                    register: register.to_string(),
                    org: *org,
                    dims: dims?,
                    moment,
                    part: "primary".into(),
                    by_engine: true,
                    for_calculator: None,
                    recorder: None,
                });
            }
        }
        Ok(entries)
    }

    /// The calculator that has just run may have changed entries of some recorders on accounts that
    /// other calculators watch (`Calculator::watches_entries`). The keys of those recorders become
    /// dirty for those calculators in the next round (see `platform::ledger::calc`, «Entries»).
    fn retrigger_entry_watchers(&mut self) -> Result<()> {
        let touches = std::mem::take(&mut self.entry_touches);
        if touches.is_empty() {
            return Ok(());
        }
        let app = self.app();
        let mut seen: BTreeSet<(Id, String, String)> = BTreeSet::new();
        for t in touches {
            for watcher in app.calculators() {
                if watcher.code() == t.writer {
                    continue;
                }
                let prefixes = watcher.watches_entries();
                let hit = t
                    .accounts
                    .iter()
                    .any(|a| prefixes.iter().any(|p| a.starts_with(p)));
                if !hit || !seen.insert((t.recorder, t.writer.clone(), watcher.code().to_string()))
                {
                    continue;
                }
                let watches = crate::platform::ledger::calc::watched(app, watcher.as_ref());
                self.mark_recorder_keys_for(&t.recorder, &watches, &t.writer, watcher.code())?;
            }
        }
        Ok(())
    }

    /// Runs the calculators for the keys that writes have made dirty so far. A key made dirty only
    /// by reposted documents is replayed through their moments by the calculators that replay
    /// spans. Once no key is dirty, the documents are compared with their former rows, and the keys
    /// of those that changed are replayed to the end (`platform::ledger::cutoff`).
    pub(crate) fn run_calculators(&mut self) -> Result<()> {
        let app = self.app();
        for _round in 0..16 {
            let dirty = self.take_dirty();
            if dirty.is_empty() {
                if self.verify_cutoffs()? {
                    continue;
                }
                return Ok(());
            }
            for calc in app.calculators() {
                let watched = crate::platform::ledger::calc::watched(app, calc.as_ref());
                let spans = calc.replays_spans();
                // Per organization and key: the earliest moment, plus the latest one as long as
                // every change of the key is a row of a recorder under the cutoff.
                let mut by_org: BTreeMap<Id, BTreeMap<DimKey, Span>> = BTreeMap::new();
                let mut bounded: Vec<&crate::ctx::DirtyEntry> = Vec::new();
                for e in dirty.iter().filter(|e| {
                    watched.contains(&e.register.as_str())
                        && (e.by_engine || e.part != calc.code())
                        && e.for_calculator.as_deref().is_none_or(|c| c == calc.code())
                }) {
                    let key = DimKey {
                        register: e.register.clone(),
                        dims: e.dims.clone(),
                    };
                    let cut = spans && e.recorder.is_some_and(|r| self.cutoff.holds(&r));
                    let through = cut.then_some(e.moment);
                    let slot = by_org.entry(e.org).or_default().entry(key).or_insert(Span {
                        from: e.moment,
                        through,
                    });
                    slot.from = slot.from.min(e.moment);
                    slot.through = match (slot.through, through) {
                        (Some(a), Some(b)) => Some(a.max(b)),
                        _ => None,
                    };
                    if cut {
                        bounded.push(e);
                    }
                }
                // The recorders under the cutoff answer for the keys replayed bounded by them.
                for e in bounded {
                    let key_bounded = by_org
                        .get(&e.org)
                        .and_then(|keys| {
                            keys.get(&DimKey {
                                register: e.register.clone(),
                                dims: e.dims.clone(),
                            })
                        })
                        .is_some_and(|s| s.through.is_some());
                    if key_bounded {
                        self.cutoff.note_bounded(calc.code(), e);
                    }
                }
                self.entry_writer = Some(calc.code().to_string());
                let mut result = Ok(());
                for (org, keys) in by_org {
                    let keys: Vec<(DimKey, Span)> = keys.into_iter().collect();
                    // The scope of the derived writer.
                    let scope = crate::platform::ledger::derived::CalcScope::of(calc.as_ref());
                    let _perf = store::perf::span_with("calc", calc.code());
                    result =
                        self.as_calculator(scope, &org, |tx| calc.recalc_spans(tx, &org, &keys));
                    if result.is_err() {
                        break;
                    }
                }
                self.entry_writer = None;
                if let Err(e) = result {
                    // A failed calculator rolls the call back: its touches mean nothing.
                    self.entry_touches.clear();
                    return Err(e);
                }
                self.retrigger_entry_watchers()?;
            }
        }
        Err(Error::internal(
            "перерахунок похідних рухів не збігся за 16 ітерацій (можливий цикл між калькуляторами)",
        ))
    }
}

/// The source an entry is stored with: its own [`GlEntry::source`] for an entry of a
/// document's posting, otherwise the writer's.
fn entry_source<'e>(e: &'e GlEntry, writer: &'e MovementSource) -> Result<&'e MovementSource> {
    let Some(own) = e.source.as_ref() else {
        return Ok(writer);
    };
    if !writer.is_primary() {
        return Err(Error::internal(format!(
            "джерело проводки «{own}» може задавати лише проведення документа, а не «{writer}»"
        )));
    }
    // Segments of lowercase Latin letters, digits and `_`, joined by `.` (a source named after the
    // register of a module: `closing.capital_withdrawal_tax`, epoch 8).
    let valid = !own.is_primary()
        && own.split('.').all(|seg| {
            !seg.is_empty()
                && seg
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
        });
    if !valid {
        return Err(Error::internal(format!(
            "некоректне джерело проводки «{own}»: латинські малі літери, цифри, «_», простір через «.»"
        )));
    }
    Ok(own)
}
