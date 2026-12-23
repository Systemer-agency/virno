//! Amounts without and with VAT: [`NetAmount`] and [`GrossAmount`]. A document line's `amount` is
//! one or the other, depending on the document's VAT mode (`VatMode::Included` / `Excluded` of
//! `mod-trade`), and the two do not add up; one becomes the other only through a rate ([`Percent`])
//! and a named [`Rounding`], and the split keeps the parts ([`VatSplit`]: `net + vat = gross` to
//! the kopeck).
//!
//! The rule matches the engine's, digit for digit (`kernel::vat_from_gross`, `kernel::vat_on_net`;
//! `engine::accounting::vat::{in_gross, on_net}`; `mod-trade` `compute_line`):
//! * **on top of a net amount:** `vat = round(net × rate)`, `gross = net + vat`;
//! * **in a gross amount («у т. ч. ПДВ»):** `vat = round(gross × rate / (1 + rate))`,
//!   `net = gross − vat`.
//!
//! The base of VAT is the contract value without VAT (п. 188.1 ПКУ), and the rate applies to that
//! base (п. 193.1 ПКУ); the tax invoice shows the amount without VAT and the VAT of each line
//! (п. 201.1 ПКУ). The amounts of the tax invoice are «у гривнях з копійками» (п. 4 абз. 2 Порядку
//! заповнення ПН, наказ Мінфіну № 1307): [`Rounding::Kopeck`], half away from zero, the engine's
//! rounding. Column 11 of the tax invoice may give the VAT of a line «до 6 знака включно» (там
//! само, п. 16 пп. 9). The VAT of a document at a rate is calculated on its total amount at that
//! rate, and the lines keep it in kopecks, distributed by the largest remainder
//! ([`NetAmount::with_vat_by_lines`], [`GrossAmount::split_vat_by_lines`]). The VAT of a currency
//! document is calculated on the hryvnia base: the two types hold only hryvnia amounts.
//!
//! ```
//! use kernel::{Amount, GrossAmount, NetAmount, Percent, Rounding};
//! let gross: GrossAmount = "100.01".parse().unwrap();
//! let split = gross.split_vat(Percent::from_int(20), Rounding::Kopeck);
//! assert_eq!(split.vat(), Amount::new("16.67".parse().unwrap()));
//! assert_eq!(split.net(), "83.34".parse::<NetAmount>().unwrap());
//! let on_top = split.net().with_vat(Percent::from_int(20), Rounding::Kopeck);
//! assert_eq!(on_top.gross().amount(), Amount::new("100.01".parse().unwrap()));
//! ```
//!
//! What does not compile:
//!
//! ```compile_fail,E0308
//! use kernel::{GrossAmount, NetAmount};
//! let _ = NetAmount::ZERO + GrossAmount::ZERO;
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{GrossAmount, NetAmount};
//! let net: NetAmount = GrossAmount::ZERO; // a gross amount is not a net one
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Amount, NetAmount};
//! let _ = NetAmount::ZERO + Amount::ZERO; // the VAT is added by a rate, not as an amount
//! ```

use std::fmt;
use std::iter::Sum;
use std::ops::{Add, AddAssign, Neg, Sub, SubAssign};
use std::str::FromStr;

use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use super::arith::{Percent, Rounding};
use crate::{Amount, KernelError};

