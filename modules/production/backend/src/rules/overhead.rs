//! `production.overhead_fully_allocated`: after the closing's allocation, 91 (general production
//! costs) has no balance per division and article.
//!
//! **Basis.** Інструкція № 291, рах. 91: general production costs are written off monthly, the
//! allocated ones to 23 and the unallocated fixed ones to 90 (НП(С)БО 16 п. 11, 16). The step
//! `production.final_check` calls this rule (one check, one rule).

use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

use serde::Serialize;

use super::json_of;
use crate::closing::{link_card, money};
use crate::domain::calc::Sub;
use crate::registers;
use engine::acc;

/// The key of a finding: the division, the article of 91, the month.
#[derive(Serialize)]
struct OverheadKey<'a> {
    division: &'a Sub,
    article: &'a Sub,
    month: String,
}

/// The details of a finding.
#[derive(Serialize)]
struct OverheadDetails<'a> {
    division: &'a Sub,
    article: &'a Sub,
    balance: Amount,
    month: String,
}

/// Code of the rule.
pub const OVERHEAD_FULLY_ALLOCATED: &str = "production.overhead_fully_allocated";

/// See the module documentation.
pub struct OverheadFullyAllocated;

impl Invariant for OverheadFullyAllocated {
    fn code(&self) -> &str {
        OVERHEAD_FULLY_ALLOCATED
    }

    fn label(&self) -> &str {
        "Загальновиробничі витрати (рахунок 91) розподілено повністю"
    }

    fn norm(&self) -> &str {
        "Інструкція № 291, рах. 91 (щомісячне списання на рахунки 23 і 90); НП(С)БО 16 «Витрати» п. 11, 16"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the module, the gate of the closing (`Cl·Bus`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("Інструкція № 291", "рах. 91", 2025, 12, 23))
            .also(Basis::verified("НП(С)БО 16 «Витрати»", "п. 11, 16", 2023, 1, 1))
            .area("production")
            .level(Level::L3)
            .gate(Gate::Close)
            .outcome(Outcome::Business)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .registers(&[registers::CALC])
            .accounts(&[acc::OVERHEADS.code()])
            .legal_paths(&[crate::documents::MATERIAL_ISSUE, "month_closing", "opening_balance"])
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
            // The month data of the final check, shared with the rules of 23.
            let month = super::wip::month_in(ctx, org, period)?;
            let data = &month.0;
            for ((d, article), a) in &data.ledger.bal91 {
                if a.is_zero() {
                    continue;
                }
                out.push(
                    Finding::new(format!(
                        "Після розподілу на рахунку 91 лишилося {} ({}, стаття «{}»)",
                        money(*a),
                        data.settings(d)?.name,
                        // saturate: an article without a name shows blank
                        article.as_deref().map(|x| ctx.name(x)).unwrap_or_default()
                    ))
                    .fix("Перевірте проводки на 91 після закриття і перезакрийте місяць")
                    .link(link_card(org, period, acc::OVERHEADS.code(), None))
                    .at(period.last_day())
                    .key(json_of(&OverheadKey {
                        division: d,
                        article,
                        month: period.to_string(),
                    }))
                    .magnitude(a.decimal().abs())
                    .details(json_of(&OverheadDetails {
                        division: d,
                        article,
                        balance: *a,
                        month: period.to_string(),
                    })),
                );
            }
        }
        Ok(())
    }
}
