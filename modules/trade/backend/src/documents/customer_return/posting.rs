//! Posting of a return from a buyer: the deduction from revenue and the VAT correction by the kind
//! of item; the goods received at cost (at the sale's cost through a costing request, otherwise the
//! entered or average cost); the overpayment as an advance; the exchange difference of a currency
//! debt; `settlements`, `vat_events` and the reversal of the minimum base (see the documentation of
//! the type).

use std::collections::BTreeMap;

use engine::prelude::*;
use engine::typed::{Account, Currencies, Ref, TypedRow, doc_in};
use kernel::CurAmount;

use super::CustomerReturnType;
use super::min_base::{book, returned_min_base};
use super::model::{
    CustomerReturn, CustomerReturnGoodsRow, CustomerReturnHeader, CustomerReturnTables,
};
use crate::documents::codes::CUSTOMER_RETURN;
use crate::documents::common::{
    Deal, DocumentValuation, Line, Priced, SettlementMove, Side, UahFigures, VatEvents, assign_uah,
    deal_balance, doc_vat_mode, load_deal, priced_read_lines, return_excess_in, row_label,
    settles_at_rate, valued, with_cur,
};
use crate::documents::sales_invoice::costs::sale_costs;
use crate::model::items::Resolver;
use engine::fx::deal_rate_on;

/// The lines of a return from a buyer, priced in the currency of its contract and in hryvnias at
/// the rate of its date: the single valuation that its posting books and its form shows
/// (`common::put_uah_vat`), computed over bounded reads.
pub(crate) struct Valuation {
    deal: Deal,
    vat_rates: engine::vat::VatRates,
    typed: engine::typed::Doc<CustomerReturn>,
    lines: Vec<Line>,
    total_cur: CurAmount,
    total_uah: Amount,
}

