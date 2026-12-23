//! The results of `cash.bankStatement.preview` and `cash.bankStatement.import` as typed structs
//! with their JSON Schema (`result_schema`): the summary of the file, its checks, the lines with
//! what each was recognized as, and for the import the documents created, posted and skipped. As
//! everywhere in the API, a reference comes with its display value in `<field>$`.

use engine::closing::Severity;
use engine::notice::Notice;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::model::ops::Direction;
use crate::statement::analysis::{Analysis, AnalyzedLine};
use crate::statement::matcher::confidence_label;
use engine::cash::normalize_iban;

/// A check of the statement file for internal consistency and against the ledger: a notice of the
/// `cash` catalogue (`crate::rules::notices`) shaped as a diagnostic, with its severity (set by the
/// kind of the code; the client shows warnings, not information), its code, its message and the
/// action that fixes it. It is built only from a [`Notice`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "BankStatementCheck")]
pub struct StatementCheck {
    pub severity: Severity,
    /// The code of the catalogue (`cash.statement_balance_ok`, …).
    pub code: &'static str,
    pub message: String,
    /// What to do, in Ukrainian; `None` if the check is informational.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fix: Option<&'static str>,
}

impl From<Notice> for StatementCheck {
    fn from(n: Notice) -> Self {
        StatementCheck {
            severity: n.kind().severity(),
            code: n.code(),
            fix: n.spec().fix.how(),
            message: n.message().to_string(),
        }
    }
}

/// The account, the file and the totals of the statement.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementSummary")]
pub struct StatementSummary {
    pub bank_account: Id,
    #[serde(rename = "bankAccount$")]
    pub bank_account_name: String,
    pub iban: String,
    pub currency: String,
    /// `UTF-8`, `windows-1251` or `IBM866`.
    pub encoding: String,
    pub format_version: String,
    pub period_from: Option<Date>,
    pub period_to: Option<Date>,
    pub opening_balance: Option<Amount>,
    pub closing_balance: Option<Amount>,
    pub total_in: Amount,
    pub total_out: Amount,
    /// Lines in the file.
    pub documents: usize,
    /// Lines to import: neither skipped nor imported before.
    pub new: usize,
    pub duplicates: usize,
    /// New lines recognized with a confidence of 60 and more.
    pub recognized: usize,
}

/// A line that is not imported (another account, a repeated line) and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementSkippedMatch")]
pub struct SkippedMatch {
    /// `skipped`.
    pub kind: &'static str,
    /// Always empty.
    pub doc_type: Option<&'static str>,
    pub confidence: u8,
    pub confidence_label: &'static str,
    pub reason: String,
}

/// What a line was recognized as: the document type and the operation it becomes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementRecognizedMatch")]
pub struct RecognizedMatch {
    /// `ownAccount`, `vatTopup`, `tax`, `bankFee`, `currencyPurchase`, `cash`, `salary`,
    /// `accountable`, `loan`, `counterparty`, `invoice`, `unknown`.
    pub kind: &'static str,
    /// `cash.bank_receipt`, `cash.bank_payment` or `cash.currency_purchase`.
    pub doc_type: &'static str,
    #[serde(rename = "docType$")]
    pub doc_type_name: String,
    /// The operation of the money document (`header.operation`).
    pub operation: Option<&'static str>,
    /// 0–100.
    pub confidence: u8,
    /// «висока», «середня», «низька», «не розпізнано».
    pub confidence_label: &'static str,
    pub reason: String,
    #[serde(rename = "operation$", skip_serializing_if = "Option::is_none")]
    pub operation_name: Option<&'static str>,
    /// The counterparty was created during the import.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_counterparty: Option<bool>,
}

/// The match of a line: skipped or recognized.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "BankStatementLineMatch")]
pub enum LineMatchOutput {
    Skipped(SkippedMatch),
    Recognized(RecognizedMatch),
}

