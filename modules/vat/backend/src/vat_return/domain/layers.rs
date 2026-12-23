//! The breakdown of the negative value for table 1 of Д2 (J0215226; «(перевірити)» the order of
//! absorption).
//!
//! A layer is `(period of origin, ІПН of the supplier, period the document was drawn up, sum)`. The
//! rows of the form follow «the chronological order of origin of the negative value» (примітка * до
//! т. 1 Д2). The program builds them this way:
//! * the layers carried over from the previous period (line 16.1: that period's filed Д2, or the
//!   layers computed from the books if it was not filed) come first, by period of origin; the
//!   period's tax credit follows in the order of its inclusion (registration of the incoming tax
//!   invoice, date of the customs declaration, registration of the adjustment);
//! * line 16.2 adds or removes the layers named in the Д2 storno rows of the calculations routed to
//!   it;
//! * a tax credit decrease (line 14 below zero) takes from the same supplier's layers, newest
//!   first, and the rest adds to the liabilities;
//! * the period's liabilities (line 9) absorb the layers from the oldest (FIFO);
//! * negative liabilities (a decrease of earlier periods' liabilities larger than the period's
//!   liabilities: a decreasing adjustment, or the annual recalculation of the share under п. 199.4)
//!   form a layer of the period with the payer's own ІПН: «У разі формування від'ємного значення за
//!   рахунок коригування (зменшення) податкових зобов'язань попередніх періодів … у графі 4
//!   зазначається власний ІПН» (роз'яснення ДПС, (unverified)); they are not part of any supplier's
//!   tax credit;
//! * what remains are the rows of Д2; columns 8 and 9 (lines 20.1, 20.2) are taken from the oldest
//!   rows, and column 10 is the rest (line 21). The kopecks from rounding line 19 go to the newest
//!   row.

use chrono::Datelike;
use engine::prelude::*;
use schemars::JsonSchema;
use serde::Serialize;

use crate::vat_return::domain::tables::{TableRow, TableSpec};

/// A conditional ІПН for the supplier of a nonresident's services (tax invoice of type 14): Порядок
/// заповнення Д2 (unverified).
pub const IPN_NONRESIDENT: &str = "500000000000";

/// One row of table 1 of Д2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatD2Layer")]
pub struct Layer {
    /// The period the negative value arose in (columns 2, 3).
    pub origin: Period,
    /// ІПН of the supplier (column 4).
    pub ipn: String,
    /// The period of drawing up of the tax invoice / adjustment / customs declaration
    /// (column 5).
    pub drawn: Period,
    /// Column 6.
    pub amount: Amount,
    /// Column 8 (line 20.1).
    pub debt_offset: Amount,
    /// Column 9 (line 20.2).
    pub refund: Amount,
    /// Column 10 (line 21).
    pub carry: Amount,
}

/// Columns of table 1 of Д2: key (2, 3, 4, 5.1, 5.2) and sums (6, 8, 9, 10).
pub const D2_TABLE: TableSpec = TableSpec {
    key: &[
        "T1RXXXXG2",
        "T1RXXXXG3",
        "T1RXXXXG4",
        "T1RXXXXG51",
        "T1RXXXXG52",
    ],
    values: &["T1RXXXXG6", "T1RXXXXG8", "T1RXXXXG9", "T1RXXXXG10"],
};

impl Layer {
    pub fn row(&self) -> TableRow {
        TableRow {
            key: vec![
                self.origin.month().to_string(),
                self.origin.year().to_string(),
                self.ipn.clone(),
                self.drawn.month().to_string(),
                self.drawn.year().to_string(),
            ],
            values: vec![
                self.amount.decimal(),
                self.debt_offset.decimal(),
                self.refund.decimal(),
                self.carry.decimal(),
            ],
        }
    }

    pub fn from_row(r: &TableRow) -> Option<Layer> {
        // saturate: a row of a table without a valid month and year is no layer
        let p = |m: &str, y: &str| Period::new(y.parse().ok()?, m.parse().ok()?).ok();
        Some(Layer {
            origin: p(&r.key[0], &r.key[1])?,
            ipn: r.key[2].clone(),
            drawn: p(&r.key[3], &r.key[4])?,
            amount: Amount::new(r.values[0]),
            debt_offset: Amount::new(r.values[1]),
            refund: Amount::new(r.values[2]),
            carry: Amount::new(r.values[3]),
        })
    }

    fn key(&self) -> (Period, &str, Period) {
        (self.origin, self.ipn.as_str(), self.drawn)
    }
}

/// A part of a period's tax credit, in the order of its inclusion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CreditItem {
    pub moment: Moment,
    pub ipn: String,
    pub drawn: Period,
    /// VAT, signed (a decrease of the tax credit is negative).
    pub vat: Amount,
}

