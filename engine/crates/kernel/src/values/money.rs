//! An amount in a currency and the rate that turns it into hryvnias:
//!
//! * [`CurAmount`]: a number of units of a currency together with that currency (`1 000,00 USD`). A
//!   hryvnia amount in the books stays an [`Amount`]; a currency amount cannot be added to it, and
//!   two currency amounts add up only if they share a currency.
//! * [`FxRate`]: the rate of one currency (hryvnias per unit), with the date of the NBU rate
//!   record, or entered in a document. It is the only way between the two: [`FxRate::convert`]
//!   (`CurAmount → Amount`) and [`FxRate::to_currency`] (`Amount → CurAmount`).
//! * [`Valued`]: a currency amount with its hryvnias (the engine's `fx::Money { cur, uah }`).
//!
//! **Hryvnias as a currency amount.** A hryvnia document also has its «amount in the currency», in
//! hryvnias (the engine's `cur = uah` convention, ≈ 35 places): that is [`CurAmount::uah`], and
//! [`CurAmount::as_uah`] gives the hryvnias back only for it.
//!
//! **Adding.** There is no `+` between currency amounts: the currency is a run-time value, so USD +
//! EUR is detected only when the code runs, and it must be an error for the accountant, not a sum.
//! [`CurAmount::checked_add`], [`CurAmount::checked_sub`], [`CurAmount::sum`] and the comparisons
//! return [`KernelError::CurrencyMismatch`] («Не можна додати суми в USD і EUR»). A `+` with a
//! `debug_assert!` would add them silently in a release build.
//!
//! **Rounding of a conversion.** To the kopeck, half away from zero ([`Rounding::Kopeck`], like
//! `Amount::convert`). The hryvnia value of a currency amount is its product with the NBU rate
//! (П(С)БО 21 п. 5, п. 7); the standard does not set the rounding itself **(unverified)**.
//!
//! **JSON.** A currency amount is written as the number only (`"1250.50"`), the way fields store
//! it; the currency is in another field (the contract, the cash desk, `drCurrency`). So the type
//! has no `Deserialize`: it is read together with that field's currency ([`CurAmount::from_json`],
//! [`CurAmount::parse_in`]).
//!
//! **Scale.** Two decimals, like [`Amount`]: currencies with three decimals (KWD, BHD, OMR) cannot
//! be represented to their last digit.
//!
//! ```
//! use kernel::{Amount, CurAmount, Currency, FxRate, Rate, Valued};
//! let usd = |s: &str| CurAmount::parse_in(s, Currency::USD).unwrap();
//! let total = CurAmount::sum(Currency::USD, [usd("1000"), usd("250.50")]).unwrap();
//! assert_eq!(total.format_ua(), "1 250,50 USD");
//! let rate = FxRate::entered(Currency::USD, "41.25".parse::<Rate>().unwrap()).unwrap();
//! assert_eq!(rate.convert(total).unwrap(), "51583.13".parse::<Amount>().unwrap());
//! let eur = CurAmount::parse_in("1", Currency::EUR).unwrap();
//! assert_eq!(
//!     total.checked_add(eur).unwrap_err().to_string(),
//!     "Не можна додати суми в USD і EUR"
//! );
//! assert!(rate.convert(eur).is_err());
//! let v = Valued::at(total, &rate).unwrap();
//! assert_eq!(v.uah(), "51583.13".parse::<Amount>().unwrap());
//! ```
//!
//! What does not compile:
//!
//! ```compile_fail,E0369
//! use kernel::{Amount, CurAmount, Currency};
//! let _ = CurAmount::new(Amount::ZERO, Currency::USD) + Amount::ZERO; // currency + hryvnias
//! ```
//!
//! ```compile_fail,E0308
//! use kernel::{Amount, CurAmount, Currency};
//! let _: Amount = CurAmount::new(Amount::ZERO, Currency::USD); // hryvnias only by a rate
//! ```
//!
//! ```compile_fail,E0369
//! use kernel::{Amount, CurAmount, Currency};
//! let a = CurAmount::new(Amount::ZERO, Currency::USD);
//! let _ = a + a; // one currency or not — `checked_add`
//! ```
//!
//! ```compile_fail,E0369
//! use kernel::{Amount, CurAmount, Currency, Rate};
//! let _ = CurAmount::new(Amount::ZERO, Currency::USD) * Rate::from_int(41); // a rate without its currency
//! ```

