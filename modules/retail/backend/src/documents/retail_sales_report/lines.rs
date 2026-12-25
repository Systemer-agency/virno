//! The computed lines of a Z-report: the forms of payment, the line kinds, the VAT by rate
//! allocated to the lines, the shares of the payment totals and the accounting sale values written
//! off or taken back.

use std::collections::{BTreeMap, HashMap};

use engine::core_catalogs::ItemKind;
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::typed::{FieldSet, Kind, Ref, RegisterRecord};
use engine::vat::VatRate;
use kernel::values::unit_codes::UnitCodes;
use kernel::{Exact, GrossAmount, NetAmount, Rounding, VatSplit};

use super::meta::{Pay, ZReportHeader, ZReportTables};
use crate::documents::common::item_info;
use crate::domain::balance::Balance;
use crate::model::catalogs::Store;
use crate::queries::prices::fallback_price;
use crate::queries::stock::{doc_moment, stock_balances};
use crate::registers::RetailSalesRecord;

/// Kind of a line of a Z-report.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineKind {
    Sale,
    /// A return of goods sold the same day: storno of the sale.
    SameDayReturn,
    /// A return of goods sold on an earlier day: 704 and an adjustment to the tax invoice.
    EarlierReturn,
}

/// A computed line.
#[derive(Debug, Clone, PartialEq)]
pub struct ZLine {
    pub kind: LineKind,
    /// Index of the row in its table.
    pub row: usize,
    pub item: Option<Ref<Item>>,
    pub name: String,
    pub uktzed: String,
    pub service: bool,
    /// An own product: 701 / 901 instead of 702 / 902 (`documents::common::is_own_product`).
    pub own_product: bool,
    pub rate: VatRate,
    pub qty: Qty,
    /// Revenue with VAT (after discounts).
    pub amount: GrossAmount,
    pub vat: Amount,
    /// Accounting sale value written off (sales) or taken back (returns). A return of goods sold on
    /// an earlier day takes back the value at which the goods left 282 on the sale day.
    pub sale: Amount,
    /// For a return of goods sold on an earlier day: the current accounting value of the goods put
    /// back on the shelf minus [`ZLine::sale`], that is, the revaluation of the returned goods (285
    /// / 946).
    pub revaluation: Amount,
    /// Shares of the payment totals (sales).
    pub cash: Amount,
    pub card: Amount,
    pub other: Amount,
    /// The share of the rounding of the cash down (Постанова НБУ № 25 п. 4, 4-1): the part of
    /// [`ZLine::amount`] that was neither received (a sale — 949) nor paid out (a return — 719).
    /// The rounding up is no part of a line (`Payments::rounded_up`).
    pub rounded_off: Amount,
    /// Payment form of a return.
    pub pay: Pay,
    pub sale_date: Option<Date>,
    /// The calendar day of the line's checks (its `checkDate`, or the date of the Z-report if
    /// blank): the day on which its revenue, VAT and disposal are booked.
    pub day: Date,
    /// The VIN codes or IMEI of the units of the row (пп. «е» п. 201.1 ПКУ).
    pub unit_codes: UnitCodes,
    /// The accountant confirmed the non-standard codes of the row.
    pub unit_codes_confirmed: bool,
}

impl ZLine {
    /// Revenue without VAT.
    pub fn net(&self) -> NetAmount {
        VatSplit::of_gross(self.amount, self.vat).net()
    }
}

/// Σ «Сума з ПДВ» over the rows of a Z-report table (sales or returns), with a blank amount as
/// zero. The first check of a Z-report compares this sum with the payment totals, and the answer of
/// `retail.zReport.import` shows it (`goodsTotal`).
pub fn lines_total(amounts: impl IntoIterator<Item = Option<GrossAmount>>) -> GrossAmount {
    amounts.into_iter().map(Option::unwrap_or_default).sum()
}

/// Header totals of a Z-report.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Payments {
    pub sales_cash: Amount,
    pub sales_card: Amount,
    pub sales_other: Amount,
    pub returns_cash: Amount,
    pub returns_card: Amount,
    pub returns_other: Amount,
    /// The rounding of the cash of the checks of the sales, signed: received less due.
    pub sales_rounding: Amount,
    /// The rounding of the cash of the checks of the returns, signed: paid out less due.
    pub returns_rounding: Amount,
}

