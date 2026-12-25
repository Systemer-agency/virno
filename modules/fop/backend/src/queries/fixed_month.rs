//! The fixed single tax and the military levy of groups 1–2 by month (п. 293.2, 293.8, 294.4 ПКУ;
//! п. 16¹ підрозд. 10 розд. XX ПКУ): the rate from the status, 15 % on the income over the limit of
//! the month, holidays (п. 295.5 ПКУ; for the levy, пп. 1.13 п. 16¹) and exemptions.

use engine::prelude::*;
use kernel::{OnDate, dates};
use serde::Serialize;

use crate::model::dated::{MonthStatus, PreStartFacts, PreStartMonth};
use crate::model::rates::YearRates;
use crate::model::status::{self, CombatRelief, FopStatus, Group, StatusReason, Timeline};
use crate::queries::income::income_by_rows_as_of;
use crate::registers::fop_holiday::HolidayKind;

/// A month of the fixed single tax or military levy of groups 1–2.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedMonth {
    pub period: Period,
    pub group: u8,
    /// The single tax rate for the month (0 during a tax holiday).
    pub single_tax: Amount,
    /// 15 % з доходу понад ліміт за місяць (п. 293.4 ПКУ).
    pub excess_tax: Amount,
    pub military_levy: Amount,
    /// Why the tax or the levy of the month is not due.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holiday: Option<String>,
    /// Why the single tax of the month is not due besides a holiday: [`TaxExempt`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tax_exempt: Option<TaxExempt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub levy_exempt: Option<LevyExempt>,
}

/// Why the military levy of a month is not due (п. 16¹ підрозд. 10 розд. XX ПКУ): a tax holiday of
/// its kind (пп. 1.13), military service (пп. 1.14), or a territory of hostilities or occupation.
/// Serialized as its code (`VACATION`, `ILLNESS`, `MOBILIZED`, `COMBAT_TERRITORY`), the same as the
/// former text field.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevyExempt {
    Holiday(HolidayKind),
    Mobilized,
    CombatTerritory,
}

impl LevyExempt {
    pub const fn code(self) -> &'static str {
        match self {
            LevyExempt::Holiday(k) => k.code(),
            LevyExempt::Mobilized => "MOBILIZED",
            LevyExempt::CombatTerritory => "COMBAT_TERRITORY",
        }
    }
}

impl Serialize for LevyExempt {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

/// Why the single tax of a month is not due besides a holiday. Serialized as its code
/// (`MOBILIZED`, `FIRST_PERIOD`, `COMBAT_TERRITORY`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxExempt {
    /// п. 25 підрозд. 10 розд. XX ПКУ.
    Mobilized,
    /// The month of the registration (п. 294.4 ПКУ).
    FirstPeriod,
    /// п. 11 підрозд. 8 розд. XX ПКУ.
    CombatTerritory,
}

impl TaxExempt {
    pub const fn code(self) -> &'static str {
        match self {
            TaxExempt::Mobilized => "MOBILIZED",
            TaxExempt::FirstPeriod => "FIRST_PERIOD",
            TaxExempt::CombatTerritory => "COMBAT_TERRITORY",
        }
    }
}

impl Serialize for TaxExempt {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(self.code())
    }
}

/// The status of groups 1–2 that applies to a month: that of the last day of the month registered
/// in these groups (a month of registration or transition is paid in full). A month before the
/// start of books that start in these groups is [`MonthStatus::BeforeStart`], not «no status».
fn fixed_status(timeline: &Timeline, period: Period) -> MonthStatus<OnDate<&FopStatus>> {
    let mut found = None;
    for d in dates::days_through(period.first_day(), period.last_day()) {
        if let Some(s) = timeline.single_on(d)
            && s.value().group.is_some_and(Group::is_fixed)
        {
            found = Some(s);
        }
    }
    match found {
        Some(s) => MonthStatus::InForce(s),
        None => match PreStartFacts::of(period, timeline.records.first()).filter(|p| {
            p.status_at_start.is_single() && p.status_at_start.group.is_some_and(Group::is_fixed)
        }) {
            Some(facts) => MonthStatus::BeforeStart(facts),
            None => MonthStatus::Exempt,
        },
    }
}

