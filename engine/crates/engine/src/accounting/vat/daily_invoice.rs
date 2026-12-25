//! The type 11 tax invoice on the daily totals of retail sales (п. 201.4 ПКУ; п. 12 Порядку
//! № 1307). The VAT module draws up one a day for the Z-reports
//! ([`crate::caps::Cap::RetailDailyReport`]) of one group: all the Z-reports of the organization,
//! those of a store, or each Z-report on its own, as the accounting policy of the Z-report's module
//! says. That module tells the group of a Z-report (a contribution to [`DailyInvoiceGroups`]). The
//! VAT module asks it ([`daily_invoice_group`]) and reads neither the policy of another module nor
//! the fields of its document.

use crate::accounting::policy::AccountingPolicy;
use crate::error::Result;
use crate::platform::app::{
    App, BuildView, ByDocType, Contribution, Many, Point, by_doc_type_of, verify_doc_types,
};
use crate::platform::declare::Findings;
use crate::platform::document::Document;

/// Returns the group of the daily tax invoice that a Z-report belongs to under a policy. The
/// Z-reports of one day with the same group share one tax invoice (an empty text means the whole
/// organization). `Err` means that the module cannot tell the group (its option of the policy does
/// not parse): generation of the tax invoices stops with the error, because the grouping is never
/// guessed.
pub type DailyGroup = fn(&AccountingPolicy, &Document) -> Result<String>;

/// The extension point for the groups of the daily tax invoice (`Many`): the [`DailyGroup`] of a
/// document type, one per type (a type given twice is D02).
pub struct DailyInvoiceGroups;

// surface: the point DailyInvoiceGroups — The extension point for the groups of the daily tax
// invoice (`Many`).
impl Point for DailyInvoiceGroups {
    type Item = ByDocType<DailyGroup>;
    type Arity = Many;
    const NAME: &'static str = "daily_invoice_groups";

    fn verify(items: &[Contribution<Self::Item>], view: &BuildView<'_>, out: &mut Findings) {
        verify_doc_types(Self::NAME, items, view, out);
    }
}

/// Returns the group of the daily tax invoice of the Z-report `doc` under `policy`, as its module
/// tells it. An empty group means one tax invoice a day for the organization. A type whose module
/// declares no grouping (no contribution, so nothing to choose) also gets an empty group. The error
/// of the module (its option does not parse) goes to the caller.
pub fn daily_invoice_group(app: &App, policy: &AccountingPolicy, doc: &Document) -> Result<String> {
    let Some(group) = by_doc_type_of(app.contributions::<DailyInvoiceGroups>(), &doc.doc_type)
    else {
        return Ok(String::new());
    };
    group.run(|g| (g.item())(policy, doc))
}

// ---------------------------------------------------------------------------------------------
// The VAT of a day and the lines of its tax invoice: one function for the posting of the Z-report
// and the tax invoice of type 11.
// ---------------------------------------------------------------------------------------------

use kernel::{Amount, Exact, Price, Qty};

use super::rates::{VatRate, VatRates};

/// The VAT at one rate of a day (or of a shift with the fiscal totals of its tax groups): on the
/// sales and on the returns of the same day. `sales − returns` is the VAT of the net total of the
/// rate, which is the VAT of the tax invoice of the day. It is computed from the total of the rate,
/// as the ПРРО does in the Z-report (п. 201.4 ПКУ: the tax invoice is on the net total of the day),
/// so the liabilities the Z-report books and the tax invoice never differ by a kopeck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DayVat {
    pub sales: Amount,
    pub returns: Amount,
}

impl DayVat {
    /// Returns the VAT of the net total of the rate.
    pub fn net(self) -> Amount {
        self.sales - self.returns
    }
}

