//! Rows of a generated document from its templates: the gross amount is distributed over them, VAT
//! is split from every share and reconciled to the VAT of the event by moving kopecks between rows.

use engine::prelude::*;
use engine::typed::Ref;
use engine::vat::VatRate;
use kernel::{Exact, NetAmount};

use super::templates::Template;

use crate::domain::rows::tolerance;
use crate::invoices::documents::rows::{
    self as doc_rows, InvoiceQty, InvoiceRow, QTY_MAX_SCALE, price_times,
};
use crate::invoices::queries::first_event::Step;
use crate::model::rates::vat_on;
use engine::vat::VatRates;

/// Moves kopecks between VAT and net amount of rows (gross unchanged) so that the rows' VAT
/// adds up to `target`. A row only takes a change that keeps its VAT within the rounding
/// tolerance of `net × rate`; what cannot be placed stays as a rounding difference.
pub(super) fn reconcile_vat(
    rates: &VatRates,
    lines: &mut [(String, Amount, Amount)],
    target: Amount,
) {
    let mut diff = target - lines.iter().map(|(_, _, v)| *v).sum::<Amount>();
    let kopeck = Amount::from_scaled(1);
    let mut order: Vec<usize> = (0..lines.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(lines[i].1 + lines[i].2));
    for _ in 0..3 {
        for &i in &order {
            if diff.is_zero() {
                return;
            }
            let step = if diff.is_positive() { kopeck } else { -kopeck };
            let (rate, net, vat) = &mut lines[i];
            if !engine::vat::is_taxed(rate) {
                continue;
            }
            let (new_net, new_vat) = (*net - step, *vat + step);
            if (new_vat - vat_on(rates, new_net, rate)).abs() <= tolerance() {
                *net = new_net;
                *vat = new_vat;
                diff -= step;
            }
        }
    }
}

/// Rows of one document before the VAT of all documents is reconciled: templates, gross
/// shares and `(rate, net, vat)` lines.
pub(super) struct Plan {
    pub(super) templates: Vec<Template>,
    pub(super) shares: Vec<Amount>,
    pub(super) lines: Vec<(String, Amount, Amount)>,
}

/// Distributes `gross` over the templates. The VAT of every rate is split from the combined shares
/// of that rate and distributed over them by the largest remainder
/// ([`engine::vat::math::by_lines`]): for a sale at (а), the rows 12,04 + 12,04 + 12,03 give 36,11
/// / 6 = 6,02 and the bases of the sale, 10,03 each (splitting each share on its own would give
/// 2,01 × 3 and a base of 10,02).
pub(super) fn plan_rows(rates: &VatRates, templates: Vec<Template>, gross: Amount) -> Result<Plan> {
    let weights: Vec<Decimal> = templates.iter().map(|t| t.weight.decimal()).collect();
    let shares = Amount::allocate(gross, &weights).map_err(|e| Error::internal(e.to_string()))?;
    let by_rate: Vec<(&str, Amount)> = templates
        .iter()
        .zip(&shares)
        .map(|(t, share)| (t.rate.as_str(), *share))
        .collect();
    let vats = engine::vat::math::by_lines(rates, engine::vat::math::LinesBase::Gross, &by_rate);
    let lines = templates
        .iter()
        .zip(&shares)
        .zip(vats)
        .map(|((t, share), v)| (t.rate.clone(), *share - v, v))
        .collect();
    Ok(Plan {
        templates,
        shares,
        lines,
    })
}

/// Reconciles the VAT of several plans together to `target` (see [`reconcile_vat`]).
pub(super) fn reconcile_plans(rates: &VatRates, plans: &mut [Plan], target: Amount) {
    let mut all: Vec<(String, Amount, Amount)> =
        plans.iter().flat_map(|p| p.lines.iter().cloned()).collect();
    reconcile_vat(rates, &mut all, target);
    let mut it = all.into_iter();
    for p in plans.iter_mut() {
        for line in p.lines.iter_mut() {
            if let Some(l) = it.next() {
                *line = l;
            }
        }
    }
}