use std::cmp::Ordering;
use std::fmt;
use std::ops::Neg;

use serde::{Serialize, Serializer};

use super::arith::{Exact, Rounding};
use super::{Currency, ValueError, ValueKind};
use crate::{Amount, Date, KernelError, Rate};

/// An amount in a currency: the number of units and the currency.
#[must_use]
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct CurAmount {
    amount: Amount,
    currency: Currency,
}

impl CurAmount {
    pub fn new(amount: Amount, currency: Currency) -> Self {
        CurAmount { amount, currency }
    }

    /// Zero in a currency.
    pub fn zero(currency: Currency) -> Self {
        CurAmount::new(Amount::ZERO, currency)
    }

    /// Hryvnias as a currency amount: the «amount in the currency» of a document in hryvnias.
    pub fn uah(amount: Amount) -> Self {
        CurAmount::new(amount, Currency::UAH)
    }

    /// The hryvnias of an amount in hryvnias; `None` for a foreign currency (convert it by a
    /// rate, [`FxRate::convert`]).
    #[must_use]
    pub fn as_uah(self) -> Option<Amount> {
        self.currency.is_uah().then_some(self.amount)
    }

    /// The number of units of the currency.
    pub fn amount(self) -> Amount {
        self.amount
    }

    pub fn currency(self) -> Currency {
        self.currency
    }

    /// Reads a field's number (`"1250.50"`, also with a comma or as a JSON number) in the currency
    /// of another field; `None` for a blank value (`null`, `""`).
    pub fn from_json(
        value: &serde_json::Value,
        currency: Currency,
    ) -> Result<Option<Self>, KernelError> {
        match value {
            serde_json::Value::Null => Ok(None),
            serde_json::Value::String(s) if super::is_blank(s) => Ok(None),
            serde_json::Value::String(s) => Self::parse_in(s, currency).map(Some),
            serde_json::Value::Number(n) => Self::parse_in(&n.to_string(), currency).map(Some),
            serde_json::Value::Bool(_)
            | serde_json::Value::Array(_)
            | serde_json::Value::Object(_) => Err(KernelError::InvalidNumber {
                kind: "Сума",
                input: value.to_string(),
            }),
        }
    }

    /// Parses the number of an amount ([`Amount`]'s rules) in a currency.
    pub fn parse_in(text: &str, currency: Currency) -> Result<Self, KernelError> {
        text.parse().map(|amount| CurAmount::new(amount, currency))
    }

    pub fn from_scaled(scaled: i64, currency: Currency) -> Self {
        CurAmount::new(Amount::from_scaled(scaled), currency)
    }

    /// The scaled integer of the number (cents), for storage.
    #[must_use]
    pub fn to_scaled(self) -> i64 {
        self.amount.to_scaled()
    }

    /// Whether the number is within the limits of an [`Amount`].
    #[must_use]
    pub fn in_range(self) -> bool {
        self.amount.in_range()
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.amount.is_zero()
    }

    #[must_use]
    pub fn is_positive(self) -> bool {
        self.amount.is_positive()
    }

    #[must_use]
    pub fn is_negative(self) -> bool {
        self.amount.is_negative()
    }

    pub fn abs(self) -> Self {
        CurAmount::new(self.amount.abs(), self.currency)
    }

    fn same(self, other: CurAmount, action: &'static str) -> Result<(), KernelError> {
        if self.currency == other.currency {
            Ok(())
        } else {
            Err(KernelError::CurrencyMismatch {
                action,
                left: self.currency,
                right: other.currency,
            })
        }
    }

    /// `self + other` of one currency.
    pub fn checked_add(self, other: CurAmount) -> Result<Self, KernelError> {
        self.same(other, "додати")?;
        Ok(CurAmount::new(self.amount + other.amount, self.currency))
    }

    /// `self − other` of one currency.
    pub fn checked_sub(self, other: CurAmount) -> Result<Self, KernelError> {
        self.same(other, "відняти")?;
        Ok(CurAmount::new(self.amount - other.amount, self.currency))
    }

    /// Compares two amounts in the same currency.
    pub fn checked_cmp(self, other: CurAmount) -> Result<Ordering, KernelError> {
        self.same(other, "порівняти")?;
        Ok(self.amount.cmp(&other.amount))
    }

