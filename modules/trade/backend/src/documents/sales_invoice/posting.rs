//! Posting of a sale: the advance offset, the revenue and VAT liabilities by item kind, the costing
//! requests of the goods, `settlements`, `vat_events` and the services of the minimum base (see the
//! type's documentation).

use engine::prelude::*;
use engine::typed::{Account, Currencies, Ref, TypedRow, doc_in};
use kernel::CurAmount;

use super::model::{SalesInvoice, SalesInvoiceHeader, SalesInvoiceTables};
use crate::documents::codes::SALES_INVOICE;
use crate::documents::common::{
    BuyerAdvance, Deal, DocumentValuation, GOODS, Line, Priced, SERVICES, SettlementMove, Side,
    UahFigures, VatEvents, assign_uah, close_buyer_advance, deal_balance, doc_vat_mode,
    document_valuation, load_deal, priced_lines, with_cur,
};
use crate::model::items::Resolver;
use crate::registers::trade_services::service_sale;
use engine::fx::deal_rate_on;

/// The lines of a sale priced in its contract's currency and in hryvnias. Posting books this
/// valuation and the form shows the same one (`common::put_uah_vat`), computed over the bounded
/// reads.
pub(crate) struct Valuation {
    deal: Deal,
    vat_rates: engine::vat::VatRates,
    typed: engine::typed::Doc<SalesInvoice>,
    goods: Vec<Line>,
    services: Vec<Line>,
    total_cur: CurAmount,
    v: DocumentValuation,
}

