//! Pure arithmetic of the tax on withdrawn capital of a Дія Сіті resident: the tax of an operation,
//! the part of the credit that reduces it (пп. 137.10.1 ПКУ) and the deadlines of the declaration
//! (п. 49.18, 49.20, 57.1 ПКУ).

use chrono::NaiveDate;
use engine::calendar::{FilingPeriod, NormCalendar};
use engine::prelude::Result;
use kernel::{Amount, Percent, Rounding};
use serde::Serialize;

/// The base of the tax on withdrawn capital for an operation: the «позитивне значення» of the
/// formulas of the appendix ДІЯ (row 2 = 1 − 1.1 − 1.2 − 1.3, row 6 = 3 − 3.1 − … − 5) and the
/// excess of the dividends over the taxable object of the period before the special conditions (ПКУ
/// абз. 2 п. 60 підрозд. 4 розд. XX). It is never below zero: the one constructor is
/// [`CapitalTaxBase::excess`].
#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
#[repr(transparent)]
pub struct CapitalTaxBase(Amount);

impl CapitalTaxBase {
    /// The excess of `amount` over `over`, not below zero.
    pub fn excess(amount: Amount, over: Amount) -> Self {
        CapitalTaxBase((amount - over).max_of(Amount::ZERO))
    }

    /// This base less `other`, not below zero.
    pub fn less(self, other: CapitalTaxBase) -> Self {
        Self::excess(self.0, other.0)
    }

    pub fn amount(self) -> Amount {
        self.0
    }
}

/// `base × rate` of an operation, to the kopeck (column 3 × column 4 / 100 of the appendix ДІЯ).
/// This is the program's general rounding of an amount (unverified: the appendix of the form is
/// filled in hryvnias, while the operation keeps kopecks).
fn charged(base: Amount, rate: Percent) -> Amount {
    base.percent(rate, Rounding::Kopeck)
}

/// The tax of an operation: `base × rate − credit`, not below zero (column 6 of the appendix
/// ДІЯ: «позитивне значення (графа 3 × графа 4 / 100 − графа 5)»).
pub fn tax_of(base: Amount, rate: Percent, credit: Amount) -> Amount {
    (charged(base, rate) - credit).max_of(Amount::ZERO)
}

/// The part of the tax on a non-resident's income that reduces the tax of an operation: «сума
/// зменшення не може перевищувати суму податку» (пп. 137.10.1 абз. 2 ПКУ), so it is
/// `min(credit, base × rate)`. The register and column 5 of the appendix ДІЯ receive this part, so
/// the excess on one operation does not reduce the tax of the others.
pub fn used_credit(base: Amount, rate: Percent, credit: Amount) -> Amount {
    credit
        .max_of(Amount::ZERO)
        .min_of(charged(base, rate).max_of(Amount::ZERO))
}

/// Reporting period of the tax ([`crate::queries::capital_tax::PERIOD_NORM`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "ClosingTaxPeriod")]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum CapitalTaxPeriod {
    Year,
    Quarter,
}

/// The last day for filing the declaration for a period ending on `end` (ПКУ п. 49.18.2: 40
/// calendar days after the quarter; п. 49.18.3: 60 days after the year; the core norms
/// `tax_filing_days_quarter`, `tax_filing_days_year`) and the last day of payment (п. 57.1: the
/// number of days in `tax_payment_days` after the last filing day).
///
/// A filing deadline on a day off moves to the next operational (banking) day (п. 49.20 ПКУ: «якщо
/// останній день строку подання податкової декларації припадає на вихідний або святковий день, то
/// останнім днем строку вважається операційний (банківський) день, що настає за вихідним або
/// святковим днем») by the core's production calendar `cal`, as `regforms::package` and the
/// calendars of `mod-fop` and `mod-localtax` do. The days of payment follow the shared rule of the
/// core ([`engine::calendar::NormCalendar::declaration_deadlines`]): they count from the unmoved
/// 40th (60th) day by default, as the official calendar of the DPS does (I кв. 2026: 10.05 →
/// 20.05.2026), and from the moved one with the policy option `tax.paymentDueFromMovedDeadline`
/// (`count`). While абз. 13 п. 57.1 is in force, a last payment day that falls on a day off moves
/// to the next operational day.
pub fn deadlines(
    cal: &NormCalendar,
    end: NaiveDate,
    period: CapitalTaxPeriod,
    count: engine::calendar::PaymentCount,
) -> Result<(NaiveDate, NaiveDate)> {
    let filing = match period {
        CapitalTaxPeriod::Year => FilingPeriod::Year,
        CapitalTaxPeriod::Quarter => FilingPeriod::Quarter,
    };
    let d = cal.declaration_deadlines(filing, end, count)?;
    Ok((d.submit, d.pay))
}

