//! Posting of «Додаткові витрати на придбання» (see the documentation of the type). Per row: Дт
//! <the stock account of the item> [item, warehouse] Кт 631 (the supplier of the service) or Кт 377
//! (the customs) for the share of the costs, which also goes into the amount of the batch of its
//! receipt (`stock`). The VAT of the services: Дт 644 Кт 631, with the settlements with the
//! supplier and the supply event of the tax credit (the first event of the supplier's tax invoice,
//! п. 198.2 ПКУ). The VAT on import of a correction sheet of a declaration: Дт 641 Кт 377 and its
//! row of `trade.customs_vat` (rows 11 of the VAT return, п. 187.8, 201.12 ПКУ). For the share of
//! the goods of a batch already gone or moved, the core calculator «Частка ТЗВ вибулих запасів»
//! writes rows ([`batch_cost_rows`], [`engine::stock::batch_split`]).

use engine::prelude::*;
use engine::stock::StockMove;
use engine::stock::batch_split::{self, BatchCostLine};
use engine::typed::{Account, Currencies, Kind, Ref, RegisterRecord, TypedRow, doc_in};
use kernel::CurAmount;

use super::model::{AdditionalCosts, AdditionalCostsTables, CostKind};
use super::{R, vat_is_credit, writes_events};
use crate::documents::codes::ADDITIONAL_COSTS;
use crate::documents::common::{SettlementMove, Side, VatEvents, line_no, load_deal, valued};
use crate::documents::customs_declaration::DEFAULT_CUSTOMS_ACCOUNT;
use crate::model::items::Resolver;
use crate::registers::customs_vat::CustomsVatMove;
use engine::kinds::Tax;

/// Code of the VAT in the `tax` catalog (subconto of 641).
const VAT_TAX: &str = "vat";

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let typed = doc_in::<AdditionalCosts>(doc.clone(), &Currencies::of(ctx))?;
    let h = &typed.header;
    let deal = load_deal(ctx, doc, Side::Supplier, "counterparty", "contract")?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let parties = [deal.counterparty, deal.contract];
    let credit = vat_is_credit(ctx, doc, h.kind)?;
    let chart = ctx.chart()?;
    let payable = match h.kind {
        CostKind::Services => {
            Account::parse(acc.supplier_account(deal.foreign_accounts()), &chart)?
        }
        CostKind::Customs => Account::parse(DEFAULT_CUSTOMS_ACCOUNT, &chart)?,
    };
    let what = match h.kind {
        CostKind::Services => "Додаткові витрати на придбання (ТЗВ)",
        CostKind::Customs => "Доплата ввізного мита за аркушем коригування МД",
    };
    let mut set = MovementSet::new();
    let lines = cost_lines(ctx, doc)?;
    for (i, line) in &lines {
        let e = GlEntry::between(
            Account::parse(&line.stock, &chart)?,
            payable.clone(),
            line.amount,
        )
        .cr_subs(parties)
        .content(format!("{what}, {}", doc.number));
        let mut e = e;
        e.dr_sub = line.subs.clone();
        set.entry(e);
        set.movement(
            StockMove::receipt(line.warehouse, line.item)
                .batch(line.batch)
                .amount(line.amount)
                .movement()
                .line(line_no(*i)),
        );
    }
    let vat = h.vat;
    match h.kind {
        CostKind::Services => {
            if credit && !vat.is_zero() {
                set.entry(
                    GlEntry::between(acc.vat_credit.clone(), payable.clone(), vat)
                        .dr_subs(parties)
                        .cr_subs(parties)
                        .content(format!("Податковий кредит з ПДВ, {}", doc.number)),
                );
            }
            let events = writes_events(ctx, doc)?;
            let total = h.amount + vat;
            if !total.is_zero() {
                set.movement(
                    SettlementMove::of(&deal, Side::Supplier)
                        .sign(1)
                        .valued(valued(CurAmount::uah(total), total))
                        .vat(if events { vat } else { Amount::ZERO })
                        .movement(),
                );
            }
            if events && let Some(rate) = h.vat_rate {
                let mut ev = VatEvents::default();
                ev.add(rate.code(), h.amount, vat);
                ev.emit(
                    &engine::vat::VatRates::on(ctx, doc.date)?,
                    &mut set,
                    &deal,
                    "IN",
                    "SHIPMENT",
                    ADDITIONAL_COSTS,
                )?;
            }
        }
        CostKind::Customs => {
            if credit
                && !vat.is_zero()
                && let Some(rate) = h.vat_rate
            {
                // The checks of the commit require both for a correction sheet of a declaration
                // with VAT.
                let number = h
                    .declaration_number
                    .as_deref()
                    .map(str::trim)
                    .ok_or_else(|| {
                        Error::field(
                            "declarationNumber",
                            "Вкажіть номер митної декларації, до якої складено аркуш коригування",
                        )
                    })?
                    .to_string();
                let vat_tax = ctx.require_catalog_by_code(Tax::CODE, VAT_TAX)?;
                set.entry(
                    GlEntry::between(engine::acc::TAXES.account(), payable.clone(), vat)
                        .dr_subs([vat_tax.id])
                        .cr_subs(parties)
                        .content(format!("ПДВ при ввезенні товарів (доплата), МД {number}")),
                );
                let base = h.vat_base.ok_or_else(|| {
                    Error::field("vatBase", "Вкажіть базу ПДВ доплати за аркушем коригування")
                })?;
                set.movement(
                    CustomsVatMove {
                        customs: Ref::new(deal.counterparty),
                        declaration: number,
                        rate: rate.code().to_string(),
                        customs_value: base - h.amount,
                        duty: h.amount,
                        base,
                        vat,
                    }
                    .receipt(),
                );
            }
        }
    }
    Ok(set)
}

