//! The regular allowances of an employee by the orders of the register `hr.allowances`: the spans
//! of days each one is in force.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::info::InfoRecord;
use engine::prelude::*;
use engine::typed::{AnyDocRef, InfoRecordValue};
use kernel::Percent;

use crate::hr::registers::hr_allowances::{ALLOWANCES_REGISTER, AllowanceRecord};
use crate::hr::{Employee, Timeline};

/// The size of an allowance for a month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum AllowanceSize {
    /// A percent of the salary (of the pay for the hours of an hourly employee).
    Percent(Percent),
    /// A sum for a month.
    Amount(Amount),
}

/// An allowance in force from a day to a day by one order.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct AllowanceSpan {
    pub kind: Id,
    pub order: Id,
    pub size: AllowanceSize,
    /// The whole sum for an incomplete month (the order says so).
    pub full_month: bool,
    pub from: NaiveDate,
    /// The last day (`None`: open).
    pub to: Option<NaiveDate>,
}

/// The allowances of an employee, by kind and the first day. An allowance ends with the employment
/// it was set in (`tl`): its terms are of that employment contract (ч. 2 ст. 97 КЗпП), so a rehired
/// employee has none until a new order.
pub(crate) fn allowances(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    tl: &Timeline,
) -> Result<Vec<AllowanceSpan>> {
    allowances_excluding(ctx, org, emp, tl, None)
}

/// [`allowances`] without the records of one document.
pub(crate) fn allowances_excluding(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    emp: &Employee,
    tl: &Timeline,
    exclude: Option<AnyDocRef>,
) -> Result<Vec<AllowanceSpan>> {
    let mut records = ctx.info_history(ALLOWANCES_REGISTER, Some(org), &[&emp.id.to_string()])?;
    records.retain(|r| exclude.is_none_or(|x| r.recorder != Some(x.id())));
    let mut out = spans(&records)?;
    for s in &mut out {
        if let Some(end) = tl.employment_end(s.from)
            && s.to.is_none_or(|t| end < t)
        {
            s.to = Some(end);
        }
    }
    out.retain(|s| s.to.is_none_or(|t| s.from <= t));
    Ok(out)
}

/// The spans of the records of one employee (in the order of their dates): a record ends the one
/// before it of the same kind on the day before its date.
fn spans(records: &[InfoRecord]) -> Result<Vec<AllowanceSpan>> {
    let id = |v: &str, what: &str| {
        Id::parse(v).map_err(|_| {
            Error::internal(format!(
                "запис регістру {ALLOWANCES_REGISTER}: {what} «{v}» — не ідентифікатор"
            ))
        })
    };
    let mut by_kind: BTreeMap<Id, Vec<AllowanceSpan>> = BTreeMap::new();
    for r in records {
        let v = AllowanceRecord::from_record(r)?;
        let list = by_kind.entry(id(&v.kind, "вид нарахування")?).or_default();
        // The day before the new terms ends the earlier ones; those that started on the same day
        // are replaced.
        list.retain(|s| s.from < r.period);
        if let Some(last) = list.last_mut()
            && last.to.is_none_or(|t| t >= r.period)
        {
            last.to = Some(kernel::dates::prev_day(r.period));
        }
        let size = match (v.percent, v.amount) {
            (Some(p), _) if v.active => AllowanceSize::Percent(p),
            (None, Some(a)) if v.active => AllowanceSize::Amount(a),
            _ => continue,
        };
        list.push(AllowanceSpan {
            kind: id(&v.kind, "вид нарахування")?,
            order: v.order.0,
            size,
            full_month: v.full_month,
            from: r.period,
            to: v.to,
        });
    }
    Ok(by_kind.into_values().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hr::registers::DocId;
    use engine::typed::Ref;
    use pretty_assertions::assert_eq;

    fn d(m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, m, day).unwrap()
    }

    /// The record of an order: its size (`None`: the kind stops) and its last day.
    fn record(
        kind: Id,
        from: NaiveDate,
        size: Option<AllowanceSize>,
        to: Option<NaiveDate>,
    ) -> InfoRecord {
        let (percent, amount) = match size {
            Some(AllowanceSize::Percent(p)) => (Some(p), None),
            Some(AllowanceSize::Amount(a)) => (None, Some(a)),
            None => (None, None),
        };
        let record = AllowanceRecord {
            employee: Ref::new(Id::new()),
            kind: kind.to_string(),
            order: DocId(Id::new()),
            active: size.is_some(),
            percent,
            amount,
            to,
            full_month: false,
        };
        InfoRecord {
            register: ALLOWANCES_REGISTER.to_string(),
            org: None,
            period: from,
            dims: record.dims(),
            value: record.value(),
            recorder: None,
        }
    }

    #[test]
    fn a_later_order_ends_the_earlier_one_of_the_same_kind() {
        let (class, combining) = (Id::new(), Id::new());
        let percent = |n| AllowanceSize::Percent(Percent::from_int(n));
        let sum = AllowanceSize::Amount(Amount::from_int(1500));
        let got = spans(&[
            record(class, d(3, 1), Some(percent(10)), Some(d(8, 31))),
            record(combining, d(4, 1), Some(sum), None),
            record(class, d(6, 1), Some(percent(15)), None),
            record(class, d(8, 16), None, None),
        ])
        .unwrap();
        let mut got: Vec<_> = got
            .into_iter()
            .map(|s| (s.kind == class, s.size, s.from, s.to))
            .collect();
        got.sort_by_key(|x| x.2);
        assert_eq!(
            got,
            [
                (
                    true,
                    AllowanceSize::Percent(Percent::from_int(10)),
                    d(3, 1),
                    Some(d(5, 31))
                ),
                (
                    false,
                    AllowanceSize::Amount(Amount::from_int(1500)),
                    d(4, 1),
                    None
                ),
                (
                    true,
                    AllowanceSize::Percent(Percent::from_int(15)),
                    d(6, 1),
                    Some(d(8, 15))
                ),
            ]
        );
    }
}
