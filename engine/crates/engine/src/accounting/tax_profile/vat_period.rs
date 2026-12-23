//! The VAT reporting period of an organization: a calendar month (п. 202.1 ПКУ) or, for a ФОП
//! registered as a VAT payer, from 01.01.2027, a calendar quarter of its choice (п. 202.3 ПКУ, ред.
//! Закону № 5064-IX). The period is a dated attribute of the «Податковий статус» of the core
//! (`vatPeriod`), and this module is its only reader: the return, its deadlines and the
//! reconciliation with 641 take the period of a date from [`vat_return_period_on`] and
//! [`vat_return_periods`], never a month they choose themselves.
//!
//! Compiler guarantee: [`VatPeriod::Quarter`] carries a [`FopQuarter`] that only [`VatPeriod::of`]
//! builds, and only from [`OrgTax::Fop`], so a quarter for a legal entity cannot be constructed.
//!
//! п. 202.3 ПКУ (Закон № 5064-IX, з 01.01.2027), дослівно: «Фізична особа – підприємець,
//! зареєстрована як платник податку, має право обрати квартальний звітний (податковий) період
//! шляхом подання заяви про обрання звітного (податкового) періоду. Для фізичної особи –
//! підприємця, яка бажає обрати квартальний звітний (податковий) період і протягом 15 календарних
//! днів з дня реєстрації платником податку подала відповідну заяву, першим звітним (податковим)
//! періодом є період, який розпочинається від дня такої реєстрації та закінчується останнім днем
//! першого повного календарного кварталу. Зміна звітного (податкового) періоду здійснюється шляхом
//! подання заяви про обрання звітного (податкового) періоду. Така заява подається за 15 календарних
//! днів до початку календарного кварталу, з якого планується обрання звітного (податкового)
//! періоду, та може бути подана не частіше одного разу протягом року. Для фізичної особи –
//! підприємця, яка обрала квартальний звітний (податковий) період і реєстрація якої платником
//! податку анулюється в інший день, ніж останній день календарного кварталу, останнім звітним
//! (податковим) періодом є період, який розпочинається з першого дня такого кварталу та
//! закінчується днем такого анулювання.»

use chrono::{Datelike, NaiveDate};
use kernel::{Id, Timeline};

use super::rules::{FopTax, OrgTax};
use super::status_doc::{
    StatusReason, StatusVersion, TaxStatusHeader, VatPeriodChoice, timeline, timeline_excluding,
};
use crate::accounting::catalogs::OrgKind;
use crate::accounting::norms::calendar::{
    FilingDeadlines, FilingPeriod, NormCalendar, PaymentCount,
};
use crate::accounting::norms::keys::{VAT_FOP_QUARTER_PERIOD, VAT_PERIOD_APPLICATION_DAYS};
use crate::error::{Error, FieldError, Result};

/// The proof that a quarterly VAT period belongs to a ФОП (п. 202.3 ПКУ): no public constructor,
/// only [`VatPeriod::of`] makes it from [`OrgTax::Fop`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FopQuarter(());

/// The VAT reporting period in force (п. 202.1, 202.3 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatPeriod {
    /// A calendar month (п. 202.1 ПКУ).
    Month,
    /// A calendar quarter, the choice of a ФОП (п. 202.3 ПКУ).
    Quarter(FopQuarter),
}

/// The kind of a VAT return period, a value for its readers (the XML, the deadlines).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum VatPeriodKind {
    Month,
    Quarter,
}

