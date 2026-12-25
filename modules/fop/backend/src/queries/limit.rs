//! How much of the income limit of the group is used from 1 January to a date (п. 291.4 ПКУ): the
//! limit, the income, what remains, the share, and the dates of the excess and of the mandatory
//! transition (п. 298.2.3 ПКУ).

use crate::registers::fop_income::IncomeKind;
use engine::notice::Notice;
use engine::prelude::*;

use crate::rules::notices::FopNotice;
use kernel::OnDate;
use kernel::Percent;
use kernel::Year;
use schemars::JsonSchema;
use serde::Serialize;

use crate::domain::calendar::{self, jan1};
use crate::model::rates::YearRates;
use crate::model::rates::{
    FOP_LIMIT_EXCESS_APPLICATION_DAY, FOP_LIMIT_PROPORTIONAL_AFTER_MARTIAL,
    FOP_PLATFORM_INCOME_IN_LIMIT, LEGAL_ENTITY_BEFORE_GROUP3, legal_entity_before_group3,
};
use crate::model::settings::{INCOME_LIMIT_DOCUMENT_WARNING_PERCENT, INCOME_LIMIT_WARNING_PERCENT};
use crate::model::status::{Group, RateClass, ThirdGroupRate, Timeline};
use crate::queries::income;

/// Use of the limit up to a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "FopLimit")]
pub struct LimitState {
    pub group: Option<u8>,
    pub limit: Option<Amount>,
    pub income: Amount,
    pub remaining: Option<Amount>,
    /// Share of the limit, % (2 decimals).
    #[schemars(with = "Option<Decimal>")]
    pub share: Option<Percent>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub exceeded_on: Option<Date>,
    /// First day of the quarter after the excess: the mandatory transition (п. 298.2.3 ПКУ).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub transition_on: Option<Date>,
    /// The part of the excess received in the months of the military service (п. 25 підрозд. 10
    /// розд. XX ПКУ): chekchek does not charge 15 % on it, but the tax authority (ЗІР № 44389)
    /// does, and the messages about the excess say so.
    #[serde(skip)]
    #[schemars(skip)]
    pub mobilized_excess: Amount,
    /// What the income leaves out: the income through digital platforms outside the business
    /// ([`platform_income_notice`]). Only for a ФОП from 01.01.2027.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub platform_income_note: Option<String>,
}

/// How much of a limit is used: the income as a percentage of the limit with 2 decimals, rounded
/// half away from zero (`kernel::ROUNDING`; scenario `fop/limit-share-half-away-from-zero`: 50,005
/// % → 50,01 %). It is not a share, as the income can go over the limit (101,08 %); a zero limit
/// gives 0 %.
pub fn share_of(income: Amount, limit: Amount) -> Percent {
    if limit.is_zero() {
        return Percent::ZERO;
    }
    // The order of operations is × 100, then ÷ the limit, then rounding.
    Percent::new(
        (income.decimal() * Percent::HUNDRED.value() / limit.decimal())
            .round_dp_with_strategy(2, kernel::ROUNDING),
    )
}

impl LimitState {
    /// The use of the limit, % ([`share_of`]).
    pub fn share_percent(&self) -> Option<Percent> {
        self.share
    }
}

