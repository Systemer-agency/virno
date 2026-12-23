//! Rent for special water use (ст. 255 ПКУ). A quarter of додаток 5 до J0800108 is computed
//! cumulatively from the beginning of the year (пп. 255.11.1 ПКУ). The volume above the permit's
//! annual limit is charged at five times the rate (пп. 255.11.13). Only one coefficient of р.
//! 10.1–10.3 applies (0,005 for ТЕС, п. 255.6; 0,3 for housing and utility enterprises, п. 255.7; 2
//! without measuring equipment, пп. 255.11.10). The rent within the limit is an expense; the rent
//! above it goes to another account (пп. 255.11.20):
//!
//! ```text
//! р. 11 = round2((у межах × ставка + понад × ставка × 5) × коефіцієнт / V)
//!         (V — одиниця ставки: 100 м³; напої — 1 м³; рибництво — 10 000 м³; примітка 16)
//! р. 13 = р. 11 − р. 11 попереднього кварталу
//! у межах ліміту (витрати) = round2((у межах − у межах до кварталу) × ставка × коефіцієнт / V)
//! ```

use engine::prelude::*;
use kernel::{Exact, Rounding};

use super::units::{CubicMeters, WaterRate, int};

/// A coefficient of р. 10.1–10.3 додатка 5: only one applies to a calculation (р. 11 — «р. 10.1,
/// або р. 10.2, або р. 10.3»).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaterCoefficient {
    /// р. 10.1: thermal power plants with once-through water supply (п. 255.6 ПКУ).
    Thermal,
    /// р. 10.2: housing and utility enterprises (п. 255.7 ПКУ).
    Housing,
    /// р. 10.3: without measuring equipment where it can be installed (пп. 255.11.10).
    NoMeter,
}

/// The rate of a calculation: its number, the unit of the rate V (м³) and the coefficient of
/// р. 10.1–10.3 with its value, if any.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaterPricing {
    pub rate: WaterRate,
    pub divisor: u32,
    pub coefficient: Option<(WaterCoefficient, Exact)>,
}

impl WaterPricing {
    /// The coefficient of р. 10.1–10.3; without one the rent is not multiplied (× 1).
    fn factor(&self) -> Exact {
        match self.coefficient {
            Some((_, k)) => k,
            None => int(1),
        }
    }

    fn divisor(&self) -> Exact {
        int(i64::from(self.divisor))
    }
}

/// The calculation of a quarter from the beginning of the year (додаток 5 до J0800108).
#[derive(Debug, Clone, PartialEq)]
pub struct WaterCalc {
    pub pricing: WaterPricing,
    pub limit: Option<CubicMeters>,
    pub cumulative: CubicMeters,
    pub within: CubicMeters,
    pub over: CubicMeters,
    /// The multiplier of the rate above the limit (5, пп. 255.11.13 ПКУ).
    pub multiplier: Exact,
    /// р. 11: from the beginning of the year.
    pub cumulative_amount: Amount,
    /// р. 12: р. 11 of the previous quarter.
    pub previous_amount: Amount,
    /// р. 13 = р. 11 − р. 12.
    pub amount: Amount,
    /// The part of р. 13 within the limit (an expense) and above it.
    pub within_amount: Amount,
    pub over_amount: Amount,
}