/// The rows of the document as amounts entered against batches ([`BatchCostLine`]), each with its
/// row index: every row's share of the costs with its receipt, item and warehouse, on the stock
/// account of the item (subconto by its kind).
pub(super) fn cost_lines(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<Vec<(usize, BatchCostLine)>> {
    let chart = ctx.chart()?;
    let policy = ctx.policy(&doc.org, doc.date)?;
    let res = Resolver::new(ctx, policy)?;
    let acc = res.trade();
    let mut out = Vec::new();
    for (i, row) in doc
        .rows(AdditionalCostsTables::F.goods.name())
        .iter()
        .enumerate()
    {
        let (Some(receipt), Some(item), Some(wh)) = (
            row.read(R.receipt)?,
            row.read(R.item)?,
            row.read(R.warehouse)?,
        ) else {
            continue;
        };
        let Some(amount) = row.read(R.cost_share)?.filter(|a| !a.is_zero()) else {
            continue;
        };
        let item = item.id();
        let stock_account = match res.accounts(ctx, &item)?.stock {
            Some(code) => Account::parse(&code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let stock = stock_account.to_string();
        let subs = engine::analytics::resolve::slots_of(
            &chart,
            &stock,
            &[("item", item), ("warehouse", wh.id())],
        );
        out.push((
            i,
            BatchCostLine {
                batch: receipt.id(),
                warehouse: wh.id(),
                item,
                stock,
                subs,
                amount,
                content: Some(doc.number.clone()),
            },
        ));
    }
    Ok(out)
}

/// The rows that the core calculator «Частка ТЗВ вибулих запасів» writes on behalf of the document
/// (`engine::stock::batch_split::BatchCosts`): the share of every row whose goods are gone or moved
/// goes where they went ([`batch_split::share_rows`]), and the batch of the row loses it. A share
/// of services bought with VAT that left through a shortage bearing VAT liabilities (a conditional
/// supply of пп. «г» п. 198.5 ПКУ) bears them too (the cost of such a delivery is in the base), on
/// the date of the document (for a carrier's act of a later month, its share in the month of the
/// act, unverified).
pub(super) fn batch_cost_rows(
    ctx: &dyn PostingReads,
    doc: &Document,
) -> Result<(Vec<GlEntry>, Vec<RegMovement>)> {
    let accounts = engine::register_side::RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let lines = cost_lines(ctx, doc)?;
    // The VAT of the services is a tax credit: their share gone by a shortage bears liabilities.
    let vat_tax = if writes_events(ctx, doc)? {
        Some(ctx.require_catalog_by_code(Tax::CODE, VAT_TAX)?.id)
    } else {
        None
    };
    let rates = engine::vat::VatRates::on(ctx, doc.date)?;
    let chart = ctx.chart()?;
    let (mut entries, mut movements) = (Vec::new(), Vec::new());
    for (_, line) in &lines {
        let Some(parts) = batch_split::cost_parts(ctx, doc, &accounts, line)? else {
            continue;
        };
        if let Some(tax) = vat_tax {
            let (e, m) = shortage_liabilities(&rates, doc, &parts, tax, &chart)?;
            entries.extend(e);
            movements.extend(m);
        }
        let mut source = |net: Amount, _debit: &str| -> Result<Vec<RegMovement>> {
            let mv = if net.is_negative() {
                StockMove::issue(line.warehouse, line.item).amount(-net)
            } else {
                StockMove::receipt(line.warehouse, line.item).amount(net)
            };
            Ok(vec![mv.batch(line.batch).movement()])
        };
        let (e, m) = batch_split::share_rows(&parts, line, &mut source)?;
        entries.extend(e);
        movements.extend(m);
    }
    Ok((entries, movements))
}

/// The VAT liabilities on the shares of `parts` that left through an issue bearing them (its
/// costing request is marked as a conditional supply of п. 198.5 ПКУ, of the use kind: a shortage
/// beyond the norms): Дт <the debit of the issue or of its mark> Кт 641 at the rate of the item on
/// the share, and the event of the consolidated tax invoice.
fn shortage_liabilities(
    rates: &engine::vat::VatRates,
    doc: &Document,
    parts: &[batch_split::Lies],
    vat_tax: Id,
    chart: &engine::Chart,
) -> Result<(Vec<GlEntry>, Vec<RegMovement>)> {
    use engine::vat::conditional::{ConditionalLine, ConditionalTarget, event_of, liability};
    let (mut entries, mut movements) = (Vec::new(), Vec::new());
    for part in parts {
        let batch_split::Lies::Account {
            account,
            sub,
            amount,
            mark: Some(mark),
        } = part
        else {
            continue;
        };
        if !matches!(mark.target, ConditionalTarget::Use(_)) {
            continue;
        }
        // The share is the cost of a service bought with VAT, so no base of the row applies to it.
        let line = ConditionalLine {
            rate: mark.line.rate,
            min_base: None,
        };
        let Some((base, vat)) = liability(rates, &line, *amount) else {
            continue;
        };
        let (dr, dr_sub) = match &mark.debit {
            Some((account, subs)) => {
                let mut sub: [Option<String>; 3] = [None, None, None];
                for (slot, s) in sub.iter_mut().zip(subs) {
                    *slot = Some(s.clone());
                }
                (account.clone(), sub)
            }
            None => (account.clone(), sub.clone()),
        };
        let mut e = GlEntry::between(Account::parse(&dr, chart)?, engine::acc::TAXES.account(), vat).cr_subs([vat_tax]).content(format!(
            "ПЗ з частки доставки, придбаної з ПДВ, що припадає на нестачу (пп. «г» п. 198.5 ПКУ), {}",
            doc.number
        ));
        e.dr_sub = dr_sub;
        entries.push(e);
        movements.push(event_of(
            mark.target,
            rates,
            line.rate,
            base,
            vat,
            ADDITIONAL_COSTS,
        ));
    }
    Ok((entries, movements))
}
