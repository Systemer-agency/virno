//! The production calendar of the core and the deadlines of a declaration. Every rule of the law is
//! a norm of the core read on its date, so no date, day or list from the law is kept in the code:
//!
//! * **public holidays**: the list `holidays` (ст. 73 КЗпП), with a version for each edition of the
//!   article; a row is a day of a month (`01-01`) or a movable feast (`EASTER`, `TRINITY`, computed
//!   by [`kernel::dates::orthodox_easter`]). A day is a public holiday if the edition in force on
//!   that day names it (14.10.2014 was a working day, 14.10.2015 a holiday);
//! * **a holiday on a weekend** moves the day off to the next working day (ч. 3 ст. 67 КЗпП);
//! * **under martial law** neither the holidays nor the transfer apply (ч. 6 ст. 6 Закону
//!   № 2136-IX, in force from 24.03.2022): the switch `holidays_suspended` is read together with
//!   `martial_law`, and when martial law ends, its version ends both;
//! * **filing deadlines** (20 / 40 / 60 calendar days, пп. 49.18.1–49.18.3 ПКУ) and payment
//!   deadlines (10 more days, абз. 1 п. 57.1): the values `tax_filing_days_*` and
//!   `tax_payment_days`. A filing day that falls on a day off moves to the next working day
//!   (п. 49.20); the payment day moves only while the switch `tax_payment_weekend_shift` is in
//!   force on it (абз. 13 п. 57.1 ПКУ, from 23.05.2020).
//!
//! [`NormCalendar::load`] reads the histories once; after that, a working day, a holiday or a
//! deadline is looked up by date without the database.

use chrono::{Datelike, NaiveDate, Weekday};
use kernel::{Days, Period, WorkingDays, Year};
use serde::Deserialize;

use super::keys::NormRow;
use super::keys::{
    ESV_SELF_QUARTER_DAY, HOLIDAYS, HOLIDAYS_SUSPENDED, MARTIAL_LAW, SINGLE_TAX_ADVANCE_DAY,
    TAX_FILING_DAYS_MONTH, TAX_FILING_DAYS_QUARTER, TAX_FILING_DAYS_YEAR, TAX_PAYMENT_DAYS,
    TAX_PAYMENT_WEEKEND_SHIFT,
};
use crate::error::{Error, Result};
use crate::platform::document::posting::reads_of;
use crate::platform::ledger::norms::{
    NormColumn, NormUnit, NormVersion, in_force_among, layered, not_set,
};

/// An entry of the list of public holidays: a day of a month or a movable feast.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HolidayDay {
    /// A fixed day: the month (1–12) and the day (`01-01` is 1 January).
    Fixed { month: u32, day: u32 },
    /// Orthodox Easter (`EASTER`).
    Easter,
    /// Orthodox Trinity, Easter + 49 days (`TRINITY`).
    Trinity,
}

impl HolidayDay {
    /// The date of the day in `year` (`None` for a fixed day that the year does not have: 29
    /// February).
    pub fn in_year(self, year: Year) -> Option<NaiveDate> {
        match self {
            HolidayDay::Fixed { month, day } => NaiveDate::from_ymd_opt(year.get(), month, day),
            HolidayDay::Easter => Some(kernel::dates::orthodox_easter(year)),
            HolidayDay::Trinity => Some(kernel::dates::orthodox_trinity(year)),
        }
    }

    /// Whether `d` is this day.
    pub fn is(self, d: NaiveDate) -> bool {
        self.in_year(Year::of(d)) == Some(d)
    }
}

impl TryFrom<String> for HolidayDay {
    type Error = String;

    fn try_from(text: String) -> std::result::Result<Self, String> {
        let t = text.trim();
        match t {
            "EASTER" => return Ok(HolidayDay::Easter),
            "TRINITY" => return Ok(HolidayDay::Trinity),
            _ => {}
        }
        let parsed =
            t.split_once('-')
                .and_then(|(m, d)| match (m.parse::<u32>(), d.parse::<u32>()) {
                    // Any day of a month exists in at least one of four consecutive years (one of
                    // them is a leap year).
                    (Ok(month), Ok(day)) => (Year::MIN..Year::MIN + 4)
                        .any(|y| NaiveDate::from_ymd_opt(y, month, day).is_some())
                        .then_some(HolidayDay::Fixed { month, day }),
                    _ => None,
                });
        parsed.ok_or_else(|| {
            format!("«{t}» — не день свята: очікується ММ-ДД (01-01), EASTER або TRINITY")
        })
    }
}

impl<'de> Deserialize<'de> for HolidayDay {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        HolidayDay::try_from(String::deserialize(d)?).map_err(serde::de::Error::custom)
    }
}