macro_rules! vat_side {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[must_use]
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize)]
        #[serde(transparent)]
        #[repr(transparent)]
        pub struct $name(Amount);

        impl $name {
            pub const ZERO: $name = $name(Amount::ZERO);

            /// The amount taken for this side of VAT (the line amount of a document in that
            /// VAT mode).
            pub fn from_amount(amount: Amount) -> Self {
                $name(amount)
            }

            /// The amount itself.
            pub fn amount(self) -> Amount {
                self.0
            }

            pub fn is_zero(self) -> bool {
                self.0.is_zero()
            }

            pub fn is_positive(self) -> bool {
                self.0.is_positive()
            }

            pub fn is_negative(self) -> bool {
                self.0.is_negative()
            }

            pub fn abs(self) -> Self {
                $name(self.0.abs())
            }

            pub fn min_of(self, other: Self) -> Self {
                $name(self.0.min_of(other.0))
            }

            pub fn max_of(self, other: Self) -> Self {
                $name(self.0.max_of(other.0))
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Display::fmt(&self.0, f)
            }
        }

        impl fmt::Debug for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, concat!(stringify!($name), "({})"), self.0)
            }
        }

        impl FromStr for $name {
            type Err = KernelError;
            fn from_str(input: &str) -> Result<Self, KernelError> {
                input.parse().map($name)
            }
        }

        impl Add for $name {
            type Output = $name;
            fn add(self, rhs: $name) -> $name {
                $name(self.0 + rhs.0)
            }
        }

        impl Sub for $name {
            type Output = $name;
            fn sub(self, rhs: $name) -> $name {
                $name(self.0 - rhs.0)
            }
        }

        impl Neg for $name {
            type Output = $name;
            fn neg(self) -> $name {
                $name(-self.0)
            }
        }

        impl AddAssign for $name {
            fn add_assign(&mut self, rhs: $name) {
                self.0 += rhs.0;
            }
        }

        impl SubAssign for $name {
            fn sub_assign(&mut self, rhs: $name) {
                self.0 -= rhs.0;
            }
        }

        impl Sum for $name {
            fn sum<I: Iterator<Item = $name>>(iter: I) -> $name {
                $name(iter.map(|v| v.0).sum())
            }
        }

        impl<'a> Sum<&'a $name> for $name {
            fn sum<I: Iterator<Item = &'a $name>>(iter: I) -> $name {
                $name(iter.map(|v| v.0).sum())
            }
        }

        #[cfg(feature = "schema")]
        impl schemars::JsonSchema for $name {
            fn schema_name() -> std::borrow::Cow<'static, str> {
                stringify!($name).into()
            }

            fn schema_id() -> std::borrow::Cow<'static, str> {
                concat!("kernel::", stringify!($name)).into()
            }

            fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
                <Amount as schemars::JsonSchema>::json_schema(generator)
            }
        }
    };
}

vat_side!(
    /// An amount without VAT: the base of VAT (п. 188.1 ПКУ), and the line amount of a document
    /// whose prices are without VAT. Serialized as an [`Amount`] (`"1250.50"`).
    NetAmount
);

vat_side!(
    /// An amount with VAT: what the buyer pays, and the line amount of a document whose prices
    /// include VAT. Serialized as an [`Amount`] (`"1500.60"`).
    GrossAmount
);

pub use split::VatSplit;

/// [`VatSplit`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod split {
    use super::*;

    /// An amount split into its parts: `net + vat = gross`, to the kopeck. Only operations that
    /// keep this create it: [`NetAmount::with_vat`], [`GrossAmount::split_vat`], VAT as entered
    /// ([`VatSplit::of_net`], [`VatSplit::of_gross`]) and no VAT ([`VatSplit::without_vat`]).
    #[must_use]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
    pub struct VatSplit {
        net: NetAmount,
        vat: Amount,
        gross: GrossAmount,
    }

    impl VatSplit {
        /// The amount without VAT.
        pub fn net(self) -> NetAmount {
            self.net
        }

        /// The VAT.
        pub fn vat(self) -> Amount {
            self.vat
        }

        /// The amount with VAT.
        pub fn gross(self) -> GrossAmount {
            self.gross
        }

        /// A net amount and its VAT as entered (the VAT of the supplier's tax invoice, or VAT
        /// corrected by hand): `gross = net + vat`.
        pub fn of_net(net: NetAmount, vat: Amount) -> Self {
            VatSplit {
                net,
                vat,
                gross: GrossAmount::from_amount(net.amount() + vat),
            }
        }

        /// A gross amount and the VAT in it as entered: `net = gross − vat`.
        pub fn of_gross(gross: GrossAmount, vat: Amount) -> Self {
            VatSplit {
                net: NetAmount::from_amount(gross.amount() - vat),
                vat,
                gross,
            }
        }

        /// An amount that carries no VAT (exempt, not subject to VAT, a seller who is not a payer,
        /// or the «без ПДВ» mode): net and gross are the same.
        pub fn without_vat(amount: Amount) -> Self {
            VatSplit {
                net: NetAmount::from_amount(amount),
                vat: Amount::ZERO,
                gross: GrossAmount::from_amount(amount),
            }
        }

        /// The parts with the opposite sign (a return, a storno).
        pub fn negated(self) -> Self {
            VatSplit {
                net: -self.net,
                vat: -self.vat,
                gross: -self.gross,
            }
        }
    }

    impl Add for VatSplit {
        type Output = VatSplit;
        /// The sum of the parts (the totals of the lines); the sum keeps `net + vat = gross`.
        fn add(self, rhs: VatSplit) -> VatSplit {
            VatSplit {
                net: self.net + rhs.net,
                vat: self.vat + rhs.vat,
                gross: self.gross + rhs.gross,
            }
        }
    }

    impl Sum for VatSplit {
        fn sum<I: Iterator<Item = VatSplit>>(iter: I) -> VatSplit {
            iter.fold(VatSplit::default(), |acc, v| acc + v)
        }
    }
}

