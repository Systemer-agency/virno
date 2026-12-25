//! Posting of a Z-report (the table of entries is in the document type's documentation): revenue by
//! forms of payment, the VAT of «Неплатник», the goods written off at the accounting sale value (or
//! by a costing request for a store at cost), the returns of the same and of earlier days, `cash`,
//! `retail.stock`, `retail.sales`, `vat_events`. A shift that crosses midnight and is split by the
//! days of its checks (the table «Розбивка за днями чеків») books each day's checks on that day
//! (ПКУ п. 187.1 «б»): at the document's moment on its date, and with the same sequence on the
//! earlier day.

use std::collections::BTreeMap;

use engine::acc::{self, Side};
use engine::cash::{CashDeskData, CashMove, HolderKind, MoneyNature};
use engine::core_catalogs::{IncomeItem, ItemData};
use engine::kinds::{CashDesk, CashFlowItem, Contract, Counterparty, ExpenseItem, Item, Warehouse};
use engine::prelude::*;
use engine::stock::register::StockRecord;
use engine::stock::{StockAccounts, StockMove};
use engine::typed::{FieldSet, Kind, Ref, RegisterRecord};
use engine::vat::Kind643;
use engine::vat::VatEvent;
use engine::vat::VatRate;
use engine::vat::attrs::VatEventAttrs;
use kernel::{Currency, Exact, Rounding};
use serde::Serialize;

use super::RETAIL_SALES_REPORT;
use super::lines::{LineKind, ZLine, compute, day_payments};
use super::meta::{Pay, ZReportHeader};
use crate::documents::common::{
    cost_into, cost_of_sales, cost_of_sales_of, rate_before, s282, s285, scope_of, store_of,
    with_qty_282,
};
use crate::domain::markup::split_markdown;
use crate::model::catalogs::{RetailStore, Store};
use crate::model::items::{CASH_ROUNDING_ITEM, CUSTOMER_RECEIPTS, WRITEDOWN_ITEM};
use crate::model::nonpayer;
use crate::model::policy::RetailPolicy;
use crate::registers::{RetailSalesRecord, stock_movement};

/// A side of an entry: a chart account ([`Side`]) or one read from data (the accounts from the
/// module's policy and the store's cash desk), with its subconto by kind.
struct Ledger {
    account: engine::typed::Account,
    subs: [Option<String>; 3],
}

impl From<Side> for Ledger {
    fn from(s: Side) -> Ledger {
        Ledger {
            account: s.account().clone(),
            subs: s.subs().clone(),
        }
    }
}

/// The entry Дт `dr` Кт `cr` of `amount`.
fn entry(dr: impl Into<Ledger>, cr: impl Into<Ledger>, amount: Amount) -> GlEntry {
    let (dr, cr) = (dr.into(), cr.into());
    let mut e = GlEntry::between(dr.account, cr.account, amount);
    e.dr_sub = dr.subs;
    e.cr_sub = cr.subs;
    e
}

/// The other side of the rounding of the cash in the checks (Постанова НБУ № 25 п. 4, 4-1): 719 —
/// received more (paid out less) than due, 949 — less (more). The sub-accounts are the choice of
/// the program: the Instruction № 291 names none for it.
struct CashRounding<'a, 'c> {
    ctx: &'a PostingCtx<'c>,
}

impl CashRounding<'_, '_> {
    fn gain(&self) -> Result<Side> {
        let item = self
            .ctx
            .require_catalog_by_code(IncomeItem::CODE, CASH_ROUNDING_ITEM)?;
        Ok(acc::OTHER_OPERATING_INCOME_ITEMS.with(Some(Ref::<IncomeItem>::new(item.id))))
    }

    fn loss(&self) -> Result<Side> {
        let item = self
            .ctx
            .require_catalog_by_code(ExpenseItem::CODE, CASH_ROUNDING_ITEM)?;
        Ok(acc::OTHER_OPERATING_EXPENSE_ITEMS.with(Some(Ref::<ExpenseItem>::new(item.id))))
    }
}

