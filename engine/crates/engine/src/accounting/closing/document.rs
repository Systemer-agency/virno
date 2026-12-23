//! System document «Закриття місяця» (`month_closing`). Only the closing orchestrator creates and
//! posts it. Every closing step writes its movements on behalf of this document with
//! `source = <step code>`, so `doc.movements.get` and the GL reports drill down to it.
//!
//! Its `moves` (the client's «Рухи» panel, `related` registers) are the registers of the core
//! services ([`CORE_MOVES`]: the steps and calculators of any module move stock, settlements and
//! money on behalf of the closing) and the registers that every registered step declares
//! (`ClosingStep::registers`, added by `AppBuilder::build` for the closing recorder): the core does
//! not name the registers of the modules.

use crate::prelude::*;
use crate::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, FieldEnum, FieldSet, TableSet, TypedRow,
};

pub use super::orchestrator::StepStatus;

crate::document_kind!(
    /// «Закриття місяця»: the marker type of the system closing document.
    pub MonthClosing = "month_closing"
);
crate::typed_document!(MonthClosing => header = MonthClosingHeader, tables = MonthClosingTables);

/// Document type code.
pub const MONTH_CLOSING: &str = <MonthClosing as crate::typed::Kind>::CODE;

/// Registers of the core services the closing moves (stock, settlements with counterparties,
/// money): the registers of the modules come from the declarations of their steps.
pub const CORE_MOVES: &[&str] = &[
    crate::accounting::stock::STOCK,
    crate::accounting::settlements::register::REGISTER,
    crate::accounting::cash::register::REGISTER,
];

/// The tabular part with the result of every closing step (filled after the steps have run).
pub const STEPS_TABLE: &str = MonthClosingTables::F.steps.name();

/// Position of the closing document within the last day of the month: after every ordinary
/// document of that day.
pub const CLOSING_SEQ: i64 = i64::MAX - 1_000;

/// Kind of a closing by the month it belongs to.
#[derive(FieldEnum, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClosingKind {
    #[value(code = "MONTH", label = "Місячне")]
    Month,
    #[value(code = "QUARTER", label = "Квартальне")]
    Quarter,
    #[value(code = "YEAR", label = "Річне")]
    Year,
}

impl ClosingKind {
    /// The kind of the closing of `period`: a year for December, a quarter for March, June and
    /// September, a month for the rest.
    pub fn of(period: Period) -> Self {
        if period.is_year_end() {
            ClosingKind::Year
        } else if period.is_quarter_end() {
            ClosingKind::Quarter
        } else {
            ClosingKind::Month
        }
    }
}

/// Kind of a closing by the month it belongs to (its code).
pub fn closing_kind(period: Period) -> &'static str {
    ClosingKind::of(period).code()
}

/// The header of «Закриття місяця».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct MonthClosingHeader {
    #[field(
        label = "Період",
        read_only,
        hint = "Місяць, який закриває обробка «Закриття місяця»: його не змінюють у документі"
    )]
    pub period: Period,
    #[field(
        label = "Вид закриття",
        read_only,
        computed,
        hint = "Визначається за місяцем: грудень — річне, березень, червень і вересень — квартальне, решта — місячне"
    )]
    pub kind: ClosingKind,
    #[field(
        label = "Встановлено дату заборони змін",
        read_only,
        computed,
        default_value(json!(true)),
        hint = "Заповнює обробка «Закриття місяця»: чи встановила вона дату заборони змін на кінець місяця"
    )]
    pub lock: bool,
}

/// A row of «Кроки закриття»: the result of one step.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StepRow {
    // The step code is an identifier of the program: kept, not shown (trade-vat-c-09).
    #[field(label = "Код кроку", read_only, hidden)]
    pub code: Option<String>,
    #[field(label = "Крок", read_only)]
    pub label: Option<String>,
    #[field(
        label = "Стан",
        read_only,
        outcomes(&[
            (StepStatus::Done.code(), ValueOutcome::Done),
            (StepStatus::Skipped.code(), ValueOutcome::Neutral),
            (StepStatus::Error.code(), ValueOutcome::Failed),
            (StepStatus::Pending.code(), ValueOutcome::Pending),
        ])
    )]
    pub status: Option<StepStatus>,
    #[field(label = "Проводок і рухів", read_only)]
    pub movements: Option<i64>,
    #[field(label = "Попереджень", read_only)]
    pub warnings: Option<i64>,
    #[field(label = "Помилок", read_only)]
    pub errors: Option<i64>,
}

/// The table parts of «Закриття місяця».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct MonthClosingTables {
    #[table(label = "Кроки закриття")]
    pub steps: Vec<StepRow>,
}