/// Returns the VAT at `rate` for a day with sales `sales` and same-day returns `returns` (amounts
/// with VAT). If the Z-report states the fiscal VAT of the tax group (`fiscal`: of the sales, of
/// the returns), it is used. Otherwise the VAT of the sales is computed from their total, and the
/// VAT of the returns is its difference from the VAT of the net total. A rate that bears no VAT
/// (zero, exempt, not an object) gives zeros.
pub fn day_vat(
    rates: &VatRates,
    rate: VatRate,
    sales: Amount,
    returns: Amount,
    fiscal: Option<(Amount, Amount)>,
) -> DayVat {
    if !rate.is_taxed() {
        return DayVat {
            sales: Amount::ZERO,
            returns: Amount::ZERO,
        };
    }
    if let Some((s, r)) = fiscal {
        return DayVat {
            sales: s,
            returns: r,
        };
    }
    let of = |gross: Amount| {
        rates
            .in_gross(rate, kernel::GrossAmount::from_amount(gross))
            .vat()
    };
    let sales_vat = of(sales);
    DayVat {
        sales: sales_vat,
        returns: sales_vat - of(sales - returns),
    }
}

/// A sale (`qty`, `gross` positive) or a same-day return (negative) of the goods `key` at the
/// price `price` with VAT per unit, of one rate.
#[derive(Debug, Clone, PartialEq)]
pub struct DayCheck<K> {
    pub key: K,
    pub price: Price,
    pub qty: Qty,
    pub gross: Amount,
}

/// A line of the tax invoice of a day: the goods `key` at the price `price` with VAT, the net
/// quantity, the amount with VAT, the VAT and the price of supply without VAT (графа 7).
#[derive(Debug, Clone, PartialEq)]
pub struct DayInvoiceLine<K> {
    pub key: K,
    pub qty: Qty,
    pub gross: Amount,
    pub vat: Amount,
    pub net_price: Price,
    /// The indexes of the checks the line sums (the sales and the same-day returns): the caller
    /// takes from them what only its rows know — the codes of the units.
    pub checks: Vec<usize>,
}

/// Returns the lines of the tax invoice of a day for one rate (п. 201.4 ПКУ; Порядок № 1307 п. 14,
/// 16): the sales less the same-day returns of the same goods at the same price. For example, a
/// return of one bottle leaves the line of that goods at 19 × 259,00 and touches no other line.
/// Each line has the quantity and the price of supply without VAT (`price / (1 + rate)` to the
/// scale of a price: 259,00 / 1,2 = 215,8333). `vat` is the VAT of the net total of the rate
/// ([`day_vat`]); [`line_vats`] distributes it over the lines, so they add up to it. Fully returned
/// goods give no line.
pub fn day_invoice_lines<K: Clone + PartialEq>(
    rates: &VatRates,
    rate: VatRate,
    checks: &[DayCheck<K>],
    vat: Amount,
) -> Vec<DayInvoiceLine<K>> {
    let mut lines: Vec<DayInvoiceLine<K>> = Vec::new();
    // Takes the sales first, then the returns. A return goes to the line of the same goods at the
    // same price, or else to a line of the same goods (a price rounded differently in the check).
    let (sales, returns): (Vec<usize>, Vec<usize>) =
        (0..checks.len()).partition(|&n| checks[n].qty.is_positive());
    for n in sales.into_iter().chain(returns) {
        let c = &checks[n];
        let exact = lines
            .iter()
            .position(|l| l.key == c.key && l.net_price == c.price);
        let found = exact.or_else(|| {
            (!c.qty.is_positive())
                .then(|| lines.iter().position(|l| l.key == c.key))
                .flatten()
        });
        match found {
            Some(i) => {
                lines[i].qty += c.qty;
                lines[i].gross += c.gross;
                lines[i].checks.push(n);
            }
            // While the lines are summed, `net_price` holds the price with VAT.
            None => lines.push(DayInvoiceLine {
                key: c.key.clone(),
                qty: c.qty,
                gross: c.gross,
                vat: Amount::ZERO,
                net_price: c.price,
                checks: vec![n],
            }),
        }
    }
    lines.retain(|l| l.gross.is_positive() && l.qty.is_positive());
    let grosses: Vec<Amount> = lines.iter().map(|l| l.gross).collect();
    let vats = line_vats(rates, rate, &grosses, vat);
    // The price with VAT / (1 + rate); a rate that bears no VAT: the price of the check.
    let one = Exact::from(Price::from_int(1));
    let divisor = match rates.percent(rate) {
        Some(p) => one + Exact::from(p),
        None => one,
    };
    for (l, v) in lines.iter_mut().zip(vats) {
        l.vat = v;
        // The divisor is at least one: the division always has a result.
        if let Some(net) = Exact::from(l.net_price).checked_div(divisor) {
            l.net_price = net.to_price();
        }
    }
    lines
}