/// A payment document of the statement and what it was recognized as.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementLine")]
pub struct StatementLine {
    /// 1-based index of the document in the file.
    pub index: usize,
    pub number: String,
    /// The booking date (`ДатаПоступило` / `ДатаСписано`, otherwise `Дата`).
    pub date: Date,
    pub amount: Amount,
    /// Empty when the line is not of the chosen account.
    pub direction: Option<Direction>,
    pub counterparty_name: String,
    pub counterparty_code: String,
    pub counterparty_iban: String,
    pub purpose: String,
    /// `new`, `duplicate` or `skipped`.
    pub status: &'static str,
    /// The document that already reflects the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duplicate_of: Option<Id>,
    #[serde(rename = "duplicateOf$", skip_serializing_if = "Option::is_none")]
    pub duplicate_of_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub counterparty: Option<Id>,
    #[serde(rename = "counterparty$", skip_serializing_if = "Option::is_none")]
    pub counterparty_repr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contract: Option<Id>,
    #[serde(rename = "contract$", skip_serializing_if = "Option::is_none")]
    pub contract_repr: Option<String>,
    /// The paid invoice of the customer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub invoice: Option<Id>,
    #[serde(rename = "invoice$", skip_serializing_if = "Option::is_none")]
    pub invoice_repr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax: Option<Id>,
    #[serde(rename = "tax$", skip_serializing_if = "Option::is_none")]
    pub tax_repr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub employee: Option<Id>,
    #[serde(rename = "employee$", skip_serializing_if = "Option::is_none")]
    pub employee_repr: Option<String>,
    #[serde(rename = "match")]
    pub matched: Option<LineMatchOutput>,
}

/// `cash.bankStatement.preview`: the recognition report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "BankStatementParsed")]
pub struct ParsedStatement {
    pub summary: StatementSummary,
    pub checks: Vec<StatementCheck>,
    pub lines: Vec<StatementLine>,
}

/// A line the import did not turn into a document.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementSkippedLine")]
pub struct SkippedLine {
    pub index: usize,
    pub reason: String,
    /// The document that already reflects the line.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
}

/// A line whose document was not saved, or saved and not posted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "BankStatementImportError")]
pub struct ImportError {
    pub index: usize,
    /// The draft saved but not posted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_id: Option<Id>,
    pub message: String,
}

/// `cash.bankStatement.import`: the documents created and posted, the lines skipped and the
/// errors. The recognition report of the file is `cash.bankStatement.preview` (before the import;
/// a command answers what it wrote).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[schemars(rename = "BankStatementImported")]
pub struct ImportedStatement {
    pub created: Vec<Id>,
    pub posted: Vec<Id>,
    /// The counterparties created for unknown codes (`createCounterparties`).
    pub counterparties: Vec<Id>,
    pub skipped: Vec<SkippedLine>,
    pub errors: Vec<ImportError>,
}

engine::receipt! {
    /// The receipt of `cash.bankStatement.import`: the documents it created and posted, and a
    /// message for each skipped or failed line (`field` is the line `lines[i]`, `params` hold its
    /// `index` in the file and the document `docId`; the text is computed inside the call).
    pub struct StatementImported {
        pub created: Vec<Id>,
        pub posted: Vec<Id>,
        pub counterparties: Vec<Id>,
        pub skipped: engine::usecase::Messages,
        pub errors: engine::usecase::Messages,
    }
}

/// A message of a line of the file (why it was skipped or failed): its index and the document,
/// if any.
pub(in crate::statement) fn line_notice(
    index: usize,
    doc: Option<Id>,
    message: String,
) -> Result<FieldError> {
    Ok(FieldError::new(format!("lines[{index}]"), message)
        .with_params(&LineOfStatement { index, doc_id: doc })?)
}

/// The params of a notice about a line of the statement: its index and the document, if any;
/// [`StatementImported::result`] reads them back.
#[derive(Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct LineOfStatement {
    index: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    doc_id: Option<Id>,
}

impl StatementImported {
    /// The result of the import (`BankStatementImported`), built from the receipt.
    pub fn result(&self) -> Result<ImportedStatement> {
        Ok(ImportedStatement {
            created: self.created.clone(),
            posted: self.posted.clone(),
            counterparties: self.counterparties.clone(),
            skipped: self
                .skipped
                .iter()
                .map(|n| {
                    let line: LineOfStatement = n.params_as()?;
                    Ok(SkippedLine {
                        index: line.index,
                        reason: n.message.clone(),
                        doc_id: line.doc_id,
                    })
                })
                .collect::<Result<_>>()?,
            errors: self
                .errors
                .iter()
                .map(|n| {
                    let line: LineOfStatement = n.params_as()?;
                    Ok(ImportError {
                        index: line.index,
                        doc_id: line.doc_id,
                        message: n.message.clone(),
                    })
                })
                .collect::<Result<_>>()?,
        })
    }
}