/// The income limit of `group` in the year of `rates` for the payer of `timeline` (п. 291.4 ПКУ).
/// It is the limit of the year; in 2023, after the 2 % regime, it is in proportion to the calendar
/// months of the year in which the payer did not apply the regime (пп. 9-1.4.3 п. 9-1 підрозд. 8
/// розд. XX ПКУ, Закон № 3219-IX; norm `fop.limit_proportional_after_martial`), rounded to the
/// kopeck. A month with any day of the regime counts as a month of the regime. A payer that did not
/// use the regime in the year has the whole limit, as the rule is for payers that used it
/// (п. 9-1.4, «платників, які до 1 серпня 2023 року використовували особливості оподаткування»). A
/// legal entity in a year before it was a payer of the third group (2012–2014: groups 4 and 6) is
/// rejected ([`LEGAL_ENTITY_BEFORE_GROUP3`]).
pub fn group_limit(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    rates: &YearRates,
    group: Group,
    year: Year,
) -> Result<Option<Amount>> {
    if legal_entity_before_group3(ctx, org, year.last_day())? {
        return Err(Error::business(LEGAL_ENTITY_BEFORE_GROUP3));
    }
    let Some(limit) = rates.limit(group) else {
        return Ok(None);
    };
    if !FOP_LIMIT_PROPORTIONAL_AFTER_MARTIAL.in_force(ctx, year.first_day())? {
        return Ok(Some(limit));
    }
    let all_months = year.first_period().through(year.last_period()).count();
    let regime_months = year
        .first_period()
        .through(year.last_period())
        .filter(|m| {
            timeline
                .periods(m.first_day(), m.last_day())
                .iter()
                .any(|(_, _, s)| s.normal_class() == RateClass::R2)
        })
        .count();
    if regime_months == 0 {
        return Ok(Some(limit));
    }
    let months = |n: usize| -> Result<kernel::Exact> {
        Ok(kernel::Exact::new(Decimal::from(
            u32::try_from(n)
                .map_err(|_| Error::internal("the number of the months of a year is not a u32"))?,
        )))
    };
    let without = months(all_months.saturating_sub(regime_months))?;
    let all = months(all_months)?;
    let proportional = limit
        .exact()
        .checked_mul(without)
        .and_then(|x| x.checked_div(all))
        .ok_or_else(|| Error::internal("the proportional income limit overflows"))?;
    Ok(Some(proportional.round(kernel::Rounding::Kopeck)))
}

/// The notice beside the income limit of a ФОП on `date`: from 01.01.2027 the income the person
/// received through digital platforms outside the business counts toward the limit as well
/// (п. 292.17 ПКУ), and chekchek does not keep it. `None` before the norm is in force and
/// for a legal entity, which has no other income than that of its books. The caller checks that the
/// payer is on the single tax.
pub fn platform_income_notice(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    date: Date,
) -> Result<Option<Notice>> {
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    if legal || !FOP_PLATFORM_INCOME_IN_LIMIT.in_force(ctx, date)? {
        return Ok(None);
    }
    Ok(Some(Notice::new(
        FopNotice::PlatformIncomeNotCounted,
        "З 01.01.2027 до обсягу доходу, від якого залежить право на єдиний податок, входить і дохід, який ви отримали через цифрові платформи як фізична особа, не як підприємець: оренда нерухомості й транспорту, особисті послуги, продаж товарів (п. 292.17 ПКУ). Програма цього доходу не веде й у ліміті не враховує — додайте його до показника самі. Єдиним податком він не оподатковується: податок з нього утримує оператор платформи (ст. 178¹ ПКУ)",
    )))
}

pub fn limit_state(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    timeline: &Timeline,
    rates: &YearRates,
    year: Year,
    to: Date,
) -> Result<LimitState> {
    let status = timeline.single_on(to).map(OnDate::into_value).or_else(|| {
        timeline
            .periods(jan1(year), to)
            .iter()
            .rev()
            .find(|(_, _, s)| s.is_single())
            .map(|(_, _, s)| *s)
    });
    let group = status.and_then(|s| s.group);
    let limit = match group {
        Some(g) => group_limit(ctx, org, timeline, rates, g, year)?,
        None => None,
    };
    let mut income = Amount::ZERO;
    let mut exceeded_on = None;
    // The income of the year before the start of accounting in the program (document «Вступні дані
    // єдиного податку»): the limit is the income «протягом календарного року» (п. 291.4 ПКУ).
    if let Some(o) = crate::queries::opening::of_year(ctx, org, year)? {
        for q in o.quarters.iter().filter(|q| q.as_of <= to) {
            income += q.income + q.excess;
            if exceeded_on.is_none()
                && !q.excess.is_zero()
                && let Some(l) = limit
                && income > l
            {
                exceeded_on = Some(q.as_of);
            }
        }
    }
    let mut mobilized_excess = Amount::ZERO;
    for m in income::income_rows(ctx, org, jan1(year), to)? {
        // Under пп. 9-1.4.1 п. 9-1 підрозд. 8 розд. XX ПКУ the income of the 2 % regime does not
        // count toward the limit.
        if income::record(&m)?.rate_class == Some(RateClass::R2) {
            continue;
        }
        let before = income;
        // A refund of an advance of an earlier year does not reduce this year's income.
        income += income::year_signed_income(&m, year)?;
        let rec = income::record(&m)?;
        let class = rec.rate_class;
        let receipt = rec.kind != IncomeKind::Refund;
        // Under п. 25 підрозд. 10 розд. XX ПКУ the income of the months of the service is not split
        // off at 15 %, but it counts toward the limit (п. 291.4), so its part over the limit is
        // also an excess.
        let mobilized = class == Some(RateClass::Mobilized) && receipt;
        if mobilized
            && let Some(l) = limit
            && income > l
        {
            mobilized_excess += income - before.max_of(l);
        }
        if exceeded_on.is_none()
            && (class.is_some_and(RateClass::is_excess) || mobilized)
            && receipt
        {
            // Only an excess of the limit, not a violation of the conditions.
            if let Some(l) = limit
                && income > l
            {
                exceeded_on = Some(m.moment.date);
            }
        }
    }
    // A later refund lowers the excess.
    // saturate: with no limit, nothing is over it
    let over = limit.map_or(Amount::ZERO, |l| (income - l).max_of(Amount::ZERO));
    let mobilized_excess = mobilized_excess.min_of(over);
    let share = limit.filter(|l| !l.is_zero()).map(|l| share_of(income, l));
    let platform_income_note = match limit {
        Some(_) => platform_income_notice(ctx, org, to)?.map(|n| n.message().to_string()),
        None => None,
    };
    Ok(LimitState {
        group: group.map(Group::number),
        limit,
        income,
        remaining: limit.map(|l| l - income),
        share,
        exceeded_on,
        transition_on: exceeded_on.map(calendar::next_quarter_start),
        mobilized_excess,
        platform_income_note,
    })
}

