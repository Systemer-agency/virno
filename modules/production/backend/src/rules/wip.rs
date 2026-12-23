//! The work in progress after a month is closed:
//!
//! * `production.wip_matches_ledger`: the debit balance of 23 per division and product at the end
//!   of the month equals the work in progress that the closing levels valued (`production.calc`,
//!   resource `wip`). Норма: НП(С)БО 16 п. 11 (собівартість виробленої продукції — прямі витрати,
//!   ЗВВ); НП(С)БО 9 п. 6 абз. 3 (незавершене виробництво — запаси); Інструкція № 291, рах. 23
//!   (аналітика за видами виробництв, статтями витрат, видами продукції). The step
//!   `production.final_check` calls this rule (one check, one rule);
//! * `production.wip_not_credit`: 23 has no credit balance per division and product after steps
//!   34–38: the actual cost of the output is never more than the costs of the product (Інструкція
//!   № 291, рах. 23: the debit collects the costs, the credit writes off the actual cost of the
//!   output; there is no direct norm on the sign (unverified)). Before the levels, the planned cost
//!   of the output may exceed the costs, so the rule looks only at the months the levels closed.

use engine::acc;
use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::rc::Rc;

use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use engine::typed::RegisterRecord;
use serde::Serialize;

use super::json_of;
use crate::closing::{link_card_23, money, step};
use crate::domain::calc::Sub;
use crate::queries::month_data::MonthData;
use crate::registers::{self, CalcRecord};

/// The key of a finding: the division, the product, the month.
#[derive(Serialize)]
struct WipKey<'a> {
    division: &'a Sub,
    product: &'a Sub,
    month: String,
}

/// The details of a finding of `production.wip_matches_ledger`.
#[derive(Serialize)]
struct WipDetails<'a> {
    division: &'a Sub,
    product: &'a Sub,
    ledger: Amount,
    wip: Amount,
    difference: Amount,
    month: String,
}

/// The details of a finding of `production.wip_not_credit`.
#[derive(Serialize)]
struct CreditDetails<'a> {
    division: &'a Sub,
    product: &'a Sub,
    ledger: Amount,
    month: String,
}

/// Code of the rule «23 = НЗВ».
pub const WIP_MATCHES_LEDGER: &str = "production.wip_matches_ledger";
/// Code of the rule «23 is not a credit».
pub const WIP_NOT_CREDIT: &str = "production.wip_not_credit";

/// The documents of the legal operations on 23 (`legal_paths`).
const LEGAL_PATHS: &[&str] = &[
    crate::documents::MATERIAL_ISSUE,
    crate::documents::PRODUCTION_OUTPUT,
    "month_closing",
    "opening_balance",
];

/// `(month data, the closing WIP per (division, product), 23 per (division, product))`.
/// Amounts per (division, product).
type ByProduct = BTreeMap<(Sub, Sub), Amount>;

/// The data of a closed month that the production rules check: the month data as the closing's
/// final check reads it, the work in progress of `production.calc` and the balance of 23, by
/// (division, product). It is read once per check and shared by the rules of 23 and 91.
pub(super) type Month = (MonthData, ByProduct, ByProduct);

pub(super) fn month_in(ctx: &CheckCtx<'_>, org: &Id, period: Period) -> Result<Rc<Month>> {
    type Memo = RefCell<HashMap<(Id, Period), Rc<Month>>>;
    let memo = ctx.shared_typed::<Memo>("production.month", Default::default);
    if let Some(m) = memo.borrow().get(&(*org, period)) {
        return Ok(Rc::clone(m));
    }
    let m = Rc::new(month(&ctx.read, org, period)?);
    memo.borrow_mut().insert((*org, period), Rc::clone(&m));
    Ok(m)
}

fn month(ctx: &ReadCtx<'_>, org: &Id, period: Period) -> Result<Month> {
    let data = MonthData::load(ctx, org, period, &[step::FINAL_CHECK])?;
    let mut wip: BTreeMap<(Sub, Sub), Amount> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(CalcRecord::CODE, *org)
            .after(MomentBound::start_of_day(period.first_day()))
            .through(MomentBound::end_of_day(period.last_day())),
    )? {
        let c = CalcRecord::from_reg_row(&m.row)?;
        let d = data.division(&c.division.map(|x| x.to_string()));
        let p = c.product.map(|x| x.to_string());
        *wip.entry((d, p)).or_default() += c.wip;
    }
    let mut ledger: BTreeMap<(Sub, Sub), Amount> = BTreeMap::new();
    for ((d, p, _), a) in &data.ledger.bal23 {
        *ledger.entry((d.clone(), p.clone())).or_default() += *a;
    }
    Ok((data, wip, ledger))
}

fn product_name(ctx: &CheckCtx<'_>, p: &Sub) -> String {
    p.as_deref()
        .map(|x| ctx.name(x))
        .unwrap_or_else(|| "без продукту".into())
}

/// See the module documentation.
pub struct WipMatchesLedger;

impl Invariant for WipMatchesLedger {
    fn code(&self) -> &str {
        WIP_MATCHES_LEDGER
    }

