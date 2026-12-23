//! `trade.reconciliation_act_equals_ledger` (the catalogue names it
//! `engine.reconciliation_act_equals_ledger`; it lives in this module because the act is this
//! module's report): the balance of «Акт звірки взаєморозрахунків» with a counterparty equals the
//! balance of the settlement accounts with it in the ledger.
//!
//! **Basis.** Закон № 996-XIV ст. 9 ч. 3 абз. 2: the data of the analytical accounts are identical
//! to those of the synthetic accounts. The act is an extract of the settlement analytics with one
//! counterparty, which the counterparty checks against its own books.
//!
//! **What is judged.** At the end of the area of the check, for each counterparty settled with
//! under the contracts of the register (an act is drawn up for them; a customs office with
//! prepayments on 377 is not such a counterparty): the closing balance of the act (the register
//! `settlements`, customer side minus supplier side, which is how the act is built,
//! [`crate::reports::reconciliation_act`]) against the ledger: Дт − Кт of the settlement accounts
//! with the counterparty in their analytics: 36, 371, 374, 375, 377, 63, 681, 685 (Інструкція
//! № 291). The mirror of the register (`engine.settlements_match_ledger`) keeps it equal to 36 / 63
//! / 681 / 371, so a difference is a debt the act does not show: other debtors and creditors (377,
//! 685), claims (374, 375). Template Т9 `FormLine` compares sums per organization, not per key, so
//! the rule is written by hand. It is a warning of the full check (`In·Warn`): chekchek has no
//! approval of an act, and the act itself is correct for what it shows.
//!
//! A buyer's overpayment demanded back in money sits on 685 under the sale contract in a currency.
//! The act takes it along with the register
//! ([`crate::reports::reconciliation_act::demanded_balances`]), so it is not a debt outside the
//! act.

use engine::acc;
use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::format;
use engine::prelude::*;
use engine::settlements::{SettlementRecord, Side};
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use crate::reports::RECONCILIATION_ACT;

/// Code of the rule.
pub const CODE: &str = "trade.reconciliation_act_equals_ledger";

/// The settlement accounts with a counterparty in their analytics that a reconciliation covers
/// (Інструкція № 291: 36, 371, 374, 375, 377, 63, 681, 685).
pub const ACCOUNTS: &[&str] = &[
    engine::acc::CUSTOMERS.code(),
    engine::acc::ADVANCES_ISSUED.code(),
    engine::acc::CLAIMS.code(),
    engine::acc::DAMAGES_RECEIVABLE.code(),
    engine::acc::OTHER_DEBTORS.code(),
    engine::acc::SUPPLIERS_GROUP.code(),
    engine::acc::ADVANCES_RECEIVED.code(),
    engine::acc::OTHER_CREDITORS.code(),
];

/// See the module documentation.
pub struct ReconciliationActEqualsLedger;

/// The balance of the act per counterparty: customer minus supplier side of `settlements` and the
/// overpayments demanded back on 685 (`demanded`, Дт − Кт per counterparty).
fn act_balances(
    read: &ReadCtx<'_>,
    org: &Id,
    at: MomentBound,
    demanded: &BTreeMap<String, (Amount, Amount)>,
) -> Result<BTreeMap<String, Amount>> {
    let mut out: BTreeMap<String, Amount> = demanded
        .iter()
        .map(|(cp, (uah, _))| (cp.clone(), *uah))
        .collect();
    for r in read.balance_of::<SettlementRecord>(org, at, &DimFilter::new())? {
        let Some(cp) = r.counterparty else {
            continue;
        };
        *out.entry(cp.id().to_string()).or_default() += match r.side {
            Side::Supplier => -r.amount,
            Side::Customer => r.amount,
        };
    }
    Ok(out)
}

/// The accounts of the settlements outside the register `settlements` (Інструкція № 291:
/// претензії 374, відшкодування збитків 375, інші дебітори 377, інші кредитори 685).
const OUTSIDE: &[&str] = &[
    acc::CLAIMS.code(),
    acc::DAMAGES_RECEIVABLE.code(),
    acc::OTHER_DEBTORS.code(),
    acc::OTHER_CREDITORS.code(),
];

/// The ledger per counterparty: the total and the balances of the accounts outside the register.
type Ledger = (Amount, BTreeMap<String, Amount>);