pub(crate) fn valuation(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Valuation> {
    let deal = load_deal(ctx, doc, Side::Customer, "counterparty", "contract")?;
    let mode = doc_vat_mode(ctx, doc)?;
    let rate = deal_rate_on(ctx, doc.date, &deal)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let typed = doc_in::<CustomerReturn>(doc.clone(), &Currencies::of(ctx))?;
    // The rows are read only with their contract prices.
    let mut lines = priced_read_lines(
        &vat_rates,
        Priced::of(CustomerReturnTables::F.goods, &typed.tables.goods, mode)?,
        mode,
        rate.currency(),
    );
    let total_cur = CurAmount::sum(rate.currency(), lines.iter().map(Line::cur_total))?;
    let v = DocumentValuation::at_rate(total_cur, &rate)?;
    {
        let mut all: Vec<&mut Line> = lines.iter_mut().collect();
        assign_uah(&vat_rates, &mut all, &v, mode)?;
    }
    Ok(Valuation {
        deal,
        vat_rates,
        typed,
        lines,
        total_cur,
        total_uah: v.total_uah,
    })
}

/// The events for the returned lines, by rate. Goods sold where they lie outside the customs
/// territory («Не є об'єктом оподаткування») were not in the VAT return, and neither is their
/// return.
fn return_events(lines: &[Line]) -> VatEvents {
    let mut events = VatEvents::default();
    for l in lines
        .iter()
        .filter(|l| l.rate != engine::vat::VAT_NOT_OBJECT)
    {
        events.add(&l.rate, l.uah.base, l.uah.vat);
    }
    events
}

/// The hryvnias of the return its posting books ([`post`]: the debt of `settlements`, the events
/// of a VAT payer), for its form.
pub(crate) fn uah_figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<UahFigures> {
    let val = valuation(ctx, doc)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    Ok(UahFigures {
        debt: (!val.total_cur.is_zero()).then_some(val.total_uah),
        events: payer.then(|| return_events(&val.lines)),
    })
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let Valuation {
        deal,
        vat_rates,
        typed,
        lines,
        total_cur,
        total_uah,
    } = valuation(ctx, doc)?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;
    let warehouse = doc.header.read_req(CustomerReturnHeader::F.warehouse)?.id();
    let rows = &typed.tables.goods;
    let sale = CustomerReturnType::sale(ctx, doc)?.map(|d| d.id);
    let costs = match &sale {
        Some(id) => sale_costs(ctx, &ctx.document(id)?)?,
        None => BTreeMap::new(),
    };
    let balance = deal_balance(ctx, doc, &deal, Side::Customer)?;

    let receivable = Account::parse(acc.customer_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    // The VAT of the return waits for the registration of the adjustment, as «зменшення»; the money
    // of the returned goods credited as an advance goes to «ПДВ авансу».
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
    // The part of the return that decreases the first event (п. 192.1 ПКУ) waits for the
    // adjustment. The rest (a buyer who is not a VAT payer keeps the payment until its refund,
    // п. 192.2 ПКУ) stays the VAT of the advance that the payment now is, until the refund moves
    // it.
    let decrease = engine::vat::liability::return_decrease(
        ctx,
        &doc.org,
        (
            &deal.counterparty,
            &deal.contract,
            engine::settlements::invoice_key(ctx, doc, engine::typed::Ref::new(deal.counterparty))?,
        ),
        MomentBound::Before(doc.moment()),
        total_uah,
        doc.date,
    )?;
    let pending_part = |vat: Amount| {
        if decrease >= total_uah {
            vat
        } else {
            engine::vat::liability::share(vat, decrease, total_uah)
        }
    };
    let mut set = MovementSet::new();
    let events = return_events(&lines);
    let mut vat_total = Amount::ZERO;
    for (l, row) in lines.iter().zip(rows) {
        let accounts = res.accounts(ctx, &l.item)?;
        let subs = res.subs(l.item);
        // Returns of sales revenue (70x) go to 704 «Вирахування з доходу»; returns of other
        // current assets reverse 712 directly (Інструкція 291, рахунки 70, 71).
        let returns = if accounts.sales_revenue() {
            acc.sales_returns.clone()
        } else {
            Account::parse(&accounts.revenue, &chart)?
        };
        set.entry(with_cur(
            GlEntry::between(returns.clone(), receivable.clone(), l.uah.total)
                .dr_by_kind(&chart, &subs)
                .cr_subs(parties)
                .content(format!("Повернення товарів від покупця, {}", doc.number)),
            false,
            l.cur_total(),
        ));
        let pending = pending_part(l.uah.vat);
        for (vat, kind) in [
            (pending, pending643.clone()),
            (l.uah.vat - pending, advance643()?),
        ] {
            if vat.is_zero() && !(pending.is_zero() && l.uah.vat.is_zero()) {
                continue;
            }
            set.entry(
                GlEntry::between(acc.vat_liability.clone(), returns.clone(), vat)
                    .dr_subs(&kind)
                    .cr_by_kind(&chart, &subs)
                    .content(format!("Коригування ПДВ при поверненні, {}", doc.number)),
            );
            if vat.is_zero() {
                break;
            }
        }
        let stock = match &accounts.stock {
            Some(code) => Account::parse(code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let cost_account = Account::parse(&accounts.cost, &chart)?;
        let content = format!("Оприбуткування повернених товарів, {}", doc.number);
        if let Some(sale) = valued_by_sale(l, row, &sale, &costs) {
            // The goods come back at the share of the cost the sale has when the calculator
            // values it, so a back-dated change of the sale's cost reaches the return
            // (П(С)БО 9 п. 16; mod-inventory `attrs.returnOf`).
            let cost_subs = engine::analytics::resolve::slots_of(&chart, &accounts.cost, &subs);
            let mut request =
                CostingRequest::of_stock(Ref::new(warehouse), Ref::new(l.item), l.qty, stock)
                    .cr(cost_account);
            request.content = content;
            request.line_no = l.line_no();
            request.attrs = Some(json!({"returnOf": sale, "crSub": cost_subs}));
            set.cost(request);
        } else {
            let cost = return_cost(ctx, l, row, &warehouse, &costs)?;
            set.entry(
                GlEntry::between(stock, cost_account, cost)
                    .dr_by_kind(&chart, [("item", l.item), ("warehouse", warehouse)])
                    .dr_qty(l.qty)
                    .cr_by_kind(&chart, &subs)
                    .content(content),
            );
            set.movement(
                RegMovement::receipt("stock")
                    .dim("warehouse", warehouse)
                    .dim("item", l.item)
                    .dim("batch", doc.id)
                    .qty("qty", l.qty)
                    .amount("amount", cost)
                    .line(l.line_no()),
            );
        }
        vat_total += l.uah.vat;
    }
    let total = valued(total_cur, total_uah);
    let excess = return_excess_in(balance, total)?;
    if excess.uah().is_positive() {
        set.entry(with_cur(
            GlEntry::between(
                receivable.clone(),
                Account::parse(acc.advances_received(), &chart)?,
                excess.uah(),
            )
            .dr_subs(parties)
            .cr_subs(parties)
            .content(format!(
                "Переплата покупця після повернення віднесена на аванси, {}",
                doc.number
            )),
            true,
            excess.cur(),
        ));
    }
    // The settled part of a currency debt is recalculated on the date of the document (П(С)БО 21
    // п. 7–8), as a payment does; the excess becomes an advance without recalculation. The movement
    // declares this, and the calculator `fx_settlement` books the difference.
    set.movement(settles_at_rate(
        &deal,
        SettlementMove::of(&deal, Side::Customer)
            .sign(-1)
            .valued(total)
            .vat(vat_total)
            .movement(),
    ));
    if ctx.is_vat_payer(&doc.org, doc.date)? {
        let credit = credit_as_advance(doc)?;
        if credit {
            // The money paid for the returned goods, credited as payment for future supplies, is an
            // advance: the first event of п. 187.1 «а» ПКУ on the date of the return. Its liability
            // is Дт 643 Кт 641, booked as for an advance received. The adjustment of the return
            // itself waits for the buyer's registration (Дт 643 Кт 704 above, п. 192.1 ПКУ).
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
            let rate = single_rate(&lines);
            let vat = match rate {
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
                    "Податкові зобов'язання з ПДВ: оплату повернутого товару зараховано в аванс, {}",
                    doc.number
                ),
            ) {
                set.entry(e);
            }
        }
        events.emit_with(
            &vat_rates,
            &mut set,
            &deal,
            "OUT",
            "RETURN",
            CUSTOMER_RETURN,
            credit_attrs(credit),
        )?;
        // Reverses the returned goods' share of the minimum base (п. 188.1, 192.1 ПКУ; the policy
        // cannot switch the minimum base off).
        if let Some(sale_id) = sale {
            let by_rate = returned_min_base(ctx, &sale_id, &lines)?;
            book(
                ctx,
                &mut set,
                &by_rate,
                engine::typed::Ref::new(deal.counterparty),
                engine::typed::Ref::new(deal.contract),
                -1,
                doc,
                Some(sale_id),
            )?;
        }
    }
    Ok(set)
}

/// The sale by which a returned line is valued, when the row has no entered cost and the sale has
/// written the item off at cost. Such a line is received through a costing request at its share of
/// the sale's cost, which the calculator keeps up to date; other lines are valued once by
/// [`return_cost`].
fn valued_by_sale(
    line: &Line,
    row: &CustomerReturnGoodsRow,
    sale: &Option<Id>,
    sale_costs: &BTreeMap<Id, (Qty, Amount)>,
) -> Option<Id> {
    if row.cost.is_some() {
        return None;
    }
    sale.filter(|_| {
        sale_costs
            .get(&line.item)
            .is_some_and(|(qty, _)| qty.is_positive())
    })
}

/// Cost of returned goods: the entered row cost, else the unit cost of the original sale, else
/// the current average cost on the warehouse.
fn return_cost(
    ctx: &PostingCtx<'_>,
    line: &Line,
    row: &CustomerReturnGoodsRow,
    warehouse: &Id,
    sale_costs: &BTreeMap<Id, (Qty, Amount)>,
) -> Result<Amount> {
    if let Some(cost) = row.cost {
        return Ok(cost);
    }
    if let Some((qty, amount)) = sale_costs.get(&line.item)
        && qty.is_positive()
    {
        return Ok(line.qty.share_of(*qty, *amount));
    }
    let stock = ctx.balance_total(
        "stock",
        &DimFilter::new()
            .eq("warehouse", warehouse)
            .eq("item", line.item),
    )?;
    let (qty, amount) = (
        stock.qty(engine::stock::register::StockRecord::F.qty.name())?,
        stock.amount(engine::stock::register::StockRecord::F.amount.name())?,
    );
    if qty.is_positive() && !amount.is_negative() {
        return Ok(line.qty.share_of(qty, amount));
    }
    Err(Error::field(
        format!("goods[{}].cost", line.index),
        format!(
            "{}: не вдалося визначити собівартість «{}» — немає собівартості реалізації і залишку на складі. Вкажіть собівартість у рядку.",
            row_label("Товари", line.index),
            ctx.repr(&line.item.to_string())?
        ),
    ))
}

/// Whether the money paid for the returned goods is credited as the payment of the supplies to
/// come (the header field `creditAsAdvance`, [`engine::vat::cover::CREDIT_AS_ADVANCE`]).
pub(crate) fn credit_as_advance(doc: &Document) -> Result<bool> {
    doc.header.read_or_default(
        crate::documents::customer_return::CustomerReturnHeader::F.credit_as_advance,
    )
}

/// The attributes of the `RETURN` events of a return whose money is credited as an advance.
pub(crate) fn credit_attrs(credit: bool) -> engine::vat::attrs::VatEventAttrs {
    engine::vat::attrs::VatEventAttrs {
        credit_as_advance: credit.then_some(true),
        ..Default::default()
    }
}

/// The single rate of the lines, if they all share it.
fn single_rate(lines: &[Line]) -> Option<&str> {
    let first = lines.first()?.rate.as_str();
    lines.iter().all(|l| l.rate == first).then_some(first)
}
