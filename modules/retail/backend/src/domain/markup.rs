//! The average trade markup percentage (П(С)БО 9 «Запаси», п. 22).
//!
//! П(С)БО 9 п. 22: the markup of the goods sold equals their sale value multiplied by the
//! average markup percentage; the average percentage is (markup of the opening balance + markup
//! of the goods received in the month) / (sale value of the opening balance + sale value of the
//! goods received in the month). The module uses the «balance» form of the same formula:
//!
//! ```text
//! K(t) = ТН(t) / (Т_on(t) + Т_real(t))
//! ```
//!
//! where ТН is the credit balance of 285, Т_on the debit balance of 282 and Т_real the sale value
//! realized since the 1st of the month (`retail_sales.sale`). At the month end, when nothing else
//! left the store, Т_on + Т_real = Т_поч + Т_надх and ТН = ТН_поч + ТН_надх, so the two forms
//! coincide (golden test RTL-0); markup of other disposals (shortages, returns to a warehouse,
//! markdowns) is already written off at K(t), so the balance form does not overstate the
//! percentage.

use engine::acc;
use engine::prelude::*;
use kernel::{Exact, Percent, Rounding};
use rust_decimal::RoundingStrategy::MidpointAwayFromZero;

use crate::model::policy::PercentRounding;
use crate::model::scope::Scope;

/// The average trade markup percentage `K` of a scope (П(С)БО 9 п. 22): the share of the markup in
/// the sale value of the goods, kept as a fraction with all its digits (`0.24375` is 24,375 %). It
/// is neither a [`Percent`] of a rate nor a share of a whole: the markup of a price above cost can
/// be any part of it, and inconsistent balances may give a value outside 0–1. Only
/// [`MarkupRate::markup_of`] takes the markup of a sale value from it (to the kopeck).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
#[repr(transparent)]
pub struct MarkupRate(Exact);

impl MarkupRate {
    /// `K = markup / base` with the rounding of the policy (`percent2`: to 0,01 %); `None` when
    /// the base is not positive.
    pub fn of(markup: Amount, base: Amount, rounding: PercentRounding) -> Option<MarkupRate> {
        if !base.is_positive() {
            return None;
        }
        let k = markup.exact().checked_div(base.exact())?;
        Some(MarkupRate(k).rounded(rounding))
    }

    /// Applies the rounding of the policy: `percent2` rounds the percentage to 0,01 % half away
    /// from zero (`K = round(K × 100, 2) / 100`, the practice of manual accounting).
    pub fn rounded(self, rounding: PercentRounding) -> MarkupRate {
        match rounding {
            PercentRounding::None => self,
            PercentRounding::Percent2 => {
                let hundred = Percent::HUNDRED.value();
                let percent =
                    (self.0.decimal() * hundred).round_dp_with_strategy(2, MidpointAwayFromZero);
                MarkupRate(Exact::new(percent / hundred))
            }
        }
    }

    /// The fraction, unrounded.
    pub fn fraction(self) -> Exact {
        self.0
    }

    /// The markup of a sale value at the percentage, to the kopeck (П(С)БО 9 п. 22: the sale
    /// value × the average percentage).
    pub fn markup_of(self, sale: Amount) -> Amount {
        sale.pro_rata(self.0, Rounding::Kopeck)
    }

    /// The percentage as text: `30,0000 %`.
    pub fn text(self) -> String {
        let p = (self.0.decimal() * Percent::HUNDRED.value())
            .round_dp_with_strategy(4, MidpointAwayFromZero);
        format!("{} %", format!("{p:.4}").replace('.', ","))
    }

    /// The percentage to four decimals, as a report shows it (`24.3750`).
    pub fn percent(self) -> Percent {
        Percent::new(
            (self.0.decimal() * Percent::HUNDRED.value())
                .round_dp_with_strategy(4, MidpointAwayFromZero),
        )
    }
}

/// Whether a stored subconto list is that of 285 of a scope (`warehouse, item`).
pub fn on_scope(sub: &[Option<String>; 3], scope: &Scope) -> bool {
    sub[0].as_deref() == Some(scope.warehouse.id().to_string().as_str())
        && scope
            .item
            .is_none_or(|i| sub[1].as_deref() == Some(i.id().to_string().as_str()))
}