/// A row of the list `holidays` (ст. 73 КЗпП): the day and the name of the holiday as the
/// article gives it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolidayRow {
    pub day: HolidayDay,
    pub name: String,
}

impl NormRow for HolidayRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "day",
            label: "День (ММ-ДД) або рухоме свято (EASTER — Великдень, TRINITY — Трійця)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "name",
            label: "Назва свята",
            unit: NormUnit::Code,
        },
    ];
}

/// The applicable versions of a norm ([`layered`]) with their values parsed once. The value in
/// force on a date is the one [`in_force_among`] picks, the single rule for layers and end dates.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Timeline<T> {
    versions: Vec<NormVersion>,
    values: Vec<T>,
}

impl<T> Timeline<T> {
    fn new(versions: Vec<NormVersion>, parse: impl Fn(&NormVersion) -> Result<T>) -> Result<Self> {
        let versions = layered(&versions);
        let values = versions.iter().map(parse).collect::<Result<_>>()?;
        Ok(Timeline { versions, values })
    }

    fn empty() -> Self {
        Timeline {
            versions: Vec::new(),
            values: Vec::new(),
        }
    }

    /// The value of the version in force on `d`; `None` if there is none.
    fn at(&self, d: NaiveDate) -> Option<&T> {
        let found = in_force_among(&self.versions, d)?;
        let i = self.versions.iter().position(|v| std::ptr::eq(v, found))?;
        self.values.get(i)
    }
}

/// A switch read as a flag: `1` means in force, no version means not.
fn switch(versions: Vec<NormVersion>) -> Result<Timeline<bool>> {
    Timeline::new(versions, |v| match v.value.trim() {
        "1" | "true" => Ok(true),
        "0" | "false" => Ok(false),
        other => Err(Error::internal(format!(
            "норма «{}» має значення «{other}» замість 1 або 0",
            v.code
        ))),
    })
}

/// A whole number of a version (days, a day of a month).
fn whole(versions: Vec<NormVersion>) -> Result<Timeline<u32>> {
    Timeline::new(versions, |v| {
        v.value.trim().parse::<u32>().map_err(|_| {
            Error::internal(format!(
                "норма «{}» має значення «{}» замість цілого числа",
                v.code, v.value
            ))
        })
    })
}

fn holidays(versions: Vec<NormVersion>) -> Result<Timeline<Vec<HolidayDay>>> {
    Timeline::new(versions, |v| {
        Ok(HOLIDAYS
            .rows(&v.value)?
            .into_iter()
            .map(|r| r.day)
            .collect())
    })
}

fn is_weekend(d: NaiveDate) -> bool {
    matches!(d.weekday(), Weekday::Sat | Weekday::Sun)
}

/// The codes of the norms the calendar reads.
const CODES: [&str; 10] = [
    HOLIDAYS.code(),
    HOLIDAYS_SUSPENDED.code(),
    MARTIAL_LAW.code(),
    TAX_PAYMENT_WEEKEND_SHIFT.code(),
    TAX_FILING_DAYS_MONTH.code(),
    TAX_FILING_DAYS_QUARTER.code(),
    TAX_FILING_DAYS_YEAR.code(),
    TAX_PAYMENT_DAYS.code(),
    SINGLE_TAX_ADVANCE_DAY.code(),
    ESV_SELF_QUARTER_DAY.code(),
];

/// The core's production calendar, built from the norms of a database: public holidays by the
/// edition of ст. 73 КЗпП in force on their day, the transfer of a day off (ч. 3 ст. 67), their
/// suspension under martial law (ч. 6 ст. 6 Закону № 2136-IX) and the move of a payment deadline
/// off a day off (абз. 13 п. 57.1 ПКУ). Loaded once ([`NormCalendar::load`]); after that every
/// question is just a date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NormCalendar {
    holidays: Timeline<Vec<HolidayDay>>,
    suspended: Timeline<bool>,
    martial: Timeline<bool>,
    payment_shift: Timeline<bool>,
    filing_month: Timeline<u32>,
    filing_quarter: Timeline<u32>,
    filing_year: Timeline<u32>,
    payment_days: Timeline<u32>,
    single_tax_advance_day: Timeline<u32>,
    esv_self_quarter_day: Timeline<u32>,
}

/// The value of a whole-number norm on `d`; «не задано» if there is no version.
fn whole_on(t: &Timeline<u32>, code: &str, d: NaiveDate) -> Result<u32> {
    t.at(d).copied().ok_or_else(|| not_set(code, d))
}

impl NormCalendar {
    /// The calendar built from the norms of the database (both layers: the accountant's version
    /// overrides the built-in one).
    pub fn load<C: crate::posting::BoundedReads + ?Sized>(ctx: &C) -> Result<Self> {
        let rows = reads_of(ctx).norm_rows_of(&CODES)?;
        NormCalendar::of_versions(&rows)
    }

