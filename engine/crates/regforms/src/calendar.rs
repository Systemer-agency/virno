//! The calendar of the reporting: the tax calendar of a payer of the single tax extended to every
//! organization — what to file and what to pay by which date.
//!
//! * **A report** — a registered form the organization files ([`crate::audience`]: by its profile
//!   with the tax status of the period; [`FormPackage::filed_for`]: the periods its module keeps),
//!   with the last day of filing of its package ([`FormPackage::deadlines_for`]: п. 49.18, 49.20
//!   ПКУ, the dated norms and the calendars of Держстат of the module that owns the form). Its
//!   state is the state of its filing in the journal of submissions ([`crate::filing`], the same
//!   for the grid of «Регламентована звітність» and the declaration document): «не вивантажено»,
//!   «XML вивантажено», «подано» (the receipt «прийнято», the mark the accountant puts by one press
//!   — [`crate::filing::mark`] — or the opening data) or «прострочено» (not exported and not filed
//!   after the last day). The forms whose module has a calendar of its own (the single tax, the
//!   local taxes: [`FormPackage::own_calendar`]) and the forms made for a document are not here.
//! * **A payment** — a tax a form declares ([`FormPackage::pays`]) with its last day of payment
//!   ([`PayTerm`]) and the sum from the books: accrued by the period — the credit of the account of
//!   the tax by its subconto `tax` less the debits that are no payment (a tax credit, a refund of
//!   the withheld) — in whole hryvnias for a form that declares it so (the profit tax:
//!   [`TaxPayment::whole_hryvnias`]) or as the rounded lines of the return make it (VAT:
//!   [`TaxPayment::declared`]), paid — the debits from the cash and the accounts (30, 31),
//!   allocated to the obligations in the order of their last days, as the tax calendar of a payer
//!   of the single tax does. Its state: «сплачено», «очікується», «прострочено».
//!
//! **The horizon**: the last days of the current and the next month; a payment not made stays
//! overdue from 1 January of the previous year on (the tax calendar of a ФОП keeps the debt of the
//! previous year too). A report whose last day passed in one of the months before stays while it
//! still asks for something — «прострочено» (not exported, not filed) or «XML вивантажено» (its
//! receipt not marked) — or was marked filed in the window (the mark can be taken off where it was
//! put) — for as many months before the month of the window as the point [`OverdueReports`] says (3
//! months, a setting of the program); an older one is not in the calendar any more: the marks are
//! new, and every report of a base with history would be overdue («Обмеження»).
//!
//! **The panel «Потребує уваги»**: [`deadline_of`] makes a line not filed and not paid a deadline;
//! the source and the group «Строки звітів і податків» with the setting of how many days ahead (the
//! one of the whole panel, `review.attention_horizon_days`) are the module `statements`
//! (`mod-statements/src/review/calendar.rs`), and so is the setting of the months of
//! [`OverdueReports`]: a setting of the program is not read in the crate of the regulated reports
//! (`cargo xtask check-deps`, settings-scope), the module that keeps it contributes the point.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::calendar::{NormCalendar, PaymentCount};
use engine::kinds::Tax;
use engine::prelude::*;
use engine::review::{Deadline, DeadlineAction};
use engine::typed::Kind;
use kernel::Year;
use schemars::JsonSchema;
use serde::Serialize;

use crate::filing::{FilingBook, FilingKind, FilingState};
use crate::journal;
use crate::package::{FormPackage, PayTerm, TaxPayment};
use crate::period::ReportPeriod;
use crate::registry::{self, RegisteredForm};

/// The code of the screen «Календар звітності» in «Звітність».
pub const SCREEN: &str = "reporting.calendar";

