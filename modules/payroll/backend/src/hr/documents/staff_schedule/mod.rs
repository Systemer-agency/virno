//! Document `hr.staff_schedule` «Штатний розпис»: the staffing table, which is in force as a whole
//! from `effectiveDate` until the next one (the information register `hr.staff_schedule`); a
//! reduced or removed position is simply absent from the next table. The model form is додаток 4 до
//! наказу Мін'юсту від 09.07.2026 № 1860/5 (примірна, необов'язкова; minjust.gov.ua/n/22750, графи
//! звірено). Since 28.08.2025 no law requires a staffing table (ч. 3 ст. 64 of the Господарський
//! кодекс lost force, Закон № 4196-IX), but Мінекономіки holds that one should still be kept (лист
//! від 19.08.2025 № 4701-05/55169-09, known only from a secondary source).
//! [`crate::hr::queries::staffing`] gives the occupancy of the units.

pub mod model;
pub mod print {
    pub mod staff_schedule_print;
}

use crate::hr::rules::notices::HrDocNotice as N;
use engine::document::Phase;
use engine::notice::Notice;
use engine::people::position::PositionData;
use engine::prelude::*;
use engine::typed::{
    AnyDocRef, DocDraft, DocInvariants, FieldSet, FromBasis, Ref, Remainder, Taken, TypedRow,
};
use kernel::Percent;

pub use model::{
    FillParams, FillSource, StaffScheduleHeader, StaffScheduleKind, StaffScheduleTables,
    StaffScheduleTotals, StaffUnitRow,
};

use crate::domain::text::fmt_date;
use crate::hr::queries::staffing::{
    StaffRow, current_excluding, dec_text, name_of, occupancy, read_rows,
};
use crate::hr::registers::hr_staff_schedule::{STAFF_REGISTER, StaffScheduleRecord, StaffScope};
use crate::hr::registers::{DocId, info_write};

pub const STAFF_SCHEDULE: &str = "hr.staff_schedule";
/// The table part of the staff units ([`StaffScheduleTables::F`]`.units`).
pub const T_UNITS: &str = StaffScheduleTables::F.units.name();
pub const FILL: &str = "hr.staffSchedule.fill";

/// Where «Заповнити» takes the rows from (`source` of [`FILL`]).
pub const SOURCES: &[(&str, &str)] = FillSource::OPTIONS;

pub const KINDS: &[(&str, &str)] = StaffScheduleKind::OPTIONS;

engine::document_kind!(
    pub StaffSchedule = STAFF_SCHEDULE
);

impl DocumentType for StaffSchedule {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            STAFF_SCHEDULE,
            "Штатний розпис",
            "Штатні розписи",
        )
