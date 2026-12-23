//! Earnings per share (form № 2, section IV; П(С)БО 24 «Прибуток на акцію», наказ Мінфіну від
//! 16.07.2001 № 344). Only joint-stock companies fill it: without the organization's share data the
//! lines are empty.
//!
//! * 2600: average annual number of ordinary shares, `Σ (shares outstanding × days) / days` of the
//!   period; outstanding = issued − bought back (account 45). A split or a consolidation changes
//!   the number for the whole period retrospectively, also one after the balance date up to the
//!   approval of the statements (П(С)БО 24 п. 15).
//! * 2605: adjusted, 2600 + potential ordinary shares (entered by the accountant).
//! * 2610: net profit (loss) per share, `(2350 − 2355 − preferred dividends) / 2600`.
//! * 2615: adjusted net profit per share, `/ 2605`.
//! * 2650: dividends per share, dividends declared in the period / shares outstanding on the date
//!   of the declaration.
//!
//! 2600 and 2605 are numbers of shares; 2610–2650 are hryvnias with kopecks (the header of form 1).
//! Rounding is half away from zero.

use chrono::NaiveDate;
use kernel::{Amount, Exact};
use rust_decimal::RoundingStrategy;
use serde::{Deserialize, Serialize};

use crate::model::forms::EpsLine;

/// Kind of a share capital event.
#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Serialize,
    Deserialize,
    schemars::JsonSchema,
    engine::CodeEnum,
)]
#[schemars(rename = "StatementsShareEventKind")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ShareEventKind {
    /// Shares outstanding at the beginning of the history.
    #[value(code = "OPENING")]
    Opening,
    #[value(code = "ISSUE")]
    Issue,
    #[value(code = "BUYBACK")]
    Buyback,
    #[value(code = "RESALE")]
    Resale,
    #[value(code = "CANCEL")]
    Cancel,
    /// Split: `qty` new shares for one old.
    #[value(code = "SPLIT")]
    Split,
    /// Consolidation: one new share for `qty` old.
    #[value(code = "CONSOLIDATION")]
    Consolidation,
}

/// A share capital event (register `share_capital_events`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(rename = "StatementsShareEvent")]
#[serde(rename_all = "camelCase")]
pub struct ShareEvent {
    pub date: NaiveDate,
    pub kind: ShareEventKind,
    /// Number of shares (the factor for a split or a consolidation).
    pub qty: i64,
}

/// A number of ordinary shares: whole for the events of the register, fractional for an average
/// before it is rounded (lines 2600, 2605). It is not an amount, since shares and hryvnias do not
/// mix; an amount per share is [`PerShare::of`].
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct Shares(Exact);

impl Shares {
    pub const ZERO: Shares = Shares(Exact::ZERO);

    /// The shares of an event or of a setting (a whole number).
    pub fn of(n: i64) -> Shares {
        Shares(Exact::new(n.into()))
    }

    /// The number as a decimal (the XML, the views).
    pub fn decimal(self) -> rust_decimal::Decimal {
        self.0.decimal()
    }

    /// Rounded to whole shares, half away from zero (lines 2600, 2605).
    pub fn whole(self) -> Shares {
        Shares(Exact::new(self.0.decimal().round_dp_with_strategy(
            0,
            RoundingStrategy::MidpointAwayFromZero,
        )))
    }

    /// The number restated by the factor of the splits and consolidations.
    pub fn restated(self, f: ShareFactor) -> Shares {
        Shares(self.0 * f.0)
    }

    /// The number after a split: `n` new shares for one old.
    fn split(self, n: i64) -> Shares {
        Shares(self.0 * Exact::new(n.into()))
    }

    /// The number after a consolidation: one new share for `n` old.
    fn consolidated(self, n: i64) -> Shares {
        // saturate: a consolidation of 0 shares into one is rejected on input, so the number stays
        Shares(self.0.checked_div(Exact::new(n.into())).unwrap_or(self.0))
    }

    /// The average of share-days over `days` days.
    fn average(self, days: i64) -> Shares {
        Shares(
            self.0
                .checked_div(Exact::new(days.into()))
                // saturate: a period without days has no average
                .unwrap_or(Exact::ZERO),
        )
    }

    fn is_positive(self) -> bool {
        self > Shares::ZERO
    }
}