/// How many months an unfiled report stays in the calendar after the month of its last day (a
/// program setting, 3 months): a function of the module that keeps the setting
/// (`statements.calendar_overdue_months`). This crate reads no settings (settings-scope), so the
/// module contributes it; without a contribution there are none, and the calendar starts with the
/// current month.
pub type OverdueMonthsFn = std::sync::Arc<dyn Fn(&ReadCtx<'_>) -> Result<u32> + Send + Sync>;

/// The point of [`OverdueMonthsFn`] (`Optional`), declared by [`crate::RegformsModule`].
pub struct OverdueReports {
    pub months: OverdueMonthsFn,
}

// surface: the regforms point through which statements gives the number of months an unfiled report
// stays in the reporting calendar; regforms reads no program setting (settings-scope)
impl engine::app::Point for OverdueReports {
    type Item = OverdueReports;
    type Arity = engine::app::Optional;
    const NAME: &'static str = "regforms_overdue_reports";

    /// The function runs as the module that contributed it.
    fn scoped(
        item: std::sync::Arc<OverdueReports>,
        scope: engine::platform::acting::ModuleScope,
    ) -> std::sync::Arc<OverdueReports> {
        let months = std::sync::Arc::clone(&item.months);
        std::sync::Arc::new(OverdueReports {
            months: std::sync::Arc::new(move |ctx| scope.run(|| months(ctx))),
        })
    }
}

/// The earliest day from which a report due before the window start `from` is still in the
/// calendar: [`OverdueReports`] months before the month of `from`, but not before `floor` (the
/// first day of the years the calendar reads).
fn overdue_from(ctx: &ReadCtx<'_>, from: NaiveDate, floor: NaiveDate) -> Result<NaiveDate> {
    let months = match ctx.port::<OverdueReports>() {
        Some(p) => (p.months)(ctx)?,
        None => 0,
    };
    let months = i32::try_from(months)
        .map_err(|_| Error::internal("календар звітності: забагато місяців прострочених звітів"))?;
    Ok(Period::of(from)
        .add_months(-months)
        .first_day()
        .max(floor)
        .min(from))
}

/// What a line of the calendar is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformCalendarKind")]
pub enum LineKind {
    /// Подати звіт.
    File,
    /// Сплатити податок.
    Pay,
}

/// The state of a line on the business date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformCalendarState")]
pub enum LineState {
    /// A report: no XML in the journal, not marked filed, the last day not passed.
    NotExported,
    /// A report: the XML is in the journal, its receipt not marked.
    Exported,
    /// A report: the receipt «прийнято» is marked, or the accountant marked it filed.
    Filed,
    /// A payment: nothing left to pay.
    Paid,
    /// A payment: the last day has not passed (including when nothing is accrued yet).
    Expected,
    /// After the last day: a report not exported and not filed, or a payment not made.
    Overdue,
    /// A report of Держстат the organization does not file: not a respondent of its survey, the
    /// accountant switched the form off ([`crate::journal::set_form_filed`]).
    NotFiled,
}

impl LineState {
    /// The label of the state.
    pub fn label(self) -> &'static str {
        match self {
            LineState::NotExported => "не вивантажено",
            LineState::Exported => "XML вивантажено",
            LineState::Filed => "подано",
            LineState::Paid => "сплачено",
            LineState::Expected => "очікується",
            LineState::Overdue => "прострочено",
            LineState::NotFiled => "не подаємо",
        }
    }

    /// Nothing more to do.
    pub fn done(self) -> bool {
        matches!(
            self,
            LineState::Filed | LineState::Paid | LineState::NotFiled
        )
    }
}

/// A line of the calendar.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformCalendarLine")]
pub struct CalendarLine {
    pub kind: LineKind,
    /// The form: the report to file, or the one that declares the tax.
    pub form: String,
    /// «Податкова декларація з податку на додану вартість», «ПДВ».
    pub title: String,
    /// The reporting period of the form.
    pub period: ReportPeriod,
    pub period_label: String,
    /// The last day to file or to pay.
    pub due: NaiveDate,
    pub state: LineState,
    pub state_label: String,
    /// To whom and how the last day is counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// Звіт: стан подання з журналу подань.
    // ([`crate::filing`]): the export day, the date and receipt of the filing, and whether the
    // accountant's mark can be removed
    #[serde(skip_serializing_if = "Option::is_none")]
    pub filing: Option<FilingState>,
    /// A report of Держстат: the accountant may switch the form off for the organization (filed
    /// only by a respondent of the survey) and back on.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub switchable: bool,
    /// A payment: the tax code from the catalog `tax`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax: Option<String>,
    /// A payment: accrued by the period, paid of it, left to pay.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accrued: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paid: Option<Amount>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub balance: Option<Amount>,
}