impl NetAmount {
    /// The VAT on top of the amount at `rate` (`net × rate`, rounded by `rule`) and the amount
    /// with it: `vat_on_net` of the engine with [`Rounding::Kopeck`].
    pub fn with_vat(self, rate: Percent, rule: Rounding) -> VatSplit {
        let vat = self.0.percent(rate, rule);
        VatSplit::of_net(self, vat)
    }
}

impl GrossAmount {
    /// Splits the amount into the VAT included at `rate` («у т. ч. ПДВ»:
    /// `gross × rate / (1 + rate)`, rounded by `rule`) and the amount without it, like
    /// `vat_from_gross` of the engine with [`Rounding::Kopeck`]. A rate of −100 % (no divisor)
    /// gives no VAT, as there.
    pub fn split_vat(self, rate: Percent, rule: Rounding) -> VatSplit {
        let fraction = rate.fraction();
        let divisor = Decimal::ONE + fraction;
        let vat = if divisor.is_zero() {
            Amount::ZERO
        } else {
            Amount::new(rule.apply(self.0.decimal() * fraction / divisor))
        };
        VatSplit::of_gross(self, vat)
    }
}

/// VAT of a document's lines at one rate. A document's VAT at a rate is calculated on the **total**
/// amount supplied at that rate, `round(Σ net × rate)` (or `round(Σ gross × rate / (1 + rate))` for
/// prices with VAT), to the kopeck half away from zero; it is not the sum of the lines' VAT, each
/// rounded. Порядок № 1307 п. 16: «у рядках II–V зазначаються суми податку на додану вартість,
/// нараховані виходячи з обсягів постачання, зазначених у рядках VI–VIII»; графа 11 of a line is
/// «добуток графи 10 … на ставку податку» (ЗІР 101.16 № 38229, an auxiliary source), up to 6
/// decimals.
///
/// The lines keep their VAT in kopecks (the amounts of a document and of its entries are «у гривнях
/// з копійками», п. 4 абз. 2 Порядку № 1307), so the VAT of the rate is distributed over them by
/// the **largest remainder**: every line takes its exact VAT (`net × rate`) rounded down to the
/// kopeck, and the kopecks still missing from the VAT of the rate go one each to the lines with the
/// largest dropped fractions (for equal fractions, the earlier line). As a result:
/// * the lines add up exactly to the VAT of the rate;
/// * the VAT of every line differs from its own exact `net × rate` by less than one kopeck (it is
///   that product rounded down or up), within the tolerance for a line of the tax invoice;
/// * a single line, or lines whose rounded VAT already adds up to the VAT of the rate, keep the VAT
///   each line got by rounding on its own: kopecks move only when the sum of the rounded lines
///   differs from the VAT of the rate (`3 × 10,03` at 20 %: 2,01 + 2,01 + 2,00 = 6,02 = 30,09 × 20
///   %, not 3 × 2,01 = 6,03).
///
/// If the lines at the rate add up to a negative amount (a storno, a decrease), the opposite
/// amounts are distributed and the result is negated, so the rule is the same for both signs.
fn vat_by_lines(
    amounts: &[Amount],
    fraction: Decimal,
    divisor: Decimal,
    total_vat: Amount,
) -> Vec<Amount> {
    let negative = total_vat.is_negative()
        || (total_vat.is_zero() && amounts.iter().copied().sum::<Amount>().is_negative());
    let sign = if negative {
        -Decimal::ONE
    } else {
        Decimal::ONE
    };
    let hundred = Decimal::ONE_HUNDRED;
    // Each line's exact VAT in kopecks, split into the whole kopecks (rounded down) and the rest.
    let exact: Vec<(Decimal, Decimal)> = amounts
        .iter()
        .map(|a| {
            let kopecks = a.decimal() * sign * hundred * fraction / divisor;
            let floor = kopecks.floor();
            (floor, kopecks - floor)
        })
        .collect();
    let mut left =
        total_vat.decimal() * sign * hundred - exact.iter().map(|(f, _)| *f).sum::<Decimal>();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    // The largest dropped fraction first; for equal ones the earlier line (the sort is stable).
    order.sort_by(|&x, &y| exact[y].1.cmp(&exact[x].1));
    let mut kopecks: Vec<Decimal> = exact.iter().map(|(f, _)| *f).collect();
    for i in order {
        if left <= Decimal::ZERO {
            break;
        }
        kopecks[i] += Decimal::ONE;
        left -= Decimal::ONE;
    }
    kopecks
        .into_iter()
        .map(|k| Amount::new(k * sign / hundred))
        .collect()
}

