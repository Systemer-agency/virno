//! The latest days for paying the wages, and what stays unpaid after them. This is the one place of
//! these deadlines for the report № 3-борг and the indicators of «Зарплата».
//!
//! * **The salary of a month** — «не пізніше семи днів після закінчення періоду, за який
//!   здійснюється виплата» (ч. 1 ст. 115 КЗпП; ч. 1 ст. 24 Закону «Про оплату праці»): the number
//!   of days of the dated norm `payroll.salary_term_days` after the last day of the month.
//! * **The salary of the first half of a month**: its period is the first half, the 1st–15th (ч. 3
//!   ст. 115 names the payment «за першу половину місяця»; ЦК ст. 254 ч. 3: «Строк, що визначений у
//!   півмісяця, дорівнює п'ятнадцяти дням»), so it is the same number of days of the norm after the
//!   15th: the 22nd.
//! * For both, a day off moves the deadline to the working day before (ч. 2 ст. 115:
//!   «напередодні»). The holidays under martial law are working days and move nothing (ч. 6 ст. 6
//!   Закону № 2136-IX). The calendar of the norms ([`Calendar`]) applies this.
//! * **The vacation pay** — «Заробітна плата працівникам за весь час відпустки виплачується до
//!   початку відпустки, якщо інше не передбачено законодавством, трудовим або колективним
//!   договором» (ч. 1 ст. 21 Закону «Про відпустки» у ред. Закону № 2352-IX; ч. 5 ст. 115 КЗпП says
//!   this of the annual one). This holds for any vacation the employer pays (a vacation without pay
//!   accrues nothing). The pay of a vacation is wages (ч. 5 ст. 115 КЗпП, ч. 1 ст. 21 name it so),
//!   and wages are paid on working days, on a day off «напередодні» (ч. 1, 2 ст. 115 say this
//!   directly). So the latest day is the day before the vacation starts or, if that is a day off,
//!   the working day before it. A contract may set another deadline, which chekchek does not know:
//!   the indicator only warns.
//!
//! What is unpaid: the same lots as 3-борг
//! ([`crate::payroll::reports::stat::arrears::lots_at_by`]), by the same rule with another
//! «oldest». A payment that names what it pays (by «За місяць», by the document it was entered «на
//! підставі», or by the act of its row) pays that month or document first. So «Виплата зарплати»
//! «за травень» pays the salary of May, whatever deadlines are earlier (the personal account shows
//! May paid; Роз'яснення Держстату до № 3-борг розд. І п. 3 on the source of the indicators holds
//! for the deadlines too). The rest (the payments without a month, and what a named one paid beyond
//! its debt) is accounted for in the balance of 661 / 663 of a person. This balance is laid over
//! what the named payments left, by the latest days, the latest first, so such a payment pays the
//! earliest deadline first. «The oldest» of the deadlines is the earliest latest day, not the
//! oldest document: «Відпустку» is posted a week or two before its start, and after it comes the
//! salary of the month with an earlier deadline. Within a named month the earliest deadline is also
//! paid first (the first half before the month). The report «Строки виплати зарплати» and the
//! indicators of «Зарплата» read this one function.

use std::collections::{BTreeMap, BTreeSet};

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::hr::Calendar;
use crate::hr::{VacationHeader, doc_types};
use crate::payroll::calc::ACCRUAL_DOC;
use crate::payroll::documents::interim::ADVANCE_DOC;
use crate::payroll::documents::payroll_accrual::model::PayrollAccrualHeader;
use crate::payroll::documents::salary_advance::{SalaryAdvanceHeader, first_half_end};
use crate::payroll::model::norms::SALARY_TERM_DAYS;
use crate::payroll::reports::stat::arrears::{Category, Lot, lots_at_by};

/// `d`, or the nearest working day before it (ч. 2 ст. 115 КЗпП). This is the one rule of the pay
/// days (`engine::meta::base_date::working_on_or_before`), used for the demo pay day
/// `DemoDay::PayDay` too.
fn working_or_before(cal: &Calendar, d: NaiveDate) -> Result<NaiveDate> {
    engine::meta::base_date::working_on_or_before(d, &mut |day| Ok(cal.is_working_day(day)))
}

/// `end` of the period plus the days of `payroll.salary_term_days`; a day off moves to the working
/// day before. If the norm is not in force (before 19.11.2010), it is `end` itself.
fn after_period(ctx: &dyn PostingReads, cal: &Calendar, end: NaiveDate) -> Result<NaiveDate> {
    let d = match SALARY_TERM_DAYS.on(ctx, end)? {
        Some(days) => kernel::dates::add_days(end, days.get()),
        None => end,
    };
    working_or_before(cal, d)
}

/// The latest day for paying the salary of month `p` (ч. 1, 2 ст. 115 КЗпП): 31.03.2026 + 7 =
/// 07.04.2026.
pub fn month_due(ctx: &dyn PostingReads, cal: &Calendar, p: Period) -> Result<NaiveDate> {
    after_period(ctx, cal, p.last_day())
}

/// The latest day for paying the salary of the first half of month `p`: 15.03.2026 + 7 =
/// 22.03.2026, a Sunday, so 20.03.2026.
pub fn first_half_due(ctx: &dyn PostingReads, cal: &Calendar, p: Period) -> Result<NaiveDate> {
    after_period(ctx, cal, first_half_end(p))
}