impl VatPeriod {
    /// The period for the profile `tax` with the choice of the document. `None` if not a VAT payer
    /// (the period is not asked for). A quarter for a legal entity is rejected (п. 202.1 ПКУ: a
    /// month; п. 202.3 gives the choice to a ФОП only). A blank choice means the month.
    pub fn of(tax: OrgTax, choice: Option<VatPeriodChoice>) -> Result<Option<Self>, &'static str> {
        if !tax.vat_payer() {
            return Ok(None);
        }
        // saturate: a status written before the period was asked for gets the month of п. 202.1
        // (the field's default)
        match (tax, choice.unwrap_or(VatPeriodChoice::Month)) {
            (_, VatPeriodChoice::Month) => Ok(Some(VatPeriod::Month)),
            (
                OrgTax::Fop(FopTax::General { .. } | FopTax::Single3 { .. }),
                VatPeriodChoice::Quarter,
            ) => Ok(Some(VatPeriod::Quarter(FopQuarter(())))),
            (OrgTax::Fop(FopTax::Single1 | FopTax::Single2), VatPeriodChoice::Quarter) => {
                // Not a VAT payer (`vat_payer()` above): the profile rules make this unreachable.
                Err(NOT_A_PAYER)
            }
            (OrgTax::Legal(_), VatPeriodChoice::Quarter) => Err(LEGAL_QUARTER),
        }
    }

    pub fn kind(self) -> VatPeriodKind {
        match self {
            VatPeriod::Month => VatPeriodKind::Month,
            VatPeriod::Quarter(_) => VatPeriodKind::Quarter,
        }
    }
}

const LEGAL_QUARTER: &str = "Квартальний звітний період з ПДВ може обрати лише фізична особа — підприємець (п. 202.3 ПКУ); для юридичної особи звітний період — календарний місяць (п. 202.1 ПКУ)";
const NOT_A_PAYER: &str =
    "Звітний період з ПДВ обирає платник ПДВ: платники єдиного податку груп 1–2 ним не є";

/// A VAT return period: the dates of one return (п. 202.1, 202.3 ПКУ) and its kind. It proves that
/// it came from this module: its fields are private and only the readers here build it
/// ([`vat_return_period_on`], [`vat_return_period_holding`], [`vat_return_period_of_month`],
/// [`vat_return_periods`]), so a consumer cannot make its own period (one reader).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct VatReturnPeriod {
    from: NaiveDate,
    to: NaiveDate,
    kind: VatPeriodKind,
}

impl VatReturnPeriod {
    /// The calendar month of `date` as a period of a month (for a monthly payer, or a month of an
    /// organization that is not a VAT payer, for the figures it asks for).
    fn month_of(date: NaiveDate) -> Self {
        VatReturnPeriod {
            from: month_start(date),
            to: month_end(date),
            kind: VatPeriodKind::Month,
        }
    }

    /// The calendar month of `period`, for the tests of the consumers (a test stub: the code reads
    /// periods from the readers only).
    #[cfg(any(test, feature = "test-stubs"))]
    pub fn month_for_test(period: kernel::Period) -> Self {
        Self::month_of(period.first_day())
    }

    /// The first day (the registration day for the first period of a new payer).
    pub fn from(&self) -> NaiveDate {
        self.from
    }

    /// The last day (the annulment day for the last period).
    pub fn to(&self) -> NaiveDate {
        self.to
    }

    pub fn kind(&self) -> VatPeriodKind {
        self.kind
    }

    /// The base period of the filing deadline (пп. 49.18.1, 49.18.2 ПКУ): a quarter is filed within
    /// 40 calendar days. п. 203.1 ПКУ (20 days) is about the month, and Закон № 5064-IX did not
    /// change it.
    pub fn filing(&self) -> FilingPeriod {
        match self.kind {
            VatPeriodKind::Month => FilingPeriod::Month,
            VatPeriodKind::Quarter => FilingPeriod::Quarter,
        }
    }

    /// The day the deadlines count from: the last calendar day of the month or of the quarter that
    /// holds the end of the period (пп. 49.18.1, 49.18.2 ПКУ: «за останнім календарним днем
    /// звітного (податкового) місяця / кварталу»). For the last period of a payer whose
    /// registration is annulled within the quarter (абз. 4 п. 202.3), it is the end of the quarter,
    /// not the day of the annulment, following the way Порядок № 21 розд. II п. 1 counts the last
    /// monthly period (unverified for a quarter: the Порядок has not been changed yet).
    pub fn deadline_base(&self) -> NaiveDate {
        match self.kind {
            VatPeriodKind::Month => month_end(self.to),
            VatPeriodKind::Quarter => quarter_end(self.to),
        }
    }

    /// The month by which the return is asked for and filed: the last month of its month or quarter
    /// ([`Self::deadline_base`]). It is `PERIOD_MONTH` of the file (наказ № 729: «останній місяць у
    /// звітному періоді … для І, ІІ, ІІІ, ІV кварталів — 3, 6, 9, 12»).
    pub fn key_month(&self) -> kernel::Period {
        kernel::Period::of(self.deadline_base())
    }