/// Computes a quarter: `before` is the м³ taken earlier in the year, `previous_amount` is р. 11 of
/// the previous quarter, `volume` is the м³ taken in this quarter, and `limit` is the permit's
/// annual limit. With `None` (no limit set), the whole volume is within the limit; with zero (no
/// permit), the whole volume is above it (пп. 255.11.15).
pub fn calc(
    pricing: WaterPricing,
    multiplier: Exact,
    before: CubicMeters,
    previous_amount: Amount,
    volume: CubicMeters,
    limit: Option<CubicMeters>,
) -> WaterCalc {
    let cumulative = before + volume;
    // saturate: without a limit the whole volume is within it
    let cap = limit.unwrap_or(cumulative);
    let within = cumulative.min(cap);
    let over = cumulative - within;
    let (rate, factor, divisor) = (pricing.rate, pricing.factor(), pricing.divisor());
    // р. 11 = ((р. 8.1 × р. 9) + (р. 8.2 × р. 9) × р. 10.4) × (р. 10.1, або р. 10.2, або р. 10.3) / V
    let cumulative_amount = rate
        .rent(within, over, multiplier, factor, divisor)
        .round(Rounding::Kopeck);
    let amount = cumulative_amount - previous_amount;
    let within_before = before.min(cap);
    let within_amount = rate
        .of(within - within_before, factor, divisor)
        .round(Rounding::Kopeck);
    WaterCalc {
        pricing,
        limit,
        cumulative,
        within,
        over,
        multiplier,
        cumulative_amount,
        previous_amount,
        amount,
        within_amount,
        over_amount: amount - within_amount,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    fn m3(v: Decimal) -> CubicMeters {
        CubicMeters::new(Exact::new(v))
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn kyiv() -> WaterPricing {
        WaterPricing {
            rate: WaterRate::new(Exact::new(dec!(99.50))),
            divisor: 100,
            coefficient: None,
        }
    }

    #[test]
    fn above_the_limit_the_rate_is_five_fold() {
        // A limit of 3 000 м³ with 3 400 м³ taken at 99,50 грн/100 м³: (3 000 × 99,50 + 400 × 99,50
        // × 5) / 100 = 2 985,00 + 1 990,00 = 4 975,00.
        let c = calc(
            kyiv(),
            Exact::new(dec!(5)),
            CubicMeters::ZERO,
            Amount::ZERO,
            m3(dec!(3400)),
            Some(m3(dec!(3000))),
        );
        assert_eq!((c.within, c.over), (m3(dec!(3000)), m3(dec!(400))));
        assert_eq!(c.cumulative_amount, a("4975.00"));
        assert_eq!(c.amount, a("4975.00"));
        assert_eq!(
            (c.within_amount, c.over_amount),
            (a("2985.00"), a("1990.00"))
        );
    }

    #[test]
    fn a_quarter_is_counted_from_the_beginning_of_the_year() {
        // Quarter I: 2 000 м³ → р. 11 = 1 990,00. Quarter II: +1 500 м³ = 3 500 м³ since the
        // beginning of the year: р. 11 = (3 000 × 99,50 + 500 × 99,50 × 5) / 100 = 5 472,50; р. 13
        // = 5 472,50 − 1 990,00 = 3 482,50; within the limit, (3 000 − 2 000) × 99,50 / 100 =
        // 995,00.
        let c = calc(
            kyiv(),
            Exact::new(dec!(5)),
            m3(dec!(2000)),
            a("1990.00"),
            m3(dec!(1500)),
            Some(m3(dec!(3000))),
        );
        assert_eq!(c.cumulative_amount, a("5472.50"));
        assert_eq!(c.amount, a("3482.50"));
        assert_eq!(
            (c.within_amount, c.over_amount),
            (a("995.00"), a("2487.50"))
        );
    }

    #[test]
    fn without_a_permit_the_whole_volume_is_above_the_limit() {
        // пп. 255.11.15: 100 м³ × 99,50 × 5 / 100 = 497,50; 0 within the limit.
        let c = calc(
            kyiv(),
            Exact::new(dec!(5)),
            CubicMeters::ZERO,
            Amount::ZERO,
            m3(dec!(100)),
            Some(CubicMeters::ZERO),
        );
        assert_eq!(c.amount, a("497.50"));
        assert_eq!(c.within_amount, Amount::ZERO);
    }

    #[test]
    fn beverages_are_rated_per_cubic_metre() {
        // пп. 255.5.6: 1 000 м³ підземної води в напоях × 73,73 грн за 1 м³ (V = 1) = 73 730,00
        let drinks = WaterPricing {
            rate: WaterRate::new(Exact::new(dec!(73.73))),
            divisor: 1,
            coefficient: None,
        };
        let c = calc(
            drinks,
            Exact::new(dec!(5)),
            m3(dec!(700)),
            a("51611.00"),
            m3(dec!(300)),
            Some(m3(dec!(1200))),
        );
        assert_eq!(c.cumulative_amount, a("73730.00"));
        assert_eq!(c.amount, a("22119.00"));
    }

    #[test]
    fn without_a_meter_both_parts_are_doubled() {
        // пп. 255.11.10: (8 000 × 99,50 + 2 000 × 99,50 × 5) × 2 / 100 = 35 820,00; within the
        // limit 8 000 × 99,50 × 2 / 100 = 15 920,00, above it 19 900,00.
        let pricing = WaterPricing {
            coefficient: Some((WaterCoefficient::NoMeter, Exact::new(dec!(2)))),
            ..kyiv()
        };
        let c = calc(
            pricing,
            Exact::new(dec!(5)),
            CubicMeters::ZERO,
            Amount::ZERO,
            m3(dec!(10000)),
            Some(m3(dec!(8000))),
        );
        assert_eq!(c.amount, a("35820.00"));
        assert_eq!(
            (c.within_amount, c.over_amount),
            (a("15920.00"), a("19900.00"))
        );
    }

    #[test]
    fn a_housing_enterprise_pays_three_tenths() {
        // п. 255.7: 100 000 × 91,31 × 0,3 / 100 = 27 393,00
        let pricing = WaterPricing {
            rate: WaterRate::new(Exact::new(dec!(91.31))),
            divisor: 100,
            coefficient: Some((WaterCoefficient::Housing, Exact::new(dec!(0.3)))),
        };
        let c = calc(
            pricing,
            Exact::new(dec!(5)),
            CubicMeters::ZERO,
            Amount::ZERO,
            m3(dec!(100000)),
            Some(m3(dec!(500000))),
        );
        assert_eq!(c.amount, a("27393.00"));
    }
}