impl std::fmt::Display for Shares {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

impl std::ops::Add for Shares {
    type Output = Shares;
    fn add(self, o: Shares) -> Shares {
        Shares(self.0 + o.0)
    }
}

impl std::ops::AddAssign for Shares {
    fn add_assign(&mut self, o: Shares) {
        self.0 += o.0;
    }
}

impl std::ops::SubAssign for Shares {
    fn sub_assign(&mut self, o: Shares) {
        self.0 -= o.0;
    }
}

impl std::ops::Neg for Shares {
    type Output = Shares;
    fn neg(self) -> Shares {
        Shares(-self.0)
    }
}

impl std::iter::Sum for Shares {
    fn sum<I: Iterator<Item = Shares>>(iter: I) -> Shares {
        Shares(iter.map(|s| s.0).sum())
    }
}

/// The factor of the splits (`× n`) and consolidations (`÷ n`) of shares (П(С)БО 24 п. 15).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(transparent)]
pub struct ShareFactor(Exact);

impl ShareFactor {
    /// No split, no consolidation.
    pub fn one() -> ShareFactor {
        ShareFactor(Exact::new(1.into()))
    }

    /// A split: `n` new shares for one old.
    fn split(self, n: i64) -> ShareFactor {
        ShareFactor(self.0 * Exact::new(n.into()))
    }

    /// A consolidation: one new share for `n` old.
    fn consolidation(self, n: i64) -> ShareFactor {
        // saturate: a consolidation of 0 shares into one is rejected on input, so the factor stays
        ShareFactor(self.0.checked_div(Exact::new(n.into())).unwrap_or(self.0))
    }
}

/// Hryvnias with kopecks per share (lines 2610, 2615, 2650): an amount over a number of shares,
/// rounded half away from zero to kopecks.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct PerShare(Exact);

impl PerShare {
    /// `amount / shares` to kopecks; zero if there are no shares.
    pub fn of(amount: Exact, shares: Shares) -> PerShare {
        // saturate: with no shares, the amount per share is zero (П(С)БО 24)
        PerShare(kop(amount.checked_div(shares.0).unwrap_or(Exact::ZERO)))
    }

    /// The value as a decimal (the views).
    pub fn decimal(self) -> rust_decimal::Decimal {
        self.0.decimal()
    }

    /// An amount per share not yet rounded.
    fn exact(amount: Exact, shares: Shares) -> Exact {
        // saturate: with no shares, the amount per share is zero (П(С)БО 24)
        amount.checked_div(shares.0).unwrap_or(Exact::ZERO)
    }
}

impl std::fmt::Display for PerShare {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Display::fmt(&self.0, f)
    }
}

/// Factor of the splits and consolidations dated after `date` (or on it, when `inclusive`) up
/// to `end`, applied retrospectively to the numbers before them.
fn later_factor(
    events: &[ShareEvent],
    date: NaiveDate,
    end: NaiveDate,
    inclusive: bool,
) -> ShareFactor {
    let mut f = ShareFactor::one();
    for e in events {
        let after = if inclusive {
            e.date >= date
        } else {
            e.date > date
        };
        if after && e.date <= end && e.qty > 0 {
            f = match e.kind {
                ShareEventKind::Split => f.split(e.qty),
                ShareEventKind::Consolidation => f.consolidation(e.qty),
                // The events that change the number, not the factor.
                ShareEventKind::Opening
                | ShareEventKind::Issue
                | ShareEventKind::Buyback
                | ShareEventKind::Resale
                | ShareEventKind::Cancel => f,
            };
        }
    }
    f
}

/// Shares outstanding at the end of `date` (before the retrospective factor).
pub fn outstanding(events: &[ShareEvent], date: NaiveDate) -> Shares {
    let mut sorted: Vec<&ShareEvent> = events.iter().filter(|e| e.date <= date).collect();
    sorted.sort_by_key(|e| e.date);
    let mut n = Shares::ZERO;
    for e in sorted {
        let q = Shares::of(e.qty);
        match e.kind {
            ShareEventKind::Opening | ShareEventKind::Issue | ShareEventKind::Resale => n += q,
            ShareEventKind::Buyback | ShareEventKind::Cancel => n -= q,
            ShareEventKind::Split if e.qty > 0 => n = n.split(e.qty),
            ShareEventKind::Consolidation if e.qty > 0 => n = n.consolidated(e.qty),
            // A split or a consolidation without a factor changes nothing.
            ShareEventKind::Split | ShareEventKind::Consolidation => {}
        }
    }
    n
}

/// How much an event changes the number of shares on the day it is dated (a split and a
/// consolidation change it by the factor instead, [`later_factor`]).
fn change_of(e: &ShareEvent) -> Shares {
    match e.kind {
        ShareEventKind::Opening | ShareEventKind::Issue | ShareEventKind::Resale => {
            Shares::of(e.qty)
        }
        ShareEventKind::Buyback | ShareEventKind::Cancel => -Shares::of(e.qty),
        ShareEventKind::Split | ShareEventKind::Consolidation => Shares::ZERO,
    }
}

