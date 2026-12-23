//! Amounts of document rows: the line amounts at a VAT mode and the rows prepared for posting
//! with their hryvnia amounts.

use engine::fx::{DocumentValuation, RowCur, RowUah};
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, TypedRow};
use engine::vat::math::LinesBase;
use engine::vat::{self, VatRate};
use kernel::{CurAmount, Currency};

use super::VatMode;
use crate::documents::model::LineFields;

/// Amounts of one document row in the document (contract) currency.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LineAmounts {
    /// `price × qty`.
    pub amount: Amount,
    pub vat: Amount,
    /// Amount with VAT.
    pub total: Amount,
}

impl LineAmounts {
    /// Amount without VAT.
    pub fn net(&self) -> Amount {
        self.total - self.vat
    }

    /// The row of the hryvnia valuation of a document (`engine::fx::DocumentValuation::rows`)
    /// at the rate code `rate`.
    pub fn row(&self, rate: &str) -> RowCur {
        RowCur {
            total: self.total,
            vat: self.vat,
            rate: VatRate::parse(rate),
        }
    }

    /// The amounts with the opposite sign.
    pub fn negated(&self) -> LineAmounts {
        LineAmounts {
            amount: -self.amount,
            vat: -self.vat,
            total: -self.total,
        }
    }
}

/// The amounts of a row from its quantity, price, VAT rate code and VAT mode, taking the row on its
/// own (as a one-row document; [`compute_lines`] handles the rows of a document). Rates without VAT
/// (`exempt`) and the mode `none` give zero VAT.
pub fn compute_line(
    rates: &vat::VatRates,
    qty: Qty,
    price: Price,
    rate: &str,
    mode: VatMode,
) -> LineAmounts {
    let amount = price * qty;
    match mode {
        VatMode::Included => LineAmounts {
            amount,
            vat: vat::in_gross(rates, amount, rate),
            total: amount,
        },
        VatMode::Excluded => {
            let vat = vat::on_net(rates, amount, rate);
            LineAmounts {
                amount,
                vat,
                total: amount + vat,
            }
        }
        VatMode::None => LineAmounts {
            amount,
            vat: Amount::ZERO,
            total: amount,
        },
    }
}

/// The amounts of the rows of a document, each given as `(rate code, price × qty)`, at a VAT mode.
/// The VAT of each rate is computed on the document's total volume at that rate and distributed
/// over its rows by the largest remainder (Порядок № 1307 п. 16; [`engine::vat::math::by_lines`]).
/// For three rows of 10,03 without VAT at 20 %, the VAT is 2,01 + 2,01 + 2,00 = 30,09 × 20 % =
/// 6,02, not 3 × 2,01. A single row, or rows whose rounded VAT already adds up, keep the VAT of
/// [`compute_line`].
pub fn amounts_of(
    rates: &vat::VatRates,
    rows: &[(&str, Amount)],
    mode: VatMode,
) -> Vec<LineAmounts> {
    let vats = match mode {
        VatMode::Included => vat::math::by_lines(rates, vat::math::LinesBase::Gross, rows),
        VatMode::Excluded => vat::math::by_lines(rates, vat::math::LinesBase::Net, rows),
        VatMode::None => vec![Amount::ZERO; rows.len()],
    };
    rows.iter()
        .zip(vats)
        .map(|((_, amount), vat)| LineAmounts {
            amount: *amount,
            vat,
            total: match mode {
                VatMode::Excluded => *amount + vat,
                VatMode::Included | VatMode::None => *amount,
            },
        })
        .collect()
}

/// [`amounts_of`] of rows given by quantity, price and rate code.
pub fn compute_lines(
    rates: &vat::VatRates,
    rows: &[(Qty, Price, &str)],
    mode: VatMode,
) -> Vec<LineAmounts> {
    let amounts: Vec<(&str, Amount)> = rows
        .iter()
        .map(|(qty, price, rate)| (*rate, *price * *qty))
        .collect();
    amounts_of(rates, &amounts, mode)
}

