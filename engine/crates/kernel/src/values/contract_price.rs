//! The price of a contract, [`ContractPrice`]: an amount the parties agreed on, with or without
//! VAT, and never zero.
//!
//! * **Whether VAT is included is part of the price.** A price is a [`GrossAmount`] («у т. ч. ПДВ»)
//!   or a [`NetAmount`] (without VAT). [`ContractPrice::net_of_vat`] gives the base of VAT and of
//!   straight-line expense or income recognition (п. 188.1 ПКУ: the VAT base is the contract value
//!   without VAT; lease payments are recognized without VAT), so an expense that includes VAT does
//!   not compile where a [`NetAmount`] is expected.
//! * **Neither zero nor negative.** A sale or purchase at a price of 0,00 is a free operation with
//!   its own entries; it has its own type rather than being a `ContractPrice` of zero. The
//!   constructors reject a price that is not above zero; the variants are read through
//!   [`ContractPrice::side`] and cannot be built directly.
//!
//! ```
//! use kernel::{ContractPrice, GrossAmount, PriceSide, Percent, Rounding};
//! let rent = ContractPrice::gross("12000".parse::<GrossAmount>().unwrap()).unwrap();
//! assert_eq!(rent.net_of_vat(Percent::from_int(20), Rounding::Kopeck).to_string(), "10000.00");
//! assert!(matches!(rent.side(), PriceSide::Gross(_)));
//! assert!(ContractPrice::gross(GrossAmount::ZERO).is_err());
//! ```
//!
//! What does not compile (a price built to get around its check):
//!
//! ```compile_fail,E0423
//! use kernel::{ContractPrice, GrossAmount};
//! let _ = ContractPrice(GrossAmount::ZERO);
//! ```
//!
//! ```compile_fail,E0599
//! use kernel::ContractPrice;
//! let _ = ContractPrice::default(); // a price of 0,00 by default
//! ```

use super::arith::{Percent, Rounding};
use super::vat::{GrossAmount, NetAmount, VatSplit};
use super::{ValueError, ValueKind};

/// The side of VAT of a [`ContractPrice`]: what the price is, for an exhaustive `match`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PriceSide {
    /// The price includes VAT.
    Gross(GrossAmount),
    /// The price is without VAT.
    Net(NetAmount),
}

/// The price agreed in a contract: above zero, with or without VAT.
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(transparent)]
pub struct ContractPrice(PriceSide);

impl ContractPrice {
    fn not_positive(amount: crate::Amount) -> ValueError {
        ValueError::new(
            ValueKind::ContractPrice,
            &amount.to_string(),
            format!(
                "Ціна договору має бути більшою за нуль, а не «{}»; безоплатну операцію \
                 оформлюють окремо",
                crate::format_amount_ua(amount)
            ),
        )
    }

    /// A price that includes VAT.
    pub fn gross(amount: GrossAmount) -> Result<Self, ValueError> {
        if amount.is_positive() {
            Ok(ContractPrice(PriceSide::Gross(amount)))
        } else {
            Err(Self::not_positive(amount.amount()))
        }
    }

    /// A price without VAT.
    pub fn net(amount: NetAmount) -> Result<Self, ValueError> {
        if amount.is_positive() {
            Ok(ContractPrice(PriceSide::Net(amount)))
        } else {
            Err(Self::not_positive(amount.amount()))
        }
    }

    /// What the price is.
    pub fn side(self) -> PriceSide {
        self.0
    }

    /// Splits the price into the amount without VAT, the VAT and the amount with VAT at `rate`: VAT
    /// is added on top of a price without VAT and taken out of a price with VAT.
    pub fn split(self, rate: Percent, rounding: Rounding) -> VatSplit {
        match self.0 {
            PriceSide::Gross(g) => g.split_vat(rate, rounding),
            PriceSide::Net(n) => n.with_vat(rate, rounding),
        }
    }

    /// The price without VAT at `rate`: the base of VAT and of straight-line recognition.
    pub fn net_of_vat(self, rate: Percent, rounding: Rounding) -> NetAmount {
        match self.0 {
            PriceSide::Gross(g) => g.split_vat(rate, rounding).net(),
            PriceSide::Net(n) => n,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_price_without_vat_is_its_own_base() {
        let p = ContractPrice::net("10000".parse().unwrap()).unwrap();
        let rate = Percent::from_int(20);
        assert_eq!(p.net_of_vat(rate, Rounding::Kopeck).to_string(), "10000.00");
        assert_eq!(
            p.split(rate, Rounding::Kopeck).gross().to_string(),
            "12000.00"
        );
    }

    #[test]
    fn zero_and_negative_prices_are_refused() {
        let err = ContractPrice::net(NetAmount::ZERO).unwrap_err();
        assert_eq!(err.kind(), ValueKind::ContractPrice);
        assert!(err.message().contains("більшою за нуль"), "{err}");
        assert!(ContractPrice::gross("-1".parse().unwrap()).is_err());
        assert_eq!(
            std::mem::size_of::<ContractPrice>(),
            std::mem::size_of::<PriceSide>()
        );
    }
}