/// Rows of a plan; `keep_qty` keeps quantities (and derives prices) when the whole document
/// is covered.
pub(super) fn finish_rows(plan: Plan, keep_qty: bool) -> Vec<Row> {
    finish_rows_share(plan, keep_qty.then_some(Decimal::ONE))
}

/// The rows of a plan. `qty_share` is the share of the template quantities that the document covers
/// (`None`: no quantities). A tax invoice for the part of a shipment not covered by an advance
/// shows that part of the quantity at the price of supply (п. 201.1 «е», «є» ПКУ — кількість і ціна
/// постачання без ПДВ; Порядок № 1307, п. 16 пп. 4, 5, графи 6, 7; see [`share_qty_price`]). For
/// example, 2 000 кг × 40,00, half paid in advance → 1 000 кг × 40,00.
pub(super) fn finish_rows_share(plan: Plan, qty_share: Option<Decimal>) -> Vec<Row> {
    let mut rows = Vec::new();
    for ((t, share), (rate, net, vat)) in plan.templates.iter().zip(plan.shares).zip(plan.lines) {
        let f = InvoiceRow::F;
        if share.is_zero() {
            // A row supplied free of charge: its quantity at the zero price (Порядок № 1307 п. 15).
            if t.free {
                rows.push(free_row(t));
            }
            continue;
        }
        let mut row = Row::new();
        if let Some(i) = t.item {
            doc_rows::set(&mut row, f.item, Ref::new(i));
        }
        // A blank description and a blank code are written as they are (`""`).
        doc_rows::set_taken(&mut row, f.description, t.description.clone());
        doc_rows::set_taken(&mut row, f.uktzed, t.uktzed.clone());
        if let Some(u) = t.unit {
            doc_rows::set_taken(&mut row, f.unit, Ref::new(u));
        }
        match qty_share {
            Some(share) if share == Decimal::ONE => {
                if t.qty > Exact::ZERO {
                    let qty = InvoiceQty::of(t.qty.decimal());
                    doc_rows::set(&mut row, f.qty, qty);
                    if let Some(price) = crate::invoices::documents::rows::unit_price(
                        net,
                        qty,
                        t.net_price.map(|p| {
                            crate::invoices::documents::rows::InvoicePrice::of(p.decimal())
                        }),
                    ) {
                        doc_rows::set(&mut row, f.price, price);
                    }
                }
            }
            Some(share) => {
                if let Some((qty, price)) =
                    share_qty_price(net, t.qty.decimal(), share, t.net_price.map(Exact::decimal))
                {
                    doc_rows::set(&mut row, f.qty, InvoiceQty::of(qty));
                    doc_rows::set(&mut row, f.price, price);
                }
            }
            None => {}
        }
        set_sums(&mut row, &rate, net, vat);
        if !t.unit_codes.is_empty() {
            doc_rows::set(&mut row, f.unit_codes, t.unit_codes.clone());
            if t.unit_codes_confirmed {
                doc_rows::set(&mut row, f.unit_codes_confirmed, true);
            }
        }
        rows.push(row);
    }
    rows
}

/// The tax invoice row for a template supplied free of charge: the goods or the service, its
/// quantity, the zero price, no volume and no VAT (Порядок № 1307 п. 15: the tax invoice at the
/// actual price of the supply; the excess over it goes to the tax invoice of type 15).
pub(super) fn free_row(t: &Template) -> Row {
    let f = InvoiceRow::F;
    let mut row = Row::new();
    if let Some(i) = t.item {
        doc_rows::set(&mut row, f.item, Ref::new(i));
    }
    doc_rows::set_taken(&mut row, f.description, t.description.clone());
    doc_rows::set_taken(&mut row, f.uktzed, t.uktzed.clone());
    if let Some(u) = t.unit {
        doc_rows::set_taken(&mut row, f.unit, Ref::new(u));
    }
    let qty = InvoiceQty::of(t.qty.decimal());
    if qty.is_positive() {
        doc_rows::set(&mut row, f.qty, qty);
    }
    doc_rows::set(&mut row, f.price, doc_rows::InvoicePrice::ZERO);
    set_sums(&mut row, &t.rate, Amount::ZERO, Amount::ZERO);
    row
}

