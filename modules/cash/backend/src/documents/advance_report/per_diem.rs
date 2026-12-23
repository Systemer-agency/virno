//! Per diem of a business trip (пп. 170.9.1 ПКУ): the days, the daily per diem, the tax-free norm
//! and the excess above it, an additional benefit for payroll (пп. 164.2.11 ПКУ). The norm is 0,1
//! of the minimum wage on 1 January within Ukraine (`cash.per_diem_ua`) and, abroad, «не вище 80
//! євро за кожен календарний день такого відрядження за офіційним обмінним курсом гривні до євро,
//! установленим Національним банком України, в розрахунку за кожен такий день»
//! (`cash.per_diem_abroad_eur`). Before 01.01.2017 the limit abroad was in hryvnias, 0,75 of the
//! minimum wage on 1 January for every calendar day (пп. «а» пп. 170.9.1 ПКУ before Закон
//! № 1797-VIII; `cash.per_diem_abroad_uah`): the limit of such a day is that sum, without a rate.
//!
//! Abroad, every day of the trip is valued at the НБУ rates of that day, both the limit and the per
//! diem compared with it. The hryvnia amount of the per diem in the books (Дт 92 Кт 372) follows a
//! separate rule and keeps the single rate of `perDiemRateDate` (Інструкція № 59, розд. II п. 19).

use engine::typed::{Currencies, FieldSet, TypedRow};

use super::model::{AdvanceReportHeader, TripKind};
use crate::setup::norms::{PER_DIEM_ABROAD_EUR, PER_DIEM_ABROAD_UAH, PER_DIEM_UA};
use engine::prelude::*;
use kernel::{CurAmount, Currency, Days, FxRate, Rounding};

/// Norm of the legislation: the tax-free per diem abroad in euro per day (пп. 170.9.1 ПКУ).
pub const PER_DIEM_ABROAD_NORM: &str = PER_DIEM_ABROAD_EUR.code();

/// Currency of the norm abroad.
pub(super) const NORM_CURRENCY: Currency = Currency::EUR;

/// The tax-free norm of a day abroad: 80 euro from 01.01.2017, and before that 0,75 of the minimum
/// wage on 1 January in hryvnias (пп. «а» пп. 170.9.1 ПКУ).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AbroadNorm {
    /// The norm in euro (from 01.01.2017, Закон № 1797-VIII), valued at the euro rate of the day.
    Eur(CurAmount),
    /// The norm in hryvnias (before 01.01.2017), without a rate.
    Uah(Amount),
}

impl AbroadNorm {
    /// The norm on `date`: the euro norm if in force, otherwise the hryvnia one. Before the
    /// accounting floor (01.01.2011) neither is in force, and the error names the floor.
    fn on(ctx: &dyn engine::BoundedReads, date: Date) -> Result<AbroadNorm> {
        if let Some(eur) = PER_DIEM_ABROAD_EUR.on(ctx, date)? {
            return Ok(AbroadNorm::Eur(eur));
        }
        match PER_DIEM_ABROAD_UAH.on(ctx, date)? {
            Some(uah) => Ok(AbroadNorm::Uah(uah.round(Rounding::Kopeck))),
            None => Err(Error::validation(format!(
                "Добові за кордон на {} програма не нормує: дата раніша за нижню межу обліку {}",
                kernel::format_date_ua(date),
                kernel::format_date_ua(
                    engine::accounting::tax_profile::AccountingFloors::load(ctx)?.general
                )
            ))),
        }
    }

    /// The norm in euro, or `None` for the hryvnia norm before 01.01.2017.
    pub fn eur(self) -> Option<CurAmount> {
        match self {
            AbroadNorm::Eur(e) => Some(e),
            AbroadNorm::Uah(_) => None,
        }
    }
}

/// One day of a trip abroad for the tax-free norm: the НБУ rates of that day.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AbroadDay {
    pub date: Date,
    /// The НБУ rate of the per diem currency on the day (`None` if not set).
    pub fx_rate: Option<FxRate>,
    /// НБУ rate of the euro on the day.
    pub eur_rate: Option<FxRate>,
    /// The norm of the day.
    pub norm: AbroadNorm,
}