/// A row of a trade table prepared for posting: its amounts in the currency of the contract
/// ([`Line::currency`]) and in hryvnias. The row's own other fields (the cost of a return, the
/// account of a service) are read from the typed row with the same index.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Index of the row in its table.
    pub index: usize,
    pub item: Id,
    pub qty: Qty,
    pub rate: String,
    /// The contract currency: the currency of [`Line::cur`].
    pub currency: Currency,
    /// Amounts in the contract currency.
    pub cur: LineAmounts,
    /// Amounts in UAH: the row's share of the debt with VAT, its VAT base and VAT (for a hryvnia
    /// row its own amounts; for a foreign-currency row, those from [`assign_uah`]).
    pub uah: RowUah,
}

impl Line {
    /// A row with the hryvnia amounts equal to the amounts of the document `cur` (a hryvnia
    /// document; [`assign_uah`] revalues a foreign-currency one).
    pub fn new(
        index: usize,
        item: Id,
        qty: Qty,
        rate: String,
        cur: LineAmounts,
        currency: Currency,
    ) -> Self {
        Line {
            index,
            item,
            qty,
            uah: cur.row(&rate).in_hryvnias(),
            rate,
            currency,
            cur,
        }
    }

    /// The row's 1-based line number ([`super::line_no`]).
    pub fn line_no(&self) -> i64 {
        super::line_no(self.index)
    }

    /// The amount with VAT in the contract currency.
    pub fn cur_total(&self) -> CurAmount {
        CurAmount::new(self.cur.total, self.currency)
    }

    /// The VAT in the contract currency.
    pub fn cur_vat(&self) -> CurAmount {
        CurAmount::new(self.cur.vat, self.currency)
    }

    /// The amount without VAT in the contract currency.
    pub fn cur_net(&self) -> CurAmount {
        CurAmount::new(self.cur.net(), self.currency)
    }
}

/// A typed row of a trade table: its item and its amounts ([`LineFields`]).
pub trait TradeRow {
    fn item(&self) -> Ref<Item>;
    fn line(&self) -> &LineFields;
}

macro_rules! trade_row {
    ($($ty:ty),* $(,)?) => {$(
        impl TradeRow for $ty {
            fn item(&self) -> Ref<Item> {
                self.item
            }
            fn line(&self) -> &LineFields {
                &self.line
            }
        }
    )*};
}

trade_row!(
    crate::documents::model::GoodsRow,
    crate::documents::model::SaleGoodsRow,
    crate::documents::model::SaleServiceRow,
    crate::documents::model::ServiceRow,
    crate::documents::purchase_receipt::model::ReceiptGoodsRow,
    crate::documents::purchase_receipt::model::ReceiptServiceRow,
    crate::documents::customer_return::model::CustomerReturnGoodsRow,
    crate::documents::supplier_return::model::SupplierReturnGoodsRow,
);

/// The lines of the typed rows of a one-table document, with amounts recalculated from quantity,
/// price and rate in the contract's currency `currency`, and the VAT of the document by rate
/// ([`amounts_of`]). UAH amounts equal the currency amounts; use [`assign_uah`] for
/// foreign-currency documents. For a two-table document use [`read_doc_lines`].
pub fn read_lines<R: TradeRow>(
    rates: &vat::VatRates,
    rows: &[R],
    mode: VatMode,
    currency: Currency,
) -> Vec<Line> {
    let mut lines = raw_lines(rows, mode, currency);
    document_vat(rates, &mut lines.iter_mut().collect::<Vec<_>>(), mode);
    lines
}

/// The lines of a two-table document (goods and services): [`read_lines`] with the VAT of every
/// rate computed over the rows of both tables together, since one document has one VAT per rate.
pub fn read_doc_lines<G: TradeRow, S: TradeRow>(
    rates: &vat::VatRates,
    goods: &[G],
    services: &[S],
    mode: VatMode,
    currency: Currency,
) -> (Vec<Line>, Vec<Line>) {
    let mut g = raw_lines(goods, mode, currency);
    let mut s = raw_lines(services, mode, currency);
    document_vat(
        rates,
        &mut g.iter_mut().chain(s.iter_mut()).collect::<Vec<_>>(),
        mode,
    );
    (g, s)
}

/// The lines of typed rows with their rate and the amount `price × qty`, the VAT not yet set.
fn raw_lines<R: TradeRow>(rows: &[R], mode: VatMode, currency: Currency) -> Vec<Line> {
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let l = row.line();
            let rate = effective_rate_of(l.vat_rate, mode);
            let amount = l.price * l.qty;
            let cur = LineAmounts {
                amount,
                vat: Amount::ZERO,
                total: amount,
            };
            Line::new(index, row.item().id(), l.qty, rate, cur, currency)
        })
        .collect()
}

