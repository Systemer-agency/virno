//! Customs payments of one row of an import declaration (`trade.customs_declaration`): the customs
//! value is the invoice value in the contract currency at the NBU rate on the declaration date
//! plus the costs included in it (transport, insurance); the import duty is a percentage of the
//! customs value (or an entered amount for specific rates); the VAT base is customs value +
//! duty + excise (ПКУ п. 190.1).

use engine::prelude::*;
use kernel::{CurAmount, FxRate, KernelError, Percent, Rounding, vat_on_net};

/// Amounts of one row of a customs declaration (UAH).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CustomsAmounts {
    /// Invoice value at the rate plus the costs included in the customs value.
    pub customs_value: Amount,
    pub duty: Amount,
    pub excise: Amount,
    /// VAT base: customs value + duty + excise (ПКУ п. 190.1).
    pub base: Amount,
    pub vat: Amount,
}

/// Input of [`compute_customs`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CustomsInput<'a> {
    /// Invoice value in the contract currency.
    pub invoice_value: CurAmount,
    /// NBU rate of the contract currency on the declaration date (1 for the hryvnia); `None` if no
    /// rate is set yet (a draft), and then the invoice value counts as nothing.
    pub rate: Option<FxRate>,
    /// Costs included in the customs value, UAH.
    pub additions: Amount,
    /// Ad valorem duty rate; `None` if the duty amount is entered.
    pub duty_rate: Option<Percent>,
    /// Entered duty (used when there is no duty rate).
    pub duty: Amount,
    pub excise: Amount,
    /// The percent of the row's VAT rate on the date of the declaration (the core's list of rates,
    /// `engine::vat::VatRates::percent_of`); `None` for a rate without VAT (`exempt`).
    pub vat_percent: Option<Percent>,
    /// The lifetime of the input (the declaration it is read from).
    pub of: std::marker::PhantomData<&'a ()>,
}