/// The part of the rounding that was not received (paid out): of a negative one, else zero.
fn rounded_off(rounding: Amount) -> Amount {
    if rounding.is_negative() {
        -rounding
    } else {
        Amount::ZERO
    }
}

/// The part of the rounding received (paid out) over the sum of the checks, else zero.
fn rounded_up(rounding: Amount) -> Amount {
    if rounding.is_positive() {
        rounding
    } else {
        Amount::ZERO
    }
}

impl Payments {
    pub fn of(doc: &Document) -> Result<Payments> {
        let h = ZReportHeader::read_draft(&doc.header).strict()?;
        Ok(Payments {
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            sales_cash: h.sales_cash.unwrap_or_default(),
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            sales_card: h.sales_card.unwrap_or_default(),
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            sales_other: h.sales_other.unwrap_or_default(),
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            returns_cash: h.returns_cash.unwrap_or_default(),
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            returns_card: h.returns_card.unwrap_or_default(),
            // saturate: a blank Z-report sum means nothing was paid or returned that way: zero, as
            // the Z-report prints it
            returns_other: h.returns_other.unwrap_or_default(),
            // saturate: a blank rounding is none (a Z-report without it)
            sales_rounding: h.sales_rounding.unwrap_or_default(),
            // saturate: a blank rounding is none (a Z-report without it)
            returns_rounding: h.returns_rounding.unwrap_or_default(),
        })
    }

    pub fn sales(&self) -> Amount {
        self.sales_cash + self.sales_card + self.sales_other
    }

    pub fn returns(&self) -> Amount {
        self.returns_cash + self.returns_card + self.returns_other
    }

    /// The sales before the rounding of the cash: the revenue and the base of VAT — the rounding
    /// «не є знижкою або надбавкою» (Постанова НБУ № 25 п. 4, 4-1), so the contract value of ПКУ
    /// п. 188.1 is the sum before it.
    pub fn sales_due(&self) -> Amount {
        self.sales() - self.sales_rounding
    }

    /// The returns of a form before the rounding of the cash (only cash is rounded, п. 6).
    pub fn returns_due(&self, pay: Pay) -> Amount {
        match pay {
            Pay::Cash => self.returns_cash - self.returns_rounding,
            Pay::Card | Pay::Other => self.returns_of(pay),
        }
    }

    /// The cash received (paid out for the returns) over the sums of the checks.
    pub fn rounded_up(&self) -> (Amount, Amount) {
        (
            rounded_up(self.sales_rounding),
            rounded_up(self.returns_rounding),
        )
    }

    pub fn returns_of(&self, pay: Pay) -> Amount {
        match pay {
            Pay::Cash => self.returns_cash,
            Pay::Card => self.returns_card,
            Pay::Other => self.returns_other,
        }
    }

    pub fn net_cash(&self) -> Amount {
        self.sales_cash - self.returns_cash
    }
}

/// The payment totals by the calendar day of the checks: the rows of the table «Розбивка за днями
/// чеків», or, without it, the header totals on the date of the Z-report.
pub fn day_payments(doc: &Document) -> Result<BTreeMap<Date, Payments>> {
    let rows = doc.table_draft(ZReportTables::F.check_days).strict()?;
    if rows.is_empty() {
        return Ok(BTreeMap::from([(doc.date, Payments::of(doc)?)]));
    }
    let mut out: BTreeMap<Date, Payments> = BTreeMap::new();
    for r in rows {
        let Some(day) = r.date else { continue };
        let p = out.entry(day).or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.sales_cash += r.sales_cash.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.sales_card += r.sales_card.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.sales_other += r.sales_other.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.returns_cash += r.returns_cash.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.returns_card += r.returns_card.unwrap_or_default();
        // saturate: a blank value reads as its default; the document invariants reject fields that
        // must not be blank
        p.returns_other += r.returns_other.unwrap_or_default();
        // saturate: a blank rounding is none (a Z-report without it)
        p.sales_rounding += r.sales_rounding.unwrap_or_default();
        // saturate: a blank rounding is none (a Z-report without it)
        p.returns_rounding += r.returns_rounding.unwrap_or_default();
    }
    Ok(out)
}