/// A month of groups 1–2 before the start of the books, as the opening data hold it: the group the
/// books start with, and the advance and the levy from the opening data; `None` if there are no
/// opening data for the month.
pub fn before_start_month(facts: &PreStartFacts) -> Option<FixedMonth> {
    let m = facts.month?;
    Some(FixedMonth {
        period: facts.period,
        // saturate: a fixed status always has its group (`fixed_status` filters it)
        group: facts.status_at_start.group.map(Group::number).unwrap_or(0),
        single_tax: m.single_tax,
        excess_tax: Amount::ZERO,
        military_levy: m.military_levy,
        holiday: None,
        tax_exempt: None,
        levy_exempt: None,
    })
}

pub fn fixed_month(
    ctx: &ReadCtx<'_>,
    org: &Id,
    timeline: &Timeline,
    period: Period,
) -> Result<MonthStatus<FixedMonth>> {
    fixed_month_as_of(ctx, org, timeline, period, None)
}

/// [`fixed_month`] with the refunds of the advances of the month recorded up to `known_through`
/// (`queries::income::attributed_rows`), so a closing step sees the data of its period.
pub fn fixed_month_as_of(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    period: Period,
    known_through: Option<Date>,
) -> Result<MonthStatus<FixedMonth>> {
    let s = match fixed_status(timeline, period) {
        MonthStatus::InForce(s) => s.into_value(),
        MonthStatus::BeforeStart(mut facts) => {
            // The single tax and the levy of the month are the facts of the opening data.
            facts.month =
                crate::queries::opening::of_year(ctx, org, period.year_of())?.and_then(|o| {
                    o.fixed_of(period).map(|f| PreStartMonth {
                        single_tax: f.single_tax,
                        military_levy: f.military_levy,
                    })
                });
            return Ok(MonthStatus::BeforeStart(facts));
        }
        MonthStatus::Exempt => return Ok(MonthStatus::Exempt),
    };
    let year = YearRates::load(ctx, period.year_of())?;
    let holidays = status::holiday_months(ctx, org)?;
    let holiday_kind = holidays
        .iter()
        .find(|(p, _, _)| *p == period)
        .map(|(_, k, _)| *k);
    let holiday = holiday_kind.map(|k| k.code().to_string());
    let (a, b) = (period.first_day(), period.last_day());
    let in_combat = s.combat_territory.days_within(a, b) > 0;
    let levy_exempt = if let Some(k) = holiday_kind {
        Some(LevyExempt::Holiday(k))
    } else if s.mobilized.days_within(a, b) > 0 {
        Some(LevyExempt::Mobilized)
    } else if in_combat && s.combat_relief != CombatRelief::SingleTax {
        Some(LevyExempt::CombatTerritory)
    } else {
        None
    };
    // Under п. 25 підрозд. 10 розд. XX ПКУ, self-employed persons called up during mobilization
    // (with or without employees) charge no single tax from the first day of the month of the
    // call-up to the last day of the month of the demobilization. Under п. 294.4 ПКУ, the first tax
    // period of a ФОП who chose group 1 or 2 in the month of the state registration starts from the
    // next month (the military levy for the registration month is charged: пп. 1.15 п. 16¹ підрозд.
    // 10 розд. XX).
    let tax_exempt = if s.mobilized.days_within(a, b) > 0 {
        Some(TaxExempt::Mobilized)
    } else if s.reason == Some(StatusReason::Registration)
        && s.registration_date.is_some_and(|r| a <= r && r <= b)
    {
        Some(TaxExempt::FirstPeriod)
    } else if in_combat && s.combat_relief != CombatRelief::Levy {
        // п. 11 підрозд. 8 розд. XX ПКУ: from the first day of the month the combat actions began
        // to the last day of the month they ended. The 15 % on the income over the limit stays, as
        // for the mobilized (a reading, not a text of the norm).
        Some(TaxExempt::CombatTerritory)
    } else {
        None
    };
    let rows = income_by_rows_as_of(ctx, org, timeline, a, b, known_through)?;
    let excess = rows.g1_15 + rows.g2_15;
    Ok(MonthStatus::InForce(FixedMonth {
        period,
        // saturate: a status without a group shows 0 (the general system)
        group: s.group.map(Group::number).unwrap_or(0),
        single_tax: if holiday.is_some() || tax_exempt.is_some() {
            Amount::ZERO
        } else {
            s.fixed_rate
        },
        excess_tax: YearRates::tax(excess, year.rate_excess),
        military_levy: if levy_exempt.is_some() {
            Amount::ZERO
        } else {
            year.military_levy_monthly
        },
        holiday,
        tax_exempt,
        levy_exempt,
    }))
}
