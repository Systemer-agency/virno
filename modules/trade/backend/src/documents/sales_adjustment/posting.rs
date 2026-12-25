//! Posting of «Коригування реалізації»: a price decrease (Dt 704 Ct 361, Dt 643 Ct 704, an
//! overpayment credited as an advance, the exchange difference of a currency debt, `settlements`
//! (−), `vat_events` (out, `RETURN`)) or an increase (Dt 361 Ct 70x, Dt 681 Ct 361 for the buyer's
//! advance it takes, Dt 70x Ct 643 for the VAT of that advance and Ct 641 for the rest,
//! `settlements` (+), `vat_events` (out, `PRICE_INCREASE`)); see the type's documentation.

use engine::prelude::*;
use engine::typed::{Account, Currencies, TypedRow, doc_in};
use kernel::{CurAmount, Currency};

use super::is_increase;
use super::lines::{adjustment_reason, changes};
use super::model::{
    AdjustmentGoodsRow, AdjustmentServiceRow, ChangeFields, SalesAdjustment, SalesAdjustmentHeader,
};
use crate::documents::codes::SALES_ADJUSTMENT;
use crate::documents::common::{
    BuyerAdvance, Deal, DocumentValuation, Line, SettlementMove, Side, UahFigures, VatEvents,
    VatMode, assign_uah, close_buyer_advance, deal_balance, doc_vat_mode, document_valuation,
    effective_rate_of, load_deal, offset_advance_valued, return_excess_in, settles_at_rate, valued,
    with_cur,
};
use crate::model::items::Resolver;
use engine::fx::deal_rate_on;

/// The changed lines of an adjustment priced in its contract's currency and in hryvnias at the rate
/// of its date (`increase` means a price increase). An increase is a supply: the part the buyer's
/// advance covers is at the hryvnias of the advance (П(С)БО 21 п. 6), as in a sale. Posting books
/// this valuation and the form shows the same one (`common::put_uah_vat`), computed over the
/// bounded reads.
pub(crate) struct Valuation {
    deal: Deal,
    mode: VatMode,
    rate: kernel::FxRate,
    vat_rates: engine::vat::VatRates,
    lines: Vec<Change>,
    total_cur: CurAmount,
    v: DocumentValuation,
}

pub(crate) fn valuation(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    increase: bool,
) -> Result<Valuation> {
    let deal = load_deal(ctx, doc, Side::Customer, "counterparty", "contract")?;
    let mode = doc_vat_mode(ctx, doc)?;
    let rate = deal_rate_on(ctx, doc.date, &deal)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let mut lines = change_lines(ctx, doc, mode, rate.currency(), increase)?;
    let total_cur = CurAmount::sum(rate.currency(), lines.iter().map(|c| c.line.cur_total()))?;
    let v = if increase {
        document_valuation(
            deal_balance(ctx, doc, &deal, Side::Customer)?,
            total_cur,
            &rate,
        )?
    } else {
        DocumentValuation::at_rate(total_cur, &rate)?
    };
    {
        let mut all: Vec<&mut Line> = lines.iter_mut().map(|c| &mut c.line).collect();
        assign_uah(&vat_rates, &mut all, &v, mode)?;
    }
    Ok(Valuation {
        deal,
        mode,
        rate,
        vat_rates,
        lines,
        total_cur,
        v,
    })
}

/// The events of the changed lines, by rate (goods «Не є об'єктом оподаткування» are not in
/// the VAT return, [`Change::in_return`]).
fn change_events(lines: &[Change]) -> VatEvents {
    let mut events = VatEvents::default();
    for c in lines.iter().filter(|c| c.in_return()) {
        events.add(&c.line.rate, c.line.uah.base, c.line.uah.vat);
    }
    events
}

/// Whether the adjustment books its events: for an increase, if the organization is a VAT payer;
/// for a decrease, if it is a VAT payer whose discount lowers the liabilities (п. 192.2 ПКУ,
/// [`super::decrease_lowers_liabilities`]).
fn books_events(ctx: &dyn engine::BoundedReads, doc: &Document, increase: bool) -> Result<bool> {
    Ok((increase || super::decrease_lowers_liabilities(ctx, doc)?)
        && ctx.is_vat_payer(&doc.org, doc.date)?)
}