impl NetAmount {
    /// VAT on top of the lines of a document at one rate: the VAT of their sum
    /// ([`NetAmount::with_vat`] of `Σ lines`), distributed over them by the largest remainder (see
    /// [`vat_by_lines`]). Returns one split per line, in their order.
    pub fn with_vat_by_lines(lines: &[NetAmount], rate: Percent) -> Vec<VatSplit> {
        let total: NetAmount = lines.iter().sum();
        let vat = total.with_vat(rate, Rounding::Kopeck).vat();
        let amounts: Vec<Amount> = lines.iter().map(|l| l.0).collect();
        vat_by_lines(&amounts, rate.fraction(), Decimal::ONE, vat)
            .into_iter()
            .zip(lines)
            .map(|(vat, net)| VatSplit::of_net(*net, vat))
            .collect()
    }
}

impl NetAmount {
    /// Distributes an already known `vat` (the change in a document's VAT, before minus after) over
    /// lines without VAT at one rate, by the largest remainder of their `net × rate`
    /// ([`vat_by_lines`]). Every line stays within a kopeck of its own `net × rate` when `vat` is
    /// within a kopeck of `Σ net × rate`.
    pub fn distribute_vat(lines: &[NetAmount], rate: Percent, vat: Amount) -> Vec<Amount> {
        let amounts: Vec<Amount> = lines.iter().map(|l| l.0).collect();
        vat_by_lines(&amounts, rate.fraction(), Decimal::ONE, vat)
    }
}

impl GrossAmount {
    /// Like [`NetAmount::distribute_vat`], for lines with VAT: by the largest remainder of their
    /// `gross × rate / (1 + rate)`. A rate of −100 % (no divisor) gives no VAT.
    pub fn distribute_vat(lines: &[GrossAmount], rate: Percent, vat: Amount) -> Vec<Amount> {
        let divisor = Decimal::ONE + rate.fraction();
        if divisor.is_zero() {
            return vec![Amount::ZERO; lines.len()];
        }
        let amounts: Vec<Amount> = lines.iter().map(|l| l.0).collect();
        vat_by_lines(&amounts, rate.fraction(), divisor, vat)
    }
}

