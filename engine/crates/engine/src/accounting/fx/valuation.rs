//! The hryvnia valuation of a document under a contract, the one rule of trade and assets: a sale
//! or a receipt of goods, services or fixed assets in the currency of its contract, its debt in
//! hryvnias, and the hryvnias of every row of it with the base and the VAT of the row.
//!
//! * The rate of the document ([`deal_rate`]) is the NBU rate of the contract currency on the
//!   document date (НП(С)БО 21 п. 5); 1 for the hryvnia.
//! * The debt ([`document_valuation`]): the part of the total that an advance under the contract
//!   covers keeps the hryvnias of that advance (a non-monetary item at the rate of the day it was
//!   paid, НП(С)БО 21 п. 6; [`crate::settlements::advance_offset_in`]), and the rest is at the rate
//!   ([`crate::settlements::total_in_uah_at`]). For a contract in hryvnias, it is the hryvnias
//!   themselves.
//! * The rows ([`DocumentValuation::rows`]): the debt in hryvnias is distributed over the rows in
//!   proportion to their totals in the currency (the largest remainder, [`Amount::allocate_by`]),
//!   and the VAT is that of the base in hryvnias (Порядок № 1307 п. 4 абз. 2: the money columns of
//!   the tax invoice are «у гривнях з копійками», п. 16 пп. 8, 9; ПКУ п. 193.1: the rate applies to
//!   the base). With prices without VAT, the base of a row that bears VAT is its amount without VAT
//!   at the effective rate of the document (the advanced part at the hryvnias of the advance, the
//!   rest at the rate), to the kopeck, and the VAT is the base × the rate (1 000,03 USD × 41,2345 →
//!   41 235,74, VAT 8 247,15, not the 200,01 USD of the document revalued, 8 247,31). With prices
//!   with VAT, the VAT is that of the row's share of the debt (`× 20 / 120`). For a row without
//!   VAT, the base is its share. The VAT of each rate is computed on the rate's total base and
//!   distributed over its rows by the largest remainder, as in a hryvnia document
//!   ([`crate::vat::math::by_lines`]): for three rows of 10,03 USD × 41,2345, the bases are 413,58
//!   each and the VAT 1 240,74 × 20 % = 248,15 (82,72 + 82,72 + 82,71), not 3 × 82,72.
//! * The kopecks between the share of the debt and the base with VAT (0,16 in the example) stay in
//!   the amount of the row, that is, the revenue or the cost (temporarily: the debt is at the
//!   rate).
//!
//! The form («Усього, грн»), the entries and the movement of `settlements` take this one valuation.

use kernel::{Amount, CurAmount, Currency, Exact, FxRate, Rounding, Valued};

use crate::accounting::settlements::{Balance, Deal, advance_offset_in, total_in_uah_at};
use crate::accounting::vat::math::{LinesBase, by_lines};
use crate::accounting::vat::{VatRate, VatRates};
use crate::error::{Error, Result};
use crate::platform::document::posting::PostingCtx;

/// The NBU rate for the contract currency of `deal` on the date of the document being posted
/// (НП(С)БО 21 п. 5); 1 for the hryvnia. Fails with «Курс валюти … не встановлено» if there is no
/// rate.
pub fn deal_rate(ctx: &PostingCtx<'_>, deal: &Deal) -> Result<FxRate> {
    deal_rate_on(ctx, ctx.date(), deal)
}

/// [`deal_rate`] on a given `date`, over the bounded reads: it gives the document form the same
/// rate (for its hryvnia amounts before posting, `mod-trade` `common::put_uah_vat`).
pub fn deal_rate_on(
    ctx: &dyn crate::posting::BoundedReads,
    date: kernel::Date,
    deal: &Deal,
) -> Result<FxRate> {
    if !deal.foreign() {
        return Ok(FxRate::uah());
    }
    let currency =
        Currency::parse(deal.currency.trim()).map_err(|e| Error::validation(e.to_string()))?;
    FxRate::entered(currency, ctx.rate(currency.as_str(), date)?)
        .map_err(|e| Error::validation(e.to_string()))
}

/// Values a document of `total` (in its contract currency, at the `rate` of that currency) against
/// the contract balance before the document: finds the part of the total an advance covers
/// ([`advance_offset_in`]) and the hryvnia amount of the whole ([`total_in_uah_at`]). For a receipt
/// with taxes withheld from a natural person (п. 173.3 ПКУ, a contract in hryvnias), `total` is the
/// debt less those taxes.
pub fn document_valuation(
    balance: Balance,
    total: CurAmount,
    rate: &FxRate,
) -> Result<DocumentValuation> {
    DocumentValuation::new(total, advance_offset_in(balance, total)?, rate)
}