/// Quantity and price of the share `share` of a row of `qty` units whose part has the volume `net`.
/// The price stays the price of supply, «Графа 7 заповнюється у гривнях з копійками» (Порядок
/// № 1307, п. 16 пп. 5 абз. 3; п. 201.1 «є» ПКУ): the `unit_price` of the source row, or else
/// `net / (qty × share)` rounded to kopecks. The quantity is a decimal fraction (п. 201.1 «е»;
/// графа 6, `Decimal12Column_R`, up to 12 decimals) with the fewest decimals whose product with the
/// price gives `net` to the kopeck: 10 шт × 100,00, аванс 500,00 з ПДВ, решта 583,33 → 5,8333 шт ×
/// 100,00 = 583,33. `None` if no quantity up to 12 decimals fits (the row then has the volume
/// only).
pub(super) fn share_qty_price(
    net: Amount,
    qty: Decimal,
    share: Decimal,
    unit_price: Option<Decimal>,
) -> Option<(Decimal, doc_rows::InvoicePrice)> {
    if !net.is_positive() || qty <= Decimal::ZERO || share <= Decimal::ZERO {
        return None;
    }
    // Takes the price of the source row as it is (87,45 / 1,2 = 72,875, not 72,88: графа 7 takes up
    // to 12 decimals, and the returns of the row are adjusted at this price). Without it, the price
    // is the volume of the share per unit, rounded to kopecks (the kopecks moved by the
    // reconciliation of VAT may shift it by a kopeck).
    let price = match unit_price.filter(|p| *p > Decimal::ZERO) {
        Some(p) => doc_rows::InvoicePrice::of(
            p.round_dp_with_strategy(doc_rows::PRICE_MAX_SCALE, kernel::ROUNDING),
        ),
        None => doc_rows::InvoicePrice::of(Amount::new(net.decimal() / (qty * share)).decimal()),
    };
    if !price.is_positive() {
        return None;
    }
    // A candidate quantity is taken when it gives the net to the kopeck. On a half of its last
    // digit both neighbours may pass the check, so the rule of quantities decides: half away from
    // zero (`kernel::ROUNDING`; 3 583,33 / 400,00 = 8,958325 → 8,95833, scenario
    // `vat/rest-invoice-share-qty-half-away-from-zero`).
    (0..=QTY_MAX_SCALE).find_map(|scale| {
        let q = (net.decimal() / price.value())
            .round_dp_with_strategy(scale, kernel::ROUNDING)
            .normalize();
        (q > Decimal::ZERO && price_times(price, InvoiceQty::of(q)) == net).then_some((q, price))
    })
}

/// The rows of one document, whose VAT must add up to `vat`.
pub(super) fn build_rows(
    rates: &VatRates,
    templates: Vec<Template>,
    gross: Amount,
    vat: Amount,
    keep_qty: bool,
) -> Result<Vec<Row>> {
    build_rows_share(
        rates,
        templates,
        gross,
        vat,
        keep_qty.then_some(Decimal::ONE),
    )
}

/// [`build_rows`] with a share of the template quantities (see [`finish_rows_share`]).
pub(super) fn build_rows_share(
    rates: &VatRates,
    templates: Vec<Template>,
    gross: Amount,
    vat: Amount,
    qty_share: Option<Decimal>,
) -> Result<Vec<Row>> {
    let mut plans = [plan_rows(rates, templates, gross)?];
    reconcile_plans(rates, &mut plans, vat);
    let [plan] = plans;
    Ok(finish_rows_share(plan, qty_share))
}