/// How the excess over the limit is taxed, for the messages about it (the finding
/// `fop.income_limit` and the warning of a receipt): «Сума перевищення оподатковується 15 %». When
/// the excess, or part of it, came in the months of the military service, chekchek does not charge
/// 15 % on it (п. 25 підрозд. 10 розд. XX ПКУ), while the tax authority does (ЗІР, категорія
/// 107.01.01, № 44389): the message names both and the amount that is not charged. `None` if no
/// part of the excess is in the months of the service.
pub fn mobilized_excess_text(st: &LimitState, rates: &YearRates, rate: &str) -> Option<String> {
    if st.mobilized_excess.is_zero() {
        return None;
    }
    let money = kernel::format_amount_ua;
    // saturate: with no limit, nothing is over it
    let over = st.limit.map_or(Amount::ZERO, |l| st.income - l);
    let outside = over - st.mobilized_excess;
    let mut text = String::new();
    if outside.is_positive() {
        text.push_str(&format!(
            "Сума перевищення поза місяцями військової служби {} грн оподатковується {rate}. ",
            money(outside)
        ));
    }
    text.push_str(&format!(
        "Дохід місяців військової служби програма не оподатковує (п. 25 підрозд. 10 розд. XX ПКУ), тому 15 % із суми перевищення {} грн ({} грн) не нараховано. ДПС вважає, що таке перевищення декларують і оподатковують 15 % на загальних умовах і подають заяву про перехід (ЗІР, категорія 107.01.01, № 44389).",
        money(st.mobilized_excess),
        money(YearRates::tax(st.mobilized_excess, rates.rate_excess))
    ));
    Some(text)
}

/// What the verdict on the limit of a year at a date reads ([`limit_facts`]): the state of the
/// limit and the facts that its texts name. The rule `fop.income_limit` (the closing,
/// `integrity.start`) and the review `fop.income_limit_use` share this one reading.
#[derive(Debug, Clone, PartialEq)]
pub struct LimitFacts {
    pub state: LimitState,
    /// A legal entity: the excess is taxed at the double rate (п. 293.5 ПКУ, п. 293.8 пп. 3
    /// абз. 2), not at 15 %.
    pub legal: bool,
    /// How the excess is taxed, in words with the norm («за ставкою 15 % (п. 293.4 ПКУ)»).
    pub rate_text: &'static str,
    /// The tax on the excess at that rate, to the kopeck. `None` if not computed (the rate of the
    /// status is not one of п. 293.3).
    pub excess_tax: Option<Amount>,
    /// The excess in the months of the military service ([`mobilized_excess_text`]).
    pub mobilized: Option<String>,
    /// The last day for the application after the excess: the day set by the norm
    /// `fop.limit_excess_application_day` in the month after the quarter of the excess (п. 293.8
    /// ПКУ). `None` if there is no version of the norm on the day of the excess.
    pub apply_by: Option<Date>,
    /// Whether the transition after the excess is registered: a status from a day after the excess,
    /// up to the day of the transition, that is not the single tax of the same group (a «Податковий
    /// статус» document with the transition, or with the group of the application).
    pub transition_registered: bool,
}