.total_labels(&[engine::meta::total_labels::TOTAL])
        .number_prefix("ШР-")
        // The label of the total of `fill`, so that no raw key is shown.
        .totals_of::<StaffScheduleTotals>()
        .printable()
        .based_on(&[STAFF_SCHEDULE])
        // The earlier schedule is only a template: every schedule is in force from its own date.
        .base_date(BaseDate::may_precede("the base schedule only fills the rows: every staff schedule is in force from its own date"))
        // A staff schedule has no side; the previous schedule fills the units.
        .base_side_none("a staff schedule has no side: the previous schedule only fills the units")
        .header_of::<StaffScheduleHeader>()
        .tables_of::<StaffScheduleTables>()
        .command(
            DocumentCommand::new(FILL, "Заповнити")
                .hint("За поточною розстановкою працівників або копією чинного розпису")
                .needs(&[StaffScheduleHeader::F.effective_date.name()])
                .params(FillParams::field_metas()),
        )
    }

    /// «Заповнити» proposes a copy of the staffing table in force on the day before `effectiveDate`
    /// if there is one (changes to a table start from it), and otherwise the placement of the
    /// employees (the organization's first table).
    fn command_params(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        method: &str,
    ) -> Result<Option<Value>> {
        if method != FILL {
            return Ok(None);
        }
        let Some(date) = doc.header.read(StaffScheduleHeader::F.effective_date)? else {
            return Ok(None);
        };
        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
        // cannot fail; the fallback is never taken
        let prev = date.pred_opt().unwrap_or(date);
        let source = match current_excluding(ctx, &doc.org, prev, Some(AnyDocRef(doc.id)))? {
            Some(_) => FillSource::Previous,
            None => FillSource::Employees,
        };
        let mut params = Row::new();
        params.write(FillParams::F.source, source);
        Ok(Some(Value::Object(params)))
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let f = StaffUnitRow::F;
        let mut units = StaffUnits::ZERO;
        let mut fund = Amount::ZERO;
        for r in doc.rows_mut(T_UNITS) {
            r.unset(f.monthly_fund);
            r.unset(f.classifier_code);
            if let Some(p) = r.read(f.position)?
                && let Some(item) = ctx.catalog_item_opt(&p.id())?
            {
                // The code of the card as it is, even if empty.
                let code = item.data.read_or_default(PositionData::F.classifier_code)?;
                r.write(f.classifier_code, code);
            }
            let row_units = r.read_or_default(f.units)?;
            let row = StaffRow {
                division: Id::new(),
                position: Id::new(),
                units: StaffUnits::new(row_units.value()),
                salary: r.read_or_default(f.salary)?,
                allowance: r.read_or_default(f.allowance)?,
                allowance_percent: r.read_or_default(f.allowance_percent)?,
            };
            let monthly = row.monthly_fund();
            r.write(f.monthly_fund, monthly);
            units += row_units;
            fund += monthly;
        }
        let totals = StaffScheduleTotals::F;
        doc.totals.write(totals.units, units);
        doc.totals.write(totals.total, fund);
        Ok(())
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let date = StaffScheduleHeader::read(&doc.header)?.effective_date;
        let mut set = MovementSet::new();
        let record = StaffScheduleRecord {
            scope: StaffScope::Org,
            doc: Some(DocId(doc.id)),
            effective_date: Some(date),
        };
        set.info(info_write(&record, doc.org, date));
        Ok(set)
    }

    /// A table dated before a later one in force (the positions occupied above the new table:
    /// [`DocumentType::check_books`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let h = StaffScheduleHeader::F;
        let Some(date) = doc.header.read(h.effective_date)? else {
            return Ok(());
        };
        let later = ctx
            .info_history(STAFF_REGISTER, Some(&doc.org), &[StaffScope::Org.code()])?
            .into_iter()
            .filter(|r| r.period > date && r.recorder != Some(doc.id))
            .min_by_key(|r| r.period);
        if let Some(l) = later {
            out.notice(Notice::on(
                N::StaffScheduleSuperseded,
                FieldError::new(
                    h.effective_date.name(),
                    format!(
                        "Є штатний розпис з {}: цей діятиме лише до {}",
                        fmt_date(l.period),
                        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
                        // cannot fail; the fallback is never taken
                        fmt_date(l.period.pred_opt().unwrap_or(l.period))
                    ),
                ),
            ));
        }
        Ok(())
    }

    /// The positions occupied above the new table read the orders of the employees (other
    /// documents): a warning of the posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit || !out.shows_warnings() {
            return Ok(());
        }
        let h = StaffScheduleHeader::F;
        let Some(date) = doc.header.read(h.effective_date)? else {
            return Ok(());
        };
        let occ = occupancy(ctx, &doc.org, date, None)?;
        for (i, r) in read_rows(doc)?.iter().enumerate() {
            let busy = occ.occupied(Some(Ref::new(r.division)), Some(Ref::new(r.position)));
            if busy > r.units.value() {
                out.notice(Notice::on(N::StaffScheduleUnitsOccupied, FieldError::new(
                    format!("{T_UNITS}[{i}].{}", StaffUnitRow::F.units.name()),
                    format!(
                        "Посада «{}» у підрозділі «{}» з {}: одиниць {}, зайнято {} — потрібне переведення або звільнення (ст. 49-2 КЗпП: попередження за 2 місяці)",
                        name_of(ctx, Some(r.position)),
                        name_of(ctx, Some(r.division)),
                        fmt_date(date),
                        dec_text(r.units.value()),
                        dec_text(busy)
                    ),
                )));
            }
        }
        Ok(())
    }
}

/// `hr.staffSchedule.fill`: `employees` takes the positions from the placement on `effectiveDate`
/// (Σ rates, the highest salary); `previous` takes the rows of the table in force on
/// `effectiveDate − 1`.
pub fn fill(ctx: &ReadCtx<'_>, doc: &mut Document, source: FillSource) -> Result<()> {
    let h = StaffScheduleHeader::F;
    let date = doc.header.read(h.effective_date)?.ok_or_else(|| {
        Error::field(
            format!("doc.header.{}", h.effective_date.name()),
            format!("Не заповнено поле «{}»", h.effective_date.label()),
        )
    })?;
    let rows: Vec<Row> = if source == FillSource::Previous {
        // saturate: calendar arithmetic on a date the program accepts (kernel::MIN_YEAR…MAX_YEAR)
        // cannot fail; the fallback is never taken
        let prev = date.pred_opt().unwrap_or(date);
        match current_excluding(ctx, &doc.org, prev, Some(AnyDocRef(doc.id)))? {
            Some((src, _)) => src.rows(T_UNITS).to_vec(),
            None => {
                return Err(Error::business(format!(
                    "На {} немає чинного штатного розпису: заповніть за розстановкою працівників",
                    fmt_date(prev)
                )));
            }
        }
    } else {
        let f = StaffUnitRow::F;
        let occ = occupancy(ctx, &doc.org, date, None)?;
        let mut out = Vec::new();
        for ((d, p), holders) in &occ.by_position {
            let Some(p) = p else { continue };
            let units = StaffUnits::ceil_quarter(
                holders
                    .iter()
                    .filter(|h| !h.replaced)
                    .map(|h| h.rate.value())
                    .sum(),
            );
            // saturate: a missing key or an empty list adds nothing, so the total is zero
            let salary = holders.iter().map(|h| h.salary).max().unwrap_or_default();
            let mut r = Row::new();
            // An employee whose card and orders name no division (as in the demo database) still
            // gives a row to «Заповнити»: the position stands with an empty division, which the
            // accountant chooses (the field is required).
            if let Some(d) = d {
                r.write(f.division, engine::typed::Ref::new(*d));
            }
            r.write(f.position, engine::typed::Ref::new(*p));
            r.write(f.units, units);
            r.write(f.salary, salary);
            out.push(r);
        }
        out
    };
    doc.tables.insert(T_UNITS.into(), rows);
    Ok(())
}

