//! «Інше надходження» / «Інше списання» (`OTHER`): any corresponding account chosen in the
//! document, with the cash-flow item inferred from that account. A corresponding account kept in a
//! shared register moves it like a manual entry.
//!
//! On the account of the settlements of a contract of supply (`engine::settlements::contract_side`:
//! 36x, 63x, 371, 681 of every contract, 377 / 685 … of a sale or a purchase) the money is a
//! payment under the contract or its refund (tr-c-01). [`super::settlement::payment`] posts it with
//! the chosen account ([`super::settlement::Chosen`]), so the debt, the advance and its VAT, the
//! VAT of the settlements and the first event in `vat_events` are those of «Оплата від покупця» /
//! «Оплата постачальнику».
//!
//! Money in a currency on a currency account outside the settlements of a contract (685 —
//! винагорода нерезиденту, 377 — продаж ОЗ, позика …) settles a monetary item at the rate of its
//! date: the `cash` movement declares it (`engine::fx::debt::DebtValue::Rate`), and the calculator
//! `fx_settlement` books the exchange difference of the settled part against its book value
//! (НП(С)БО 21 п. 8).

use engine::fx::debt::DebtValue;
use engine::prelude::*;
use engine::typed::TypedRow;

use crate::documents::money_common::shared::MoneyShared;
use engine::register_side::{RegisterAccounts, register_movement};
use engine::settlements::ContractSide;

use super::settlement::{Chosen, settlement_op};
use super::{Input, Plan, SettlementBalance, cash_flow};
use crate::documents::money_common::{corr_subs, row_subs_of};
use crate::model::ops::{Op, infer_cash_flow};

/// The settlement operation that «Інша операція» `op` of a document equals, and the contract side
/// whose settlements it moves (see the module documentation). `None` for another operation or
/// another account.
pub fn contract_payment(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    op: Option<Op>,
) -> Result<Option<(Op, ContractSide)>> {
    let Some(op @ (Op::OtherIncome | Op::OtherExpense)) = op else {
        return Ok(None);
    };
    let Some(account) = doc
        .header
        .read(MoneyShared::F.corr_account)?
        .map(|a| a.code().to_string())
    else {
        return Ok(None);
    };
    let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let party =
        engine::settlements::contract_side(ctx, &registers, account.trim(), &row_subs_of(doc)?)?;
    Ok(party.map(|p| (settlement_op(p.side, op.direction()), p)))
}

/// An income or an expense on the corresponding account of the document.
pub(super) fn post(
    i: &Input<'_>,
    settlements: SettlementBalance<'_>,
    fx_at: Option<MomentBound>,
    plan: &mut Plan,
) -> Result<()> {
    let (ctx, doc, op, total, foreign) = (i.ctx, i.doc, i.op, i.total, i.foreign);
    let account = doc
        .header
        .read_req(MoneyShared::F.corr_account)?
        .code()
        .to_string();
    let text = if doc.comment.is_empty() {
        op.label().to_string()
    } else {
        doc.comment.clone()
    };
    let account = account.trim();
    // The item by the typical corresponding account.
    let code = infer_cash_flow(op.direction(), account);
    let cfi = cash_flow(ctx, doc, code)?;
    // The corresponding account kept in a shared register (settlements 36/37/63/68,
    // money 30/31) moves it by its subconto, like a manual entry:
    // an income credits it, an expense debits it.
    let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let subs = row_subs_of(doc)?;
    let net = if op.direction().sign() > 0 {
        -total.uah()
    } else {
        total.uah()
    };
    let side = engine::register_side::Side {
        account,
        subs: &subs,
        // «Інша операція» has no row field of a mirror (a local tax is not paid by it)
        row: None,
        net,
        qty: None,
        cur: if foreign {
            engine::register_side::SideCur::Given(total.cur())
        } else {
            engine::register_side::SideCur::Unknown
        },
    };
    // The other side of the corresponding account is the money of the holder, so a corresponding
    // money account (another own account) records the nature of a transfer.
    let movements = register_movement(
        ctx,
        &registers,
        side,
        engine::register_side::OtherSide::account(&i.holder.gl),
        doc.id,
    )?;
    if let Some(party) = engine::settlements::contract_side(ctx, &registers, account, &subs)? {
        let chosen = Chosen {
            op: settlement_op(party.side, op.direction()),
            party,
            account: account.to_string(),
            subs: corr_subs(doc)?,
            cash_flow: cfi,
            text,
            register: movements.first().cloned().filter(|_| party.in_register),
        };
        super::settlement::payment(i, settlements, fx_at, plan, Some(&chosen))?;
        // A currency account outside the register (685 of a sale: the overpayment the buyer
        // demanded back; 377 of a sale) is a monetary item: its settled part leaves at its book
        // value (НП(С)БО 21 п. 8), and the calculator `fx_settlement` books the difference.
        if !party.in_register && foreign {
            plan.settles = Some(DebtValue::Rate);
        }
        return Ok(());
    }
    plan.leg(account, corr_subs(doc)?, total, cfi, &text);
    plan.regs.extend(movements);
    if foreign {
        plan.settles = Some(DebtValue::Rate);
    }
    Ok(())
}
