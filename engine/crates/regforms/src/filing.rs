//! Whether a report is «подано» has one home, the submissions journal ([`crate::journal`]), and one
//! function that reads it, [`filing_state`]. The grid of «Регламентована звітність»
//! (`regforms.form.list`), the reporting calendar ([`crate::calendar`]), the tax calendar and the
//! panel of a ФОП, the declaration document (its `extra.filing`), «Порядковий № за рік» (HNY) and
//! the hint «звітна нова чи уточнююча» all take a [`FilingState`], and only this module creates one
//! (its fields are private, with no `Default` and no `Deserialize`).
//!
//! A report is filed by one of three facts in the journal ([`Origin`]):
//! * the receipt «прийнято» of an exported file (`regforms.submission.setStatus`; пп. 49.9.1 ПКУ: a
//!   declaration sent electronically is filed by the receipt of its acceptance);
//! * the accountant's mark (`regforms.filing.set`): the program files nothing itself, so this mark
//!   makes a report «подано» when it was filed through filing software, in the cabinet or on paper.
//!   The mark is on the report (the calendar, the grid) or on the declaration document that is the
//!   report ([`FiledDocuments`]);
//! * a report filed before the start of accounting, written by the opening data of the module
//!   ([`set_opening`]).
//!
//! The mark can be removed ([`unmark`]); a receipt and a fact of the opening data are changed where
//! they were entered.

use std::sync::Arc;

use chrono::NaiveDate;
use engine::app::{BuildView, Contribution, Many, Point};
use engine::platform::acting::ModuleScope;
use engine::platform::declare::{Check, Findings};
use engine::{Document, Error, Result, WriteCtx};
use kernel::Id;
use schemars::JsonSchema;
use serde::Serialize;

use crate::document::DocState;
use crate::format::XmlFormat;
use crate::journal::{self, Fact, FactScope, NewFact, Origin, Status};
use crate::period::ReportPeriod;

/// What the journal says about a report of a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformFilingKind")]
pub enum FilingKind {
    // Nothing in the journal.
    NotFiled,
    // Nothing in the journal, and the period ended before the start of accounting: its report was
    // made before the program.
    BeforeStart,
    // An XML is exported, its receipt is not marked.
    Exported,
    // The receipt «не прийнято» is marked and nothing else: the report is not filed.
    Rejected,
    // Filed: by the receipt «прийнято», the accountant's mark or the opening data.
    Filed,
}

impl FilingKind {
    /// The label of the state (the recipient of the format: «не прийнято ДПС» / «Держстатом»).
    pub fn label(self, format: XmlFormat) -> &'static str {
        match self {
            FilingKind::NotFiled => "не подано",
            FilingKind::BeforeStart => "до початку обліку",
            FilingKind::Exported => "XML вивантажено",
            FilingKind::Rejected => Status::Rejected.label_for(format),
            FilingKind::Filed => "подано",
        }
    }
}

/// The filing state of a report of `org`: `form` for `period` (and the submission key of a keyed
/// package). Only [`filing_state`] and [`FilingBook::state`] create it.
///
/// ```compile_fail,E0451
/// // no state of the filing outside the journal (its fields are private)
/// let s = regforms::filing::FilingState { filings: 1 };
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    rename = "RegformFilingState",
    description = "Стан подання звіту за період із журналу подань"
)]
pub struct FilingState {
    form: String,
    period: ReportPeriod,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    state: FilingKind,
    state_label: String,
    // The business date of the latest fact «подано».
    #[serde(skip_serializing_if = "Option::is_none")]
    filed_on: Option<NaiveDate>,
    // The registration number of its receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    receipt: Option<String>,
    // What made it filed: the receipt of an exported file, the mark, the opening data.
    #[serde(skip_serializing_if = "Option::is_none")]
    filed_by: Option<Origin>,
    // The state of the latest filed document: звітний, звітний новий, уточнюючий.
    #[serde(skip_serializing_if = "Option::is_none")]
    doc_state: Option<DocState>,
    // The export day of the latest file still waiting for its receipt.
    #[serde(skip_serializing_if = "Option::is_none")]
    exported_on: Option<NaiveDate>,
    // The report has the accountant's mark (not the mark of a document), so it can be removed.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    marked: bool,
    // The documents whose filing is in the journal (a declaration marked filed), oldest first.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    documents: Vec<Id>,
    // How many documents of the report are filed (in any state, facts of the opening data
    // included); an exported file and the mark of the same document count once.
    filings: usize,
}

