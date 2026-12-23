//! The dimensions of the employment on a date: the expense account, the division, the expense item,
//! the position and the system of pay that the wages of a day are charged with. They are the only
//! input of the wage, ESV and vacation reserve postings, of the calculation of a salary row and of
//! the timesheet.
//!
//! The dimensions are a projection of the terms of the timeline ([`Timeline::terms_on`]): the
//! timeline fills what an order leaves blank from the card (its first version), and a transfer
//! without an account keeps the one in force. This module reads no field of the card except the
//! account that the terms of an events-only timeline leave blank. The postings read the dimensions
//! on the date of the days they post (`timeline-readers`: `.division`, `.expense_account`,
//! `.expense_item`, `.hourly` of a card are not read in `documents/`, `closing/`, `regforms/`,
//! `calc/`).
//!
//! Why there is one source: after a transfer to another division the entries could otherwise take
//! the division from the card and the account from the terms on the date, giving one row of the
//! accrual two sources (П(С)БО 16 п. 7: an expense belongs to the period it is incurred in and to
//! the division that incurs it; Інструкція № 291, рах. 23, 91–93).

use engine::analytics::Analytics;
use std::borrow::Cow;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::Ref;
use kernel::OnDate;

use super::employment::{Terms, Timeline};
use crate::hr::model::catalogs::employee::Employee;

/// The system of pay of the terms: a monthly salary (by the days of the norm) or an hourly rate (by
/// the hours of the timesheet). A row of hourly pay is not computed as a salary; otherwise the
/// first half of the month of an hourly worker would be rewritten as «оклад × дні / норма».
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PayBasis {
    /// «Оклад»: the salary of the terms is for a month, a row is `оклад × ставка × дні / норма`.
    Monthly,
    /// «Погодинна оплата»: the salary of the terms is the tariff of an hour, a row is
    /// `години × тариф`.
    Hourly,
}

impl PayBasis {
    /// The system of pay of the terms (from the flag «Погодинна оплата» that the timeline carries).
    fn of_terms(t: &Terms) -> Self {
        if t.hourly {
            PayBasis::Hourly
        } else {
            PayBasis::Monthly
        }
    }

    pub fn is_hourly(self) -> bool {
        match self {
            PayBasis::Hourly => true,
            PayBasis::Monthly => false,
        }
    }
}

/// Where the wages of a day are charged: the key by which the amounts of an accrual are split when
/// the terms change within its days, that is, the pair (account, division) and the expense item of
/// the terms.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WageDims {
    /// The expense account of the wages (23, 91, 92, 93, …).
    pub expense_account: String,
    /// The division (core catalog `division`); `None` if neither an order nor the card names one.
    pub division: Option<Id>,
    /// The expense item of the wages; `None` means the seeded «Заробітна плата» of the posting.
    pub expense_item: Option<Id>,
    /// The other values of the wage address (the types of R); the core decomposes them on the side
    /// when it writes the entry.
    pub dims: Analytics,
}

impl WageDims {
    /// The regulated place (П1, `engine::gl::split_regulated`): the account, the division and the
    /// expense item without the values of R, that is, the place the same books would have without
    /// the types of R. An amount split between places is first split between the regulated places.
    pub fn regulated(&self) -> WageDims {
        WageDims {
            dims: Analytics::new(),
            ..self.clone()
        }
    }
}

/// The dimensions of the employment in force on a date: the only input the postings and the
/// calculation take about «where and how the employee works». No field of the card is used.
#[derive(Debug, Clone, PartialEq)]
pub struct EmploymentDims {
    pub expense_account: String,
    pub division: Option<Id>,
    pub expense_item: Option<Id>,
    pub dims: Analytics,
    pub position: Option<Id>,
    pub pay_basis: PayBasis,
}

impl EmploymentDims {
    /// Where the wages of the day are charged.
    pub fn wage(&self) -> WageDims {
        WageDims {
            expense_account: self.expense_account.clone(),
            division: self.division,
            expense_item: self.expense_item,
            dims: self.dims.clone(),
        }
    }
}

impl EmploymentDims {
    fn of_terms(t: &Terms, emp: &Employee) -> Self {
        EmploymentDims {
            expense_account: match &t.expense_account {
                Some(account) => account.clone(),
                // `None` means the card's ([`Terms::expense_account`], as [`Terms::of_card`] takes
                // it). A loaded timeline fills it in every version (`Terms::with_card`), but a
                // timeline of the events alone does not.
                None => emp.expense_account.clone(),
            },
            division: t.division,
            expense_item: t.expense_item,
            dims: t.dims.clone(),
            position: t.position,
            pay_basis: PayBasis::of_terms(t),
        }
    }
}

