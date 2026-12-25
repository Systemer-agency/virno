//! Posting of a receipt: goods to the stock account for their kind (or into a shop at sale prices),
//! services to their expense account, the tax credit, the advance offset, `settlements`,
//! `vat_events` and the services of the minimum base (see the type's documentation).

use engine::prelude::*;
use engine::stock::StockMove;
use engine::typed::{Account, Currencies, Ref, TypedRow, doc_in};
use kernel::CurAmount;

use super::model::{
    PurchaseReceipt, PurchaseReceiptHeader, PurchaseReceiptTables, ReceiptServiceRow,
};
use engine::analytics::LineRef;

/// The cost address of a service row.
const ADDRESS: &str = ReceiptServiceRow::F.expense.name();
use super::shop_receipt::{ShopReceipt, retail_receipt};
use crate::documents::codes::PURCHASE_RECEIPT;
use crate::documents::common::{
    Deal, DocumentValuation, Line, Priced, SERVICES, SettlementMove, Side, UahFigures, VatEvents,
    assign_uah, charges_recipient_vat, counterparty_vat_payer, deal_balance, doc_vat_mode,
    document_valuation, load_deal, priced_lines, with_cur,
};
use crate::model::items::Resolver;
use crate::ports::retail_pricing as retail;
use crate::registers::trade_services::service_purchase;
use engine::fx::deal_rate_on;

/// The lines of a receipt priced in its contract's currency and in hryvnias. Posting books this
/// valuation and the form shows the same one (`common::put_uah_vat`), computed over the bounded
/// reads.
pub(crate) struct Valuation {
    deal: Deal,
    vat_rates: engine::vat::VatRates,
    typed: engine::typed::Doc<PurchaseReceipt>,
    goods: Vec<Line>,
    services: Vec<Line>,
    withholding: Option<engine::movable_sale::Withholding>,
    v: DocumentValuation,
}

pub(crate) fn valuation(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Valuation> {
    let deal = load_deal(ctx, doc, Side::Supplier, "counterparty", "contract")?;
    let mode = doc_vat_mode(ctx, doc)?;
    let rate = deal_rate_on(ctx, doc.date, &deal)?;
    let vat_rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let typed = doc_in::<PurchaseReceipt>(doc.clone(), &Currencies::of(ctx))?;
    // A row is read only if it has a contract price: stock at 0,00 is against НП(С)БО 9 п. 8, 9,
    // 12, and a service at 0,00 changes nothing.
    let t = PurchaseReceiptTables::F;
    let (mut goods, mut services) = priced_lines(
        &vat_rates,
        Priced::of(t.goods, &typed.tables.goods, mode)?,
        Priced::of(t.services, &typed.tables.services, mode)?.rows(),
        mode,
        rate.currency(),
    );
    let total_cur = CurAmount::sum(
        rate.currency(),
        goods.iter().chain(&services).map(Line::cur_total),
    )?;
    // Computes the ПДФО and the military levy of a natural-person seller (п. 173.3 ПКУ) on the
    // total in hryvnias (the invariants reject a contract in a currency); the debt to the seller is
    // the total less these taxes.
    let withholding = match engine::movable_sale::withholding(
        ctx,
        &doc.org,
        doc.date,
        Some(typed.header.counterparty),
        &doc.header,
        total_cur.amount(),
    )? {
        None => None,
        Some(Err(e)) => {
            let (field, message) = e.field_message();
            return Err(Error::field(field, message));
        }
        Some(Ok(w)) => Some(w),
    };
    let withheld = match &withholding {
        Some(w) => w.pdfo + w.military_levy,
        None => Amount::ZERO,
    };
    let due_cur = CurAmount::new(total_cur.amount() - withheld, rate.currency());
    let balance = deal_balance(ctx, doc, &deal, Side::Supplier)?;
    // Values the debt: the part covered by a paid advance is at the advance's hryvnias, the rest at
    // the rate. Taxes are withheld from a natural person only under a contract in hryvnias, whose
    // rows keep their amounts.
    let v = document_valuation(balance, due_cur, &rate)?;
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
        withholding,
        v,
    })
}

/// The lines' tax credit events, by rate.
fn supply_events(goods: &[Line], services: &[Line]) -> VatEvents {
    let mut events = VatEvents::default();
    for l in goods.iter().chain(services) {
        events.add(&l.rate, l.uah.base, l.uah.vat);
    }
    events
}

/// A supplier who is not a VAT payer issues no tax invoice: no event of the tax credit
/// (п. 198.6 ПКУ).
fn books_events(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    Ok(ctx.is_vat_payer(&doc.org, doc.date)? && counterparty_vat_payer(ctx, doc)? != Some(false))
}