impl DocumentType for MonthClosing {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(MONTH_CLOSING, "Закриття місяця", "Закриття місяців")
            .moves(CORE_MOVES)
            .system()
            .number_prefix("ЗМ-")
            .header_of::<MonthClosingHeader>()
            .tables_of::<MonthClosingTables>()
    }

    fn fill(&self, _r: &dyn InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): a damaged period of a draft sets no kind (the check of the field refuses it)
        if let Ok(Some(period)) = doc.header.read(MonthClosingHeader::F.period) {
            doc.header
                .write(MonthClosingHeader::F.kind, ClosingKind::of(period));
        }
        Ok(())
    }

    /// The document has no primary movements: the orchestrator writes the movements of every
    /// step separately (`replace_movements` with the step code as source).
    fn post(&self, _ctx: &PostingCtx<'_>, _doc: &Document) -> Result<MovementSet> {
        Ok(MovementSet::new())
    }
}

/// Only the orchestrator saves the document (a system document): the period is the month it closes,
/// and the date is that month's last day. A blank or malformed period is rejected as the required
/// read rejects it (`read_req(…)?`).
impl DocInvariants for MonthClosing {
    type Reading = DocDraft<MonthClosing>;

    fn check_reads(
        draft: &Self::Reading,
        _r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let doc = &draft.doc;
        let period = doc.header.read_req(MonthClosingHeader::F.period)?;
        if doc.date != period.last_day() {
            errors.push(FieldError::new(
                "date",
                format!(
                    "Дата закриття місяця має бути останнім днем періоду ({})",
                    kernel::format_date_ua(period.last_day())
                ),
            ));
        }
        Ok(())
    }
}

/// A new closing document for a period (not saved).
pub fn new_closing_document(org: Id, period: Period, lock: bool) -> Document {
    let mut doc = Document::new(MONTH_CLOSING, org, period.last_day());
    doc.seq = CLOSING_SEQ;
    fill_closing_document(&mut doc, period, lock);
    doc
}

/// Header and comment of a closing document.
pub fn fill_closing_document(doc: &mut Document, period: Period, lock: bool) {
    let header = MonthClosingHeader {
        period,
        kind: ClosingKind::of(period),
        lock,
    };
    header.write(&mut doc.header);
    // The document has always stated whether the closing set the lock date, `false` included
    // (writing a structure leaves out a blank `false`).
    doc.header
        .entry(MonthClosingHeader::F.lock.name())
        .or_insert(Value::Bool(lock));
    doc.comment = format!("Закриття місяця: {}", period.label_ua());
}

/// Whether the closing of a stored closing document set the lock date (`lock` of its header).
pub fn closing_locked(doc: &Document) -> Result<bool> {
    Ok(doc
        .header
        .read(MonthClosingHeader::F.lock)?
        // saturate: a blank flag means the flag is not set
        .unwrap_or(false))
}

/// Records in the closing document that it did not set the lock date (a reopened month).
pub fn mark_unlocked(header: &mut Row) {
    header.write(MonthClosingHeader::F.lock, false);
}

/// Writes the rows of «Кроки закриття» in place of the stored ones.
pub fn write_steps(tables: &mut crate::typed::Tables, steps: Vec<StepRow>) {
    // The rows are new: none of the stored ones is kept.
    tables.insert(STEPS_TABLE.to_string(), Vec::new());
    MonthClosingTables { steps }.write(tables);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert_eq!(closing_kind("2026-01".parse().unwrap()), "MONTH");
        assert_eq!(closing_kind("2026-06".parse().unwrap()), "QUARTER");
        assert_eq!(closing_kind("2026-12".parse().unwrap()), "YEAR");
    }

    #[test]
    fn new_document_is_at_the_end_of_the_month() {
        let org = Id::from_u128(1);
        let d = new_closing_document(org, "2026-02".parse().unwrap(), true);
        assert_eq!(d.date, kernel::parse_date("2026-02-28").unwrap());
        assert_eq!(d.seq, CLOSING_SEQ);
        let h = MonthClosingHeader::read(&d.header).unwrap();
        assert_eq!(h.period, "2026-02".parse().unwrap());
        assert_eq!(h.kind, ClosingKind::Month);
        assert!(h.lock);
        assert_eq!(d.header.get("period"), Some(&json!("2026-02")));
        assert_eq!(d.header.get("kind"), Some(&json!("MONTH")));
        // `false` is written too
        let d = new_closing_document(org, "2026-02".parse().unwrap(), false);
        assert_eq!(d.header.get("lock"), Some(&json!(false)));
        assert_eq!(d.comment, "Закриття місяця: лютий 2026");
    }
}