fn add_to(layers: &mut Vec<Layer>, l: Layer) {
    match layers.iter_mut().find(|x| x.key() == l.key()) {
        Some(x) => x.amount += l.amount,
        None => layers.push(l),
    }
}

/// Takes `amount` (positive) from the layers of `ipn`, the newest first; returns the rest.
fn take_from_supplier(layers: &mut [Layer], ipn: &str, mut amount: Amount) -> Amount {
    for l in layers.iter_mut().rev().filter(|l| l.ipn == ipn) {
        if !amount.is_positive() {
            break;
        }
        let t = amount.min_of(l.amount.max_of(Amount::ZERO));
        l.amount -= t;
        amount -= t;
    }
    amount
}

/// The layers left after the liabilities (see the module documentation). `carried`: the layers of
/// line 16.1 (their column 10); `routed`: the rows of line 16.2 (signed); `liabilities`: line 9
/// with its kopecks (the exact sums of its lines, as the credit items are exact); `negative`: line
/// 19 (the result is fitted to it in whole hryvnias); `period`: the return period.
pub fn compute(
    carried: Vec<Layer>,
    routed: Vec<Layer>,
    items: &[CreditItem],
    liabilities: Amount,
    negative: Amount,
    period: Period,
) -> Vec<Layer> {
    let mut layers: Vec<Layer> = Vec::new();
    let mut carried = carried;
    carried.sort_by_key(|l| l.origin);
    for l in carried {
        add_to(
            &mut layers,
            Layer {
                amount: l.carry,
                debt_offset: Amount::ZERO,
                refund: Amount::ZERO,
                carry: Amount::ZERO,
                ..l
            },
        );
    }
    let mut absorb = liabilities;
    for r in routed {
        let a = if r.carry.is_zero() { r.amount } else { r.carry };
        if a.is_negative() {
            let rest = match layers.iter_mut().find(|x| x.key() == r.key()) {
                Some(x) => {
                    let t = (-a).min_of(x.amount.max_of(Amount::ZERO));
                    x.amount -= t;
                    -a - t
                }
                None => -a,
            };
            absorb += take_from_supplier(&mut layers, &r.ipn, rest);
        } else if a.is_positive() {
            add_to(
                &mut layers,
                Layer {
                    amount: a,
                    debt_offset: Amount::ZERO,
                    refund: Amount::ZERO,
                    carry: Amount::ZERO,
                    ..r
                },
            );
        }
    }
    for i in items {
        if i.vat.is_negative() {
            absorb += take_from_supplier(&mut layers, &i.ipn, -i.vat);
        } else {
            add_to(
                &mut layers,
                Layer {
                    origin: period,
                    ipn: i.ipn.clone(),
                    drawn: i.drawn,
                    amount: i.vat,
                    debt_offset: Amount::ZERO,
                    refund: Amount::ZERO,
                    carry: Amount::ZERO,
                },
            );
        }
    }
    for l in layers.iter_mut() {
        if !absorb.is_positive() {
            break;
        }
        let t = absorb.min_of(l.amount.max_of(Amount::ZERO));
        l.amount -= t;
        absorb -= t;
    }
    layers.retain(|l| l.amount.is_positive());
    if absorb.is_negative() {
        // The liabilities are below zero: the rest is the period's negative value from the decrease
        // of the company's own liabilities. Column 4 is the payer's own ІПН (empty, see
        // [`file_ipn`]), column 5 the period of the adjustment (unverified).
        add_to(
            &mut layers,
            Layer {
                origin: period,
                ipn: String::new(),
                drawn: period,
                amount: -absorb,
                debt_offset: Amount::ZERO,
                refund: Amount::ZERO,
                carry: Amount::ZERO,
            },
        );
    }
    if !negative.is_positive() {
        return Vec::new();
    }
    // The rows add up to line 19 in whole hryvnias.
    let total: Amount = layers.iter().map(|l| l.amount).sum();
    if super::lines::round(total) != negative {
        let diff = negative - total;
        match layers.last_mut() {
            Some(l) if (l.amount + diff).is_positive() => l.amount += diff,
            _ => layers.push(Layer {
                origin: period,
                ipn: String::new(),
                drawn: period,
                amount: diff,
                debt_offset: Amount::ZERO,
                refund: Amount::ZERO,
                carry: Amount::ZERO,
            }),
        }
    }
    layers
}

/// Columns 8, 9, 10: lines 20.1 and 20.2 from the oldest rows, the rest to line 21.
pub fn distribute(layers: &mut [Layer], debt_offset: Amount, refund: Amount) {
    let (mut d, mut r) = (debt_offset, refund);
    for l in layers.iter_mut() {
        l.debt_offset = d.min_of(l.amount).max_of(Amount::ZERO);
        d -= l.debt_offset;
        l.refund = r.min_of(l.amount - l.debt_offset).max_of(Amount::ZERO);
        r -= l.refund;
        l.carry = l.amount - l.debt_offset - l.refund;
    }
}