/// The number of staff units of a position (`kernel::StaffUnits`, Z1-d): a decimal with the step
/// 0,25, not a rate of an employee and not a quantity of goods; JSON `"1.5"`.
pub use kernel::StaffUnits;

/// The invariants of the staff schedule (`engine::typed::DocInvariants`): at least one unit; the
/// units are a positive multiple of 0,25, the salary is positive and the allowances are not
/// negative; a position appears once per division; only one schedule starts on a date. The schedule
/// is read as a draft; a malformed value is an error of its field and stops the document's own
/// checks.
impl DocInvariants for StaffSchedule {
    type Reading = DocDraft<StaffSchedule>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let mut seen = Vec::new();
        let (units, f) = (StaffScheduleTables::F.units, StaffUnitRow::F);
        if doc.tables.units.is_empty() {
            errors.push(FieldError::new(
                units.name(),
                "Додайте хоча б одну штатну одиницю",
            ));
        }
        for (i, r) in doc.tables.units.iter().enumerate() {
            if let Some(u) = r.units
                && !u.is_valid()
            {
                errors.push(units.row_error(
                    i,
                    f.units,
                    "кількість штатних одиниць — більше нуля, кратна 0,25",
                ));
            }
            if let Some(s) = r.salary
                && !s.is_positive()
            {
                errors.push(units.row_error(i, f.salary, "оклад має бути більшим за нуль"));
            }
            const NEGATIVE: &str = "надбавки не можуть бути від'ємними";
            if r.allowance.is_some_and(|v| v.is_negative()) {
                errors.push(units.row_error(i, f.allowance, NEGATIVE));
            }
            if r.allowance_percent.is_some_and(Percent::is_negative) {
                errors.push(units.row_error(i, f.allowance_percent, NEGATIVE));
            }
            if let (Some(d), Some(p)) = (r.division, r.position) {
                let (d, p) = (d.id(), p.id());
                if seen.contains(&(d, p)) {
                    errors.push(units.row_error(
                        i,
                        f.position,
                        format!(
                            "посада «{}» у підрозділі «{}» уже є в розписі",
                            name_of(ctx, Some(p)),
                            name_of(ctx, Some(d))
                        ),
                    ));
                }
                seen.push((d, p));
            }
        }
        let h = StaffScheduleHeader::F;
        if let Some(date) = doc.header.effective_date {
            let others = ctx.find::<StaffSchedule>(&DocFilter {
                org: Some(doc.doc.org),
                status: Some(DocStatus::Posted),
                include_deleted: Some(false),
                ..Default::default()
            })?;
            if let Some(o) = others
                .iter()
                .find(|o| o.doc.id != doc.doc.id && o.header.effective_date == date)
            {
                errors.push(h.effective_date.error(format!(
                    "З {} уже діє штатний розпис {}: внесіть зміни в нього або змініть дату",
                    fmt_date(date),
                    o.doc.number
                )));
            }
        }
        Ok(())
    }
}

/// A staff schedule created на підставі the previous one: a change to it, with its units as they
/// are stored (blank fields included). The accountant edits the copy.
impl FromBasis<StaffSchedule> for StaffSchedule {
    fn from_basis(
        basis: &DocDraft<StaffSchedule>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        doc.header
            .write(StaffScheduleHeader::F.kind, StaffScheduleKind::Change);
        doc.tables
            .insert(T_UNITS.into(), basis.doc.rows(T_UNITS).to_vec());
        Ok(taken.whole())
    }
}

/// Registers the document type and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(StaffSchedule)
        .place("hr", 12)
        .print(print::staff_schedule_print::StaffSchedulePrint)
        .typed::<StaffSchedule>()
        .invariants()
        .based_on::<StaffSchedule>();
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn staff_units_step() {
        assert_eq!(StaffUnits::ceil_quarter(dec!(1.1)).text(), "1.25");
        assert!(StaffUnits::new(dec!(0.75)).is_valid());
        assert!(!StaffUnits::new(dec!(0.3)).is_valid());
        assert!(!StaffUnits::ZERO.is_valid());
    }
}
