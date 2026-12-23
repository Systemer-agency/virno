//! The balance of goods in a store at sale prices and the issue at the accounting price:
//! pure arithmetic, no kopeck left on 282 and none taken twice.

use engine::prelude::*;

/// Quantity and sale value of goods in a store.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Balance {
    pub qty: Qty,
    pub sale: Amount,
}

impl Balance {
    pub fn new(qty: Qty, sale: Amount) -> Self {
        Balance { qty, sale }
    }

    /// The accounting price `sale / qty` (for a positive quantity).
    pub fn price(&self) -> Option<Price> {
        if self.qty.is_positive() {
            self.sale.unit_price(self.qty)
        } else {
            None
        }
    }

    /// Sale value of `q` issued from the balance at the accounting price,
    /// reducing the balance. The whole quantity takes the whole value (no kopeck left);
    /// otherwise `round2(q × sale / qty)`. Without a positive balance (`allowNegativeStock`) the
    /// value is `round2(q × fallback)`; the second result is then `true`.
    pub fn issue(&mut self, q: Qty, fallback: Price) -> (Amount, bool) {
        let (sale, fallback_used) = if !self.qty.is_positive() {
            (fallback * q, true)
        } else if q == self.qty {
            (self.sale, false)
        } else {
            (
                Amount::new(q.decimal() * self.sale.decimal() / self.qty.decimal()),
                false,
            )
        };
        self.qty -= q;
        self.sale -= sale;
        (sale, fallback_used)
    }

    /// Sale value of `q` coming back at the current accounting price (returns of customers),
    /// increasing the balance; `fallback` without a positive balance.
    pub fn receive(&mut self, q: Qty, fallback: Price) -> Amount {
        let sale = match self.price() {
            Some(_) => Amount::new(q.decimal() * self.sale.decimal() / self.qty.decimal()),
            None => fallback * q,
        };
        self.qty += q;
        self.sale += sale;
        sale
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }

    #[test]
    fn issuing_the_whole_balance_takes_the_whole_value() {
        // With 3 pcs for 10.00, 1 pc is round2(10 / 3) = 3.33, and the last pc takes the remaining
        // 3.34.
        let mut b = Balance::new(q("3"), a("10.00"));
        assert_eq!(b.issue(q("1"), Price::ZERO), (a("3.33"), false));
        assert_eq!(b.issue(q("1"), Price::ZERO), (a("3.34"), false));
        assert_eq!(b.issue(q("1"), Price::ZERO), (a("3.33"), false));
        assert_eq!(b, Balance::default());
    }

    #[test]
    fn issue_at_the_accounting_price_and_fallback() {
        // The worked example 11.2: 150 pcs for 16 200.00 → 80 pcs = 8 640.00 (108.00 each).
        let mut b = Balance::new(q("150"), a("16200"));
        assert_eq!(b.issue(q("80"), Price::ZERO).0, a("8640.00"));
        // The 2 pcs returned come back at (16 200 − 8 640) / 70 = 108.00 → 216.00.
        assert_eq!(b.receive(q("2"), Price::ZERO), a("216.00"));
        assert_eq!(b, Balance::new(q("72"), a("7776.00")));
        // With nothing in stock, the price of the register applies.
        let mut empty = Balance::default();
        let (sale, fallback) = empty.issue(q("2"), "12.50".parse().unwrap());
        assert_eq!((sale, fallback), (a("25.00"), true));
        assert_eq!(empty, Balance::new(q("-2"), a("-25.00")));
    }

    proptest::proptest! {
        /// Issuing a balance in any number of parts takes exactly its sale value: no kopeck is
        /// left on the account and none is taken twice.
        #[test]
        fn issuing_in_parts_takes_exactly_the_balance(
            sale in 1i64..100_000_000,
            parts in proptest::collection::vec(1i64..50_000, 1..12),
        ) {
            let total: i64 = parts.iter().sum();
            let mut b = Balance::new(Qty::from_scaled(total), Amount::from_scaled(sale));
            let mut taken = Amount::ZERO;
            for p in &parts {
                taken += b.issue(Qty::from_scaled(*p), Price::ZERO).0;
            }
            proptest::prop_assert_eq!(taken, Amount::from_scaled(sale));
            proptest::prop_assert_eq!(b, Balance::default());
        }
    }
}
