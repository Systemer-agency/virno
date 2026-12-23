//! `engine.stock_zero_qty_zero_amount`: a stock balance with zero quantity has zero cost.

use chrono::NaiveDate;
use kernel::{Id, MomentBound, Qty};
use serde::Serialize;

use super::links::value;

use crate::error::Result;
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};
use crate::platform::ledger::registers::DimFilter;

/// `engine.stock_zero_qty_zero_amount`: a `stock` balance with zero quantity has zero cost, per
/// warehouse and item, at the end of the area. This holds under a policy that allows negative stock
/// too: a receipt that covers a shortage brings the cost of the units issued beyond the stock to
/// its own price, so no cost is left without quantity. A balance without an item is judged too:
/// «Введення залишків» and «Ручна операція» on a stock account require the item, the warehouse and
/// the quantity, so a stock balance without its item is itself a defect of the data.
pub struct StockZeroQtyZeroAmount;

impl Invariant for StockZeroQtyZeroAmount {
    fn code(&self) -> &str {
        "engine.stock_zero_qty_zero_amount"
    }

    fn label(&self) -> &str {
        "Запаси без кількості не мають вартості"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 7, 8, 16 (одиниця обліку — найменування; вартість — собівартість наявних одиниць, вибуття оцінюється методом); Методичні рекомендації № 2 п. 5.3 (облік у грошовому і натуральному вимірниках)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the stock register, reported by `integrity.start` (`In·Bug`). No norm states «quantity
    /// 0 ⇒ amount 0» directly; the rule follows logically from НП(С)БО 9 п. 7, 8, 16 and МР № 2
    /// п. 5.3.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "НП(С)БО 9 «Запаси»",
                "п. 7, 8, 16",
                2023,
                1,
                1,
            ))
            .also(Basis::verified(
                "Методичні рекомендації з бухгалтерського обліку запасів, наказ Мінфіну від 10.01.2007 № 2",
                "п. 5.3",
                2022,
                10,
                18,
            ))
            .area("mirror")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(super::SINCE)
            .cost(Cost::PerOrgPeriod)
            .registers(&["stock"])
            // These are documents of the core; modules declare their own with
            // `AppBuilder::legal_path`, so the core does not spell out module codes.
            .legal_paths(&["opening_balance", "manual_operation"])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.read.app().register_def("stock").is_err() {
            return Ok(());
        }
        let at = match area.to {
            Some(d) => MomentBound::end_of_day(d),
            None => MomentBound::end_of_day(
                // saturate: the last day of `MAX_YEAR` is a date; the maximum date otherwise
                kernel::dates::year_last_day(kernel::MAX_YEAR).unwrap_or(NaiveDate::MAX),
            ),
        };
        let rows = ctx
            .read
            .balance("stock", org, at, &DimFilter::new(), &["warehouse", "item"])?;
        for r in rows {
            let (qty, amount) = (
                r.qty(
                    crate::accounting::stock::register::StockRecord::F
                        .qty
                        .name(),
                )?,
                r.amount(
                    crate::accounting::stock::register::StockRecord::F
                        .amount
                        .name(),
                )?,
            );
            // A balance without an item is judged as well (closed: the analytics of the
            // stock accounts is by item, Інструкція № 291 рах. 20, 28; НП(С)БО 9 п. 7).
            if qty != Qty::ZERO || amount.is_zero() {
                continue;
            }
            // saturate: a row of the register without a warehouse is a key without one
            let wh = r.dim("warehouse").unwrap_or_default().to_string();
            // saturate: a row of the register without an item is a key without one
            let item = r.dim("item").unwrap_or_default().to_string();
            out.push(
                Finding::new(format!(
                    "Залишок регістру «Запаси» (Склад: {}; Номенклатура: {}) має нульову кількість і суму {}",
                    name_or_dash(ctx, &wh),
                    name_or_dash(ctx, &item),
                    kernel::format_amount_ua(amount),
                ))
                .details(value(&ZeroFigures {
                    register: crate::accounting::stock::STOCK,
                    key: StockKey {
                        warehouse: &wh,
                        item: &item,
                    },
                    qty,
                    amount,
                    at: at.moment().date,
                })),
            );
        }
        Ok(())
    }
}

/// The name of a key value, «—» for a blank one.
fn name_or_dash(ctx: &CheckCtx<'_>, id: &str) -> String {
    if id.is_empty() {
        "—".to_string()
    } else {
        ctx.name(id)
    }
}

/// The key of a balance in the «Запаси» register.
#[derive(Serialize)]
struct StockKey<'a> {
    warehouse: &'a str,
    item: &'a str,
}

/// The details of an `engine.stock_zero_qty_zero_amount` finding.
#[derive(Serialize)]
struct ZeroFigures<'a> {
    register: &'static str,
    key: StockKey<'a>,
    qty: Qty,
    amount: kernel::Amount,
    at: chrono::NaiveDate,
}