/// The attributes of a VAT event of a Z-report (read by the daily tax invoices of the VAT
/// module): the rate, the document, the store, the day of the sale.
fn event_attrs(rate: VatRate, store: Ref<RetailStore>, sale_date: Date) -> VatEventAttrs {
    VatEventAttrs {
        vat_rate: Some(rate),
        doc_type: Some(RETAIL_SALES_REPORT.to_string()),
        store: Some(store.id()),
        sale_date: Some(sale_date),
        ..VatEventAttrs::default()
    }
}

/// The attributes of a `retail.sales` movement of a return: the day of the sale.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ReturnAttrs {
    sale_date: Date,
}

/// The JSON of attributes (a structure of this module: it always serializes).
fn attrs_of(a: &impl Serialize) -> Value {
    // saturate: a structure of this module always serializes (the doc above)
    serde_json::to_value(a).unwrap_or(Value::Null)
}

/// The VAT and amount of each check day's lines (sales less returns): the VAT contained in the
/// money of that day's checks, shared out among the forms of payment.
fn day_vat(lines: &[ZLine]) -> BTreeMap<Date, (Amount, Amount)> {
    let mut out: BTreeMap<Date, (Amount, Amount)> = BTreeMap::new();
    for l in lines {
        let e = out.entry(l.day).or_default();
        let amount = l.amount.amount();
        match l.kind {
            LineKind::Sale => {
                e.0 += l.vat;
                e.1 += amount;
            }
            LineKind::SameDayReturn | LineKind::EarlierReturn => {
                e.0 -= l.vat;
                e.1 -= amount;
            }
        }
    }
    out
}

/// The moment at which a Z-report books for the checks of `day` (a shift that crosses midnight is
/// booked by the days of its checks, ПКУ п. 187.1 «б»): the document's moment on its own date, and
/// the same sequence on an earlier day.
fn day_moment(doc: &Document, day: Date) -> Option<Moment> {
    (day != doc.date).then(|| Moment::new(day, doc.seq))
}

