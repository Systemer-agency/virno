//! The lifecycle of a document (`doc.*`): a new draft, «на підставі», a copy, recalculation,
//! saving, posting, unposting, the deletion mark, restoring a version, reposting a range and the
//! period lock. Every change of movements goes through the stages of the posting pipeline
//! ([`super::pipeline`]).

use chrono::{Datelike, NaiveDate};
use indexmap::IndexMap;
use kernel::Id;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::{DocStatus, DocVersionAction, Document};
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::platform::explain::store::SetWrite;
use crate::platform::explain::{ExplainSink, Origin};
use crate::platform::ledger::norm_usage::NormUsage;
use crate::platform::typed::AnyDocRef;

use super::pipeline::{
    Seal, Transition, check_document_limits, normalize, rows_in_field_order, validate_document,
    with_type_errors, with_unknown, without_refused,
};

/// Result of `doc.repost`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RepostResult {
    pub reposted: i64,
    pub errors: Vec<RepostError>,
}

/// A document of the period that could not be reposted.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
pub struct RepostError {
    pub id: Id,
    pub message: String,
}

/// An item of the «Ввести на підставі» menu (`doc.basedOnOption.list`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent properties of an option «на підставі» shown by the client"
)]
pub struct BasedOnOption {
    /// Document type to enter.
    #[serde(rename = "type")]
    pub doc_type: String,
    /// Menu text: the context label of the check or the type's label.
    pub label: String,
    pub available: bool,
    /// Why the item is unavailable or what posting is needed for (Ukrainian).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// The source must be posted first («Провести і створити»).
    pub needs_post: bool,
    /// Type to enter instead and its label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub alternative_label: Option<String>,
    /// A base document normally has one document of this type, so the client asks before entering
    /// another one on a base that already has one.
    // `crate::meta::DocumentTypeMeta::one_per_base`
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unique: bool,
    /// Why there is only one document of the type per base (the text of the client's question, in
    /// Ukrainian); given with `unique`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The type to enter instead (`alternative`) has one document per base as well.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub alternative_unique: bool,
}

impl ReadCtx<'_> {
    /// The «Ввести на підставі» menu of a document: every non-system type whose `meta.based_on`
    /// lists the source's type, checked by its
    /// [`DocumentType::based_on_check`](crate::document::DocumentType::based_on_check). Available
    /// items come first, and each group is in the order of the registered types.
    ///
    /// The permissions of the caller apply: a type the user may not read is not offered; a type
    /// they may read but not create is offered disabled, with the rejection text of `doc.new` as
    /// the reason.
    ///
    /// An item is available exactly when `doc.new {basedOn}` of its type on the source gives a
    /// draft, and otherwise unavailable with the text `doc.new` rejects with: both come from
    /// [`ReadCtx::draft_on_source`].
    pub fn based_on_options(&self, id: &Id) -> Result<Vec<BasedOnOption>> {
        use crate::platform::access::{DocAction, PermCode};
        let src = self.document(id)?;
        let app = self.app();
        let view = self.access();
        let mut available = Vec::new();
        let mut unavailable = Vec::new();
        // The profile of the source's organization on the source date: a type that does not apply
        // to it is not offered (a non-payer is offered no tax invoice).
        let profile = self.profile_facts(&src.org, src.date)?;
        // A damaged source: every item is unavailable with the text `doc.new {basedOn}` rejects
        // with, which names the fields of the source.
        let damaged = crate::document::damage::ensure_intact(self, &src)
            .err()
            .map(|e| e.to_string());
        for meta in app.document_metas() {
            if meta.system || !meta.based_on.contains(&src.doc_type) {
                continue;
            }
            if profile.as_ref().is_some_and(|p| {
                !app.applies(
                    crate::platform::manifest::Applied::Document(&meta.code),
                    None,
                    p.as_ref(),
                )
            }) {
                continue;
            }
            if !view.can_code(&PermCode::document(&meta.code, DocAction::Read)) {
                continue;
            }
            let denied = view
                .require_code(
                    &PermCode::document(&meta.code, DocAction::Create),
                    Some("doc.new"),
                )
                .err()
                // The text of the 1007 rejection (its `Display` is the message).
                .map(|e| e.to_string());
            let ty = app.document_type(&meta.code)?;
            let mut check = match &damaged {
                Some(reason) => crate::document::BasedOnCheck {
                    available: false,
                    reason: Some(reason.clone()),
                    ..Default::default()
                },
                None => ty.based_on_check(self, &src)?,
            };
            // A type unrelated to the operation of the source is not offered at all.
            if check.hidden {
                continue;
            }
            if damaged.is_some() {
                // The reason is the damage of the source, whoever asks.
            } else if let Some(reason) = denied {
                check.available = false;
                check.needs_post = false;
                check.reason = Some(reason);
            } else {
                // Shares one judgement with `doc.new {basedOn}`: the item is whatever drafting the
                // type on this source answers ([`ReadCtx::draft_on_source`]), not a copy of its
                // conditions. A «на підставі» factory that rejects its source (a tax invoice on a
                // receipt that is not a payment of a buyer) makes the item unavailable with its
                // text, and an available item is the draft `doc.new` gives
                match self.draft_on_source(ty, meta, &src.org, Some((&src, &check)), None) {
                    Ok(_) => {}
                    Err(e) if e.is_refusal() => {
                        // The «Провести і створити» item stays available: the rejection is the text
                        // about the posting it waits for.
                        if !(check.available && check.needs_post && !src.is_posted()) {
                            check.available = false;
                            check.needs_post = false;
                        }
                        check.reason = Some(e.to_string());
                    }
                    Err(e) => return Err(e),
                }
            }
            // Keep the type to enter instead only if the caller may create it.
            if check
                .alternative
                .as_deref()
                .is_some_and(|a| !view.can_code(&PermCode::document(a, DocAction::Create)))
            {
                check.alternative = None;
            }
            let needs_post = check.needs_post && !src.is_posted();
            let alternative_meta = check
                .alternative
                .as_deref()
                .and_then(|a| app.document_meta(a));
            let alternative_label = alternative_meta.map(|m| m.label.clone());
            let alternative_unique = alternative_meta.is_some_and(|m| m.one_per_base.is_some());
            let option = BasedOnOption {
                doc_type: meta.code.clone(),
                label: check.label.clone().unwrap_or_else(|| meta.label.clone()),
                available: check.available,
                reason: if check.available && !needs_post {
                    None
                } else {
                    check.reason.clone()
                },
                needs_post,
                alternative: check
                    .alternative
                    .clone()
                    .filter(|_| alternative_label.is_some()),
                alternative_label,
                unique: meta.one_per_base.is_some(),
                hint: meta.one_per_base.clone(),
                alternative_unique,
            };
            if option.available {
                available.push(option);
            } else {
                unavailable.push(option);
            }
        }
        available.extend(unavailable);
        Ok(available)
    }
}

