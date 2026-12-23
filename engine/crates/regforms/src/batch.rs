//! Exports the forms of a period's documents in one ZIP (`regforms.documents.export`): every tax
//! invoice and adjustment of a month, for import into the software that signs and files them
//! (M.E.Doc and the like). Each file is named by наказ № 729 and recorded in the submissions
//! journal once.
//!
//! The forms made for a document ([`crate::FormPackage::per_document`]) are listed by their
//! document type: the posted documents of the period not marked for deletion, in date order. A
//! document whose form is already in the journal (and not rejected by the DPS) is not exported
//! again: with the scope [`Scope::NotExported`] it is skipped; with [`Scope::All`] its file goes
//! into the ZIP byte for byte as first given, and the journal gets no second row. A document whose
//! form has errors is reported with them and left out; the others are exported.

use chrono::NaiveDate;
use engine::usecase::{Code, Messages};
use engine::{
    DocFilter, DocStatus, Error, FieldError, InteractiveReads, ReadCtx, Result, WriteCtx,
};
use kernel::Id;
use serde::Serialize;

use crate::journal;
use crate::period::ReportPeriod;
use crate::registry::{self, RegisteredForm};
use crate::service::{self, BuildParams, Download};
use crate::taxpayer::{Taxpayer, TaxpayerKind};
use kernel::TaxPeriodKind;

/// Which documents of the period go into the ZIP.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, engine::CodeEnum)]
pub enum Scope {
    /// Only the documents not in the journal yet (or rejected by the DPS): the default.
    #[default]
    #[value(code = "NOT_EXPORTED")]
    NotExported,
    /// Every posted document; those already in the journal go with their stored file.
    #[value(code = "ALL")]
    All,
}

/// What happened to a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformBatchOutcome")]
pub enum Outcome {
    /// Exported now: a new journal row, and the file is in the ZIP.
    Exported,
    /// In the journal before: its stored file is in the ZIP (scope `ALL`).
    Included,
    /// In the journal before: left out (scope `NOT_EXPORTED`).
    AlreadyExported,
    /// Not posted: left out.
    Draft,
    /// The form has errors: left out, the errors in `message`.
    Error,
}

impl Outcome {
    /// The outcome code (`EXPORTED`, …), the value used in the response and in a receipt.
    pub fn code(self) -> &'static str {
        match self {
            Outcome::Exported => "EXPORTED",
            Outcome::Included => "INCLUDED",
            Outcome::AlreadyExported => "ALREADY_EXPORTED",
            Outcome::Draft => "DRAFT",
            Outcome::Error => "ERROR",
        }
    }

    /// The outcome for a code from [`Outcome::code`].
    pub fn parse(code: &str) -> Option<Outcome> {
        [
            Outcome::Exported,
            Outcome::Included,
            Outcome::AlreadyExported,
            Outcome::Draft,
            Outcome::Error,
        ]
        .into_iter()
        .find(|o| o.code() == code)
    }

    /// Its file is in the ZIP.
    fn zipped(self) -> bool {
        matches!(self, Outcome::Exported | Outcome::Included)
    }

    pub fn label(self) -> &'static str {
        match self {
            Outcome::Exported => "Вивантажено",
            Outcome::Included => "У ZIP з журналу подань",
            Outcome::AlreadyExported => "Уже вивантажено раніше",
            Outcome::Draft => "Не проведено",
            Outcome::Error => "Помилки",
        }
    }
}