    /// The month of [`Self::key_month`] (1–12).
    pub fn end_month(&self) -> u32 {
        self.deadline_base().month()
    }

    /// The calendar quarter of [`Self::key_month`] (1–4).
    pub fn end_quarter(&self) -> u32 {
        (self.deadline_base().month() - 1) / 3 + 1
    }

    /// The filing and payment deadlines (пп. 49.18.1, 49.18.2, п. 49.20, 57.1, 203.2 ПКУ) from
    /// [`Self::deadline_base`].
    pub fn deadlines(&self, cal: &NormCalendar, count: PaymentCount) -> Result<FilingDeadlines> {
        cal.declaration_deadlines(self.filing(), self.deadline_base(), count)
    }

    /// The last day of filing, moved if it falls on a day off (п. 49.20 ПКУ): the only rule for the
    /// deadline of the VAT return.
    pub fn filing_deadline(&self, cal: &NormCalendar) -> Result<NaiveDate> {
        Ok(cal.next_working_day(cal.filing_deadline(self.filing(), self.deadline_base())?))
    }

    /// «I квартал 2027 р.», «березень 2027 р.»: the period in a payment purpose (наказ Мінфіну
    /// № 148, «Додаткова інформація запису»).
    pub fn short_label(&self) -> String {
        let base_day = self.deadline_base();
        match self.kind {
            VatPeriodKind::Month => format!(
                "{} {} р.",
                kernel::Month::of(base_day).label_ua(),
                base_day.year()
            ),
            VatPeriodKind::Quarter => format!(
                "{} квартал {} р.",
                roman(self.end_quarter()),
                base_day.year()
            ),
        }
    }

    /// «I квартал 2027 року», «березень 2027 року», a first or a last period with its dates.
    pub fn label(&self) -> String {
        let base_day = self.deadline_base();
        let base = match self.kind {
            VatPeriodKind::Month => format!(
                "{} {} року",
                kernel::Month::of(base_day).label_ua(),
                base_day.year()
            ),
            VatPeriodKind::Quarter => {
                format!(
                    "{} квартал {} року",
                    roman(self.end_quarter()),
                    base_day.year()
                )
            }
        };
        let start = match self.kind {
            VatPeriodKind::Month => month_start(base_day),
            VatPeriodKind::Quarter => quarter_start(base_day),
        };
        if self.from == start && self.to == base_day {
            base
        } else {
            format!(
                "{base} ({} – {})",
                self.from.format("%d.%m.%Y"),
                self.to.format("%d.%m.%Y")
            )
        }
    }
}

fn roman(q: u32) -> &'static str {
    match q {
        1 => "I",
        2 => "II",
        3 => "III",
        _ => "IV",
    }
}

/// The first day of the calendar quarter of `d`.
pub fn quarter_start(d: NaiveDate) -> NaiveDate {
    kernel::TaxPeriod::quarter_of(kernel::Period::of(d)).first_day()
}

/// The last day of the calendar quarter of `d`.
pub fn quarter_end(d: NaiveDate) -> NaiveDate {
    kernel::TaxPeriod::quarter_of(kernel::Period::of(d)).last_day()
}

fn month_start(d: NaiveDate) -> NaiveDate {
    kernel::Period::of(d).first_day()
}

fn month_end(d: NaiveDate) -> NaiveDate {
    kernel::Period::of(d).last_day()
}

/// Whether `d` is the first day of a calendar quarter.
pub fn is_quarter_start(d: NaiveDate) -> bool {
    quarter_start(d) == d
}

/// The VAT period of a status version (`None` if not a VAT payer).
pub fn period_of(v: &StatusVersion) -> Option<VatPeriod> {
    v.vat_period
}

/// The VAT return period of `org` that holds `date`; `None` if not a VAT payer on `date` (or there
/// is no status). A month is the calendar month of `date`. A quarter is the calendar quarter with
/// the rules of п. 202.3 ПКУ: the first period of a payer that chose the quarter on the
/// registration runs from the day of the registration to the end of the first full calendar
/// quarter; the last period ends on the day the payer stops being a payer (the annulment).
pub fn vat_return_period_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<Option<VatReturnPeriod>> {
    let t = timeline(ctx, org)?;
    Ok(on_in(&t, date))
}