    /// The calendar built from the given versions (which may hold every code; versions of other
    /// norms are ignored).
    pub fn of_versions(versions: &[NormVersion]) -> Result<Self> {
        NormCalendar::of(|code| {
            Ok(versions
                .iter()
                .filter(|v| v.code == code)
                .cloned()
                .collect())
        })
    }

    /// The calendar built from the versions that `of` returns for a code.
    fn of(of: impl Fn(&str) -> Result<Vec<NormVersion>>) -> Result<Self> {
        Ok(NormCalendar {
            holidays: holidays(of(HOLIDAYS.code())?)?,
            suspended: switch(of(HOLIDAYS_SUSPENDED.code())?)?,
            martial: switch(of(MARTIAL_LAW.code())?)?,
            payment_shift: switch(of(TAX_PAYMENT_WEEKEND_SHIFT.code())?)?,
            filing_month: whole(of(TAX_FILING_DAYS_MONTH.code())?)?,
            filing_quarter: whole(of(TAX_FILING_DAYS_QUARTER.code())?)?,
            filing_year: whole(of(TAX_FILING_DAYS_YEAR.code())?)?,
            payment_days: whole(of(TAX_PAYMENT_DAYS.code())?)?,
            single_tax_advance_day: whole(of(SINGLE_TAX_ADVANCE_DAY.code())?)?,
            esv_self_quarter_day: whole(of(ESV_SELF_QUARTER_DAY.code())?)?,
        })
    }