/// The drafts of a form are reads: `doc.new`, `doc.copy`, `doc.recalculate` and the «Заповнити»
/// commands build an unsaved document from what the database holds and store nothing, so they run
/// on a reader (a [`crate::usecase::Query`]) and never take the writer. The corresponding methods
/// of [`WriteCtx`] delegate here for code that builds a draft inside a write (the demo templates,
/// the imports).
impl ReadCtx<'_> {
    /// The organization `org` exists (1001 on `org` otherwise).
    pub(crate) fn require_org(&self, org: &Id) -> Result<()> {
        match self.catalog_item_opt(org)? {
            Some(i) if i.catalog_type == "organization" => Ok(()),
            _ => Err(Error::field("org", "Організацію не знайдено")),
        }
    }

    /// A new unsaved draft (`doc.new`) and what the field links of the choice parameters did to
    /// it ([`WriteCtx::new_document_linked`]).
    pub fn draft_new(
        &self,
        doc_type: &str,
        org: &Id,
        based_on: Option<AnyDocRef>,
        date: Option<NaiveDate>,
    ) -> Result<NewDraft> {
        let app = self.app();
        let (ty, meta) = super::registered(app, doc_type)?;
        let meta = meta.clone();
        if meta.system {
            return Err(Error::validation(format!(
                "Документ «{}» створюється автоматично",
                meta.label
            )));
        }
        self.require_org(org)?;
        let source = match based_on {
            Some(base) => {
                let src = self.document(&base.id())?;
                // «Ввести на підставі» from a damaged document is rejected with an error that names
                // the field of the base, not with a bare message about a malformed value
                crate::document::damage::ensure_intact(self, &src)?;
                if !meta.based_on.contains(&src.doc_type) {
                    let src_label = app
                        .document_meta(&src.doc_type)
                        .map(|m| m.label.clone())
                        .unwrap_or_else(|| src.doc_type.clone());
                    return Err(Error::validation(format!(
                        "Документ «{}» не можна ввести на підставі документа «{src_label}»",
                        meta.label
                    )));
                }
                let check = ty.based_on_check(self, &src)?;
                Some((src, check))
            }
            None => None,
        };
        self.draft_on_source(ty, &meta, org, source.as_ref().map(|(s, c)| (s, c)), date)
    }

    /// Builds the draft of a type, on a source together with the type's check of it
    /// ([`DocumentType::based_on_check`](crate::document::DocumentType::based_on_check)) or without
    /// a source: the single «на підставі» judgement of `doc.new` and of the menu
    /// `doc.basedOnOption.list`. A check that rejects the source (or waits for the posting of the
    /// source) fails with its reason (1006) before anything is filled; then come the defaults, the
    /// type's `new_draft` and the typed «на підставі» factory (`typed::aggregate::FromBasis`),
    /// whose rejection also makes the menu item unavailable.
    pub(crate) fn draft_on_source(
        &self,
        ty: &dyn crate::document::DocumentType,
        meta: &crate::meta::DocumentTypeMeta,
        org: &Id,
        source: Option<(&Document, &crate::document::BasedOnCheck)>,
        date: Option<NaiveDate>,
    ) -> Result<NewDraft> {
        let app = self.app();
        if let Some((src, check)) = source
            && (!check.available || (check.needs_post && !src.is_posted()))
        {
            let reason = check.reason.clone().unwrap_or_else(|| {
                format!(
                    "Документ «{}» зараз не можна ввести на підставі «{}»",
                    meta.label,
                    self.document_title(&src.id)
                        // saturate: the title only words a business refusal; a failed read of it must not replace the refusal, the type code names the document instead
                        .ok()
                        .flatten()
                        .unwrap_or_else(|| src.doc_type.clone())
                )
            });
            return Err(Error::business(reason));
        }
        let explicit_date = date.is_some();
        let date = match date {
            Some(d) => d,
            None => self.default_document_date(org)?,
        };
        let mut doc = Document::new(&meta.code, *org, date);
        for f in &meta.fields {
            if let Some(d) = &f.default {
                doc.header.insert(f.name.clone(), d.clone());
            }
        }
        for t in &meta.tables {
            doc.tables.insert(t.name.clone(), Vec::new());
        }
        let source = source.map(|(src, _)| src);
        if let Some(src) = source {
            doc.based_on = Some(src.id);
            // The date the caller gives is the date of the draft, «на підставі» just as without a
            // base: the base fills the document but does not move the requested date. A date before
            // a base that the document consumes is rejected on saving and posting (1001 under
            // «Дата», `base_date::errors`), as in the form. Without a date the draft gets the
            // default date, but not earlier than the base (a return is not earlier than its sale),
            // and a type dated by its base (`dated_by_base`, a customs declaration) takes the date
            // of the base. The type's `new_draft` may still set the date the law names for it, with
            // or without a base (a tax invoice takes the date of the first event, a write-off of a
            // count the date of the count, a monthly accrual the last day of its month).
            if !explicit_date && (meta.dated_by_base || doc.date < src.date) {
                doc.date = src.date;
            }
        }
        ty.new_draft(self, &mut doc, source)?;
        // The type's typed «на підставі» factory (`typed::aggregate::FromBasis`) and what it took
        // from the base.
        let take = match source {
            Some(src) => crate::typed::aggregate::fill_from_basis(self, &mut doc, src)?,
            None => None,
        };
        normalize(meta, &mut doc);
        // Field links on everything the draft already has (a counterparty taken from the
        // source → its only contract)
        let filled: Vec<String> = doc
            .header
            .iter()
            .filter(|(_, v)| !(v.is_null() || v.as_str() == Some("")))
            .map(|(k, _)| k.clone())
            .collect();
        let notices = if filled.is_empty() {
            Vec::new()
        } else {
            crate::choice::apply_links_document(self, &mut doc, &filled)?
        };
        crate::document::recalc_with_rules(self, ty, &mut doc)?;
        // Strict input: a draft, a «на підставі» one included, is filled only with the fields of
        // the type; a key that is not a field is a defect of the filling, reported immediately.
        Error::check(crate::meta::unknown_keys::document_errors(app, meta, &doc))?;
        Ok(NewDraft { doc, notices, take })
    }

    /// A document recomputed without saving after the field links of the paths the user
    /// `changed` (`doc.recalculate`, [`WriteCtx::recalc_document_linked`]).
    pub fn draft_recalc(
        &self,
        mut doc: Document,
        changed: &[String],
    ) -> Result<(Document, Vec<FieldError>)> {
        let app = self.app();
        let (ty, meta) = super::registered(app, &doc.doc_type)?;
        let meta = meta.clone();
        normalize(&meta, &mut doc);
        // Fill the metadata defaults that a draft sent without `doc.new` lacks, the same ones its
        // save takes (`save_document_from`).
        let new_header = doc.based_on.is_none() && self.document_opt(&doc.id)?.is_none();
        apply_missing_defaults(&meta, &mut doc, new_header);
        validate_document(self, &meta, &doc, false)?;
        let notices = if changed.is_empty() {
            Vec::new()
        } else {
            crate::choice::apply_links_document(self, &mut doc, changed)?
        };
        if !changed.is_empty() {
            // A base chosen in the field that names it fills the document through its «на підставі»
            // factory (`typed::aggregate::FromBasis`, `AppBuilder::basis_field`).
            crate::typed::aggregate::fill_on_change(self, &mut doc, changed)?;
            // A value typed in a row of a table with «Змінено вручну» sets the flag
            crate::document::fill::mark_changed(ty.filled_tables(), &mut doc, changed);
            ty.fields_changed(self, &mut doc, changed)?;
            // A value derived from a cost object that was removed from a block has lost its source:
            // this uses the types the form names as changed (also for a draft not yet saved) and
            // the stored version of a saved document.
            crate::platform::analytics::doc::clear_dropped_derived(self, &mut doc, changed)?;
            if let Some(old) = self.stored_document_opt(&doc.id)? {
                crate::platform::analytics::doc::clear_left_derived(self, &mut doc, &old)?;
            }
        }
        crate::document::recalc_with_rules(self, ty, &mut doc)?;
        check_document_limits(&meta, &doc)?;
        Ok((doc, notices))
    }

    /// A new unsaved draft copied from the document `id` (`doc.copy`,
    /// [`WriteCtx::copy_document_on`]).
    pub fn draft_copy(&self, id: &Id, date: Option<NaiveDate>) -> Result<Document> {
        let src = self.document(id)?;
        let app = self.app();
        let ty = app.document_type(&src.doc_type)?;
        let date = match date {
            Some(d) => d,
            None => self.default_document_date(&src.org)?,
        };
        let mut doc = Document::new(&src.doc_type, src.org, date);
        doc.header = src.header.clone();
        doc.tables = src.tables.clone();
        doc.comment = src.comment.clone();
        // A body saved by an earlier version may hold keys that are not fields; the copy is a new
        // document with the fields only (strict input).
        if let Some(meta) = app.document_meta(&src.doc_type) {
            crate::meta::unknown_keys::drop_document_keys(app, meta, &mut doc, None);
        }
        ty.on_copy(self, &mut doc, &src)?;
        crate::document::recalc_with_rules(self, ty, &mut doc)?;
        Ok(doc)
    }
}

