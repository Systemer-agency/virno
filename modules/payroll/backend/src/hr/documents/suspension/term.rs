//! The term for which a suspension is in force under the law (абз. 3, 4 ч. 1, абз. 2 ч. 2 ст. 13
//! Закону № 2136-IX у ред. Закону № 4412-IX). Since the limit
//! [`ONE_SIDE_MAX_DAYS`](super::norms::ONE_SIDE_MAX_DAYS) took effect (14.03.2026), the suspensions
//! of one employment contract on the initiative of one party last «сукупно на строк не більше ніж
//! 90 календарних днів під час дії воєнного стану». An order with a longer term «втрачає чинність
//! наступного дня після закінчення строку, визначеного законом, крім випадку його продовження за
//! домовленістю сторін», and the contract resumes «в повному обсязі».
//!
//! The days of earlier orders are counted in the order of their start dates; an order extended by
//! agreement of the parties is neither counted nor limited. The norm
//! [`COUNT_BEFORE_LIMIT`](super::norms::COUNT_BEFORE_LIMIT) decides which days of an order that
//! started before the limit count (all of them; such an order that has used up the limit loses
//! force on the first day of the limit, because it was lawful until then). [`term`] is the pure
//! rule; [`terms`] reads the norms and the posted orders. The absences ([`crate::hr::Absences`])
//! end on the day [`Term::end`] gives, and the document shows it in «Діє по (за законом)».

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::kinds::Employee as EmployeeKind;
use engine::prelude::*;
use engine::typed::{AnyDocRef, Ref, TypedRow};
use kernel::Days;

use super::model::SuspensionHeader;
use super::norms::{COUNT_BEFORE_LIMIT, CountBeforeLimit, ONE_SIDE_MAX_DAYS};
use crate::hr::documents::suspension_renewal::SuspensionRenewal;
use crate::hr::queries::employment::doc_types;

/// A suspension order as the rule reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Order {
    pub doc: Id,
    pub number: String,
    pub employee: Id,
    pub start: NaiveDate,
    pub end: NaiveDate,
    /// On the initiative of one party: not extended by the agreement of the parties (абз. 4 ч. 1
    /// ст. 13 is the only exception of the limit).
    pub one_side: bool,
    /// The first day of the work after an early resumption of the contract («Відновлення дії
    /// трудового договору», абз. 5 ч. 1 ст. 13 Закону № 2136-IX):
    /// the suspension ends the day before.
    pub resumed: Option<NaiveDate>,
}

impl Order {
    /// The last day the order suspends the contract before the law limits it: its end date or
    /// the day before an early resumption.
    pub fn last(&self) -> NaiveDate {
        match self.resumed {
            Some(r) => self.end.min(kernel::dates::prev_day(r)),
            None => self.end,
        }
    }
}

/// The day limit for suspensions on the initiative of one party in force on a date.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limit {
    /// The first day of the limit (the start of its version).
    pub from: NaiveDate,
    pub days: i64,
    /// Which days of an order that started before [`Limit::from`] count.
    pub mode: CountBeforeLimit,
}

/// The effective term of an order under the law.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Term {
    /// The limit in force on the end date of the order; `None` if there is none.
    pub limit: Option<Limit>,
    /// Days used by earlier orders on the initiative of one party before this one (when there is a
    /// limit).
    pub used: i64,
    /// The last day of the suspension under the law (`effectiveEnd`). If it is before the start,
    /// the order suspends nothing ([`Term::spent`]).
    pub end: NaiveDate,
    /// The order starts within the limit after its days are all used: without the agreement of
    /// the parties it is not possible.
    pub spent: bool,
    /// The numbers of the earlier orders whose days count.
    pub counted: Vec<String>,
}

impl Term {
    /// Whether the order ends earlier than its own end date (or than the day before its early
    /// resumption) and so loses force the next day.
    pub fn lapses(&self, order: &Order) -> bool {
        order.one_side && self.limit.is_some() && self.end < order.last() && !self.spent
    }
}

/// The day the counted days of an order start under `limit`.
fn count_from(start: NaiveDate, limit: &Limit) -> NaiveDate {
    match limit.mode {
        CountBeforeLimit::AllDays => start,
        CountBeforeLimit::FromLimitDate => start.max(limit.from),
    }
}

/// Computes the term of `order` from the earlier orders of the same employee with their terms (in
/// start order) and the limit in force on its end date. This is the pure rule.
pub fn term(order: &Order, earlier: &[(Order, Term)], limit: Option<Limit>) -> Term {
    let Some(limit) = limit.filter(|_| order.one_side) else {
        return Term {
            limit: limit.filter(|_| order.one_side),
            used: 0,
            end: order.last(),
            spent: false,
            counted: Vec::new(),
        };
    };
    let mut used = 0;
    let mut counted = Vec::new();
    for (o, t) in earlier.iter().filter(|(o, _)| o.one_side) {
        let days = Days::between(count_from(o.start, &limit), t.end.min(o.last())).get();
        if days > 0 {
            used += days;
            counted.push(o.number.clone());
        }
    }
    let from = count_from(order.start, &limit);
    let remaining = limit.days - used;
    let last = kernel::dates::add_days(from, remaining - 1);
    // The day before the limit: an order that started earlier was lawful until then.
    let before_limit = kernel::dates::prev_day(limit.from);
    let spent = order.start >= limit.from && remaining <= 0;
    Term {
        limit: Some(limit),
        used,
        end: order.last().min(last.max(before_limit)),
        spent,
        counted,
    }
}