    /// The smaller of two amounts in the same currency.
    pub fn min_of(self, other: CurAmount) -> Result<Self, KernelError> {
        Ok(match self.checked_cmp(other)? {
            Ordering::Greater => other,
            Ordering::Less | Ordering::Equal => self,
        })
    }

    /// The larger of two amounts in the same currency.
    pub fn max_of(self, other: CurAmount) -> Result<Self, KernelError> {
        Ok(match self.checked_cmp(other)? {
            Ordering::Less => other,
            Ordering::Greater | Ordering::Equal => self,
        })
    }

    /// The sum of amounts of `currency` (zero of it for none); an amount in another currency
    /// is an error.
    pub fn sum(
        currency: Currency,
        amounts: impl IntoIterator<Item = CurAmount>,
    ) -> Result<Self, KernelError> {
        amounts
            .into_iter()
            .try_fold(CurAmount::zero(currency), CurAmount::checked_add)
    }

    /// `self / whole` for amounts in one currency: an unrounded share. `Ok(None)` if `whole` is
    /// zero.
    pub fn ratio(self, whole: CurAmount) -> Result<Option<Exact>, KernelError> {
        self.same(whole, "поділити")?;
        Ok(Exact::from(self.amount).checked_div(Exact::from(whole.amount)))
    }

    /// `self × share` in the same currency, rounded by `rule`.
    pub fn pro_rata(self, share: Exact, rule: Rounding) -> Self {
        CurAmount::new(self.amount.pro_rata(share, rule), self.currency)
    }

    /// The text for the accountant: «1 250,50 USD» (the code of the currency, also «UAH»).
    #[must_use]
    pub fn format_ua(self) -> String {
        format!("{} {}", crate::format_amount_ua(self.amount), self.currency)
    }
}

impl Neg for CurAmount {
    type Output = CurAmount;
    fn neg(self) -> CurAmount {
        CurAmount::new(-self.amount, self.currency)
    }
}

impl fmt::Display for CurAmount {
    /// The number as JSON writes it (`1250.50`); [`CurAmount::format_ua`] has the currency.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.amount, f)
    }
}

impl fmt::Debug for CurAmount {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CurAmount({} {})", self.amount, self.currency)
    }
}

impl Serialize for CurAmount {
    /// The number only, as the fields keep it (`"1250.50"`): the currency is another field.
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.amount.serialize(serializer)
    }
}

impl Amount {
    /// `total` shared by currency weights (the hryvnias of a payment by the currency amounts of the
    /// invoices it pays), as [`Amount::allocate`] does. The weights are in one currency.
    pub fn allocate_by(total: Amount, weights: &[CurAmount]) -> Result<Vec<Amount>, KernelError> {
        if let Some(first) = weights.first() {
            for w in weights {
                first.same(*w, "поділити")?;
            }
        }
        let numbers: Vec<rust_decimal::Decimal> =
            weights.iter().map(|w| w.amount.decimal()).collect();
        Amount::allocate(total, &numbers)
    }
}

pub use fx_rate::FxRate;

