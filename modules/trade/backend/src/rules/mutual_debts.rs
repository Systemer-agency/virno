//! `trade.mutual_debts_offset` (`Cl·Info`): a counterparty owes us under its customer contracts and
//! we owe it under its supplier contracts at the same time (hryvnia contracts), so the debts may be
//! offset (ЦКУ ст. 601: «Зобов'язання припиняється зарахуванням зустрічних однорідних вимог, строк
//! виконання яких настав…»). It is an information notice of the closing step
//! `trade.settlements_check`, judged on the balances of the register `settlements` at the end of
//! the area of the check. No template fits («both sides positive under one key»), so it is a
//! separate rule.

use std::collections::BTreeMap;

use engine::format;
use engine::prelude::*;
use engine::settlements::{SettlementRecord, Side};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::documents::codes::DEBT_OFFSET;
use crate::documents::common::{UAH, contract_currency};
use crate::reports::RECONCILIATION_ACT;

/// Code of the rule.
pub const CODE: &str = "trade.mutual_debts_offset";

/// See the module documentation.
pub struct MutualDebtsOffset;

/// The debts of a counterparty under its hryvnia contracts: (to us as a customer, ours as a
/// supplier).
pub(crate) fn mutual_debts(
    read: &ReadCtx<'_>,
    org: &Id,
    at: MomentBound,
) -> Result<BTreeMap<Id, (Amount, Amount)>> {
    let mut out: BTreeMap<Id, (Amount, Amount)> = BTreeMap::new();
    for r in read.balance_of::<SettlementRecord>(org, at, &DimFilter::new())? {
        let (Some(cp), Some(contract)) = (r.counterparty, r.contract) else {
            continue;
        };
        if !r.amount.is_positive() {
            continue;
        }
        let uah = match read.catalog_item_opt(&contract.id())? {
            Some(c) => contract_currency(read, &c)? == UAH,
            None => false,
        };
        if !uah {
            continue;
        }
        let e = out.entry(cp.id()).or_default();
        match r.side {
            Side::Supplier => e.1 += r.amount,
            Side::Customer => e.0 += r.amount,
        }
    }
    out.retain(|_, (receivable, payable)| receivable.is_positive() && payable.is_positive());
    Ok(out)
}

impl Invariant for MutualDebtsOffset {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Зустрічні заборгованості з контрагентом — можливий взаємозалік"
    }

    fn norm(&self) -> &str {
        "ЦКУ ст. 601 (зарахування зустрічних однорідних вимог, строк виконання яких настав)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Цивільний кодекс України",
                "ст. 601",
                2026,
                11,
                8,
            ))
            .area("trade")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Info)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&["settlements"])
            .legal_paths(&[DEBT_OFFSET])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let read = &ctx.read;
        let to = area.to.unwrap_or_else(|| read.today());
        // saturate: an area without a start is the day it ends
        let from = area.from.unwrap_or(to);
        for (cp, (receivable, payable)) in mutual_debts(read, org, MomentBound::end_of_day(to))? {
            let name = ctx.name(&cp.to_string());
            out.push(
                Finding::new(format!(
                    "{name}: контрагент винен нам {}, ми винні йому {}",
                    format::amount(receivable),
                    format::amount(payable)
                ))
                .key(json!({"counterparty": cp, "date": to}))
                .at(to)
                .magnitude(receivable.min_of(payable).decimal())
                .cause("Зустрічні заборгованості за договорами з покупцем і з постачальником")
                .fix(format!(
                    "Оформіть «Взаємозалік заборгованостей» на {}",
                    format::amount(receivable.min_of(payable))
                ))
                .link(Link::Report {
                    code: RECONCILIATION_ACT.to_string(),
                    params: json!({"org": org, "from": from, "to": to, "counterparty": cp}),
                })
                .details(json!({"counterparty": cp, "receivable": receivable, "payable": payable})),
            );
        }
        Ok(())
    }
}
