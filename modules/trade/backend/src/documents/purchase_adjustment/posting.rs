//! Posting of «Коригування надходження» (see the documentation of the type). Per row, for the part
//! of the goods in stock: Dt 631 Ct 281 (a decrease) or Dt 281 Ct 631 (an increase) with the amount
//! of the receipt's batch. The part gone in the year goes where the cost went (the change of the
//! price follows the cost): the red storno of the cost of sales Dt 902 Ct 631, and an issue that is
//! not a sale on its own debit (Dt 92 Ct 631 −…). Goods transferred to another warehouse are the
//! stock of that warehouse (Dt 631 Ct 281 of it), and what was issued there follows that issue.
//! Goods gone in an earlier year, or by an issue whose account a register keeps (a return to the
//! supplier), go to other income / expenses. The VAT is Dt 631 Ct 644 (Dt 644 Ct 631), with the
//! settlements with the supplier and the VAT events of the purchase's first event.

use engine::accounting::catalogs::IncomeItem;
use engine::kinds::ExpenseItem;
use engine::prelude::*;
use engine::stock::StockMove;
use engine::typed::{Account, TypedRow};
use engine::typed::{Kind, Ref};
use kernel::CurAmount;

use super::model::PurchaseAdjustmentTables;
use super::split::{Lies, follow};
use super::{H, R, is_increase, receipt_of, vat_events_apply};
use crate::documents::codes::PURCHASE_ADJUSTMENT;
use crate::documents::common::{SettlementMove, Side, VatEvents, load_deal, valued};
use crate::model::items::Resolver;
use crate::setup::seed::{SUPPLIER_DISCOUNT_ITEM, SUPPLIER_MARKUP_ITEM};