/// [`FxRate`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod fx_rate {
    use super::*;

    /// The rate of a currency: hryvnias per one unit. Created only valid: positive, and 1 for the
    /// hryvnia.
    #[must_use]
    #[derive(Clone, Copy, PartialEq, Eq, Hash)]
    pub struct FxRate {
        currency: Currency,
        rate: Rate,
        valid_from: Option<Date>,
    }

    impl FxRate {
        fn check(currency: Currency, rate: Rate) -> Result<(), ValueError> {
            let input = rate.to_string();
            if currency.is_uah() && rate != Rate::from_int(1) {
                return Err(ValueError::new(
                    ValueKind::FxRate,
                    &input,
                    format!("Курс гривні до гривні — 1, а не {input}"),
                ));
            }
            if !rate.is_positive() {
                return Err(ValueError::new(
                    ValueKind::FxRate,
                    &input,
                    format!("Курс {currency} має бути більшим за нуль, а не {input}"),
                ));
            }
            Ok(())
        }

        /// The NBU rate of a currency from its record dated `valid_from`; the record may be earlier
        /// than the requested date if the rate of that day was not loaded.
        pub fn new(currency: Currency, rate: Rate, valid_from: Date) -> Result<Self, ValueError> {
            Self::check(currency, rate)?;
            Ok(FxRate {
                currency,
                rate,
                valid_from: Some(valid_from),
            })
        }

        /// A rate entered in a document (an agreed rate, the rate of a sale of currency): no date
        /// of a record.
        pub fn entered(currency: Currency, rate: Rate) -> Result<Self, ValueError> {
            Self::check(currency, rate)?;
            Ok(FxRate {
                currency,
                rate,
                valid_from: None,
            })
        }

        /// Parses a rate as the accountant types it or a field stores it (`"41.2500"`, `41,25`, a
        /// JSON number as text). Zero, a negative number or a non-number is a parse error, not a
        /// zero rate that silently yields zero hryvnias.
        pub fn parse(
            currency: Currency,
            text: &str,
            valid_from: Option<Date>,
        ) -> Result<Self, ValueError> {
            let rate: Rate = text.parse().map_err(|_| {
                ValueError::new(
                    ValueKind::FxRate,
                    text,
                    format!("Некоректний курс {currency} «{text}»: очікується додатне число"),
                )
            })?;
            Self::check(currency, rate)?;
            Ok(FxRate {
                currency,
                rate,
                valid_from,
            })
        }

        /// A rate computed by code (the demo database generator, a bank's margin over the official
        /// rate): `value` is rounded to the rate scale and then checked like every rate (within the
        /// range of [`Rate`], positive, 1 for the hryvnia). This is the checked way from a decimal
        /// to a rate outside the kernel; `Rate::new` checks neither the range nor the sign (xtask
        /// `disallowed-methods`).
        pub fn of_decimal(
            currency: Currency,
            value: rust_decimal::Decimal,
            valid_from: Option<Date>,
        ) -> Result<Self, ValueError> {
            let rate = Rate::checked(value).map_err(|e| {
                ValueError::new(ValueKind::FxRate, &value.to_string(), e.to_string())
            })?;
            Self::check(currency, rate)?;
            Ok(FxRate {
                currency,
                rate,
                valid_from,
            })
        }

        /// The hryvnia: rate 1.
        pub fn uah() -> Self {
            FxRate {
                currency: Currency::UAH,
                rate: Rate::from_int(1),
                valid_from: None,
            }
        }

        pub fn currency(self) -> Currency {
            self.currency
        }

        /// Hryvnias per one unit.
        pub fn rate(self) -> Rate {
            self.rate
        }

        /// The date of the NBU rate record; `None` for a rate entered in a document and for the
        /// hryvnia.
        #[must_use]
        pub fn valid_from(self) -> Option<Date> {
            self.valid_from
        }

        /// Converts an amount in the currency of the rate to hryvnias: `amount × rate`, to the
        /// kopeck ([`Rounding::Kopeck`]; П(С)БО 21 п. 5 **(unverified)** the rounding); a hryvnia
        /// amount is returned as is. An amount in another currency is an error.
        pub fn convert(self, cur: CurAmount) -> Result<Amount, KernelError> {
            if cur.currency != self.currency {
                return Err(KernelError::RateCurrency {
                    rate: self.currency,
                    amount: cur.currency,
                });
            }
            if self.currency.is_uah() {
                return Ok(cur.amount);
            }
            Ok((Exact::from(cur.amount) * Exact::from(self.rate)).round(Rounding::Kopeck))
        }

        /// The amount in the currency of hryvnias at the rate: `uah / rate`, to the cent
        /// ([`Rounding::Kopeck`]).
        pub fn to_currency(self, uah: Amount) -> CurAmount {
            // The rate is positive: the division is defined.
            let amount = Exact::new(uah.decimal() / self.rate.decimal()).round(Rounding::Kopeck);
            CurAmount::new(amount, self.currency)
        }
    }

    /// The rate as the NBU publishes it and as messages to the accountant show it: a decimal comma,
    /// at least four decimals and all significant digits (`48,9000`, `41,2500`, `0,0017576`), never
    /// «48.9». The surrounding text supplies the currency and date.
    impl fmt::Display for FxRate {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str(&self.rate.to_string().replace('.', ","))
        }
    }

    impl fmt::Debug for FxRate {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(f, "FxRate({} {}", self.currency, self.rate)?;
            if let Some(d) = self.valid_from {
                write!(f, " від {d}")?;
            }
            f.write_str(")")
        }
    }
}