/// The unrounded average number of ordinary shares for `from..=to` (line 2600). Shares issued on a
/// day are outstanding from that day (П(С)БО 24, п. 6: 01.07 → 184 days of 365). Splits and
/// consolidations up to `restate_to` (the approval of the statements) apply retrospectively,
/// including those after the balance date, and to the column of the previous year too (П(С)БО 24,
/// п. 15: the reporting and the previous years are restated, with the events after the balance
/// date).
pub fn weighted_average(
    events: &[ShareEvent],
    from: NaiveDate,
    to: NaiveDate,
    restate_to: NaiveDate,
) -> Shares {
    let days = (to - from).num_days() + 1;
    if days <= 0 {
        return Shares::ZERO;
    }
    let mut total = Shares::ZERO;
    let mut d = from;
    while d <= to {
        // Shares outstanding during day `d` = after the events of the day before
        // saturate: the day before a day of the books exists.
        let n = outstanding(events, d.pred_opt().unwrap_or(d))
            + events
                .iter()
                .filter(|e| e.date == d)
                .map(change_of)
                .sum::<Shares>();
        total += n.restated(later_factor(events, d, restate_to.max(to), true));
        d = match d.succ_opt() {
            Some(x) => x,
            None => break,
        };
    }
    total.average(days)
}

/// Values of section IV.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EarningsPerShare {
    /// 2600 (whole shares, rounded), with the exact average.
    pub average: Shares,
    pub average_exact: Shares,
    pub adjusted: Shares,
    /// 2610, 2615, 2650 — hryvnias with kopecks.
    pub per_share: PerShare,
    pub adjusted_per_share: PerShare,
    pub dividends_per_share: PerShare,
}

impl EarningsPerShare {
    /// The value of a line of section IV. A code that is not one of its lines (an edition with its
    /// own line) shows the dividends per share, which are the last line of the section.
    pub fn value_of(&self, code: &str) -> rust_decimal::Decimal {
        match EpsLine::of(code) {
            Some(EpsLine::AverageShares) => self.average.decimal(),
            Some(EpsLine::AdjustedShares) => self.adjusted.decimal(),
            Some(EpsLine::PerShare) => self.per_share.decimal(),
            Some(EpsLine::AdjustedPerShare) => self.adjusted_per_share.decimal(),
            Some(EpsLine::DividendsPerShare) | None => self.dividends_per_share.decimal(),
        }
    }

    /// The number of decimals that the form prints for a line of section IV.
    pub fn decimals_of(code: &str) -> u32 {
        // saturate: a line outside section IV gets two decimals
        EpsLine::of(code).map_or(2, EpsLine::decimals)
    }
}

/// Half away from zero to kopecks (П(С)БО 24: hryvnias with kopecks), keeping the scale of
/// a value with fewer digits.
fn kop(d: Exact) -> Exact {
    Exact::new(
        d.decimal()
            .round_dp_with_strategy(2, RoundingStrategy::MidpointAwayFromZero),
    )
}

/// The inputs of section IV; see [`compute`].
#[derive(Debug, Clone, Copy)]
pub struct EpsInputs<'a> {
    pub events: &'a [ShareEvent],
    pub from: NaiveDate,
    pub to: NaiveDate,
    pub restate_to: NaiveDate,
    pub net_result: Amount,
    pub dividends: &'a [(NaiveDate, Amount)],
    pub potential: Shares,
    pub preferred: Amount,
}