/// Whether the Z-report is split by the days of its checks (the table «Розбивка за днями
/// чеків» has rows).
pub fn is_split(doc: &Document) -> bool {
    !doc.rows(ZReportTables::F.check_days.name()).is_empty()
}

/// Fiscal totals of a tax group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TaxGroup {
    pub sales_gross: GrossAmount,
    pub sales_vat: Amount,
    pub returns_gross: GrossAmount,
    pub returns_vat: Amount,
}

/// Fiscal totals by rate (from the `taxes` table).
pub fn tax_groups(doc: &Document) -> Result<BTreeMap<VatRate, TaxGroup>> {
    let mut out: BTreeMap<VatRate, TaxGroup> = BTreeMap::new();
    for row in doc.table_draft(ZReportTables::F.taxes).strict()? {
        let Some(rate) = row.rate else {
            continue;
        };
        let g = out.entry(rate).or_default();
        // saturate: a blank amount in a Z-report tax group is zero, as the Z-report prints it
        g.sales_gross += row.sales_gross.unwrap_or_default();
        // saturate: a blank VAT in a Z-report tax group is zero, as the Z-report prints it
        g.sales_vat += row.sales_vat.unwrap_or_default();
        // saturate: a blank returns amount of a tax group means nothing was returned
        g.returns_gross += row.returns_gross.unwrap_or_default();
        // saturate: a blank returns VAT of a tax group means nothing was returned
        g.returns_vat += row.returns_vat.unwrap_or_default();
    }
    Ok(out)
}

/// VAT included in a gross amount at a rate (0 for zero rates and `exempt`): «у т. ч. ПДВ», to the
/// kopeck, at the percentage in the list of rates on the date
/// ([`engine::vat::VatRates::in_gross`]).
pub fn vat_of(rates: &engine::vat::VatRates, gross: GrossAmount, rate: VatRate) -> Amount {
    rates.in_gross(rate, gross).vat()
}

/// Allocates `total` in proportion to the amounts of `lines` (positions where the weight is zero
/// get zero); if the set is empty or all weights are zero, nothing is allocated.
fn allocate(total: Amount, weights: &[GrossAmount]) -> Result<Vec<Amount>> {
    let w: Vec<_> = weights.iter().map(|a| a.amount().decimal()).collect();
    if w.iter().all(|x| x.is_zero()) {
        return Ok(vec![Amount::ZERO; weights.len()]);
    }
    Ok(Amount::allocate(total, &w)?)
}

/// Computes the lines of a Z-report: VAT by rate, payment shares, sale values.
pub fn compute(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Option<&Store>,
    vat_payer: bool,
) -> Result<Vec<ZLine>> {
    compute_at(ctx, doc, store, vat_payer, None)
}