/// Returns the limit in force on `date` with its counting mode, or `None` if there is none.
pub fn limit_on(ctx: &dyn engine::BoundedReads, date: NaiveDate) -> Result<Option<Limit>> {
    let Some((days, version)) = ONE_SIDE_MAX_DAYS.version(ctx, date)? else {
        return Ok(None);
    };
    let from = version.valid_from;
    // The counting rule starts with the limit (14.03.2026, Закон № 4412-IX) and is not in force
    // before it. A limit without its rule is a data error, not a reason to guess the mode.
    let mode = COUNT_BEFORE_LIMIT.on(ctx, from)?.ok_or_else(|| {
        Error::business(format!(
            "Норма «{}» не діє на {} — перший день межі днів призупинення (норма «{}»)",
            COUNT_BEFORE_LIMIT.code(),
            kernel::format_date_ua(from),
            ONE_SIDE_MAX_DAYS.code()
        ))
    })?;
    Ok(Some(Limit {
        from,
        days: days.get(),
        mode,
    }))
}

/// Computes the terms of one employee's orders, taken in start order (then by number). `orders` may
/// be in any order; the result follows the order of `orders`.
pub fn terms(ctx: &dyn engine::BoundedReads, orders: &[Order]) -> Result<Vec<Term>> {
    let mut sorted: Vec<(usize, &Order)> = orders.iter().enumerate().collect();
    sorted.sort_by(|(_, a), (_, b)| (a.start, &a.number).cmp(&(b.start, &b.number)));
    let mut done: Vec<(Order, Term)> = Vec::new();
    let mut out: Vec<(usize, Term)> = Vec::with_capacity(orders.len());
    for (i, o) in sorted {
        let t = term(o, &done, limit_on(ctx, o.end)?);
        done.push((o.clone(), t.clone()));
        out.push((i, t));
    }
    out.sort_by_key(|(i, _)| *i);
    Ok(out.into_iter().map(|(_, t)| t).collect())
}

/// The order that a suspension document describes; `None` for a draft without the employee or the
/// dates.
pub fn order_of(d: &Document) -> Result<Option<Order>> {
    let f = SuspensionHeader::F;
    let (Some(employee), Some(start), Some(end)) = (
        d.header.read(f.employee)?,
        d.header.read(f.start_date)?,
        d.header.read(f.end_date)?,
    ) else {
        return Ok(None);
    };
    Ok(Some(Order {
        doc: d.id,
        number: d.number.clone(),
        employee: employee.id(),
        start,
        end,
        one_side: d.header.read(f.agreement_extended)? != Some(true),
        resumed: None,
    }))
}