/// The limit facts of the year of `to`, as of `to` ([`LimitFacts`]).
pub fn limit_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    t: &Timeline,
    to: Date,
) -> Result<LimitFacts> {
    let year = Year::of(to);
    let rates = YearRates::load(ctx, year)?;
    let state = limit_state(ctx, org, t, &rates, year, to)?;
    let legal = crate::model::status::org_kind(ctx, org)? == engine::core_catalogs::OrgKind::Legal;
    let rate_text = crate::registers::fop_income::excess_rate_text(ctx, org)?;
    // With no group limit, nothing is over it.
    let over = match state.limit {
        Some(l) => (state.income - l).max_of(Amount::ZERO),
        None => Amount::ZERO,
    };
    let excess_tax = if legal {
        // The double rate of п. 293.3, from the status on the day of the excess.
        let status = state
            .exceeded_on
            .and_then(|d| t.single_on(d).map(OnDate::into_value))
            .or(t.single_on(to).map(OnDate::into_value));
        match status.and_then(|s| s.rate) {
            Some(ThirdGroupRate::Three) => Some(YearRates::double_tax(over, rates.rate_vat)),
            Some(ThirdGroupRate::Five) => Some(YearRates::double_tax(over, rates.rate_novat)),
            Some(ThirdGroupRate::Two) | None => None,
        }
    } else {
        Some(YearRates::tax(over, rates.rate_excess))
    };
    let mobilized = mobilized_excess_text(&state, &rates, rate_text);
    let apply_by = match (state.exceeded_on, state.transition_on) {
        (Some(on), Some(transition)) => match FOP_LIMIT_EXCESS_APPLICATION_DAY.on(ctx, on)? {
            Some(day) => Some(
                Date::from_ymd_opt(
                    chrono::Datelike::year(&transition),
                    chrono::Datelike::month(&transition),
                    day,
                )
                .ok_or_else(|| {
                    Error::internal(format!(
                        "норма «{}»: числа {day} немає в місяці {}",
                        FOP_LIMIT_EXCESS_APPLICATION_DAY.code(),
                        Period::of(transition).label_ua()
                    ))
                })?,
            ),
            None => None,
        },
        _ => None,
    };
    let transition_registered = match (state.exceeded_on, state.transition_on, state.group) {
        (Some(on), Some(transition), Some(group)) => t.records.iter().any(|s| {
            s.valid_from > on
                && s.valid_from <= transition
                && !(s.is_single() && s.group.map(Group::number) == Some(group))
        }),
        _ => false,
    };
    Ok(LimitFacts {
        state,
        legal,
        rate_text,
        excess_tax,
        mobilized,
        apply_by,
        transition_registered,
    })
}

/// The facts the state of the limit is judged by on a day ([`current_facts`]).
#[derive(Debug, Clone, PartialEq)]
pub struct CurrentFacts {
    pub facts: LimitFacts,
    /// The facts come from the year before the day, read on its last day (this date): its excess is
    /// not followed by a registered transition, and the duty to move does not end on 1 January.
    pub carried_from: Option<Date>,
}

impl CurrentFacts {
    /// The year the facts are of: the year carried from, else the year of `on`.
    pub fn year(&self, on: Date) -> i32 {
        match self.carried_from {
            Some(end) => chrono::Datelike::year(&end),
            None => chrono::Datelike::year(&on),
        }
    }

    /// What the verdict says is wrong. An excess carried over from the year before names that year
    /// («Дохід за 2026 рік …»), because in January «з початку року» would read as the new year.
    pub fn what(&self, v: &LimitVerdict) -> String {
        match self.carried_from {
            Some(end) => v.what_since(&format!("за {} рік", chrono::Datelike::year(&end))),
            None => v.what(),
        }
    }
}

