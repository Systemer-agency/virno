//! «Довідка-розрахунок закриття місяця», the default print form of the document `month_closing`:
//! the accounting note (бухгалтерська довідка) on whose basis the closing entries of a month are
//! recorded.
//!
//! Mandatory details of a primary document (Art. 9 of Law 996-XIV): the title, number and date, the
//! organization, the content of the operation (the reporting period, the kind of the closing, every
//! closing step with its state, the number of entries and movements and their amount, the results
//! of the checks and calculations of the steps), the entries by step with the total and the total
//! in words, the positions and names of the persons who drew it up and checked it.

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{FieldSet, TypedRow};
use engine::{Names, StoredGlEntry};
use print::data::{self, Col, Frame, Signature, Table};
use print::{format, words};
use serde::Serialize;

use engine::closing::document::MONTH_CLOSING;
use engine::closing::{
    ClosingKind, MonthClosingHeader, MonthClosingTables, StepResult, StepStatus, journal,
};

/// Code of the form.
pub const CLOSING_CERTIFICATE: &str = "closing.certificate";

const TEMPLATE: &str = include_str!("../../../templates/closing_certificate.typ");

/// Title of the form.
const TITLE: &str = "Довідка-розрахунок закриття місяця";

/// «Довідка-розрахунок закриття місяця».
pub struct ClosingCertificate;

/// The state of a step in a word. `check`: the step only checks, so a skipped one has passed; a
/// skipped step that writes had no data in the month.
fn status_label(status: Option<StepStatus>, check: bool) -> &'static str {
    match status {
        Some(StepStatus::Done) => "Виконано",
        Some(StepStatus::Skipped) if check => "Без зауважень",
        Some(StepStatus::Skipped) => "Немає даних",
        Some(StepStatus::Error) => "Помилка",
        Some(StepStatus::Pending) | None => "Не виконано",
    }
}

fn kind_label(kind: Option<ClosingKind>) -> &'static str {
    match kind {
        Some(ClosingKind::Quarter) => "квартальне (з розрахунком податку на прибуток)",
        Some(ClosingKind::Year) => "річне (зі списанням сальдо рахунку 79 на рахунок 44)",
        Some(ClosingKind::Month) | None => "місячне",
    }
}

/// The entries of a step under its title.
#[derive(Serialize)]
pub struct EntriesGroup {
    title: String,
    table: Table,
}

/// A diagnostic of a step.
#[derive(Serialize)]
pub struct ResultItem {
    severity: &'static str,
    text: String,
}

/// The diagnostics of a step.
#[derive(Serialize)]
pub struct StepResults {
    step: String,
    items: Vec<ResultItem>,
}

/// The data of the form (the keys of `closing_certificate.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CertificateData {
    frame: Frame,
    title: &'static str,
    number: String,
    date: String,
    subtitle: String,
    org: Party,
    /// The period, the kind of the closing and the lock date: label and value.
    info: [[String; 2]; 3],
    steps: Table,
    not_applicable: Option<String>,
    results: Vec<StepResults>,
    groups: Vec<EntriesGroup>,
    posted: bool,
    total: String,
    words: Option<String>,
    signatures: [Signature; 2],
}

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::Info => "",
        Severity::Warning => "Попередження",
        Severity::Error => "Помилка",
    }
}

/// `361: ТОВ «Альфа»; Договір № П-1` — an account with the names of its subconto values.
fn side(names: &Names<'_>, account: &str, subs: &[Option<String>; 3]) -> String {
    let subs: Vec<String> = subs.iter().flatten().map(|v| names.get(v)).collect();
    if subs.is_empty() {
        account.to_string()
    } else {
        format!("{account}: {}", subs.join("; "))
    }
}

/// The entries of one step as a table with the total row.
fn step_entries_table(names: &Names<'_>, entries: &[&StoredGlEntry]) -> (Table, Amount) {
    let mut t = Table::new(vec![
        Col::center("№"),
        Col::text("Дебет", 3),
        Col::text("Кредит", 3),
        Col::number("Сума, грн"),
        Col::text("Зміст операції", 4),
    ])
    .size(75);
    let mut total = Amount::ZERO;
    for (i, e) in entries.iter().enumerate() {
        total += e.entry.amount;
        t.row(vec![
            (i + 1).to_string(),
            side(names, &e.entry.dr, &e.entry.dr_sub),
            side(names, &e.entry.cr, &e.entry.cr_sub),
            format::amount(e.entry.amount),
            e.entry.content.clone(),
        ]);
    }
    t.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        String::new(),
        format::amount(total),
        String::new(),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    (t, total)
}

/// The diagnostics of the steps of the recorded closing of this document (the closing table keeps
/// them; the document keeps only the counts).
fn recorded_steps(ctx: &PrintCtx<'_>, doc: &Document, period: Period) -> Result<Vec<StepResult>> {
    Ok(journal(ctx, &doc.org, period, period)?
        .into_iter()
        .find(|j| j.doc_id == Some(doc.id))
        .map(|j| j.steps)
        // saturate: a closing without a journal of its steps prints no counts
        .unwrap_or_default())
}