impl FilingState {
    pub fn form(&self) -> &str {
        &self.form
    }
    pub fn period(&self) -> ReportPeriod {
        self.period
    }
    pub fn state(&self) -> FilingKind {
        self.state
    }
    pub fn label(&self) -> &str {
        &self.state_label
    }
    /// Filed by any fact of the journal.
    pub fn is_filed(&self) -> bool {
        self.state == FilingKind::Filed
    }
    pub fn filed_on(&self) -> Option<NaiveDate> {
        self.filed_on
    }
    pub fn receipt(&self) -> Option<&str> {
        self.receipt.as_deref()
    }
    pub fn filed_by(&self) -> Option<Origin> {
        self.filed_by
    }
    pub fn doc_state(&self) -> Option<DocState> {
        self.doc_state
    }
    pub fn exported_on(&self) -> Option<NaiveDate> {
        self.exported_on
    }
    /// Whether the accountant's mark of the report (not of a document) can be removed.
    pub fn marked(&self) -> bool {
        self.marked
    }
    pub fn filings(&self) -> usize {
        self.filings
    }
    /// Whether the document `doc` is filed (its mark is in the journal).
    pub fn files_document(&self, doc: &Id) -> bool {
        self.documents.contains(doc)
    }
    /// Whether `doc` is the latest filed document of the report. A later filed document (a «звітний
    /// новий» or a clarifying one) corrects an earlier one, which then needs no correction.
    pub fn latest_document_is(&self, doc: &Id) -> bool {
        self.documents.last() == Some(doc)
    }
}

/// How a filed report is corrected on `on` (п. 50.1 ПКУ): up to the last filing day `deadline`, by
/// a new report «звітна нова» that replaces the filed one; after it, by a clarifying one,
/// «уточнююча».
pub fn correction(deadline: NaiveDate, on: NaiveDate) -> DocState {
    if on <= deadline {
        DocState::New
    } else {
        DocState::Clarifying
    }
}

/// The journal of an organization read once (for the grid of a year or the calendar):
/// [`FilingBook::state`] judges every report by the same rule as [`filing_state`].
pub struct FilingBook {
    org: Id,
    start: Option<NaiveDate>,
    facts: Vec<Fact>,
}

/// Reads the journal of `org`.
pub fn book(reads: &dyn engine::BoundedReads, org: &Id) -> Result<FilingBook> {
    Ok(FilingBook {
        org: *org,
        start: engine::closing::accounting_start(reads, org)?,
        facts: journal::facts(reads, org)?,
    })
}

/// The filing state of `form` for `period` of `org`. `key` selects one keyed document of the
/// period; `None` means every document of the period.
pub fn filing_state(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    key: Option<&str>,
) -> Result<FilingState> {
    Ok(book(reads, org)?.state(form, period, key))
}

/// A filed document of a period: `C_DOC_CNT`, the key, the state and `C_DOC_TYPE`.
type Identity<'a> = (u32, Option<&'a str>, DocState, u32);

/// The identity of a filed document of a period: an exported file and the mark of the same
/// document are one filing.
fn identity(f: &Fact) -> Identity<'_> {
    (f.c_doc_cnt, f.key.as_deref(), f.state, f.c_doc_type)
}

/// A fact that files the report.
fn files(f: &Fact) -> bool {
    f.status == Status::Accepted
}

impl FilingBook {
    pub fn org(&self) -> Id {
        self.org
    }