pub use valued::Valued;

/// [`Valued`] lives in its own module: only its constructors create it, and the rest of the file
/// must use them (the compiler checks this).
mod valued {
    use super::*;

    /// A currency amount with its hryvnia value: a document line in dollars with its hryvnias at
    /// the document rate, or a balance with its book value. For the hryvnia the two are the same.
    #[must_use]
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub struct Valued {
        cur: CurAmount,
        uah: Amount,
    }

    impl Valued {
        /// Hryvnias: the currency amount is the hryvnias themselves.
        pub fn in_uah(amount: Amount) -> Self {
            Valued {
                cur: CurAmount::uah(amount),
                uah: amount,
            }
        }

        /// Zero in a currency.
        pub fn zero(currency: Currency) -> Self {
            Valued {
                cur: CurAmount::zero(currency),
                uah: Amount::ZERO,
            }
        }

        /// A currency amount with the hryvnias at a rate ([`FxRate::convert`]).
        pub fn at(cur: CurAmount, rate: &FxRate) -> Result<Self, KernelError> {
            Ok(Valued {
                cur,
                uah: rate.convert(cur)?,
            })
        }

        /// A currency amount with separately known hryvnias (the book value of a balance, the
        /// hryvnias of a document at its own rate); `None` if the amount is in hryvnias and `uah`
        /// differs from it.
        #[must_use]
        pub fn new(cur: CurAmount, uah: Amount) -> Option<Self> {
            match cur.as_uah() {
                Some(own) if own != uah => None,
                _ => Some(Valued { cur, uah }),
            }
        }

        pub fn cur(self) -> CurAmount {
            self.cur
        }

        /// The hryvnias.
        pub fn uah(self) -> Amount {
            self.uah
        }

        pub fn currency(self) -> Currency {
            self.cur.currency
        }

        #[must_use]
        pub fn is_zero(self) -> bool {
            self.cur.is_zero() && self.uah.is_zero()
        }

        /// The sum of two values in the same currency.
        pub fn checked_add(self, other: Valued) -> Result<Self, KernelError> {
            Ok(Valued {
                cur: self.cur.checked_add(other.cur)?,
                uah: self.uah + other.uah,
            })
        }

        /// The difference of two values in the same currency.
        pub fn checked_sub(self, other: Valued) -> Result<Self, KernelError> {
            Ok(Valued {
                cur: self.cur.checked_sub(other.cur)?,
                uah: self.uah - other.uah,
            })
        }

        pub fn negated(self) -> Self {
            Valued {
                cur: -self.cur,
                uah: -self.uah,
            }
        }
    }
}

