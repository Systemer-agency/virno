//! The port of the profit tax return: the lines of a period's return that the financial statements
//! compare with the income statement.
//!
//! The financial statements are filed with the profit tax return (п. 46.2 ПКУ), and the control of
//! that package checks that lines 01 «Дохід від будь-якої діяльності» and 02 «Фінансовий результат
//! до оподаткування» of the return equal the income and the result before tax of form 2
//! (пп. 134.1.1 ПКУ). The return belongs to `mod-closing`, which provides the port
//! (`app.provide::<dyn ProfitTaxReturn>(…)`); `mod-statements` asks
//! `ctx.port::<dyn ProfitTaxReturn>()` without depending on that crate. Without a provider (an
//! application without the profit tax) the check is skipped.

use chrono::NaiveDate;
use kernel::{Amount, Id, Period, TaxPeriod};

use crate::ctx::ReadCtx;
use crate::error::Result;

/// The parts of a period's return that the financial statements compare.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfitTaxReturnLines {
    /// The return of a Дія Сіті resident on the special conditions: lines 01–06 are not filled
    /// (the object of пп. 134.1.1 is not determined, пп. 137.10.1 ПКУ).
    pub special: bool,
    /// The annual return of the year of the transition to the special conditions combines lines
    /// 01–06 of the general part with the tax on withdrawn capital (п. 137.5 «в» ПКУ).
    pub combined: bool,
    /// The first day of the part of the year with one regime that the lines cover.
    pub from: NaiveDate,
    /// The last day of that part.
    pub to: NaiveDate,
    /// Line 01, whole hryvnias (zero when the return has no such line).
    pub line_01: Amount,
    /// Line 02, whole hryvnias (zero when the return has no such line).
    pub line_02: Amount,
}

/// The profit tax return of an organization.
///
/// This is the only port whose method still takes `&ReadCtx`. Its provider (mod-closing) reads the
/// lines from a return that it builds through the regulated form (`regforms::service::build`), and
/// the fill functions of every form take the read context, which gives more than
/// [`crate::posting::PostingReads`] does. It moves together with the forms.
#[engine_macros::scoped]
pub trait ProfitTaxReturn: Send + Sync {
    /// The return of `org` for a reporting period of the profit tax: the year, or a cumulative
    /// period from 1 January (I квартал, півріччя, 9 місяців; [`year_to_date`], ПКУ п. 137.4). A
    /// period of another kind (a month, or the II–IV quarter on its own) is not a period of the
    /// return, so the provider rejects it.
    fn lines(&self, ctx: &ReadCtx<'_>, org: &Id, period: TaxPeriod)
    -> Result<ProfitTaxReturnLines>;
}

/// The reporting period of the profit tax return that ends with the month `end`, cumulative from 1
/// January (ПКУ п. 137.4: квартал, півріччя, три квартали, рік). March gives I квартал, June
/// півріччя, September 9 місяців and December рік; `None` for a month that ends no quarter.
pub fn year_to_date(end: Period) -> Option<TaxPeriod> {
    let year = end.year_of();
    match end.month() {
        // saturate: a quarter of a year outside the range of `Year` gives `None`
        3 => TaxPeriod::quarter(year, 1).ok(),
        6 => Some(TaxPeriod::half_year(year)),
        9 => Some(TaxPeriod::nine_months(year)),
        12 => Some(TaxPeriod::year(year)),
        _ => None,
    }
}