/// The hryvnia valuation of a document ([`document_valuation`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DocumentValuation {
    /// The document rate: the rate of the contract currency on the document date.
    pub rate: FxRate,
    /// The total with VAT in the contract currency.
    pub total: CurAmount,
    /// The part of the total covered by an advance, at the hryvnia amount of the advance.
    pub offset: Valued,
    /// The debt in hryvnias: the advanced part at the hryvnias of the advance, the rest at the
    /// rate.
    pub total_uah: Amount,
}

/// A row of a document in the currency of its contract ([`DocumentValuation::rows`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RowCur {
    /// The amount with VAT.
    pub total: Amount,
    /// The VAT.
    pub vat: Amount,
    /// The VAT rate; a row without a rate (`None`) bears no VAT.
    pub rate: Option<VatRate>,
}

impl RowCur {
    /// The amount without VAT.
    pub fn net(&self) -> Amount {
        self.total - self.vat
    }

    /// The hryvnia amounts of a row in a hryvnia document: the row's own amounts.
    pub fn in_hryvnias(&self) -> RowUah {
        RowUah {
            total: self.total,
            base: self.net(),
            vat: self.vat,
        }
    }
}

/// The hryvnia amounts of a document row ([`DocumentValuation::rows`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RowUah {
    /// The amount with VAT: the row's share of the debt (the row's settlements, receivable or
    /// payable).
    pub total: Amount,
    /// The VAT base (графа 10 of the tax invoice, the base of the VAT event, the minimum base).
    pub base: Amount,
    /// The VAT of the base.
    pub vat: Amount,
}

impl RowUah {
    /// The amount without VAT, that is, the debt less VAT: the revenue of a sale or the cost of a
    /// receipt. In a currency row it may differ from [`RowUah::base`] by the kopecks from rounding
    /// VAT in the currency (temporarily).
    pub fn net(&self) -> Amount {
        self.total - self.vat
    }

    /// Base plus VAT: the amount with VAT of the VAT event (row I of the tax invoice).
    pub fn gross(&self) -> Amount {
        self.base + self.vat
    }
}

impl DocumentValuation {
    /// Values `total`, of which an advance covers `offset` (without an advance, use
    /// [`DocumentValuation::at_rate`]).
    pub fn new(total: CurAmount, offset: Valued, rate: &FxRate) -> Result<Self> {
        Ok(DocumentValuation {
            rate: *rate,
            total,
            offset,
            total_uah: total_in_uah_at(total, offset, rate)?,
        })
    }

    /// The valuation of `total` at the rate, no advance taken into account: a return, a change
    /// of the price.
    pub fn at_rate(total: CurAmount, rate: &FxRate) -> Result<Self> {
        Self::new(total, Valued::zero(total.currency()), rate)
    }

    /// An amount in the contract currency.
    pub fn cur(&self, amount: Amount) -> CurAmount {
        CurAmount::new(amount, self.rate.currency())
    }

    /// The total in the currency of the contract with its hryvnias.
    pub fn valued(&self) -> Valued {
        Valued::new(self.total, self.total_uah).unwrap_or_else(|| Valued::in_uah(self.total_uah))
    }

    /// The hryvnia amounts of the document rows whose currency amounts are `rows` (their totals add
    /// up to [`DocumentValuation::total`]). `vat` says how the hryvnia VAT is taken from the
    /// prices: prices without VAT (`Some(LinesBase::Net)`), prices with VAT
    /// (`Some(LinesBase::Gross)`), or no VAT (`None`: a party that is not a VAT payer, a contract
    /// «Без ПДВ»). A hryvnia document uses the row amounts as they are; a currency document follows
    /// the rule in the module documentation.
    pub fn rows(
        &self,
        rates: &VatRates,
        rows: &[RowCur],
        vat: Option<LinesBase>,
    ) -> Result<Vec<RowUah>> {
        if self.rate.currency().is_uah() {
            return Ok(rows.iter().map(RowCur::in_hryvnias).collect());
        }
        let weights: Vec<CurAmount> = rows.iter().map(|r| self.cur(r.total)).collect();
        let shares = if weights.iter().all(|w| w.is_zero()) {
            vec![Amount::ZERO; rows.len()]
        } else {
            Amount::allocate_by(self.total_uah, &weights)?
        };
        // A row with VAT on top of its price computes it from its amount without VAT in hryvnias;
        // any other row computes it from its share of the debt.
        let on_net =
            |r: &RowCur| vat == Some(LinesBase::Net) && r.rate.is_some_and(VatRate::is_taxed);
        let effective = self.effective_rate();
        let mut amounts = Vec::with_capacity(rows.len());
        for (r, share) in rows.iter().zip(&shares) {
            let amount = if on_net(r) {
                self.hryvnias_of(r.net(), effective)?
            } else {
                *share
            };
            amounts.push(amount);
        }
        // VAT of each rate is computed on the total of its rows; a row without a rate bears none.
        let mut vats = vec![Amount::ZERO; rows.len()];
        if let Some(base) = vat {
            let (idx, lines): (Vec<usize>, Vec<(&str, Amount)>) = rows
                .iter()
                .zip(&amounts)
                .enumerate()
                .filter_map(|(i, (r, a))| r.rate.map(|rate| (i, (rate.code(), *a))))
                .unzip();
            for (i, v) in idx.into_iter().zip(by_lines(rates, base, &lines)) {
                vats[i] = v;
            }
        }
        Ok(rows
            .iter()
            .zip(shares)
            .zip(amounts)
            .zip(vats)
            .map(|(((r, share), amount), v)| {
                let (base, vat) = match vat {
                    Some(LinesBase::Net) if on_net(r) => (amount, v),
                    Some(LinesBase::Gross) => (amount - v, v),
                    Some(LinesBase::Net) | None => (amount, Amount::ZERO),
                };
                RowUah {
                    total: share,
                    base,
                    vat,
                }
            })
            .collect())
    }