/// One document of the period.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformBatchRow")]
pub struct BatchRow {
    pub doc_id: Id,
    #[serde(rename = "type")]
    pub doc_type: String,
    pub type_label: String,
    pub number: String,
    pub date: NaiveDate,
    pub form: String,
    pub outcome: Outcome,
    pub outcome_label: String,
    /// The file of the document (exported now or before).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file_name: Option<String>,
    /// The errors of the form, or what to do.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

/// The result of `regforms.documents.export`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformBatchExported")]
pub struct BatchExported {
    pub period: ReportPeriod,
    pub period_label: String,
    /// The forms of the run.
    pub forms: Vec<String>,
    pub rows: Vec<BatchRow>,
    /// Documents exported now.
    pub exported: usize,
    /// Documents in the ZIP from the journal.
    pub included: usize,
    /// Documents left out: exported before, not posted.
    pub skipped: usize,
    /// Documents whose forms have errors.
    pub errors: usize,
    /// The names of the files in the ZIP, in its order.
    pub files: Vec<String>,
    /// The ZIP; absent when no file goes into it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download: Option<Download>,
    /// What the result means, one line for the accountant.
    pub message: String,
}

engine::receipt! {
    /// One document of a run ([`Batch`]): its form, what happened to it and the package of its
    /// file in the journal (exported now or before).
    pub struct BatchDoc {
        pub doc_id: Id,
        pub form: Code,
        pub outcome: Code,
        pub package: Option<Id>,
    }
}

engine::receipt! {
    /// What `regforms.documents.export` did: the period, the forms of the run, its day (the date of
    /// the files in the ZIP), every document of the period and the row messages (field `rows[i]`):
    /// the errors of a form, or what to do with a draft or an already exported document. [`answer`]
    /// reads the rest and builds the ZIP from the journal.
    pub struct Batch {
        pub period: Code,
        pub forms: Vec<Code>,
        pub on: NaiveDate,
        pub rows: Vec<BatchDoc>,
        pub messages: Messages,
    }
}

/// The document forms the run builds: those named, or else every form of the monthly batch
/// ([`crate::FormPackage::monthly_batch`]: tax invoices and adjustments) that suits the taxpayer's
/// kind (наказ № 729: J… a legal entity, F… an individual), applies to the period and that the
/// caller may export (`regform:<код>:EXPORT`).
fn forms_of(
    ctx: &ReadCtx<'_>,
    names: &[String],
    kind: TaxpayerKind,
    period: &ReportPeriod,
) -> Result<Vec<std::sync::Arc<RegisteredForm>>> {
    if !names.is_empty() {
        let mut out = Vec::new();
        let mut errors = Vec::new();
        for (i, code) in names.iter().enumerate() {
            let form = registry::require(ctx, code)?;
            if form.package.per_document.is_none() {
                errors.push(engine::FieldError::new(
                    format!("forms[{i}]"),
                    format!(
                        "Форма {code} складається за період, а не на документ: її вивантажують окремо («Звітність» → форма)"
                    ),
                ));
            } else {
                out.push(form);
            }
        }
        Error::check(errors)?;
        return Ok(out);
    }
    let letter = match kind {
        TaxpayerKind::Legal => 'J',
        TaxpayerKind::Fop => 'F',
    };
    Ok(registry::all(ctx)
        .into_iter()
        .filter(|f| f.package.per_document.is_some() && f.package.monthly_batch)
        .filter(|f| f.package.code.starts_with(letter))
        .filter(|f| f.package.applies_to(period).is_ok())
        // The method names no form: only those the caller may export (`Target::Codes`).
        .filter(|f| crate::access::can(ctx, &f.package.code, crate::access::EXPORT))
        .collect())
}

/// The last submission of a document's form that the DPS did not reject.
fn submitted(
    ctx: &ReadCtx<'_>,
    org: &Id,
    form: &str,
    doc: &Id,
) -> Result<Option<journal::Submission>> {
    crate::filing::document_submission(ctx, Some(org), Some(form), doc)
}

/// Builds and exports the document forms of `period` (one month).
pub fn export(
    ctx: &mut WriteCtx<'_>,
    org: &Id,
    period: ReportPeriod,
    names: &[String],
    scope: Scope,
) -> Result<Batch> {
    if period.kind() != TaxPeriodKind::Month {
        return Err(Error::field(
            "period",
            "ПН і РК вивантажують за місяць: вкажіть період як 2026-10",
        ));
    }
    let taxpayer = match Taxpayer::load(&ctx.read(), org)? {
        Ok(t) => t,
        Err(issues) => {
            return Err(Error::Validation {
                messages: issues
                    .into_iter()
                    // saturate: an issue of a whole form (no field) is shown without a field path
                    .map(|i| engine::FieldError::new(i.field.unwrap_or_default(), i.message))
                    .collect(),
            });
        }
    };
    let forms = forms_of(&ctx.read(), names, taxpayer.kind, &period)?;
    let (from, to) = (period.first_day(), period.last_day());
    let mut rows: Vec<BatchDoc> = Vec::new();
    let mut messages: Vec<FieldError> = Vec::new();
    for form in &forms {
        let Some(doc_type) = form.package.per_document.clone() else {
            continue;
        };
        let docs = ctx.read().all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![doc_type.clone()]),
            from: Some(from),
            to: Some(to),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        for doc in docs {
            let mut outcome = Outcome::Draft;
            let mut package = None;
            let mut message = None;
            if doc.status != DocStatus::Posted {
                message = Some(
                    "Документ не проведено: файл для ЄРПН формується лише з проведеного документа"
                        .to_string(),
                );
            } else if let Some(s) = submitted(&ctx.read(), org, &form.package.code, &doc.id)? {
                package = Some(s.package_id);
                if scope == Scope::All {
                    outcome = Outcome::Included;
                } else {
                    outcome = Outcome::AlreadyExported;
                    message = Some(format!(
                        "Файл {} вивантажено {} ({}): повторно в журнал подань не записується",
                        s.file_name,
                        s.d_fill.format("%d.%m.%Y"),
                        s.status.label()
                    ));
                }
            } else {
                let params = BuildParams {
                    org: *org,
                    form: form.package.code.clone(),
                    period,
                    state: crate::document::DocState::Original,
                    doc_id: Some(doc.id),
                    params: Default::default(),
                };
                match ctx.try_savepoint(|tx| service::export(tx, &params, &[], None))? {
                    Ok(id) => {
                        outcome = Outcome::Exported;
                        package = Some(id);
                    }
                    Err(e) => {
                        outcome = Outcome::Error;
                        message = Some(e.to_string());
                    }
                }
            }
            if let Some(m) = message {
                messages.push(FieldError::new(format!("rows[{}]", rows.len()), m));
            }
            rows.push(BatchDoc {
                doc_id: doc.id,
                form: Code::new(form.package.code.as_str())?,
                outcome: Code::new(outcome.code())?,
                package,
            });
        }
    }
    Ok(Batch {
        period: Code::new(period.to_string())?,
        forms: forms
            .iter()
            .map(|f| Code::new(f.package.code.as_str()))
            .collect::<Result<_>>()?,
        on: ctx.today(),
        rows,
        messages: Messages::new(messages),
    })
}