/// Sets the VAT of one document's lines in its currency ([`amounts_of`]) and sets their hryvnia
/// amounts equal to them ([`Line::new`]).
fn document_vat(rates: &vat::VatRates, lines: &mut [&mut Line], mode: VatMode) {
    let rows: Vec<(String, Amount)> = lines
        .iter()
        .map(|l| (l.rate.clone(), l.cur.amount))
        .collect();
    let refs: Vec<(&str, Amount)> = rows.iter().map(|(r, a)| (r.as_str(), *a)).collect();
    for (line, cur) in lines.iter_mut().zip(amounts_of(rates, &refs, mode)) {
        line.uah = cur.row(&line.rate).in_hryvnias();
        line.cur = cur;
    }
}

/// VAT rate code of a typed row under a mode: [`effective_rate`] of its rate.
pub fn effective_rate_of(rate: Option<VatRate>, mode: VatMode) -> String {
    let rate = match mode {
        VatMode::None if rate == Some(VatRate::NotObject) => VatRate::NotObject,
        VatMode::None => VatRate::Exempt,
        // saturate: a row without a rate under a VAT mode takes the basic rate 20 % (пп. «а» п. 193.1 ПКУ)
        VatMode::Included | VatMode::Excluded => rate.unwrap_or(VatRate::Twenty),
    };
    rate.code().to_string()
}

/// VAT rate code of a row under a mode (`EXEMPT` when the mode has no VAT or the rate is blank).
/// A row that is not an object of VAT (`NOT_OBJECT`, пп. «б» п. 185.1, ст. 196 ПКУ) keeps its
/// rate under any mode: it is not an exempt supply (ст. 197 ПКУ).
pub fn effective_rate(row: &Row, mode: VatMode) -> Result<String> {
    // An unknown code is the error of the field.
    Ok(effective_rate_of(row.read(LineFields::F.vat_rate)?, mode))
}