impl AbroadDay {
    /// The limit of the day in hryvnias: the norm in euro × the euro rate of the day; the hryvnia
    /// norm before 01.01.2017 is taken as is.
    fn limit(&self) -> Result<Amount> {
        Ok(match (self.norm, self.eur_rate) {
            (AbroadNorm::Uah(uah), _) => uah,
            (AbroadNorm::Eur(eur), Some(r)) => FxRate::convert(r, eur)?,
            (AbroadNorm::Eur(_), None) => Amount::ZERO,
        })
    }
}

/// Per diem of a trip abroad involves three currencies: the per diem in the currency paid, the norm
/// in euro, and the hryvnias of the books and of the limit (пп. 170.9.1 ПКУ).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Abroad {
    /// Currency the per diem is paid in.
    pub currency: Currency,
    /// Per diem per day in that currency.
    pub rate_cur: CurAmount,
    /// The НБУ rate of the currency (`None` if not set on the rate date).
    pub fx_rate: Option<FxRate>,
    /// НБУ rate of the euro for the norm.
    pub eur_rate: Option<FxRate>,
    /// The norm per day on the rate date.
    pub norm: AbroadNorm,
    /// The date of the rates used for the per diem in the books.
    pub rate_date: Date,
    /// The days of the trip, each valued for the norm at its own rates (пп. 170.9.1 ПКУ).
    pub days: Vec<AbroadDay>,
    /// The trip dates are not filled in, so every day takes the rates of `rate_date`.
    pub one_date: bool,
}

/// Per-diem figures of a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PerDiem {
    pub days: Days,
    /// Per diem per day, грн.
    pub rate: Amount,
    /// The tax-free norm for all the days, грн: the daily norm × the days within Ukraine; abroad,
    /// the sum of the daily limits.
    pub norm: Amount,
    pub amount: Amount,
    pub excess: Amount,
    pub abroad: Option<Abroad>,
}

/// `per_day × days` to the kopeck: a per diem of a day times the days (the product of an
/// amount and whole days is exact; the rounding only keeps the type).
fn times(per_day: Amount, days: Days) -> Amount {
    match per_day / Days::new(1) {
        Some(p) => (p * days).round(Rounding::Kopeck),
        None => Amount::ZERO,
    }
}

/// The НБУ rate of `currency` in force on `date` (on a day off, the last one set): 1 for the
/// hryvnia, `None` if not set.
fn fx_on(ctx: &dyn engine::BoundedReads, currency: Currency, date: Date) -> Result<Option<FxRate>> {
    if currency.is_uah() {
        return Ok(Some(FxRate::uah()));
    }
    ctx.rate_opt(currency.as_str(), date)?
        .map(|r| FxRate::entered(currency, r).map_err(|e| Error::validation(e.to_string())))
        .transpose()
}

/// Number of per-diem days: explicit value, otherwise the trip length (both ends included).
pub(super) fn per_diem_days(doc: &Document) -> Result<Days> {
    let h = AdvanceReportHeader::F;
    if let Some(days) = doc.header.read(h.per_diem_days)? {
        return Ok(days);
    }
    match (doc.header.read(h.trip_from)?, doc.header.read(h.trip_to)?) {
        (Some(from), Some(to)) if to >= from => Ok(Days::between(from, to)),
        _ => Ok(Days::new(0)),
    }
}

/// Whether the report is for a trip abroad. A blank kind means a trip within Ukraine; a damaged one
/// is an error of the field.
pub fn is_abroad(doc: &Document) -> Result<bool> {
    Ok(doc.header.read(AdvanceReportHeader::F.trip_kind)? == Some(TripKind::Abroad))
}

