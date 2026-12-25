//! The order on a regular allowance: document `hr.allowance_order` («Призначення / припинення
//! доплати») — a kind of accrual, a percent of the salary or a sum for a month, from a date and,
//! when known, to a date; a row «Припинити» ends it. The posted order writes the terms to the
//! register `hr.allowances`, the monthly payroll accrues them for every month of the span
//! ([`crate::payroll::calc::allowances`]).
//!
//! КЗпП ст. 97 ч. 2: the conditions and the sizes of the allowances and the extra pays are set by
//! the enterprise itself in the collective agreement with the norms of the law and of the
//! agreements; no norm sets a size for all, so the document checks only its own data. No standard
//! form of the order: the details of ст. 9 Закону № 996-XIV.

pub mod model;
pub mod print {
    pub mod allowance_order_print;
}

pub use model::{AllowanceLine, AllowanceOperation, AllowanceOrderHeader, AllowanceTables};

use std::collections::BTreeSet;

use engine::document::Phase;
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{AnyDocRef, DocDraft, DocInvariants, FieldSet, TypedRow};

use crate::domain::text::fmt_date;
use crate::hr::model::catalogs::employee::Employee;
use crate::hr::queries::allowances::allowances_excluding;
use crate::hr::queries::employment::Timeline;
use crate::hr::registers::hr_allowances::AllowanceRecord;
use crate::hr::registers::{DocId, info_write};
use crate::hr::rules::notices::HrDocNotice as N;

pub const ALLOWANCE_ORDER: &str = "hr.allowance_order";
/// The table part of the employees ([`AllowanceTables::F`]`.rows`).
pub const T_ROWS: &str = AllowanceTables::F.rows.name();

engine::document_kind!(
    /// «Призначення / припинення доплати».
    pub AllowanceOrder = ALLOWANCE_ORDER
);

impl DocumentType for AllowanceOrder {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ALLOWANCE_ORDER,
            "Призначення / припинення доплати",
            "Призначення і припинення доплат",
        )
        .keywords(&[
            "надбавка",
            "постійна доплата",
            "доплата за суміщення",
            "надбавка за класність",
            "вислуга років",
            "наказ про встановлення надбавки",
        ])
        .number_prefix("ДОП-")
        .printable()
        .fields(AllowanceOrderHeader::field_metas())
        .tables_of::<AllowanceTables>()
    }

    fn post(&self, _ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let mut set = MovementSet::new();
        for r in doc.table(AllowanceTables::F.rows)? {
            let active = r.operation == AllowanceOperation::Assign;
            let record = AllowanceRecord {
                employee: r.employee,
                kind: r.accrual_kind.0.to_string(),
                order: DocId(doc.id),
                active,
                percent: r.percent.filter(|_| active),
                amount: r.amount.filter(|_| active),
                to: r.date_to.filter(|_| active),
                full_month: active && r.full_month,
            };
            set.info(info_write(&record, doc.org, r.date_from));
        }
        Ok(set)
    }

    /// The payroll of a month of the allowance is already posted: that month is recalculated by
    /// «Заповнити» of its payroll or by the next one. The payroll is another document: a warning
    /// of the posting, not of the form.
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
        let posted = crate::payroll::PayrollDocs::load(ctx, &doc.org, None)?;
        let f = AllowanceLine::F;
        for (i, r) in doc.rows(T_ROWS).iter().enumerate() {
            let Some(from) = r.read(f.date_from)? else {
                continue;
            };
            let first = Period::of(from);
            if let Some(p) = posted.by_period.keys().copied().find(|p| *p >= first) {
                out.notice(Notice::on(
                    N::AllowancePayrollPosted,
                    FieldError::new(
                        format!("{T_ROWS}[{i}].{}", f.date_from.name()),
                        format!(
                            "Зарплату за {} уже проведено: різницю доплати за минулі місяці нарахує наступна відомість з місяцем дії в минулому",
                            p.label_ua()
                        ),
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// The invariants of the order (`engine::typed::DocInvariants`): every employee works on the first
/// day; an allowance has either a percent or a sum, more than zero, and its days in order; what is
/// stopped is in force; one employee and kind — one row from a date.
impl DocInvariants for AllowanceOrder {
    type Reading = DocDraft<AllowanceOrder>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let org = doc.doc.org;
        let (rows, f) = (AllowanceTables::F.rows, AllowanceLine::F);
        let mut seen = BTreeSet::new();
        for (i, r) in doc.tables.rows.iter().enumerate() {
            let (Some(e), Some(kind), Some(from)) = (r.employee, r.accrual_kind, r.date_from)
            else {
                continue;
            };
            let emp = Employee::load(ctx, &e.id())?;
            let tl = Timeline::load(ctx, &org, &emp)?;
            if !tl.is_employed_on(from) {
                errors.push(rows.row_error(
                    i,
                    f.employee,
                    format!(
                        "«{}» не працює в організації на {}",
                        emp.name,
                        fmt_date(from)
                    ),
                ));
            }
            if !seen.insert((e.id(), kind.0, from)) {
                errors.push(rows.row_error(
                    i,
                    f.accrual_kind,
                    format!(
                        "«{}» уже має в цьому наказі рядок цього виду з {}",
                        emp.name,
                        fmt_date(from)
                    ),
                ));
            }
            match r.operation {
                Some(AllowanceOperation::Stop) => {
                    let before = kernel::dates::prev_day(from);
                    let in_force =
                        allowances_excluding(ctx, &org, &emp, &tl, Some(AnyDocRef(doc.doc.id)))?
                            .into_iter()
                            .any(|s| {
                                s.kind == kind.0
                                    && s.from <= before
                                    && s.to.is_none_or(|t| before <= t)
                            });
                    if !in_force {
                        errors.push(rows.row_error(
                            i,
                            f.date_from,
                            format!(
                                "«{}» не має чинної доплати цього виду на {} — припиняти нічого",
                                emp.name,
                                fmt_date(before)
                            ),
                        ));
                    }
                }
                Some(AllowanceOperation::Assign) | None => {
                    match (r.percent, r.amount) {
                        (Some(p), None) if !p.is_zero() && !p.is_negative() => {}
                        (None, Some(a)) if a.is_positive() => {}
                        (Some(_), Some(_)) => errors.push(rows.row_error(
                            i,
                            f.amount,
                            "вкажіть або відсоток окладу, або суму на місяць",
                        )),
                        _ => errors.push(rows.row_error(
                            i,
                            f.percent,
                            "вкажіть відсоток окладу або суму на місяць, більші за нуль",
                        )),
                    }
                    if r.date_to.is_some_and(|to| to < from) {
                        errors.push(rows.row_error(
                            i,
                            f.date_to,
                            "останній день раніший за перший",
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Registers the document type and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.document(AllowanceOrder)
        .place("hr", 24)
        .print(print::allowance_order_print::AllowanceOrderPrint)
        .typed::<AllowanceOrder>()
        .invariants();
}
