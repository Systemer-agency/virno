//! Loans (`LOAN`, `LOAN_REPAYMENT`) and the operations under a contract with financial terms. The
//! finance module splits a payment under such a contract through the port
//! `engine::ports::DebtSettlement` (interest first, ЦКУ ст. 534; the adapter is
//! [`crate::ports::debt_settlement`]). Under an ordinary contract the loan stays on the account of
//! class 50 or 60 chosen in the document (601 / 602 by default).

use engine::kinds::{CashFlowItem, Contract, Counterparty};
use engine::prelude::*;
use engine::typed::Kind;
use engine::typed::TypedRow;

use engine::cash::NatureFacts;

use super::{Input, Leg, Plan, cash_flow};
use crate::documents::common::seeded_ref;
use crate::documents::money_common::shared::{MoneyShared, id_at};
use crate::model::ops::Op;

/// Default loan account: 601 «Короткострокові кредити банків у національній валюті» or 602 «… в
/// іноземній валюті» (Інструкція № 291, рахунок 60).
fn loan_account(foreign: bool) -> &'static str {
    if foreign {
        engine::acc::SHORT_TERM_BANK_LOANS_FOREIGN.code()
    } else {
        engine::acc::SHORT_TERM_BANK_LOANS_UAH.code()
    }
}

/// The legs, movements and entries of a payment the finance module split.
pub(super) fn split_by_port(
    ctx: &dyn engine::BoundedReads,
    plan: &mut Plan,
    settled: &engine::ports::Settlement,
    total: kernel::Valued,
    nature: NatureFacts,
) -> Result<()> {
    for l in &settled.legs {
        let cfi = seeded_ref::<CashFlowItem>(ctx, l.cash_flow)?.map(|r| r.id());
        let money = l.money;
        plan.legs.push(Leg {
            account: l.account.clone(),
            subs: l.subs.clone(),
            money,
            cash_flow: cfi,
            content: l.content.clone(),
        });
    }
    let mut regs = settled.movements.clone();
    // The finance module gives the nature of each part (ЦКУ ст. 534: interest first; the finance
    // lease of a lessee); parts of the same nature make one movement.
    let interest = settled.interest.amount().min_of(total.uah());
    let principal = nature.clone().with_nature(settled.natures.principal);
    let parts = if interest.is_positive() && settled.natures.interest != settled.natures.principal {
        vec![
            (principal, total.uah() - interest),
            (
                NatureFacts::from(settled.natures.interest).counterparty(nature.counterparty_ref()),
                interest,
            ),
        ]
    } else {
        vec![(principal, total.uah())]
    };
    let cash = plan
        .holder
        .cash_movement_parts(plan.op.direction().sign(), total, parts)?;
    // Currency money settles the items of the contract at the rate of its date, while the register
    // of the finance module took them at book value, so the calculator `fx_settlement` books the
    // exchange difference of the settled parts (НП(С)БО 21 п. 8).
    regs.extend(if plan.holder.is_foreign() {
        cash.settling(engine::fx::debt::DebtValue::Book)
    } else {
        cash
    });
    plan.regs = regs;
    plan.extra = settled.entries.clone();
    plan.finance = Some((settled.interest.amount(), settled.principal.amount()));
    Ok(())
}

/// A loan received or repaid under an ordinary contract.
pub(super) fn loan(i: &Input<'_>, plan: &mut Plan) -> Result<()> {
    let (ctx, doc, op, total, foreign) = (i.ctx, i.doc, i.op, i.total, i.foreign);
    let cp = doc.header.read_req(MoneyShared::F.counterparty)?.id();
    let contract = id_at(&doc.header, MoneyShared::F.contract)?;
    let account = doc.header.read(MoneyShared::F.corr_account)?.map_or_else(
        || loan_account(foreign).to_string(),
        |a| a.code().to_string(),
    );
    if !(i
        .chart
        .is_under(&account, engine::acc::LONG_TERM_LOANS.code())
        || i.chart
            .is_under(&account, engine::acc::SHORT_TERM_LOANS.code()))
    {
        return Err(Error::field(
            MoneyShared::F.corr_account.name(),
            format!("Для кредиту (позики) оберіть рахунок класу 50 або 60, а не {account}"),
        ));
    }
    let subs = engine::analytics::resolve::slots_of(
        i.chart,
        &account,
        &[(Counterparty::CODE, Some(cp)), (Contract::CODE, contract)],
    )
    .map(Option::unwrap_or_default)
    .to_vec();
    let text = if op == Op::Loan {
        "Отримання кредиту"
    } else {
        "Погашення кредиту"
    };
    plan.leg(
        &account,
        subs,
        total,
        cash_flow(ctx, doc, op.cash_flow())?,
        text,
    );
    Ok(())
}