impl Timeline {
    /// The dimensions of the employment of `emp` on `d`: those of the terms in force, else of the
    /// last terms before `d` (after the dismissal: the compensation of a vacation, a retro row),
    /// else of the first ones (before the hire). A person without a version of the employment (a
    /// civil contract, a gig specialist) has the terms of the card as the only version
    /// ([`Terms::of_card`]).
    pub fn dims_on(&self, emp: &Employee, d: NaiveDate) -> OnDate<EmploymentDims> {
        if let Some(t) = self.terms_on(d).or_else(|| self.last_terms(d)) {
            return t.map(|t| EmploymentDims::of_terms(t, emp));
        }
        let (since, terms) = match self.segments.first() {
            Some(s) => (s.from.min(d), s.terms.clone()),
            None => (d, Terms::of_card(emp)),
        };
        match kernel::Timeline::new([(since, EmploymentDims::of_terms(&terms, emp))])
            .map(|t| t.into_on(d))
        {
            Ok(Some(on)) => on,
            Ok(None) => unreachable!("one version in force since {since} is read on {d}"),
            Err(e) => unreachable!("one version is no duplicate: {e:?}"),
        }
    }

    /// The calendar days of employment within `from..=to`, grouped by where their wages are charged
    /// ([`Self::dims_on`]), in the order of their first day. If the interval has no day of
    /// employment, the result is the place on `to` with one day. An amount of the interval is split
    /// between the places by these days, or by the pay for time of the month (a provisional
    /// decision; [`crate::payroll::documents::posting::WageAccounts`]).
    pub fn wage_days(
        &self,
        emp: &Employee,
        from: NaiveDate,
        to: NaiveDate,
    ) -> Vec<(WageDims, u32)> {
        let (from, to) = if to < from { (to, from) } else { (from, to) };
        let mut out: Vec<(WageDims, u32)> = Vec::new();
        let mut d = from;
        while d <= to {
            if self.is_employed_on(d) {
                let key = self.dims_on(emp, d).into_value().wage();
                match out.iter_mut().find(|(k, _)| *k == key) {
                    Some((_, n)) => *n += 1,
                    None => out.push((key, 1)),
                }
            }
            match d.succ_opt() {
                Some(next) => d = next,
                None => break,
            }
        }
        if out.is_empty() {
            out.push((self.dims_on(emp, to).into_value().wage(), 1));
        }
        out
    }
}

/// Where the wages of one employee are charged: the card and its timeline behind one reader, which
/// gives the places ([`WageDims`]) by date and by the days of an interval. «Зарплата» reads it for
/// the postings of the wages, of their ESV and of the vacation reserve
/// (`crate::payroll::documents::posting::WageAccounts`). It owns the card and timeline when it
/// loads them ([`WagePlaces::load`]) or borrows them from a caller that has them
/// ([`Timeline::wage_places`]).
#[derive(Debug, Clone)]
pub struct WagePlaces<'a> {
    emp: Cow<'a, Employee>,
    tl: Cow<'a, Timeline>,
}

impl WagePlaces<'static> {
    /// The card of employee `id` and its timeline in organization `org`.
    pub fn load(
        ctx: &dyn PostingReads,
        org: &Id,
        id: Ref<engine::kinds::Employee>,
    ) -> Result<Self> {
        let emp = Employee::load(ctx, &id.id())?;
        let tl = Timeline::load(ctx, org, &emp)?;
        Ok(WagePlaces {
            emp: Cow::Owned(emp),
            tl: Cow::Owned(tl),
        })
    }
}

impl WagePlaces<'_> {
    /// The card of the employee.
    pub fn employee(&self) -> &Employee {
        &self.emp
    }

    /// Takes the employee card out of the reader.
    pub fn into_employee(self) -> Employee {
        self.emp.into_owned()
    }

    /// The place on a day ([`Timeline::dims_on`]).
    pub fn on(&self, d: NaiveDate) -> WageDims {
        self.tl.dims_on(&self.emp, d).into_value().wage()
    }

    /// The calendar days of employment within `from..=to` by place ([`Timeline::wage_days`]).
    pub fn days(&self, from: NaiveDate, to: NaiveDate) -> Vec<(WageDims, u32)> {
        self.tl.wage_days(&self.emp, from, to)
    }
}