/// Builds the `regforms.documents.export` response from its receipt: every document of the run as
/// the database holds it, the ZIP files read from the journal (exported now, or earlier with the
/// scope `ALL`) and the ZIP dated with the day of the run.
pub fn answer(reads: &dyn InteractiveReads, done: &Batch) -> Result<BatchExported> {
    let period = ReportPeriod::parse(done.period.as_str())
        .map_err(|_| Error::internal(format!("період «{}»", done.period.as_str())))?;
    let mut rows = Vec::new();
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for (i, r) in done.rows.iter().enumerate() {
        let outcome = Outcome::parse(r.outcome.as_str())
            .ok_or_else(|| Error::internal(format!("стан «{}»", r.outcome.as_str())))?;
        let doc = reads.document(&r.doc_id)?;
        let type_label = reads
            .app()
            .document_meta(&doc.doc_type)
            .map(|m| m.label.clone())
            .unwrap_or_else(|| doc.doc_type.clone());
        let stored = match &r.package {
            Some(p) => journal::package_files(reads, p)?,
            None => Vec::new(),
        };
        let field = format!("rows[{i}]");
        rows.push(BatchRow {
            doc_id: doc.id,
            doc_type: doc.doc_type.clone(),
            type_label,
            number: doc.number.clone(),
            date: doc.date,
            form: r.form.as_str().to_string(),
            outcome,
            outcome_label: outcome.label().to_string(),
            file_name: stored.first().map(|(s, _)| s.file_name.clone()),
            message: done
                .messages
                .iter()
                .find(|m| m.field == field)
                .map(|m| m.message.clone()),
        });
        if outcome.zipped() {
            files.extend(stored.into_iter().map(|(s, bytes)| (s.file_name, bytes)));
        }
    }
    let count = |o: &[Outcome]| rows.iter().filter(|r| o.contains(&r.outcome)).count();
    let exported = count(&[Outcome::Exported]);
    let included = count(&[Outcome::Included]);
    let skipped = count(&[Outcome::AlreadyExported, Outcome::Draft]);
    let errors = count(&[Outcome::Error]);
    let names_in_zip: Vec<String> = files.iter().map(|(n, _)| n.clone()).collect();
    let codes: Vec<&str> = done.forms.iter().map(Code::as_str).collect();
    let download = if files.is_empty() {
        None
    } else {
        Some(service::zip_download(
            &format!(
                "{}_{}-{:02}.zip",
                codes.join("_"),
                period.year_of(),
                period.end().month()
            ),
            &files,
            done.on,
        )?)
    };
    let message = if rows.is_empty() {
        format!(
            "За {} документів для вивантаження немає",
            period.label().to_lowercase()
        )
    } else if files.is_empty() {
        "Нових документів для вивантаження немає: усі проведені документи періоду вже вивантажено (щоб отримати їх файли ще раз, оберіть «Усі проведені»)".to_string()
    } else {
        let mut parts = vec![format!("У ZIP {} файл(ів)", files.len())];
        if exported > 0 {
            parts.push(format!("вивантажено зараз — {exported}"));
        }
        if included > 0 {
            parts.push(format!("з журналу подань — {included}"));
        }
        if errors > 0 {
            parts.push(format!("з помилками не вивантажено — {errors}"));
        }
        parts.join(", ")
    };
    Ok(BatchExported {
        period,
        period_label: period.label(),
        forms: codes.iter().map(|c| c.to_string()).collect(),
        rows,
        exported,
        included,
        skipped,
        errors,
        files: names_in_zip,
        download,
        message,
    })
}