    fn label(&self) -> &str {
        "Сальдо рахунку 23 дорівнює незавершеному виробництву, оціненому закриттям"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 16 «Витрати» п. 11; НП(С)БО 9 «Запаси» п. 6 абз. 3; Інструкція № 291, рах. 23"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the module, the gate of the closing (`Cl·Bus`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 16 «Витрати»", "п. 11", 2023, 1, 1))
            .also(Basis::verified("НП(С)БО 9 «Запаси»", "п. 6 абз. 3", 2023, 1, 1))
            .also(Basis::verified("Інструкція № 291", "рах. 23", 2025, 12, 23))
            .area("production")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[registers::CALC])
            .accounts(&[acc::PRODUCTION.code()])
            .legal_paths(LEGAL_PATHS)
            .violation_test(
                "modules/production/backend/tests/it/rules.rs::the_month_end_rules_of_production_report_an_unbalanced_month",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.read.app().register_def(registers::CALC).is_err() {
            return Ok(());
        }
        for period in super::months::months_in(ctx, org, area)? {
            let m = month_in(ctx, org, period)?;
            let (data, wip, ledger) = (&m.0, &m.1, &m.2);
            let keys: BTreeSet<(Sub, Sub)> = wip.keys().chain(ledger.keys()).cloned().collect();
            for k in keys {
                // saturate: a key without movements has a zero balance
                let w = wip.get(&k).copied().unwrap_or(Amount::ZERO);
                // saturate: a key without movements has a zero balance
                let l = ledger.get(&k).copied().unwrap_or(Amount::ZERO);
                if w == l {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "{}, «{}»: сальдо рахунку 23 {} не дорівнює оцінці НЗВ закриття {}",
                        data.settings(&k.0)?.name,
                        product_name(ctx, &k.1),
                        money(l),
                        money(w)
                    ))
                    .cause("Після кроків виробництва на 23 записано проводки (або змінено документи) поза закриттям")
                    .fix("Перезакрийте місяць")
                    .link(link_card_23(org, period, &k.0))
                    .at(period.last_day())
                    .key(json_of(&WipKey {
                        division: &k.0,
                        product: &k.1,
                        month: period.to_string(),
                    }))
                    .details(json_of(&WipDetails {
                        division: &k.0,
                        product: &k.1,
                        ledger: l,
                        wip: w,
                        difference: l - w,
                        month: period.to_string(),
                    })),
                );
            }
        }
        Ok(())
    }
}

/// See the module documentation.
pub struct WipNotCredit;

impl Invariant for WipNotCredit {
    fn code(&self) -> &str {
        WIP_NOT_CREDIT
    }

    fn label(&self) -> &str {
        "Рахунок 23 не має кредитового сальдо після закриття виробництва"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 23 (за дебетом — витрати виробництва, за кредитом — фактична собівартість продукції) (норму ще звіряємо)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the module, the gate of the closing (`Cl·Bus`). Manual operations that credit 23
    /// without the division of the costs leave credit balances of 23 «без підрозділу, без
    /// продукту». Every accounting scenario and the 5 demo databases give 0 findings, so the rule
    /// is at its target gate.
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Інструкція № 291", "рах. 23"))
            .also(Basis::verified("НП(С)БО 16 «Витрати»", "п. 11", 2023, 1, 1))
            .area("production")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[registers::CALC])
            .accounts(&[acc::PRODUCTION.code()])
            .legal_paths(LEGAL_PATHS)
            .violation_test(
                "modules/production/backend/tests/it/rules.rs::the_month_end_rules_of_production_report_an_unbalanced_month",
            )
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.read.app().register_def(registers::CALC).is_err() {
            return Ok(());
        }
        for period in super::months::months_in(ctx, org, area)? {
            let m = month_in(ctx, org, period)?;
            let (data, ledger) = (&m.0, &m.2);
            for (k, l) in ledger.iter().filter(|(_, l)| l.is_negative()) {
                out.push(
                    Finding::new(format!(
                        "{}, «{}»: кредитове сальдо рахунку 23 {} на {}",
                        data.settings(&k.0)?.name,
                        product_name(ctx, &k.1),
                        money(-*l),
                        kernel::format_date_ua(period.last_day())
                    ))
                    .cause("Фактична собівартість, списана з 23 (випуск, зворотні відходи, супутня продукція, брак), більша за витрати на продукт; або витрати віднесено на інший продукт чи підрозділ")
                    .fix("Перевірте звіти виробництва, акти про брак, вимоги й нарахування на продукт і перезакрийте місяць")
                    .link(link_card_23(org, period, &k.0))
                    .at(period.last_day())
                    .key(json_of(&WipKey {
                        division: &k.0,
                        product: &k.1,
                        month: period.to_string(),
                    }))
                    .magnitude((-*l).decimal())
                    .details(json_of(&CreditDetails {
                        division: &k.0,
                        product: &k.1,
                        ledger: *l,
                        month: period.to_string(),
                    })),
                );
            }
        }
        Ok(())
    }
}
