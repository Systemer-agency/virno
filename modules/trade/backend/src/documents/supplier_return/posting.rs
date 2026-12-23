//! Posting of a return to a supplier: the goods written off from the receipt's batch by costing
//! requests, the tax credit corrected, an overpayment as an advance issued, the exchange difference
//! of a currency contract, `settlements` and `vat_events` (see the type's documentation).

use engine::prelude::*;
use engine::stock::DR_CURRENCY;
use engine::typed::{Account, Currencies, Ref, TypedRow, doc_in};
use kernel::{CurAmount, Currency};

use super::model::{SupplierReturn, SupplierReturnHeader, SupplierReturnTables};
use super::{BATCH_ATTR, RETURN_ATTR};
use crate::documents::codes::SUPPLIER_RETURN;
use crate::documents::common::{
    Deal, DocumentValuation, Line, Priced, SettlementMove, Side, UahFigures, VatEvents, assign_uah,
    counterparty_vat_payer, deal_balance, doc_vat_mode, load_deal, priced_read_lines,
    read_doc_lines, return_excess_in, settles_at_rate, valued, with_cur,
};
use crate::model::items::Resolver;
use crate::setup::seed::{RETURN_GAIN_ITEM, RETURN_LOSS_ITEM};
use engine::fx::deal_rate_on;

/// The lines of a return to a supplier priced in the contract currency and in hryvnias at the rate
/// of its date, and the debt it reduces. Posting books this valuation and the form shows the same
/// one (`common::put_uah_vat`), computed over the bounded reads.
pub(crate) struct Valuation {
    deal: Deal,
    vat_rates: engine::vat::VatRates,
    currency: Currency,
    typed: engine::typed::Doc<SupplierReturn>,
    lines: Vec<Line>,
    total_cur: CurAmount,
    total_uah: Amount,
    receipt_rate: Option<(Amount, Amount)>,
}