/// Net effect of the step's own entries for the month on the credit of a scope's 285 (on a re-close
/// the old entries are still there while the step runs).
pub fn own_effect(entries: &[StoredGlEntry], scope: &Scope) -> Amount {
    let markup = acc::TRADE_MARKUP.code();
    let mut credit = Amount::ZERO;
    for e in entries {
        if e.entry.cr.starts_with(markup) && on_scope(&e.entry.cr_sub, scope) {
            credit += e.entry.amount;
        }
        if e.entry.dr.starts_with(markup) && on_scope(&e.entry.dr_sub, scope) {
            credit -= e.entry.amount;
        }
    }
    credit
}

/// `K = markup / (stock + realized)`; `None` when the denominator is not positive. `percent2`
/// rounds the percentage to 0.01 % (`K = round(K × 100, 2) / 100`).
pub fn average_rate(
    markup: Amount,
    stock: Amount,
    realized: Amount,
    rounding: PercentRounding,
) -> Option<MarkupRate> {
    MarkupRate::of(markup, stock + realized, rounding)
}

/// The markup of the goods sold in a month:
///
/// * nothing realized → 0;
/// * everything sold (`stock_end = 0`) → the whole markup (no markup can stay without goods);
/// * otherwise `round2(realized × markup / (realized + stock_end))` (`percent2`:
///   `round2(realized × K)` with K rounded to 0.01 %).
///
/// `None` when the denominator is not positive while there are sales (inconsistent balances).
pub fn realized_markup(
    markup: Amount,
    stock_end: Amount,
    realized: Amount,
    rounding: PercentRounding,
) -> Option<Amount> {
    if realized.is_zero() {
        return Some(Amount::ZERO);
    }
    if stock_end.is_zero() {
        return Some(markup);
    }
    let denominator = realized + stock_end;
    if !denominator.is_positive() {
        return None;
    }
    Some(match rounding {
        // Takes the product first and then the quotient, which keeps the digits of the earlier
        // code.
        PercentRounding::None => (realized.exact() * markup.exact())
            .checked_div(denominator.exact())?
            .round(Rounding::Kopeck),
        PercentRounding::Percent2 => {
            MarkupRate::of(markup, denominator, rounding)?.markup_of(realized)
        }
    })
}

/// Error of a document that needs the average percentage while the store has no sale value.
pub fn no_rate_error(store: &str) -> Error {
    Error::business(format!(
        "Немає продажної вартості для розрахунку середньої націнки: перевірте залишки 282 магазину «{store}»"
    ))
}