    fn of<'a>(
        &'a self,
        form: &'a str,
        period: &'a ReportPeriod,
        key: Option<&'a str>,
    ) -> impl Iterator<Item = &'a Fact> + 'a {
        self.facts.iter().filter(move |f| {
            f.form == form && f.period == *period && key.is_none_or(|k| f.key.as_deref() == Some(k))
        })
    }

    /// The filing state of `form` for `period` ([`filing_state`]).
    pub fn state(&self, form: &str, period: &ReportPeriod, key: Option<&str>) -> FilingState {
        let facts: Vec<&Fact> = self.of(form, period, key).collect();
        let filed: Vec<&Fact> = facts.iter().copied().filter(|f| files(f)).collect();
        let waiting = facts
            .iter()
            .filter(|f| f.origin == Origin::Export && f.status == Status::Exported);
        let exported_on = waiting.clone().map(|f| f.d_fill).max();
        let state = if !filed.is_empty() {
            FilingKind::Filed
        } else if exported_on.is_some() {
            FilingKind::Exported
        } else if facts.iter().any(|f| f.status == Status::Rejected) {
            FilingKind::Rejected
        } else if self.start.is_some_and(|s| period.last_day() < s) {
            FilingKind::BeforeStart
        } else {
            FilingKind::NotFiled
        };
        let latest = filed.last();
        let mut documents: Vec<Id> = Vec::new();
        for f in &filed {
            if let Some(d) = f.doc_id
                && f.origin == Origin::Mark
            {
                documents.retain(|x| *x != d);
                documents.push(d);
            }
        }
        // The filings: facts that file a report, plus exported files waiting for a receipt (a
        // document given to the DPS counts for the numbers, as `C_DOC_TYPE` does), each document
        // once.
        let mut ids: Vec<Identity<'_>> = Vec::new();
        for f in facts.iter().filter(|f| f.status != Status::Rejected) {
            let id = identity(f);
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        FilingState {
            form: form.to_string(),
            period: *period,
            key: key.map(str::to_string),
            state,
            state_label: state.label(crate::schemas::format_of(form)).to_string(),
            filed_on: latest.and_then(|f| f.filed_on),
            receipt: latest.and_then(|f| f.receipt.clone()),
            filed_by: latest.map(|f| f.origin),
            doc_state: latest.map(|f| f.state),
            exported_on,
            marked: facts
                .iter()
                .any(|f| f.origin == Origin::Mark && f.doc_id.is_none()),
            documents,
            filings: ids.len(),
        }
    }

    /// How many documents are filed for the periods of `year` across the forms of the family of
    /// `form` (its first six characters: the editions J0103507…J0103509 of one declaration), facts
    /// of the opening data included. «Порядковий № за рік» (HNY) of the next one is this plus 1
    /// (the official form of the single tax declaration: «послідовно наростаючим числом від
    /// кількості поданих відповідних декларацій будь-якого типу за рік»).
    ///
    /// Filed means having the receipt «прийнято», the accountant's mark or the opening data. A file
    /// exported but not yet marked is not filed (наказ Мінфіну № 557 розд. II п. 12: the electronic
    /// document is filed by the second receipt of its acceptance), so the same declaration formed
    /// again keeps its number.
    pub fn filed_in_year(&self, form: &str, year: kernel::Year) -> usize {
        let family = form.get(..6);
        let mut ids: Vec<(&str, ReportPeriod, Identity<'_>)> = Vec::new();
        for f in self
            .facts
            .iter()
            .filter(|f| files(f) && f.form.get(..6) == family && f.period.year_of() == year)
        {
            let id = (f.form.as_str(), f.period, identity(f));
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        ids.len()
    }

    /// Exported files waiting for a receipt whose report is not filed otherwise: an accountant's
    /// mark settles the report, and nobody waits for the receipts of its files any more. This is
    /// the signal «Вивантажено без квитанції».
    pub fn waiting_for_receipt(&self) -> Vec<Id> {
        self.facts
            .iter()
            .filter(|f| f.origin == Origin::Export && f.status == Status::Exported)
            .filter(|f| {
                !self.facts.iter().any(|g| {
                    g.origin != Origin::Export
                        && files(g)
                        && g.form == f.form
                        && g.period == f.period
                        && identity(g) == identity(f)
                })
            })
            .map(|f| f.id)
            .collect()
    }
}

/// The latest exported file of the form `form` made for the document `doc` that the DPS did not
/// reject, meaning the document has been given to the DPS (a form made for a document: the hiring
/// notice J3001005, the clarifying VAT calculation J0217026). `None` if it was not exported or was
/// rejected.
pub fn document_submission(
    reads: &dyn engine::BoundedReads,
    org: Option<&Id>,
    form: Option<&str>,
    doc: &Id,
) -> Result<Option<journal::Submission>> {
    Ok(journal::list(
        reads,
        &journal::Filter {
            org: org.copied(),
            form: form.map(str::to_string),
            doc_id: Some(*doc),
            main_only: true,
            ..journal::Filter::default()
        },
    )?
    .into_iter()
    .find(|s| s.status != Status::Rejected))
}

/// The day the return of the period that ends with `month` was drawn up as filed, by its files of
/// the `forms`, a rejected one left out (`None`: the return is still being drawn up):
///
/// 1. the file the DPS accepted (the latest of them);
/// 2. an exported file says nothing of the filing: while `today` is not past the `deadline`, the
///    return may be drawn up again;
/// 3. after the deadline — the latest file exported by it.
pub fn drawn_up_as_filed(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    forms: &[&str],
    month: kernel::Period,
    (deadline, today): (NaiveDate, NaiveDate),
) -> Result<Option<NaiveDate>> {
    let files: Vec<journal::Submission> = journal::list(
        reads,
        &journal::Filter {
            org: Some(*org),
            year: Some(month.year()),
            main_only: true,
            ..journal::Filter::default()
        },
    )?
    .into_iter()
    .filter(|s| s.period.end() == month && forms.contains(&s.form.as_str()))
    .collect();
    let latest = |status: Status, by: NaiveDate| {
        files
            .iter()
            .filter(|s| s.status == status && s.d_fill <= by)
            .map(|s| s.d_fill)
            .max()
    };
    Ok(latest(Status::Accepted, today).or_else(|| {
        (today > deadline)
            .then(|| latest(Status::Exported, deadline))
            .flatten()
    }))
}

/// The last day of the latest period for which one of the `forms` was given to the DPS (an exported
/// file or the accountant's mark, a rejected one left out).
pub fn last_period_given(
    reads: &dyn engine::BoundedReads,
    org: &Id,
    forms: &[&str],
) -> Result<Option<NaiveDate>> {
    Ok(journal::list(
        reads,
        &journal::Filter {
            org: Some(*org),
            main_only: true,
            ..journal::Filter::default()
        },
    )?
    .into_iter()
    .filter(|s| s.status != Status::Rejected && forms.contains(&s.form.as_str()))
    .map(|s| s.period.end().last_day())
    .max())
}

/// The filing state of a declaration document, as a module maps it to its report
/// ([`FiledDocuments`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocFiling {
    pub form: String,
    pub period: ReportPeriod,
    pub state: DocState,
}

/// What a module maps its document to: the report, its period and the state of the document (`None`
/// if the document names no report yet: a draft without a period).
pub type FiledOfFn =
    Arc<dyn Fn(&dyn engine::BoundedReads, &Document) -> Result<Option<DocFiling>> + Send + Sync>;

/// A document type that is itself a report filed with the DPS (the declaration of the single tax):
/// it is filed by the mark of the document in the journal ([`mark`] with `doc`).
pub struct FiledDocument {
    pub doc_type: &'static str,
    pub of: FiledOfFn,
}

/// The extension point for [`FiledDocument`] (`Many`); a type contributed twice is D02.
pub struct FiledDocuments;

// surface: the regforms point through which a module maps its declaration document to its report
// (form, period, state). The document is filed by a mark in the submissions journal, the one home
// of «подано»; regforms does not know the documents of the modules (module-to-module edges are
// forbidden)
impl Point for FiledDocuments {
    type Item = FiledDocument;
    type Arity = Many;
    const NAME: &'static str = "regforms_filed_documents";

    /// The mapping runs as the module that contributed it (it reads its document).
    fn scoped(item: Arc<FiledDocument>, scope: ModuleScope) -> Arc<FiledDocument> {
        let of = Arc::clone(&item.of);
        Arc::new(FiledDocument {
            doc_type: item.doc_type,
            of: Arc::new(move |r, d| scope.run(|| of(r, d))),
        })
    }

    fn verify(items: &[Contribution<FiledDocument>], _view: &BuildView<'_>, out: &mut Findings) {
        for (i, c) in items.iter().enumerate() {
            if items[..i]
                .iter()
                .any(|x| x.item().doc_type == c.item().doc_type)
            {
                out.add(
                    Check::D02,
                    c.module(),
                    format!("point:{}", Self::NAME),
                    format!(
                        "документ «{}» як подану звітність оголошено двічі",
                        c.item().doc_type
                    ),
                );
            }
        }
    }
}

/// The report of the document `doc`; `None` if the type is not filed or no report is named yet.
pub fn report_of(reads: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<DocFiling>> {
    match reads
        .contributions::<FiledDocuments>()
        .iter()
        .find(|c| c.item().doc_type == doc.doc_type)
    {
        Some(c) => (c.item().of)(reads, doc),
        None => Ok(None),
    }
}

/// The filing state of the report behind the document `doc`, with the document's own part in it.
/// `None` if the type is not filed or no report is named yet.
pub fn of_document(
    reads: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<(DocFiling, FilingState)>> {
    let Some(r) = report_of(reads, doc)? else {
        return Ok(None);
    };
    let state = filing_state(reads, &doc.org, &r.form, &r.period, None)?;
    Ok(Some((r, state)))
}

/// Whether the document `doc` is filed (its mark is in the journal).
pub fn document_filed(reads: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(of_document(reads, doc)?.is_some_and(|(_, s)| s.files_document(&doc.id)))
}

/// What the document shows of its filing (`extra.filing` of `doc.get`): the state of the report
/// and the document's own part in it.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    rename = "RegformDocumentFiling",
    description = "Стан подання звіту документа декларації і частка самого документа"
)]
pub struct DocumentFiling {
    #[serde(flatten)]
    pub report: FilingState,
    // The state of the document in the report: звітний, звітний новий, уточнюючий.
    pub doc_state: DocState,
    // The document itself is marked filed.
    pub filed: bool,
    // A later filed document of the period corrects it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub superseded: bool,
}

/// The [`DocumentFiling`] of `doc`; `None` if the type is not filed or no report is named yet.
pub fn document_filing(
    reads: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<DocumentFiling>> {
    Ok(of_document(reads, doc)?.map(|(r, s)| {
        let filed = s.files_document(&doc.id);
        DocumentFiling {
            superseded: filed && !s.latest_document_is(&doc.id),
            filed,
            doc_state: r.state,
            report: s,
        }
    }))
}

/// A «подано» mark of a report: `form` for `period` of `org` (`key` for one keyed document), and
/// the document `doc` when the report is a document ([`FiledDocuments`]).
pub struct Mark<'a> {
    pub org: Id,
    pub form: &'a str,
    pub period: ReportPeriod,
    pub key: Option<&'a str>,
    pub doc: Option<Id>,
    pub state: DocState,
    pub filed_on: NaiveDate,
    pub receipt: Option<&'a str>,
}

/// Writes the mark. A second mark of the same report or document replaces the first, which is how
/// its date and receipt are corrected. The numbers of the document follow the journal (наказ
/// № 729): a «звітний» gets 0, unless the report is already filed; a «звітний новий» or a
/// clarifying one gets the number of the exported file it confirms, or else the next number, and
/// only after a filed one.
pub fn mark(ctx: &mut WriteCtx<'_>, m: &Mark<'_>) -> Result<FilingState> {
    mark_all(ctx, std::slice::from_ref(m))?;
    filing_state(ctx, &m.org, m.form, &m.period, m.key)
}

/// Writes `marks`, the marks of different reports of one organization (the demo accountant files
/// the reports of its months), reading the journal once. The rules are those of [`mark`], but the
/// state of each is not read back.
pub fn mark_all(ctx: &mut WriteCtx<'_>, marks: &[Mark<'_>]) -> Result<()> {
    let Some(first) = marks.first() else {
        return Ok(());
    };
    if marks.iter().any(|m| m.org != first.org) {
        return Err(Error::internal(
            "позначки «подано» одним записом — лише однієї організації",
        ));
    }
    let book = book(ctx, &first.org)?;
    for m in marks {
        write_mark(ctx, &book, m)?;
    }
    Ok(())
}