/// The hryvnias of the receipt its posting books ([`post`]: the debt of `settlements`, the
/// events of the tax credit), for its form.
pub(crate) fn uah_figures(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<UahFigures> {
    let val = valuation(ctx, doc)?;
    Ok(UahFigures {
        debt: (!val.v.total.is_zero()).then_some(val.v.total_uah),
        events: books_events(ctx, doc)?.then(|| supply_events(&val.goods, &val.services)),
    })
}

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let Valuation {
        deal,
        vat_rates,
        typed,
        goods,
        services,
        withholding,
        v,
    } = valuation(ctx, doc)?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;

    let payable = Account::parse(acc.supplier_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    let mut set = MovementSet::new();
    let events = supply_events(&goods, &services);
    let mut vat_total = Amount::ZERO;
    let vat_entry = |l: &Line| {
        with_cur(
            GlEntry::between(acc.vat_credit.clone(), payable.clone(), l.uah.vat)
                .dr_subs(parties)
                .cr_subs(parties)
                .content(format!("Податковий кредит з ПДВ, {}", doc.number)),
            false,
            l.cur_vat(),
        )
    };
    if !goods.is_empty() {
        let warehouse = doc.header.read_req(PurchaseReceiptHeader::F.warehouse)?;
        let store = retail::sale_store(ctx, &doc.org, &warehouse)?;
        let mut shop = match &store {
            Some(store) => ShopReceipt::new(ctx, doc, store, &payable, &parties)?,
            None => None,
        };
        for (l, row) in goods.iter().zip(&typed.tables.goods) {
            match shop.as_mut() {
                Some(shop) => retail_receipt(ctx, doc, &mut set, l, row, shop)?,
                None => {
                    let accounts = res.accounts(ctx, &l.item)?;
                    // Stock account by the item kind: 281 goods, 201 materials, 22 low-value items,
                    // 25 / 26 own products (Інструкція 291).
                    let stock = match &accounts.stock {
                        Some(code) => Account::parse(code, &chart)?,
                        None => acc.goods_stock.clone(),
                    };
                    set.entry(with_cur(
                        GlEntry::between(stock, payable.clone(), l.uah.net())
                            .dr_by_kind(&chart, [("item", l.item), ("warehouse", warehouse.id())])
                            .dr_qty(l.qty)
                            .cr_subs(parties)
                            .content(format!("Надходження товарів, {}", doc.number)),
                        false,
                        l.cur_net(),
                    ));
                    set.movement(
                        StockMove::receipt(warehouse.id(), l.item)
                            .batch(doc.id)
                            .qty(l.qty)
                            .amount(l.uah.net())
                            .movement()
                            .line(l.line_no()),
                    );
                }
            }
            set.entry(vat_entry(l));
            vat_total += l.uah.vat;
        }
    }
    // The recipient's VAT on the services of a nonresident, for a single tax payer that is not a
    // VAT payer, as set by the policy option (the position of the ДПС, п. 208.2 ПКУ): at the basic
    // rate on the volume, booked as an expense of the services (no tax credit).
    let recipient_vat = if charges_recipient_vat(ctx, doc)? {
        Some(
            ctx.require_catalog_by_code("tax", engine::vat::liability::VAT_TAX)?
                .id,
        )
    } else {
        None
    };
    for (i, (l, row)) in services.iter().zip(&typed.tables.services).enumerate() {
        // The row's cost address: its account, its values by kind (23 =
        // [item of expenses, division, product], 91 = [item, division], 92 / 93 / 94x = [item]) and
        // the organization's analytic types. The core puts each on its side of the entry.
        let line = LineRef::new(SERVICES, i);
        let Some(address) = &row.expense else {
            return Err(Error::field(
                line.path(ADDRESS),
                "Вкажіть рахунок витрат рядка послуг",
            ));
        };
        let account = Account::parse(address.account.code(), &chart)?;
        set.entry(with_cur(
            GlEntry::between(account.clone(), payable.clone(), l.uah.net())
                .dr_analytics(&chart, &address.analytics)
                .from_line(line)
                .cr_subs(parties)
                .content(format!("Отримані послуги, {}", doc.number)),
            false,
            l.cur_net(),
        ));
        set.entry(vat_entry(l));
        vat_total += l.uah.vat;
        if let Some(vat_tax) = recipient_vat {
            // п. 208.2 ПКУ: «за основною ставкою або за ставкою 7 відсотків для послуг, визначених
            // абзацами четвертим - шостим підпункту "в" пункту 193.1». The service kind from its
            // card is matched against the core's norms on the date of the act.
            let kind = match ctx.catalog_item_opt(&l.item)? {
                Some(card) => card
                    .data
                    .read(engine::core_catalogs::ItemData::F.reduced_service)?,
                None => None,
            };
            let rate = engine::vat::recipient_rate(ctx, doc.date, kind)?;
            let vat = l.uah.net().mul_dec(rate.fraction());
            if !vat.is_zero() {
                set.entry(
                    GlEntry::between(account, engine::acc::TAXES.account(), vat)
                        .dr_analytics(&chart, &address.analytics)
                        .from_line(line)
                        .cr_subs([vat_tax])
                        .content(format!(
                            "ПДВ отримувача послуг нерезидента (п. 208.2 ПКУ), {}",
                            doc.number
                        )),
                );
            }
        }
        // Records the purchase price of the service for the minimum base of its resale (п. 188.1
        // ПКУ).
        if let Some(m) = service_purchase(Ref::new(l.item), l.qty, l.uah.net()) {
            set.movement(m);
        }
    }
    if let Some(w) = &withholding {
        let property = engine::movable_sale::SaleStatement::of_header(&doc.header)?
            .map(|s| s.property)
            .ok_or_else(|| Error::internal("the statement of the seller is gone"))?;
        for e in engine::movable_sale::entries(ctx, w, &payable, parties, property, &doc.number)? {
            set.entry(e);
        }
    }
    if let Some(e) = engine::settlements::offset_advance_valued(
        Side::Supplier,
        &acc.settlements,
        &deal,
        v.offset,
        format!("Залік авансу, виданого постачальнику, {}", doc.number),
    ) {
        set.entry(e);
    }
    if !v.total_uah.is_zero() || !v.total.is_zero() {
        set.movement(
            SettlementMove::of(&deal, Side::Supplier)
                .sign(1)
                .valued(v.valued())
                .vat(vat_total)
                .movement(),
        );
    }
    if books_events(ctx, doc)? {
        events.emit(
            &vat_rates,
            &mut set,
            &deal,
            "IN",
            "SHIPMENT",
            PURCHASE_RECEIPT,
        )?;
    }
    Ok(set)
}