    /// The calendar of the core's built-in versions (`norms/engine.yaml`), without a database: for
    /// the unit tests of the modules.
    #[expect(
        clippy::expect_used,
        reason = "the data file of the core is compiled in and checked by `build` and its tests"
    )]
    pub fn builtin() -> Self {
        let data = crate::norm_data!("norms/engine.yaml");
        let versions: Vec<NormVersion> = crate::platform::ledger::norm_data::parse(&data, "engine")
            .expect("the data file of the core parses")
            .into_iter()
            .map(|b| b.version)
            .collect();
        NormCalendar::of_versions(&versions).expect("the built-in calendar reads")
    }

    /// The same calendar with no martial law on any date: the holidays and the transfer apply on
    /// every date (for peacetime unit tests).
    pub fn without_martial_law(mut self) -> Self {
        self.martial = Timeline::empty();
        self
    }

    /// Whether martial law is in force on `d` (the norm `martial_law`). A date without a version
    /// (before 24.02.2022, Указ № 64/2022, ст. 1) has no martial law, the same as with the value
    /// `0` (the norm «не діє»).
    pub fn is_martial(&self, d: NaiveDate) -> bool {
        self.martial.at(d) == Some(&true)
    }

    /// Whether the public holidays and the transfer of a day off do not apply on `d`: under
    /// martial law once Закон № 2136-IX is in force (ч. 6 ст. 6, from 24.03.2022).
    pub fn holidays_suspended(&self, d: NaiveDate) -> bool {
        self.is_martial(d) && self.suspended.at(d) == Some(&true)
    }

    /// Whether `d` is a public holiday by the redaction of ст. 73 КЗпП in force on `d`
    /// (regardless of martial law).
    pub fn is_public_holiday(&self, d: NaiveDate) -> bool {
        self.holidays
            .at(d)
            .is_some_and(|days| days.iter().any(|h| h.is(d)))
    }

    /// Whether a public holiday on `d` is observed (not a working day, not counted in a vacation or
    /// in the days of an average), which is so only while the holidays apply.
    pub fn is_observed_holiday(&self, d: NaiveDate) -> bool {
        self.is_public_holiday(d) && !self.holidays_suspended(d)
    }

    /// The observed holidays of `year`, plus the days off transferred from those that fall on a
    /// weekend (ч. 3 ст. 67 КЗпП: to the next day that is not a weekend, a holiday or already
    /// transferred).
    fn days_off(&self, year: Year) -> Vec<NaiveDate> {
        let mut candidates: Vec<NaiveDate> = self
            .holidays
            .values
            .iter()
            .flatten()
            .filter_map(|h| h.in_year(year))
            .filter(|d| self.is_observed_holiday(*d))
            .collect();
        candidates.sort();
        candidates.dedup();
        let mut off = candidates.clone();
        for h in candidates.iter().filter(|h| is_weekend(**h)) {
            let mut next = kernel::dates::next_day(*h);
            while is_weekend(next) || off.contains(&next) {
                next = kernel::dates::next_day(next);
            }
            off.push(next);
        }
        off
    }

    /// Whether `d` is a working day: not a weekend, not an observed holiday, not a day off
    /// transferred from a holiday on a weekend.
    pub fn is_working_day(&self, d: NaiveDate) -> bool {
        !is_weekend(d) && !self.days_off(Year::of(d)).contains(&d)
    }

    /// The working days of `from..=to`.
    pub fn working_days_between(&self, from: NaiveDate, to: NaiveDate) -> u32 {
        // The days off of a year, computed once per year of the range.
        let mut cached: Option<(Year, Vec<NaiveDate>)> = None;
        let mut n: u32 = 0;
        for d in kernel::dates::days_through(from, to) {
            if is_weekend(d) {
                continue;
            }
            let year = Year::of(d);
            if cached.as_ref().is_none_or(|(y, _)| *y != year) {
                cached = Some((year, self.days_off(year)));
            }
            if cached.as_ref().is_some_and(|(_, off)| off.contains(&d)) {
                continue;
            }
            n = n.saturating_add(1);
        }
        n
    }

    /// The working days of a month.
    pub fn working_days(&self, period: Period) -> u32 {
        self.working_days_between(period.first_day(), period.last_day())
    }

    /// The working days of a month as [`WorkingDays`].
    pub fn working_days_of(&self, period: Period) -> WorkingDays {
        WorkingDays::new(i64::from(self.working_days(period)))
    }

    /// The working days of `from..=to` as [`WorkingDays`].
    pub fn working_days_in(&self, from: NaiveDate, to: NaiveDate) -> WorkingDays {
        WorkingDays::new(i64::from(self.working_days_between(from, to)))
    }

    /// The working day on or after `d` (п. 49.20 ПКУ: a deadline on a day off moves to the next
    /// operational day).
    pub fn next_working_day(&self, mut d: NaiveDate) -> NaiveDate {
        while !self.is_working_day(d) {
            d = kernel::dates::next_day(d);
        }
        d
    }

    /// The last working day strictly before `d`.
    pub fn previous_working_day(&self, d: NaiveDate) -> NaiveDate {
        let mut p = kernel::dates::prev_day(d);
        while !self.is_working_day(p) {
            p = kernel::dates::prev_day(p);
        }
        p
    }

    /// The last day of payment for the nominal deadline `nominal`: it moves to the next working day
    /// only while the switch `tax_payment_weekend_shift` is in force on it (абз. 13 п. 57.1 ПКУ,
    /// from 23.05.2020); before that it is the nominal day itself.
    pub fn payment_due(&self, nominal: NaiveDate) -> NaiveDate {
        if self.payment_shift.at(nominal) == Some(&true) {
            self.next_working_day(nominal)
        } else {
            nominal
        }
    }

    /// The deadlines of the declaration and then of payment (п. 49.18, 49.20, 57.1 ПКУ): `deadline`
    /// is the last day of filing under the Code; the number of days for payment is the norm
    /// `tax_payment_days` in force on that day.
    pub fn filing_deadlines(
        &self,
        deadline: NaiveDate,
        count: PaymentCount,
    ) -> Result<FilingDeadlines> {
        let submit = self.next_working_day(deadline);
        let from = match count {
            PaymentCount::FromUnmoved => deadline,
            PaymentCount::FromMoved => submit,
        };
        let days = whole_on(&self.payment_days, TAX_PAYMENT_DAYS.code(), deadline)?;
        let pay_nominal = kernel::dates::add_days(from, i64::from(days));
        Ok(FilingDeadlines {
            deadline,
            submit,
            pay_nominal,
            pay: self.payment_due(pay_nominal),
        })
    }

    /// The number of calendar days for filing a declaration for a base period of `period` ending on
    /// `period_end` (пп. 49.18.1–49.18.3 ПКУ): the norm for that period in force on `period_end`.
    pub fn filing_days(&self, period: FilingPeriod, period_end: NaiveDate) -> Result<Days> {
        let (t, code) = match period {
            FilingPeriod::Month => (&self.filing_month, TAX_FILING_DAYS_MONTH.code()),
            FilingPeriod::Quarter => (&self.filing_quarter, TAX_FILING_DAYS_QUARTER.code()),
            FilingPeriod::Year => (&self.filing_year, TAX_FILING_DAYS_YEAR.code()),
        };
        Ok(Days::new(i64::from(whole_on(t, code, period_end)?)))
    }

    /// The last day for filing a declaration under the Code, not moved off a day off: `period_end`
    /// plus [`NormCalendar::filing_days`] (пп. 49.18.1–49.18.3 ПКУ: «протягом … календарних днів,
    /// що настають за останнім календарним днем звітного (податкового) …»).
    pub fn filing_deadline(
        &self,
        period: FilingPeriod,
        period_end: NaiveDate,
    ) -> Result<NaiveDate> {
        let days = self.filing_days(period, period_end)?;
        Ok(kernel::dates::add_days(period_end, days.get()))
    }

    /// [`NormCalendar::filing_deadlines`] of a declaration for a base period of `period` ending
    /// on `period_end` ([`NormCalendar::filing_deadline`]).
    pub fn declaration_deadlines(
        &self,
        period: FilingPeriod,
        period_end: NaiveDate,
        count: PaymentCount,
    ) -> Result<FilingDeadlines> {
        let deadline = self.filing_deadline(period, period_end)?;
        self.filing_deadlines(deadline, count)
    }

    /// The single tax advance of groups 1–2 for `period`: due no later than the day of the month
    /// set by the norm `single_tax_advance_day`, inclusive (п. 295.1 ПКУ), and not moved off a day
    /// off.
    pub fn single_tax_advance(&self, period: Period) -> Result<NaiveDate> {
        let code = SINGLE_TAX_ADVANCE_DAY.code();
        let day = whole_on(&self.single_tax_advance_day, code, period.first_day())?;
        day_of(period, day, code)
    }

    /// The last day for a FOP to pay ЄСВ for himself in the month `month` (the month after the
    /// quarter): «до» the day of the norm `esv_self_quarter_day` (ч. 8 ст. 9 Закону № 2464-VI), so
    /// the day before it; a day off moves it to the next working day. `None` if the norm is not in
    /// force: before 13.10.2012 (Закон № 5292-VI) the law had no quarterly deadline and the
    /// contribution was paid for the year (the calendar shows no quarterly deadline; what the
    /// program says is in [`crate::norms::keys::ESV_SELF_QUARTER_BEFORE`]).
    pub fn esv_self_due(&self, month: Period) -> Result<Option<NaiveDate>> {
        let code = ESV_SELF_QUARTER_DAY.code();
        let Some(&day) = self.esv_self_quarter_day.at(month.first_day()) else {
            return Ok(None);
        };
        let until = day_of(month, day, code)?;
        Ok(Some(self.next_working_day(kernel::dates::prev_day(until))))
    }
}

