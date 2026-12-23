//! Environmental tax for the emissions of stationary sources (розділ VIII ПКУ):
//! `Σ Мі × Нпі` separately for every pollutant (п. 249.2 ПКУ); the payer of CO₂ pays
//! only above 500 т a year (п. 240.7, 242.4 ПКУ).

use engine::prelude::*;
use kernel::Rounding;

use super::units::{PerTonne, Tonnes};

/// The tax on `volume` т of a pollutant at `rate` грн/т (п. 249.2 ПКУ).
pub fn amount(volume: Tonnes, rate: PerTonne) -> Amount {
    rate.of(volume).round(Rounding::Kopeck)
}

/// CO₂ of the organization in a year, accumulated document by document: the base of the year is
/// reduced by the threshold (500 т), and a quarter pays for the part above it accumulated since
/// January (п. 242.4 ПКУ (unverified)).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Co2Year {
    accumulated: Tonnes,
    threshold: Tonnes,
}

impl Co2Year {
    /// `before` т emitted in the year before the document.
    pub fn new(before: Tonnes, threshold: Tonnes) -> Self {
        Co2Year {
            accumulated: before,
            threshold,
        }
    }

    fn above(&self) -> Tonnes {
        (self.accumulated - self.threshold).max(Tonnes::ZERO)
    }

    /// Adds `volume` т and gives the tax at `rate` on the part of it above the threshold.
    pub fn taxed(&mut self, volume: Tonnes, rate: PerTonne) -> Amount {
        let before = self.above();
        self.accumulated += volume;
        rate.of(self.above() - before).round(Rounding::Kopeck)
    }

    /// Adds `volume` т; `true` while the year is still within the threshold (not taxed).
    pub fn within(&mut self, volume: Tonnes) -> bool {
        self.accumulated += volume;
        self.accumulated <= self.threshold
    }

    pub fn accumulated(&self) -> Tonnes {
        self.accumulated
    }

    pub fn threshold(&self) -> Tonnes {
        self.threshold
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::Exact;
    use rust_decimal_macros::dec;

    fn t(v: Decimal) -> Tonnes {
        Tonnes::new(Exact::new(v))
    }

    fn rate(v: Decimal) -> PerTonne {
        PerTonne::new(Exact::new(v))
    }

    #[test]
    fn co2_pays_only_for_the_part_above_500_tonnes_of_the_year() {
        // 450 т before the document; +100 т: above 500 т are 50 т × 30 грн = 1 500,00 (п. 242.4);
        // another +20 т are all above the threshold: 20 × 30 = 600,00.
        let rate = rate(dec!(30));
        let mut y = Co2Year::new(t(dec!(450)), t(dec!(500)));
        assert_eq!(y.taxed(t(dec!(100)), rate), "1500.00".parse().unwrap());
        assert_eq!(y.taxed(t(dec!(20)), rate), "600.00".parse().unwrap());
        assert_eq!(y.accumulated(), t(dec!(570)));
        let mut small = Co2Year::new(Tonnes::ZERO, t(dec!(500)));
        assert!(small.within(t(dec!(500))));
        assert!(!small.within(t(dec!(0.001))));
    }

    #[test]
    fn other_pollutants_pay_volume_times_rate() {
        // 0,85 т оксидів азоту × 2 574,43 грн/т = 2 188,2655 → 2 188,27 (п. 243.1, 249.2)
        assert_eq!(
            amount(t(dec!(0.85)), rate(dec!(2574.43))),
            "2188.27".parse().unwrap()
        );
    }
}