pub(crate) fn valuation(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Valuation> {
    let deal = load_deal(ctx, doc, Side::Customer, "counterparty", "contract")?;
    let mode = doc_vat_mode(ctx, doc)?;
    let rate = deal_rate_on(ctx, doc.date, &deal)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let typed = doc_in::<SalesInvoice>(doc.clone(), &Currencies::of(ctx))?;
    // Rows are read only with their contract prices; a service at 0,00 only with the mark
    // «Безоплатно» (пп. «б» пп. 14.1.13, пп. 14.1.203 ПКУ).
    let t = SalesInvoiceTables::F;
    let (mut goods, mut services) = priced_lines(
        &vat_rates,
        Priced::of(t.goods, &typed.tables.goods, mode)?,
        Priced::of_but(t.services, &typed.tables.services, mode, |r| {
            r.free_of_charge
        })?
        .rows(),
        mode,
        rate.currency(),
    );
    let total_cur = CurAmount::sum(
        rate.currency(),
        goods.iter().chain(&services).map(Line::cur_total),
    )?;
    let balance = deal_balance(ctx, doc, &deal, Side::Customer)?;
    // The part an advance received covers at its hryvnias, the rest at the rate.
    let v = document_valuation(balance, total_cur, &rate)?;
    {
        let mut all: Vec<&mut Line> = goods.iter_mut().chain(services.iter_mut()).collect();
        assign_uah(&vat_rates, &mut all, &v, mode)?;
    }
    Ok(Valuation {
        deal,
        vat_rates,
        typed,
        goods,
        services,
        total_cur,
        v,
    })
}

/// The shipment events of the lines, by rate. Goods sold where they lie outside the customs
/// territory (a goods row «Не є об'єктом оподаткування», пп. «а» п. 185.1, пп. «а» п. 186.1 ПКУ)
/// are not shown in the VAT return: they have no `NOT_OBJECT` event of line 5, Д4 and the share of
/// ст. 199 (Порядок № 21 розд. V п. 3 пп. 6 does not name them; ЗІР 101.24 № 42881, № 43591).
/// Services abroad stay.
fn supply_events(goods: &[Line], services: &[Line]) -> VatEvents {
    let mut events = VatEvents::default();
    for l in goods
        .iter()
        .filter(|l| l.rate != engine::vat::VAT_NOT_OBJECT)
    {
        events.add(&l.rate, l.uah.base, l.uah.vat);
    }
    for l in services {
        events.add(&l.rate, l.uah.base, l.uah.vat);
    }
    events
}

/// The hryvnias of the sale its posting books ([`post`]: the debt of `settlements`, the events of
/// a VAT payer), for its form.
pub(crate) fn uah_figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<UahFigures> {
    let val = valuation(ctx, doc)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    Ok(UahFigures {
        debt: (!val.total_cur.is_zero()).then_some(val.v.total_uah),
        events: payer.then(|| supply_events(&val.goods, &val.services)),
    })
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let Valuation {
        deal,
        vat_rates,
        typed,
        goods,
        services,
        total_cur,
        v,
    } = valuation(ctx, doc)?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;
    let (offset, total_uah) = (v.offset, v.total_uah);

    let receivable = Account::parse(acc.customer_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let mut set = MovementSet::new();
    let events = supply_events(&goods, &services);
    let mut vat_total = Amount::ZERO;
    // The VAT of the advance this sale offsets is closed against the revenue (Дт 70х Кт 643), the
    // rest of the VAT is the liability of the shipment (Дт 70х Кт 641).
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    // Collects the VAT of the rows with their base in UAH, the amounts of the VAT events.
    let line_vats: Vec<(&str, Amount, Amount)> = goods
        .iter()
        .chain(&services)
        .map(|l| (l.rate.as_str(), l.uah.gross(), l.uah.vat))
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
    for (lines, what, table) in [
        (&goods, GOODS_WHAT, GOODS),
        (&services, "Реалізація послуг", SERVICES),
    ] {
        for l in lines {
            // The row's analytics block overrides the header's and goes to the row's revenue and
            // liability; a split service row goes by its parts.
            let line = engine::analytics::LineRef::new(table, l.index);
            // saturate: a line past those the advances covered has no covered VAT
            let covered_vat = covered.next().unwrap_or_default();
            let accounts = res.accounts(ctx, &l.item)?;
            let subs = res.subs(l.item);
            // Revenue by the kind of the item (Інструкція 291: 701 products, 702 goods,
            // 703 services, 712 other current assets).
            let revenue = Account::parse(&accounts.revenue, &chart)?;
            set.entry(with_cur(
                GlEntry::between(receivable.clone(), revenue.clone(), l.uah.total)
                    .dr_subs(parties)
                    .cr_by_kind(&chart, &subs)
                    .from_line(line)
                    .content(format!("{what}, {}", doc.number)),
                true,
                l.cur_total(),
            ));
            for e in engine::vat::liability::supply(
                GlEntry::between(revenue, acc.vat_liability.clone(), l.uah.vat)
                    .dr_by_kind(&chart, &subs)
                    .from_line(line)
                    .cr_subs(&advance)
                    .content(format!("Податкові зобов'язання з ПДВ, {}", doc.number)),
                covered_vat,
                tax.as_deref(),
            ) {
                set.entry(e);
            }
            vat_total += l.uah.vat;
        }
    }
    if let Some(e) = engine::settlements::offset_advance_valued(
        Side::Customer,
        &acc.settlements,
        &deal,
        offset,
        format!("Залік авансу покупця, {}", doc.number),
    ) {
        set.entry(e);
    }
    if !goods.is_empty() {
        let warehouse = doc.header.read_req(SalesInvoiceHeader::F.warehouse)?.id();
        let untaxed = engine::vat::compensated::UntaxedSupply::new(ctx)?;
        // The goods bought with the input VAT compensated at the purchase (п. 198.5 ПКУ, read only
        // when a row is sold untaxed) and what the rows of this sale took of them.
        let mut compensated =
            engine::vat::compensated::DocParts::new(doc, goods.iter().map(|l| l.item));
        for (l, row) in goods.iter().zip(&typed.tables.goods) {
            let accounts = res.accounts(ctx, &l.item)?;
            let stock = match &accounts.stock {
                Some(code) => Account::parse(code, &chart)?,
                None => acc.goods_stock.clone(),
            };
            // Cost of sales by kind: 902 goods, 901 products, 943 materials (Інструкція 291).
            let mut request = CostingRequest::of_stock(
                Ref::new(warehouse),
                Ref::new(l.item),
                l.qty,
                Account::parse(&accounts.cost, &chart)?,
            )
            .dr_by_kind(&chart, res.subs(l.item))
            .from_line(engine::analytics::LineRef::new(GOODS, l.index))
            .cr(stock)
            .content(format!("Собівартість реалізованих товарів, {}", doc.number))
            .line(l.line_no());
            if payer {
                // Passes `trade.min_base` the data of the minimum-base check (п. 188.1 ПКУ): the
                // row's VAT base in UAH.
                let rate = engine::vat::VatRate::parse(&l.rate);
                // A line without a statutory rate has no base to compare.
                if let Some(rate) = rate {
                    request = request.with(&engine::vat::min_base::attrs(
                        l.uah.base,
                        rate,
                        // saturate: a row without an exemption code is not exempt from the minimum base (п. 188.1 ПКУ)
                        row.min_base_exempt.as_deref().unwrap_or_default(),
                    ));
                }
                // п. 198.5 ПКУ: goods sold exempt («б») or where they are not an object of VAT
                // («а») bring compensating liabilities on the cost written off (п. 189.1 ПКУ), at
                // the rate on the item card (an item exempt by its card was bought without a
                // credit: no liabilities), booked Dt 949 Ct 641 by the core's conditional supply.
                if let Some(mark) = untaxed.mark(
                    ctx,
                    doc.date,
                    rate,
                    Some(engine::typed::Ref::new(deal.contract)),
                    engine::typed::Ref::new(l.item),
                    engine::typed::Ref::new(l.item),
                )? {
                    request = request.with(&compensated.mark_at(
                        ctx,
                        Some(engine::typed::Ref::new(warehouse)),
                        engine::typed::Ref::new(l.item),
                        l.qty,
                        mark,
                    )?);
                }
            }
            set.cost(request);
        }
    }
    if !total_uah.is_zero() || !total_cur.is_zero() {
        set.movement(
            SettlementMove::of(&deal, Side::Customer)
                .sign(1)
                .valued(v.valued())
                .vat(vat_total)
                .movement(),
        );
    }
    if payer {
        events.emit(
            &vat_rates,
            &mut set,
            &deal,
            "OUT",
            "SHIPMENT",
            SALES_INVOICE,
        )?;
        // п. 188.1 ПКУ: the base of a service is not lower than its purchase price; the
        // calculator `trade.min_base` compares the lines with the purchases of the service
        for (l, row) in services.iter().zip(&typed.tables.services) {
            // The liabilities of a free service that promotes sales go to 93.
            let purpose = match (row.free_of_charge, row.free_purpose) {
                (true, Some(p)) => Some(p),
                (false, _) => None,
                // The invariants refuse a free service without its purpose.
                (true, None) => {
                    let err = SalesInvoiceTables::F.services.row_error(
                        l.index,
                        crate::documents::model::SaleServiceRow::F.free_purpose,
                        "оберіть призначення безоплатної послуги",
                    );
                    return Err(Error::field(err.field, err.message));
                }
            };
            set.movement(service_sale(
                Ref::new(l.item),
                l.qty,
                l.uah.base,
                engine::vat::VatRate::parse(&l.rate),
                // saturate: a row without an exemption code is not exempt from the minimum base (п. 188.1 ПКУ)
                row.min_base_exempt.as_deref().unwrap_or_default(),
                purpose,
            ));
        }
    }
    Ok(set)
}

/// The entry text for the revenue of the goods rows (and the marker of the table in the loop).
const GOODS_WHAT: &str = "Реалізація товарів";