/// The calendar window (horizon) on `today`: from the first day of its month to the last day of the
/// next one.
pub fn horizon(today: NaiveDate) -> (NaiveDate, NaiveDate) {
    let month = Period::of(today);
    (month.first_day(), month.next().last_day())
}

/// A form the organization files for a period, with its last day of filing.
struct Filing {
    form: std::sync::Arc<RegisteredForm>,
    period: ReportPeriod,
    nominal: NaiveDate,
    submit: NaiveDate,
}

/// The periods of a form's period kinds that end in `years`, ordered by end date.
fn periods_of(p: &FormPackage, years: std::ops::RangeInclusive<i32>) -> Vec<ReportPeriod> {
    let mut out = Vec::new();
    for y in years {
        let Ok(year) = Year::new(y) else {
            continue;
        };
        for kind in &p.period_kinds {
            match kind {
                kernel::TaxPeriodKind::Month => out.extend(
                    kernel::Month::all().map(|m| ReportPeriod::month(Period::from_parts(year, m))),
                ),
                kernel::TaxPeriodKind::Quarter => out.extend(
                    kernel::Month::all()
                        .map(|m| Period::from_parts(year, m))
                        .filter(|m| m.is_quarter_end())
                        .map(ReportPeriod::quarter_of),
                ),
                kernel::TaxPeriodKind::HalfYear => out.push(ReportPeriod::half_year(year)),
                kernel::TaxPeriodKind::NineMonths => out.push(ReportPeriod::nine_months(year)),
                kernel::TaxPeriodKind::Year => out.push(ReportPeriod::year(year)),
            }
        }
    }
    out.sort_by_key(|p| (p.last_day(), p.first_day()));
    out
}

/// Everything the calendar of `org` reads once.
struct Books<'c> {
    ctx: &'c ReadCtx<'c>,
    org: Id,
    profile: Option<engine::sections::OrgProfile>,
    start: Option<NaiveDate>,
    cal: NormCalendar,
    count: PaymentCount,
    statuses: BTreeMap<i32, Vec<Vec<engine::tax_profile::DatedTaxStatus>>>,
}

impl<'c> Books<'c> {
    fn load(
        ctx: &'c ReadCtx<'c>,
        org: &Id,
        years: std::ops::RangeInclusive<i32>,
        on: NaiveDate,
    ) -> Result<Self> {
        let mut statuses = BTreeMap::new();
        for y in years {
            statuses.insert(
                y,
                engine::tax_profile::history::statuses_by_month(ctx, org, y)?,
            );
        }
        Ok(Books {
            ctx,
            org: *org,
            profile: ctx.org_profile(org)?,
            start: engine::closing::accounting_start(ctx, org)?,
            cal: NormCalendar::load(ctx)?,
            count: PaymentCount::of_policy(&ctx.policy(org, on)?)?,
            statuses,
        })
    }

    /// Whether the organization files the form `f` for `period`: its profile with the tax status
    /// of the period (the rule of `regforms.form.list`), then the rule of its module.
    fn files(&self, f: &RegisteredForm, period: &ReportPeriod) -> Result<bool> {
        if let Some(profile) = &self.profile {
            let year = period.year_of().get();
            // A year with no statuses read predates the books: its periods have no status.
            let by_month: &[_] = match self.statuses.get(&year) {
                Some(months) => months,
                None => &[],
            };
            let infos = crate::usecases::form_list::statuses_of(*period, by_month);
            let statuses: Vec<crate::audience::StatusInPeriod<'_>> = infos
                .iter()
                .map(|s| crate::audience::StatusInPeriod {
                    tax_system: &s.tax_system,
                    vat_payer: s.vat_payer,
                })
                .collect();
            if crate::audience::filed_by(&f.package, profile, &statuses).is_err() {
                return Ok(false);
            }
        }
        f.package.files_period(self.ctx, &self.org, period)
    }