/// Form data.
pub fn certificate_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<CertificateData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let h = MonthClosingHeader::read_draft(&doc.header).strict()?;
    // The system document is saved with its period only (`engine::closing::document`, validate).
    let period = doc.header.read_req(MonthClosingHeader::F.period)?;
    let names = ctx.names();
    let posted = doc.status == DocStatus::Posted;
    let entries = if posted {
        ctx.recorder_entries(&doc.id)?
    } else {
        Vec::new()
    };
    let mut by_source: BTreeMap<&str, Vec<&StoredGlEntry>> = BTreeMap::new();
    for e in &entries {
        by_source.entry(e.source.as_str()).or_default().push(e);
    }
    let mut recorded = recorded_steps(ctx, doc, period)?;
    // Steps that do not apply to the organization and did nothing are not listed, as on the closing
    // screen (one rule, `engine::closing::applicability`).
    engine::closing::applicability::mark(ctx, &doc.org, period, &mut recorded)?;

    let mut steps = Table::new(vec![
        Col::center("№"),
        Col::text("Крок закриття", 3),
        Col::center("Стан"),
        Col::number("Проводок і рухів"),
        Col::number("Сума проводок, грн"),
    ]);
    let mut groups = Vec::new();
    let mut results = Vec::new();
    let mut total = Amount::ZERO;
    let mut listed: Vec<String> = Vec::new();
    let mut i = 0usize;
    for row in doc.table_draft(MonthClosingTables::F.steps).strict()? {
        // saturate: a step row without a code prints an empty cell
        let code = row.code.unwrap_or_default();
        // saturate: a step row without a code prints an empty cell
        let label = row.label.unwrap_or_default();
        // saturate: a step row without a code prints an empty cell
        let step_entries = by_source.get(code.as_str()).cloned().unwrap_or_default();
        let check = engine::closing::applicability::is_check(ctx.app(), &code);
        if step_entries.is_empty()
            && recorded
                .iter()
                .any(|s| s.code == code && s.not_applicable.is_some())
        {
            listed.push(code);
            continue;
        }
        let sum: Amount = step_entries.iter().map(|e| e.entry.amount).sum();
        steps.row(vec![
            (i + 1).to_string(),
            label.clone(),
            status_label(row.status, check).to_string(),
            // saturate: a step without its count of movements prints 0
            format::int(row.movements.unwrap_or(0)),
            format::amount_or_blank(sum),
        ]);
        if !step_entries.is_empty() {
            let (table, sum) = step_entries_table(&names, &step_entries);
            total += sum;
            groups.push(EntriesGroup {
                title: format!("{}. {label}", i + 1),
                table,
            });
        }
        if let Some(s) = recorded.iter().find(|s| s.code == code)
            && !s.diagnostics.is_empty()
        {
            let items: Vec<ResultItem> = s
                .diagnostics
                .iter()
                .map(|d| ResultItem {
                    severity: severity_label(d.severity()),
                    text: d.message.clone(),
                })
                .collect();
            results.push(StepResults {
                step: format!("{}. {label}", i + 1),
                items,
            });
        }
        listed.push(code);
        i += 1;
    }
    let not_applicable = engine::closing::applicability::summary(&recorded);
    // Entries of sources that are not in the steps table (a step registered later).
    for (source, list) in &by_source {
        if listed.iter().any(|c| c == source) {
            continue;
        }
        let (table, sum) = step_entries_table(&names, list);
        total += sum;
        groups.push(EntriesGroup {
            title: format!("Інші проводки закриття ({source})"),
            table,
        });
    }
    steps.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        String::new(),
        String::new(),
        format::amount(total),
    ]);
    steps.fit_width(data::PORTRAIT_WIDTH_MM);

    let lock_text = if h.lock == Some(true) {
        format!("встановлено по {}", format::date(period.last_day()))
    } else {
        "не встановлювалась".to_string()
    };
    Ok(CertificateData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        subtitle: format!("за {}", format::period(period)),
        info: [
            ["Звітний період".to_string(), format::period(period)],
            ["Вид закриття".to_string(), kind_label(h.kind).to_string()],
            ["Дата заборони змін".to_string(), lock_text],
        ],
        steps,
        not_applicable,
        results,
        groups,
        posted,
        total: format::amount(total),
        words: (!total.is_zero()).then(|| words::words_uah(total)),
        signatures: [
            Signature::new("Склав", "Бухгалтер", &engine::kernel::SignatoryName::BLANK),
            Signature::new("Перевірив", "Головний бухгалтер", &org.accountant_name),
        ],
        org,
    })
}

impl PrintForm for ClosingCertificate {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CLOSING_CERTIFICATE, TITLE)
            .document(MONTH_CLOSING)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "довідка-розрахунок друкується з документа «Закриття місяця»",
            ));
        };
        data::source(
            TEMPLATE,
            &certificate_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels() {
        for check in [true, false] {
            assert_eq!(status_label(Some(StepStatus::Done), check), "Виконано");
            assert_eq!(status_label(Some(StepStatus::Error), check), "Помилка");
            assert_eq!(
                status_label(Some(StepStatus::Pending), check),
                "Не виконано"
            );
        }
        assert_eq!(
            status_label(Some(StepStatus::Skipped), true),
            "Без зауважень"
        );
        assert_eq!(
            status_label(Some(StepStatus::Skipped), false),
            "Немає даних"
        );
        assert_eq!(kind_label(Some(ClosingKind::Month)), "місячне");
        assert_eq!(severity_label(Severity::Warning), "Попередження");
    }
}