/// Distributes `vat`, the VAT of one rate of a tax invoice of a day, over its lines with VAT
/// `grosses`. Every line gets the VAT of its own amount (`gross × rate / (1 + rate)`) rounded down
/// or up to the kopeck, and the kopecks left to reach `vat` go one each to the lines with the
/// largest dropped fractions ([`super::math::distribute`]). So the lines add up to the VAT of the
/// day that the Z-report booked, and every line stays within the kopeck that a row of the tax
/// invoice keeps against its volume (графа 10 × ставка, Порядок № 1307 п. 16). Putting the whole
/// rounding remainder on the largest line would break this: with `Amount::allocate`, 467,60 → 77,92
/// of 77,9333 would make the tax invoice recompute that row to 77,94 and exceed the Z-report by
/// 0,02.
///
/// If the lines cannot reach `vat` this way (a fiscal VAT of the ПРРО is off the VAT of the amounts
/// by more than a kopeck a line), the rest stays on the largest line, so the lines still add up to
/// what the Z-report booked (п. 201.4 ПКУ). A rate without VAT gives zeros.
pub fn line_vats(rates: &VatRates, rate: VatRate, grosses: &[Amount], vat: Amount) -> Vec<Amount> {
    let mut vats = super::math::distribute(
        rates,
        super::math::LinesBase::Gross,
        rate.code(),
        grosses,
        vat,
    );
    let rest = vat - vats.iter().copied().sum::<Amount>();
    if !rest.is_zero()
        && let Some(largest) = (0..grosses.len()).max_by_key(|&i| grosses[i].abs())
    {
        vats[largest] += rest;
    }
    vats
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn a_same_day_return_lowers_the_line_of_its_goods() {
        // Горілка 20 × 259,00, сигарети 50 × 129,00, повернення 1 × 259,00
        let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2026, 11, 20));
        let dv = day_vat(&rates, VatRate::Twenty, a("11630"), a("259"), None);
        assert_eq!(
            (dv.sales, dv.returns, dv.net()),
            (a("1938.33"), a("43.16"), a("1895.17"))
        );
        let checks = [
            DayCheck {
                key: "vodka",
                price: Price::from_int(259),
                qty: Qty::from_int(20),
                gross: a("5180"),
            },
            DayCheck {
                key: "cigs",
                price: Price::from_int(129),
                qty: Qty::from_int(50),
                gross: a("6450"),
            },
            DayCheck {
                key: "vodka",
                price: Price::from_int(259),
                qty: Qty::from_int(-1),
                gross: a("-259"),
            },
        ];
        let lines = day_invoice_lines(&rates, VatRate::Twenty, &checks, dv.net());
        assert_eq!(lines.len(), 2);
        assert_eq!(
            (lines[0].key, lines[0].qty, lines[0].gross, lines[0].vat),
            ("vodka", Qty::from_int(19), a("4921"), a("820.17"))
        );
        // The sale of the vodka and its return; the cigarettes alone.
        assert_eq!(
            (&lines[0].checks, &lines[1].checks),
            (&vec![0, 2], &vec![1])
        );
        assert_eq!(lines[0].net_price, Price::new("215.8333".parse().unwrap()));
        assert_eq!(
            (lines[1].key, lines[1].qty, lines[1].vat, lines[1].net_price),
            (
                "cigs",
                Qty::from_int(50),
                a("1075"),
                Price::new("107.5".parse().unwrap())
            )
        );
    }

    #[test]
    fn every_line_is_within_a_kopeck_of_the_vat_of_its_amount() {
        // Retail demo database (ЗРП 20.11.2025): fiscal VAT 319,38 on 1 916,30. The VAT of each
        // line is amount / 6 rounded down (319,36 in total), plus one kopeck each to the first two
        // of the lines with the largest dropped fraction.
        let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2025, 11, 20));
        let grosses: Vec<Amount> = [
            "313.20", "467.60", "289.00", "187.20", "442.00", "24.30", "193.00",
        ]
        .into_iter()
        .map(a)
        .collect();
        let vats = line_vats(&rates, VatRate::Twenty, &grosses, a("319.38"));
        let expected: Vec<Amount> = ["52.20", "77.93", "48.17", "31.20", "73.67", "4.05", "32.16"]
            .into_iter()
            .map(a)
            .collect();
        assert_eq!(vats, expected);
        // A fiscal VAT out of reach (120,00 / 6 + 60,00 / 6 = 30,00 against 30,05): every line gets
        // a kopeck (20,01 + 10,01), and the rest, 0,03, goes to the largest line, so the sum is the
        // booked one.
        let vats = line_vats(&rates, VatRate::Twenty, &[a("120"), a("60")], a("30.05"));
        assert_eq!(vats, vec![a("20.04"), a("10.01")]);
        assert_eq!(
            line_vats(&rates, VatRate::Exempt, &[a("270")], Amount::ZERO),
            vec![Amount::ZERO]
        );
    }

    proptest::proptest! {
        /// The lines of a day without fiscal totals: the sales of a few goods less the same-day
        /// returns of a part of them at the same price. The lines add up to the net total of the
        /// day and to the VAT of that total ([`day_vat`]), and every line is within a kopeck of the
        /// VAT of its own amount (`gross / 6`).
        #[test]
        fn the_lines_add_up_to_the_day(
            goods in proptest::collection::vec((1i64..100_000, 1i64..2_000, 0i64..2_000), 1..6),
        ) {
            let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2026, 11, 20));
            let mut checks = Vec::new();
            let (mut sales, mut returns) = (Amount::ZERO, Amount::ZERO);
            for (key, (kopecks, qty, back)) in goods.iter().enumerate() {
                let back = back % (qty + 1);
                let sold = Amount::from_scaled(kopecks * qty);
                let price = Price::from_scaled(kopecks * 100);
                sales += sold;
                checks.push(DayCheck {
                    key,
                    price,
                    qty: Qty::from_int(*qty),
                    gross: sold,
                });
                if back > 0 {
                    let returned = Amount::from_scaled(kopecks * back);
                    returns += returned;
                    checks.push(DayCheck {
                        key,
                        price,
                        qty: Qty::from_int(-back),
                        gross: -returned,
                    });
                }
            }
            let vat = day_vat(&rates, VatRate::Twenty, sales, returns, None).net();
            let lines = day_invoice_lines(&rates, VatRate::Twenty, &checks, vat);
            proptest::prop_assert_eq!(lines.iter().map(|l| l.vat).sum::<Amount>(), vat);
            proptest::prop_assert_eq!(lines.iter().map(|l| l.gross).sum::<Amount>(), sales - returns);
            for l in &lines {
                // Each line is within a kopeck of the VAT of its amount (gross / 6): |6 × VAT −
                // gross| is under 6 kopecks.
                let off = (l.vat + l.vat + l.vat + l.vat + l.vat + l.vat - l.gross).abs();
                proptest::prop_assert!(
                    off < Amount::from_scaled(6),
                    "{:?}: {} against {} / 6", l.key, l.vat, l.gross
                );
            }
        }
    }

    #[test]
    fn fiscal_vat_of_the_groups_is_taken_as_it_is() {
        let rates = crate::accounting::testing::vat_rates_on(kernel::date!(2026, 11, 12));
        let dv = day_vat(
            &rates,
            VatRate::Twenty,
            a("500"),
            a("50"),
            Some((a("83.33"), a("8.33"))),
        );
        assert_eq!(dv.net(), a("75"));
        let none = day_vat(&rates, VatRate::Exempt, a("270"), Amount::ZERO, None);
        assert_eq!(none.net(), Amount::ZERO);
    }
}