/// The movements of a Z-report.
pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let h = ZReportHeader::read(&doc.header)?;
    let store = store_of(ctx, doc, h.store.store)?;
    let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
    let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
    let tax = engine::vat::liability::vat_tax_id(ctx)?;
    let desk = store.cash_desk.ok_or_else(|| {
        Error::field(
            crate::documents::common::store_field_name(),
            format!("У магазині «{}» не вказано касу", store.name),
        )
    })?;
    let desk_item = ctx.catalog_item_of(CashDesk::CODE, &desk.id())?;
    let desk_gl = desk_item
        .data_draft::<CashDeskData>()
        .strict()?
        .account
        .map(|a| a.code().to_string())
        .filter(|a| !a.trim().is_empty())
        .unwrap_or_else(|| acc::CASH_UAH.code().into());
    let chart = ctx.chart()?;
    let receipts = ctx.require_catalog_by_code(CashFlowItem::CODE, CUSTOMER_RECEIPTS)?;
    let pay_account = |p: Pay| -> &str {
        match p {
            Pay::Cash => desk_gl.as_str(),
            Pay::Card => policy.card_transit_account(),
            Pay::Other => policy.other_payment_account(),
        }
    };
    // The accounts of money are data (the cash desk, the policy): the subconto by kind.
    let money = |account: &str| -> Result<Ledger> {
        Ok(Ledger {
            account: engine::typed::Account::parse(account, &chart)?,
            subs: engine::analytics::resolve::slots_of(
                &chart,
                account,
                &[
                    (CashDesk::CODE, desk.to_string()),
                    (CashFlowItem::CODE, receipts.id.to_string()),
                ],
            ),
        })
    };
    let nonpayer = nonpayer::nonpayer_id(ctx)?.ok_or_else(|| {
        Error::business("Не знайдено контрагента «Неплатник»: перезапустіть програму, щоб створити довідкові дані модуля «Роздрібна торгівля»")
    })?;
    let contract = match h.contract {
        Some(c) => Some(c.id()),
        None => nonpayer::retail_contract(ctx, &doc.org)?,
    };
    // 643 of «Неплатник» and «Роздрібна торгівля» (the consolidated tax invoices). The VAT of a
    // return of goods sold earlier waits for its adjustment, «зменшення, що чекає реєстрації РК»
    // (рядок 10 of the VAT return, including the write-off past the term). The sale goes to 641
    // (`liability::direct`).
    let pending = engine::vat::balance_kind::kind_ref(ctx, Kind643::PendingAdjustment)?;
    let undefined = engine::vat::balance_kind::tax_invoice_scheme_kind(ctx)?;
    let vat_side = |kind| {
        acc::TAX_LIABILITIES.with((
            Some(Ref::<Counterparty>::new(nonpayer)),
            contract.map(Ref::<Contract>::new),
            kind,
        ))
    };
    let rounding = CashRounding { ctx };
    let lines = compute(ctx, doc, Some(&store), payer)?;
    let z = format!(
        "Z-звіт № {} ПРРО {}",
        h.z_fiscal_number, h.prro_fiscal_number
    );
    let mut set = MovementSet::new();
    let mut movements: Vec<RegMovement> = Vec::new();
    // (the day of the checks, the item, the rate of the sale) → the quantity written off at cost
    let mut costing: BTreeMap<(Date, Ref<Item>, VatRate), Qty> = BTreeMap::new();
    // (item, qty, the sale day, the day of the return's checks)
    let mut cost_returns: Vec<(Ref<Item>, Qty, Date, Date)> = Vec::new();
    for l in &lines {
        // Books what this line posts on the day of its checks.
        let (gl_from, mv_from) = (set.gl.len(), movements.len());
        let revenue_code = if l.service {
            policy.services_revenue_account()
        } else if l.own_product {
            acc::REVENUE_FINISHED_GOODS.code()
        } else {
            policy.revenue_account()
        };
        let revenue = || -> Result<Ledger> {
            Ok(Ledger {
                account: engine::typed::Account::parse(revenue_code, &chart)?,
                subs: engine::analytics::resolve::slots_of(
                    &chart,
                    revenue_code,
                    &[(
                        Item::CODE,
                        // saturate: a row without an item (a service by name) has no item subconto
                        l.item.map(|i| i.to_string()).unwrap_or_default(),
                    )],
                ),
            })
        };
        let sign: i8 = if l.kind == LineKind::SameDayReturn {
            -1
        } else {
            1
        };
        let signed = |a: Amount| if sign < 0 { -a } else { a };
        let amount = l.amount.amount();
        match l.kind {
            LineKind::Sale | LineKind::SameDayReturn => {
                let parts: Vec<(Pay, Amount)> = if l.kind == LineKind::Sale {
                    vec![
                        (Pay::Cash, l.cash),
                        (Pay::Card, l.card),
                        (Pay::Other, l.other),
                    ]
                } else {
                    vec![(l.pay, amount - l.rounded_off)]
                };
                for (p, a) in parts {
                    set.entry(
                        entry(money(pay_account(p))?, revenue()?, signed(a)).content(
                            if l.kind == LineKind::Sale {
                                format!("Роздрібна виручка, {z}")
                            } else {
                                format!("Повернення того самого дня (сторно), {z}")
                            },
                        ),
                    );
                }
                if !l.rounded_off.is_zero() {
                    // The cash of the check was rounded down: the revenue stays whole (the rounding
                    // is no discount, Постанова НБУ № 25 п. 4, 4-1).
                    set.entry(if l.kind == LineKind::Sale {
                        entry(rounding.loss()?, revenue()?, l.rounded_off)
                            .content(format!("Заокруглення готівки в чеках, {z}"))
                    } else {
                        entry(revenue()?, rounding.gain()?, l.rounded_off)
                            .content(format!("Заокруглення готівки в чеках повернення, {z}"))
                    });
                }
                if payer {
                    let e = entry(revenue()?, vat_side(undefined), signed(l.vat))
                        .content(format!("Податкові зобов'язання з ПДВ, {z}"));
                    // A retail sale is the first event, so its liability goes to 641.
                    set.entry(engine::vat::liability::direct(e, tax.as_deref()));
                }
                if !l.service {
                    if store.at_sale_prices {
                        let item = l.item.filter(|_| store.item_accounting);
                        let qty = if store.item_accounting {
                            l.qty
                        } else {
                            Qty::ZERO
                        };
                        set.entry(with_qty_282(
                            acc::entry(
                                cost_of_sales(l.own_product, l.item),
                                s282(&store, l.item),
                                signed(l.sale),
                            )
                            .content(format!(
                                "Списання реалізованих товарів за обліковою вартістю, {z}"
                            )),
                            &store,
                            if sign < 0 { -qty } else { qty },
                            false,
                        ));
                        movements.push(stock_movement(store.warehouse, item, -sign, qty, l.sale));
                    } else if let Some(item) = l.item {
                        *costing.entry((l.day, item, l.rate)).or_default() +=
                            if sign < 0 { -l.qty } else { l.qty };
                    }
                }
            }
            LineKind::EarlierReturn => {
                set.entry(
                    entry(
                        acc::REVENUE_DEDUCTIONS.with(l.item),
                        money(pay_account(l.pay))?,
                        amount - l.rounded_off,
                    )
                    .content(format!(
                        "Повернення товару, проданого {}, {z}",
                        // saturate: a return without the sale date names none in the content
                        l.sale_date.map(kernel::format_date_ua).unwrap_or_default()
                    )),
                );
                if !l.rounded_off.is_zero() {
                    set.entry(
                        entry(
                            acc::REVENUE_DEDUCTIONS.with(l.item),
                            rounding.gain()?,
                            l.rounded_off,
                        )
                        .content(format!("Заокруглення готівки в чеках повернення, {z}")),
                    );
                }
                if payer {
                    let expired = match l.sale_date {
                        Some(d) => super::adjustment_expired(ctx, d, doc.date)?,
                        None => false,
                    };
                    let what = if expired {
                        "ПДВ повернення"
                    } else {
                        "ПДВ повернення (розрахунок коригування)"
                    };
                    set.entry(
                        acc::entry(
                            vat_side(pending),
                            acc::REVENUE_DEDUCTIONS.with(l.item),
                            l.vat,
                        )
                        .content(format!("{what}, {z}")),
                    );
                    if expired && !l.vat.is_zero() {
                        // Under ПКУ п. 192.1 абз. 2 the adjustment can no longer be registered, so
                        // the liabilities stay and the VAT of the return is an expense.
                        let item = ctx.require_catalog_by_code(
                            ExpenseItem::CODE,
                            super::EXPIRED_RETURN_VAT_ITEM,
                        )?;
                        set.entry(
                            acc::entry(
                                acc::OTHER_OPERATING_EXPENSE_ITEMS
                                    .with(Some(Ref::<ExpenseItem>::new(item.id))),
                                vat_side(pending),
                                l.vat,
                            )
                            .content(format!(
                                "ПДВ повернення без розрахунку коригування: минуло 1095 днів з ПН (п. 192.1 ПКУ), {z}"
                            )),
                        );
                    }
                }
                if !l.service {
                    if store.at_sale_prices {
                        let item = l.item.filter(|_| store.item_accounting);
                        let qty = if store.item_accounting {
                            l.qty
                        } else {
                            Qty::ZERO
                        };
                        set.entry(with_qty_282(
                            acc::entry(
                                s282(&store, l.item),
                                cost_of_sales(l.own_product, l.item),
                                l.sale,
                            )
                            .content(format!("Повернення товару в магазин, {z}")),
                            &store,
                            qty,
                            true,
                        ));
                        movements.push(stock_movement(store.warehouse, item, 1, qty, l.sale));
                        if !l.revaluation.is_zero() {
                            return_revaluation(ctx, doc, &store, &policy, l, &z, &mut set)?;
                            movements.push(crate::registers::retail_stock::revaluation(
                                stock_movement(store.warehouse, item, 1, Qty::ZERO, l.revaluation),
                            ));
                        }
                    } else if let Some(item) = l.item {
                        // saturate: a return without the sale date is costed as of its own day
                        cost_returns.push((item, l.qty, l.sale_date.unwrap_or(l.day), l.day));
                    }
                }
            }
        }
        // Writes retail_sales: sales with +, every return with −.
        let rs = RetailSalesRecord {
            warehouse: Some(store.warehouse),
            item: l.item,
            rate: Some(l.rate),
            qty: l.qty,
            gross: amount,
            vat: l.vat,
            sale: l.sale,
        }
        .movement(if l.kind == LineKind::Sale { 1 } else { -1 });
        movements.push(match l.sale_date {
            Some(d) if l.kind != LineKind::Sale => {
                rs.attrs(attrs_of(&ReturnAttrs { sale_date: d }))
            }
            _ => rs,
        });
        if let Some(m) = day_moment(doc, l.day) {
            for e in &mut set.gl[gl_from..] {
                e.moment = Some(m);
            }
            for mv in &mut movements[mv_from..] {
                mv.moment = Some(m);
            }
        }
    }
    for m in movements {
        set.movement(m);
    }

    // The costing calculator writes off the goods of a store kept at cost. A return of goods sold
    // on an earlier day reverses the cost of that day's sale (the cost the goods left with, as for
    // a customer return in mod-trade); without a sale of the item that day in this store, it takes
    // the store's average cost before the document. Under п. 198.5 «а», «б» ПКУ, goods sold at the
    // rate «Звільнено» («б») or «Не є об'єктом оподаткування» («а») start their untaxed use on the
    // sale date: compensating liabilities on the cost written off (п. 189.1 ПКУ), Dt 949 Ct 641 via
    // the core's conditional supply, by the same rule as for «Реалізація товарів»
    // (`UntaxedSupply`). Goods bought without VAT, or already compensated at purchase, charge
    // nothing (`DocParts`, FIFO: the batches written off).
    if !store.at_sale_prices {
        let untaxed = if payer {
            Some(engine::vat::compensated::UntaxedSupply::new(ctx)?)
        } else {
            None
        };
        let mut parts =
            engine::vat::compensated::DocParts::new(doc, costing.keys().map(|(_, i, _)| i.id()));
        let stock = StockAccounts::for_posting(ctx)?;
        for ((day, item, rate), qty) in &costing {
            if qty.is_positive() {
                let mut request = cost_into(
                    &stock.of(ctx, &item.id())?.into_account(),
                    cost_of_sales_of(ctx, Some(*item))?,
                    store.warehouse,
                    *item,
                    *qty,
                )
                .content(format!("Собівартість реалізованих товарів, {z}"));
                request.moment = day_moment(doc, *day);
                if let Some(untaxed) = &untaxed
                    // The use starts on the day of the checks (a shift across midnight): the
                    // exclusions of п. 198.5 ПКУ in force on that day.
                    && let Some(mark) = untaxed.mark(
                        ctx,
                        *day,
                        Some(*rate),
                        contract.map(engine::typed::Ref::new),
                        *item,
                        *item,
                    )?
                {
                    request = request.with(&parts.mark_at(
                        ctx,
                        Some(store.warehouse),
                        *item,
                        *qty,
                        mark,
                    )?);
                }
                set.cost(request);
            } else if qty.is_negative() {
                cost_returns.push((*item, -*qty, *day, *day));
            }
        }
        let sf = StockRecord::F;
        let stock = StockAccounts::for_posting(ctx)?;
        for (item, qty, day, on) in cost_returns {
            let cost = match sold_cost(ctx, doc, store.warehouse, item, day, qty)? {
                Some(cost) => cost,
                None => {
                    let b = ctx.balance_total(
                        StockRecord::CODE,
                        &DimFilter::new()
                            .dim(sf.warehouse, &store.warehouse)
                            .dim(sf.item, &item),
                    )?;
                    let (b_qty, b_amount) = (b.qty(sf.qty.name())?, b.amount(sf.amount.name())?);
                    let unit = match b_amount.unit_price(b_qty) {
                        Some(p) if b_qty.is_positive() => p,
                        _ => ctx
                            .catalog_item(&item.id())?
                            .data_draft::<ItemData>()
                            .strict()?
                            .default_price
                            // saturate: with no stock to average and no default price on the card,
                            // the return is received at zero, as the sale wrote off nothing
                            .unwrap_or_default(),
                    };
                    unit * qty
                }
            };
            let mut e = acc::entry(
                acc::GOODS_IN_WAREHOUSE.with((item, store.warehouse)),
                cost_of_sales_of(ctx, Some(item))?,
                cost,
            )
            .dr_qty(qty)
            .content(format!("Повернення товару на склад магазину, {z}"));
            // The stock account of the item, as the sale credited it (26 — an own product); the
            // stock accounts share the subconto of 281.
            e.dr = stock.of(ctx, &item.id())?.into_account();
            let mut mv = StockMove::receipt(store.warehouse, item)
                .batch(doc.id)
                .qty(qty)
                .amount(cost)
                .movement();
            if let Some(m) = day_moment(doc, on) {
                e = e.at(m);
                mv = mv.at(m);
            }
            set.entry(e);
            set.movement(mv);
        }
    }

    // Writes the cash of the store's cash desk (sales − returns in cash) by the day of the checks,
    // with the nature of the money: the cash from checks is sales money. Card sales wait on 333 and
    // are not a `cash` movement, yet the fiscal check is the source of the income on its date (ЗІР
    // 107.01.03 № 44181: the whole sale, including the acquirer's commission). The Z-report names
    // no buyer, so there is no counterparty (the first subconto of the revenue is the item). The
    // other form of payment is the payment form set on the store's card: it is not recorded
    // separately here.
    let day_totals = day_vat(&lines);
    for (day, pay) in day_payments(doc)? {
        // The cash rounded up in the checks: received over the revenue — other operating income,
        // paid out over the returns — other operating expenses.
        let (received, paid_out) = pay.rounded_up();
        let cash_side = || money(pay_account(Pay::Cash));
        for e in [
            (!received.is_zero())
                .then(|| -> Result<GlEntry> {
                    Ok(entry(cash_side()?, rounding.gain()?, received)
                        .content(format!("Заокруглення готівки в чеках, {z}")))
                })
                .transpose()?,
            (!paid_out.is_zero())
                .then(|| -> Result<GlEntry> {
                    Ok(entry(rounding.loss()?, cash_side()?, paid_out)
                        .content(format!("Заокруглення готівки в чеках повернення, {z}")))
                })
                .transpose()?,
        ]
        .into_iter()
        .flatten()
        {
            set.entry(match day_moment(doc, day) {
                Some(m) => e.at(m),
                None => e,
            });
        }
        let cash = pay.net_cash();
        let card = pay.sales_card - pay.returns_card;
        let other = pay.sales_other - pay.returns_other;
        // saturate: a day of payments without lines has no VAT
        let (vat, whole) = day_totals.get(&day).copied().unwrap_or_default();
        let vat_of = |part: Amount| -> Amount {
            (vat.exact() * part.exact())
                .checked_div((cash + card + other).exact())
                // saturate: a day without payments has no VAT to share
                .map_or(Amount::ZERO, |v| v.round(Rounding::Kopeck))
                .abs()
        };
        // The VAT of the lines is that of the payments (a check without lines has none).
        let vat_of = |part: Amount| {
            if whole.is_zero() {
                Amount::ZERO
            } else {
                vat_of(part)
            }
        };
        let sign = |a: Amount| -> i8 { if a.is_negative() { -1 } else { 1 } };
        if !cash.is_zero() {
            let mut ms = CashMove::of(
                HolderKind::Cash,
                Some(desk.into()),
                Currency::UAH,
                MoneyNature::Sale.facts().vat(vat_of(cash)),
            )
            .sign(sign(cash))
            .valued(kernel::Valued::in_uah(cash.abs()))?
            .movements();
            if let Some(m) = day_moment(doc, day) {
                ms = ms.at(m);
            }
            set.regs.extend(ms);
        }
        if !card.is_zero() {
            let mut mv = MoneyNature::CardSale
                .facts()
                .vat(vat_of(card))
                .in_transit(sign(card), card.abs());
            mv.moment = day_moment(doc, day);
            set.movement(mv);
        }
    }

    // VAT first events of «Неплатник» (п. 187.1 ПКУ): shipment and payment together.
    if payer {
        // By the day of the checks (the tax invoice of the daily totals of each day).
        let mut by_rate: BTreeMap<(Date, VatRate), (Amount, Amount)> = BTreeMap::new();
        let mut earlier: BTreeMap<(Date, VatRate, Date), (Amount, Amount)> = BTreeMap::new();
        for l in &lines {
            let amount = l.amount.amount();
            match l.kind {
                LineKind::Sale => {
                    let e = by_rate.entry((l.day, l.rate)).or_default();
                    e.0 += amount;
                    e.1 += l.vat;
                }
                LineKind::SameDayReturn => {
                    let e = by_rate.entry((l.day, l.rate)).or_default();
                    e.0 -= amount;
                    e.1 -= l.vat;
                }
                LineKind::EarlierReturn => {
                    // saturate: a return without the sale date is valued as of its own day
                    let d = l.sale_date.unwrap_or(l.day);
                    // No adjustment past the term of п. 192.1 абз. 2 ПКУ.
                    if super::adjustment_expired(ctx, d, doc.date)? {
                        continue;
                    }
                    let e = earlier.entry((l.day, l.rate, d)).or_default();
                    e.0 += amount;
                    e.1 += l.vat;
                }
            }
        }
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let event = |event: &str,
                     sign: i8,
                     rate: &str,
                     gross: Amount,
                     vat: Amount,
                     attrs: VatEventAttrs,
                     day: Date| {
            let mut mv = VatEvent::out(event)
                .sign(sign)
                .party(nonpayer, contract)
                .amounts(gross, vat)
                .rate(&rates, rate)
                .attrs(attrs)
                .movement();
            mv.moment = day_moment(doc, day);
            mv
        };
        for ((day, rate), (gross, vat)) in by_rate {
            if gross.is_zero() && vat.is_zero() {
                continue;
            }
            let sign: i8 = if gross.is_negative() { -1 } else { 1 };
            let attrs = event_attrs(rate, store.id, day);
            set.movement(event(
                "SHIPMENT",
                sign,
                rate.code(),
                gross.abs(),
                vat.abs(),
                attrs.clone(),
                day,
            ));
            set.movement(event(
                "PAYMENT",
                sign,
                rate.code(),
                gross.abs(),
                Amount::ZERO,
                attrs,
                day,
            ));
        }
        for ((day, rate, sale_date), (gross, vat)) in earlier {
            let attrs = event_attrs(rate, store.id, sale_date);
            set.movement(event(
                "RETURN",
                1,
                rate.code(),
                gross,
                vat,
                attrs.clone(),
                day,
            ));
            set.movement(event(
                "PAYMENT",
                -1,
                rate.code(),
                gross,
                Amount::ZERO,
                attrs,
                day,
            ));
        }
    }
    Ok(set)
}