/// The label of a document type (its code if the type is not in the build).
fn doc_type_label(ctx: &ReadCtx<'_>, code: &str) -> String {
    ctx.app()
        .document_meta(code)
        .map(|m| m.label.clone())
        .unwrap_or_else(|| code.to_string())
}

/// A reference with its display value.
fn with_repr(ctx: &ReadCtx<'_>, id: Option<Id>) -> Result<(Option<Id>, Option<String>)> {
    match id {
        Some(id) => Ok((Some(id), Some(ctx.repr(&id.to_string())?))),
        None => Ok((None, None)),
    }
}

/// A line as the methods return it.
pub(in crate::statement) fn line(ctx: &ReadCtx<'_>, line: &AnalyzedLine) -> Result<StatementLine> {
    let other = line.other();
    let status = if line.skip_reason.is_some() {
        "skipped"
    } else if line.duplicate_of.is_some() {
        "duplicate"
    } else {
        "new"
    };
    let (duplicate_of, duplicate_of_name) = with_repr(ctx, line.duplicate_of)?;
    let mut out = StatementLine {
        index: line.doc.index,
        number: line.doc.number.clone(),
        date: line.date,
        amount: line.doc.amount,
        direction: line.direction,
        counterparty_name: other.name.clone(),
        counterparty_code: other.code.clone(),
        counterparty_iban: other.iban.clone(),
        purpose: line.doc.purpose.clone(),
        status,
        duplicate_of,
        duplicate_of_name,
        counterparty: None,
        counterparty_repr: None,
        contract: None,
        contract_repr: None,
        invoice: None,
        invoice_repr: None,
        tax: None,
        tax_repr: None,
        employee: None,
        employee_repr: None,
        matched: None,
    };
    out.matched = match (&line.skip_reason, &line.matched) {
        (Some(reason), _) => Some(LineMatchOutput::Skipped(SkippedMatch {
            kind: "skipped",
            doc_type: None,
            confidence: 0,
            confidence_label: confidence_label(0),
            reason: reason.clone(),
        })),
        (None, Some(m)) => {
            (out.counterparty, out.counterparty_repr) = with_repr(ctx, m.counterparty)?;
            (out.contract, out.contract_repr) = with_repr(ctx, m.contract)?;
            (out.invoice, out.invoice_repr) = with_repr(ctx, m.invoice)?;
            (out.tax, out.tax_repr) = with_repr(ctx, m.tax)?;
            (out.employee, out.employee_repr) = with_repr(ctx, m.employee)?;
            Some(LineMatchOutput::Recognized(RecognizedMatch {
                kind: m.kind,
                doc_type: m.doc_type,
                doc_type_name: doc_type_label(ctx, m.doc_type),
                operation: m.operation.map(|o| o.code()),
                confidence: m.confidence,
                confidence_label: confidence_label(m.confidence),
                reason: m.reason.clone(),
                operation_name: m.operation.map(|o| o.label()),
                created_counterparty: m.created_counterparty.then_some(true),
            }))
        }
        (None, None) => None,
    };
    Ok(out)
}

/// The summary of an analysis.
pub(in crate::statement) fn summary(a: &Analysis) -> StatementSummary {
    let iban = normalize_iban(&a.holder.iban);
    let section = a.statement.sections.iter().find(|s| s.iban == iban);
    let total = |dir: Direction| -> Amount {
        a.lines
            .iter()
            .filter(|l| l.direction == Some(dir) && l.skip_reason.is_none())
            .map(|l| l.doc.amount)
            .sum()
    };
    StatementSummary {
        bank_account: a.holder.id,
        bank_account_name: a.holder.name.clone(),
        iban,
        currency: a.holder.currency.clone(),
        encoding: a.statement.encoding.clone(),
        format_version: a.statement.version.clone(),
        period_from: section.and_then(|s| s.from).or(a.statement.from),
        period_to: section.and_then(|s| s.to).or(a.statement.to),
        opening_balance: section.and_then(|s| s.opening),
        closing_balance: section.and_then(|s| s.closing),
        total_in: total(Direction::In),
        total_out: total(Direction::Out),
        documents: a.lines.len(),
        new: a.lines.iter().filter(|l| l.is_new()).count(),
        duplicates: a.lines.iter().filter(|l| l.duplicate_of.is_some()).count(),
        recognized: a
            .lines
            .iter()
            .filter(|l| l.is_new() && l.matched.as_ref().is_some_and(|m| m.confidence >= 60))
            .count(),
    }
}
