//! The analytics R rules checked over the database that depend on the chart of accounts: the
//! ceiling of the cost object and of the dimension sets, and the entry kinds. The write API checks
//! the same when writing ([`super::entry`]); `integrity.start` recomputes them over every entry, so
//! a row changed by bypassing the write API is found. The codes and the format rules that the
//! platform owns are in [`crate::platform::analytics::rules`].

use kernel::Id;
use serde::Serialize;

use super::ceiling::ceiling;
use crate::error::Result;
use crate::platform::analytics::rules::{
    ALLOCATION_KIND, ANALYTICS_CEILING, BaseRule, DIMS_ONLY_ON_DIMENSION_ACCOUNTS,
    PRIOR_YEAR_CORRECTION_KIND, SINCE, nsbo16,
};
use crate::platform::integrity::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// The findings of rule `code` among the entry kinds of `org` in `area`.
fn kind_check(
    code: &str,
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
    out: &mut Vec<Finding>,
) -> Result<()> {
    let found = super::entry::kind_findings(&ctx.read, org, area.from, area.to)?;
    for (rule, recorder, date, text) in found {
        if rule != code {
            continue;
        }
        out.push(
            Finding::new(text)
                .org(*org)
                .document(recorder)
                .at(date)
                .key(serde_json::to_value(DateDetails { date })?)
                .details(serde_json::to_value(DateDetails { date })?),
        );
    }
    Ok(())
}

/// `engine.analytics_ceiling`: a cost object only on a side of the `CostObject` ceiling (23, 24,
/// 701–704, 901–903), and in `origin_carrier` only with an `origin_account` of that ceiling. The
/// write API rejects violations when writing (1001 for a document, an internal error for a derived
/// writer); the database check recomputes it over every entry.
pub struct AnalyticsCeiling;

impl Invariant for AnalyticsCeiling {
    fn code(&self) -> &str {
        ANALYTICS_CEILING
    }

    fn label(&self) -> &str {
        "Об'єкт витрат — лише на рахунках 23, 24, 701–704, 901–903"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 16 п. 4, 7, 11–17 (об'єкт витрат і витрати, що не входять до собівартості); Інструкція № 291, рах. 23, 70, 90, клас 8"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(nsbo16("п. 4, 7, 11–17 (норму ще звіряємо)"))
            .also(Basis::new("Інструкція № 291", "рах. 23, 70, 90; клас 8 (норму ще звіряємо)"))
            .area("ledger")
            .level(Level::L0)
            .gate(Gate::Integrity)
            .outcome(Outcome::Business)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/analytics_format.rs::a_cost_object_outside_the_ceiling_is_found_in_the_base")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT recorder_id, date, dr_account, cr_account, origin_account,
                    dr_carrier IS NOT NULL, cr_carrier IS NOT NULL, origin_carrier IS NOT NULL
               FROM led_core_gl_entries
              WHERE org_id = ?1 AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
                AND (dr_carrier IS NOT NULL OR cr_carrier IS NOT NULL OR origin_carrier IS NOT NULL)",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, chrono::NaiveDate>(1)?,
                [
                    (r.get::<_, Option<String>>(2)?, r.get::<_, bool>(5)?, "Дт"),
                    (r.get::<_, Option<String>>(3)?, r.get::<_, bool>(6)?, "Кт"),
                    (
                        r.get::<_, Option<String>>(4)?,
                        r.get::<_, bool>(7)?,
                        "рахунок",
                    ),
                ],
            ))
        })?;
        for row in rows {
            let (recorder, date, sides) = row?;
            let wrong: Vec<String> = sides
                .iter()
                .filter(|(account, carrier, _)| {
                    *carrier
                        && !account
                            .as_deref()
                            .is_some_and(|a| ceiling(&ctx.chart, a).cost_object())
                })
                .map(|(account, _, side)| format!("{side} {}", shown(account)))
                .collect();
            if wrong.is_empty() {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Об'єкт витрат на {} — поза рахунками 23, 24, 701–704, 901–903",
                    wrong.join(", ")
                ))
                .org(*org)
                .document(recorder)
                .at(date)
                .key(serde_json::to_value(SidesDetails { sides: &wrong })?)
                .details(serde_json::to_value(SidesDetails { sides: &wrong })?),
            );
        }
        Ok(())
    }
}

/// `engine.allocation_kind`.
fn allocation_kind() -> BaseRule {
    BaseRule {
        code: ALLOCATION_KIND,
        check: |ctx, org, area, out| kind_check(ALLOCATION_KIND, ctx, org, area, out),
        label: "Внутрішній оборот рахунку 23 чи 24 між об'єктами позначено видом «внутрішній оборот розподілу»",
        norm: "НП(С)БО 16 п. 13, 16 (розподіл витрат між об'єктами витрат); Інструкція № 291, рах. 23",
        meta: |m| {
            m.norm(nsbo16("п. 13, 16 (норму ще звіряємо)"))
                .area("ledger")
                .level(Level::L0)
                .outcome(Outcome::Business)
                .legal_paths(&["manual_operation"])
        },
    }
}