/// Writes one mark of [`mark_all`], checked against the journal `book` read beforehand.
fn write_mark(ctx: &mut WriteCtx<'_>, book: &FilingBook, m: &Mark<'_>) -> Result<()> {
    let form = crate::registry::find(ctx, m.form).ok_or_else(|| {
        Error::not_found(
            "regform",
            m.form,
            format!("Форму звітності {} не зареєстровано", m.form),
        )
    })?;
    let p = &form.package;
    let problems = mark_problems(ctx, p, m)?;
    if !problems.is_empty() {
        return Err(Error::Validation { messages: problems });
    }
    journal::delete_facts(
        ctx,
        &m.org,
        Origin::Mark,
        FactScope::Report {
            form: m.form,
            period: &m.period,
            key: m.key,
            doc: m.doc.as_ref(),
        },
    )?;
    let cnt = match m.key {
        Some(k) => match journal::key_doc_count(ctx, &m.org, m.form, &m.period, k)? {
            Some(n) => n,
            None => journal::max_doc_count(ctx, &m.org, m.form, &m.period)? + 1,
        },
        None => 1,
    };
    // The mark this one replaces (just removed) is not an earlier filing of the report.
    let replaced =
        |f: &Fact| f.origin == Origin::Mark && f.doc_id == m.doc && f.key.as_deref() == m.key;
    let same: Vec<&Fact> = book
        .of(m.form, &m.period, m.key)
        .filter(|f| f.c_doc_cnt == cnt && f.status != Status::Rejected && !replaced(f))
        .collect();
    let confirms = same
        .iter()
        .rev()
        .find(|f| f.origin == Origin::Export && f.status == Status::Exported && f.state == m.state);
    let c_doc_type = match (m.state, confirms) {
        (_, Some(f)) => f.c_doc_type,
        (DocState::Original, None) => {
            if let Some(f) = same
                .iter()
                .find(|f| f.state == DocState::Original && files(f))
            {
                return Err(Error::business(format!(
                    "Звіт {} за {} уже подано ({}): позначка «подано» для звітного документа не потрібна. Виправлення — «звітний новий» до граничного строку або «уточнюючий» після нього (п. 50.1 ПКУ)",
                    m.form,
                    m.period.label(),
                    fact_text(f)
                )));
            }
            0
        }
        (state, None) => match same.iter().map(|f| f.c_doc_type).max() {
            Some(last) => last + 1,
            None => {
                return Err(Error::business(format!(
                    "За {} ще не подано звітного документа {}: «{}» подається лише після звітного",
                    m.period.label(),
                    m.form,
                    state.label()
                )));
            }
        },
    };
    let at = crate::service::now();
    journal::insert_fact(
        ctx,
        &NewFact {
            origin: Origin::Mark,
            org: m.org,
            form: m.form,
            title: &p.title,
            period: m.period,
            key: m.key,
            state: m.state,
            c_doc_type,
            c_doc_cnt: cnt,
            doc_id: m.doc,
            filed_on: m.filed_on,
            receipt: m.receipt.filter(|r| !r.is_empty()),
            at: &at,
        },
    )?;
    Ok(())
}