    /// The calendar forms that the organization files, with their periods ending in `years`.
    ///
    /// Only what the calendar may show: reports whose last day falls in `from..=to` and taxes whose
    /// last payment day is `debts_from` or later; periods not ended by `to` are not due yet.
    fn filings(
        &self,
        years: std::ops::RangeInclusive<i32>,
        from: NaiveDate,
        debts_from: NaiveDate,
        to: NaiveDate,
    ) -> Result<Vec<Filing>> {
        let mut out = Vec::new();
        for f in registry::all(self.ctx) {
            let p = &f.package;
            if p.own_calendar || p.per_document.is_some() || p.no_deadline {
                continue;
            }
            for period in periods_of(p, years.clone()) {
                if period.last_day() > to || p.applies_to(&period).is_err() {
                    continue;
                }
                let Some(d) = p.deadlines_for(self.ctx, &self.cal, &period)? else {
                    continue;
                };
                let filing = Filing {
                    form: std::sync::Arc::clone(&f),
                    period,
                    nominal: d.nominal,
                    submit: d.submit,
                };
                let mut wanted = (from..=to).contains(&filing.submit);
                for pay in &p.payments {
                    wanted = wanted || self.pay_due(&filing, pay)? >= debts_from;
                }
                if wanted && self.files(&f, &period)? {
                    out.push(filing);
                }
            }
        }
        Ok(out)
    }

    /// The last day of payment of `payment` declared by the form for `filing`'s period.
    fn pay_due(&self, filing: &Filing, payment: &TaxPayment) -> Result<NaiveDate> {
        match payment.term {
            PayTerm::AfterFiling => Ok(self.cal.filing_deadlines(filing.nominal, self.count)?.pay),
            PayTerm::DayOfNextMonth(norm) => {
                let end = filing.period.last_day();
                let month = Period::of(end).next();
                let day = norm.on(self.ctx, end)?;
                let last = month.last_day();
                let nominal = NaiveDate::from_ymd_opt(
                    chrono::Datelike::year(&last),
                    chrono::Datelike::month(&last),
                    day.min(chrono::Datelike::day(&last)),
                )
                .ok_or_else(|| {
                    Error::internal(format!("норма «{}»: числа {day} немає", norm.code()))
                })?;
                Ok(self.cal.next_working_day(nominal))
            }
        }
    }
}

/// Whether `corr`, the account on the other side, is cash or a bank account: a debit of the tax
/// account against it is a payment, a credit a refund.
fn is_money(corr: &str) -> bool {
    corr.starts_with(engine::accounts::acc::CASH.code())
        || corr.starts_with(engine::accounts::acc::BANK_ACCOUNTS.code())
}

/// The period's accrual `books` as the form declares it ([`TaxPayment::whole_hryvnias`]): rounded
/// to whole hryvnias, half away from zero (`crate::round_uah`; Порядок № 21 розд. III п. 4 for
/// VAT), or unchanged. The payer pays the amount on the return (п. 57.1 ПКУ), so the kopecks that
/// the return rounds off are neither a debt of the period nor, once payments are allocated in
/// last-day order, a payment toward the next one (which would otherwise show «сплачено 0,08»).
fn declared(pay: &TaxPayment, books: Amount) -> Amount {
    if pay.whole_hryvnias {
        Amount::new(crate::round_uah(books.decimal()))
    } else {
        books
    }
}