/// Computes section IV for `from..=to`. `restate_to` is the approval of the statements (not earlier
/// than the end of the reporting period): the splits and consolidations up to it, including those
/// after the balance date, restate the numbers of `from..=to` (П(С)БО 24, п. 15). `net_result` is
/// 2350 − 2355; `dividends` are the `(date, amount)` pairs of the dividends on ordinary shares
/// declared in the period; `potential` are the potential ordinary shares; `preferred` are the
/// dividends on preferred shares. Anti-dilutive potential shares (those that would increase the
/// profit or decrease the loss per share) are left out of 2605 and 2615 (П(С)БО 24, п. 13).
pub fn compute(i: &EpsInputs<'_>) -> Option<EarningsPerShare> {
    let EpsInputs {
        events,
        from,
        to,
        restate_to,
        net_result,
        dividends,
        potential,
        preferred,
    } = *i;
    let restate_to = restate_to.max(to);
    let exact = weighted_average(events, from, to, restate_to);
    if !exact.is_positive() {
        return None;
    }
    let profit = Exact::from(net_result - preferred);
    // п. 13: potential shares are dilutive only when they decrease the profit per share (a loss
    // per share they would decrease is anti-dilutive)
    let potential = if profit < Exact::ZERO {
        Shares::ZERO
    } else {
        potential
    };
    let adjusted_exact = exact + potential;
    let dps: Exact = dividends
        .iter()
        .filter_map(|(d, a)| {
            let n = outstanding(events, *d).restated(later_factor(events, *d, restate_to, false));
            n.is_positive().then(|| PerShare::exact(Exact::from(*a), n))
        })
        .sum();
    Some(EarningsPerShare {
        average: exact.whole(),
        average_exact: exact,
        adjusted: adjusted_exact.whole(),
        per_share: PerShare::of(profit, exact),
        adjusted_per_share: PerShare::of(profit, adjusted_exact),
        dividends_per_share: PerShare(kop(dps)),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    /// A worked example.
    #[test]
    fn fs5_earnings_per_share() {
        let ev = vec![
            ShareEvent {
                date: d("2025-12-31"),
                kind: ShareEventKind::Opening,
                qty: 1_000_000,
            },
            ShareEvent {
                date: d("2026-07-01"),
                kind: ShareEventKind::Issue,
                qty: 200_000,
            },
        ];
        // (1 000 000 × 365 + 200 000 × 184) / 365 = 401 800 000 / 365 = 1 100 821,917…
        let w = weighted_average(&ev, d("2026-01-01"), d("2026-12-31"), d("2026-12-31"));
        assert_eq!(
            w.decimal().round_dp_with_strategy(3, kernel::ROUNDING),
            dec!(1100821.918),
            "exact average {w}"
        );
        let e = compute(&EpsInputs {
            events: &ev,
            from: d("2026-01-01"),
            to: d("2026-12-31"),
            restate_to: d("2026-12-31"),
            net_result: Amount::new(dec!(51157.88)),
            dividends: &[(d("2026-10-15"), Amount::new(dec!(40000)))],
            potential: Shares::ZERO,
            preferred: Amount::ZERO,
        })
        .unwrap();
        assert_eq!(e.average.decimal(), dec!(1100822));
        assert_eq!(e.adjusted.decimal(), dec!(1100822));
        // 51 157,88 / 1 100 821,917 = 0,0465 → 0,05
        assert_eq!(e.per_share.decimal(), dec!(0.05));
        assert_eq!(e.adjusted_per_share.decimal(), dec!(0.05));
        // 40 000,00 / 1 200 000 = 0,0333 → 0,03
        assert_eq!(e.dividends_per_share.decimal(), dec!(0.03));
    }

    #[test]
    fn buyback_and_split() {
        let ev = vec![
            ShareEvent {
                date: d("2025-12-31"),
                kind: ShareEventKind::Opening,
                qty: 1000,
            },
            ShareEvent {
                date: d("2026-01-01"),
                kind: ShareEventKind::Buyback,
                qty: 100,
            },
            ShareEvent {
                date: d("2026-12-01"),
                kind: ShareEventKind::Split,
                qty: 2,
            },
        ];
        // 900 shares all year, split 1:2 applied retrospectively → 1 800
        assert_eq!(
            weighted_average(&ev, d("2026-01-01"), d("2026-12-31"), d("2026-12-31")).decimal(),
            dec!(1800)
        );
        // п. 15: the previous year is restated by the split of the reporting year
        assert_eq!(
            weighted_average(&ev, d("2025-01-01"), d("2025-12-31"), d("2026-12-31")).decimal(),
            dec!(2000) / dec!(365)
        );
        assert_eq!(outstanding(&ev, d("2026-12-31")).decimal(), dec!(1800));
        assert!(
            compute(&EpsInputs {
                events: &[],
                from: d("2026-01-01"),
                to: d("2026-12-31"),
                restate_to: d("2026-12-31"),
                net_result: Amount::new(dec!(1)),
                dividends: &[],
                potential: Shares::ZERO,
                preferred: Amount::ZERO
            })
            .is_none()
        );
    }

    #[test]
    fn potential_shares_are_anti_dilutive_for_a_loss() {
        let ev = vec![ShareEvent {
            date: d("2025-12-31"),
            kind: ShareEventKind::Opening,
            qty: 1000,
        }];
        let e = compute(&EpsInputs {
            events: &ev,
            from: d("2026-01-01"),
            to: d("2026-12-31"),
            restate_to: d("2026-12-31"),
            net_result: Amount::new(dec!(-500)),
            dividends: &[],
            potential: Shares::of(1000),
            preferred: Amount::ZERO,
        })
        .unwrap();
        // Under п. 13, −500 / 2 000 = −0,25 would decrease the loss per share of −0,50, so it is
        // excluded.
        assert_eq!(e.per_share.decimal(), dec!(-0.5));
        assert_eq!(e.adjusted_per_share.decimal(), dec!(-0.5));
        assert_eq!(e.adjusted.decimal(), dec!(1000));
    }
}