/// The facts of the limit state on `on`: the income of the year of `on` from 1 January, unless the
/// year before has an excess whose transition is not registered and whose application day is known.
/// Such an excess remains the state: the payer must move to the other system from the first day of
/// the month after the quarter of the excess, the application is due by the 20th of the next month
/// (п. 293.8, пп. 298.2.3 ПКУ), and the duty does not end on 1 January (for an excess in the fourth
/// quarter, the application is due in January). The signal «Ліміт доходу» and the review
/// `fop.income_limit_use` of the panel share this one reading.
pub fn current_facts(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    t: &Timeline,
    on: Date,
) -> Result<CurrentFacts> {
    let last_year_end =
        Date::from_ymd_opt(chrono::Datelike::year(&on), 1, 1).and_then(|d| d.pred_opt());
    if let Some(end) = last_year_end {
        let last = limit_facts(ctx, org, t, end)?;
        if last.state.exceeded_on.is_some()
            && last.state.limit.is_some()
            && last.state.group.is_some()
            && !last.transition_registered
            && last.apply_by.is_some()
        {
            return Ok(CurrentFacts {
                facts: last,
                carried_from: Some(end),
            });
        }
    }
    Ok(CurrentFacts {
        facts: limit_facts(ctx, org, t, on)?,
        carried_from: None,
    })
}

/// What the limit of a year says at a date ([`verdict`]).
#[derive(Debug, Clone, PartialEq)]
pub enum LimitVerdict {
    /// The income from 1 January is over the limit and the transition is not registered. This is
    /// not a violation but an event with a deadline (п. 293.8, пп. 298.2.3 ПКУ): a warning until
    /// the application day, after which the core makes it an error.
    Exceeded {
        group: u8,
        limit: Amount,
        income: Amount,
        /// The income over the limit.
        excess: Amount,
        exceeded_on: Date,
        /// The first day of the month after the quarter of the excess.
        transition_on: Date,
        apply_by: Option<Date>,
        legal: bool,
        rate_text: &'static str,
        excess_tax: Option<Amount>,
        mobilized: Option<String>,
    },
    /// The share of the limit used reached the setting «Попереджати про наближення до ліміту
    /// доходу».
    Near {
        group: u8,
        limit: Amount,
        income: Amount,
        share: Percent,
        warn_from: Percent,
    },
}

/// The verdict on the limit: an excess not followed by a registered transition, otherwise a share
/// of the limit from `warn_from` up. `None` means nothing to say (no group, no limit, below the
/// share, or the transition is registered). The rule `fop.income_limit` and the review
/// `fop.income_limit_use` share this one condition.
pub fn verdict(f: &LimitFacts, warn_from: Percent) -> Option<LimitVerdict> {
    let st = &f.state;
    let (Some(group), Some(limit), Some(share)) = (st.group, st.limit, st.share_percent()) else {
        return None;
    };
    if f.transition_registered {
        return None;
    }
    if let Some(exceeded_on) = st.exceeded_on {
        return Some(LimitVerdict::Exceeded {
            group,
            limit,
            income: st.income,
            excess: (st.income - limit).max_of(Amount::ZERO),
            exceeded_on,
            transition_on: st
                .transition_on
                .unwrap_or_else(|| calendar::next_quarter_start(exceeded_on)),
            apply_by: f.apply_by,
            legal: f.legal,
            rate_text: f.rate_text,
            excess_tax: f.excess_tax,
            mobilized: f.mobilized.clone(),
        });
    }
    (share >= warn_from).then_some(LimitVerdict::Near {
        group,
        limit,
        income: st.income,
        share,
        warn_from,
    })
}

/// A percent with a decimal comma, as the amounts beside it: «98,11».
fn percent_ua(p: Percent) -> String {
    // The scale of the value as computed: the share has two decimals (83,10), a setting none (80).
    p.value().to_string().replace('.', ",")
}

/// A date of a text: «20.01.2027».
fn day_ua(d: Date) -> String {
    d.format("%d.%m.%Y").to_string()
}

impl LimitVerdict {
    /// What is wrong.
    pub fn what(&self) -> String {
        self.what_since("з початку року")
    }