impl Timeline {
    /// A reader of the wage places of `emp` over this timeline; it borrows both.
    pub fn wage_places<'a>(&'a self, emp: &'a Employee) -> WagePlaces<'a> {
        WagePlaces {
            emp: Cow::Borrowed(emp),
            tl: Cow::Borrowed(self),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hr::model::catalogs::employee::PayType;
    use crate::hr::model::work_rate::WorkRate;
    use crate::hr::queries::employment::Event;
    use kernel::Percent;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn terms(division: Option<Id>, account: Option<&str>) -> Terms {
        Terms {
            salary: Amount::from_int(20_000),
            rate: WorkRate::new(dec!(1)),
            position: None,
            division,
            schedule: None,
            expense_account: account.map(str::to_string),
            hourly: false,
            expense_item: None,
            dims: Analytics::new(),
        }
    }

    fn card(division: Id) -> Employee {
        use crate::hr::model::catalogs::employee::EmploymentType;
        Employee {
            id: Id::new(),
            org: None,
            name: "Мельник Т. І.".into(),
            code: String::new(),
            rnokpp: String::new(),
            iban: String::new(),
            position: None,
            salary: Amount::from_int(20_000),
            work_rate: WorkRate::new(dec!(1)),
            expense_account: "92".to_string(),
            expense_item: None,
            expense_dims: Analytics::new(),
            psp: false,
            psp_kind: String::new(),
            psp_children: 0,
            disabled: false,
            sick_percent: Some(Percent::new(dec!(1))),
            hire_date: None,
            dismissal_date: None,
            person: engine::typed::Ref::new(Id::new()),
            division: Some(division),
            employment: EmploymentType::Main,
            main_record: None,
            esv_min_exempt: false,
            part_time: false,
            indexation_base_month: None,
            work_schedule: None,
            pay_type: PayType::Salary,
            annual_days: None,
            contract_kind: None,
            contract_end: None,
            replaces_employee: None,
            main_job_indexed_income: None,
        }
    }

    #[test]
    fn a_transfer_moves_the_division_and_the_account_from_its_date() {
        let (a, b) = (Id::new(), Id::new());
        let emp = card(a);
        let tl = Timeline::from_events(vec![
            (d("2026-01-01"), Event::Hire(terms(Some(a), Some("92")))),
            (d("2026-03-12"), Event::Transfer(terms(Some(b), Some("93")))),
        ]);
        let before = tl.dims_on(&emp, d("2026-03-11"));
        assert_eq!(before.in_force_since(), d("2026-01-01"));
        assert_eq!(
            before.value().wage(),
            WageDims {
                expense_account: "92".into(),
                division: Some(a),
                expense_item: None,
                dims: Analytics::new()
            }
        );
        let after = tl.dims_on(&emp, d("2026-03-12")).into_value();
        assert_eq!(
            (after.expense_account.as_str(), after.division),
            ("93", Some(b))
        );
        let split = tl.wage_days(&emp, d("2026-03-01"), d("2026-03-31"));
        assert_eq!(
            split
                .iter()
                .map(|(k, n)| (k.division, *n))
                .collect::<Vec<_>>(),
            vec![(Some(a), 11), (Some(b), 20)]
        );
    }

    /// A transfer whose order names no division (only the salary changes) keeps the division of the
    /// terms in force: the previous transfer's, not the card's.
    #[test]
    fn a_transfer_without_a_division_keeps_the_one_in_force() {
        let (a, b) = (Id::new(), Id::new());
        let emp = card(a);
        let mut raise = terms(None, None);
        raise.salary = Amount::from_int(25_000);
        let tl = Timeline::from_events(vec![
            (d("2026-01-01"), Event::Hire(terms(Some(a), Some("92")))),
            (d("2026-03-12"), Event::Transfer(terms(Some(b), Some("93")))),
            (d("2026-06-01"), Event::Transfer(raise)),
        ]);
        let june = tl.dims_on(&emp, d("2026-06-15"));
        assert_eq!(june.in_force_since(), d("2026-06-01"));
        assert_eq!(
            june.value().wage(),
            WageDims {
                expense_account: "93".into(),
                division: Some(b),
                expense_item: None,
                dims: Analytics::new()
            }
        );
    }

    #[test]
    fn after_the_dismissal_the_last_terms_before_the_hire_the_first() {
        let a = Id::new();
        let emp = card(a);
        let mut hourly = terms(Some(a), Some("23"));
        hourly.hourly = true;
        let tl = Timeline::from_events(vec![
            (d("2026-02-01"), Event::Hire(hourly)),
            (d("2026-04-01"), Event::Dismiss),
        ]);
        let after = tl.dims_on(&emp, d("2026-05-10"));
        assert_eq!(after.in_force_since(), d("2026-02-01"));
        assert_eq!(after.value().pay_basis, PayBasis::Hourly);
        let before = tl.dims_on(&emp, d("2026-01-10"));
        assert_eq!(before.in_force_since(), d("2026-01-10"));
        assert_eq!(before.value().expense_account, "23");
    }

    #[test]
    fn without_a_version_the_terms_of_the_card() {
        let a = Id::new();
        let mut emp = card(a);
        emp.pay_type = PayType::Hourly;
        let on = Timeline::default().dims_on(&emp, d("2026-05-05"));
        assert_eq!(on.date(), d("2026-05-05"));
        assert_eq!(on.value().pay_basis, PayBasis::Hourly);
        assert_eq!(on.value().division, Some(a));
    }
}