/// [`vat_return_period_on`] over a timeline read once.
fn on_in(t: &Timeline<StatusVersion>, date: NaiveDate) -> Option<VatReturnPeriod> {
    period_in(t, super::status_doc::registered_in(t, date), date)
}

/// [`vat_return_period_holding`] over a timeline read once.
fn holding_in(t: &Timeline<StatusVersion>, date: NaiveDate) -> VatReturnPeriod {
    on_in(t, date).unwrap_or_else(|| VatReturnPeriod::month_of(date))
}

/// [`vat_return_period_on`] over a timeline read once (`registered` is the date of the registration
/// as a VAT payer in force on `date`).
fn period_in(
    t: &Timeline<StatusVersion>,
    registered: Option<NaiveDate>,
    date: NaiveDate,
) -> Option<VatReturnPeriod> {
    let on = t.on(date)?;
    if !on.value().covers(date) {
        return None;
    }
    let period = on.value().vat_period?;
    match period {
        VatPeriod::Month => Some(VatReturnPeriod::month_of(date)),
        VatPeriod::Quarter(_) => {
            let mut from = quarter_start(date);
            let mut to = quarter_end(date);
            // The first period of a payer registered not on the first day of a quarter that chose
            // the quarter on the registration (абз. 2 п. 202.3).
            if let Some(r) = registered
                && !is_quarter_start(r)
                && t.on(r)
                    .is_some_and(|v| matches!(v.value().vat_period, Some(VatPeriod::Quarter(_))))
            {
                let first_end = quarter_end(kernel::dates::add_days(quarter_end(r), 1));
                if date >= r && date <= first_end {
                    from = r;
                    to = first_end;
                }
            }
            // The last period: the payer status ends within it (абз. 4 п. 202.3: «закінчується днем
            // такого анулювання»).
            if let Some(end) = payer_until(t, date)
                && end < to
            {
                to = end;
            }
            Some(VatReturnPeriod {
                from,
                to,
                kind: VatPeriodKind::Quarter,
            })
        }
    }
}