    /// What is wrong, the income named by `since` («з початку року», «за 2026 рік»).
    fn what_since(&self, since: &str) -> String {
        let money = engine::format::amount;
        match self {
            LimitVerdict::Exceeded {
                group,
                limit,
                income,
                excess,
                exceeded_on,
                ..
            } => format!(
                "Дохід {since} {} грн перевищив ліміт групи {group} {} грн {} на {} грн",
                money(*income),
                money(*limit),
                day_ua(*exceeded_on),
                money(*excess)
            ),
            LimitVerdict::Near {
                group,
                limit,
                income,
                share,
                ..
            } => format!(
                "Використано {} % ліміту доходу групи {group}: {} грн з {} грн, залишок {} грн",
                percent_ua(*share),
                money(*income),
                money(*limit),
                money(*limit - *income)
            ),
        }
    }

    /// Why: the consequences by the law.
    pub fn why(&self) -> String {
        match self {
            LimitVerdict::Exceeded {
                group,
                excess,
                transition_on,
                rate_text,
                excess_tax,
                mobilized,
                ..
            } => {
                let taxed = match (mobilized, excess_tax) {
                    // The excess in the months of the service is not charged (п. 25 підрозд. 10
                    // розд. XX ПКУ); the text names the position of ДПС.
                    (Some(t), _) => t.clone(),
                    (None, Some(tax)) => format!(
                        "Сума перевищення {} грн оподатковується {rate_text}: {} грн.",
                        engine::format::amount(*excess),
                        engine::format::amount(*tax)
                    ),
                    (None, None) => format!(
                        "Сума перевищення {} грн оподатковується {rate_text}.",
                        engine::format::amount(*excess)
                    ),
                };
                // Under пп. 298.2.3 ПКУ group 3 moves to the other taxes (пп. 3); groups 1 and 2
                // move to the general system unless they apply for a higher group (пп. 1).
                let (advice, norm) = if *group == 3 {
                    (
                        "перейти на загальну систему оподаткування",
                        "пп. 3 пп. 298.2.3 ПКУ",
                    )
                } else {
                    (
                        "перейти до вищої групи (за заявою) або на загальну систему",
                        "пп. 1 пп. 298.2.3 ПКУ",
                    )
                };
                format!(
                    "{taxed} З {} ви зобов'язані {advice} ({norm})",
                    day_ua(*transition_on)
                )
            }
            LimitVerdict::Near {
                share, warn_from, ..
            } => format!(
                "Наростаючий дохід з початку року — {} % граничного обсягу групи (п. 291.4 ПКУ); попередження — з {} % (налаштування «{}»)",
                percent_ua(*share),
                percent_ua(*warn_from),
                setting_name()
            ),
        }
    }

    /// What to do, by group: groups 1 and 2 may apply for a higher group or leave the simplified
    /// system; group 3 (a FOP or a legal entity) has no group to change to, only the transition to
    /// the other taxes.
    pub fn fix(&self) -> String {
        match self {
            LimitVerdict::Exceeded {
                group,
                transition_on,
                apply_by,
                ..
            } => {
                let by = apply_by
                    .map(|d| format!("Не пізніше {} подайте", day_ua(d)))
                    .unwrap_or_else(|| "Подайте".to_string());
                let t = day_ua(*transition_on);
                match group {
                    1 | 2 => {
                        let to = if *group == 1 {
                            "групи 2 чи 3"
                        } else {
                            "групи 3"
                        };
                        format!(
                            "{by} заяву про перехід до {to} або про відмову від спрощеної системи оподаткування (п. 293.8 ПКУ); без заяви з {t} — загальна система (пп. 1 пп. 298.2.3 ПКУ). Оформіть документ «Податковий статус» з {t}"
                        )
                    }
                    _ => format!(
                        "{by} заяву про відмову від спрощеної системи оподаткування (п. 293.8 ПКУ) і оформіть документ «Податковий статус» з переходом на загальну систему з {t}"
                    ),
                }
            }
            LimitVerdict::Near { .. } => {
                "Сплануйте надходження або перехід до іншої групи з наступного кварталу".to_string()
            }
        }
    }

    /// The last day it is a warning: the application day of an excess.
    pub fn deadline(&self) -> Option<Date> {
        match self {
            LimitVerdict::Exceeded { apply_by, .. } => *apply_by,
            LimitVerdict::Near { .. } => None,
        }
    }