/// Sets the hryvnia amounts of a document's lines under its valuation `v` (the debt in UAH with the
/// part an advance covers, `engine::fx::document_valuation`), by the single rule of the core
/// (`engine::fx::DocumentValuation::rows`: every line's share of the debt, its VAT base and VAT in
/// hryvnias). The lines of a hryvnia document keep their amounts.
pub fn assign_uah(
    rates: &vat::VatRates,
    lines: &mut [&mut Line],
    v: &DocumentValuation,
    mode: VatMode,
) -> Result<()> {
    let rows: Vec<RowCur> = lines.iter().map(|l| l.cur.row(&l.rate)).collect();
    let prices = match mode {
        VatMode::Excluded => Some(LinesBase::Net),
        VatMode::Included => Some(LinesBase::Gross),
        VatMode::None => None,
    };
    for (line, uah) in lines.iter_mut().zip(v.rows(rates, &rows, prices)?) {
        line.uah = uah;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kernel::FxRate;
    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    fn vr() -> engine::vat::VatRates {
        engine::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }
    fn p(s: &str) -> Price {
        s.parse().unwrap()
    }

    #[test]
    fn line_with_vat_included() {
        // 3 × 40.00 = 120.00; VAT = 120 × 0.2 / 1.2 = 20.00
        let l = compute_line(&vr(), q("3"), p("40"), "20", VatMode::Included);
        assert_eq!(
            (l.amount, l.vat, l.total),
            (a("120.00"), a("20.00"), a("120.00"))
        );
        assert_eq!(l.net(), a("100.00"));
    }

    #[test]
    fn line_with_vat_on_top() {
        // 2.5 × 10.10 = 25.25; VAT 7% = 1.7675 → 1.77; total 27.02
        let l = compute_line(&vr(), q("2.5"), p("10.10"), "7", VatMode::Excluded);
        assert_eq!(
            (l.amount, l.vat, l.total),
            (a("25.25"), a("1.77"), a("27.02"))
        );
    }

    #[test]
    fn line_rounding_of_included_vat() {
        // 1 × 100.01 incl. 20%: 100.01 / 6 = 16.668… → 16.67
        let l = compute_line(&vr(), q("1"), p("100.01"), "20", VatMode::Included);
        assert_eq!(l.vat, a("16.67"));
        assert_eq!(l.net(), a("83.34"));
    }

    #[test]
    fn lines_without_vat() {
        let l = compute_line(&vr(), q("2"), p("50"), "EXEMPT", VatMode::Included);
        assert_eq!((l.vat, l.total), (Amount::ZERO, a("100.00")));
        let l = compute_line(&vr(), q("2"), p("50"), "20", VatMode::None);
        assert_eq!((l.vat, l.total), (Amount::ZERO, a("100.00")));
        let l = compute_line(&vr(), q("2"), p("50"), "0", VatMode::Excluded);
        assert_eq!((l.vat, l.total), (Amount::ZERO, a("100.00")));
    }

    fn line(qty: &str, price: &str, mode: VatMode) -> Line {
        let cur = compute_line(&vr(), q(qty), p(price), "20", mode);
        Line::new(0, Id::new(), q(qty), "20".into(), cur, Currency::USD)
    }

    fn usd(rate: &str) -> FxRate {
        FxRate::entered(Currency::USD, rate.parse().unwrap()).unwrap()
    }

    #[test]
    fn the_hryvnias_of_the_lines_are_those_of_the_valuation_of_the_core() {
        // The hryvnia VAT follows the document's VAT mode in the core's calculation
        // (`engine::fx::DocumentValuation::rows`; its tests are the rule). With prices without VAT,
        // the base is at the rate: 1 000.03 USD × 41.2345 → 41 235.74, and VAT 8 247.15 of the debt
        // 49 483.05.
        let money = usd("41.2345");
        let mut l = line("1", "1000.03", VatMode::Excluded);
        let v = DocumentValuation::at_rate(l.cur_total(), &money).unwrap();
        assign_uah(&vr(), &mut [&mut l], &v, VatMode::Excluded).unwrap();
        assert_eq!(
            (l.uah.total, l.uah.base, l.uah.vat),
            (a("49483.05"), a("41235.74"), a("8247.15"))
        );
        // Prices with VAT: 1 200.05 USD → 49 483.46, VAT 49 483.46 / 6 = 8 247.24.
        let mut g = line("1", "1200.05", VatMode::Included);
        let v = DocumentValuation::at_rate(g.cur_total(), &money).unwrap();
        assign_uah(&vr(), &mut [&mut g], &v, VatMode::Included).unwrap();
        assert_eq!(
            (g.uah.total, g.uah.vat, g.uah.base),
            (a("49483.46"), a("8247.24"), a("41236.22"))
        );
        // Without VAT the base is the share.
        let mut n = line("1", "100", VatMode::None);
        let v = DocumentValuation::at_rate(n.cur_total(), &usd("40")).unwrap();
        assign_uah(&vr(), &mut [&mut n], &v, VatMode::None).unwrap();
        assert_eq!(
            (n.uah.total, n.uah.base, n.uah.vat),
            (a("4000.00"), a("4000.00"), Amount::ZERO)
        );
    }

    #[test]
    fn hryvnia_lines_keep_their_amounts() {
        let cur = compute_line(&vr(), q("3"), p("10.03"), "20", VatMode::Excluded);
        let mut l = Line::new(0, Id::new(), q("3"), "20".into(), cur, Currency::UAH);
        let v = DocumentValuation::at_rate(l.cur_total(), &FxRate::uah()).unwrap();
        assign_uah(&vr(), &mut [&mut l], &v, VatMode::Excluded).unwrap();
        assert_eq!(
            (l.uah.total, l.uah.base, l.uah.vat),
            (a("36.11"), a("30.09"), a("6.02"))
        );
    }

    proptest! {
        #[test]
        fn included_vat_splits_amount_exactly(qty in 1i64..100_000, price in 0i64..10_000_000) {
            let l = compute_line(&vr(), Qty::from_scaled(qty), Price::from_scaled(price), "20", VatMode::Included);
            prop_assert_eq!(l.net() + l.vat, l.total);
            prop_assert_eq!(l.total, l.amount);
            // VAT is a sixth of the gross up to a kopeck
            let diff = (l.vat.mul_dec(Decimal::from(6)) - l.total).abs();
            prop_assert!(diff <= Amount::from_scaled(3));
        }
    }
}