pub(crate) fn valuation(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Valuation> {
    let deal = load_deal(ctx, doc, Side::Supplier, "counterparty", "contract")?;
    let mode = doc_vat_mode(ctx, doc)?;
    let rate = deal_rate_on(ctx, doc.date, &deal)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let typed = doc_in::<SupplierReturn>(doc.clone(), &Currencies::of(ctx))?;
    // The rows are read only with their contract prices.
    let mut lines = priced_read_lines(
        &vat_rates,
        Priced::of(SupplierReturnTables::F.goods, &typed.tables.goods, mode)?,
        mode,
        rate.currency(),
    );
    let total_cur = CurAmount::sum(rate.currency(), lines.iter().map(Line::cur_total))?;
    let v = DocumentValuation::at_rate(total_cur, &rate)?;
    {
        let mut all: Vec<&mut Line> = lines.iter_mut().collect();
        assign_uah(&vat_rates, &mut all, &v, mode)?;
    }
    // Under a currency contract the goods go back at their historical value: the return price in
    // currency at the rate of the receipt (НП(С)БО 21 п. 7 «б»), or without a receipt at the rate
    // of the document.
    let receipt_rate = match typed.header.receipt.map(|r| r.id()) {
        Some(b) if deal.foreign() => receipt_rate(ctx, &b)?,
        _ => None,
    };
    Ok(Valuation {
        deal,
        vat_rates,
        currency: rate.currency(),
        typed,
        lines,
        total_cur,
        total_uah: v.total_uah,
        receipt_rate,
    })
}

/// The net of a line at historical value ([`valuation`]).
fn historical(receipt_rate: Option<(Amount, Amount)>, l: &Line) -> Amount {
    match receipt_rate {
        Some((uah, cur)) => l.cur.net().mul_dec(uah.decimal() / cur.decimal()),
        None => l.uah.net(),
    }
}

/// The debt the return reduces in hryvnias: the historical net of the lines and their VAT.
fn reversed(receipt_rate: Option<(Amount, Amount)>, lines: &[Line]) -> Amount {
    lines
        .iter()
        .map(|l| historical(receipt_rate, l) + l.uah.vat)
        .sum()
}

/// The lines' events, by rate: the correction of the tax credit and the buyer's own supply of the
/// part that `supply` takes; together they make up the base and the VAT of every line.
fn return_events(lines: &[Line], supply: &BuyerSupply) -> (VatEvents, VatEvents) {
    let (mut events, mut supply_events) = (VatEvents::default(), VatEvents::default());
    for (i, l) in lines.iter().enumerate() {
        let (supply_base, supply_vat) = supply.line(i);
        events.add(&l.rate, l.uah.base - supply_base, l.uah.vat - supply_vat);
        supply_events.add(&l.rate, supply_base, supply_vat);
    }
    (events, supply_events)
}

/// The hryvnias of the return that posting books ([`post`]: the debt of `settlements`, and the
/// events of a VAT payer whose supplier is one), for its form. The buyer's own supply only moves
/// the amounts between its two kinds of events, so they are the same without it.
pub(crate) fn uah_figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<UahFigures> {
    let val = valuation(ctx, doc)?;
    let (events, supply) = return_events(&val.lines, &BuyerSupply::default());
    Ok(UahFigures {
        debt: (!val.total_cur.is_zero()).then_some(reversed(val.receipt_rate, &val.lines)),
        events: books_events(ctx, doc)?.then(|| events.merged(&supply)),
    })
}

/// A VAT payer books the events of a return to a supplier who is one (п. 198.6 ПКУ).
fn books_events(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(ctx.is_vat_payer(&doc.org, doc.date)? && counterparty_vat_payer(ctx, doc)? != Some(false))
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let Valuation {
        deal,
        vat_rates,
        currency,
        typed,
        lines,
        total_cur,
        total_uah,
        receipt_rate,
    } = valuation(ctx, doc)?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let foreign = deal.foreign();
    let warehouse = doc.header.read_req(SupplierReturnHeader::F.warehouse)?.id();
    // The goods returned are the units of the receipt: they are written off from its batch
    // (identified cost, П(С)БО 9 п. 16, 17), not by FIFO.
    let batch = typed.header.receipt.map(|r| r.id());
    let balance = deal_balance(ctx, doc, &deal, Side::Supplier)?;
    let chart = ctx.chart()?;
    let payable = Account::parse(acc.supplier_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    // Make sure the items of the difference calculator exist before anything is written.
    ctx.require_catalog_by_code("expense_item", RETURN_LOSS_ITEM)?;
    ctx.require_catalog_by_code("income_item", RETURN_GAIN_ITEM)?;
    let mut set = MovementSet::new();
    let mut vat_total = Amount::ZERO;
    let vat_events = books_events(ctx, doc)?;
    // A provisional decision: the part of the return on the supplier's tax invoices older than 1095
    // days is the buyer's own supply under the option of the VAT module (see `BuyerSupply`).
    let supply = if vat_events {
        BuyerSupply::of(
            ctx,
            doc,
            (deal.counterparty, deal.contract),
            &lines,
            batch,
            currency,
        )?
    } else {
        BuyerSupply::default()
    };
    let (events, supply_events) = return_events(&lines, &supply);
    for (i, l) in lines.iter().enumerate() {
        let net = historical(receipt_rate, l);
        let mut attrs = json!({RETURN_ATTR: {"net": net, "foreign": foreign}});
        if foreign {
            attrs[RETURN_ATTR]["currency"] = json!(currency.as_str());
            attrs[DR_CURRENCY] = json!({"currency": currency.as_str(), "amount": l.cur.net()});
        }
        if let Some(b) = batch {
            attrs[BATCH_ATTR] = json!(b);
        }
        let stock = match res.accounts(ctx, &l.item)?.stock {
            Some(code) => Account::parse(&code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let content = format!("Повернення товарів постачальнику, {}", doc.number);
        // The goods are written off at cost straight against the debt (no clearing account 949);
        // the price difference is booked by the calculator `trade.return_diff`.
        set.cost(
            CostingRequest::of_stock(
                Ref::new(warehouse),
                Ref::new(l.item),
                l.qty,
                payable.clone(),
            )
            .dr_subs(parties)
            .cr(stock)
            .content(content)
            .attrs(attrs)
            .line(l.line_no()),
        );
        let (_, supply_vat) = supply.line(i);
        let credit_vat = l.uah.vat - supply_vat;
        if !credit_vat.is_zero() || supply_vat.is_zero() {
            set.entry(with_cur(
                GlEntry::between(payable.clone(), acc.vat_credit.clone(), credit_vat)
                    .dr_subs(parties)
                    .cr_subs(parties)
                    .content(format!(
                        "Коригування податкового кредиту при поверненні, {}",
                        doc.number
                    )),
                true,
                cur_part(l, credit_vat),
            ));
        }
        if !supply_vat.is_zero() {
            // п. 192.1 абз. 2, пп. 14.1.191, п. 185.1 «а» ПКУ: the liability of the buyer's supply
            // on 641 by the document of its first event (`engine::vat::liability`)
            set.entry(with_cur(
                engine::vat::liability::direct(
                    GlEntry::between(payable.clone(), acc.vat_liability.clone(), supply_vat)
                        .dr_subs(parties)
                        .cr_subs(parties)
                        .content(format!(
                            "ПДВ: повернення товарів за ПН постачальника, складеною понад 1095 днів тому, — постачання покупця (п. 192.1 абз. 2, пп. 14.1.191 ПКУ), {}",
                            doc.number
                        )),
                    supply.tax.as_deref(),
                ),
                true,
                cur_part(l, supply_vat),
            ));
        }
        vat_total += l.uah.vat;
    }
    let reversed = reversed(receipt_rate, &lines);
    let excess = return_excess_in(balance, valued(total_cur, total_uah))?;
    if excess.uah().is_positive() {
        set.entry(with_cur(
            GlEntry::between(
                Account::parse(acc.advances_issued(), &chart)?,
                payable.clone(),
                excess.uah(),
            )
            .dr_subs(parties)
            .cr_subs(parties)
            .content(format!(
                "Переплата постачальнику після повернення віднесена на аванси, {}",
                doc.number
            )),
            false,
            excess.cur(),
        ));
    }
    // The part of the debt reduction that arises only from the rate is an exchange difference
    // (НП(С)БО 21 п. 4, 8: 714 / 945), not a difference of the return. The movement declares that
    // the return settles the debt at its hryvnias, and the calculator `fx_settlement` books the
    // difference against the book value of the settled part.
    set.movement(settles_at_rate(
        &deal,
        SettlementMove::of(&deal, Side::Supplier)
            .sign(-1)
            .valued(valued(total_cur, reversed))
            // The return lowers the VAT of the purchase first event by this amount; the buyer's own
            // supply is not a correction of it (its event is `OUT`).
            .vat(vat_total - supply.vat())
            .movement(),
    ));
    if vat_events {
        events.emit_with(
            &vat_rates,
            &mut set,
            &deal,
            "IN",
            "RETURN",
            SUPPLIER_RETURN,
            crate::documents::customer_return::credit_attrs(
                crate::documents::customer_return::credit_as_advance(doc)?,
            ),
        )?;
        if supply.any() {
            // The first event of the buyer's supply: the tax invoice on the supplier under the
            // purchase contract (п. 187.1, 201.10 ПКУ), the generator of the VAT module.
            supply_events.emit_with(
                &vat_rates,
                &mut set,
                &deal,
                "OUT",
                "SHIPMENT",
                SUPPLIER_RETURN,
                // The VAT module's `invoices::buyer_supply` reads it.
                engine::vat::attrs::VatEventAttrs {
                    buyer_supply: Some(true),
                    ..Default::default()
                },
            )?;
            // п. 188.1 абз. 2 ПКУ: the base of the supply may not be below the purchase price, so
            // the excess brings liabilities and a tax invoice of type 15.
            engine::vat::min_base::book(
                ctx.reads(),
                &mut set,
                &supply.min_base,
                engine::typed::Ref::new(deal.counterparty),
                engine::typed::Ref::new(deal.contract),
                1,
                doc,
                None,
            )?;
        }
    }
    Ok(set)
}

/// The currency VAT amount of a row, in the same share that `part` is of its hryvnia VAT.
fn cur_part(l: &Line, part: Amount) -> CurAmount {
    if part == l.uah.vat || l.uah.vat.is_zero() {
        return CurAmount::new(
            if part == l.uah.vat {
                l.cur.vat
            } else {
                Amount::ZERO
            },
            l.currency,
        );
    }
    CurAmount::new(
        Amount::new(l.cur.vat.decimal() * part.decimal() / l.uah.vat.decimal()),
        l.currency,
    )
}

/// The part of a return to the supplier that is the buyer's own supply, not a correction of the tax
/// credit (a provisional decision). It covers the goods of the supplier's tax invoices whose
/// adjustment can no longer be registered, «Розрахунок коригування … не може бути зареєстрований …
/// пізніше 1095 календарних днів з дати складання податкової накладної» (п. 192.1 абз. 2 ПКУ),
/// under the option of the VAT module `vat.returnPastAdjustmentTerm` = `SUPPLY` (the port
/// `engine::ports::PurchaseTaxInvoices::buyer_supply`; the position of the ДПС, ЗІР 101.15 № 44888,
/// an auxiliary source). Holds by row the base and the VAT of the supply, and the liabilities of
/// the minimum base (п. 188.1 абз. 2 ПКУ) when the return price is below the purchase price of the
/// receipt.
#[derive(Debug, Default)]
struct BuyerSupply {
    /// `(base, VAT)` of the supply by row, hryvnias.
    rows: Vec<(Amount, Amount)>,
    /// The liabilities on the excess of the purchase price by rate.
    min_base: engine::vat::min_base::ByRate,
    /// The subconto «ПДВ» of 641.
    tax: Option<String>,
}

impl BuyerSupply {
    fn of(
        ctx: &PostingCtx<'_>,
        doc: &Document,
        party: (Id, Id),
        lines: &[Line],
        receipt: Option<Id>,
        currency: Currency,
    ) -> Result<BuyerSupply> {
        let Some(port) = ctx.port::<dyn engine::ports::PurchaseTaxInvoices>() else {
            return Ok(BuyerSupply::default());
        };
        let vat: Amount = lines.iter().map(|l| l.uah.vat).sum();
        let gross: Amount = lines.iter().map(|l| l.uah.base).sum::<Amount>() + vat;
        let Some((supply_gross, supply_vat)) =
            port.buyer_supply(ctx.reads(), doc, party, gross, vat)?
        else {
            return Ok(BuyerSupply::default());
        };
        let share = |total: Amount, weights: Vec<Amount>| -> Result<Vec<Amount>> {
            if total.is_zero() || weights.iter().all(|w| w.is_zero()) {
                return Ok(vec![Amount::ZERO; lines.len()]);
            }
            let by: Vec<_> = weights.iter().map(|w| w.decimal()).collect();
            Ok(Amount::allocate(total, &by)?)
        };
        let vats = share(supply_vat, lines.iter().map(|l| l.uah.vat).collect())?;
        let bases = share(
            supply_gross - supply_vat,
            lines.iter().map(|l| l.uah.base).collect(),
        )?;
        let rows: Vec<(Amount, Amount)> = bases.into_iter().zip(vats).collect();
        let mut min_base = engine::vat::min_base::ByRate::new();
        if let Some(r) = receipt {
            let prices = purchase_prices(ctx, &r, currency)?;
            let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
            for (l, (base, _)) in lines.iter().zip(&rows) {
                let (Some((net, qty)), false) = (prices.get(&l.item), base.is_zero()) else {
                    continue;
                };
                // The purchase price of the row's units is the receipt's net × the returned
                // quantity / its quantity; the supply takes the same share of it as it takes of the
                // row's base.
                let whole = Amount::new(net.decimal() * l.qty.decimal() / qty.decimal());
                let bought = if *base == l.uah.base || l.uah.base.is_zero() {
                    whole
                } else {
                    Amount::new(whole.decimal() * base.decimal() / l.uah.base.decimal())
                };
                // A row without a rate of the law bears no liabilities on the difference.
                let Some(rate) = engine::vat::VatRate::parse(&l.rate) else {
                    continue;
                };
                let line = engine::vat::min_base::MinBaseLine {
                    net: *base,
                    rate,
                    exempt: String::new(),
                };
                if let Some((b, v)) =
                    engine::vat::min_base::line_liability(&vat_rates, &line, bought)
                {
                    engine::vat::min_base::add(&mut min_base, rate, b, v);
                }
            }
        }
        Ok(BuyerSupply {
            rows,
            min_base,
            tax: engine::vat::liability::vat_tax_id(ctx.reads())?,
        })
    }

    /// The VAT of the supply, hryvnias.
    fn vat(&self) -> Amount {
        self.rows.iter().map(|(_, v)| *v).sum()
    }

    fn any(&self) -> bool {
        self.rows.iter().any(|(b, v)| !b.is_zero() || !v.is_zero())
    }

    /// `(base, VAT)` of the supply of row `i`: zero without a supply (the rows are empty then,
    /// the whole return corrects the credit).
    fn line(&self, i: usize) -> (Amount, Amount) {
        match self.rows.get(i) {
            Some(row) => *row,
            None => (Amount::ZERO, Amount::ZERO),
        }
    }
}

/// The purchase amount without VAT, in hryvnias, and the quantity of the items of a hryvnia receipt
/// (the first row of an item): the price that the minimum base of the buyer's supply is compared
/// with (п. 188.1 абз. 2 ПКУ: «ціни придбання»; the batch of the receipt is what goes back). A
/// receipt in a foreign currency gives none (unverified: the purchase price at the rate of the
/// receipt).
fn purchase_prices(
    ctx: &PostingCtx<'_>,
    receipt: &Id,
    currency: Currency,
) -> Result<std::collections::BTreeMap<Id, (Amount, Qty)>> {
    use crate::documents::purchase_receipt::model::PurchaseReceipt;
    let mut out = std::collections::BTreeMap::new();
    if !currency.is_uah() {
        return Ok(out);
    }
    let Some(d) = ctx.document_opt(receipt)? else {
        return Ok(out);
    };
    if d.doc_type != crate::documents::codes::PURCHASE_RECEIPT {
        return Ok(out);
    }
    let mode = doc_vat_mode(ctx, &d)?;
    let vat_rates = engine::vat::VatRates::on(ctx, d.date)?;
    let typed = doc_in::<PurchaseReceipt>(d, &Currencies::of(ctx))?;
    // The VAT of a rate is that of the goods and the services of the receipt together.
    let (goods, _) = read_doc_lines(
        &vat_rates,
        &typed.tables.goods,
        &typed.tables.services,
        mode,
        currency,
    );
    for l in goods {
        if l.qty.is_zero() {
            continue;
        }
        out.entry(l.item).or_insert((l.cur.net(), l.qty));
    }
    Ok(out)
}

/// The rate at which the goods of the receipt `receipt` came in, as its hryvnias and currency
/// amount in `settlements` (with an advance offset, the advance's rate for the part it covers, as
/// the receipt valued them). `None` if the receipt has no currency amount.
fn receipt_rate(ctx: &dyn engine::BoundedReads, receipt: &Id) -> Result<Option<(Amount, Amount)>> {
    let (mut uah, mut cur) = (Amount::ZERO, Amount::ZERO);
    for m in ctx.recorder_movements(receipt)? {
        if m.register == "settlements" && m.sign > 0 && m.source == "primary" {
            uah += m
                .row
                .amount(engine::settlements::SettlementRecord::F.amount.name())?;
            cur += m
                .row
                .amount(engine::settlements::SettlementRecord::F.cur_amount.name())?;
        }
    }
    Ok((uah.is_positive() && cur.is_positive()).then_some((uah, cur)))
}