/// [`compute`] with the store's `retail.stock` balances just before the Z-report already read
/// (`stock`: `crate::queries::stock::MonthStock`, for a check of many Z-reports of one month). With
/// `None` they are read here ([`stock_balances`]). The same balances give the same lines.
pub fn compute_at(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Option<&Store>,
    vat_payer: bool,
    stock: Option<HashMap<Option<Ref<Item>>, Balance>>,
) -> Result<Vec<ZLine>> {
    let itemised = store.is_none_or(|s| s.item_accounting);
    let mut lines = Vec::new();
    let t = ZReportTables::F;
    let sales = doc
        .table_draft(t.sales)
        .strict()?
        .into_iter()
        .map(|r| (r.base, None, None));
    let split = is_split(doc);
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let returns = doc
        .table_draft(t.returns)
        .strict()?
        .into_iter()
        .map(|r| (r.base, Some(r.sale_date), Some(Pay::of(r.payment_form))));
    for (i, base, sale_date, pay) in sales
        .enumerate()
        .map(|(i, (b, d, p))| (i, b, d, p))
        .chain(returns.enumerate().map(|(i, (b, d, p))| (i, b, d, p)))
    {
        let returned = pay.is_some();
        let item = base.item;
        let info = match item {
            Some(id) => ctx
                .catalog_item_opt(&id.id())?
                .filter(|it| it.catalog_type == Item::CODE)
                .map(|_| item_info(ctx, id))
                .transpose()?,
            None => None,
        };
        // Takes the rate of the row, otherwise that of its item by the shared rule
        // (`engine::vat::item_rate`), otherwise (a row without an item) the basic rate on the
        // report date (пп. «а» п. 193.1 ПКУ).
        let rate = match (base.vat_rate, item) {
            (Some(rate), _) => rate,
            (None, Some(id)) => engine::vat::item_rate_of(ctx, id, &rates)?,
            (None, None) => rates.standard()?,
        };
        let sale_date = sale_date.flatten();
        // The day of the row's checks: its own day only when the report is split.
        let day = match base.check_date {
            Some(d) if split => d,
            Some(_) | None => doc.date,
        };
        let kind = if !returned {
            LineKind::Sale
        } else if sale_date.is_some_and(|d| d < day) {
            LineKind::EarlierReturn
        } else {
            LineKind::SameDayReturn
        };
        let name = match &info {
            Some(i) => i.name.clone(),
            // saturate: a row without an item or a name is blank here; the row check rejects it
            // (validate)
            None => base.name.unwrap_or_default(),
        };
        lines.push(ZLine {
            kind,
            row: i,
            item,
            name,
            // saturate: a row without a card has no УКТ ЗЕД
            uktzed: info.as_ref().map(|i| i.uktzed.clone()).unwrap_or_default(),
            service: info.as_ref().is_some_and(|i| i.kind == ItemKind::Service),
            own_product: info.as_ref().is_some_and(|i| i.own_product()),
            rate,
            // saturate: a blank quantity is zero here; the row check rejects a quantity that is not
            // positive (validate)
            qty: base.qty.unwrap_or_default(),
            // saturate: a blank amount is zero here; the row check rejects it (validate)
            amount: base.amount.unwrap_or_default(),
            vat: Amount::ZERO,
            sale: Amount::ZERO,
            revaluation: Amount::ZERO,
            cash: Amount::ZERO,
            card: Amount::ZERO,
            other: Amount::ZERO,
            rounded_off: Amount::ZERO,
            // saturate: if a row's form of payment is blank, it is cash, the field's default
            // (`Pay::of`)
            pay: pay.unwrap_or(Pay::Cash),
            sale_date,
            day,
            // saturate: a row without codes has none
            unit_codes: base.unit_codes.unwrap_or_default(),
            unit_codes_confirmed: base.unit_codes_confirmed == Some(true),
        });
    }

    // VAT of the lines: the fiscal VAT of the tax group, or computed from the rate total
    // (rounded on the total of the rate, not per line), allocated by amount.
    if vat_payer {
        let groups = tax_groups(doc)?;
        // The fiscal VAT of a tax group covers the whole shift, so it is allocated over the lines
        // of that rate across every day. Without the groups, the VAT is computed on each rate's
        // total for each day of the checks (the base of that day's tax invoice).
        let by_day = groups.is_empty();
        let mut keys: Vec<(VatRate, Option<Date>)> = lines
            .iter()
            .map(|l| (l.rate, by_day.then_some(l.day)))
            .collect();
        keys.sort();
        keys.dedup();
        for (rate, day) in keys {
            let of = |kind: LineKind| -> Vec<usize> {
                (0..lines.len())
                    .filter(|&i| {
                        lines[i].rate == rate
                            && lines[i].kind == kind
                            && day.is_none_or(|d| lines[i].day == d)
                    })
                    .collect()
            };
            let (sales, same, earlier) = (
                of(LineKind::Sale),
                of(LineKind::SameDayReturn),
                of(LineKind::EarlierReturn),
            );
            let total =
                |idx: &[usize]| -> GrossAmount { idx.iter().map(|&i| lines[i].amount).sum() };
            let fiscal = groups.get(&rate);
            // A rate's sales and same-day returns form one net total for the day, and the day's VAT
            // is the VAT of that total (`engine::vat::daily_invoice::day_vat`). The tax invoice of
            // type 11 takes the same figure (so it is not 1 895,17 in the tax invoice and 1 938,33
            // − 43,17 = 1 895,16 in the entries).
            let dv = engine::vat::daily_invoice::day_vat(
                &rates,
                rate,
                total(&sales).amount(),
                total(&same).amount(),
                fiscal.map(|g| (g.sales_vat, g.returns_vat)),
            );
            let mut parts: Vec<(Vec<usize>, Amount)> = vec![(sales, dv.sales)];
            match fiscal {
                // The shift's fiscal VAT on returns covers the returns of every day.
                Some(_) => parts.push(([same, earlier].concat(), dv.returns)),
                None => {
                    parts.push((same, dv.returns));
                    let vat = if rate.is_taxed() {
                        vat_of(&rates, total(&earlier), rate)
                    } else {
                        Amount::ZERO
                    };
                    parts.push((earlier, vat));
                }
            }
            for (idx, vat) in parts {
                if idx.is_empty() {
                    continue;
                }
                let amounts: Vec<GrossAmount> = idx.iter().map(|&i| lines[i].amount).collect();
                for (k, share) in allocate(vat, &amounts)?.into_iter().enumerate() {
                    lines[idx[k]].vat = share;
                }
            }
        }
    }

    // The sales' payment shares come from the day of their checks for a split report, and from the
    // header otherwise.
    for (day, pay) in day_payments(doc)? {
        let sale_idx: Vec<usize> = (0..lines.len())
            .filter(|&i| lines[i].kind == LineKind::Sale && (!split || lines[i].day == day))
            .collect();
        let amounts: Vec<GrossAmount> = sale_idx.iter().map(|&i| lines[i].amount).collect();
        for (total, form) in [
            // The cash before the rounding: the revenue of the lines (their share of the rounding
            // down is taken off below).
            (pay.sales_cash - pay.sales_rounding, Pay::Cash),
            (pay.sales_card, Pay::Card),
            (pay.sales_other, Pay::Other),
        ] {
            for (k, share) in allocate(total, &amounts)?.into_iter().enumerate() {
                let l = &mut lines[sale_idx[k]];
                match form {
                    Pay::Cash => l.cash = share,
                    Pay::Card => l.card = share,
                    Pay::Other => l.other = share,
                }
            }
        }
        // The rounding down of the cash: a share of the lines of the sales, and of the lines of the
        // returns paid in cash.
        let return_idx: Vec<usize> = (0..lines.len())
            .filter(|&i| {
                lines[i].kind != LineKind::Sale
                    && lines[i].pay == Pay::Cash
                    && (!split || lines[i].day == day)
            })
            .collect();
        for (rounding, idx) in [
            (pay.sales_rounding, &sale_idx),
            (pay.returns_rounding, &return_idx),
        ] {
            let amounts: Vec<GrossAmount> = idx.iter().map(|&i| lines[i].amount).collect();
            for (k, share) in allocate(rounded_off(rounding), &amounts)?
                .into_iter()
                .enumerate()
            {
                let line = &mut lines[idx[k]];
                line.rounded_off = share;
                if line.kind == LineKind::Sale {
                    line.cash -= share;
                }
            }
        }
    }

    // Sale values: sales are issued at the accounting price one after another, and returns come
    // back at the current price (after the report's sales). A return of goods sold on an earlier
    // day reverses the disposal at the value at which the goods left 282 on the sale day; the
    // difference from the current price is a revaluation of the goods put back on the shelf (Dt 282
    // Ct 285, or a markdown charged to 285 / 946). Under П(С)БО 9 п. 22, Т_real is the sale value
    // of the goods sold, and a later price change of goods on hand is not a sale.
    match store {
        Some(s) if s.at_sale_prices && itemised => {
            let at = MomentBound::Before(doc_moment(doc));
            let mut balances = match stock {
                Some(b) => b,
                None => stock_balances(ctx, &doc.org, s.warehouse, at)?,
            };
            for pass_sales in [true, false] {
                for l in lines.iter_mut() {
                    if l.service || (l.kind == LineKind::Sale) != pass_sales {
                        continue;
                    }
                    let Some(item) = l.item else { continue };
                    let fallback = fallback_price(ctx, &doc.org, s.warehouse, item, doc.date)?;
                    let b: &mut Balance = balances.entry(Some(item)).or_default();
                    l.sale = if pass_sales {
                        b.issue(l.qty, fallback).0
                    } else {
                        b.receive(l.qty, fallback)
                    };
                    if l.kind == LineKind::EarlierReturn
                        && let Some(day) = l.sale_date
                        && let Some(sold) =
                            sold_value(ctx, &doc.org, s.warehouse, item, day, l.qty)?
                    {
                        l.revaluation = l.sale - sold;
                        l.sale = sold;
                    }
                }
            }
        }
        Some(s) if !s.at_sale_prices => {}
        _ => {
            for l in lines.iter_mut().filter(|l| !l.service) {
                l.sale = l.amount.amount();
            }
        }
    }
    Ok(lines)
}