/// Layers from the rows of filed Д2 files (summed by key).
pub fn from_forms<'a>(forms: impl IntoIterator<Item = &'a regforms::FormData>) -> Vec<Layer> {
    let rows = crate::vat_return::domain::tables::merge(
        forms
            .into_iter()
            .flat_map(|f| crate::vat_return::domain::tables::table_rows(f, D2_TABLE)),
    );
    rows.iter().filter_map(Layer::from_row).collect()
}

/// The ІПН of a layer for the file (an unknown supplier is the payer itself, unverified).
pub fn file_ipn(l: &Layer, own: &str) -> String {
    if l.ipn.is_empty() {
        own.to_string()
    } else {
        l.ipn.clone()
    }
}

/// Year and month as written by the form: `(month, year)`.
pub fn month_year(p: Period) -> (u32, i32) {
    let d = p.first_day();
    (d.month(), d.year())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(m: u32) -> Period {
        Period::new(2026, m).unwrap()
    }

    fn a(n: i64) -> Amount {
        Amount::from_int(n)
    }

    fn item(day: u32, ipn: &str, vat: i64) -> CreditItem {
        CreditItem {
            moment: Moment::new(p(10).first_day().with_day(day).unwrap(), day as i64),
            ipn: ipn.into(),
            drawn: p(10),
            vat: a(vat),
        }
    }

    fn carried(ipn: &str, amount: i64) -> Layer {
        Layer {
            origin: p(9),
            ipn: ipn.into(),
            drawn: p(9),
            amount: a(amount),
            debt_offset: Amount::ZERO,
            refund: Amount::ZERO,
            carry: a(amount),
        }
    }

    #[test]
    fn liabilities_absorb_the_oldest_layers_first() {
        // Carried С1/09 3 000; С2 1 200, С3 800; ПЗ 3 500 → С2 700, С3 800.
        let l = compute(
            vec![carried("S1", 3000)],
            Vec::new(),
            &[item(5, "S2", 1200), item(20, "S3", 800)],
            a(3500),
            a(1500),
            p(10),
        );
        assert_eq!(
            l.iter()
                .map(|l| (l.ipn.as_str(), l.amount))
                .collect::<Vec<_>>(),
            vec![("S2", a(700)), ("S3", a(800))]
        );
    }

    #[test]
    fn routed_rows_remove_the_supplier_layer() {
        // A/09 1 000, B/09 1 000, C/10 1 500; 16.2 −1 000 (B); ПЗ 800
        let mut routed = carried("B", 0);
        routed.amount = a(-1000);
        routed.carry = a(-1000);
        let mut c = carried("C", 1500);
        c.origin = p(10);
        c.drawn = p(10);
        let l = compute(
            vec![carried("A", 1000), carried("B", 1000), c],
            vec![routed],
            &[],
            a(800),
            a(1700),
            p(11),
        );
        assert_eq!(
            l.iter()
                .map(|l| (l.ipn.as_str(), l.amount))
                .collect::<Vec<_>>(),
            vec![("A", a(200)), ("C", a(1500))]
        );
    }

    #[test]
    fn negative_liabilities_are_a_layer_of_the_own_ipn() {
        // Carried over from 11/2026: supplier 8 000. Liabilities are −257 (a decrease of the
        // compensating liabilities), so line 19 = 8 257: 8 000 on the supplier and 257 own, not
        // 8 257 on the supplier.
        let mut nov = carried("S1", 8000);
        nov.origin = p(11);
        nov.drawn = p(11);
        let l = compute(vec![nov], Vec::new(), &[], a(-257), a(8257), p(12));
        assert_eq!(
            l.iter()
                .map(|l| (l.origin, l.ipn.as_str(), l.drawn, l.amount))
                .collect::<Vec<_>>(),
            vec![(p(11), "S1", p(11), a(8000)), (p(12), "", p(12), a(257))]
        );
        assert_eq!(file_ipn(&l[1], "123456789012"), "123456789012");
    }

    #[test]
    fn debt_and_refund_come_from_the_oldest_rows() {
        let mut l = vec![carried("A", 1000), carried("B", 2000)];
        for x in l.iter_mut() {
            x.carry = Amount::ZERO;
        }
        distribute(&mut l, a(500), a(1000));
        assert_eq!(
            (l[0].debt_offset, l[0].refund, l[0].carry),
            (a(500), a(500), a(0))
        );
        assert_eq!(
            (l[1].debt_offset, l[1].refund, l[1].carry),
            (a(0), a(500), a(1500))
        );
    }
}