fn ledger_balances(
    ctx: &CheckCtx<'_>,
    org: &Id,
    at: MomentBound,
) -> Result<BTreeMap<String, Ledger>> {
    let mut out: BTreeMap<String, Ledger> = BTreeMap::new();
    for group in ACCOUNTS {
        if ctx.chart.get(group).is_none() {
            continue;
        }
        for row in ctx
            .read
            .account_balance(org, &AccountQuery::new(group).by_subconto(3), at)?
        {
            let Some(account) = ctx.chart.get(&row.account) else {
                continue;
            };
            let Some(cp) = account
                .subconto_index("counterparty")
                .and_then(|i| row.sub[i].clone())
                .filter(|s| !s.is_empty())
            else {
                continue;
            };
            let net = row.net();
            if net.is_zero() {
                continue;
            }
            let e = out.entry(cp).or_default();
            e.0 += net;
            if let Some(group) = OUTSIDE.iter().find(|g| row.account.starts_with(**g)) {
                *e.1.entry((*group).to_string()).or_default() += net;
            }
        }
    }
    Ok(out)
}

impl Invariant for ReconciliationActEqualsLedger {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Сальдо акта звірки з контрагентом дорівнює сальдо рахунків розрахунків з ним"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 абз. 2 (дані аналітичних рахунків тотожні синтетичним); Інструкція № 291 рах. 36, 37, 63, 68"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified(
                "Закон № 996-XIV",
                "ст. 9 ч. 3 абз. 2",
                2026,
                4,
                1,
            ))
            .also(Basis::verified(
                "Інструкція № 291",
                "рах. 36, 37, 63, 68",
                2025,
                12,
                23,
            ))
            .area("trade")
            .level(Level::L4)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.8.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&["settlements"])
            .accounts(ACCOUNTS)
            .legal_paths(&["manual_operation", "opening_balance"])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.read.app().report_meta(RECONCILIATION_ACT).is_none() {
            return Ok(());
        }
        let to: NaiveDate = area.to.unwrap_or_else(|| ctx.read.today());
        let at = MomentBound::end_of_day(to);
        let demanded =
            crate::reports::reconciliation_act::demanded_balances(&ctx.read, org, at, None, None)?;
        let act = act_balances(&ctx.read, org, at, &demanded)?;
        let ledger = ledger_balances(ctx, org, at)?;
        // The counterparties settled with under contracts of the register: those an act of
        // reconciliation is drawn up for (a customs office with prepayments on 377 is not).
        let mut keys: Vec<String> = ctx
            .read
            .movements_of::<SettlementRecord>(
                MovementQuery::new(SettlementRecord::CODE, *org).through(at),
            )?
            .into_iter()
            .filter_map(|(_, r)| r.counterparty.map(|cp| cp.id().to_string()))
            .collect();
        keys.sort();
        keys.dedup();
        let shown = |v: Amount| {
            if v.is_negative() {
                format!("Кт {}", format::money(-v))
            } else {
                format!("Дт {}", format::money(v))
            }
        };
        for cp in &keys {
            // saturate: a counterparty with no act rows: zero by the act
            let a = act.get(cp).copied().unwrap_or_default();
            // saturate: a counterparty with no entries in the books: zero by the books
            let (l, mut outside) = ledger.get(cp).cloned().unwrap_or_default();
            // 685 of a demanded overpayment is in the act
            if let Some((uah, _)) = demanded.get(cp) {
                *outside.entry("685".to_string()).or_default() -= *uah;
            }
            let outside: BTreeMap<String, Amount> =
                outside.into_iter().filter(|(_, v)| !v.is_zero()).collect();
            let diff = l - a;
            if diff.is_zero() && outside.is_empty() {
                continue;
            }
            let listed: Vec<String> = outside
                .iter()
                .map(|(acc, v)| format!("{acc} {}", shown(*v)))
                .collect();
            let name = ctx.name(cp);
            let gross: Amount = outside.values().map(|v| v.abs()).sum();
            out.push(
                Finding::new(format!(
                    "Акт звірки з {name} на {}: сальдо за актом {}, сальдо рахунків розрахунків з контрагентом {}{}",
                    kernel::format_date_ua(to),
                    shown(a),
                    shown(l),
                    if listed.is_empty() {
                        String::new()
                    } else {
                        format!("; поза актом — {}", listed.join(", "))
                    }
                ))
                .key(json!({"counterparty": cp, "date": to}))
                .at(to)
                .magnitude(diff.abs().max_of(gross).decimal())
                .cause("Акт звірки будується з регістру розрахунків з контрагентами (договори покупця й постачальника); розрахунки з іншими дебіторами й кредиторами (377, 685) і за претензіями (374, 375) у ньому не відображено")
                .fix("Звірте ці розрахунки з контрагентом окремо (картка рахунку за контрагентом) або оформіть їх документами розрахунків з договором покупця чи постачальника")
                .link(Link::Report {
                    code: RECONCILIATION_ACT.to_string(),
                    // saturate: an area without a start is the day it ends
                    params: json!({"org": org, "from": area.from.unwrap_or(to), "to": to, "counterparty": cp}),
                })
                .details(json!({"counterparty": cp, "act": a, "ledger": l, "difference": diff, "outside": outside})),
            );
        }
        Ok(())
    }
}