/// Splits a markdown between 285 and 946 (П(С)БО 9 п. 25, 28).
pub fn split_markdown(
    old_sale: Amount,
    new_sale: Amount,
    markup_on_hand: Amount,
) -> (Amount, Amount) {
    let diff = new_sale - old_sale;
    if !diff.is_negative() {
        return (Amount::ZERO, Amount::ZERO);
    }
    let markup = markup_on_hand
        .max_of(Amount::ZERO)
        .min_of(old_sale.max_of(Amount::ZERO));
    let cost_on_hand = old_sale - markup;
    if new_sale >= cost_on_hand {
        (-diff, Amount::ZERO)
    } else {
        (markup, cost_on_hand - new_sale)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    /// The example of the appendix to П(С)БО 9 (in thousands: (77 + 160) / (252 + 510) ×
    /// 540 = 168): Т_поч 252 000, ТН_поч 77 000, Т_надх 510 000, ТН_надх 160 000, Т_real 540 000.
    #[test]
    fn rtl0_standard_example() {
        let stock_end = a("252000") + a("510000") - a("540000"); // 222 000.00
        let markup = a("77000") + a("160000"); // 237 000.00
        let realized = a("540000");
        assert_eq!(stock_end, a("222000"));
        // round2(540 000 × 237 000 / 762 000) = round2(167 952.7559…) = 167 952.76
        let m = realized_markup(markup, stock_end, realized, PercentRounding::None).unwrap();
        assert_eq!(m, a("167952.76"));
        // In thousands as in the appendix: 168.
        assert_eq!(
            m.pro_rata(Exact::new("0.001".parse().unwrap()), Rounding::Hryvnia),
            a("168")
        );
        // The balance form at the month end: K = 237 000 / (222 000 + 540 000).
        let k = average_rate(markup, stock_end, realized, PercentRounding::None).unwrap();
        assert_eq!(k.markup_of(realized), m);
        // The cost of the goods sold of the appendix (without the transport costs it adds): 540 000
        // − 167 952.76 = 372 047.24.
        assert_eq!(realized - m, a("372047.24"));
    }

    #[test]
    fn rtl1_and_rtl2_percentages() {
        // ТН 6 000, Т_end 8 000, Т_real 12 000 → K = 30 %, ТН реалізації = 3 600.00
        let k = average_rate(a("6000"), a("8000"), a("12000"), PercentRounding::None).unwrap();
        assert_eq!(k.text(), "30,0000 %");
        assert_eq!(
            realized_markup(a("6000"), a("8000"), a("12000"), PercentRounding::None),
            Some(a("3600.00"))
        );
        // round2(8 424 × 3 600 / 16 200) = 1 872.00; percent2: K = 22,22 % → 1 871.81
        assert_eq!(
            realized_markup(a("3600"), a("7776"), a("8424"), PercentRounding::None),
            Some(a("1872.00"))
        );
        assert_eq!(
            realized_markup(a("3600"), a("7776"), a("8424"), PercentRounding::Percent2),
            Some(a("1871.81"))
        );
        // round2(60 000 × 19 414.69 / 79 650) = round2(14 625.0019…) = 14 625.00
        assert_eq!(
            realized_markup(a("19414.69"), a("19650"), a("60000"), PercentRounding::None),
            Some(a("14625.00"))
        );
        // RTL-3 write-off: K = 19 500 / (20 000 + 60 000) = 0.24375; 350 × K = 85.3125 → 85.31
        let k = average_rate(a("19500"), a("20000"), a("60000"), PercentRounding::None).unwrap();
        assert_eq!(k.fraction(), Exact::new("0.24375".parse().unwrap()));
        assert_eq!(k.markup_of(a("350")), a("85.31"));
    }

    #[test]
    fn edge_cases_of_the_month_end() {
        // Nothing is sold, so nothing is written off.
        assert_eq!(
            realized_markup(a("500"), a("2000"), Amount::ZERO, PercentRounding::None),
            Some(Amount::ZERO)
        );
        // Everything is sold, so the whole markup is written off.
        assert_eq!(
            realized_markup(a("123.45"), Amount::ZERO, a("1000"), PercentRounding::None),
            Some(a("123.45"))
        );
        // More returns than sales give a negative markup (a red storno).
        assert_eq!(
            realized_markup(a("300"), a("1100"), a("-100"), PercentRounding::None),
            Some(a("-30.00"))
        );
        // inconsistent balances
        assert_eq!(
            realized_markup(a("300"), a("-1100"), a("100"), PercentRounding::None),
            None
        );
        assert_eq!(
            average_rate(a("1"), Amount::ZERO, Amount::ZERO, PercentRounding::None),
            None
        );
    }

    proptest! {
        /// The markup written off never exceeds the markup available when the balances are
        /// consistent (0 ≤ ТН ≤ Т, sales positive), and it is the whole markup when everything is
        /// sold.
        #[test]
        fn written_off_markup_is_bounded(markup in 0i64..10_000_000, end in 0i64..10_000_000, real in 1i64..10_000_000) {
            let (markup, end, real) = (Amount::from_scaled(markup), Amount::from_scaled(end), Amount::from_scaled(real));
            let m = realized_markup(markup, end, real, PercentRounding::None).unwrap();
            prop_assert!(!m.is_negative());
            prop_assert!(m <= markup);
            if end.is_zero() {
                prop_assert_eq!(m, markup);
            }
        }
    }

    #[test]
    fn markdowns_within_the_markup_and_below_cost() {
        // The worked example 11.2: 6 000 → 5 400, markup 1 800 (cost 4 200 ≤ 5 400): 600 to 285.
        assert_eq!(
            split_markdown(a("6000"), a("5400"), a("1800")),
            (a("600"), Amount::ZERO)
        );
        // Below cost: 6 000 → 3 900 with markup 1 800 (cost 4 200): 1 800 to 285, 300 to 946.
        assert_eq!(
            split_markdown(a("6000"), a("3900"), a("1800")),
            (a("1800"), a("300"))
        );
        // exactly down to cost
        assert_eq!(
            split_markdown(a("6000"), a("4200"), a("1800")),
            (a("1800"), Amount::ZERO)
        );
        // A markup above the balance is capped (inconsistent data does not create 946 credit).
        assert_eq!(
            split_markdown(a("100"), a("50"), a("500")),
            (a("50"), Amount::ZERO)
        );
        // A price increase is not a markdown.
        assert_eq!(
            split_markdown(a("100"), a("150"), a("20")),
            (Amount::ZERO, Amount::ZERO)
        );
    }
}