/// What makes a mark impossible, every problem at once (1001): a report is filed not before its
/// first day of filing ([`crate::FormPackage::first_filing_day`]: the end of the period, 1 January
/// for a declaration due inside its year) and not later than today (the business date) —
/// `filedOn`; the organization files the form for the period by the rule of its module —
/// `period`.
fn mark_problems(
    ctx: &engine::ReadCtx<'_>,
    p: &crate::FormPackage,
    m: &Mark<'_>,
) -> Result<Vec<engine::FieldError>> {
    let mut out = Vec::new();
    let day = |d: NaiveDate| d.format("%d.%m.%Y").to_string();
    let today = ctx.today();
    if m.filed_on > today {
        out.push(engine::FieldError::new(
            "filedOn",
            format!(
                "Дата подання {} пізніша за сьогодні ({}): позначте звіт поданим, коли його подано",
                day(m.filed_on),
                day(today)
            ),
        ));
    }
    let end = m.period.last_day();
    // A day past the end of the period suits every form: the calendar is read only for another.
    let first = if m.filed_on < end {
        p.first_filing_day(ctx, &engine::calendar::NormCalendar::load(ctx)?, &m.period)?
    } else {
        None
    };
    if let Some(first) = first
        && m.filed_on < first
    {
        let message = if first == end {
            format!(
                "Дата подання {} раніша за останній день звітного періоду ({}): звіт за {} подають після його закінчення",
                day(m.filed_on),
                day(first),
                m.period.label()
            )
        } else {
            format!(
                "Дата подання {} раніша за початок звітного періоду ({}): декларацію за {} подають протягом цього року",
                day(m.filed_on),
                day(first),
                m.period.label()
            )
        };
        out.push(engine::FieldError::new("filedOn", message));
    }
    if !p.files_period(ctx, &m.org, &m.period)? {
        out.push(engine::FieldError::new(
            "period",
            format!(
                "Форму {} за {} організація не подає: поданою її не позначають",
                p.code,
                m.period.label()
            ),
        ));
    }
    Ok(out)
}