/// The accounting sale value with which `qty` of an item left the store on `day`, from the sales of
/// the day's Z-reports (`retail.sales`, sale / qty); `None` if the item was not sold that day (the
/// goods then come back at the current price).
pub(super) fn sold_value(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    day: Date,
    qty: Qty,
) -> Result<Option<Amount>> {
    let f = RetailSalesRecord::F;
    // The warehouse is the first dimension of `retail.sales`: a bounded read of one key.
    let movements = ctx.key_movements(
        RetailSalesRecord::CODE,
        org,
        &RegKey::of(warehouse.id()).eq(f.item.name(), item.id()),
        Some(MomentBound::start_of_day(day)),
        Some(MomentBound::end_of_day(day)),
    )?;
    let (mut sold_qty, mut sold_sale) = (Exact::ZERO, Exact::ZERO);
    for m in movements.iter().filter(|m| m.sign > 0) {
        let r = RetailSalesRecord::from_reg_row(&m.row)?;
        sold_qty += Exact::from(r.qty);
        sold_sale += r.sale.exact();
    }
    if sold_qty <= Exact::ZERO {
        return Ok(None);
    }
    // Computes the value of the returned quantity at the unit value of the day's sales, to the
    // kopeck. It takes the product first, then the quotient, because the order decides the last
    // kopeck.
    Ok((Exact::from(qty) * sold_sale)
        .checked_div(sold_qty)
        .map(|v| v.round(Rounding::Kopeck)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    fn g(s: &str) -> GrossAmount {
        GrossAmount::from_amount(a(s))
    }

    #[test]
    fn vat_of_the_rate_total() {
        let r = engine::testing::vat_rates_on(kernel::date!(2026, 1, 1));
        // The worked example 11.2: 8 500.00 / 6 = 1 416.67; 212.50 / 6 = 35.42.
        assert_eq!(vat_of(&r, g("8500"), VatRate::Twenty), a("1416.67"));
        assert_eq!(vat_of(&r, g("212.50"), VatRate::Twenty), a("35.42"));
        // 7 %: 214.00 × 7 / 107 = 14.00
        assert_eq!(vat_of(&r, g("214"), VatRate::Seven), a("14.00"));
        assert_eq!(vat_of(&r, g("100"), VatRate::Exempt), Amount::ZERO);
        assert_eq!(vat_of(&r, g("100"), VatRate::ZeroDomestic), Amount::ZERO);
    }

    #[test]
    fn payment_shares_and_vat_allocation() {
        // The worked example 11.1: cash 7 200 and VAT 2 000 by the weights 7 000 / 5 000.
        assert_eq!(
            allocate(a("7200"), &[g("7000"), g("5000")]).unwrap(),
            vec![a("4200.00"), a("3000.00")]
        );
        assert_eq!(
            allocate(a("4800"), &[g("7000"), g("5000")]).unwrap(),
            vec![a("2800.00"), a("2000.00")]
        );
        assert_eq!(
            allocate(a("2000"), &[g("7000"), g("5000")]).unwrap(),
            vec![a("1166.67"), a("833.33")]
        );
        assert_eq!(
            allocate(a("10"), &[GrossAmount::ZERO]).unwrap(),
            vec![Amount::ZERO]
        );
        // Lines that cancel out give no proportion: an error, not a report without its VAT.
        assert!(allocate(a("2000"), &[g("100"), g("-100")]).is_err());
    }
}
