//! The unit price without VAT in a row of a tax invoice or an adjustment calculation (графа 7 of
//! J1201016 / J1201216): up to 12 decimals, the shortest fraction that gives the row's amount.

use rust_decimal::Decimal;

use crate::Amount;

/// The unit price without VAT in a row of a tax invoice or an adjustment (графа 7): up to
/// [`PRICE_MAX_SCALE`] decimals (`RXXXXG6`, `Decimal12Column_R` of J1201016, J1201216), not the
/// 4-decimal [`crate::Price`] of supply documents. A VAT-inclusive price on a receipt (20,00) has
/// no price without VAT in kopecks (16,666…): with 4 decimals, 5 000 × 16,6667 = 83 333,50 against
/// the amount of 83 333,33 in the Z-report. Порядок № 1307 п. 16 пп. 5 — «у гривнях з копійками,
/// якщо інше не передбачено»; ДПС реєструє ціну з більшою кількістю знаків (ЗІР 101.16 № 38229,
/// 101.29 № 42694). Kept normalized; stored as text with at least 4 decimals (`20.0000`,
/// `16.666666`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
#[repr(transparent)]
pub struct InvoicePrice(Decimal);

/// The most decimals графа 7 has on the form.
pub const PRICE_MAX_SCALE: u32 = 12;

impl InvoicePrice {
    /// No price.
    pub const ZERO: InvoicePrice = InvoicePrice(Decimal::ZERO);

    /// A price from a decimal (normalized).
    pub fn of(value: Decimal) -> Self {
        InvoicePrice(value.normalize())
    }

    /// A price from a supply document price.
    pub fn of_price(price: crate::Price) -> Self {
        Self::of(price.decimal())
    }

    /// The number.
    pub fn value(self) -> Decimal {
        self.0
    }

    pub fn is_zero(self) -> bool {
        self.0.is_zero()
    }

    pub fn is_positive(self) -> bool {
        self.0.is_sign_positive() && !self.0.is_zero()
    }

    pub fn is_negative(self) -> bool {
        self.0.is_sign_negative() && !self.0.is_zero()
    }

    /// The stored text: at least 4 decimals as the prices of the documents (`20.0000`), more when
    /// the price has them (`16.666666`).
    pub fn text(self) -> String {
        let mut p = self.0;
        if p.scale() < 4 {
            p.rescale(4);
        }
        p.to_string()
    }

    /// The price as the accountant reads it: at least kopecks, a decimal comma (`100,00`,
    /// `16,666666`).
    pub fn shown(self) -> String {
        let mut p = self.0.normalize();
        if p.scale() < 2 {
            p.rescale(2);
        }
        p.to_string().replace('.', ",")
    }

    /// The price графа 7 states for the volume `amount` (графа 10) of `qty` (графа 6); the volume
    /// is that of the primary document and never moves to the product. The first that fits:
    ///
    /// 1. `hint` (the price of the primary document) in kopecks, when the product rounds to the
    ///    volume half up, **also upwards**: 1,253 кг × 45,37 = 56,84861 → 56,85.
    /// 2. `hint` of more decimals, when the product needs no rounding up:
    ///    `amount ≤ qty × price < amount + 0,005` — the criterion of ЗІР 101.16 № 32703 (the
    ///    product cut to kopecks «не призводить до збільшення такого знаку на «1»»).
    /// 3. The price in kopecks nearest to `amount / qty`, as in 1: 333,3333 × 2,00 = 666,6666 →
    ///    666,67.
    /// 4. The shortest fraction of 2 to [`PRICE_MAX_SCALE`] decimals that meets the criterion of 2
    ///    — no price in kopecks gives the volume.
    ///
    /// Items 1 and 3 go against the criterion of ЗІР on purpose: the quantity, the price and the
    /// volume are those of the primary document (пп. «е», «є» п. 201.1 ПКУ), графа 7 is «у гривнях
    /// з копійками, якщо інше не передбачено чинним законодавством» (Порядок № 1307 п. 16 пп. 5),
    /// and the price that meets it (45,3712) is in no document. ЗІР is a position of the ДПС, not a
    /// norm, and says itself that the Порядок has no rules of rounding; no source names a refusal
    /// of the ЄРПН for it (Порядок № 1246 п. 12, п. 201.10 ПКУ; what its control does —
    /// unverified). Only a fractional quantity has such a row: the product of a whole one with a
    /// price in kopecks is exact.
    ///
    /// `None`: no positive quantity or a negative volume (the rows of a change of an adjustment
    /// take the price of the row they change).
    ///
    /// Хліб 5 000 шт на 83 333,33 — 16,666666; горілка 1 000 шт на 215 833,33 — 215,83333; чипси 2
    /// шт на 160,84 — 80,42.
    pub fn fit(amount: Amount, qty: Decimal, hint: Option<InvoicePrice>) -> Option<Self> {
        let (a, q) = (amount.decimal(), qty);
        if q <= Decimal::ZERO || a.is_sign_negative() {
            return None;
        }
        // The criterion of ЗІР № 32703: the product rounds to the volume without raising its last
        // kopeck.
        let half = Amount::from_scaled(1).decimal() / Decimal::TWO;
        let gives = |p: Decimal| {
            let x = q * p;
            a <= x && x < a + half
        };
        // A price in kopecks whose product rounds to the volume, also upwards (items 1 and 3).
        let rounds = |p: Decimal| p.scale() <= 2 && Amount::new(q * p) == amount;
        if let Some(h) =
            hint.filter(|h| h.0.scale() <= PRICE_MAX_SCALE && (rounds(h.0) || gives(h.0)))
        {
            return Some(h);
        }
        let kopecks = (a / q).round_dp_with_strategy(2, crate::ROUNDING);
        if rounds(kopecks) {
            return Some(Self::of(kopecks));
        }
        let exact = a / q;
        (2..=PRICE_MAX_SCALE)
            .map(|dp| {
                exact.round_dp_with_strategy(dp, rust_decimal::RoundingStrategy::AwayFromZero)
            })
            .find(|p| gives(*p))
            .or_else(|| Some(exact.round_dp_with_strategy(PRICE_MAX_SCALE, crate::ROUNDING)))
            .map(Self::of)
    }