#[cfg(feature = "schema")]
impl schemars::JsonSchema for CurAmount {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "CurAmount".into()
    }

    fn schema_id() -> std::borrow::Cow<'static, str> {
        "kernel::CurAmount".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        <Amount as schemars::JsonSchema>::json_schema(generator)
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

    fn usd(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    fn eur(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::EUR)
    }

    fn rate(s: &str) -> Rate {
        s.parse().unwrap()
    }

    #[test]
    fn one_currency_adds_up() {
        assert_eq!(usd("100").checked_add(usd("0.50")).unwrap(), usd("100.50"));
        assert_eq!(usd("100").checked_sub(usd("150")).unwrap(), usd("-50"));
        for (err, text) in [
            (
                usd("1").checked_add(eur("1")).unwrap_err(),
                "Не можна додати суми в USD і EUR",
            ),
            (
                eur("1").checked_sub(usd("1")).unwrap_err(),
                "Не можна відняти суми в EUR і USD",
            ),
            (
                usd("1").checked_cmp(eur("1")).unwrap_err(),
                "Не можна порівняти суми в USD і EUR",
            ),
            (
                usd("1").ratio(eur("2")).unwrap_err(),
                "Не можна поділити суми в USD і EUR",
            ),
        ] {
            assert_eq!(err.to_string(), text);
        }
        assert_eq!(usd("1").min_of(usd("2")).unwrap(), usd("1"));
        assert_eq!(usd("1").max_of(usd("2")).unwrap(), usd("2"));
        assert!(usd("1").min_of(eur("2")).is_err());
        assert_eq!(
            CurAmount::sum(Currency::USD, [usd("1"), usd("2"), -usd("0.5")]).unwrap(),
            usd("2.50")
        );
        assert_eq!(
            CurAmount::sum(Currency::EUR, []).unwrap(),
            CurAmount::zero(Currency::EUR)
        );
        assert!(CurAmount::sum(Currency::USD, [usd("1"), eur("1")]).is_err());
        assert!(CurAmount::sum(Currency::USD, [eur("1")]).is_err());
        assert_ne!(usd("1"), eur("1"));
    }

    #[test]
    fn hryvnias_and_shares() {
        assert_eq!(CurAmount::uah(a("5")).as_uah(), Some(a("5")));
        assert_eq!(usd("5").as_uah(), None);
        let half = usd("50").ratio(usd("100")).unwrap().unwrap();
        assert_eq!(half.decimal(), "0.5".parse().unwrap());
        assert_eq!(
            usd("1").ratio(CurAmount::zero(Currency::USD)).unwrap(),
            None
        );
        assert_eq!(usd("100").pro_rata(half, Rounding::Kopeck), usd("50"));
        // The hryvnias of a payment by the currency amounts of the invoices.
        assert_eq!(
            Amount::allocate_by(a("4125"), &[usd("60"), usd("40")]).unwrap(),
            vec![a("2475"), a("1650")]
        );
        assert!(Amount::allocate_by(a("1"), &[usd("1"), eur("1")]).is_err());
        assert_eq!(
            Amount::allocate_by(a("1"), &[]),
            Err(KernelError::ZeroWeights)
        );
    }

    #[test]
    fn text_json_and_storage() {
        assert_eq!(usd("1250.5").format_ua(), "1 250,50 USD");
        assert_eq!(CurAmount::uah(a("-3")).format_ua(), "-3,00 UAH");
        assert_eq!(format!("{:?}", usd("1")), "CurAmount(1.00 USD)");
        assert_eq!(usd("1250.5").to_string(), "1250.50");
        assert_eq!(
            serde_json::to_value(usd("1250.5")).unwrap(),
            json!("1250.50")
        );
        for (v, expected) in [
            (json!("1 000,5"), Some(usd("1000.50"))),
            (json!(12), Some(usd("12"))),
            (json!(null), None),
            (json!(" "), None),
        ] {
            assert_eq!(
                CurAmount::from_json(&v, Currency::USD).unwrap(),
                expected,
                "{v}"
            );
        }
        assert!(CurAmount::from_json(&json!("x"), Currency::USD).is_err());
        assert!(CurAmount::from_json(&json!(true), Currency::USD).is_err());
        assert_eq!(CurAmount::from_scaled(12345, Currency::EUR), eur("123.45"));
        assert_eq!(eur("123.45").to_scaled(), 12345);
        assert!(eur("1").in_range());
        assert!(usd("-1").is_negative() && usd("1").is_positive() && usd("0").is_zero());
        assert_eq!(usd("-1").abs(), usd("1"));
    }

    #[test]
    fn a_computed_rate_is_checked_like_an_entered_one() {
        use rust_decimal_macros::dec;
        let r = FxRate::of_decimal(Currency::USD, dec!(41.123456785), None).unwrap();
        assert_eq!(r.rate().to_string(), "41.12345679");
        assert!(FxRate::of_decimal(Currency::USD, dec!(0), None).is_err());
        assert!(FxRate::of_decimal(Currency::USD, dec!(-0.05), None).is_err());
        assert!(FxRate::of_decimal(Currency::USD, dec!(1000000.01), None).is_err());
        assert!(FxRate::of_decimal(Currency::UAH, dec!(41), None).is_err());
        assert_eq!(
            FxRate::of_decimal(Currency::UAH, dec!(1), None).unwrap(),
            FxRate::uah()
        );
    }

    #[test]
    fn rates() {
        let r = FxRate::entered(Currency::USD, rate("41.2345")).unwrap();
        assert_eq!(r.convert(usd("100")).unwrap(), a("4123.45"));
        assert_eq!(r.to_currency(a("4123.45")), usd("100"));
        assert_eq!(
            r.convert(eur("1")).unwrap_err().to_string(),
            "Курс USD не застосовується до суми в EUR"
        );
        assert_eq!(
            FxRate::uah().convert(CurAmount::uah(a("7.77"))).unwrap(),
            a("7.77")
        );
        assert_eq!(
            FxRate::uah().to_currency(a("7.77")),
            CurAmount::uah(a("7.77"))
        );
        let day = Date::from_ymd_opt(2026, 11, 19).unwrap();
        let nbu = FxRate::new(Currency::EUR, rate("48.1"), day).unwrap();
        assert_eq!(nbu.valid_from(), Some(day));
        assert_eq!(r.valid_from(), None);
        assert_eq!(nbu.rate(), rate("48.1"));
        assert_eq!(nbu.currency(), Currency::EUR);
        assert_eq!(format!("{nbu:?}"), "FxRate(EUR 48.1000 від 2026-11-19)");
        // The NBU format of the texts: «48,1000», not «48.1».
        assert_eq!(nbu.to_string(), "48,1000");
        assert_eq!(
            FxRate::entered(Currency::USD, rate("0.0017576"))
                .unwrap()
                .to_string(),
            "0,0017576"
        );
        let zero = FxRate::entered(Currency::USD, Rate::ZERO).unwrap_err();
        assert_eq!(zero.kind(), ValueKind::FxRate);
        assert_eq!(
            zero.to_string(),
            "Курс USD має бути більшим за нуль, а не 0.0000"
        );
        assert_eq!(
            FxRate::entered(Currency::UAH, rate("41"))
                .unwrap_err()
                .to_string(),
            "Курс гривні до гривні — 1, а не 41.0000"
        );
        assert!(FxRate::entered(Currency::UAH, Rate::from_int(1)).is_ok());
        // A zero rate is an error of the parsing.
        let parsed = FxRate::parse(Currency::USD, "41,25", Some(day)).unwrap();
        assert_eq!(
            (parsed.rate(), parsed.valid_from()),
            (rate("41.25"), Some(day))
        );
        for (bad, text) in [
            ("0", "Курс USD має бути більшим за нуль, а не 0.0000"),
            ("-1", "Курс USD має бути більшим за нуль, а не -1.0000"),
            ("x", "Некоректний курс USD «x»: очікується додатне число"),
            ("", "Некоректний курс USD «»: очікується додатне число"),
        ] {
            let err = FxRate::parse(Currency::USD, bad, None).unwrap_err();
            assert_eq!(err.kind(), ValueKind::FxRate);
            assert_eq!(err.to_string(), text, "{bad}");
        }
    }

    #[test]
    fn valued() {
        let r = FxRate::entered(Currency::USD, rate("41.25")).unwrap();
        let v = Valued::at(usd("100"), &r).unwrap();
        assert_eq!(
            (v.cur(), v.uah(), v.currency()),
            (usd("100"), a("4125"), Currency::USD)
        );
        assert!(Valued::at(eur("1"), &r).is_err());
        let sum = v.checked_add(v).unwrap();
        assert_eq!(sum.uah(), a("8250"));
        assert!(
            sum.checked_sub(v)
                .unwrap()
                .checked_sub(v)
                .unwrap()
                .is_zero()
        );
        assert!(v.checked_add(Valued::in_uah(a("1"))).is_err());
        assert_eq!(Valued::in_uah(a("5")).cur(), CurAmount::uah(a("5")));
        assert_eq!(Valued::new(CurAmount::uah(a("5")), a("6")), None);
        assert!(Valued::new(usd("5"), a("200")).is_some());
        assert_eq!(v.negated().uah(), a("-4125"));
        assert!(Valued::zero(Currency::EUR).is_zero());
    }

    proptest! {
        /// Conversion gives the digits of the plain product (quotient) of the number and the rate
        /// rounded to the kopeck, as the engine computed before the typed rate.
        #[test]
        fn conversion_is_that_of_the_engine(cents in -1_000_000_000_000i64..1_000_000_000_000, r in 1i64..1_000_000_000) {
            let rate = Rate::new(rust_decimal::Decimal::new(r, 6));
            let fx = FxRate::entered(Currency::USD, rate).unwrap();
            let amount = Amount::from_scaled(cents);
            prop_assert_eq!(
                fx.convert(CurAmount::new(amount, Currency::USD)).unwrap(),
                Amount::new(amount.decimal() * rate.decimal())
            );
            prop_assert_eq!(Some(fx.to_currency(amount).amount()), amount.div_dec(rate.decimal()));
        }
    }
}