/// The day `day` of the month `period`: a day of the norm the month has not is an error of the
/// data, not a date cut to the month.
fn day_of(period: Period, day: u32, code: &str) -> Result<NaiveDate> {
    let first = period.first_day();
    NaiveDate::from_ymd_opt(first.year(), first.month(), day).ok_or_else(|| {
        Error::internal(format!(
            "норма «{code}»: числа {day} немає в місяці {}",
            period.label_ua()
        ))
    })
}

/// The base reporting period of a declaration under п. 49.18 ПКУ, which decides how many days there
/// are to file it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilingPeriod {
    /// A calendar month: пп. 49.18.1, the norm `tax_filing_days_month`.
    Month,
    /// A calendar quarter or half-year (three quarters too, п. 49.19): пп. 49.18.2, the norm
    /// `tax_filing_days_quarter`.
    Quarter,
    /// A calendar year: пп. 49.18.3, the norm `tax_filing_days_year`.
    Year,
}

/// Calendar days in `from..=to` (0 when `to < from`).
pub fn calendar_days_between(from: NaiveDate, to: NaiveDate) -> u32 {
    days_count(Some(Days::between(from, to).get()))
}

/// The number of days in a date range as `u32`: chrono's whole range (±262 000 years) has fewer
/// than 2^32 days, so the conversion never fails.
#[expect(
    clippy::expect_used,
    reason = "the days of a range of chrono's dates (±262 000 years, < 2^28) always fit in u32"
)]
fn days_count(days: Option<i64>) -> u32 {
    // saturate: a count of days out of `u32` is none (`None` of the API)
    days.and_then(|n| u32::try_from(n).ok())
        .expect("the days of a range of dates fit in u32")
}

/// Calendar days in `from..=to` as [`Days`] (zero when `to < from`).
pub fn calendar_days_in(from: NaiveDate, to: NaiveDate) -> Days {
    Days::new(i64::from(calendar_days_between(from, to)))
}

/// The policy option that counts the 10 days of payment from the **moved** filing deadline:
/// `{"tax": {"paymentDueFromMovedDeadline": true}}`, in the «Податки» section of the policy
/// ([`crate::accounting::policy::TaxOptions`]), the same for a legal entity and a FOP. A single
/// option covers every payment deadline counted from the deadline of filing a declaration: the
/// single tax and the military levy (`mod-fop`), the taxes on income accrued and not paid
/// (пп. 168.1.5 ПКУ, `mod-payroll`), the tax on withdrawn capital (`mod-closing`), the
/// environmental tax and the rent (`mod-localtax`), and the kind of payment of a tax payment
/// (`mod-cash`).
pub const PAYMENT_DUE_FROM_MOVED_DEADLINE: (&str, &str) = ("tax", "paymentDueFromMovedDeadline");