/// How a filed fact reads in a message.
pub(crate) fn fact_text(f: &Fact) -> String {
    let on = match f.filed_on {
        Some(d) => format!(" від {}", d.format("%d.%m.%Y")),
        None => String::new(),
    };
    match (f.origin, f.file_name.as_deref()) {
        (Origin::Export, Some(file)) => format!("файл {file}, квитанція{on}"),
        (Origin::Export, None) => format!("квитанція{on}"),
        (Origin::Mark, _) => format!("позначка «подано»{on}"),
        (Origin::Opening, _) => "до початку обліку".to_string(),
    }
}

/// Removes the mark of a report (of the document `doc`); nothing else in the journal changes.
pub fn unmark(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    form: &str,
    period: &ReportPeriod,
    key: Option<&str>,
    doc: Option<&Id>,
) -> Result<FilingState> {
    journal::delete_facts(
        ctx,
        org,
        Origin::Mark,
        FactScope::Report {
            form,
            period,
            key,
            doc,
        },
    )?;
    filing_state(ctx, org, form, period, key)
}

/// A report filed before the start of accounting, as the opening data of a module tell it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpeningFiling {
    pub form: String,
    pub period: ReportPeriod,
    pub state: DocState,
}

/// Replaces the facts of the opening document `doc` of `org` with `filings`, filed on the day
/// `filed_on` (the day before the start of accounting): what was filed before the program counts
/// toward «Порядковий № за рік» and the state of its period. An empty list means the document is
/// unposted.
pub fn set_opening(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    doc: &Id,
    filings: &[OpeningFiling],
    filed_on: NaiveDate,
) -> Result<()> {
    journal::delete_facts(ctx, org, Origin::Opening, FactScope::Document(doc))?;
    let at = crate::service::now();
    for f in filings {
        let title = crate::registry::find(ctx, &f.form)
            .ok_or_else(|| {
                Error::not_found(
                    "regform",
                    &f.form,
                    format!("Форму звітності {} не зареєстровано", f.form),
                )
            })?
            .package
            .title
            .clone();
        journal::insert_fact(
            ctx,
            &NewFact {
                origin: Origin::Opening,
                org: *org,
                form: &f.form,
                title: &title,
                period: f.period,
                key: None,
                state: f.state,
                c_doc_type: 0,
                c_doc_cnt: 1,
                doc_id: Some(*doc),
                filed_on,
                receipt: None,
                at: &at,
            },
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    /// п. 50.1 ПКУ: before the deadline it is «звітна нова», on the deadline day too, after it
    /// «уточнююча».
    #[test]
    fn a_correction_is_new_up_to_the_deadline_and_clarifying_after_it() {
        assert_eq!(correction(d("2027-02-09"), d("2026-12-05")), DocState::New);
        assert_eq!(correction(d("2027-02-09"), d("2027-02-09")), DocState::New);
        assert_eq!(
            correction(d("2027-02-09"), d("2027-02-10")),
            DocState::Clarifying
        );
    }

    fn fact(seq: i64, origin: Origin, status: Status, state: DocState, ty: u32) -> Fact {
        Fact {
            id: Id::new(),
            origin,
            form: "J0103509".into(),
            period: ReportPeriod::parse("2026-Y").unwrap(),
            key: None,
            state,
            c_doc_type: ty,
            c_doc_cnt: 1,
            doc_id: None,
            status,
            d_fill: d("2026-12-01"),
            filed_on: (status == Status::Accepted).then(|| d("2026-12-02")),
            receipt: None,
            file_name: (origin == Origin::Export).then(|| "f.xml".to_string()),
            seq,
        }
    }

    /// An exported file and the mark of the same document are one filing; a rejected file does not
    /// count; facts from before the start count (HNY = 1 + filed in the year).
    #[test]
    fn the_filings_of_a_year_count_each_document_once() {
        let year = kernel::Year::new(2026).unwrap();
        let mut facts = Vec::new();
        for (i, p) in ["2026-Q1", "2026-H1", "2026-9M"].into_iter().enumerate() {
            let mut f = fact(
                i as i64,
                Origin::Opening,
                Status::Accepted,
                DocState::Original,
                0,
            );
            f.period = ReportPeriod::parse(p).unwrap();
            facts.push(f);
        }
        let year_period = ReportPeriod::year(year);
        let mut exported = fact(10, Origin::Export, Status::Exported, DocState::Original, 0);
        exported.period = year_period;
        let mut marked = fact(11, Origin::Mark, Status::Accepted, DocState::Original, 0);
        marked.period = year_period;
        let mut rejected = fact(12, Origin::Export, Status::Rejected, DocState::New, 1);
        rejected.period = year_period;
        facts.extend([exported.clone(), marked, rejected]);
        let book = FilingBook {
            org: Id::new(),
            start: Some(d("2026-12-01")),
            facts,
        };
        assert_eq!(book.filed_in_year("J0103509", year), 4);
        // An exported file without its receipt is not filed: formed again, the declaration keeps
        // its number (наказ № 557 розд. II п. 12).
        let mut waiting = fact(13, Origin::Export, Status::Exported, DocState::New, 1);
        waiting.period = year_period;
        let mut with_waiting = book.facts.clone();
        with_waiting.push(waiting);
        let book2 = FilingBook {
            org: book.org,
            start: book.start,
            facts: with_waiting,
        };
        assert_eq!(book2.filed_in_year("J0103509", year), 4);
        let s = book.state("J0103509", &year_period, None);
        assert_eq!(s.state(), FilingKind::Filed);
        assert_eq!(s.filings(), 1);
        assert_eq!(s.filed_by(), Some(Origin::Mark));
        // The mark settles the file: nobody waits for its receipt.
        assert!(book.waiting_for_receipt().is_empty());
        let q1 = book.state("J0103509", &ReportPeriod::parse("2026-Q1").unwrap(), None);
        assert_eq!(
            (q1.state(), q1.filed_by()),
            (FilingKind::Filed, Some(Origin::Opening))
        );
    }
}