/// Accruals (by the first day of the month) and payments of a tax of `org` from `from` to `to`,
/// from one aggregated query of the turnovers of its account by subconto `tax`.
fn tax_turnovers(
    ctx: &ReadCtx<'_>,
    org: &Id,
    account: &str,
    tax: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<(BTreeMap<NaiveDate, Amount>, Amount)> {
    let q = CorrQuery::new(account, from, to)
        .sub(0, tax)
        .periodicity(Periodicity::Month);
    let mut accrued: BTreeMap<NaiveDate, Amount> = BTreeMap::new();
    let mut paid = Amount::ZERO;
    for r in ctx.corr_turnovers_by_subconto(org, &q)? {
        if is_money(&r.corr) {
            paid += r.dr - r.cr;
        } else if let Some(month) = r.period {
            *accrued.entry(month).or_default() += r.cr - r.dr;
        }
    }
    Ok((accrued, paid))
}

/// A tax of the catalog `tax` with its account.
struct TaxItem {
    id: Id,
    name: String,
    code: &'static str,
    account: String,
}

fn tax_item(
    ctx: &ReadCtx<'_>,
    tax: engine::accounting::catalogs::Predefined<Tax>,
) -> Result<Option<TaxItem>> {
    let Some(item) = ctx.catalog_by_code(<Tax as Kind>::CODE, tax.code())? else {
        return Ok(None);
    };
    // The account read is the card's; a broken card is an error, not «no tax».
    let account = engine::core_catalogs::tax_account(&item)?;
    Ok(Some(TaxItem {
        id: item.id,
        name: item.name.clone(),
        code: tax.code(),
        account,
    }))
}

/// The state of a line of a report on `today` from the state of its filing: filed, exported,
/// else overdue after the last day `submit`.
fn report_state(filing: &FilingState, submit: NaiveDate, today: NaiveDate) -> LineState {
    match filing.state() {
        FilingKind::Filed => LineState::Filed,
        FilingKind::Exported => LineState::Exported,
        FilingKind::NotFiled | FilingKind::Rejected | FilingKind::BeforeStart => {
            if submit < today {
                LineState::Overdue
            } else {
                LineState::NotExported
            }
        }
    }
}

/// The calendar lines of `org` due in `from..=to`, ordered by last day. Also included: unpaid
/// payments since 1 January of the year before `from`, and unfiled reports (overdue, or exported
/// without a receipt) from the [`OverdueReports`] months before the month of `from`.
pub fn lines(
    ctx: &engine::ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<CalendarLine>> {
    // A ФОП has its own tax calendar (`fop.calendar`), which holds its taxes and reports.
    if ctx.org_profile(org)?.is_some_and(|p| p.is_fop()) {
        return Ok(Vec::new());
    }
    let today = ctx.today();
    let debts_from = Year::of(from)
        .prev()
        .map(Year::first_day)
        .ok_or_else(|| Error::internal("календар звітності: рік поза календарем"))?;
    // Periods whose deadlines may fall in the window: a year's period ends before its last day (60
    // days, 28 February), so take the years of the window and the year before.
    let years = (Year::of(debts_from).get() - 1)..=Year::of(to).get();
    let reports_from = overdue_from(ctx, from, debts_from)?;
    let books = Books::load(ctx, org, years.clone(), to)?;
    let filings = books.filings(years, reports_from, debts_from, to)?;
    let book: FilingBook = crate::filing::book(ctx, org)?;
    let off = journal::forms_not_filed(ctx, org)?;
    let mut out = Vec::new();
    for f in &filings {
        let p = &f.form.package;
        // A period ended before the start of accounting is not the program's to file.
        if books.start.is_some_and(|s| f.period.last_day() < s) {
            continue;
        }
        if !(reports_from..=to).contains(&f.submit) {
            continue;
        }
        let filing = book.state(&p.code, &f.period, None);
        let mut state = report_state(&filing, f.submit, today);
        let switchable = p.format == crate::format::XmlFormat::Derzhstat;
        if switchable && off.contains(&p.code) && state != LineState::Filed {
            state = LineState::NotFiled;
        }
        // A report due before the window stays while it still needs action: neither filed nor
        // exported (overdue), or exported without the receipt marked; a report filed in the window
        // also stays, so the mark put on it here can be removed here.
        let filed_in_window = state == LineState::Filed
            && filing.filed_on().is_some_and(|d| (from..=to).contains(&d));
        if f.submit < from
            && !matches!(state, LineState::Overdue | LineState::Exported)
            && !filed_in_window
        {
            continue;
        }
        out.push(CalendarLine {
            kind: LineKind::File,
            form: p.code.clone(),
            title: p.title.clone(),
            period: f.period,
            period_label: f.period.label(),
            due: f.submit,
            state,
            state_label: state.label().to_string(),
            note: p.deadline_note_for(ctx, &books.cal, &f.period)?,
            filing: Some(filing),
            switchable,
            tax: None,
            accrued: None,
            paid: None,
            balance: None,
        });
    }
    out.extend(payments(&books, &filings, debts_from, from, to, today)?);
    out.sort_by(|a, b| {
        a.due
            .cmp(&b.due)
            .then((a.kind == LineKind::Pay).cmp(&(b.kind == LineKind::Pay)))
            .then(a.period.last_day().cmp(&b.period.last_day()))
            .then(a.form.cmp(&b.form))
            .then(a.title.cmp(&b.title))
    });
    Ok(out)
}

/// A tax obligation: the filing of the form for its period and its last payment day.
struct Obligation<'f> {
    filing: &'f Filing,
    due: NaiveDate,
    accrued: Amount,
}

/// The payment lines of the taxes the forms of `filings` declare.
fn payments(
    books: &Books<'_>,
    filings: &[Filing],
    debts_from: NaiveDate,
    from: NaiveDate,
    to: NaiveDate,
    today: NaiveDate,
) -> Result<Vec<CalendarLine>> {
    let ctx = books.ctx;
    // The taxes, each with the forms that declare it (two versions of one report, J0500110 and
    // J0500111, declare the same taxes for their periods).
    let mut taxes: Vec<engine::accounting::catalogs::Predefined<Tax>> = Vec::new();
    for f in filings {
        for pay in &f.form.package.payments {
            if !taxes.iter().any(|t| t.code() == pay.tax.code()) {
                taxes.push(pay.tax);
            }
        }
    }
    let mut out = Vec::new();
    for tax in taxes {
        let Some(item) = tax_item(ctx, tax)? else {
            continue;
        };
        let mut series: Vec<(&Filing, &TaxPayment)> = filings
            .iter()
            .filter_map(|f| {
                f.form
                    .package
                    .payments
                    .iter()
                    .find(|p| p.tax.code() == tax.code())
                    .map(|p| (f, p))
            })
            .collect();
        series.sort_by_key(|(f, _)| f.period.last_day());
        let (Some((first, first_pay)), Some((last, _))) = (series.first(), series.last()) else {
            continue;
        };
        let first_start = first.period.first_day();
        let last = last.period.last_day();
        // Turnovers are read from the start of the books (the opening balances are dated the day
        // before it); for a database without an accounting start, they are read from the first
        // period of the series.
        let since = match engine::closing::accounting_start(ctx, &books.org)? {
            Some(start) => kernel::dates::add_days(start, -1).min(first_start),
            None => first_start,
        };
        let (accrued_by_month, mut paid) = tax_turnovers(
            ctx,
            &books.org,
            &item.account,
            &item.id,
            since,
            to.max(last),
        )?;
        // What was accrued before the first period of the series (the opening balance, the periods
        // of a form not registered) is owed first: the payments cover it before any line.
        let mut carry = Amount::ZERO;
        let before: Amount = accrued_by_month.range(..first_start).map(|(_, a)| *a).sum();
        let mut owed_before = declared(first_pay, before);
        if owed_before.is_negative() {
            carry = owed_before;
            owed_before = Amount::ZERO;
        }
        let take = paid.min_of(owed_before).max_of(Amount::ZERO);
        paid -= take;
        // Obligations of the series: each period runs from the end of the previous one (a
        // cumulative return pays for the quarter, a monthly one for the month); a negative net (a
        // tax credit above the liabilities) carries into the next period.
        let mut obligations: Vec<Obligation<'_>> = Vec::new();
        let mut span_from = first_start;
        for (f, pay) in &series {
            let end = f.period.last_day();
            let books_net: Amount = accrued_by_month
                .range(span_from..=end)
                .map(|(_, a)| *a)
                .sum::<Amount>();
            // The sum the return declares and the payer pays: made of its rounded lines when the
            // form tells it (VAT, [`TaxPayment::declared`]; a period not ended yet has no return),
            // else the accrual in whole hryvnias (the profit tax, [`declared`]); the carried
            // negative is of the return already.
            let by_return = if end < today && !books_net.is_zero() {
                f.form
                    .package
                    .declared_net(ctx, &books.org, &f.period, pay, books_net)?
            } else {
                None
            };
            let net = by_return.unwrap_or_else(|| declared(pay, books_net)) + carry;
            let accrued = net.max_of(Amount::ZERO);
            carry = net.min_of(Amount::ZERO);
            span_from = kernel::dates::next_day(end);
            obligations.push(Obligation {
                filing: f,
                due: books.pay_due(f, pay)?,
                accrued,
            });
        }
        obligations.sort_by_key(|o| o.due);
        for o in &obligations {
            let take = paid.min_of(o.accrued).max_of(Amount::ZERO);
            paid -= take;
            let balance = o.accrued - take;
            let state = if o.accrued.is_zero() {
                if o.due < today {
                    // Nothing accrued, nothing to be late with.
                    continue;
                }
                LineState::Expected
            } else if !balance.is_positive() {
                LineState::Paid
            } else if o.due < today {
                LineState::Overdue
            } else {
                LineState::Expected
            };
            let in_window = (from..=to).contains(&o.due);
            let old_debt = state == LineState::Overdue && o.due >= debts_from && o.due < from;
            if !in_window && !old_debt {
                continue;
            }
            let f = o.filing;
            out.push(CalendarLine {
                kind: LineKind::Pay,
                form: f.form.package.code.clone(),
                title: item.name.clone(),
                period: f.period,
                period_label: f.period.label(),
                due: o.due,
                state,
                state_label: state.label().to_string(),
                note: None,
                filing: None,
                switchable: false,
                tax: Some(item.code.to_string()),
                accrued: Some(o.accrued),
                paid: Some(take),
                balance: Some(balance),
            });
        }
    }
    Ok(out)
}

/// What identifies a deadline among the calendar lines (`Deadline::key`): the report or the tax of
/// one period.
#[derive(Serialize)]
struct DeadlineKey<'a> {
    form: &'a str,
    period: String,
    tax: Option<&'a str>,
}