    /// The size: the excess, or the income near the limit.
    pub fn magnitude(&self) -> Amount {
        match self {
            LimitVerdict::Exceeded { excess, .. } => *excess,
            LimitVerdict::Near { income, .. } => *income,
        }
    }
}

/// The name of the warning setting as the accountant sees it in the settings, without its unit
/// («Попереджати про наближення до ліміту доходу»).
fn setting_name() -> &'static str {
    let label = INCOME_LIMIT_WARNING_PERCENT.def().label;
    match label.split_once(", %") {
        Some((name, _)) => name,
        None => label,
    }
}

/// Warnings for a posted receipt of money that is income in the book. Either the income from 1
/// January exceeds the limit of the group, so the excess is taxed at 15 % (a legal entity at the
/// double rate, п. 293.4, 293.5 ПКУ) and the transition is mandatory from the next quarter
/// (пп. 298.2.3 ПКУ); or the limit is used up to the share set by
/// `fop.income_limit_document_warning_percent` (90 % by default). The extension
/// `crate::extensions::money_receipts::IncomeLimitWarning` shows them with the receipt on money
/// receipts (bank and cash, the `Cap::MoneyReceipt` capabilities).
pub fn receipt_warnings(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Vec<Notice>> {
    let mut w = Vec::new();
    if !doc.is_posted() {
        return Ok(w);
    }
    let mut income_here = false;
    for m in income::income_rows(ctx, &doc.org, doc.date, doc.date)? {
        income_here |= m.recorder_id == doc.id && income::signed_income(&m)?.is_positive();
    }
    if !income_here {
        return Ok(w);
    }
    let t = Timeline::load(ctx, &doc.org)?;
    let year = Year::of(doc.date);
    let rates = YearRates::load(ctx, year)?;
    let st = limit_state(ctx, &doc.org, &t, &rates, year, doc.date)?;
    let (Some(limit), Some(g)) = (st.limit, st.group) else {
        return Ok(w);
    };
    let money = kernel::format_amount_ua;
    let warn_from = INCOME_LIMIT_DOCUMENT_WARNING_PERCENT.get_in_check(ctx)?;
    if st.income > limit
        && let Some(text) = mobilized_excess_text(&st, &rates, "за ставкою 15 % (п. 293.4 ПКУ)")
    {
        let transition = st
            .transition_on
            .map(|d| {
                format!(
                    " З {} — обов'язковий перехід (пп. 3 пп. 298.2.3 ПКУ)",
                    d.format("%d.%m.%Y")
                )
            })
            // saturate: a structure of ids, dates and texts always serializes
            .unwrap_or_default();
        w.push(Notice::new(
            FopNotice::IncomeLimitExceeded,
            format!(
                "Дохід з початку року {} грн перевищує ліміт групи {g} {} грн на {} грн. {text}{transition}",
                money(st.income),
                money(limit),
                money(st.income - limit)
            ),
        )
        .at("amount"));
    } else if st.income > limit {
        let rate = crate::registers::fop_income::excess_rate_text(ctx, &doc.org)?;
        let transition = st
            .transition_on
            .map(|d| {
                format!(
                    "; з {} — обов'язковий перехід (пп. 298.2.3 ПКУ)",
                    d.format("%d.%m.%Y")
                )
            })
            // saturate: a structure of ids, dates and texts always serializes
            .unwrap_or_default();
        w.push(Notice::new(
            FopNotice::IncomeLimitExceeded,
            format!(
                "Дохід з початку року {} грн перевищує ліміт групи {g} {} грн на {} грн: сума перевищення оподатковується {rate}{transition}",
                money(st.income),
                money(limit),
                money(st.income - limit)
            ),
        )
        .at("amount"));
    } else if st.share_percent().is_some_and(|s| s >= warn_from) {
        w.push(Notice::new(
            FopNotice::IncomeLimitNear,
            format!(
                "Використано {} % ліміту доходу групи {g}: до перевищення лишилося {} грн (п. 291.4 ПКУ)",
                // saturate: a blank share shows 0
                st.share.unwrap_or_default().to_string().replace('.', ","),
                money(limit - st.income)
            ),
        )
        .at("amount"));
    }
    Ok(w)
}