/// The hryvnias of the adjustment its posting books ([`post`]: the debt of `settlements`, the
/// events of the change), for its form.
pub(crate) fn uah_figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<UahFigures> {
    let increase = is_increase(doc)?;
    let val = valuation(ctx, doc, increase)?;
    Ok(UahFigures {
        debt: (!val.total_cur.is_zero()).then_some(val.v.total_uah),
        events: books_events(ctx, doc, increase)?.then(|| change_events(&val.lines)),
    })
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    if is_increase(doc)? {
        return post_increase(ctx, doc);
    }
    let Valuation {
        deal,
        mode,
        rate,
        vat_rates,
        lines,
        total_cur,
        v,
    } = valuation(ctx, doc, false)?;
    let total_uah = v.total_uah;
    let sale = doc.header.read_req(SalesAdjustmentHeader::F.sale)?.id();
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;
    let balance = deal_balance(ctx, doc, &deal, Side::Customer)?;
    // п. 192.2 ПКУ: a discount to a buyer that was not a VAT payer on the date of the sale keeps
    // the liabilities. The VAT stays in the decrease of revenue (Dt 704 Ct 361 with VAT), with no
    // Dt 643 Ct 704 and no tax adjustment.
    let lowers = super::decrease_lowers_liabilities(ctx.reads(), doc)?;

    let receivable = Account::parse(acc.customer_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    // The VAT of the lower price waits under «зменшення» for the registration of the adjustment;
    // the overpayment credited as an advance goes under «ПДВ авансу».
    let pending643 = engine::vat::balance_kind::subs(
        deal.counterparty,
        deal.contract,
        &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::PendingAdjustment)?,
    );
    let advance643 = || -> Result<[String; 3]> {
        Ok(engine::vat::balance_kind::subs(
            deal.counterparty,
            deal.contract,
            &engine::vat::balance_kind::kind_id(ctx, engine::vat::Kind643::Advance)?,
        ))
    };
    // The difference of the equivalent of the price is an expense (949), not a deduction of the
    // revenue.
    let difference = super::equivalent::is_difference(&doc.header)?
        .then(|| super::equivalent::loss(ctx))
        .transpose()?;
    let mut set = MovementSet::new();
    let events = change_events(&lines);
    let mut vat_total = Amount::ZERO;
    for c in &lines {
        let l = &c.line;
        let accounts = res.accounts(ctx, &l.item)?;
        let mut subs = res.subs(l.item);
        // Discounts on sales revenue (70x) go to 704 «Вирахування з доходу»; revenue of
        // other current assets (712) is reduced directly (Інструкція № 291, рахунки 70, 71).
        let reduce = if let Some((account, item)) = &difference {
            replace_sub(&mut subs, *item);
            account.clone()
        } else if accounts.sales_revenue() {
            acc.sales_returns.clone()
        } else {
            Account::parse(&accounts.revenue, &chart)?
        };
        set.entry(with_cur(
            GlEntry::between(reduce.clone(), receivable.clone(), l.uah.total)
                .dr_by_kind(&chart, &subs)
                .cr_subs(parties)
                .content(format!(
                    "{}, {}",
                    if difference.is_some() {
                        EQUIVALENT_DIFFERENCE
                    } else {
                        "Коригування реалізації (зменшення ціни)"
                    },
                    doc.number
                )),
            false,
            l.cur_total(),
        ));
        if lowers {
            set.entry(
                GlEntry::between(acc.vat_liability.clone(), reduce.clone(), l.uah.vat)
                    .dr_subs(&pending643)
                    .cr_by_kind(&chart, &subs)
                    .content(format!(
                        "Зменшення податкових зобов'язань з ПДВ за коригуванням, {}",
                        doc.number
                    )),
            );
        }
        if lowers {
            vat_total += l.uah.vat;
        }
    }
    // A discount on a paid supply does not by itself make the overpayment an advance: until a
    // document refunds it or credits it to another supply, it is the seller's payable to the buyer.
    // Without the flag the overpayment stays the seller's debt on the credit of 361. With the flag
    // it is credited as an advance received (681) and, for a VAT payer, its liability Дт 643 Кт 641
    // arises on the date of the crediting (п. 187.1 «а», 201.7 ПКУ), as for a return of paid goods.
    let credit = super::credit_as_advance(doc)?;
    let total = valued(total_cur, total_uah);
    let excess_valued = return_excess_in(balance, total)?;
    let (excess, excess_cur) = (excess_valued.uah(), excess_valued.cur());
    if excess.is_positive() && credit {
        set.entry(with_cur(
            GlEntry::between(
                receivable.clone(),
                Account::parse(acc.advances_received(), &chart)?,
                excess,
            )
            .dr_subs(parties)
            .cr_subs(parties)
            .content(format!(
                "Переплату покупця після зменшення ціни зараховано в аванс, {}",
                doc.number
            )),
            true,
            excess_cur,
        ));
    }
    // The settled part of a currency debt is revalued on the date of the document (П(С)БО 21
    // п. 7–8), as a payment does; the excess becomes an advance without revaluation: the movement
    // declares it, and the calculator `fx_settlement` books the difference. Without the flag the
    // overpayment stays on the credit of 361 until it is refunded or credited; it is not made an
    // advance received (681) without a tax invoice.
    set.movement(settles_at_rate(
        &deal,
        SettlementMove::of(&deal, Side::Customer)
            .sign(-1)
            .valued(total)
            .vat(vat_total)
            .keep_on_debt(!credit)
            .movement(),
    ));
    if books_events(ctx, doc, false)? {
        if credit {
            let freed = engine::vat::liability::freed_by_return(
                ctx,
                &doc.org,
                (
                    &deal.counterparty,
                    &deal.contract,
                    engine::settlements::invoice_key(
                        ctx,
                        doc,
                        engine::typed::Ref::new(deal.counterparty),
                    )?,
                ),
                MomentBound::Before(doc.moment()),
                total_uah,
                doc.date,
            )?;
            let first = lines.first().map(|c| c.line.rate.as_str());
            let vat = match first.filter(|r| lines.iter().all(|c| c.line.rate == *r)) {
                Some(rate) => engine::vat::liability::advance_part_vat(
                    &vat_rates, vat_total, freed, total_uah, rate,
                ),
                None => engine::vat::liability::share(vat_total, freed, total_uah),
            };
            if let Some(e) = engine::vat::liability::advance(
                advance643()?,
                vat,
                engine::vat::liability::vat_tax_id(ctx)?.as_deref(),
                format!(
                    "Податкові зобов'язання з ПДВ: переплату після зменшення ціни зараховано в аванс, {}",
                    doc.number
                ),
            ) {
                set.entry(e);
            }
        }
        let attrs = engine::vat::attrs::VatEventAttrs {
            adjustment_reason: Some(adjustment_reason(doc)?),
            sale: Some(sale),
            credit_as_advance: credit.then_some(true),
            ..Default::default()
        };
        events.emit_with(
            &vat_rates,
            &mut set,
            &deal,
            "OUT",
            "RETURN",
            SALES_ADJUSTMENT,
            attrs,
        )?;
        // п. 188.1 ПКУ: a new base below the purchase price brings the liabilities on the excess
        // and the event of a tax invoice of type 15.
        let by_rate = super::min_base::added_min_base(ctx, doc, &sale, mode, &rate)?;
        super::min_base::book(
            ctx,
            &mut set,
            &by_rate,
            engine::typed::Ref::new(deal.counterparty),
            engine::typed::Ref::new(deal.contract),
            1,
            doc,
            Some(sale),
        )?;
    }
    Ok(set)
}