/// `engine.prior_year_correction_kind`.
fn prior_year_correction_kind() -> BaseRule {
    BaseRule {
        code: PRIOR_YEAR_CORRECTION_KIND,
        check: |ctx, org, area, out| kind_check(PRIOR_YEAR_CORRECTION_KIND, ctx, org, area, out),
        label: "Виправлення помилки минулих років через рахунок 44 позначено видом і називає заміщений рахунок",
        norm: "НП(С)БО 6 п. 4, 5, 20 (виправлення помилок минулих років); Інструкція № 291, рах. 44",
        meta: |m| {
            m.norm(Basis::new(
                "НП(С)БО 6 «Виправлення помилок і зміни у фінансових звітах»",
                "п. 4, 5, 20 (норму ще звіряємо)",
            ))
            .also(Basis::new(
                "Інструкція № 291",
                "рах. 44 (норму ще звіряємо)",
            ))
            .area("ledger")
            .level(Level::L0)
            .outcome(Outcome::Business)
            .legal_paths(&["manual_operation"])
        },
    }
}

/// `engine.dims_only_on_dimension_accounts`: a set of dimensions only on a side of the `CostObject`
/// and `Dimensions` ceilings. The write API reports a violation when writing (the core builds the
/// sets, so a wrong one is a defect); the database check recomputes it over every entry.
pub struct DimsOnlyOnDimensionAccounts;

impl Invariant for DimsOnlyOnDimensionAccounts {
    fn code(&self) -> &str {
        DIMS_ONLY_ON_DIMENSION_ACCOUNTS
    }

    fn label(&self) -> &str {
        "Аналітика сторони проводки (крім об'єкта витрат) — лише на рахунках обороту й об'єкта витрат (23, 24, 70–74, 90–97)"
    }

    fn norm(&self) -> &str {
        "Закон № 996-XIV ст. 9 ч. 3 (дані аналітичних рахунків тотожні синтетичним)"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::new("Закон № 996-XIV", "ст. 9 ч. 3"))
            .area("ledger")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since(SINCE)
            .cost(Cost::PerOrgPeriod)
            .violation_test("engine/crates/engine/tests/it/analytics_format.rs::a_set_on_a_settlement_account_is_found_in_the_base")
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        let mut stmt = ctx.read.conn().prepare_cached(
            "SELECT recorder_id, date, dr_account, cr_account, origin_account,
                    dr_dims IS NOT NULL, cr_dims IS NOT NULL, origin_dims IS NOT NULL, entry_kind
               FROM led_core_gl_entries
              WHERE org_id = ?1 AND (?2 IS NULL OR date >= ?2) AND (?3 IS NULL OR date <= ?3)
                AND (dr_dims IS NOT NULL OR cr_dims IS NOT NULL OR origin_dims IS NOT NULL)",
        )?;
        let rows = stmt.query_map(rusqlite::params![org, area.from, area.to], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, chrono::NaiveDate>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, Option<String>>(3)?,
                r.get::<_, Option<String>>(4)?,
                r.get::<_, bool>(5)?,
                r.get::<_, bool>(6)?,
                r.get::<_, bool>(7)?,
                r.get::<_, Option<String>>(8)?,
            ))
        })?;
        for row in rows {
            let (recorder, date, dr, cr, origin, dr_dims, cr_dims, origin_dims, kind) = row?;
            let allowed = |a: &Option<String>| {
                a.as_deref()
                    .is_some_and(|a| ceiling(&ctx.chart, a).dimensions())
            };
            let mut wrong = Vec::new();
            if dr_dims && !allowed(&dr) {
                wrong.push(format!("Дт {}", shown(&dr)));
            }
            if cr_dims && !allowed(&cr) {
                wrong.push(format!("Кт {}", shown(&cr)));
            }
            if origin_dims
                && (!allowed(&origin) || kind.as_deref() == Some("PRIOR_YEAR_CORRECTION"))
            {
                wrong.push(format!("рахунок {}", shown(&origin)));
            }
            if wrong.is_empty() {
                continue;
            }
            out.push(
                Finding::new(format!(
                    "Аналітика сторони на {} — поза рахунками обороту й об'єкта витрат",
                    wrong.join(", ")
                ))
                .org(*org)
                .document(recorder)
                .at(date)
                .key(serde_json::to_value(SidesDetails { sides: &wrong })?)
                .details(serde_json::to_value(SidesDetails { sides: &wrong })?),
            );
        }
        Ok(())
    }
}

/// The details (and the key) of a finding on the sides of an entry.
#[derive(Serialize)]
struct SidesDetails<'a> {
    sides: &'a [String],
}

/// The details (and the key) of a finding on the kind of an entry: its date.
#[derive(Serialize)]
struct DateDetails {
    date: chrono::NaiveDate,
}

/// A stored account in a finding: `—` when the side has none.
fn shown(account: &Option<String>) -> &str {
    match account {
        Some(a) => a,
        None => "—",
    }
}

/// The analytics R rules checked over the database that depend on the chart, in their order.
pub(crate) fn rules() -> Vec<Box<dyn Invariant>> {
    vec![
        Box::new(AnalyticsCeiling),
        Box::new(allocation_kind()),
        Box::new(prior_year_correction_kind()),
        Box::new(DimsOnlyOnDimensionAccounts),
    ]
}