    /// Whether the amount `amount` of `qty` is the product `qty × price` at the precision of the
    /// price: within half a kopeck of rounding plus half a unit of the price's last decimal for
    /// each unit (16,6667 for 5 000 шт gives ±0,255). An amount further off is not the product of
    /// this row: a quantity or a price has changed since.
    pub fn gives(self, amount: Amount, qty: Decimal) -> bool {
        let unit = Decimal::new(5, self.0.scale() + 1);
        let tolerance = Amount::from_scaled(1).decimal() / Decimal::TWO + qty.abs() * unit;
        (amount.decimal() - qty * self.0).abs() <= tolerance
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amount(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn the_price_gives_the_volume_of_the_primary_document() {
        let fit = |a: &str, q: i64, hint: Option<&str>| {
            InvoicePrice::fit(
                amount(a),
                Decimal::from(q),
                hint.map(|h| InvoicePrice::of(h.parse().unwrap())),
            )
            .unwrap()
            .text()
        };
        // хліб 5 000 шт на 83 333,33: 16,6667 дало б 83 333,50 — шість знаків
        assert_eq!(fit("83333.33", 5000, Some("16.6667")), "16.666666");
        // горілка 1 000 шт на 215 833,33 — п'ять знаків
        assert_eq!(fit("215833.33", 1000, Some("215.8333")), "215.83333");
        // чипси 2 шт на 160,84: 2 × 80,4167 = 160,8334 — копійка вниз, тож 80,42
        assert_eq!(fit("160.84", 2, Some("80.4167")), "80.4200");
        // ціна документа, що дає обсяг, лишається: 5 × 20,00
        assert_eq!(fit("100", 5, Some("20")), "20.0000");
        // ЗІР 101.16 № 32703: добуток не піднімає останньої копійки
        for (a, q) in [
            ("389.67", 4),
            ("1666.67", 100),
            ("0.01", 3),
            ("999999.99", 7),
        ] {
            let p = InvoicePrice::fit(amount(a), Decimal::from(q), None).unwrap();
            let x = Decimal::from(q) * p.value();
            assert!(amount(a).decimal() <= x && x < amount(a).decimal() + Decimal::new(5, 3));
            assert!(p.value().scale() <= PRICE_MAX_SCALE);
        }
        // частка: 333,3333 × 2,00 = 666,6666 → 666,67 — ціна в копійках, хоч добуток округлено вгору
        let share = InvoicePrice::fit(amount("666.67"), "333.3333".parse().unwrap(), None);
        assert_eq!(share.map(InvoicePrice::text).as_deref(), Some("2.0000"));
        // ваговий товар 0,125 кг × 218,37 = 27,29625 → 27,30: ціна документа, а не 27,30 / 0,125 = 218,40
        let weighed = InvoicePrice::fit(
            amount("27.30"),
            "0.125".parse().unwrap(),
            Some(InvoicePrice::of("218.37".parse().unwrap())),
        );
        assert_eq!(weighed.map(InvoicePrice::text).as_deref(), Some("218.3700"));
        assert!(InvoicePrice::fit(amount("10"), Decimal::ZERO, None).is_none());
    }

    #[test]
    fn a_volume_the_price_cannot_give_is_stale() {
        let q = Decimal::from(5000);
        let p = |s: &str| InvoicePrice::of(s.parse().unwrap());
        // 16,6667 (чотири знаки) дає 83 333,33 з точністю ціни: ±0,255
        assert!(p("16.6667").gives(amount("83333.33"), q));
        // 16,666666 — ±0,0075
        assert!(p("16.666666").gives(amount("83333.33"), q));
        assert!(!p("16.666666").gives(amount("83333.35"), q));
        // 2 × 10,00 не дає 100,00 — кількість змінили
        assert!(!InvoicePrice::of(Decimal::from(10)).gives(amount("100"), Decimal::from(2)));
    }
}