/// What a lot pays and so its latest day.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Term {
    /// The salary of the month («Нарахування зарплати» of the month).
    Month(Period),
    /// The salary of the first half of the month («Нарахування за першу половину місяця»).
    FirstHalf(Period),
    /// The pay of a vacation that starts on the date.
    Vacation(NaiveDate),
}

/// An unpaid part of an accrual document with its latest day.
#[derive(Debug, Clone)]
pub struct DueLot {
    pub lot: Lot,
    pub term: Term,
    /// The last day the payment is in time; late from the next day.
    pub due: NaiveDate,
}

impl DueLot {
    /// Late on `date`: its latest day has passed.
    pub fn late_on(&self, date: NaiveDate) -> bool {
        self.due < date
    }
}

/// What the accrual document `id` pays, and its latest day. `None` for an accrual with a deadline
/// of its own (a dismissal, a compensation, an act, sick pay), which is not counted here.
fn term_of(ctx: &ReadCtx<'_>, cal: &Calendar, doc: &Document) -> Result<Option<(Term, NaiveDate)>> {
    let term = match doc.doc_type.as_str() {
        ACCRUAL_DOC => Term::Month(doc.header.read_req(PayrollAccrualHeader::F.period)?),
        ADVANCE_DOC => Term::FirstHalf(doc.header.read_req(SalaryAdvanceHeader::F.period)?),
        doc_types::VACATION => Term::Vacation(doc.header.read_req(VacationHeader::F.start_date)?),
        _ => return Ok(None),
    };
    let due = match term {
        Term::Month(p) => month_due(ctx, cal, p)?,
        Term::FirstHalf(p) => first_half_due(ctx, cal, p)?,
        // saturate: the first representable date has no day before
        Term::Vacation(start) => working_or_before(cal, start.pred_opt().unwrap_or(start))?,
    };
    Ok(Some((term, due)))
}

/// The unpaid parts of the salary of a month, of the salary of the first half of a month and of the
/// vacation pay at the end of `on`, each with its latest day. A payment that names a month or a
/// document pays it first. The balance of a person is laid over what is left, by the latest days,
/// the latest first, so a payment without a month pays the earliest deadline first. The other
/// accruals (a dismissal, a compensation, an act, sick pay of the Fund) have deadlines of their own
/// and are not shown here. They still take their share of the balance, in the order of the date of
/// the document, which is the earliest day they can be due (ст. 116 КЗпП: a dismissal is due on its
/// day).
pub fn unpaid_on(ctx: &ReadCtx<'_>, org: &Id, on: NaiveDate) -> Result<Vec<DueLot>> {
    let cal = Calendar::load(ctx)?;
    let mut terms: BTreeMap<Id, Option<(Term, NaiveDate)>> = BTreeMap::new();
    // The headers of the documents that have a deadline are read at once (a deadline needs only the
    // header): a statement per lot would be the N+1 of the signals of «Зарплата». Every document of
    // the three types of the organization is there, in any state, marked for deletion too. So a lot
    // whose document is not there is of another type, an accrual with a deadline of its own
    // ([`term_of`] gives `None`), and is not read (on the demo database of production that would be
    // 789 reads by id per signal).
    let heads: BTreeMap<Id, Document> = ctx
        .all_document_heads(&DocFilter {
            org: Some(*org),
            types: Some(vec![
                ACCRUAL_DOC.to_string(),
                ADVANCE_DOC.to_string(),
                doc_types::VACATION.to_string(),
            ]),
            include_deleted: Some(true),
            ..Default::default()
        })?
        .into_iter()
        .map(|d| (d.id, d))
        .collect();
    let lots = lots_at_by(ctx, org, on, |lot| {
        let known = match lot.doc {
            Some(id) => match terms.entry(id) {
                std::collections::btree_map::Entry::Occupied(e) => *e.get(),
                std::collections::btree_map::Entry::Vacant(e) => {
                    let term = match heads.get(&id) {
                        Some(doc) => term_of(ctx, &cal, doc)?,
                        None => None,
                    };
                    *e.insert(term)
                }
            }
            .map(|(_, due)| due),
            None => None,
        };
        let due = match (known, lot.doc_date, lot.month) {
            (Some(due), _, _) => Some(due),
            (None, Some(d), _) => Some(d),
            (None, None, Some(p)) => Some(month_due(ctx, &cal, p)?),
            (None, None, None) => None,
        };
        // For the same latest day the newer accrual takes the balance first, as in 3-борг.
        Ok((due, lot.month, lot.doc_date, lot.doc))
    })?;
    let mut out = Vec::new();
    for lot in lots {
        // 3-борг counts the wages and the employer's days of sick pay (ряд. 2010, 2040).
        if lot.category == Category::Outside {
            continue;
        }
        let Some((term, due)) = lot.doc.and_then(|id| terms.get(&id).copied().flatten()) else {
            continue;
        };
        out.push(DueLot { lot, term, due });
    }
    out.sort_by_cached_key(|l| (l.due, engine::catalog::uk_sort_key(&l.lot.name)));
    Ok(out)
}

/// The number of persons in the lots (a person with two records counts once).
pub fn persons(lots: &[&DueLot]) -> usize {
    lots.iter()
        .map(|l| l.lot.person.as_str())
        .collect::<BTreeSet<_>>()
        .len()
}