/// The day the VAT payer status in force on `date` stops: the date of the first later version that
/// is not a payer's, or the termination of the version. `None` if it continues.
fn payer_until(t: &Timeline<StatusVersion>, date: NaiveDate) -> Option<NaiveDate> {
    let on = t.on(date)?;
    let termination = on.value().termination_date;
    let next_not_payer = t
        .versions()
        .filter(|(from, _)| *from > date)
        .find(|(_, v)| v.vat_period.is_none())
        .map(|(from, _)| from);
    match (termination, next_not_payer) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

/// The VAT return periods of `org` that touch `[from, to]`, in order (a declaration for each).
pub fn vat_return_periods(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<VatReturnPeriod>> {
    let t = timeline(ctx, org)?;
    Ok(periods_in(&t, from, to))
}

/// [`vat_return_periods`] over a timeline read once.
fn periods_in(t: &Timeline<StatusVersion>, from: NaiveDate, to: NaiveDate) -> Vec<VatReturnPeriod> {
    let mut out: Vec<VatReturnPeriod> = Vec::new();
    let mut d = from;
    while d <= to {
        match on_in(t, d) {
            Some(p) => {
                if out.last() != Some(&p) {
                    out.push(p);
                }
                d = match p.to.succ_opt() {
                    Some(n) => n,
                    None => break,
                };
            }
            None => {
                // The next version, or the end.
                match t.versions().map(|(f, _)| f).find(|f| *f > d) {
                    Some(next) => d = next,
                    None => break,
                }
            }
        }
    }
    out
}

/// The VAT return period of `org` that is requested by the month `year`-`month`, if any: the period
/// whose [`VatReturnPeriod::key_month`] it is (a month within a payer's quarter has no separate
/// return; the last period, ended by the annulment, is requested by the last month of its quarter).
pub fn vat_return_period_ending_in(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    year: i32,
    month: u32,
) -> Result<Option<VatReturnPeriod>> {
    let first = NaiveDate::from_ymd_opt(year, month, 1)
        .ok_or_else(|| Error::validation(format!("Немає місяця {month}.{year}")))?;
    Ok(ending_in(&timeline(ctx, org)?, first))
}

/// [`vat_return_period_ending_in`] for the month of `first`, over a timeline read once.
fn ending_in(t: &Timeline<StatusVersion>, first: NaiveDate) -> Option<VatReturnPeriod> {
    let key = kernel::Period::of(first);
    // The periods that the month may request: those from the start of its quarter, and the first
    // period of a new payer, which starts in the quarter before.
    let since = quarter_start(kernel::dates::add_days(quarter_start(first), -1));
    periods_in(t, since, month_end(first))
        .into_iter()
        .rfind(|p| p.key_month() == key)
}

/// What a month means for the VAT return of an organization: the key month of a return period, or a
/// month inside a payer's period whose return is requested by another month. The set is closed: a
/// consumer matches all of it, and a rejection from the reader is an error, never a month to skip.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReturnOfMonth {
    /// This return is requested by the month (for a monthly payer or an organization that is not a
    /// VAT payer, its calendar month; for a ФОП, the last month of a quarter).
    Return(VatReturnPeriod),
    /// The month is inside this payer period and has no separate return (a month within a quarter
    /// of a ФОП, п. 202.3 ПКУ).
    InsideOf(VatReturnPeriod),
}

/// What the month `period` is for the VAT return of `org` ([`ReturnOfMonth`]).
pub fn vat_return_of_month(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    period: kernel::Period,
) -> Result<ReturnOfMonth> {
    let t = timeline(ctx, org)?;
    let first = period.first_day();
    if let Some(p) = ending_in(&t, first) {
        return Ok(ReturnOfMonth::Return(p));
    }
    if let Some(p) = periods_in(&t, first, period.last_day())
        .into_iter()
        .find(|p| p.key_month() > period)
    {
        return Ok(ReturnOfMonth::InsideOf(p));
    }
    Ok(ReturnOfMonth::Return(VatReturnPeriod::month_of(first)))
}

/// The VAT return period requested by the month `period` (the key of a return, its file and its
/// journal), by [`vat_return_of_month`]. A month inside a payer's period is rejected, naming the
/// period to take.
pub fn vat_return_period_of_month(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    period: kernel::Period,
) -> Result<VatReturnPeriod> {
    match vat_return_of_month(ctx, org, period)? {
        ReturnOfMonth::Return(p) => Ok(p),
        ReturnOfMonth::InsideOf(p) => Err(Error::business(format!(
            "Звітний період з ПДВ — квартал (п. 202.3 ПКУ): за {} окремої декларації немає, події місяця входять до декларації за {} — оберіть {}",
            period.label_ua(),
            p.label(),
            p.key_month().label_ua()
        ))),
    }
}

/// The VAT return period that holds `date`: the payer's period ([`vat_return_period_on`]), else the
/// calendar month of `date` (for an organization that is not a VAT payer on the date or has no
/// «Податковий статус» history). This is the period read by a term counted from «the declaration
/// for the reporting period» (п. 201.10, 200¹.3 ПКУ).
pub fn vat_return_period_holding(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<VatReturnPeriod> {
    Ok(holding_in(&timeline(ctx, org)?, date))
}

/// The VAT return period that a VAT payment on `date` is for: the last period that ended before
/// `date` (a month, or the quarter of a ФОП, п. 202.3 ПКУ). It is the period of the payment
/// purpose.
pub fn vat_return_period_paid_on(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    date: NaiveDate,
) -> Result<VatReturnPeriod> {
    let t = timeline(ctx, org)?;
    let holding = holding_in(&t, date);
    Ok(holding_in(&t, kernel::dates::add_days(holding.from, -1)))
}

/// The last VAT return period whose return is due by `date` (its filing deadline,
/// [`VatReturnPeriod::filing_deadline`], is not later than `date`): the period before the one that
/// holds `date`, or the one before that. These are the returns «зазначені платником у поданих
/// податкових деклараціях» (п. 200¹.3 ПКУ) by `date`.
pub fn last_declared_period(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    cal: &NormCalendar,
    date: NaiveDate,
) -> Result<VatReturnPeriod> {
    let t = timeline(ctx, org)?;
    let mut p = holding_in(&t, date);
    // A return is due at most a quarter and 40 days after it: a few steps back reach it.
    for _ in 0..4 {
        p = holding_in(&t, kernel::dates::add_days(p.from, -1));
        if p.filing_deadline(cal)? <= date {
            return Ok(p);
        }
    }
    Ok(p)
}

/// Checks the VAT period of a status document (п. 202.3 ПКУ) by its difference from the status in
/// force before it (StatusDiff), not by the reason. Only a ФОП — платник ПДВ may choose a quarter,
/// and only from the date the norm opens it; a change takes effect from the first day of a quarter
/// on an application 15 calendar days before it; a new payer applies within 15 days of the
/// registration; and an application may be filed no more than once a year.
pub fn check_header(
    ctx: &dyn crate::posting::BoundedReads,
    org: &Id,
    doc: crate::typed::Ref<crate::accounting::tax_profile::status_doc::TaxStatus>,
    kind: OrgKind,
    date: NaiveDate,
    h: &<TaxStatusHeader as crate::typed::FieldSet>::Draft,
    e: &mut Vec<FieldError>,
) -> Result<()> {
    let doc = &doc.id();
    let f = TaxStatusHeader::F;
    // saturate: a field of the draft that is not filled in yet takes the document's default
    if !h.vat_payer.unwrap_or(false) {
        return Ok(());
    }
    // saturate: a field of the draft that is not filled in yet takes the document's default
    let choice = h.vat_period.unwrap_or(VatPeriodChoice::Month);
    if choice == VatPeriodChoice::Quarter {
        if kind == OrgKind::Legal {
            e.push(FieldError::new(f.vat_period.name(), LEGAL_QUARTER));
            return Ok(());
        }
        if !VAT_FOP_QUARTER_PERIOD.in_force(ctx, date)? {
            e.push(FieldError::new(
                f.vat_period.name(),
                "Квартальний звітний період з ПДВ ФОП може обрати з 01.01.2027 (п. 202.3 ПКУ в ред. Закону № 5064-IX); до того звітний період — календарний місяць (п. 202.1 ПКУ)",
            ));
            return Ok(());
        }
    }
    let others = timeline_excluding(ctx, org, Some(crate::typed::Ref::new(*doc)))?;
    let previous = others
        .versions()
        .take_while(|(from, _)| *from <= date)
        .last()
        .map(|(_, v)| v.vat_period.map(VatPeriod::kind));
    let wanted = match choice {
        VatPeriodChoice::Month => VatPeriodKind::Month,
        VatPeriodChoice::Quarter => VatPeriodKind::Quarter,
    };
    let applied = h.vat_period_applied_on;
    // «за 15 календарних днів до початку кварталу» / «протягом 15 календарних днів з дня
    // реєстрації»: the norm on the date of the document, read only when an application is checked
    // (a change of the period or a quarter of a new payer), never before the norm is in force.
    let window = || {
        VAT_PERIOD_APPLICATION_DAYS
            .on(ctx, date)
            .map(|d| d.map(|d| d.get()))
    };
    // Тимчасово: the application of п. 202.3 ПКУ is filed once the norm is in force (з 01.01.2027,
    // розд. II п. 1 Закону № 5064-IX; перехідного правила немає). A quarter that starts with this
    // document (a change to the quarter, or the status before the accounting) is not accepted if
    // its day of the application (the start of the quarter less the days of the norm) is before
    // that; the error names the earliest quarter. An application dated before the norm is not
    // accepted either. A quarter carried over from the status in force is not an application.
    let carried = matches!(previous, Some(Some(VatPeriodKind::Quarter)));
    if wanted == VatPeriodKind::Quarter && !carried {
        let starts_quarter = match previous {
            Some(Some(_)) | None => !matches!(
                h.reason,
                Some(StatusReason::VatRegistration | StatusReason::Registration)
            ),
            Some(None) => false,
        };
        if starts_quarter && let Some(w) = window()? {
            let start = quarter_start(date);
            if !VAT_FOP_QUARTER_PERIOD.in_force(ctx, kernel::dates::add_days(start, -w))? {
                // The first quarter whose day of the application the norm covers.
                let mut earliest = start;
                for _ in 0..8 {
                    earliest = kernel::dates::add_days(quarter_end(earliest), 1);
                    if VAT_FOP_QUARTER_PERIOD
                        .in_force(ctx, kernel::dates::add_days(earliest, -w))?
                    {
                        break;
                    }
                }
                e.push(FieldError::new(
                    f.vat_period.name(),
                    format!(
                        "Квартальний звітний період з {} не обирається: заяву подають за {w} календарних днів до початку кварталу, а п. 202.3 ПКУ діє з 01.01.2027 і перехідного правила не має — найраніше з {} (тимчасове рішення, правило уточнюється)",
                        start.format("%d.%m.%Y"),
                        earliest.format("%d.%m.%Y")
                    ),
                ));
                return Ok(());
            }
        }
        if let Some(a) = applied
            && !VAT_FOP_QUARTER_PERIOD.in_force(ctx, a)?
        {
            e.push(FieldError::new(
                f.vat_period_applied_on.name(),
                format!(
                    "Заяву від {} подано до набрання чинності п. 202.3 ПКУ (з 01.01.2027): за нормою, що ще не діяла, квартальний період не обирається — звітний період лишається місяць, квартал — за заявою, поданою з 01.01.2027 (тимчасове рішення, правило уточнюється)",
                    a.format("%d.%m.%Y")
                ),
            ));
            return Ok(());
        }
    }
    let application = match previous {
        // A payer before: a change of the period is a change (абз. 3 п. 202.3).
        Some(Some(before)) if before != wanted => {
            if !is_quarter_start(date) {
                let next = kernel::dates::add_days(quarter_end(date), 1);
                e.push(FieldError::new(
                    "date",
                    format!(
                        "Звітний період з ПДВ змінюється з першого числа календарного кварталу (п. 202.3 ПКУ): найближче — {}",
                        next.format("%d.%m.%Y")
                    ),
                ));
            }
            match applied {
                None => e.push(FieldError::new(
                    f.vat_period_applied_on.name(),
                    "Вкажіть дату заяви про обрання звітного періоду з ПДВ: зміну періоду робить заява (п. 202.3 ПКУ)",
                )),
                Some(a) => {
                    // «за 15 календарних днів до початку календарного кварталу»: the application is
                    // filed not later than the quarter start less the days of the norm (unverified:
                    // чи останній день — 16-те чи 17-те число місяця перед кварталом; узято м'якше
                    // прочитання).
                    if let Some(w) = window()? {
                        let start = quarter_start(date);
                        let latest = kernel::dates::add_days(start, -w);
                        if a > latest {
                            e.push(FieldError::new(
                                f.vat_period_applied_on.name(),
                                format!(
                                    "Заяву про обрання звітного періоду з ПДВ подають за {w} календарних днів до початку кварталу (п. 202.3 ПКУ): для зміни з {} — не пізніше {}",
                                    start.format("%d.%m.%Y"),
                                    latest.format("%d.%m.%Y")
                                ),
                            ));
                        }
                    }
                }
            }
            applied
        }
        Some(Some(_)) => None,
        // A new payer (not a payer before, or the first status is the registration): the quarter
        // from the registration on an application within 15 days (абз. 2 п. 202.3).
        Some(None) | None
            if wanted == VatPeriodKind::Quarter
                && (previous.is_some()
                    || matches!(
                        h.reason,
                        Some(StatusReason::VatRegistration | StatusReason::Registration)
                    )) =>
        {
            // saturate: with the field blank, the registration date of the status is its own date
            let registered = h.vat_registered_on.unwrap_or(date);
            if let Some(w) = window()? {
                let latest = kernel::dates::add_days(registered, w);
                let late = format!(
                    "протягом {w} календарних днів з дня реєстрації, не пізніше {} (п. 202.3 ПКУ); пізніше — звітний період місяць, а квартал — з наступного кварталу за заявою",
                    latest.format("%d.%m.%Y")
                );
                match applied {
                    None => e.push(FieldError::new(
                        f.vat_period_applied_on.name(),
                        format!(
                            "Вкажіть дату заяви про обрання квартального звітного періоду: новозареєстрований платник подає її {late}"
                        ),
                    )),
                    Some(a) if a > latest => e.push(FieldError::new(
                        f.vat_period_applied_on.name(),
                        format!(
                            "Заяву про квартальний звітний період новозареєстрований платник подає {late}"
                        ),
                    )),
                    Some(_) => {}
                }
            }
            applied
        }
        // A status from before the accounting in the program: no application is asked for.
        Some(None) | None => None,
    };
    // «може бути подана не частіше одного разу протягом року»: the year is the calendar year of the
    // application (a provisional decision).
    if let Some(a) = application
        && let Some((other, _)) = applications(&others)
            .into_iter()
            .find(|(d, _)| d.year() == a.year())
    {
        e.push(FieldError::new(
            f.vat_period_applied_on.name(),
            format!(
                "Заяву про обрання звітного періоду з ПДВ подають не частіше одного разу на рік (п. 202.3 ПКУ): у {} році вже подано заяву {}",
                a.year(),
                other.format("%d.%m.%Y")
            ),
        ));
    }
    Ok(())
}

/// The VAT period applications in a timeline: the date of the application of every version that
/// changed a payer's period or chose the quarter on the registration.
fn applications(t: &Timeline<StatusVersion>) -> Vec<(NaiveDate, Id)> {
    let mut out = Vec::new();
    let mut before: Option<Option<VatPeriodKind>> = None;
    for (_, v) in t.versions() {
        let now = v.vat_period.map(VatPeriod::kind);
        let chose = match (before, now) {
            (Some(Some(b)), Some(n)) => b != n,
            (Some(None), Some(VatPeriodKind::Quarter)) => true,
            (None, Some(VatPeriodKind::Quarter)) => matches!(
                v.reason,
                StatusReason::VatRegistration | StatusReason::Registration
            ),
            _ => false,
        };
        if chose && let Some(a) = v.vat_period_applied_on {
            out.push((a, v.doc));
        }
        before = Some(now);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::accounting::tax_profile::rules::{LegalTax, Rate3, Single3};

    fn d(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    #[test]
    fn quarter_of_a_legal_entity_is_refused() {
        let legal = OrgTax::Legal(LegalTax::General { vat: true });
        assert_eq!(
            VatPeriod::of(legal, Some(VatPeriodChoice::Quarter)),
            Err(LEGAL_QUARTER)
        );
        assert_eq!(
            VatPeriod::of(legal, Some(VatPeriodChoice::Month)),
            Ok(Some(VatPeriod::Month))
        );
        let fop = OrgTax::Fop(FopTax::Single3(Single3::of_rate(Rate3::Vat3)));
        assert!(matches!(
            VatPeriod::of(fop, Some(VatPeriodChoice::Quarter)),
            Ok(Some(VatPeriod::Quarter(_)))
        ));
        let not_payer = OrgTax::Fop(FopTax::General { vat: false });
        assert_eq!(
            VatPeriod::of(not_payer, Some(VatPeriodChoice::Quarter)),
            Ok(None)
        );
    }

    #[test]
    fn quarter_bounds() {
        assert_eq!(quarter_start(d("2027-02-10")), d("2027-01-01"));
        assert_eq!(quarter_end(d("2027-02-10")), d("2027-03-31"));
        assert_eq!(quarter_end(d("2027-11-30")), d("2027-12-31"));
        assert!(is_quarter_start(d("2027-04-01")));
        assert!(!is_quarter_start(d("2027-04-02")));
    }

    #[test]
    fn labels() {
        let q = VatReturnPeriod {
            from: d("2027-01-01"),
            to: d("2027-03-31"),
            kind: VatPeriodKind::Quarter,
        };
        assert_eq!(q.label(), "I квартал 2027 року");
        assert_eq!(q.end_month(), 3);
        let first = VatReturnPeriod {
            from: d("2027-02-10"),
            to: d("2027-06-30"),
            kind: VatPeriodKind::Quarter,
        };
        assert_eq!(
            first.label(),
            "II квартал 2027 року (10.02.2027 – 30.06.2027)"
        );
    }
}