/// The filing and payment deadlines of the declaration whose period ends on `end` after the loss of
/// the status. Пп. 137.10.8 «б» ПКУ calls it the **annual** declaration «за податковий (звітний)
/// період, що закінчується останнім днем кварталу» of the record. The resident's base period is the
/// year (пп. 137.10.3), so пп. 49.18.2 (40 days, base period «квартал або півріччя») does not
/// apply, and the deadline is that of пп. 49.18.3 / 49.18.6: 60 calendar days after the last day of
/// the reporting year, which here ends with the quarter of the record. A day off moves the filing
/// date (п. 49.20); the payment follows п. 57.1, see [`deadlines`].
pub fn loss_of_status_deadlines(
    cal: &NormCalendar,
    end: NaiveDate,
    count: engine::calendar::PaymentCount,
) -> Result<(NaiveDate, NaiveDate)> {
    deadlines(cal, end, CapitalTaxPeriod::Year, count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;
    fn nine() -> Percent {
        Percent::from_int(9)
    }

    fn d(s: &str) -> NaiveDate {
        kernel::parse_date(s).unwrap()
    }

    #[test]
    fn tax_is_base_times_rate_less_the_credit_not_below_zero() {
        // 1 000 000,00 × 9 % = 90 000,00
        assert_eq!(
            tax_of(amount("1000000"), nine(), Amount::ZERO),
            amount("90000")
        );
        // Column 5 of the appendix (п. 141.4): 90 000 − 150 000 → 0.
        assert_eq!(
            tax_of(amount("1000000"), nine(), amount("150000")),
            Amount::ZERO
        );
        // 333,33 × 9 % = 29,9997 → 30,00; − 10,00 = 20,00
        assert_eq!(tax_of(amount("333.33"), nine(), amount("10")), amount("20"));
    }

    #[test]
    fn used_credit_never_exceeds_the_tax_of_the_operation() {
        // 100 000 × 9 % = 9 000; credit 20 000 → 9 000 used (пп. 137.10.1 абз. 2)
        assert_eq!(
            used_credit(amount("100000"), nine(), amount("20000")),
            amount("9000")
        );
        assert_eq!(
            used_credit(amount("100000"), nine(), amount("5000")),
            amount("5000")
        );
        assert_eq!(
            used_credit(amount("100000"), nine(), Amount::ZERO),
            Amount::ZERO
        );
    }

    const A: engine::calendar::PaymentCount = engine::calendar::PaymentCount::FromUnmoved;

    #[test]
    fn deadlines_of_the_annual_declaration() {
        let cal = NormCalendar::builtin();
        let deadlines = |end, period, count| deadlines(&cal, end, period, count).unwrap();
        let loss_of_status_deadlines =
            |end, count| loss_of_status_deadlines(&cal, end, count).unwrap();
        // 31.12.2026 + 60 days = 01.03.2027 (п. 49.18.3); + 10 days = 11.03.2027 (п. 57.1)
        assert_eq!(
            deadlines(d("2026-12-31"), CapitalTaxPeriod::Year, A),
            (d("2027-03-01"), d("2027-03-11"))
        );
        // 2027 is not a leap year either; 2028 is: 31.12.2027 + 60 = 29.02.2028
        assert_eq!(
            deadlines(d("2027-12-31"), CapitalTaxPeriod::Year, A).0,
            d("2028-02-29")
        );
        // quarter: 30.09.2026 + 40 = 09.11.2026; + 10 = 19.11.2026
        assert_eq!(
            deadlines(d("2026-09-30"), CapitalTaxPeriod::Quarter, A),
            (d("2026-11-09"), d("2026-11-19"))
        );
        // п. 49.20: 31.03.2026 + 40 = 10.05.2026, Sunday → 11.05.2026. The payment is due 10 days
        // after the unmoved 40th day, on 20.05.2026.
        assert_eq!(
            deadlines(d("2026-03-31"), CapitalTaxPeriod::Quarter, A),
            (d("2026-05-11"), d("2026-05-20"))
        );
        // After the loss of the status, 60 days run from the last day of the quarter of the record
        // (пп. 49.18.3): 30.09.2026 + 60 = 29.11.2026, Sunday → 30.11.2026, payment 09.12.2026;
        // 31.03.2026 + 60 = 30.05.2026, Saturday → 01.06.2026, payment 09.06.2026.
        assert_eq!(
            loss_of_status_deadlines(d("2026-09-30"), A),
            (d("2026-11-30"), d("2026-12-09"))
        );
        assert_eq!(
            loss_of_status_deadlines(d("2026-03-31"), A),
            (d("2026-06-01"), d("2026-06-09"))
        );
        // 31.12.2030 + 60 = 01.03.2031, Saturday → 03.03.2031; payment 11.03.2031
        assert_eq!(
            deadlines(d("2030-12-31"), CapitalTaxPeriod::Year, A),
            (d("2031-03-03"), d("2031-03-11"))
        );
        // The option: 11.05 + 10 = 21.05.2026; 03.03.2031 + 10 = 13.03.2031.
        let b = engine::calendar::PaymentCount::FromMoved;
        assert_eq!(
            deadlines(d("2026-03-31"), CapitalTaxPeriod::Quarter, b),
            (d("2026-05-11"), d("2026-05-21"))
        );
        assert_eq!(
            deadlines(d("2030-12-31"), CapitalTaxPeriod::Year, b).1,
            d("2031-03-13")
        );
    }
}