impl WriteCtx<'_> {
    pub(crate) fn require_org(&self, org: &Id) -> Result<()> {
        self.read().require_org(org)
    }

    /// A new unsaved draft (`doc.new`), optionally «на підставі» another document, dated
    /// [`ReadCtx::default_document_date`].
    pub fn new_document(
        &mut self,
        doc_type: &str,
        org: &Id,
        based_on: Option<AnyDocRef>,
    ) -> Result<Document> {
        self.new_document_on(doc_type, org, based_on, None)
    }

    /// [`WriteCtx::new_document`] with an explicit date of the draft (`None` means the default
    /// date). The type's `new_draft` may still adjust it.
    pub fn new_document_on(
        &mut self,
        doc_type: &str,
        org: &Id,
        based_on: Option<AnyDocRef>,
        date: Option<NaiveDate>,
    ) -> Result<Document> {
        Ok(self.new_document_linked(doc_type, org, based_on, date)?.doc)
    }

    /// [`WriteCtx::new_document_on`] that also returns what the field links of the choice
    /// parameters did to the draft (`choiceNotices` of `doc.new`). Entering «на підставі» first
    /// calls [`DocumentType::based_on_check`](crate::document::DocumentType::based_on_check): an
    /// unavailable type, or an unposted source of a type that needs a posted one, fails with the
    /// check's reason (1006).
    pub fn new_document_linked(
        &mut self,
        doc_type: &str,
        org: &Id,
        based_on: Option<AnyDocRef>,
        date: Option<NaiveDate>,
    ) -> Result<NewDraft> {
        self.read().draft_new(doc_type, org, based_on, date)
    }

    /// Recomputes a document without saving (`doc.recalculate`).
    pub fn recalc_document(&mut self, doc: Document) -> Result<Document> {
        Ok(self.recalc_document_linked(doc, &[])?.0)
    }

    /// [`WriteCtx::recalc_document`] after the field links of the paths the user `changed`
    /// (`doc.recalculate {changed}`): dependent fields that no longer satisfy their strict
    /// conditions are cleared, blank ones are filled; returns what was done. The type's `fill` runs
    /// after the links and may overwrite what they filled.
    pub fn recalc_document_linked(
        &mut self,
        doc: Document,
        changed: &[String],
    ) -> Result<(Document, Vec<FieldError>)> {
        self.read().draft_recalc(doc, changed)
    }

    /// Saves a document (`doc.save`); posts it when `post` is set or when it is already
    /// posted (saving a posted document reposts it).
    pub fn save_document(&mut self, input: Document, post: bool) -> Result<Document> {
        Ok(self.save_document_noticed(input, post)?.0)
    }

    /// [`WriteCtx::save_document`] that also returns what the user is told about the fields the
    /// save filled itself (`choiceNotices` of `doc.save`: a blank contract got the «Основний
    /// договір» of the counterparty, [`crate::meta::FieldMeta::fill_on_save`]).
    pub fn save_document_noticed(
        &mut self,
        input: Document,
        post: bool,
    ) -> Result<(Document, Vec<FieldError>)> {
        self.save_document_from(input, post, None)
    }

    /// [`WriteCtx::save_document`] that records the version it restores.
    fn save_document_from(
        &mut self,
        input: Document,
        post: bool,
        restored_from: Option<i64>,
    ) -> Result<(Document, Vec<FieldError>)> {
        let app = self.app();
        let (ty, meta) = super::registered(app, &input.doc_type)?;
        let meta = meta.clone();
        let mut doc = input;
        normalize(&meta, &mut doc);
        self.require_org(&doc.org)?;
        let existing = self.stored_document_opt(&doc.id)?;
        // The defaults of the metadata, as `doc.new` gives them, for a document saved through the
        // API without `doc.new` (a constant default is declared, not filled by the type «when
        // blank»). They apply to a header field missing from the input of a new document and a
        // column missing from a row: a missing key, not one given blank (for a «на підставі» draft
        // the factory decides the header, and a blank it left is intentional).
        let new_header = existing.is_none() && doc.based_on.is_none();
        apply_missing_defaults(&meta, &mut doc, new_header);
        match &existing {
            Some(old) => {
                if old.doc_type != doc.doc_type {
                    return Err(Error::validation(
                        "Не можна змінити тип збереженого документа",
                    ));
                }
                if doc.version != old.version {
                    return Err(self.document_conflict(old, doc.version)?);
                }
                self.check_document_period_open(old)?;
                let moved_to_another_year = old.date.year() != doc.date.year();
                let number = doc.number.trim();
                if number.is_empty() {
                    // In another year an empty field asks for the next free number.
                    if !moved_to_another_year {
                        doc.number = old.number.clone();
                    }
                } else if moved_to_another_year
                    && number == old.number.trim()
                    && self
                        .document_with_number(
                            &doc.org,
                            &doc.doc_type,
                            doc.date.year(),
                            number,
                            Some(AnyDocRef(doc.id)),
                        )?
                        .is_some()
                {
                    // The form shows the number as text: moving a document to a year where its
                    // number is taken must not end in an error the accountant cannot fix.
                    doc.number.clear();
                }
                if doc.seq == 0 {
                    doc.seq = old.seq;
                }
                doc.status = old.status;
                doc.deletion_mark = old.deletion_mark;
            }
            None => {
                doc.status = DocStatus::Draft;
                doc.deletion_mark = false;
                doc.version = 0;
            }
        }
        // Strict input: a key that is not a field of the type is rejected along with the other
        // field errors. Unknown keys held by a body that an earlier version saved are dropped:
        // those of the stored version (the client sends back what it read), and every one of a
        // restored version (`crate::meta::unknown_keys`).
        let stored = existing.as_ref().filter(|_| restored_from.is_none());
        if existing.is_some() || restored_from.is_some() {
            crate::meta::unknown_keys::drop_document_keys(app, &meta, &mut doc, stored);
        }
        let unknown = crate::meta::unknown_keys::document_errors(app, &meta, &doc);
        // Every field rejection below returns all the field errors together (code 1001):
        // [`WriteCtx::all_field_errors`] runs every check of the save once more on a probe without
        // the values the generic validation rejected, for drafts and postings alike.
        let will_post = post || existing.as_ref().is_some_and(Document::is_posted);
        let refusal = SaveRefusal {
            ty,
            meta: &meta,
            existing: existing.as_ref(),
            unknown: &unknown,
            post: will_post,
        };
        // The type reads the day the document is booked on from its fields
        // (`DocumentType::booked_on`: the date of the notice of a debt offset). A field it cannot
        // read is a field error, reported with the others; a closed period is returned as it is.
        self.check_document_period_open(&doc)
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        let checks = store::perf::span("save:checks");
        with_unknown(
            &unknown,
            validate_document(&self.read(), &meta, &doc, false),
        )
        .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // `readOnlyWhen` freezes header fields of the stored version (crate::field_states).
        if let Some(old) = &existing {
            Error::check(crate::field_states::read_only_errors(
                &meta.fields,
                &old.header,
                &doc.header,
                "",
            ))
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        // A new value an open list does not offer to the organization.
        crate::field_states::hidden_value_errors(
            &self.read(),
            Some(&doc.org),
            doc.date,
            &meta.fields,
            existing.as_ref().map(|o| &o.header),
            &doc.header,
            "",
        )
        .and_then(Error::check)
        .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A value that does not fit the form (`EnumValue::when`): the header and the rows.
        Error::check(form_misfits(&meta, &doc, existing.as_ref()))
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A value the caller may not choose (`EnumValue::requires`).
        crate::platform::meta::value_access::check_write(&self.read(), &meta.fields, &doc.header)?;
        self.based_on_errors(&doc)
            .and_then(Error::check)
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A «на підставі» document is on the same side as its base.
        crate::platform::meta::base_side::errors(&self.read(), &meta, &doc)
            .and_then(Error::check)
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A document that consumes its base is not dated before it. This checks drafts; a posting
        // reports it with the other errors (`validate_document`).
        if !will_post {
            crate::platform::meta::base_date::errors(&self.read(), &meta, &doc)
                .and_then(Error::check)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        // The layer above fills its blank fields on saving (the contract with the «Основний
        // договір» of the counterparty) before the recalculation that reads them.
        let notices = crate::document::fill_on_save(self, &meta, &mut doc)
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        if doc.seq == 0 {
            doc.seq = self.next_counter("doc_seq")?;
        }
        if doc.number.trim().is_empty() {
            doc.number = self.next_number(
                &doc.org,
                &doc.doc_type,
                doc.date.year(),
                &meta.number_prefix,
            )?;
        }
        doc.number = doc.number.trim().to_string();
        // Only a new or changed number is checked. Organization, number and year are the key of the
        // UNIQUE index `pri_core_documents__ix_number_unique`, so a document moved to another
        // organization is checked against that organization.
        if !same_number(existing.as_ref(), &doc) {
            self.check_number_free(&doc)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        drop(checks);
        // The recalculation that is saved records the traces of what it explains, checked against
        // the document here.
        let traces = ExplainSink::new(Origin::Recalc);
        // The norms that the saved recalculation reads (its figures, such as the taxes of a
        // payroll, are what the posting carries) and those the posting reads are recorded as used
        // by the month of the document; `doc.recalculate` of the form records nothing.
        let usage = NormUsage::begin(doc.org, kernel::Period::of(doc.date));
        // Computes what the type takes from the history only when the document is saved (the number
        // of a tax invoice in its month, a plan of a correction). This runs before the
        // recalculation, so `fill` and the rules compute over it, and it never runs in a form.
        store::perf::span_with("save:fill_on_save", &doc.doc_type)
            .run(|| ty.fill_on_save(&self.read().with_explain(&traces), &mut doc))
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A value derived from a cost object the accountant took away has no source.
        if let Some(old) = &existing {
            crate::platform::analytics::doc::clear_left_derived(&self.read(), &mut doc, old)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        store::perf::span_with("save:recalc", &doc.doc_type)
            .run(|| {
                crate::document::recalc_with_rules(&self.read().with_explain(&traces), ty, &mut doc)
            })
            .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        check_document_limits(&meta, &doc).map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        // A side the recalculation derives from another field (a read-only field with `fill_from`,
        // `base_side::edited_through`) is known only now.
        if meta.base_sides.iter().any(|s| s.derived(&meta)) {
            crate::platform::meta::base_side::errors(&self.read(), &meta, &doc)
                .and_then(Error::check)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        // The mirror rule: a base keeps its side while posted documents entered on it rely on it
        // (checked on the recalculated document, since a side may be computed from another field).
        if let Some(old) = &existing {
            crate::platform::meta::base_side::reverse_errors(&self.read(), &meta, old, &doc)
                .and_then(Error::check)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
            // The mirror rule: a base is not moved past the posted documents that consume it.
            crate::platform::meta::base_date::reverse_errors(&self.read(), old, &doc)
                .and_then(Error::check)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }
        let explain = store::perf::span("save:explanations")
            .run(|| self.prepare_explanations(ty, &doc, existing.as_ref(), &traces))?;
        // A document that is never posted (an invoice to a customer, an inventory count) has no
        // posting that would reject a value its field does not offer, so its strict choice
        // conditions are errors on saving (a bank account in a currency other than that of the
        // invoice's contract).
        if !meta.postable {
            unposted_choice_errors(&self.read(), &doc)
                .and_then(Error::check)
                .map_err(|e| self.all_field_errors(&refusal, &doc, e))?;
        }

        // The row must exist before movements reference it.
        if existing.is_some() {
            self.update_document_row(&doc)?;
        } else {
            self.insert_document_row(&doc)?;
        }
        let was_posted = existing.as_ref().is_some_and(Document::is_posted);
        let action = if post || was_posted {
            self.transition(&mut doc, Transition::Post)?;
            DocVersionAction::Post
        } else {
            DocVersionAction::Save
        };
        usage.finish(self)?;
        let posted = action == DocVersionAction::Post;
        let entry = match (&existing, posted) {
            (None, true) => "POST",
            (None, false) => "CREATE",
            (Some(_), true) if was_posted => "REPOST",
            (Some(_), _) => action.code(),
        };
        let entry = if restored_from.is_some() {
            "RESTORE_VERSION"
        } else {
            entry
        };
        let mut details = json!({});
        if let Some(n) = restored_from {
            details["restoredFrom"] = json!(n);
        }
        self.seal(
            &mut doc,
            Seal {
                version_action: action,
                restored_from,
                entry,
                old: existing.as_ref(),
                details,
                notify: if posted { "POSTED" } else { "SAVED" },
                explain,
            },
        )?;
        Ok((doc, notices))
    }

    /// The response of a save rejected by a check of its fields (`refused`): all the errors of the
    /// fields at once (code 1001). The checks of the save stop at their first rejection, and the
    /// recalculation and the type's own rules read the values strictly, so without this the
    /// accountant would fix the fields of one rejection and see the rules of the type only on the
    /// next save. Every check of the save runs once more ([`Self::field_errors_of`]); the messages
    /// of `refused` stay, one message per field, in the order of the document. A rejection of
    /// another kind (a closed period, a missing right, a failure of the program) is returned as it
    /// is, and so is a failure of the program while the checks run again.
    fn all_field_errors(&self, s: &SaveRefusal<'_>, doc: &Document, refused: Error) -> Error {
        if !matches!(refused, Error::Validation { .. }) {
            return refused;
        }
        match self.field_errors_of(s, doc) {
            Ok(found) => {
                // One message per field: the first check that named it.
                let mut messages: Vec<FieldError> = Vec::new();
                for m in found {
                    if !messages.iter().any(|g| g.field == m.field) {
                        messages.push(m);
                    }
                }
                rows_in_field_order(
                    s.meta,
                    with_type_errors(Error::Validation { messages }, Err(refused)),
                )
            }
            Err(failure) => failure,
        }
    }

    /// Runs every check of a save of `doc`, in the order of the save, and collects the messages of
    /// all of them ([`Self::all_field_errors`]). The generic validation judges the document as
    /// typed; every other check judges a probe without the values it rejected
    /// ([`super::pipeline::without_refused`]). A rule that reads a rejected field sees it blank, as
    /// in a draft where it is not filled, so it is skipped without a false error about the rejected
    /// value (the message of that field is the generic one, first and once). The recalculation with
    /// the type's own rules ([`crate::document::recalc_with_rules`]) runs on the probe. Once it
    /// succeeds, the checks of the recalculated document run and, when the save posts, the rules of
    /// the posting (`validate_document` with the required fields, the type's
    /// [`crate::typed::aggregate::document_rules`], `requiredWhen`). A check that rejects the probe
    /// for something other than its fields (a reference not found, a business rule) cannot judge it
    /// without the rejected values and adds nothing; a failure of the program is returned.
    fn field_errors_of(&self, s: &SaveRefusal<'_>, doc: &Document) -> Result<Vec<FieldError>> {
        let read = self.read();
        let meta = s.meta;
        let mut out = Vec::new();
        let generic = with_unknown(s.unknown, validate_document(&read, meta, doc, false));
        let mut probe = doc.clone();
        if let Err(refused) = &generic {
            without_refused(&mut probe, refused);
        }
        probe_messages(&mut out, generic)?;
        if let Some(old) = s.existing {
            out.extend(crate::field_states::read_only_errors(
                &meta.fields,
                &old.header,
                &probe.header,
                "",
            ));
        }
        probe_messages(
            &mut out,
            crate::field_states::hidden_value_errors(
                &read,
                Some(&probe.org),
                probe.date,
                &meta.fields,
                s.existing.map(|o| &o.header),
                &probe.header,
                "",
            )
            .and_then(Error::check),
        )?;
        probe_messages(
            &mut out,
            Error::check(form_misfits(meta, &probe, s.existing)),
        )?;
        probe_messages(
            &mut out,
            self.based_on_errors(&probe).and_then(Error::check),
        )?;
        probe_messages(
            &mut out,
            crate::platform::meta::base_side::errors(&read, meta, &probe).and_then(Error::check),
        )?;
        if !s.post {
            probe_messages(
                &mut out,
                crate::platform::meta::base_date::errors(&read, meta, &probe)
                    .and_then(Error::check),
            )?;
        }
        if !probe.number.trim().is_empty() {
            probe.number = probe.number.trim().to_string();
            if !same_number(s.existing, &probe) {
                probe_messages(&mut out, self.check_number_free(&probe))?;
            }
        }
        let recalculated = probe_messages(
            &mut out,
            crate::document::recalc_with_rules(&read, s.ty, &mut probe),
        )?;
        if recalculated {
            probe_messages(&mut out, check_document_limits(meta, &probe))?;
            if meta.base_sides.iter().any(|b| b.derived(meta)) {
                probe_messages(
                    &mut out,
                    crate::platform::meta::base_side::errors(&read, meta, &probe)
                        .and_then(Error::check),
                )?;
            }
            if let Some(old) = s.existing {
                probe_messages(
                    &mut out,
                    crate::platform::meta::base_side::reverse_errors(&read, meta, old, &probe)
                        .and_then(Error::check),
                )?;
                probe_messages(
                    &mut out,
                    crate::platform::meta::base_date::reverse_errors(&read, old, &probe)
                        .and_then(Error::check),
                )?;
            }
            if !meta.postable {
                probe_messages(
                    &mut out,
                    unposted_choice_errors(&read, &probe).and_then(Error::check),
                )?;
            }
            if s.post {
                probe_messages(
                    &mut out,
                    with_unknown(s.unknown, validate_document(&read, meta, &probe, true)),
                )?;
                probe_messages(
                    &mut out,
                    crate::field_states::with_required_when(
                        meta,
                        &probe,
                        crate::typed::aggregate::document_rules(&read, s.ty, &probe).map(|_| ()),
                    ),
                )?;
            }
        }
        Ok(out)
    }

    /// The error of a base (`basedOn`) that is not found.
    fn based_on_errors(&self, doc: &Document) -> Result<Vec<FieldError>> {
        Ok(match &doc.based_on {
            Some(b) if self.document_opt(b)?.is_none() => {
                vec![FieldError::new("basedOn", "Документ-підставу не знайдено")]
            }
            Some(_) | None => Vec::new(),
        })
    }

    /// The record of a change of a document in the journal:
    /// `{type, number, date, status}`, the summary of the change against `old` and, for a
    /// repost, whether the content changed.
    pub(crate) fn document_entry(
        &mut self,
        doc: &Document,
        action: &str,
        old: Option<&Document>,
        mut details: Value,
    ) -> Result<()> {
        details["type"] = json!(doc.doc_type);
        details["number"] = json!(doc.number);
        details["date"] = json!(doc.date);
        details["status"] = json!(doc.status.code());
        if let Some(old) = old {
            let d = crate::audit::diff::diff_documents(
                &self.read(),
                old,
                doc,
                Default::default(),
                Default::default(),
            )?;
            let mut tables = serde_json::Map::new();
            for t in &d.tables {
                tables.insert(
                    t.table.clone(),
                    json!({"added": t.added, "removed": t.removed, "changed": t.changed}),
                );
            }
            details["summary"] = json!({"fields": d.fields.len(), "tables": tables});
            let content_changed =
                !(d.fields.is_empty() && d.tables.is_empty() && d.totals.is_empty());
            details["contentChanged"] = json!(content_changed);
        }
        let label = self.document_label(doc);
        self.audit_entry(crate::audit::AuditEntry {
            action,
            entity: crate::audit::AuditEntity::Document.into(),
            entity_id: doc.id.to_string(),
            object_type: doc.doc_type.clone(),
            label,
            org: Some(doc.org),
            version: Some(doc.version),
            details,
        })
    }

    /// The conflict error of a stale form (1005): who saved the newer version and when.
    fn document_conflict(&self, current: &Document, yours: i64) -> Result<Error> {
        let last = crate::audit::diff::last_doc_version(&self.read(), &current.id)?;
        let (by, at, action) = match &last {
            Some(v) => (v.user_id, v.changed_at.clone(), v.action.clone()),
            None => (None, String::new(), "SAVE".to_string()),
        };
        crate::audit::diff::conflict_error(
            &self.read(),
            &crate::audit::diff::StaleForm {
                entity: "document",
                id: &current.id,
                label: &self.document_label(current),
                current: current.version,
                yours,
                by,
                at: &at,
                action: &action,
            },
        )
    }

    /// «Змінити номер»: changes the number of a stored document to `number`, the number of its
    /// paper original made earlier (a cash receipt order of the journal КО-3, Положення НБУ № 148
    /// п. 33 розд. III). It is an explicit change that the journal of changes records as a new
    /// version (Закон № 996-XIV ст. 9 ч. 7: no unnoticed correction of a primary document). It goes
    /// through the same pipeline as `doc.save`: the number is checked to be free in the type, the
    /// organization and the year ([`Self::check_number_free`]), a closed period is rejected, a
    /// posted document is reposted. `expected` is the version of the form (1005 if another user has
    /// saved the document since).
    pub fn set_document_number(
        &mut self,
        id: &Id,
        number: &str,
        expected: i64,
    ) -> Result<Document> {
        let current = self.stored_document(id)?;
        if current.version != expected {
            return Err(self.document_conflict(&current, expected)?);
        }
        let number = number.trim();
        if number.is_empty() {
            return Err(Error::field(
                "number",
                format!("Вкажіть новий {}", crate::meta::NUMBER_LABEL.to_lowercase()),
            ));
        }
        if number == current.number.trim() {
            return Err(Error::field(
                "number",
                format!("Документ уже має номер «{number}»"),
            ));
        }
        let post = current.is_posted();
        let mut doc = current;
        doc.number = number.to_string();
        self.save_document(doc, post)
    }

    /// Restores the content of version `version` of a document as a new version
    /// (`doc.version.restore`): the number, date, header, tables, comment and base document of the
    /// old version are applied to the current one and saved as usual (a posted document is
    /// reposted; a closed period is error 1002).
    pub fn restore_document_version(
        &mut self,
        id: &Id,
        version: i64,
        expected: i64,
    ) -> Result<Document> {
        let current = self.stored_document(id)?;
        if current.version != expected {
            return Err(self.document_conflict(&current, expected)?);
        }
        let old = crate::audit::diff::load_doc_version(&self.read(), id, version)?;
        if version == current.version {
            return Err(Error::business("Ця версія вже поточна"));
        }
        if current.deletion_mark {
            return Err(Error::business(
                "Документ позначено на вилучення. Спершу зніміть позначку на вилучення",
            ));
        }
        let mut doc = current.clone();
        doc.number = old.number;
        doc.date = old.date;
        doc.header = old.header;
        doc.tables = old.tables;
        doc.comment = old.comment;
        doc.based_on = old.based_on;
        self.save_document_from(doc, false, Some(version))
            .map(|(doc, _)| doc)
            .map_err(|e| {
                // Only the field errors are changed to say which version failed; any other error
                // passes through unchanged.
                let Error::Validation { messages } = e else {
                    return e;
                };
                Error::Validation {
                    messages: messages
                        .into_iter()
                        .map(|m| {
                            crate::error::FieldError::new(
                                m.field,
                                format!("Версію {version} не можна відновити: {}", m.message),
                            )
                        })
                        .collect(),
                }
            })
    }

    /// A number must not repeat within a document type, an organization and a calendar year (п. 39
    /// розд. IV Положення НБУ № 148 for cash documents, **unverified**). This check gives the
    /// accountant a message; it holds under the write lock of the call, and the UNIQUE index
    /// `pri_core_documents__ix_number_unique` (the base schema of the core) guards the rule.
    fn check_number_free(&self, doc: &Document) -> Result<()> {
        let year = doc.date.year();
        match self.document_with_number(
            &doc.org,
            &doc.doc_type,
            year,
            &doc.number,
            Some(AnyDocRef(doc.id)),
        )? {
            None => Ok(()),
            Some(date) => Err(Error::field(
                "number",
                format!(
                    "{} «{}» уже має інший документ цього виду за {year} рік (від {}). Вкажіть інший номер",
                    crate::meta::NUMBER_LABEL,
                    doc.number,
                    kernel::format_date_ua(date),
                ),
            )),
        }
    }

    /// Posts (or reposts) a saved document (`doc.post`).
    pub fn post_document(&mut self, id: &Id) -> Result<Document> {
        Ok(self.post_document_noticed(id)?.0)
    }

    /// [`WriteCtx::post_document`] that also returns the notices about the blank fields it filled:
    /// a draft stored with a still blank contract gets the «Основний договір» when it is posted
    /// from the journal, as a save would give it.
    pub fn post_document_noticed(&mut self, id: &Id) -> Result<(Document, Vec<FieldError>)> {
        let mut doc = self.stored_document(id)?;
        // A damaged stored value: posting is rejected with the field named (1010: the parameters of
        // the call are fine); the accountant fixes it in the form and posts.
        crate::document::damage::ensure_intact(&self.read(), &doc)?;
        // Likewise, a draft saved before its base changed side is not posted silently.
        if let Some(meta) = self.app().document_meta(&doc.doc_type) {
            Error::check(crate::platform::meta::base_side::errors(
                &self.read(),
                meta,
                &doc,
            )?)?;
            // A value the caller may not choose (`EnumValue::requires`): posting a draft that
            // another user saved does not get past the permission either.
            crate::platform::meta::value_access::check_write(
                &self.read(),
                &meta.fields,
                &doc.header,
            )?;
        }
        let before = doc.clone();
        // Fill the blank fields a save would fill (the «Основний договір» has no prices or currency
        // of its own, so the recalculation of the draft stands), but only for a draft: a posted
        // document passed its checks with the fields it has, and a repost (`repost_range` after a
        // backdated change) neither fills them nor pays for the choice conditions of every blank
        // field.
        let notices = match self.app().document_meta(&doc.doc_type).cloned() {
            Some(meta) if !before.is_posted() => {
                crate::document::fill_on_save(self, &meta, &mut doc)?
            }
            _ => Vec::new(),
        };
        self.transition(&mut doc, Transition::Post)?;
        let action = if before.is_posted() { "REPOST" } else { "POST" };
        self.seal(
            &mut doc,
            Seal {
                version_action: DocVersionAction::Post,
                restored_from: None,
                entry: action,
                old: Some(&before),
                details: json!({}),
                notify: "POSTED",
                explain: SetWrite::Carry,
            },
        )?;
        Ok((doc, notices))
    }

    /// Unposts a document (`doc.unpost`): removes all its movements.
    pub fn unpost_document(&mut self, id: &Id) -> Result<Document> {
        let mut doc = self.stored_document(id)?;
        if !self.transition(&mut doc, Transition::Unpost)? {
            return Ok(doc);
        }
        self.seal(
            &mut doc,
            Seal {
                version_action: DocVersionAction::Unpost,
                restored_from: None,
                entry: "UNPOST",
                old: None,
                details: json!({}),
                notify: "UNPOSTED",
                explain: SetWrite::Carry,
            },
        )?;
        Ok(doc)
    }

    /// Sets or clears the deletion mark (`doc.markDeleted`); a posted document is unposted first.
    pub fn mark_document_deleted(&mut self, id: &Id, mark: bool) -> Result<Document> {
        let mut doc = self.stored_document(id)?;
        let was_posted = doc.is_posted();
        if !self.transition(&mut doc, Transition::MarkDeleted(mark))? {
            return Ok(doc);
        }
        self.seal(
            &mut doc,
            Seal {
                version_action: if mark {
                    DocVersionAction::MarkDeleted
                } else {
                    DocVersionAction::UnmarkDeleted
                },
                restored_from: None,
                entry: if mark {
                    "MARK_DELETED"
                } else {
                    "UNMARK_DELETED"
                },
                old: None,
                details: json!({"wasPosted": was_posted}),
                notify: if mark { "DELETED" } else { "UNDELETED" },
                explain: SetWrite::Carry,
            },
        )?;
        Ok(doc)
    }

    /// A new unsaved draft copied from a document (`doc.copy`), dated like `doc.new`.
    pub fn copy_document(&mut self, id: &Id) -> Result<Document> {
        self.copy_document_on(id, None)
    }

    /// [`WriteCtx::copy_document`] with the date of the copy (`doc.copy {date}`: the working date
    /// of the client); `None` means the default date of a new draft.
    pub fn copy_document_on(&mut self, id: &Id, date: Option<NaiveDate>) -> Result<Document> {
        self.read().draft_copy(id, date)
    }

    /// Replaces the header, tables and totals of a stored *system* document (`meta.system`,
    /// e.g. `month_closing`) without reposting it: movements written for it by other sources
    /// (closing steps) stay in place. Records a `save` version and a `notify.changed`.
    pub(crate) fn update_system_document_body(
        &mut self,
        id: &Id,
        header: Row,
        tables: IndexMap<String, Vec<Row>>,
        totals: Row,
    ) -> Result<Document> {
        let mut doc = self.stored_document(id)?;
        let meta = self
            .app()
            .document_meta(&doc.doc_type)
            .cloned()
            .ok_or_else(|| {
                Error::internal(format!("тип документа «{}» не зареєстровано", doc.doc_type))
            })?;
        if !meta.system {
            return Err(Error::business(format!(
                "Документ «{}» змінюється лише записом із перепроведенням",
                meta.label
            )));
        }
        doc.header = header;
        doc.tables = tables;
        doc.totals = totals;
        normalize(&meta, &mut doc);
        validate_document(&self.read(), &meta, &doc, false)?;
        let before = self.stored_document(id)?;
        self.seal(
            &mut doc,
            Seal {
                version_action: DocVersionAction::Save,
                restored_from: None,
                entry: "SYSTEM_UPDATE",
                old: Some(&before),
                details: json!({}),
                notify: "CHANGED",
                // The body changed without a recalculation: the version has no set.
                explain: SetWrite::Nothing,
            },
        )?;
        Ok(doc)
    }

    /// Reposts all posted documents of an organization in `from..=to` in moment order
    /// (`doc.repost`). Failures are collected; each document is reposted in its own savepoint.
    /// System document types are skipped. A document whose type the build does not register (the
    /// type was renamed in the code, or its module left out) rejects the whole repost with a list
    /// of such documents (1006): skipping it would report the period as reposted, and
    /// `integrity.repost.start` as clean, when it was not.
    pub(crate) fn repost_range(
        &mut self,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Result<RepostResult> {
        self.read().repost_count(org, from, to)?;
        let mut result = RepostResult::default();
        let mut after = None;
        loop {
            match self.repost_part(org, from, to, after, &mut result, &|_| false)? {
                Some(next) => after = Some(next),
                None => return Ok(result),
            }
        }
    }

    /// Reposts one part of the posted documents of `org` from `from` to `to` in timeline order
    /// (`doc.repost`, a step of its task): the documents after `after`, until `enough` returns true
    /// for the count reposted in this part (asked before each but the first). The errors of
    /// documents go to `result`; a lost transaction or a busy lock ends the part (`?`). `Some` is
    /// where the next part begins, `None` means the range is done. System documents (the closing)
    /// are not reposted: their modules rebuild them. The documents are read one page of moments at
    /// a time ([`ReadCtx::repost_page`]), so a part reads what it reposts, not the rest of the
    /// range.
    pub(crate) fn repost_part(
        &mut self,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        mut after: Option<RepostAfter>,
        result: &mut RepostResult,
        enough: &dyn Fn(usize) -> bool,
    ) -> Result<Option<RepostAfter>> {
        let app = self.app();
        let mut here = 0;
        loop {
            let page = self.read().repost_page(org, from, to, after)?;
            let full = page.len() >= REPOST_PAGE;
            for (id, doc_type, moment) in page {
                if here > 0 && enough(here) {
                    return Ok(after);
                }
                after = Some(moment);
                if app.document_meta(&doc_type).is_none_or(|m| m.system) {
                    continue;
                }
                here += 1;
                let began = std::time::Instant::now();
                let posted = self.try_savepoint(|ctx| ctx.post_document(&id));
                // A step covers at least one document, and the most expensive one is named if the
                // step held too long. A document is data of the database, so it is named in the
                // server log, not in `/health` (it is no part of a demo template).
                crate::platform::steps::note_unit(began.elapsed(), None, || {
                    let label = app
                        .document_meta(&doc_type)
                        // saturate: a type the build does not register is named by its code
                        .map_or(doc_type.as_str(), |m| m.label.as_str());
                    format!("«{label}» від {} ({id})", moment.date)
                });
                // A lost transaction ends the repost (`?`): the list is of the documents' errors.
                match posted? {
                    Ok(_) => result.reposted += 1,
                    // A busy lock is not an error of the document.
                    Err(e @ Error::Busy { .. }) => return Err(e),
                    Err(e) => result.errors.push(RepostError {
                        id,
                        message: e.to_string(),
                    }),
                }
            }
            if !full {
                return Ok(None);
            }
        }
    }
}

impl ReadCtx<'_> {
    /// The documents a repost of `org` from `from` to `to` reposts; refused (1006
    /// `UNREGISTERED_DOCUMENT_TYPES`) when a posted document of the range has a type the build
    /// does not register.
    pub(crate) fn repost_count(&self, org: &Id, from: NaiveDate, to: NaiveDate) -> Result<u64> {
        let docs = self.all_documents(&crate::document::DocFilter {
            org: Some(*org),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            ascending: true,
            ..Default::default()
        })?;
        let app = self.app();
        let unregistered: Vec<&Document> = docs
            .iter()
            .filter(|d| app.document_meta(&d.doc_type).is_none())
            .collect();
        if !unregistered.is_empty() {
            return Err(unregistered_types_refusal(&unregistered));
        }
        let reposted = docs
            .iter()
            .filter(|d| app.document_meta(&d.doc_type).is_some_and(|m| !m.system))
            .count();
        // saturate: a count of documents never reaches u64::MAX
        Ok(u64::try_from(reposted).unwrap_or(u64::MAX))
    }
}

/// The number of documents a part of a repost reads at once.
const REPOST_PAGE: usize = 256;

impl ReadCtx<'_> {
    /// The next page of the posted documents of `org` from `from` to `to` after the moment `after`
    /// (`None` starts from `from`), in moment order: id, type and moment, at most [`REPOST_PAGE`].
    fn repost_page(
        &self,
        org: &Id,
        from: NaiveDate,
        to: NaiveDate,
        after: Option<RepostAfter>,
    ) -> Result<Vec<(Id, String, RepostAfter)>> {
        // saturate: no document passed yet: from the first day of the range
        let (date, seq) = after.map_or((from, i64::MIN), |a| (a.date, a.seq));
        let mut stmt = self.conn().prepare_cached(
            "SELECT id, type, date, seq FROM pri_core_documents \
             WHERE org_id = ?1 AND status = ?2 AND date <= ?3 AND date >= ?4 \
               AND (date > ?4 OR seq > ?5) \
             ORDER BY date, seq LIMIT ?6",
        )?;
        let rows = stmt.query_map(
            rusqlite::params![
                org,
                DocStatus::Posted.code(),
                to.to_string(),
                date.to_string(),
                seq,
                // saturate: a page of 256 fits i64
                i64::try_from(REPOST_PAGE).unwrap_or(i64::MAX)
            ],
            |r| {
                Ok((
                    r.get::<_, Id>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            },
        )?;
        rows.map(|r| {
            let (id, doc_type, date, seq) = r?;
            let date = kernel::parse_date(&date)
                .map_err(|e| Error::internal(format!("документ {id}: дата «{date}»: {e}")))?;
            Ok((id, doc_type, RepostAfter { date, seq }))
        })
        .collect()
    }
}

/// Where a repost of a range is: the last document passed, by its moment (`date`, `seq`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepostAfter {
    pub date: NaiveDate,
    pub seq: i64,
}

/// How many documents of one unregistered type the refusal of a repost names in its text (all
/// of them are in `data.documents`).
const UNREGISTERED_SHOWN: usize = 5;

/// The rejection of a repost that covers documents whose type the build does not register (1006,
/// `data.kind` = `UNREGISTERED_DOCUMENT_TYPES`): each stored type code with the count of its
/// documents and the first of them by number and date (a title needs the type's label, which no
/// module gives); `data.documents` lists every one with its id.
fn unregistered_types_refusal(docs: &[&Document]) -> Error {
    let mut by_type: IndexMap<&str, Vec<&Document>> = IndexMap::new();
    for d in docs {
        by_type.entry(d.doc_type.as_str()).or_default().push(d);
    }
    let types: Vec<String> = by_type
        .iter()
        .map(|(code, docs)| {
            let mut shown: Vec<String> = docs
                .iter()
                .take(UNREGISTERED_SHOWN)
                .map(|d| format!("№ {} від {}", d.number, d.date.format("%d.%m.%Y")))
                .collect();
            if let Some(rest) = docs
                .len()
                .checked_sub(UNREGISTERED_SHOWN)
                .filter(|n| *n > 0)
            {
                shown.push(format!("і ще {rest}"));
            }
            format!("«{code}» — {} шт. ({})", docs.len(), shown.join(", "))
        })
        .collect();
    let documents: Vec<Value> = docs
        .iter()
        .map(|d| json!({"id": d.id, "type": d.doc_type, "number": d.number, "date": d.date}))
        .collect();
    Error::refused(
        format!(
            "Перепроведення неможливе: у періоді є документи типів, яких немає в програмі (тип \
             перейменовано або модуль не входить до програми): {}. Поверніть тип або модуль до \
             програми і повторіть перепроведення",
            types.join("; ")
        ),
        json!({"kind": "UNREGISTERED_DOCUMENT_TYPES", "documents": documents}),
    )
}

/// A new unsaved draft ([`WriteCtx::new_document_linked`]).
pub struct NewDraft {
    pub doc: Document,
    /// What the field links of the choice parameters did to the draft (`choiceNotices`).
    pub notices: Vec<FieldError>,
    /// What the «на підставі» factory took from the base: its remainder or the whole base
    /// (`basedOnTake`). `None` if there is no base or no factory for it.
    pub take: Option<crate::document::fill::Take>,
}

/// What a refused save of a document is checked with once more ([`WriteCtx::all_field_errors`]).
struct SaveRefusal<'s> {
    ty: &'s dyn crate::document::DocumentType,
    meta: &'s crate::meta::DocumentTypeMeta,
    /// The stored version; `None` for a new document.
    existing: Option<&'s Document>,
    /// The errors of the input keys that are not fields of the type (strict input).
    unknown: &'s [FieldError],
    /// Whether the save posts (with posting, or a save of a posted document).
    post: bool,
}

/// Adds the messages of one check of [`WriteCtx::field_errors_of`] to `out`; returns `true` if the
/// check passed. A rejection of the fields gives its messages. A rejection of the data of another
/// kind ([`crate::catalog::refuses_card`]: a reference not found, a business rule) is a check the
/// probe cannot judge without the rejected values, so it adds nothing. A failure of the program is
/// returned.
fn probe_messages(out: &mut Vec<FieldError>, res: Result<()>) -> Result<bool> {
    match res {
        Ok(()) => Ok(true),
        Err(Error::Validation { messages }) => {
            out.extend(messages);
            Ok(false)
        }
        Err(e) if crate::catalog::refuses_card(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Whether `doc` keeps its stored number in the same organization and year; only a new or changed
/// number is checked to be free ([`WriteCtx::check_number_free`]).
fn same_number(existing: Option<&Document>, doc: &Document) -> bool {
    existing.is_some_and(|old| {
        old.number == doc.number && old.date.year() == doc.date.year() && old.org == doc.org
    })
}

/// The strict choice conditions of a document that is never posted, the errors of its save.
fn unposted_choice_errors(ctx: &ReadCtx<'_>, doc: &Document) -> Result<Vec<FieldError>> {
    let mut errors = Vec::new();
    crate::choice::validate_document(ctx, doc, true, &mut errors, &mut Vec::new())?;
    Ok(errors)
}

/// Applies the `default_value` of the fields a document lacks (see `save_document_from`): to the
/// header only when the document is new, to every row always. A key that is given, even blank, is
/// kept.
fn apply_missing_defaults(meta: &crate::meta::DocumentTypeMeta, doc: &mut Document, new: bool) {
    if new {
        for f in &meta.fields {
            if let Some(d) = &f.default
                && !doc.header.contains_key(&f.name)
            {
                doc.header.insert(f.name.clone(), d.clone());
            }
        }
    }
    for t in &meta.tables {
        let defaults: Vec<_> = t.fields.iter().filter(|f| f.default.is_some()).collect();
        if defaults.is_empty() {
            continue;
        }
        // A row that «Заповнити» generated keeps the values it was stamped with: a key added here
        // would make it count as «changed by hand».
        for row in doc
            .tables
            .get_mut(&t.name)
            .into_iter()
            .flatten()
            .filter(|r| !r.contains_key(crate::document::fill::ORIGIN))
        {
            for f in &defaults {
                if let Some(d) = &f.default
                    && !row.contains_key(&f.name)
                {
                    row.insert(f.name.clone(), d.clone());
                }
            }
        }
    }
}

/// The values of `doc` that do not fit the form (`EnumValue::when`): the header and the
/// rows ([`crate::field_states::form_value_errors`]).
fn form_misfits(
    meta: &crate::meta::DocumentTypeMeta,
    doc: &Document,
    existing: Option<&Document>,
) -> Vec<FieldError> {
    let mut misfits = crate::field_states::form_value_errors(
        &meta.fields,
        &doc.header,
        None,
        existing.map(|o| &o.header),
        "",
    );
    for t in &meta.tables {
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            misfits.extend(crate::field_states::form_value_errors(
                &t.fields,
                row,
                Some(&doc.header),
                None,
                &format!("{}[{i}]", t.name),
            ));
        }
    }
    misfits
}

#[cfg(test)]
mod repost_tests {
    use super::RepostResult;
    use crate::testing::TestApp;

    /// A repost in parts (the steps of `doc.repost`) reposts every document of the range once: 600
    /// documents, 300 of them on one day (more than a page of moments, [`super::REPOST_PAGE`]), in
    /// parts of 100.
    #[test]
    fn a_repost_in_parts_reposts_every_document_once_across_pages_within_a_day() {
        let mut t = TestApp::new();
        let org = t.org("ТОВ «Частини»");
        for n in 0..300 {
            t.manual(org, "2026-02-10", &[("361", "703", &format!("{}", n + 1))]);
            t.manual(org, "2026-02-11", &[("92", "631", "1")]);
        }
        // A document outside the range is not reposted.
        t.manual(org, "2026-03-01", &[("361", "703", "7")]);
        let (from, to) = (
            kernel::parse_date("2026-02-01").unwrap(),
            kernel::parse_date("2026-02-28").unwrap(),
        );
        let total = t.read(|ctx| ctx.repost_count(&org, from, to));
        assert_eq!(total, 600);
        let mut result = RepostResult::default();
        let mut after = None;
        let mut parts = 0;
        loop {
            parts += 1;
            let next =
                t.write(|ctx| ctx.repost_part(&org, from, to, after, &mut result, &|n| n >= 100));
            match next {
                Some(a) => {
                    assert!(after.is_none_or(|b| (b.date, b.seq) < (a.date, a.seq)));
                    after = Some(a);
                }
                None => break,
            }
            assert!(parts <= 7, "the parts do not end");
        }
        assert_eq!(result.errors, vec![]);
        assert_eq!(result.reposted, 600);
        // Six parts of 100 and the last one that finds nothing after the 600th.
        assert!(parts == 6 || parts == 7, "{parts}");
        // The same as one repost of the range.
        let whole = t.write(|ctx| ctx.repost_range(&org, from, to));
        assert_eq!(whole.reposted, 600);
    }
}
