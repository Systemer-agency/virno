//! The differences of a return to a supplier: the goods are written off at cost, while the debt to
//! the supplier decreases by the return price.
//!
//! * **Price difference** (calculator `trade.return_diff`), for every row of the document: a price
//!   above the row's cost is other operating income (Dt 631 / 632 Ct 719), a price below it other
//!   operating expense (Dt 949 Ct 631 / 632). The rows are not netted: income and expense of
//!   different items are different line items (НП(С)БО 1 розд. IV п. 3 абз. 2: «Згортання статей …
//!   доходів і витрат є неприпустимим»; НП(С)БО 9 п. 7: the unit of accounting of inventories is
//!   the item). Rows of one sign may share one entry.
//! * **Exchange difference** (the calculator `fx_settlement` of the core, currency contracts,
//!   `engine::settlements::fx::return_difference`): the goods are a non-monetary item kept at the
//!   rate of their receipt (НП(С)БО 21 п. 7 «б»), while the debt is a monetary one. For the price
//!   difference the return price in currency is valued at the rate of the receipt. So the part of
//!   the debt reduction that arises only from the rate (the book value of the settled debt,
//!   revalued at a balance date, or a claim on the supplier at the rate of the day when the goods
//!   were paid in advance) is an exchange difference: «різниця між оцінками однакової кількості
//!   одиниць іноземної валюти при різних валютних курсах» (НП(С)БО 21 п. 4, п. 8), Dt 632 Ct 714 /
//!   Dt 945 Ct 632.
//!
//! Інструкція № 291: рахунки 714 «Дохід від операційної курсової різниці», 719 «Інші доходи від
//! операційної діяльності», 945 «Втрати від операційної курсової різниці», 949 «Інші витрати
//! операційної діяльності».

use engine::prelude::*;

/// The price differences of a return, by sign: income (719) and expense (949) are booked by
/// separate entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ReturnDifferences {
    /// Sum of the rows returned above their cost: income (719).
    pub gain: Amount,
    /// Sum of the rows returned below their cost: expense (949).
    pub loss: Amount,
}

/// The price differences of a return's rows `(net, cost)`: `net` is the row's return price without
/// VAT in UAH (for a currency contract, at the rate of the receipt), `cost` is the cost of the
/// goods the row writes off.
pub fn return_differences(rows: impl IntoIterator<Item = (Amount, Amount)>) -> ReturnDifferences {
    let mut out = ReturnDifferences::default();
    for (net, cost) in rows {
        let diff = net - cost;
        if diff.is_positive() {
            out.gain += diff;
        } else {
            out.loss += diff.abs();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    #[test]
    fn the_difference_of_a_return_price_and_the_cost() {
        // Returned at 1 200.00 without VAT, written off at 1 000.00: income 200.00.
        assert_eq!(
            return_differences([(amount("1200"), amount("1000"))]),
            ReturnDifferences {
                gain: amount("200"),
                loss: Amount::ZERO
            }
        );
        // Returned at 900.00, written off at 1 000.00: expense 100.00.
        assert_eq!(
            return_differences([(amount("900"), amount("1000"))]).loss,
            amount("100")
        );
        // At cost there is no difference.
        assert_eq!(
            return_differences([(amount("1000"), amount("1000"))]),
            ReturnDifferences::default()
        );
    }

    #[test]
    fn rows_of_different_sign_are_not_netted() {
        // Row A 500.00 − 420.00 = +80.00, row B 300.00 − 330.00 = −30.00.
        let d = return_differences([
            (amount("500"), amount("420")),
            (amount("300"), amount("330")),
        ]);
        assert_eq!((d.gain, d.loss), (amount("80"), amount("30")));
        // Rows of one sign add up.
        let d = return_differences([(amount("110"), amount("100")), (amount("55"), amount("50"))]);
        assert_eq!((d.gain, d.loss), (amount("15"), Amount::ZERO));
    }
}