/// The day from which the 10 calendar days of payment after the filing deadline are counted
/// (п. 57.1 абз. 1 ПКУ: «протягом 10 календарних днів, що настають за останнім днем відповідного
/// граничного строку, передбаченого цим Кодексом для подання податкової декларації»; п. 49.20 moves
/// the last day of filing off a day off). The norm can be read both ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PaymentCount {
    /// (а), the default: from the deadline set by the Code, not moved, as the official tax calendar
    /// of the DPS counts it (I кв. 2026: 10.05 → payment 20.05.2026). A payment on this day is
    /// never late under either reading.
    #[default]
    FromUnmoved,
    /// (б), the policy option [`PAYMENT_DUE_FROM_MOVED_DEADLINE`]: from the deadline moved under
    /// п. 49.20 (I кв. 2026: 11.05 → 21.05.2026). The DPS may treat a payment on the last day as
    /// late (п. 124.1: 5 %).
    FromMoved,
}

impl PaymentCount {
    /// The option of an accounting policy ([`PAYMENT_DUE_FROM_MOVED_DEADLINE`], the section
    /// [`crate::accounting::policy::TaxOptions`]).
    pub fn of_policy(policy: &crate::AccountingPolicy) -> crate::Result<Self> {
        let options = policy.section::<crate::accounting::policy::TaxOptions>()?;
        Ok(if options.payment_due_from_moved_deadline {
            PaymentCount::FromMoved
        } else {
            PaymentCount::FromUnmoved
        })
    }
}

/// The deadlines for filing a declaration and paying its tax.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FilingDeadlines {
    /// The last day of filing by the Code (40 / 60 days, п. 49.18), not moved.
    pub deadline: NaiveDate,
    /// The last day of filing moved off a day off (п. 49.20).
    pub submit: NaiveDate,
    /// The last of the calendar days of payment after the deadline counted by [`PaymentCount`]
    /// (п. 57.1 абз. 1; the norm `tax_payment_days`).
    pub pay_nominal: NaiveDate,
    /// [`Self::pay_nominal`] moved off a day off while the switch `tax_payment_weekend_shift` is
    /// in force (п. 57.1 абз. 13: «Якщо граничний строк сплати … припадає на вихідний або
    /// святковий день, останнім днем сплати … вважається операційний день, що настає за вихідним
    /// або святковим днем»).
    pub pay: NaiveDate,
}

// --- the deadlines of the forms of Держстат ---------------------------------------------------

/// A row of a Держстат calendar for submitting its forms (one version per submission year, a list
/// norm of the module that owns the forms, `payroll.stat_deadline_calendar`): the form's row in the
/// calendar, the month of submission and its day.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct StatCalendarRow {
    pub form: String,
    pub month: u32,
    pub day: u32,
}

impl NormRow for StatCalendarRow {
    const COLUMNS: &'static [NormColumn] = &[
        NormColumn {
            name: "form",
            label: "Форма (рядок календаря)",
            unit: NormUnit::Code,
        },
        NormColumn {
            name: "month",
            label: "Місяць подання",
            unit: NormUnit::Count,
        },
        NormColumn {
            name: "day",
            label: "День подання",
            unit: NormUnit::Count,
        },
    ];
}