/// Currency of the per diem abroad (euro by default).
fn per_diem_currency(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Currency> {
    match doc.header.read(AdvanceReportHeader::F.per_diem_currency)? {
        Some(r) => engine::fx::currency(ctx, Some(r.id())),
        None => Ok(NORM_CURRENCY),
    }
}

/// The calendar days of the per diem, from `tripFrom` on, one for each day in `days`. A day past
/// `tripTo` (when there are more per diem days than the trip has) takes the last day of the trip.
/// `None` if the trip start is not filled in.
fn trip_days(doc: &Document, days: Days) -> Result<Option<Vec<Date>>> {
    let h = AdvanceReportHeader::F;
    let Some(from) = doc.header.read(h.trip_from)? else {
        return Ok(None);
    };
    let to = doc.header.read(h.trip_to)?.filter(|t| *t >= from);
    Ok(Some(
        (0..days.get().max(0))
            .map(|i| {
                let d = from + chrono::Duration::days(i);
                // saturate: a trip without an end date: the days are not cut
                to.map_or(d, |t| d.min(t))
            })
            .collect(),
    ))
}

/// Per diem abroad: the currency, the rates and the norm in euro on the rate date, and every day
/// of the trip with its own rates.
fn abroad(ctx: &dyn engine::BoundedReads, doc: &Document, on: Date, days: Days) -> Result<Abroad> {
    let h = AdvanceReportHeader::F;
    // saturate: a blank rate date is the first day abroad (as the field hint says)
    let rate_date = doc.header.read(h.per_diem_rate_date)?.unwrap_or(on);
    let currency = per_diem_currency(ctx, doc)?;
    // The statutory norm on the day: in euro from 01.01.2017, in hryvnias before.
    let norm_of = |date: Date| -> Result<AbroadNorm> { AbroadNorm::on(ctx, date) };
    let dates = trip_days(doc, days)?;
    let one_date = dates.is_none();
    let dates = dates.unwrap_or_else(|| (0..days.get().max(0)).map(|_| rate_date).collect());
    let mut by_day = Vec::with_capacity(dates.len());
    for date in dates {
        // The official rate in force on the day (on a day off, the last one set).
        by_day.push(AbroadDay {
            date,
            fx_rate: fx_on(ctx, currency, date)?,
            eur_rate: fx_on(ctx, NORM_CURRENCY, date)?,
            norm: norm_of(date)?,
        });
    }
    Ok(Abroad {
        fx_rate: fx_on(ctx, currency, rate_date)?,
        eur_rate: fx_on(ctx, NORM_CURRENCY, rate_date)?,
        currency,
        // Only the number of the field is taken, in the currency of the per diem: a blank currency
        // of the per diem is the euro here, not the hryvnia of the structure.
        rate_cur: CurAmount::new(
            AdvanceReportHeader::read_draft_in(&doc.header, &Currencies::of(ctx))
                .strict()?
                .per_diem_rate_cur
                // saturate: a blank daily per diem in currency means none is paid in currency
                .map_or(Amount::ZERO, |a| a.amount()),
            currency,
        ),
        norm: norm_of(rate_date)?,
        rate_date,
        days: by_day,
        one_date,
    })
}

/// The per diem amount, norm and excess. Within Ukraine the norm for every day is the norm
/// `cash.per_diem_ua` on the trip start (on the report date if the trip dates are not filled in).
/// Abroad (пп. 170.9.1 ПКУ) every day has its own limit, 80 euro × the НБУ euro rate of that day,
/// compared with the day's per diem at the НБУ rate of its currency on the same day; the excess is
/// the sum of the amounts by which days go over their limits. The per diem in the books is the per
/// diem in the currency for all the days × the НБУ rate of `perDiemRateDate` (the trip start by
/// default), rounded once; `rate` is the hryvnia amount of one day, for display. A missing rate
/// gives a zero per diem, which validation reports.
pub fn per_diem(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<PerDiem> {
    let days = per_diem_days(doc)?;
    let h = AdvanceReportHeader::F;
    // saturate: a blank trip start means the report date
    let on = doc.header.read(h.trip_from)?.unwrap_or(doc.date);
    let abroad = if is_abroad(doc)? {
        Some(abroad(ctx, doc, on, days)?)
    } else {
        None
    };
    let (rate, norm) = match &abroad {
        Some(a) => (
            match a.fx_rate {
                Some(r) => FxRate::convert(r, a.rate_cur)?,
                None => Amount::ZERO,
            },
            a.days
                .iter()
                .map(AbroadDay::limit)
                .sum::<Result<Amount>>()?,
        ),
        None => (
            // saturate: a blank per diem rate means none is paid (the employer sets the rate, КЗпП
            // ст. 121)
            doc.header.read(h.per_diem_rate)?.unwrap_or(Amount::ZERO),
            Amount::ZERO,
        ),
    };
    if days.get() <= 0 || !rate.is_positive() {
        return Ok(PerDiem {
            days: Days::new(days.get().max(0)),
            rate,
            norm,
            amount: Amount::ZERO,
            excess: Amount::ZERO,
            abroad,
        });
    }
    // Abroad, the per diem in the currency for all the days × the НБУ rate, rounded once (П(С)БО 21
    // п. 5: the hryvnia equivalent of the currency amount). 3 × 50 USD at 41,2345 = 6 185,18, not
    // 2 061,73 × 3 = 6 185,19; the 150 USD issued for the trip are 6 185,18, so otherwise a kopeck
    // without currency would stay on 372.
    let amount = match abroad.as_ref().and_then(|a| a.fx_rate.map(|r| (a, r))) {
        Some((a, r)) => {
            let all_days = CurAmount::new(times(a.rate_cur.amount(), days), a.currency);
            FxRate::convert(r, all_days)?
        }
        None => times(rate, days),
    };
    let (norm, excess) = match &abroad {
        Some(a) => (norm, abroad_excess(a)?),
        None => {
            let per_day = PER_DIEM_UA.on(ctx, on)?.round(Rounding::Kopeck);
            let excess = if rate > per_day {
                times(rate - per_day, days)
            } else {
                Amount::ZERO
            };
            (times(per_day, days), excess)
        }
    };
    Ok(PerDiem {
        days,
        rate,
        norm,
        amount,
        excess,
        abroad,
    })
}

/// The per diem abroad above the norm: Σ max(0; the per diem in the currency × its НБУ rate of the
/// day − 80 euro × the НБУ euro rate of the day), each day rounded to kopecks.
fn abroad_excess(a: &Abroad) -> Result<Amount> {
    let mut excess = Amount::ZERO;
    for d in &a.days {
        let paid = match d.fx_rate {
            Some(r) => FxRate::convert(r, a.rate_cur)?,
            None => Amount::ZERO,
        };
        excess += (paid - d.limit()?).max_of(Amount::ZERO);
    }
    Ok(excess)
}

/// For a trip whose per diem is not filled in: the field of the daily per diem and the text that
/// says what to enter, namely the norm set by the enterprise's order and the statutory tax-free
/// limit on the date of the trip (пп. 170.9.1 ПКУ: in Ukraine 0,1 of the minimum wage on 1 January,
/// abroad 80 euro a day; the norms with their dates, not constants). `None` if there are no per
/// diem days or the per diem is filled in.
pub(super) fn missing_rate(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
) -> Result<Option<(&'static str, String)>> {
    let h = AdvanceReportHeader::F;
    if per_diem_days(doc)?.get() <= 0 {
        return Ok(None);
    }
    // saturate: with days but no trip start, the limit is the one on the report date
    let on = doc.header.read(h.trip_from)?.unwrap_or(doc.date);
    let (field, limit) = if is_abroad(doc)? {
        let rate_cur = AdvanceReportHeader::read_draft_in(&doc.header, &Currencies::of(ctx))
            .strict()?
            .per_diem_rate_cur;
        if rate_cur.is_some_and(|r| r.amount().is_positive()) {
            return Ok(None);
        }
        // With no norm on the date (before the accounting floor), the text leaves out the limit.
        let norm = engine::unless_refused(AbroadNorm::on(ctx, on))?;
        (
            h.per_diem_rate_cur.name(),
            norm.map(|n| match n {
                AbroadNorm::Eur(e) => {
                    format!("{} євро за день", kernel::format_amount_ua(e.amount()))
                }
                AbroadNorm::Uah(a) => format!("{} грн за день", kernel::format_amount_ua(a)),
            }),
        )
    } else {
        if doc
            .header
            .read(h.per_diem_rate)?
            .is_some_and(|r| r.is_positive())
        {
            return Ok(None);
        }
        // With no norm set on the date, the text leaves out the limit.
        let per_day = engine::unless_refused(PER_DIEM_UA.on(ctx, on))?;
        (
            h.per_diem_rate.name(),
            per_day.map(|p| {
                format!(
                    "{} грн за день",
                    kernel::format_amount_ua(p.round(Rounding::Kopeck))
                )
            }),
        )
    };
    let limit = match limit {
        Some(l) => format!("; без податку — до {l} на {}", kernel::format_date_ua(on)),
        None => String::new(),
    };
    Ok(Some((
        field,
        format!(
            "Добові не нараховано: норму добових встановлює наказ про відрядження (положення про відрядження підприємства){limit} (пп. 170.9.1 ПКУ)"
        ),
    )))
}