/// Posting of an increase of the price: Dt 361 (362) Ct 70x the increase with VAT, Dt 681 Ct 361
/// the buyer's advance it takes, `settlements` (+), `vat_events` (out, `PRICE_INCREASE`). The buyer
/// may pay the difference before the document is entered (or earlier on the same day): that payment
/// is an advance with its liability Dt 643 Ct 641, so the increase closes the VAT of the advance
/// (Dt 70x Ct 643) and charges on 641 only the VAT of the rest, as a sale does
/// ([`close_buyer_advance`]).
fn post_increase(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let Valuation {
        deal,
        vat_rates,
        lines,
        v,
        ..
    } = valuation(ctx, doc, true)?;
    let sale = doc.header.read_req(SalesAdjustmentHeader::F.sale)?.id();
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;
    let receivable = Account::parse(acc.customer_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    // The difference of the equivalent of the price is other operating income (719), not revenue of
    // the sale.
    let difference = super::equivalent::is_difference(&doc.header)?
        .then(|| super::equivalent::gain(ctx))
        .transpose()?;
    let mut set = MovementSet::new();
    let events = change_events(&lines);
    let mut vat_total = Amount::ZERO;
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let line_vats: Vec<(&str, Amount, Amount)> = lines
        .iter()
        .map(|c| (c.line.rate.as_str(), c.line.uah.gross(), c.line.uah.vat))
        .collect();
    let BuyerAdvance {
        covered,
        subs: advance,
    } = close_buyer_advance(
        ctx,
        doc,
        &deal,
        (&vat_rates, &v),
        &line_vats,
        payer,
        &mut set,
    )?;
    let mut covered = covered.into_iter();
    for c in &lines {
        let l = &c.line;
        let accounts = res.accounts(ctx, &l.item)?;
        let mut subs = res.subs(l.item);
        let revenue = if let Some((account, item)) = &difference {
            replace_sub(&mut subs, *item);
            account.clone()
        } else {
            Account::parse(&accounts.revenue, &chart)?
        };
        set.entry(with_cur(
            GlEntry::between(receivable.clone(), revenue.clone(), l.uah.total)
                .dr_subs(parties)
                .cr_by_kind(&chart, &subs)
                .content(format!(
                    "{}, {}",
                    if difference.is_some() {
                        EQUIVALENT_DIFFERENCE
                    } else {
                        "Коригування реалізації (збільшення ціни)"
                    },
                    doc.number
                )),
            true,
            l.cur_total(),
        ));
        // saturate: a line past those the advances covered has no covered VAT
        let covered_vat = covered.next().unwrap_or_default();
        for e in engine::vat::liability::supply(
            GlEntry::between(revenue, acc.vat_liability.clone(), l.uah.vat)
                .dr_by_kind(&chart, &subs)
                .cr_subs(&advance)
                .content(format!(
                    "Податкові зобов'язання з ПДВ за збільшенням ціни, {}",
                    doc.number
                )),
            covered_vat,
            tax.as_deref(),
        ) {
            set.entry(e);
        }
        vat_total += l.uah.vat;
    }
    if let Some(e) = offset_advance_valued(
        Side::Customer,
        &acc.settlements,
        &deal,
        v.offset,
        format!("Залік авансу покупця, {}", doc.number),
    ) {
        set.entry(e);
    }
    set.movement(
        SettlementMove::of(&deal, Side::Customer)
            .sign(1)
            .valued(v.valued())
            .vat(vat_total)
            .movement(),
    );
    if books_events(ctx, doc, true)? {
        events.emit_with(
            &vat_rates,
            &mut set,
            &deal,
            "OUT",
            engine::vat::PRICE_INCREASE,
            SALES_ADJUSTMENT,
            engine::vat::attrs::VatEventAttrs {
                adjustment_reason: Some(adjustment_reason(doc)?),
                sale: Some(sale),
                ..Default::default()
            },
        )?;
    }
    Ok(set)
}

/// The text of the entries of the difference of the equivalent of the price.
const EQUIVALENT_DIFFERENCE: &str = "Різниця курсу еквівалента ціни на дату оплати";

/// Puts the item of income or expense of the difference in the place of the one of the sale.
fn replace_sub(subs: &mut Vec<(&'static str, Id)>, item: (&'static str, Id)) {
    subs.retain(|(kind, _)| *kind != item.0);
    subs.push(item);
}

/// A row of an adjustment: its item, the quantity and the price before and after, the rate.
trait ChangeRow {
    fn item(&self) -> Id;
    fn before(&self) -> (Qty, Price);
    fn after(&self) -> (Qty, Price);
    fn change(&self) -> &ChangeFields;
}

macro_rules! change_row {
    ($($ty:ty),*) => {$(
        impl ChangeRow for $ty {
            fn item(&self) -> Id {
                self.item.id()
            }
            fn before(&self) -> (Qty, Price) {
                (
                    // saturate: a line the adjustment adds had nothing before: zero quantity and price
                    self.qty_before.unwrap_or(Qty::ZERO),
                    // saturate: a line the adjustment adds had no price before: zero
                    self.price_before.unwrap_or(Price::ZERO),
                )
            }
            fn after(&self) -> (Qty, Price) {
                (self.qty, self.price)
            }
            fn change(&self) -> &ChangeFields {
                &self.change
            }
        }
    )*};
}

change_row!(AdjustmentGoodsRow, AdjustmentServiceRow);

/// A change line of an adjustment, with the table of its row.
struct Change {
    line: Line,
    /// The row is of the table «Товари» (not «Послуги»).
    goods: bool,
}

impl Change {
    /// Whether the change goes to the VAT return as a `vat_events` event. Goods sold where they lie
    /// outside the customs territory (a goods row «Не є об'єктом оподаткування», пп. «а» п. 185.1,
    /// пп. «а» п. 186.1 ПКУ) are not shown in the return, neither in line 5 nor in Д4 (Порядок № 21
    /// розд. V п. 3 пп. 6 does not name them; ЗІР 101.24 № 42881, № 43591). The sale itself
    /// (`sales_invoice::posting`) and its return (`customer_return::posting`) are not shown either,
    /// and a change of their price is a change of that same supply, so it is not shown. Services
    /// abroad stay in line 5.
    fn in_return(&self) -> bool {
        !(self.goods && self.line.rate == engine::vat::VAT_NOT_OBJECT)
    }
}

/// The change lines of an adjustment's rows (before − after for a decrease, after − before for an
/// increase) in the sale's VAT mode and the contract currency; a row that changes nothing is no
/// line.
fn change_lines(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    mode: VatMode,
    currency: Currency,
    increase: bool,
) -> Result<Vec<Change>> {
    let typed = doc_in::<SalesAdjustment>(doc.clone(), &Currencies::of(ctx))?;
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    // The rows of both tables: before and after are each one document (`lines::doc_changes`).
    let mut rows: Vec<(usize, Id, Qty, String)> = Vec::new();
    let (mut before, mut after) = (Vec::new(), Vec::new());
    collect_rows(
        &typed.tables.goods,
        mode,
        &mut rows,
        &mut before,
        &mut after,
    );
    // The rows of «Товари» go first.
    let goods_rows = rows.len();
    collect_rows(
        &typed.tables.services,
        mode,
        &mut rows,
        &mut before,
        &mut after,
    );
    let codes: Vec<String> = rows.iter().map(|(.., rate)| rate.clone()).collect();
    let mut lines = Vec::new();
    for (n, ((index, item, qty1, rate), (_, _, decrease))) in rows
        .into_iter()
        .zip(changes(&rates, &codes, &before, &after, mode))
        .enumerate()
    {
        let cur = if increase {
            decrease.negated()
        } else {
            decrease
        };
        if cur.total.is_zero() && cur.vat.is_zero() {
            continue;
        }
        lines.push(Change {
            line: Line::new(index, item, qty1, rate, cur, currency),
            goods: n < goods_rows,
        });
    }
    Ok(lines)
}

/// The rows of a table of an adjustment: index, item, quantity after and rate, with their
/// `(qty, price)` before and after.
fn collect_rows<R: ChangeRow>(
    rows: &[R],
    mode: VatMode,
    out: &mut Vec<(usize, Id, Qty, String)>,
    before: &mut Vec<(Qty, Price)>,
    after: &mut Vec<(Qty, Price)>,
) {
    for (index, row) in rows.iter().enumerate() {
        let rate = effective_rate_of(row.change().vat_rate, mode);
        let (qty1, price1) = row.after();
        out.push((index, row.item(), qty1, rate));
        before.push(row.before());
        after.push((qty1, price1));
    }
}
