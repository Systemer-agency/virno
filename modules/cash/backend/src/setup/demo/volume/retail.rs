//! Day 740, `demo_trade_retail`: the money of the shops, on working days:
//!
//! * the cash collected the previous day is credited to the current account («Внесення готівки на
//!   рахунок», Дт 311 Кт 333);
//! * the card parts of the Z-reports of previous days (`vol.retail_sales`, the rows [`ZReport`] the
//!   retail part publishes; taken from the session as they are paid) are reimbursed by the acquirer
//!   less its fee of 1.5 % («Відшкодування за еквайрингом», Дт 311 Кт 333, Дт 92 Кт 333);
//! * the cash of every shop desk (every hryvnia desk but the main one) above a change fund is
//!   handed to the collector («Здача готівки в банк», Дт 333 Кт 301).
//!
//! The Z-reports themselves are the part of the retail module; with no shop sales this part does
//! nothing. The story's own December settlement of the shop is posted with the month (its Z-report
//! and its settlement together), so the day part never sees it.

use chrono::NaiveDate;
use engine::cash::CashDeskData;
use engine::demo::Demo;
use engine::demo::vol::ZReport;
use engine::kinds::{CashDesk, Currency};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use serde::{Deserialize, Serialize};

use engine::typed::Body;
use kernel::CurAmount;

use super::{bank_receipt, cash_expense, working};
use crate::documents::bank_receipt::model::{
    BankReceiptHeader as Br, BankReceiptOp as BrOp, BankReceiptOpKind as BrKind,
};
use crate::documents::cash_expense::model::{
    CashExpenseHeader as Ce, CashExpenseOpKind as CeKind, CashExpenseRequisites as CeReq,
};
use crate::documents::money_common::model::BankRequisites;

/// The cash handed to the collector and not credited yet.
const COLLECTED: &str = "cash.vol.collected";
/// The acquirer's fee, ‰.
const FEE_PER_MILLE: i64 = 15;
/// The change fund left in a shop desk.
const CHANGE_FUND: i64 = 1_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Collected {
    date: NaiveDate,
    amount: Amount,
}

pub(super) fn run(demo: &mut Demo<'_, '_>) -> Result<()> {
    let today = demo.today_of_run();
    if !working(today) {
        return Ok(());
    }
    let bank = demo.r("bank.current")?;
    let collected: Vec<Collected> = demo.list_of(COLLECTED)?;
    let mut pending = Vec::new();
    for c in collected {
        if c.date >= today {
            pending.push(c);
            continue;
        }
        let h = Body::new()
            .set(Br::F.operation, BrKind::CashDeposit)
            .cur(Br::F.amount, CurAmount::uah(c.amount))
            .set(
                BankRequisites::F.purpose,
                format!(
                    "Зарахування інкасованої виручки магазинів за {}",
                    kernel::format_date_ua(c.date)
                ),
            );
        bank_receipt(demo, bank, h)?;
    }
    acquiring(demo, bank)?;
    collect(demo, &mut pending)?;
    demo.put(COLLECTED, pending)
}

/// Reimburses the card parts of earlier days' Z-reports in one settlement; today's reports wait for
/// tomorrow.
fn acquiring(demo: &mut Demo<'_, '_>, bank: Id) -> Result<()> {
    let today = demo.today_of_run();
    let (paid, later): (Vec<ZReport>, Vec<ZReport>) = demo
        .vol_take::<ZReport>()?
        .into_iter()
        .partition(|z| z.date < today);
    if !later.is_empty() {
        demo.vol_set(&later)?;
    }
    let cards: Amount = paid.iter().map(|z| z.card).sum();
    let (Some(from), Some(to)) = (
        paid.iter().map(|z| z.date).min(),
        paid.iter().map(|z| z.date).max(),
    ) else {
        return Ok(());
    };
    if cards < Amount::from_int(1) {
        return Ok(());
    }
    let fee = super::share(cards, FEE_PER_MILLE);
    let h = Body::new()
        .set(Br::F.operation, BrKind::AcquiringSettlement)
        .set(BrOp::F.gross_amount, cards)
        .set(BrOp::F.fee, fee)
        .set(BrOp::F.period_from, from)
        .set(BrOp::F.period_to, to)
        .set(
            BankRequisites::F.purpose,
            format!(
                "Відшкодування за операціями з платіжними картками, комісія {},{} %",
                FEE_PER_MILLE / 10,
                FEE_PER_MILLE % 10
            ),
        );
    bank_receipt(demo, bank, h)?;
    Ok(())
}

/// Hands the cash of the shop desks above the change fund to the collector.
fn collect(demo: &mut Demo<'_, '_>, pending: &mut Vec<Collected>) -> Result<()> {
    let main = demo.find_ref("desk.main");
    let desks = demo
        .ctx
        .read()
        .catalog_items(CashDesk::CODE, Some(&demo.org))?;
    let today = demo.today_of_run();
    for desk in desks {
        if Some(desk.id) == main || desk.deletion_mark {
            continue;
        }
        if let Some(currency) = desk.data.read(CashDeskData::F.currency)?
            && demo
                .ctx
                .read()
                .catalog_item_of(Currency::CODE, &currency.id())?
                .code
                != kernel::Currency::UAH.as_str()
        {
            continue;
        }
        let limit = desk
            .data
            .read(CashDeskData::F.limit)?
            // saturate: demo database: the generator's own value, not an accounting fact
            .unwrap_or(Amount::ZERO);
        let keep = Amount::from_int(CHANGE_FUND).min_of(limit);
        let amount = demo.money_on(desk.id)? - keep;
        if amount < Amount::from_int(500) {
            continue;
        }
        let h = Body::new()
            .set(Ce::F.operation, CeKind::BankDeposit)
            .cur(Ce::F.amount, CurAmount::uah(amount))
            .set(CeReq::F.basis, "Здача виручки інкасатору".into());
        cash_expense(demo, desk.id, h)?;
        pending.push(Collected {
            date: today,
            amount,
        });
    }
    Ok(())
}