pub(super) fn generic_rows(rates: &VatRates, step: &Step, description: &str) -> Vec<Row> {
    let mut lines: Vec<(String, Amount, Amount)> = step
        .delta_by_rate()
        .into_iter()
        .map(|(rate, gross, vat)| (rate.to_string(), gross - vat, vat))
        .collect();
    reconcile_vat(rates, &mut lines, step.delta_vat());
    lines
        .into_iter()
        .map(|(rate, net, vat)| {
            let mut row = Row::new();
            doc_rows::set_taken(&mut row, InvoiceRow::F.description, description.to_string());
            set_sums(&mut row, &rate, net, vat);
            row
        })
        .collect()
}

/// Writes the rate code of a generated row (графа 8): a [`VatRate`] by its code. A code that is not
/// a `VatRate` (a rate of another module's document that the core does not know) is written as it
/// is, so that the check of the tax document names it; the stored JSON is the code either way.
pub(super) fn set_rate(row: &mut Row, code: &str) {
    match VatRate::parse(code) {
        Some(rate) => doc_rows::set_taken(row, InvoiceRow::F.vat_rate, rate),
        None => {
            row.insert(
                InvoiceRow::F.vat_rate.name().to_string(),
                Value::String(code.to_string()),
            );
        }
    }
}

/// Writes the volume without VAT (графа 10), the rate and the VAT of a generated row, in this
/// order (the recalculation of the document adds the total).
pub(super) fn set_sums(row: &mut Row, rate: &str, net: Amount, vat: Amount) {
    let f = InvoiceRow::F;
    doc_rows::set(row, f.amount, NetAmount::from_amount(net));
    set_rate(row, rate);
    doc_rows::set(row, f.vat, vat);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_share_quantity_on_a_half_rounds_away_from_zero() {
        // 3 583,33 / 400,00 = 8,958325: both 8,95832 and 8,95833 give 3 583,33, so round away from
        // zero.
        let (q, p) = share_qty_price(
            Amount::from_scaled(358_333),
            rust_decimal_macros::dec!(10),
            rust_decimal_macros::dec!(4300) / rust_decimal_macros::dec!(4800),
            Some(rust_decimal_macros::dec!(400)),
        )
        .unwrap();
        assert_eq!(
            (q.to_string(), p),
            (
                "8.95833".to_string(),
                doc_rows::InvoicePrice::of_price(Price::from_int(400))
            )
        );
    }

    #[test]
    fn share_keeps_the_price_and_makes_the_quantity_fractional() {
        // 10 шт × 100,00; an advance of 500,00 with ПДВ covered 416,67; the remaining 583,33 = 700
        // / 1 200 of the share: 583,33 / 100,00 = 5,8333 (5,833 × 100 = 583,30 ≠ 583,33).
        let share = Decimal::from(700) / Decimal::from(1200);
        let (q, p) =
            share_qty_price(Amount::from_scaled(58333), Decimal::from(10), share, None).unwrap();
        assert_eq!(q.to_string(), "5.8333");
        assert_eq!(p, doc_rows::InvoicePrice::of_price(Price::from_int(100)));
        // 2 000 кг × 40,00, половина: 1 000 кг × 40,00
        let (q, p) = share_qty_price(
            Amount::from_int(40000),
            Decimal::from(2000),
            Decimal::new(5, 1),
            None,
        )
        .unwrap();
        assert_eq!(
            (q.to_string(), p),
            (
                "1000".to_string(),
                doc_rows::InvoicePrice::of_price(Price::from_int(40))
            )
        );
        // A delivery of 1 × 3 000,00 with share 0,757…: the volume of the share, 2 271,13 (kopecks
        // after the VAT reconciliation), gives 2 271,13 / 0,757046 ≈ 2 999,99. So the price is
        // taken from the source row, 3 000,00, and 2 271,13 / 3 000,00 = 0,757043 (0,75704 × 3 000
        // = 2 271,12).
        let (q, p) = share_qty_price(
            Amount::from_scaled(227113),
            Decimal::ONE,
            Decimal::new(757046, 6),
            Some(Decimal::from(3000)),
        )
        .unwrap();
        assert_eq!(
            (q.to_string(), p),
            (
                "0.757043".to_string(),
                doc_rows::InvoicePrice::of_price(Price::from_int(3000))
            )
        );
    }
}