impl NormCalendar {
    /// The last day to file a Держстат form that names the day `nominal` («не пізніше 7-го числа
    /// місяця, наступного за звітним»): the date in row `row` of the Держстат calendar of the
    /// submission year (`calendar`, the rows of the version in force on the first day of the month
    /// of `nominal`) for the month of `nominal`, or else `nominal` moved off a day off to the next
    /// working day (ч. 5 ст. 254 ЦК: «Якщо останній день строку припадає на вихідний, святковий або
    /// інший неробочий день, … днем закінчення строку є перший за ним робочий день»; under martial
    /// law holidays are working days, so a Saturday or a Sunday moves to Monday, as the Держстат
    /// calendars of 2026 and 2027 do). The second value says whether the date comes from the
    /// calendar. One rule for the reports of the modules and the submission journal (`regforms`).
    pub fn stat_form_due(
        &self,
        nominal: NaiveDate,
        row: &str,
        calendar: Option<&[StatCalendarRow]>,
    ) -> (NaiveDate, bool) {
        if let Some(d) = calendar
            .into_iter()
            .flatten()
            .find(|r| r.form == row && r.month == nominal.month())
            .and_then(|r| NaiveDate::from_ymd_opt(nominal.year(), r.month, r.day))
        {
            return (d, true);
        }
        (self.next_working_day(nominal), false)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::testing::TestApp;

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn the_built_in_calendar_reads_each_redaction_on_its_date() {
        let cal = NormCalendar::builtin();
        // 14.10.2014 was a working day; 14.10.2015 is День захисника України (Закон № 238-VIII).
        assert!(!cal.is_public_holiday(d("2014-10-14")));
        assert!(cal.is_public_holiday(d("2015-10-14")));
        assert_eq!(cal.working_days("2014-10".parse().unwrap()), 23);
        assert_eq!(cal.working_days("2015-10".parse().unwrap()), 21);
        // 02.05.2017 was a holiday, 02.05.2018 was not (Закон № 2211-VIII); 25.12.2017 was a
        // holiday.
        assert!(cal.is_public_holiday(d("2017-05-02")));
        assert!(!cal.is_public_holiday(d("2018-05-02")));
        assert!(cal.is_public_holiday(d("2017-12-25")));
        assert_eq!(cal.working_days("2017-12".parse().unwrap()), 20);
        // 08.03.2022 was observed: Закон № 2136-IX is in force only from 24.03.2022.
        assert!(cal.is_martial(d("2022-03-08")));
        assert!(!cal.holidays_suspended(d("2022-03-08")));
        assert!(!cal.is_working_day(d("2022-03-08")));
        assert_eq!(cal.working_days("2022-03".parse().unwrap()), 22);
        // 25.04.2022, the Monday after Easter on 24.04, is a working day: the day off is not moved.
        assert!(cal.holidays_suspended(d("2022-04-24")));
        assert!(cal.is_working_day(d("2022-04-25")));
        // Under martial law every weekday is a working day: 24.08.2026 (Monday).
        assert!(cal.is_working_day(d("2026-08-24")));
        assert!(!cal.is_working_day(d("2026-03-01")));
        assert_eq!(cal.working_days("2026-03".parse().unwrap()), 22);
        assert_eq!(
            cal.working_days_in(d("2026-03-01"), d("2026-03-08")),
            WorkingDays::new(5)
        );
        // 2021: 09.05 (Sunday) moves the day off to Monday 10.05
        assert!(!cal.is_working_day(d("2021-05-10")));
        assert_eq!(cal.next_working_day(d("2021-05-10")), d("2021-05-11"));
        assert_eq!(cal.previous_working_day(d("2026-03-09")), d("2026-03-06"));
    }

    #[test]
    fn peacetime_moves_the_day_off_of_a_holiday_on_a_weekend() {
        let cal = NormCalendar::builtin().without_martial_law();
        // March 2026: 8 March (Sunday) → Monday 9 March off: 22 − 1 = 21
        assert_eq!(cal.working_days("2026-03".parse().unwrap()), 21);
        assert!(!cal.is_working_day(d("2026-03-09")));
        // 2027: 08.05 (Saturday) → Monday 10.05 off; 02.05 Easter (Sunday) → Monday 03.05 off
        assert!(!cal.is_working_day(d("2027-05-10")));
        assert!(!cal.is_working_day(d("2027-05-03")));
        assert_eq!(cal.next_working_day(d("2027-05-10")), d("2027-05-11"));
    }

    #[test]
    fn the_term_of_payment_moves_off_a_day_off_from_23_05_2020() {
        let cal = NormCalendar::builtin();
        // 01.03.2020 (Sunday) is before абз. 13 п. 57.1, so it is not moved.
        assert_eq!(cal.payment_due(d("2020-03-01")), d("2020-03-01"));
        // 30.05.2020 (Saturday) is moved to Monday 01.06.2020.
        assert_eq!(cal.payment_due(d("2020-05-30")), d("2020-06-01"));
    }

    #[test]
    fn the_terms_of_a_declaration_are_the_norms_of_the_core() {
        let t = TestApp::new();
        let (a, b) = (PaymentCount::FromUnmoved, PaymentCount::FromMoved);
        t.read(|ctx| {
            let cal = NormCalendar::load(ctx)?;
            // I кв. 2026: 31.03 + 40 = 10.05.2026 (нд) → подання 11.05; сплата 20.05 · (б) 21.05
            let q1 = cal.declaration_deadlines(FilingPeriod::Quarter, d("2026-03-31"), a)?;
            assert_eq!(
                (q1.deadline, q1.submit, q1.pay),
                (d("2026-05-10"), d("2026-05-11"), d("2026-05-20"))
            );
            assert_eq!(
                cal.filing_deadlines(d("2026-05-10"), b)?.pay,
                d("2026-05-21")
            );
            // II кв. 2025: 09.08.2025 (сб) → 11.08; сплата 19.08 · (б) 21.08
            assert_eq!(
                cal.filing_deadlines(d("2025-08-09"), a)?.pay,
                d("2025-08-19")
            );
            assert_eq!(
                cal.filing_deadlines(d("2025-08-09"), b)?.pay,
                d("2025-08-21")
            );
            // місяць: 31.10.2026 + 20 = 20.11.2026; рік: 31.12.2026 + 60 = 01.03.2027
            assert_eq!(
                cal.filing_deadline(FilingPeriod::Month, d("2026-10-31"))?,
                d("2026-11-20")
            );
            assert_eq!(
                cal.filing_deadline(FilingPeriod::Year, d("2026-12-31"))?,
                d("2027-03-01")
            );
            // In quarter I of 2021 (before martial law), 10.05.2021 is the day off transferred from
            // 09.05, so the date moves to 11.05.
            let q = cal.declaration_deadlines(FilingPeriod::Quarter, d("2021-03-31"), a)?;
            assert_eq!((q.deadline, q.submit), (d("2021-05-10"), d("2021-05-11")));
            // VAT for January 2020: 20.02 + 10 = 01.03.2020 (Sunday), which is not moved, because
            // this is before 23.05.2020.
            let jan = cal.declaration_deadlines(FilingPeriod::Month, d("2020-01-31"), a)?;
            // The ЄП advance for September 2026 is due on 20.09 (Sunday) and is not moved. ЄСВ for
            // quarter III of 2026, «до 20.10», is due on 19.10.2026 (Monday); for quarter I of
            // 2026, 19.04 (Sunday) moves to 20.04.2026.
            let p = |s: &str| s.parse::<Period>().unwrap();
            assert_eq!(cal.single_tax_advance(p("2026-09"))?, d("2026-09-20"));
            assert_eq!(cal.esv_self_due(p("2026-10"))?, Some(d("2026-10-19")));
            assert_eq!(cal.esv_self_due(p("2026-04"))?, Some(d("2026-04-20")));
            assert_eq!(
                (jan.pay_nominal, jan.pay),
                (d("2020-03-01"), d("2020-03-01"))
            );
            let mut p = crate::AccountingPolicy::default();
            assert_eq!(PaymentCount::of_policy(&p)?, a);
            p.set_section(&crate::accounting::policy::TaxOptions {
                payment_due_from_moved_deadline: true,
                nonresident_movable_sale:
                    crate::accounting::policy::NonresidentMovableSale::GeneralRate,
            });
            assert_eq!(PaymentCount::of_policy(&p)?, b);
            Ok(())
        });
    }

    #[test]
    fn a_day_of_the_list_is_a_day_of_a_month_or_a_movable_feast() {
        let day = |t: &str| HolidayDay::try_from(t.to_string());
        assert_eq!(day("01-01"), Ok(HolidayDay::Fixed { month: 1, day: 1 }));
        assert_eq!(day("EASTER"), Ok(HolidayDay::Easter));
        assert_eq!(day("TRINITY"), Ok(HolidayDay::Trinity));
        assert!(day("13-01").is_err());
        assert!(day("02-30").is_err());
        assert!(day("Великдень").is_err());
        assert_eq!(calendar_days_between(d("2026-03-02"), d("2026-03-08")), 7);
        assert_eq!(calendar_days_between(d("2026-03-08"), d("2026-03-02")), 0);
        assert_eq!(
            calendar_days_in(d("2026-03-01"), d("2026-03-31")),
            Days::new(31)
        );
    }

    #[test]
    fn a_form_of_derzhstat_is_due_on_the_date_of_its_calendar_else_on_the_monday() {
        let d = |s: &str| kernel::parse_date(s).unwrap();
        let cal = NormCalendar::builtin();
        let calendar = [StatCalendarRow {
            form: "1-ПВ (місячна)".into(),
            month: 11,
            day: 9,
        }];
        // 07.11.2026 is a Saturday, and the 2026 calendar says 09.11.
        assert_eq!(
            cal.stat_form_due(d("2026-11-07"), "1-ПВ (місячна)", Some(&calendar)),
            (d("2026-11-09"), true)
        );
        // With no calendar row for the form, the day the form names moves from Saturday to Monday.
        assert_eq!(
            cal.stat_form_due(d("2026-11-07"), "3-борг", Some(&calendar)),
            (d("2026-11-09"), false)
        );
        // 10.01.2027 is a Sunday → 11.01.2027 (the draft of the 2027 calendar); a weekday stays.
        assert_eq!(
            cal.stat_form_due(d("2027-01-10"), "9-ЗЕЗ", None),
            (d("2027-01-11"), false)
        );
        assert_eq!(
            cal.stat_form_due(d("2026-04-10"), "9-ЗЕЗ", None),
            (d("2026-04-10"), false)
        );
    }
}