impl GrossAmount {
    /// The VAT included in the lines of a document at one rate: the VAT in their sum
    /// ([`GrossAmount::split_vat`] of `Σ lines`), distributed over them by the largest remainder of
    /// `gross × rate / (1 + rate)` (see [`vat_by_lines`]). Returns one split per line, in their
    /// order. A rate of −100 % (no divisor) gives no VAT, as there.
    pub fn split_vat_by_lines(lines: &[GrossAmount], rate: Percent) -> Vec<VatSplit> {
        let total: GrossAmount = lines.iter().sum();
        let vat = total.split_vat(rate, Rounding::Kopeck).vat();
        let divisor = Decimal::ONE + rate.fraction();
        let vats = if divisor.is_zero() {
            vec![Amount::ZERO; lines.len()]
        } else {
            let amounts: Vec<Amount> = lines.iter().map(|l| l.0).collect();
            vat_by_lines(&amounts, rate.fraction(), divisor, vat)
        };
        vats.into_iter()
            .zip(lines)
            .map(|(vat, gross)| VatSplit::of_gross(*gross, vat))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use serde_json::json;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_examples_of_the_engine() {
        let p = Percent::from_int;
        // `engine::accounting::vat::math` tests
        let g = |s: &str| GrossAmount::from_amount(a(s));
        let n = |s: &str| NetAmount::from_amount(a(s));
        assert_eq!(
            g("120").split_vat(p(20), Rounding::Kopeck).vat(),
            a("20.00")
        );
        assert_eq!(
            g("100.01").split_vat(p(20), Rounding::Kopeck).vat(),
            a("16.67")
        );
        assert_eq!(g("214").split_vat(p(7), Rounding::Kopeck).vat(), a("14.00"));
        assert_eq!(n("25.25").with_vat(p(7), Rounding::Kopeck).vat(), a("1.77"));
        assert_eq!(
            n("100000").with_vat(p(14), Rounding::Kopeck).vat(),
            a("14000.00")
        );
        assert_eq!(
            n("33.33").with_vat(p(20), Rounding::Kopeck).vat(),
            a("6.67")
        );
        let s = g("100").split_vat(p(20), Rounding::Kopeck);
        assert_eq!(
            (s.net(), s.vat(), s.gross()),
            (n("83.33"), a("16.67"), g("100"))
        );
        assert_eq!(
            g("100").split_vat(Percent::ZERO, Rounding::Kopeck).vat(),
            Amount::ZERO
        );
        assert_eq!(
            g("100").split_vat(p(-100), Rounding::Kopeck).vat(),
            Amount::ZERO
        );
        // A storno: the half goes away from zero.
        assert_eq!(
            n("-0.25").with_vat(p(10), Rounding::Kopeck).vat(),
            a("-0.03")
        );
    }

    #[test]
    fn splits() {
        let n = NetAmount::from_amount(a("1000"));
        let s = VatSplit::of_net(n, a("200.01"));
        assert_eq!(s.gross().amount(), a("1200.01"));
        let t = VatSplit::of_gross(GrossAmount::from_amount(a("120")), a("20"));
        assert_eq!(t.net().amount(), a("100"));
        let none = VatSplit::without_vat(a("50"));
        assert_eq!(
            (none.net().amount(), none.vat(), none.gross().amount()),
            (a("50"), Amount::ZERO, a("50"))
        );
        let total: VatSplit = [s, t, none].into_iter().sum();
        assert_eq!(total.net().amount() + total.vat(), total.gross().amount());
        assert_eq!(s.negated().gross().amount(), a("-1200.01"));
    }

    fn vats(splits: &[VatSplit]) -> Vec<Amount> {
        splits.iter().map(|s| s.vat()).collect()
    }

    #[test]
    fn the_vat_of_a_rate_is_that_of_the_total_volume() {
        let p = Percent::from_int;
        let n = |s: &str| NetAmount::from_amount(a(s));
        let g = |s: &str| GrossAmount::from_amount(a(s));
        // 3 × 10,03 = 30,09 × 20 % = 6,018 → 6,02 (not 3 × 2,01 = 6,03); 2,006 each, the kopecks go
        // to the earlier lines
        let s = NetAmount::with_vat_by_lines(&[n("10.03"), n("10.03"), n("10.03")], p(20));
        assert_eq!(vats(&s), [a("2.01"), a("2.01"), a("2.00")]);
        assert_eq!(s[2].gross().amount(), a("12.03"));
        // The largest dropped fraction takes the kopeck: 2,004 + 2,008 = 4,012 → 4,01.
        let s = NetAmount::with_vat_by_lines(&[n("10.02"), n("10.04")], p(20));
        assert_eq!(vats(&s), [a("2.00"), a("2.01")]);
        // Three lines of 0,02 at 20 %: 0,004 each, 0,012 → 0,01 to the first.
        let s = NetAmount::with_vat_by_lines(&[n("0.02"), n("0.02"), n("0.02")], p(20));
        assert_eq!(vats(&s), [a("0.01"), Amount::ZERO, Amount::ZERO]);
        // One line keeps its own VAT.
        let s = NetAmount::with_vat_by_lines(&[n("25.25")], p(7));
        assert_eq!(vats(&s), [a("1.77")]);
        // A storno: the opposite of the same lines.
        let s = NetAmount::with_vat_by_lines(&[n("-10.03"), n("-10.03"), n("-10.03")], p(20));
        assert_eq!(vats(&s), [a("-2.01"), a("-2.01"), a("-2.00")]);
        // Prices with VAT: 3 × 12,04 = 36,12 / 6 = 6,02 (not 3 × 2,01): 2,00667 each.
        let s = GrossAmount::split_vat_by_lines(&[g("12.04"), g("12.04"), g("12.04")], p(20));
        assert_eq!(vats(&s), [a("2.01"), a("2.01"), a("2.00")]);
        assert_eq!(s[2].net().amount(), a("10.04"));
        // The gross amounts of the lines of a document in case (а): 12,04 + 12,04 + 12,03 = 36,11 /
        // 6 = 6,0183 → 6,02, so the bases are 10,03 each.
        let s = GrossAmount::split_vat_by_lines(&[g("12.04"), g("12.04"), g("12.03")], p(20));
        assert_eq!(vats(&s), [a("2.01"), a("2.01"), a("2.00")]);
        assert_eq!(s[2].net().amount(), a("10.03"));
        assert!(NetAmount::with_vat_by_lines(&[], p(20)).is_empty());
        // A known VAT over the changed lines: 0,01 over a change of 0,03 (0,006) goes to that line;
        // 0,02 over three changes of 0,03 goes to the first two.
        assert_eq!(
            NetAmount::distribute_vat(&[n("0.03")], p(20), a("0.01")),
            [a("0.01")]
        );
        assert_eq!(
            NetAmount::distribute_vat(&[n("0.03"), n("0.03"), n("0.03")], p(20), a("0.02")),
            [a("0.01"), a("0.01"), Amount::ZERO]
        );
        assert_eq!(
            vats(&GrossAmount::split_vat_by_lines(&[g("100")], p(-100))),
            [Amount::ZERO]
        );
    }

    #[test]
    fn text_and_json() {
        let n: NetAmount = "1 000,5".parse().unwrap();
        assert_eq!(n.amount(), a("1000.50"));
        assert_eq!(serde_json::to_value(n).unwrap(), json!("1000.50"));
        assert_eq!(
            serde_json::from_value::<GrossAmount>(json!(12))
                .unwrap()
                .amount(),
            a("12")
        );
        assert_eq!(
            serde_json::from_value::<NetAmount>(json!("1,5"))
                .unwrap()
                .amount(),
            a("1.50")
        );
        assert!("x".parse::<GrossAmount>().is_err());
        assert_eq!(format!("{n:?}"), "NetAmount(1000.50)");
        assert_eq!(
            [n, n].iter().sum::<NetAmount>(),
            NetAmount::from_amount(a("2001"))
        );
    }

    proptest! {
        /// Matches, digit for digit, the functions the engine uses for the VAT of a line, at every
        /// rate it has (the fractions of `vat_rate_fraction`: 0,20, 0,14, 0,07, 0).
        #[test]
        fn the_same_digits_as_the_engine(kopecks in -1_000_000_000_000i64..1_000_000_000_000, r in 0usize..4) {
            let (percent, fraction) = [
                (20, Decimal::new(20, 2)),
                (14, Decimal::new(14, 2)),
                (7, Decimal::new(7, 2)),
                (0, Decimal::ZERO),
            ][r];
            let amount = Amount::from_scaled(kopecks);
            let rate = Percent::from_int(percent);
            let split = GrossAmount::from_amount(amount).split_vat(rate, Rounding::Kopeck);
            prop_assert_eq!(split.vat(), crate::vat_from_gross(amount, fraction));
            prop_assert_eq!(split.net().amount() + split.vat(), amount);
            let on_top = NetAmount::from_amount(amount).with_vat(rate, Rounding::Kopeck);
            prop_assert_eq!(on_top.vat(), crate::vat_on_net(amount, fraction));
            prop_assert_eq!(on_top.gross().amount(), amount + on_top.vat());
        }

        /// The lines at a rate add up to the VAT of their total, every line is within a kopeck of
        /// its own exact VAT, and lines whose rounded VAT already adds up keep it.
        #[test]
        fn lines_of_a_rate(
            kopecks in proptest::collection::vec(-100_000_000i64..100_000_000, 0..12),
            r in 0usize..3,
            gross in any::<bool>(),
        ) {
            let percent = [20, 14, 7][r];
            let rate = Percent::from_int(percent);
            let lines: Vec<Amount> = kopecks.iter().map(|k| Amount::from_scaled(*k)).collect();
            let total: Amount = lines.iter().copied().sum();
            let (splits, own, sum_vat): (Vec<VatSplit>, Vec<VatSplit>, Amount) = if gross {
                let g: Vec<GrossAmount> = lines.iter().map(|l| GrossAmount::from_amount(*l)).collect();
                (
                    GrossAmount::split_vat_by_lines(&g, rate),
                    g.iter().map(|l| l.split_vat(rate, Rounding::Kopeck)).collect(),
                    GrossAmount::from_amount(total).split_vat(rate, Rounding::Kopeck).vat(),
                )
            } else {
                let n: Vec<NetAmount> = lines.iter().map(|l| NetAmount::from_amount(*l)).collect();
                (
                    NetAmount::with_vat_by_lines(&n, rate),
                    n.iter().map(|l| l.with_vat(rate, Rounding::Kopeck)).collect(),
                    NetAmount::from_amount(total).with_vat(rate, Rounding::Kopeck).vat(),
                )
            };
            prop_assert_eq!(splits.len(), lines.len());
            prop_assert_eq!(splits.iter().map(|s| s.vat()).sum::<Amount>(), sum_vat);
            let f = Decimal::from(percent) / Decimal::ONE_HUNDRED;
            for (s, l) in splits.iter().zip(&lines) {
                let exact = if gross { l.decimal() * f / (Decimal::ONE + f) } else { l.decimal() * f };
                prop_assert!((s.vat().decimal() - exact).abs() < Decimal::new(1, 2));
            }
            // Lines of one sign (half a kopeck rounds away from zero on both sides).
            let one_sign = lines.iter().all(|l| !l.is_negative()) || lines.iter().all(|l| !l.is_positive());
            if one_sign && own.iter().map(|s| s.vat()).sum::<Amount>() == sum_vat {
                prop_assert_eq!(vats(&splits), vats(&own));
            }
        }

        /// A rate given as a fraction (as in the parameters of legislation) splits the same way.
        #[test]
        fn fraction_rates(kopecks in 0i64..1_000_000_000, bp in 0i64..10_000) {
            let fraction = Decimal::new(bp, 4);
            let amount = Amount::from_scaled(kopecks);
            let split = GrossAmount::from_amount(amount).split_vat(Percent::from_fraction(fraction), Rounding::Kopeck);
            prop_assert_eq!(split.vat(), crate::vat_from_gross(amount, fraction));
        }
    }
}