pub(super) fn post(ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
    let deal = load_deal(ctx, doc, Side::Supplier, "counterparty", "contract")?;
    let receipt = receipt_of(ctx, doc)?;
    let warehouse = doc.header.read_req(H.warehouse)?;
    let res = Resolver::for_posting(ctx)?;
    let acc = res.trade();
    let chart = ctx.chart()?;
    let method = ctx.policy()?.inventory_method;
    let registers = engine::register_side::RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let increase = is_increase(doc)?;
    let payable = Account::parse(acc.supplier_account(deal.foreign_accounts()), &chart)?;
    let parties = [deal.counterparty, deal.contract];
    let with_vat = vat_events_apply(ctx, doc)?;
    let income = ctx.require_catalog_by_code(IncomeItem::CODE, SUPPLIER_DISCOUNT_ITEM)?;
    let expense = ctx.require_catalog_by_code(ExpenseItem::CODE, SUPPLIER_MARKUP_ITEM)?;
    let content = format!("Коригування вартості надходження, {}", doc.number);
    let mut set = MovementSet::new();
    let mut events = VatEvents::default();
    let (mut total, mut vat_total) = (Amount::ZERO, Amount::ZERO);
    let _ = &receipt;
    for (i, row) in doc
        .rows(PurchaseAdjustmentTables::F.goods.name())
        .iter()
        .enumerate()
    {
        let item = row.read_req(R.item)?.id();
        // Posting follows the recalculation, so every row has its quantity and change.
        let qty = row.read_req(R.qty)?;
        let net = row.read_req(R.amount)?;
        let vat = row.read_req(R.vat)?;
        // Without VAT of the purchase (a non-payer, a supplier who is not a payer) the VAT of the
        // change is in the cost, as it was in the receipt.
        let cost_change = if with_vat { net } else { net + vat };
        let accounts = res.accounts(ctx, &item)?;
        let stock_account = match &accounts.stock {
            Some(code) => Account::parse(code, &chart)?,
            None => acc.goods_stock.clone(),
        };
        let cost_account = Account::parse(&accounts.cost, &chart)?;
        let parts = follow(
            ctx,
            &registers,
            doc,
            &receipt,
            method,
            warehouse,
            Ref::new(item),
            qty,
            cost_change,
        )?;
        let line = crate::documents::common::line_no(i);
        for part in parts {
            match part {
                // Goods in stock, in the warehouse of the receipt or in one they were transferred
                // to: the change goes into the cost of the receipt's batch there.
                Lies::Stock {
                    warehouse: wh,
                    received,
                    amount,
                } => {
                    let a = amount.abs();
                    let (stock, sub) = match received {
                        Some((account, sub)) => (Account::parse(&account, &chart)?, Some(sub)),
                        None => (stock_account.clone(), None),
                    };
                    let by_kind = [("item", item), ("warehouse", wh)];
                    let e = if increase {
                        let mut e = GlEntry::between(stock, payable.clone(), a).cr_subs(parties);
                        match sub {
                            Some(sub) => e.dr_sub = sub,
                            None => e = e.dr_by_kind(&chart, by_kind),
                        }
                        e
                    } else {
                        let mut e = GlEntry::between(payable.clone(), stock, a).dr_subs(parties);
                        match sub {
                            Some(sub) => e.cr_sub = sub,
                            None => e = e.cr_by_kind(&chart, by_kind),
                        }
                        e
                    };
                    set.entry(e.content(content.clone()));
                    let mv = if increase {
                        StockMove::receipt(wh, item)
                    } else {
                        StockMove::issue(wh, item)
                    };
                    set.movement(mv.batch(receipt.id).amount(a).movement().line(line));
                }
                // Goods gone in the year: the change follows the cost (а). The cost of sales is
                // reversed, and an issue that is not a sale is corrected on its own account
                // (НП(С)БО 9 п. 9).
                Lies::Sales(a) => {
                    set.entry(
                        GlEntry::between(cost_account.clone(), payable.clone(), a)
                            .dr_by_kind(&chart, res.subs(item))
                            .cr_subs(parties)
                            .content(content.clone()),
                    );
                }
                Lies::Account {
                    account,
                    sub,
                    amount,
                    ..
                } => {
                    let mut e = GlEntry::between(
                        Account::parse(&account, &chart)?,
                        payable.clone(),
                        amount,
                    )
                    .cr_subs(parties)
                    .content(content.clone());
                    e.dr_sub = sub;
                    set.entry(e);
                }
                // Covers goods gone in an earlier year (the cost of a closed year is not reversed)
                // and an issue whose account cannot take the change.
                Lies::Earlier(a) | Lies::Other(a) => {
                    set.entry(other(
                        increase,
                        a.abs(),
                        &payable,
                        parties,
                        acc,
                        Ref::new(income.id),
                        Ref::new(expense.id),
                        &content,
                    ));
                }
            }
        }
        if with_vat && !vat.is_zero() {
            let a = vat.abs();
            let e = if increase {
                GlEntry::between(acc.vat_credit.clone(), payable.clone(), a)
                    .dr_subs(parties)
                    .cr_subs(parties)
            } else {
                GlEntry::between(payable.clone(), acc.vat_credit.clone(), a)
                    .dr_subs(parties)
                    .cr_subs(parties)
            };
            set.entry(e.content(format!("Коригування податкового кредиту, {}", doc.number)));
            let rate = super::row_rate(ctx, &receipt, item)?;
            events.add(&rate, net.abs(), a);
        }
        total += net + vat;
        vat_total += vat;
    }
    let (sign, abs_total) = if increase {
        (1, total.abs())
    } else {
        (-1, total.abs())
    };
    if !abs_total.is_zero() {
        set.movement(
            SettlementMove::of(&deal, Side::Supplier)
                .sign(sign)
                .valued(valued(CurAmount::uah(abs_total), abs_total))
                .vat(if with_vat {
                    vat_total.abs()
                } else {
                    Amount::ZERO
                })
                .movement(),
        );
    }
    if with_vat {
        // The first event of the purchase changes by the change of the price (п. 192.1 ПКУ): a
        // decrease is the event `RETURN` of the purchases, an increase is `PRICE_INCREASE` (the
        // shipment of the increase, as in «Коригування реалізації»).
        let event = if increase {
            engine::vat::PRICE_INCREASE
        } else {
            "RETURN"
        };
        // This is a price change, not a return, so line 15 of the VAT return does not take it
        // (наказ Мінфіну № 21 розд. V п. 4 пп. 4: returns and prepayments only). The tax credit
        // falls by the adjustment the buyer registers (line 14).
        events.emit_with(
            &engine::vat::VatRates::on(ctx, doc.date)?,
            &mut set,
            &deal,
            "IN",
            event,
            PURCHASE_ADJUSTMENT,
            engine::vat::attrs::VatEventAttrs {
                adjustment_reason: Some(engine::vat::attrs::AdjustmentReason::Price),
                ..Default::default()
            },
        )?;
    }
    Ok(set)
}

/// The part of the change for goods gone that is not a reversal of the cost of sales: other
/// operating income (a decrease: Dt 631 Ct 719) or expenses (an increase: Dt 949 Ct 631).
#[expect(
    clippy::too_many_arguments,
    reason = "the entry of one row: its sides and items"
)]
fn other(
    increase: bool,
    amount: Amount,
    payable: &Account,
    parties: [Id; 2],
    acc: &crate::model::accounts::TradeAccounts,
    income: Ref<IncomeItem>,
    expense: Ref<ExpenseItem>,
    content: &str,
) -> GlEntry {
    if increase {
        GlEntry::between(acc.other_expense.clone(), payable.clone(), amount)
            .dr_subs([expense.id()])
            .cr_subs(parties)
            .content(content.to_string())
    } else {
        GlEntry::between(payable.clone(), acc.other_income.clone(), amount)
            .dr_subs(parties)
            .cr_subs([income.id()])
            .content(content.to_string())
    }
}