/// Computes the customs value, duty, VAT base and VAT of a row. The invoice value is taken at the
/// rate, to the kopeck (П(С)БО 21 п. 5; Митний кодекс ст. 3¹ ч. 1: the rate of the day the
/// declaration is filed); the duty at an ad valorem rate is the customs value × the rate, to the
/// kopeck (Митний кодекс ст. 279). An invoice value in another currency than the rate is an error.
pub fn compute_customs(i: CustomsInput<'_>) -> Result<CustomsAmounts, KernelError> {
    let invoice = match i.rate {
        Some(rate) => rate.convert(i.invoice_value)?,
        None => Amount::ZERO,
    };
    let customs_value = invoice + i.additions;
    let duty = match i.duty_rate {
        Some(r) => customs_value.percent(r, Rounding::Kopeck),
        None => i.duty,
    };
    let base = customs_value + duty + i.excise;
    let vat = i
        .vat_percent
        .map(|p| vat_on_net(base, p.fraction()))
        // saturate: a rate without a percent (exempt) gives no VAT at customs
        .unwrap_or(Amount::ZERO);
    Ok(CustomsAmounts {
        customs_value,
        duty,
        excise: i.excise,
        base,
        vat,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(a(s), kernel::Currency::USD)
    }

    fn pct(code: &str) -> Option<Percent> {
        engine::testing::vat_rates_on(kernel::date!(2026, 1, 1)).percent_of(code)
    }

    fn rate(s: &str) -> Option<FxRate> {
        Some(FxRate::entered(kernel::Currency::USD, s.parse().unwrap()).unwrap())
    }

    fn input(invoice: &str, r: &str) -> CustomsInput<'static> {
        CustomsInput {
            invoice_value: usd(invoice),
            rate: rate(r),
            additions: Amount::ZERO,
            duty_rate: None,
            duty: Amount::ZERO,
            excise: Amount::ZERO,
            vat_percent: pct("20"),
            of: std::marker::PhantomData,
        }
    }

    #[test]
    fn vat_without_duty() {
        // 5 000 USD × 41.30 = 206 500.00; VAT 20% = 41 300.00
        let r = compute_customs(input("5000", "41.30")).unwrap();
        assert_eq!(
            r,
            CustomsAmounts {
                customs_value: a("206500.00"),
                duty: Amount::ZERO,
                excise: Amount::ZERO,
                base: a("206500.00"),
                vat: a("41300.00"),
            }
        );
    }

    #[test]
    fn ad_valorem_duty_and_additions_increase_the_base() {
        // 1 000 USD × 40.00 = 40 000 + freight 2 000 = 42 000; duty 5% = 2 100;
        // excise 350; base 42 000 + 2 100 + 350 = 44 450; VAT 8 890.00
        let r = compute_customs(CustomsInput {
            additions: a("2000"),
            duty_rate: Some(Percent::from_int(5)),
            excise: a("350"),
            ..input("1000", "40")
        })
        .unwrap();
        assert_eq!(r.customs_value, a("42000.00"));
        assert_eq!(r.duty, a("2100.00"));
        assert_eq!(r.base, a("44450.00"));
        assert_eq!(r.vat, a("8890.00"));
    }

    #[test]
    fn entered_duty_and_reduced_rates() {
        // 333.33 EUR × 44.1234 = 14 666.52 + 41.132922 = 14 707.652922 → 14 707.65;
        // entered duty 100.00; base 14 807.65; VAT 7% = 1 036.5355 → 1 036.54
        let r = compute_customs(CustomsInput {
            duty: a("100"),
            vat_percent: pct("7"),
            of: std::marker::PhantomData,
            ..input("333.33", "44.1234")
        })
        .unwrap();
        assert_eq!(r.customs_value, a("14707.65"));
        assert_eq!(r.base, a("14807.65"));
        assert_eq!(r.vat, a("1036.54"));
        // A duty rate wins over the entered amount: 2.5% of 14 707.65 = 367.69125 → 367.69.
        let r = compute_customs(CustomsInput {
            duty: a("100"),
            duty_rate: Some(Percent::new("2.5".parse().unwrap())),
            vat_percent: pct("exempt"),
            of: std::marker::PhantomData,
            ..input("333.33", "44.1234")
        })
        .unwrap();
        assert_eq!(r.duty, a("367.69"));
        assert_eq!(r.vat, Amount::ZERO);
        assert_eq!(
            compute_customs(CustomsInput {
                vat_percent: pct("0"),
                of: std::marker::PhantomData,
                ..input("10", "1")
            })
            .unwrap()
            .vat,
            Amount::ZERO
        );
    }

    proptest! {
        #[test]
        fn base_is_value_plus_duty_plus_excise(
            invoice in 0i64..100_000_000,
            rate in 1i64..1_000_000,
            duty_bp in 0i64..10_000,
            excise in 0i64..10_000_000,
        ) {
            let r = compute_customs(CustomsInput {
                invoice_value: CurAmount::from_scaled(invoice, kernel::Currency::USD),
                rate: FxRate::entered(kernel::Currency::USD, Rate::new(Decimal::new(rate, 4))).ok(),
                additions: Amount::ZERO,
                duty_rate: Some(Percent::new(Decimal::new(duty_bp, 2))),
                duty: Amount::ZERO,
                excise: Amount::from_scaled(excise),
                vat_percent: pct("20"),
            of: std::marker::PhantomData,
            })
            .unwrap();
            prop_assert_eq!(r.base, r.customs_value + r.duty + r.excise);
            prop_assert!(!r.duty.is_negative());
            prop_assert!(r.duty <= r.customs_value);
            // The VAT is a fifth of the base, up to rounding.
            let diff = (r.vat.mul_dec(Decimal::from(5)) - r.base).abs();
            prop_assert!(diff <= Amount::from_scaled(3));
        }
    }
}
