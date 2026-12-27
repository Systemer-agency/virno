//! Report `closing.journal` «Журнал закриття періодів»: every recorded closing of the period, with
//! its steps, their entries and diagnostics. Drill-down goes from a month to its `month_closing`
//! document, from a step to the document's movements and from an entry to the document.

use engine::accounting::reports::PeriodParams;
use engine::prelude::*;
use engine::report::{ColumnKind, period_subtitle};
use engine::typed::{FieldSet, ReportRow, ReportRowValues, TypedRow};
use serde::Serialize;

use engine::closing::applicability::is_check;
use engine::closing::{MonthStatus, StepStatus, journal};

pub struct ClosingJournalReport;

/// The columns of the journal: a month, a step of it, an entry or a diagnostic of the step.
#[derive(ReportRow, Debug, Clone, PartialEq)]
pub struct JournalRow {
    #[column(label = "Період")]
    pub period: String,
    #[column(label = "Крок / проводка")]
    pub step: String,
    #[column(label = "Статус")]
    pub status: String,
    #[column(label = "Дт")]
    pub dr: String,
    #[column(label = "Кт")]
    pub cr: String,
    #[column(label = "Сума")]
    pub amount: Amount,
    #[column(label = "Зміст", kind = ColumnKind::Text)]
    pub content: String,
}

/// Parameter of the drill-down to a document's movements.
#[derive(Serialize)]
struct MovementsDrill {
    id: Id,
}

fn month_status_label(status: MonthStatus, failed: bool) -> &'static str {
    match (status, failed) {
        (MonthStatus::Closed, _) => "Закрито",
        (MonthStatus::NeedsReclose, _) => "Потребує перезакриття",
        (MonthStatus::Open, true) => "Помилка закриття",
        (MonthStatus::Open, false) => "Відкрито",
        (MonthStatus::BeforeStart, _) => "До початку обліку",
    }
}

/// The state of a step in a word. `check`: the step only checks, so a skipped one has passed; a
/// skipped step that writes had no data in the month.
fn step_status_label(status: StepStatus, check: bool) -> &'static str {
    match status {
        StepStatus::Done => "Виконано",
        StepStatus::Skipped if check => "Без зауважень",
        StepStatus::Skipped => "Немає даних",
        StepStatus::Error => "Помилка",
        StepStatus::Pending => "Не виконувався",
    }
}

fn severity_label(s: Severity) -> &'static str {
    match s {
        Severity::Info => "Інформація",
        Severity::Warning => "Попередження",
        Severity::Error => "Помилка",
    }
}

impl Report for ClosingJournalReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("closing.journal", "Журнал закриття періодів")
            .params(PeriodParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = PeriodParams::read(&engine::report::params_object(params)?)?;
        let org = p.org();
        let (from, to) = p.range()?;
        let c = JournalRow::F;
        let mut r = ReportResult::new(
            "Журнал закриття періодів",
            period_subtitle(from, to),
            JournalRow::columns(),
        );
        let mut grand = Amount::ZERO;
        for month in journal(ctx, &org, Period::of(from), Period::of(to))? {
            let entries = match month.doc_id {
                Some(id) => ctx.recorder_entries(&id)?,
                None => Vec::new(),
            };
            let month_total: Amount = entries.iter().map(|e| e.entry.amount).sum();
            grand += month_total;
            let mut row = ReportRow::new(0)
                .style(RowStyle::Group)
                .cell(
                    c.period.name(),
                    crate::domain::format::period_title(month.period),
                )
                .cell(
                    c.status.name(),
                    month_status_label(month.status, month.failed),
                )
                .amount(c.amount.name(), month_total)
                .cell(
                    c.content.name(),
                    format!(
                        "{} {}",
                        if month.failed {
                            "Спроба закриття"
                        } else {
                            "Виконано"
                        },
                        crate::domain::format::timestamp(&month.ran_at)
                    ),
                );
            if let Some(id) = month.doc_id {
                row = row.drill_row(c.period.name(), &[c.amount.name()], &Drill::document(id));
            }
            for step in &month.steps {
                let step_entries: Vec<&StoredGlEntry> =
                    entries.iter().filter(|e| e.source == step.code).collect();
                let step_total: Amount = step_entries.iter().map(|e| e.entry.amount).sum();
                let mut srow = ReportRow::new(1)
                    .cell(c.step.name(), step.label.as_str())
                    .cell(
                        c.status.name(),
                        step_status_label(step.status, is_check(ctx.app(), &step.code)),
                    )
                    .amount(c.amount.name(), step_total)
                    .cell(c.content.name(), format!("Рухів: {}", step.movements));
                if let Some(id) = month.doc_id
                    && step.movements > 0
                {
                    srow = srow.drill(
                        c.step.name(),
                        Drill::report(
                            engine::report::DocumentMovements::CODE,
                            serde_json::to_value(MovementsDrill { id })?,
                        ),
                    );
                }
                for e in step_entries {
                    srow = srow.child(
                        ReportRow::new(2)
                            .cell(c.dr.name(), e.entry.dr.as_str())
                            .cell(c.cr.name(), e.entry.cr.as_str())
                            .amount(c.amount.name(), e.entry.amount)
                            .cell(c.content.name(), e.entry.content.as_str())
                            .drill(c.amount.name(), Drill::document(e.recorder_id)),
                    );
                }
                for d in &step.diagnostics {
                    let mut text = d.message.clone();
                    if let Some(c) = &d.cause {
                        text.push_str(&format!(". Причина: {c}"));
                    }
                    if let Some(f) = &d.fix {
                        text.push_str(&format!(". Що зробити: {f}"));
                    }
                    let mut drow = ReportRow::new(2)
                        .cell(c.status.name(), severity_label(d.severity()))
                        .cell(c.content.name(), text);
                    match &d.link {
                        Some(Link::Document { id }) => {
                            drow = drow.drill(c.content.name(), Drill::document(*id));
                        }
                        Some(Link::Report { code, params }) => {
                            drow =
                                drow.drill(c.content.name(), Drill::report(code, params.clone()));
                        }
                        // A link to a catalog item: the journal has no drill to a card.
                        Some(Link::Catalog { .. } | Link::Policy { .. }) | None => {}
                    }
                    srow = srow.child(drow);
                }
                row = row.child(srow);
            }
            r.rows.push(row);
        }
        r.totals.write(JournalRow::F.amount, grand);
        Ok(r)
    }
}