/// Revalues goods that a customer returned after their price changed (the price setting applied to
/// the returned goods). A higher price posts Dt 282 Ct 285; a lower one posts Dt 285 Ct 282 within
/// the returned goods' markup at K(t), and the part below cost as Dt 946 Ct 282 (П(С)БО 9 п. 25,
/// 28).
fn return_revaluation(
    ctx: &PostingCtx<'_>,
    doc: &Document,
    store: &Store,
    policy: &RetailPolicy,
    l: &ZLine,
    z: &str,
    set: &mut MovementSet,
) -> Result<()> {
    // saturate: a return without the sale date names none in the content
    let date = l.sale_date.map(kernel::format_date_ua).unwrap_or_default();
    if l.revaluation.is_positive() {
        set.entry(
            acc::entry(
                s282(store, l.item),
                s285(store, policy, l.item),
                l.revaluation,
            )
            .content(format!(
                "Дооцінка поверненого товару, проданого {date}, до поточної ціни, {z}"
            )),
        );
        return Ok(());
    }
    let k = rate_before(ctx, doc, policy, &scope_of(store, policy, l.item))?.rate;
    // saturate: with no markup rate before the return (nothing in stock yet), there is no markup on
    // hand and the whole markdown is a writedown
    let markup_on_hand = k.map(|k| k.markup_of(l.sale)).unwrap_or_default();
    let (markdown, writedown) = split_markdown(l.sale, l.sale + l.revaluation, markup_on_hand);
    if !markdown.is_zero() {
        set.entry(
            acc::entry(s285(store, policy, l.item), s282(store, l.item), markdown).content(format!(
                "Уцінка поверненого товару, проданого {date}, до поточної ціни за рахунок торгової націнки, {z}"
            )),
        );
    }
    if !writedown.is_zero() {
        let item = ctx.require_catalog_by_code(ExpenseItem::CODE, WRITEDOWN_ITEM)?;
        set.entry(
            acc::entry(
                acc::INVENTORY_IMPAIRMENT.with(Some(Ref::<ExpenseItem>::new(item.id))),
                s282(store, l.item),
                writedown,
            )
            .content(format!(
                "Уцінка поверненого товару нижче собівартості (НП(С)БО 9 п. 25), {z}"
            )),
        );
    }
    Ok(())
}