/// The posted orders of an employee of the organization, without the document `exclude`, with
/// their early resumptions (`resumed`).
pub fn posted_orders(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<Order>> {
    posted_orders_except(ctx, org, employee, exclude, None)
}

/// Like [`posted_orders`], but ignores the early resumption `renewal` (the one being checked).
/// Finds the employee's orders through the index of parties and their resumptions through the index
/// of links, so the read is bounded by the employee.
fn posted_orders_except(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    employee: Ref<EmployeeKind>,
    exclude: Option<AnyDocRef>,
    renewal: Option<Ref<SuspensionRenewal>>,
) -> Result<Vec<Order>> {
    let docs = crate::queries::page::posted_of_parties(
        ctx,
        org,
        &[doc_types::SUSPENSION],
        &[employee.id()],
        None,
        None,
    )?;
    let mut out = Vec::new();
    for d in docs
        .iter()
        .filter(|d| exclude.is_none_or(|x| d.id != x.id()))
    {
        if let Some(o) = order_of(d)?
            && o.employee == employee.id()
        {
            out.push(o);
        }
    }
    let ids: Vec<Id> = out.iter().map(|o| o.doc).collect();
    let resumed = resumptions(ctx, &ids, renewal)?;
    for o in &mut out {
        o.resumed = resumed.get(&o.doc).copied();
    }
    Ok(out)
}

/// Early resumptions of the suspension orders `orders` from the posted «Відновлення дії трудового
/// договору» documents, except `exclude`. Maps each order to the first working day (if two resume
/// one order, the earlier day). Reads through the index of links, bounded by the orders.
pub fn resumptions(
    ctx: &dyn engine::BoundedReads,
    orders: &[Id],
    exclude: Option<Ref<SuspensionRenewal>>,
) -> Result<BTreeMap<Id, NaiveDate>> {
    let mut out: BTreeMap<Id, NaiveDate> = BTreeMap::new();
    for o in orders {
        for r in crate::hr::documents::suspension_renewal::renewals_of(ctx, Ref::new(*o), exclude)?
        {
            out.entry(r.suspension)
                .and_modify(|d| *d = (*d).min(r.resume))
                .or_insert(r.resume);
        }
    }
    Ok(out)
}

/// Computes the term of `doc` among the posted orders of its employee, for the fields «Використано
/// днів» and «Діє по (за законом)» and for the checks. `None` for a draft without the employee or
/// the dates.
pub fn term_of(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<(Order, Term)>> {
    term_of_except(ctx, doc, None)
}

/// [`term_of`] without the early resumption `renewal`: the term the order has before the
/// renewal being checked cuts it short.
pub fn term_of_except(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    renewal: Option<Ref<SuspensionRenewal>>,
) -> Result<Option<(Order, Term)>> {
    let Some(mut order) = order_of(doc)? else {
        return Ok(None);
    };
    order.resumed = resumptions(ctx, &[doc.id], renewal)?.get(&doc.id).copied();
    let mut orders = posted_orders_except(
        ctx,
        &doc.org,
        Ref::new(order.employee),
        Some(AnyDocRef(doc.id)),
        renewal,
    )?;
    orders.push(order.clone());
    // The document is the last of `orders`, so its term is the last of the result.
    Ok(terms(ctx, &orders)?.pop().map(|t| (order, t)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn order(no: &str, start: &str, end: &str, one_side: bool) -> Order {
        Order {
            doc: Id::new(),
            number: no.to_string(),
            employee: Id::new(),
            start: d(start),
            end: d(end),
            one_side,
            resumed: None,
        }
    }

    fn limit(mode: CountBeforeLimit) -> Option<Limit> {
        Some(Limit {
            from: d("2026-03-14"),
            days: 90,
            mode,
        })
    }

    #[test]
    fn an_order_of_one_party_lasts_90_days_from_the_limit() {
        // 01.04.2026 + 89 = 29.06.2026 (30 + 31 + 29 = 90)
        let o = order("ПТ-1", "2026-04-01", "2026-12-31", true);
        let t = term(&o, &[], limit(CountBeforeLimit::AllDays));
        assert_eq!((t.used, t.end, t.spent), (0, d("2026-06-29"), false));
        assert!(t.lapses(&o));
        // An agreement of the parties lifts the limit.
        let o = order("ПТ-2", "2026-04-01", "2026-12-31", false);
        let t = term(&o, &[], limit(CountBeforeLimit::AllDays));
        assert_eq!(t.end, d("2026-12-31"));
        assert!(!t.lapses(&o));
    }

    #[test]
    fn the_days_of_the_earlier_orders_count_in_total() {
        let lim = limit(CountBeforeLimit::AllDays);
        let o1 = order("ПТ-1", "2026-04-01", "2026-04-30", true);
        let t1 = term(&o1, &[], lim);
        assert_eq!(t1.end, d("2026-04-30"));
        let o2 = order("ПТ-2", "2026-08-01", "2026-10-31", true);
        let t2 = term(&o2, &[(o1.clone(), t1.clone())], lim);
        // 90 − 30 = 60: 01.08 + 59 = 29.09.2026
        assert_eq!((t2.used, t2.end), (30, d("2026-09-29")));
        let o3 = order("ПТ-3", "2026-11-01", "2026-11-30", true);
        let t3 = term(&o3, &[(o1, t1), (o2, t2)], lim);
        assert_eq!(t3.used, 90);
        assert!(t3.spent);
        assert_eq!(t3.counted, ["ПТ-1", "ПТ-2"]);
    }

    #[test]
    fn an_order_before_the_limit_by_each_reading() {
        // All days: 13.03 counts, 19 + 30 + 31 + 10 = 90 → 10.06.2026. From the limit: counting
        // from 14.03 → 11.06.2026.
        let o = order("ПТ-1", "2026-03-13", "2026-12-31", true);
        assert_eq!(
            term(&o, &[], limit(CountBeforeLimit::AllDays)).end,
            d("2026-06-10")
        );
        assert_eq!(
            term(&o, &[], limit(CountBeforeLimit::FromLimitDate)).end,
            d("2026-06-11")
        );
        // The limit was used up in 2023. Counting all days, the order is in force until 13.03.2026;
        // counting from the limit, until 11.06.2026.
        let o = order("ПТ-2", "2023-06-01", "2026-12-31", true);
        let t = term(&o, &[], limit(CountBeforeLimit::AllDays));
        assert_eq!((t.end, t.spent), (d("2026-03-13"), false));
        assert_eq!(
            term(&o, &[], limit(CountBeforeLimit::FromLimitDate)).end,
            d("2026-06-11")
        );
        // The whole term before the limit: no limit on its end date.
        let o = order("ПТ-3", "2025-04-01", "2025-11-30", true);
        assert_eq!(term(&o, &[], None).end, d("2025-11-30"));
    }
}
