//! Document `hr.vacation_opening` «Введення залишків відпусток»: the unused vacation
//! days by working year at the start of accounting in the program, written to `hr.vacation_days`.

pub mod model;

pub use model::{VacationOpeningRow, VacationOpeningTables};

use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, RegisterRecord};

use crate::hr::registers::hr_vacation_days::VacationDaysMove;

pub const VACATION_OPENING: &str = "hr.vacation_opening";

pub const T_ROWS: &str = VacationOpeningTables::F.rows.name();

engine::document_kind!(
    /// «Введення залишків відпусток»: balances where HR records did not start with the
    /// hire (ст. 11 Закону «Про відпустки»: unused days carry over). No entries.
    pub VacationOpening = VACATION_OPENING
);

impl DocumentType for VacationOpening {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            VACATION_OPENING,
            "Введення залишків відпусток",
            "Введення залишків відпусток",
        )
        .moves(&["hr.vacation_days"])
        .number_prefix("ЗЛВ-")
        .tables_of::<VacationOpeningTables>()
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        for r in doc.table(VacationOpeningTables::F.rows)? {
            let receipt = !r.days.is_negative();
            let m = VacationDaysMove {
                employee: r.employee,
                kind: r.kind,
                work_year: r.work_year,
                days: if receipt { r.days } else { -r.days },
            };
            set.movement(if receipt { m.receipt() } else { m.expense() });
        }
        Ok(set)
    }
}

/// Invariants of the opening balances (`engine::typed::DocInvariants`): at least one row; the days
/// of each row are not zero and have up to two decimals; the working year starts no later than the
/// date of the document.
impl DocInvariants for VacationOpening {
    type Reading = DocDraft<VacationOpening>;

    fn check_reads(
        doc: &Self::Reading,
        _ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let (rows, f) = (VacationOpeningTables::F.rows, VacationOpeningRow::F);
        if doc.tables.rows.is_empty() {
            errors.push(FieldError::new(rows.name(), "Додайте хоча б один рядок"));
        }
        for (i, r) in doc.tables.rows.iter().enumerate() {
            if r.days.is_some_and(|d| {
                d.is_zero()
                    || d.decimal().round_dp_with_strategy(2, kernel::ROUNDING) != d.decimal()
            }) {
                errors.push(rows.row_error(
                    i,
                    f.days,
                    "кількість днів — не нуль, до двох знаків після коми",
                ));
            }
            if let Some(w) = r.work_year
                && w > doc.doc.date
            {
                errors.push(rows.row_error(
                    i,
                    f.work_year,
                    "робочий рік починається пізніше за дату документа",
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(VacationOpening)
        .place("hr", 46)
        .typed::<VacationOpening>()
        .restricted()
        .invariants();
    m.contribute::<engine::access::Grants>(OPENING_TO_MANUAL_ENTRIES);
}

/// Vacation balances at the start of accounting open the books, like the opening balances. This is
/// a restricted type that the `manual_entries` brick grants, so by design the chief accountant
/// enters them, not the HR officer or the payroll accountant.
const OPENING_TO_MANUAL_ENTRIES: engine::access::Grant = engine::access::Grant::into_brick(
    engine::access::bricks::MANUAL_ENTRIES,
    &[engine::access::Part::doc::<VacationOpening>(
        engine::access::Level::Work,
    )],
);