/// The cost of `qty` of `item` sold on `day` by the Z-reports of a store kept at cost: the costing
/// write-offs of that day pro rata (П(С)БО 9 п. 16: returned goods come back at the cost they left
/// with). `None` if the item was not sold that day.
fn sold_cost(
    ctx: &dyn PostingReads,
    doc: &Document,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
    day: Date,
    qty: Qty,
) -> Result<Option<Amount>> {
    let f = StockRecord::F;
    let movements = ctx.movements(
        &MovementQuery::new(StockRecord::CODE, doc.org)
            .filter(
                DimFilter::new()
                    .dim(f.warehouse, &warehouse)
                    .dim(f.item, &item),
            )
            .after(MomentBound::start_of_day(day))
            .through(MomentBound::end_of_day(day))
            .exclude_recorder(doc.id),
    )?;
    let (mut sold_qty, mut sold_cost) = (Exact::ZERO, Exact::ZERO);
    for m in movements
        .iter()
        .filter(|m| m.sign < 0 && m.source == engine::stock::COSTING)
    {
        let z_report = ctx
            .document_opt(&m.recorder_id)?
            .is_some_and(|d| d.doc_type == RETAIL_SALES_REPORT);
        if z_report {
            sold_qty += Exact::from(m.row.qty(f.qty.name())?);
            sold_cost += m.row.amount(f.amount.name())?.exact();
        }
    }
    if sold_qty <= Exact::ZERO {
        return Ok(None);
    }
    // Takes the product first, then the quotient, to the kopeck, because the order decides the last
    // kopeck.
    Ok((Exact::from(qty) * sold_cost)
        .checked_div(sold_qty)
        .map(|v| v.round(Rounding::Kopeck)))
}
