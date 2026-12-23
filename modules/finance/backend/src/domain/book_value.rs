//! The hryvnia book value of part of a currency balance (П(С)БО 21 п. 7–8): a payment settles its
//! share of the balance at the rates at which the balance was booked; the difference from the
//! hryvnias of the payment at the rate of its date is the exchange difference of the settled part.
//!
//! [`Carried`] is a balance of a contract: what is owed in the currency of the contract and the
//! hryvnias it is carried at. It is not a [`kernel::Valued`] (an amount with its hryvnias at a
//! rate): a hryvnia loan carried less a fee not amortised yet owes its principal (`owed`, the
//! nominal, in hryvnias) and is carried at less (`book`), so the two numbers of a hryvnia balance
//! differ by the fee left. The register `finance.debt` keeps them as `curAmount` and `amount`; the
//! type keeps the two meanings apart from the «amount in the currency» of a payment.

use kernel::{Amount, CurAmount, Currency, KernelError};

/// The hryvnia book value of `part` of a balance `(uah, cur)`.
pub fn share(uah: Amount, owed: CurAmount, part: CurAmount) -> Amount {
    if owed.is_zero() || part == owed {
        return uah;
    }
    Amount::new(uah.decimal() * part.amount().decimal() / owed.amount().decimal())
}

/// A balance of a contract: owed in its currency, carried at in hryvnias (see the module
/// documentation).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Carried {
    owed: CurAmount,
    book: Amount,
}

impl Carried {
    pub fn new(owed: CurAmount, book: Amount) -> Self {
        Carried { owed, book }
    }

    /// Nothing owed in `currency`.
    pub fn zero(currency: Currency) -> Self {
        Carried::new(CurAmount::zero(currency), Amount::ZERO)
    }

    /// A hryvnia balance carried at the amount it owes (a ledger account of a hryvnia contract
    /// holds one number).
    pub fn uah(amount: Amount) -> Self {
        Carried::new(CurAmount::uah(amount), amount)
    }

    /// What is owed, in the currency of the contract (the nominal of a hryvnia loan).
    pub fn owed(self) -> CurAmount {
        self.owed
    }

    /// The hryvnias the balance is carried at.
    pub fn book(self) -> Amount {
        self.book
    }

    pub fn currency(self) -> Currency {
        self.owed.currency()
    }

    /// The book value of the part `take` of the balance: its share of the hryvnias, or exactly all
    /// the hryvnias for the whole balance ([`share`]). A part in another currency is an error.
    pub fn book_of(self, take: CurAmount) -> Result<Amount, KernelError> {
        self.owed.checked_cmp(take)?;
        Ok(share(self.book, self.owed, take))
    }

    /// The unamortised fee in a hryvnia balance: the nominal owed less the hryvnias it is carried
    /// at; `None` for a currency balance (its hryvnias are a book value of the currency amount, not
    /// a nominal less a fee).
    pub fn fee_left(self) -> Option<Amount> {
        self.owed.as_uah().map(|owed| owed - self.book)
    }

    /// The sum of two balances of one currency.
    pub fn checked_add(self, other: Carried) -> Result<Carried, KernelError> {
        Ok(Carried::new(
            self.owed.checked_add(other.owed)?,
            self.book + other.book,
        ))
    }

    /// The balance with the opposite sign (a credit balance of a liability as a positive one).
    pub fn negated(self) -> Carried {
        Carried::new(-self.owed, -self.book)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::test_util::a;

    #[test]
    fn a_part_takes_its_share_of_the_hryvnias() {
        // 400 of 1 000,00 USD booked at 41 250,00 грн: 41 250 × 400 / 1 000 = 16 500,00
        let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
        assert_eq!(share(a("41250"), usd("1000"), usd("400")), a("16500"));
        // One third of 100,00 грн: 33,333… → 33,33.
        let uah = |s: &str| CurAmount::new(a(s), Currency::UAH);
        assert_eq!(share(a("100"), uah("3"), uah("1")), a("33.33"));
        let c = Carried::new(usd("1000"), a("41250"));
        assert_eq!(c.book_of(usd("400")).unwrap(), a("16500"));
        // A part in another currency is not a share of it.
        assert!(c.book_of(CurAmount::uah(a("400"))).is_err());
    }

    #[test]
    fn the_whole_balance_keeps_its_exact_hryvnias() {
        // The last part takes exactly the rest, with no rounding of the proportion.
        let usd = |s: &str| CurAmount::new(a(s), Currency::USD);
        assert_eq!(
            share(a("41250.01"), usd("1000"), usd("1000")),
            a("41250.01")
        );
        // No currency amount (a hryvnia contract, or a rest of kopecks): the hryvnias themselves.
        assert_eq!(
            share(
                a("0.01"),
                CurAmount::uah(Amount::ZERO),
                CurAmount::uah(a("5"))
            ),
            a("0.01")
        );
        // A hryvnia loan carried less the fee left: owes 240 000, carried at 237 600.
        let loan = Carried::new(CurAmount::uah(a("240000")), a("237600"));
        assert_eq!(loan.owed().as_uah(), Some(a("240000")));
        assert_eq!(loan.book(), a("237600"));
    }
}