/// The facts about a line that the panel shows next to it (`Deadline::details`).
#[derive(Serialize)]
struct DeadlineDetails<'a> {
    form: &'a str,
    state: LineState,
    accrued: Option<Amount>,
    paid: Option<Amount>,
    balance: Option<Amount>,
}

/// A plain struct as JSON.
fn to_value<T: Serialize>(v: &T) -> Result<serde_json::Value> {
    serde_json::to_value(v).map_err(|e| Error::internal(format!("рядок календаря звітності: {e}")))
}

/// A line's deadline for the «Потребує уваги» panel: none for what is done (filed, paid, not filed
/// by the organization) and for a tax with nothing to pay.
pub fn deadline_of(l: &CalendarLine) -> Result<Option<Deadline>> {
    if l.state.done() {
        return Ok(None);
    }
    // A tax with nothing accrued for its period means nothing to pay (п. 57.1 ПКУ: the amount on
    // the return is paid): the calendar shows it, but the panel gives no reminder.
    if l.kind == LineKind::Pay && !l.balance.is_some_and(|b| b.is_positive()) {
        return Ok(None);
    }
    let (action, code, what) = match l.kind {
        LineKind::File => (
            DeadlineAction::File,
            "report",
            format!("{} за {} — {}", l.title, l.period_label, l.state_label),
        ),
        LineKind::Pay => (
            DeadlineAction::Pay,
            "payment",
            format!("Сплатити {} за {}", l.title, l.period_label),
        ),
    };
    let mut d = Deadline::new(code, action, what, l.due)
        .key(to_value(&DeadlineKey {
            form: &l.form,
            period: l.period.to_string(),
            tax: l.tax.as_deref(),
        })?)
        .details(to_value(&DeadlineDetails {
            form: &l.form,
            state: l.state,
            accrued: l.accrued,
            paid: l.paid,
            balance: l.balance,
        })?)
        .requires_code(crate::access::perm(&l.form, crate::access::VIEW));
    d = d.period(l.period.to_string());
    if let Some(note) = &l.note {
        d = d.why(note.clone());
    }
    if let Some(b) = l.balance
        && b.is_positive()
    {
        d = d.amount(b);
    }
    if l.state == LineState::Overdue {
        d = d.overdue();
    }
    Ok(Some(d))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn the_horizon_is_the_current_and_the_next_month() {
        assert_eq!(horizon(d("2026-12-04")), (d("2026-12-01"), d("2027-01-31")));
        assert_eq!(horizon(d("2026-01-31")), (d("2026-01-01"), d("2026-02-28")));
    }

    fn line(kind: LineKind, state: LineState) -> CalendarLine {
        CalendarLine {
            kind,
            form: "S0301016".into(),
            title: "№ 1-ПВ (місячна) «Звіт із праці»".into(),
            period: ReportPeriod::parse("2026-11").unwrap(),
            period_label: "листопад 2026".into(),
            due: d("2026-12-07"),
            state,
            state_label: state.label().into(),
            note: None,
            filing: None,
            switchable: false,
            tax: None,
            accrued: None,
            paid: None,
            balance: None,
        }
    }

    /// `review_sources_complete`: the deadline holds everything the line says; a filed report and a
    /// paid tax give no deadline.
    #[test]
    fn every_field_of_a_line_is_in_the_deadline() {
        let d1 = deadline_of(&line(LineKind::File, LineState::NotExported))
            .unwrap()
            .unwrap();
        let v = serde_json::to_value(&d1).unwrap().to_string();
        for needle in [
            "S0301016",
            "2026-11",
            "2026-12-07",
            "1-ПВ",
            "не вивантажено",
            "FILE",
        ] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        assert!(
            deadline_of(&line(LineKind::File, LineState::Filed))
                .unwrap()
                .is_none()
        );
        assert!(
            deadline_of(&line(LineKind::Pay, LineState::Paid))
                .unwrap()
                .is_none()
        );
        // Nothing accrued for the period: in the calendar, not on the panel (п. 57.1 ПКУ).
        let mut nothing = line(LineKind::Pay, LineState::Expected);
        nothing.balance = Some(Amount::ZERO);
        assert!(deadline_of(&nothing).unwrap().is_none());
        let mut pay = line(LineKind::Pay, LineState::Overdue);
        pay.tax = Some("vat".into());
        pay.title = "ПДВ".into();
        pay.accrued = Some(Amount::from_int(1_000));
        pay.paid = Some(Amount::from_int(400));
        pay.balance = Some(Amount::from_int(600));
        let d2 = deadline_of(&pay).unwrap().unwrap();
        let v = serde_json::to_value(&d2).unwrap().to_string();
        for needle in ["vat", "600", "400", "1000", "PAY", "OVERDUE"] {
            assert!(v.contains(needle), "«{needle}» is lost: {v}");
        }
        assert_ne!(
            serde_json::to_value(&d1).unwrap()["key"],
            serde_json::to_value(&d2).unwrap()["key"]
        );
    }

    #[test]
    fn a_debit_from_the_money_is_a_payment() {
        assert!(is_money("311"));
        assert!(is_money("301"));
        assert!(!is_money("644"));
        assert!(!is_money("661"));
        assert!(!is_money("00"));
    }

    /// The VAT of the demo «Приклад Софт» (dg-fix1): 23 422,40 → 23 422, 23 443,52 → 23 444, half
    /// away from zero both ways; the payroll return keeps the kopecks.
    #[test]
    fn a_return_in_whole_hryvnias_declares_the_rounded_accrual() {
        let a = |s: &str| Amount::new(s.parse().unwrap());
        let whole = TaxPayment {
            tax: Tax::VAT,
            term: PayTerm::AfterFiling,
            whole_hryvnias: true,
            declared: None,
        };
        let kopecks = TaxPayment {
            whole_hryvnias: false,
            ..whole
        };
        assert_eq!(declared(&whole, a("23422.40")), a("23422"));
        assert_eq!(declared(&whole, a("23443.52")), a("23444"));
        assert_eq!(declared(&whole, a("0.50")), a("1"));
        assert_eq!(declared(&whole, a("-0.50")), a("-1"));
        assert_eq!(declared(&kopecks, a("180.45")), a("180.45"));
    }
}