    /// The effective rate of the document when an advance covers a part of it: `(hryvnias of
    /// the advance + rest × rate) / total`, exact; none without an advance (the rate itself).
    fn effective_rate(&self) -> Option<Exact> {
        let advance = self.offset.cur();
        if !advance.is_positive() || !self.total.is_positive() {
            return None;
        }
        let rest = self.total.amount() - advance.amount();
        (Exact::from(self.offset.uah()) + Exact::from(rest) * Exact::from(self.rate.rate()))
            .checked_div(Exact::from(self.total.amount()))
    }

    /// Converts an amount of the document to hryvnias at the document's effective rate (the debt
    /// rule applied to the amount before rounding), rounded once to the kopeck, half away from
    /// zero; without an advance, at the plain rate.
    fn hryvnias_of(&self, amount: Amount, effective: Option<Exact>) -> Result<Amount> {
        Ok(match effective {
            Some(r) => (Exact::from(amount) * r).round(Rounding::Kopeck),
            None => FxRate::convert(self.rate, self.cur(amount))?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn vr() -> VatRates {
        crate::accounting::testing::vat_rates_on(kernel::date!(2026, 1, 1))
    }

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn usd(rate: &str) -> FxRate {
        FxRate::entered(Currency::USD, rate.parse().unwrap()).unwrap()
    }

    fn cur(s: &str) -> CurAmount {
        CurAmount::new(a(s), Currency::USD)
    }

    /// A row of `net` at 20 % in the currency, its VAT on top (`Net`) or inside (`Gross`).
    fn row(amount: &str, prices: Option<LinesBase>) -> RowCur {
        let amount = a(amount);
        let rates = vr();
        let (total, vat) = match prices {
            Some(LinesBase::Net) => {
                let vat = crate::accounting::vat::math::on_net(&rates, amount, "20");
                (amount + vat, vat)
            }
            Some(LinesBase::Gross) => (
                amount,
                crate::accounting::vat::math::in_gross(&rates, amount, "20"),
            ),
            None => (amount, Amount::ZERO),
        };
        RowCur {
            total,
            vat,
            rate: Some(VatRate::Twenty),
        }
    }

    fn one(v: &DocumentValuation, r: RowCur, prices: Option<LinesBase>) -> RowUah {
        v.rows(&vr(), &[r], prices).unwrap()[0]
    }

    #[test]
    fn the_debt_is_distributed_over_the_rows_by_their_totals() {
        // 300 USD at 40.00, of which an advance booked at 4 000.01 covers 100 USD: the debt is
        // 4 000.01 + 200 × 40 = 12 000.01, split into shares of 4 000.00 and 8 000.01 (the
        // remainder goes to the largest).
        let offset = Valued::new(cur("100"), a("4000.01")).unwrap();
        let v = DocumentValuation::new(cur("300"), offset, &usd("40")).unwrap();
        assert_eq!(v.total_uah, a("12000.01"));
        let uah = v
            .rows(&vr(), &[row("100", None), row("200", None)], None)
            .unwrap();
        assert_eq!((uah[0].total, uah[1].total), (a("4000.00"), a("8000.01")));
        assert_eq!((uah[1].base, uah[1].vat), (a("8000.01"), Amount::ZERO));
    }

    #[test]
    fn the_vat_is_that_of_the_base_in_hryvnias() {
        // 1 000.03 USD × 41.2345, prices without VAT: base 41 235.737035 → 41 235.74, VAT 8 247.148
        // → 8 247.15; the debt is 1 200.04 × 41.2345 = 49 483.05.
        let money = usd("41.2345");
        let net = Some(LinesBase::Net);
        let r = row("1000.03", net);
        let v = DocumentValuation::at_rate(cur("1200.04"), &money).unwrap();
        assert_eq!(v.total_uah, a("49483.05"));
        let u = one(&v, r, net);
        assert_eq!(
            (u.total, u.base, u.vat),
            (a("49483.05"), a("41235.74"), a("8247.15"))
        );
        assert_eq!((u.net(), u.gross()), (a("41235.90"), a("49482.89")));
        // 0.03 USD: base 1.24, VAT 0.25 (converting the 0.01 USD of VAT would give 0.41).
        let r = row("0.03", net);
        let v = DocumentValuation::at_rate(cur("0.04"), &money).unwrap();
        let u = one(&v, r, net);
        assert_eq!(
            (v.total_uah, u.base, u.vat),
            (a("1.65"), a("1.24"), a("0.25"))
        );
        // Prices with VAT: 1 200.05 USD → 49 483.46, VAT 49 483.46 / 6 = 8 247.24.
        let gross = Some(LinesBase::Gross);
        let v = DocumentValuation::at_rate(cur("1200.05"), &money).unwrap();
        let u = one(&v, row("1200.05", gross), gross);
        assert_eq!(
            (u.total, u.vat, u.base),
            (a("49483.46"), a("8247.24"), a("41236.22"))
        );
    }

    #[test]
    fn the_vat_of_a_rate_is_that_of_its_total_base() {
        // Three rows of 10.03 USD × 41.2345: each base is 413.58, and VAT is 1 240.74 × 20 % =
        // 248.15 (82.72 + 82.72 + 82.71), not 3 × 82.72.
        let net = Some(LinesBase::Net);
        let rows = [row("10.03", net), row("10.03", net), row("10.03", net)];
        let total = rows.iter().fold(Amount::ZERO, |s, r| s + r.total);
        let v = DocumentValuation::at_rate(cur(&total.to_string()), &usd("41.2345")).unwrap();
        let uah = v.rows(&vr(), &rows, net).unwrap();
        let bases: Vec<Amount> = uah.iter().map(|u| u.base).collect();
        let vats: Vec<Amount> = uah.iter().map(|u| u.vat).collect();
        assert_eq!(bases, vec![a("413.58"); 3]);
        assert_eq!(vats, vec![a("82.72"), a("82.72"), a("82.71")]);
    }

    #[test]
    fn the_advanced_part_of_the_base_keeps_the_hryvnias_of_the_advance() {
        // 100 USD + 20 USD VAT, half paid by an advance of 60 USD booked at 2 400.00 (40.00), the
        // sale at a rate of 42.00: the debt is 2 400.00 + 60 × 42 = 4 920.00, the base 100 × (2
        // 400 + 60 × 42) / 120 = 4 100.00 and VAT 820.00, with the advance part at 40.00.
        let net = Some(LinesBase::Net);
        let offset = Valued::new(cur("60"), a("2400")).unwrap();
        let v = DocumentValuation::new(cur("120"), offset, &usd("42")).unwrap();
        assert_eq!(v.total_uah, a("4920.00"));
        let u = one(&v, row("100", net), net);
        assert_eq!(
            (u.total, u.base, u.vat),
            (a("4920.00"), a("4100.00"), a("820.00"))
        );
    }

    #[test]
    fn hryvnia_rows_keep_their_amounts() {
        // 3 × 10.03 = 30.09 + VAT 6.02 = 36.11
        let net = Some(LinesBase::Net);
        let r = RowCur {
            total: a("36.11"),
            vat: a("6.02"),
            rate: Some(VatRate::Twenty),
        };
        let v =
            DocumentValuation::at_rate(CurAmount::new(a("36.11"), Currency::UAH), &FxRate::uah())
                .unwrap();
        assert_eq!(v.total_uah, a("36.11"));
        let u = one(&v, r, net);
        assert_eq!(
            (u.total, u.base, u.vat),
            (a("36.11"), a("30.09"), a("6.02"))
        );
    }

    #[test]
    fn an_advance_covers_the_part_of_the_total() {
        // No advance on the contract: the whole at the rate.
        let v = document_valuation(Balance::zero(Currency::USD), cur("120"), &usd("42")).unwrap();
        assert_eq!(v.offset, Valued::zero(Currency::USD));
        assert_eq!(v.total_uah, a("5040.00"));
        assert_eq!(v.valued(), Valued::new(cur("120"), a("5040.00")).unwrap());
    }
}
