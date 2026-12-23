//! Accountable persons (`ACCOUNTABLE_ISSUE`, `ACCOUNTABLE_RETURN`: Дт 372 Кт 301/311 and back,
//! the `accountable` register) and salaries (`SALARY_PAYMENT`: Дт 661).

use engine::acc;
use engine::prelude::*;
use engine::register_side::{RegisterAccounts, register_movement};
use engine::typed::TypedRow;

use super::{Input, Plan, cash_flow};
use crate::documents::money_common::shared::MoneyShared;
use crate::model::ops::Op;

/// Money issued to or returned by an accountable person.
pub(super) fn accountable(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    let employee = doc.header.read_req(MoneyShared::F.employee)?.id();
    plan.leg(
        engine::acc::ACCOUNTABLE_PERSONS.code(),
        vec![employee.to_string()],
        total,
        cash_flow(ctx, doc, op.cash_flow())?,
        op.label(),
    );
    let sign = if op == Op::AccountableIssue { 1 } else { -1 };
    plan.regs
        .push(engine::accountable::movement(sign, employee, total.uah()));
    Ok(())
}

/// The salary paid to an employee. A payroll register keeps 661 (the settlements with the
/// employees; its ledger mirror is `payroll.settlements_match_ledger`), so the payment moves it by
/// the employee through the register side of the core, like «Інша операція» (Закон № 996-XIV ст. 9
/// ч. 3 абз. 2; Інструкція № 291 рах. 66 — за кожним працівником).
pub(super) fn salary(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total) = (i.ctx, i.doc, i.op, i.total);
    let employee = doc.header.read_req(MoneyShared::F.employee)?.id();
    plan.leg(
        acc::WAGES.code(),
        vec![employee.to_string()],
        total,
        cash_flow(ctx, doc, op.cash_flow())?,
        op.label(),
    );
    let registers = RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let subs = [Some(employee.to_string()), None, None];
    let side = engine::register_side::Side {
        account: engine::acc::WAGES.code(),
        subs: &subs,
        // A side of the header, not of a typed row.
        row: None,
        // a payment debits 661
        net: total.uah(),
        qty: None,
        cur: engine::register_side::SideCur::Unknown,
    };
    // The other side is the money of the holder (661 is no money: no nature here).
    plan.regs.extend(register_movement(
        ctx,
        &registers,
        side,
        engine::register_side::OtherSide::account(&i.holder.gl),
        doc.id,
    )?);
    Ok(())
}
