//! Т10 `Recompute` for the closing steps: a closed month whose closing is current is closed again
//! in a dry run (the steps that write rows; diagnostic steps write nothing that later steps read),
//! and the rows each step recorded on the closing document are compared with the rows the run
//! writes now, by the canonical digest of the rows per source (`platform::ledger::digest`, the same
//! one that the journal of the movements seals and `integrity.repost.start` compares). The month's
//! inputs are those it was closed with (its fingerprint is current), so a step that writes
//! different rows reads something the fingerprint does not see (the current date, another module's
//! table that is not a closing input, data of a later month): a defect of the program.
//!
//! Which months ([`months_to_recompute`]): with a period (`integrity.start {from, to}`), every
//! closed month in it; without one, only the last closed month of each organization. Older closed
//! months are guarded by `engine.closed_month_is_current` (the fingerprint), and a dry run costs
//! about as much as one month closing.
//!
//! There is one dry run per closed month and check, shared by the rules
//! ([`crate::CheckCtx::shared`]): [`CLOSING_RECOMPUTE_STABLE`] (the core, every step) and the rules
//! of the owners of a step, declared with [`StepRecompute`] (`assets.depreciation_accrued_monthly`
//! for the depreciation, `closing.profit_tax_equals_rate_times_object` for the profit tax, …): the
//! same comparison restricted to their steps, with their norm.

use serde::{Deserialize, Serialize};

use crate::accounting::invariants::links;

use super::invariants::current_months_in;
use super::orchestrator::rerun_writing_steps;
use crate::accounting::format::period_title;
use crate::platform::ledger::digest::recorder_digests;
use crate::prelude::*;
use crate::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// Code of the core rule over every step.
pub const CLOSING_RECOMPUTE_STABLE: &str = "engine.closing_recompute_stable";

/// A rule «the recorded rows of these closing steps equal a dry run of the closing now».
pub struct StepRecompute {
    pub code: &'static str,
    pub label: &'static str,
    pub norm: &'static str,
    /// The steps compared (sources of the closing document); empty means every source.
    pub steps: &'static [&'static str],
    /// The metadata (norms, level, gate, outcome, cases).
    pub meta: fn(RuleMeta) -> RuleMeta,
}

/// The result of a dry run of the closing of a closed month: the sources whose rows differ and the
/// failure of the run, if any (kept as the shared value of a check).
#[derive(Serialize, Deserialize, Default)]
struct Recomputed {
    differs: Vec<String>,
    failure: Option<String>,
}

fn recomputed(
    ctx: &CheckCtx<'_>,
    org: &Id,
    period: Period,
    closing: crate::typed::Ref<super::document::MonthClosing>,
) -> Result<Recomputed> {
    let doc = closing.id();
    let key = format!("closing.recompute:{org}:{period}");
    let value = ctx.shared(&key, || {
        let read = ctx.read;
        let before = recorder_digests(read.conn(), &doc)?;
        let written: std::collections::BTreeSet<String> = before.keys().cloned().collect();
        let mut tx = WriteCtx::with_actor(read.app(), read.conn(), read.actor());
        let run = tx.probe(|c| {
            let Some((id, ran, failed)) = rerun_writing_steps(c, org, period, &written)? else {
                return Ok((Default::default(), Vec::new(), Vec::new()));
            };
            Ok((recorder_digests(c.conn(), &id)?, ran, failed))
        });
        let (after, ran, failure) = match run {
            Ok((after, ran, failed)) => {
                let failure = (!failed.is_empty()).then(|| failed.join("; "));
                (after, ran, failure)
            }
            // A busy lock is not a finding about the books: the check is repeated.
            Err(e @ crate::error::Error::Busy { .. }) => return Err(e),
            Err(e) => (Default::default(), Vec::new(), Some(e.to_string())),
        };
        // Compares only the rows of the steps that ran. The calculators that the closing commit
        // runs write their own sources from the same rows (their rule:
        // `<calculator>.incremental_equals_full`).
        let mut differs: Vec<String> = ran
            .iter()
            .filter(|s| before.get(*s) != after.get(*s))
            .cloned()
            .collect();
        differs.sort();
        Ok(links::value(&Recomputed { differs, failure }))
    })?;
    // saturate: a stored value of another shape is no list of the recomputed: none (recompute
    // again)
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The key of a closed month whose dry run fails.
#[derive(Serialize)]
struct FailureKey {
    period: Period,
    failure: bool,
}

/// The figures of a closed month whose dry run fails.
#[derive(Serialize)]
struct FailureFigures<'a> {
    period: Period,
    failure: &'a str,
}

/// The key and the figures of a step whose rows differ.
#[derive(Serialize)]
struct StepKey<'a> {
    period: Period,
    step: &'a str,
}

/// The closed months that a check re-closes in a dry run (each costs about one month closing): with
/// a period (`integrity.start {from, to}`), every closed month in it whose closing is current;
/// without one (the full check of the database), only the organization's last closed month, the one
/// a later change has most likely made stale. A change to an older closed month makes it «потребує
/// перезакриття» (`engine.closed_month_is_current`, which compares the fingerprints and costs
/// nothing); a dry run of every month is requested with a period.
pub fn months_to_recompute(
    ctx: &CheckCtx<'_>,
    org: &Id,
    area: &Area,
) -> Result<Vec<(Period, Option<Id>)>> {
    let mut months = current_months_in(ctx, org, area)?;
    // A month whose analytics alone changed (`ANALYTICS_ONLY`) is current for the gates, because
    // its regulated figures stand. But the steps carry the sides of the analytics, so its dry run
    // is its re-closing, not the closing it was closed with, and the month's «потребує
    // перезакриття» cause already names it.
    if !months.is_empty() {
        let rows = super::orchestrator::load_rows(&ctx.read, org)?;
        let picked: Vec<&super::orchestrator::PeriodRow> = rows
            .iter()
            .filter(|r| months.iter().any(|(p, _)| *p == r.period))
            .collect();
        let stale = super::orchestrator::stalenesses_of(&ctx.read, org, &picked)?;
        let analytics_only: Vec<Period> = picked
            .iter()
            .zip(stale)
            .filter(|(_, s)| s.analytics_only())
            .map(|(r, _)| r.period)
            .collect();
        months.retain(|(p, _)| !analytics_only.contains(p));
    }
    if area.from.is_none() && area.to.is_none() {
        months.sort_by_key(|(p, _)| *p);
        months = months.pop().into_iter().collect();
    }
    Ok(months)
}

/// The label of a step (its code if the application has no such step).
fn step_label(ctx: &CheckCtx<'_>, code: &str) -> String {
    ctx.read
        .app()
        .closing_steps()
        .iter()
        .find(|s| s.code() == code)
        .map(|s| s.label().to_string())
        .unwrap_or_else(|| code.to_string())
}

impl Invariant for StepRecompute {
    fn code(&self) -> &str {
        self.code
    }

    fn label(&self) -> &str {
        self.label
    }

    fn norm(&self) -> &str {
        self.norm
    }

    fn declared_names(&self) -> crate::platform::integrity::DeclaredNames {
        crate::platform::integrity::DeclaredNames::new().closing_steps(self.steps)
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    fn meta(&self) -> RuleMeta {
        // The rule dry-runs the closing of a closed month, so only the heavy review runs it.
        (self.meta)(RuleMeta::of(self)).recalculating()
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        // Only the closed months are checked: the month that a running closing closes is not
        // compared with itself (and a closing step never asks the registry for these rules).
        for (period, doc) in months_to_recompute(ctx, org, area)? {
            let Some(doc) = doc else { continue };
            let r = recomputed(ctx, org, period, crate::typed::Ref::new(doc))?;
            if let Some(failure) = &r.failure {
                out.push(
                    Finding::new(format!(
                        "{}: повторне закриття в режимі перегляду завершується помилкою: {failure}",
                        period_title(period)
                    ))
                    .document(doc)
                    .key(links::value(&FailureKey {
                        period,
                        failure: true,
                    }))
                    .at(period.last_day())
                    .details(links::value(&FailureFigures { period, failure })),
                );
                continue;
            }
            let differs: Vec<&String> = r
                .differs
                .iter()
                .filter(|s| self.steps.is_empty() || self.steps.contains(&s.as_str()))
                .collect();
            for source in differs {
                out.push(
                    Finding::new(format!(
                        "{}: рухи кроку «{}» відрізняються від повторного розрахунку закриття на тих самих даних",
                        period_title(period),
                        step_label(ctx, source)
                    ))
                    .cause("Крок закриття читає дані, від яких не залежить відбиток закритого місяця (поточну дату, дані пізніших місяців або таблиці модуля), тому перезакриття дасть інші проводки")
                    .fix("Повідомте про помилку програми (Ctrl+Shift+B); до виправлення перезакрийте місяць, щоб проводки відповідали даним")
                    .document(doc)
                    .key(links::value(&StepKey {
                        period,
                        step: source,
                    }))
                    .at(period.last_day())
                    .details(links::value(&StepKey {
                        period,
                        step: source,
                    })),
                );
            }
        }
        Ok(())
    }
}

/// `engine.closing_recompute_stable`: every step of a closed month.
pub const STABLE: StepRecompute = StepRecompute {
    code: CLOSING_RECOMPUTE_STABLE,
    label: "Перезакриття закритого місяця на тих самих даних відтворює ті самі проводки й рухи кожного кроку (повна перевірка — останній закритий місяць, перевірка з періодом — кожен закритий місяць періоду)",
    norm: "НП(С)БО 1 розд. III п. 3 (достовірність: звітність не містить помилок); Закон № 996-XIV ст. 9 ч. 7 (запобігання непомітному виправленню записів)",
    steps: &[],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified("НП(С)БО 1", "розд. III п. 3", 2025, 12, 23))
            .also(Basis::verified("Закон № 996-XIV", "ст. 9 ч. 7", 2026, 4, 1))
            .area("closing")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Bug)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .legal_paths(&[super::MONTH_CLOSING])
            .violation_test(VIOLATION_TEST)
    },
};

/// `engine.class8_writeoff_recomputed` (Т10): a dry run of the closing of a closed month writes off
/// class 8 the way the step «Списання рахунків класу 8» recorded it: the write-off follows the
/// function accounts of the entries and the mapping in force (Інструкція № 291 клас 8 абз. 5:
/// щомісячне списання сальдо 80–84 на 23 і 91–94).
pub const CLASS8_WRITEOFF_RECOMPUTED: StepRecompute = StepRecompute {
    code: "engine.class8_writeoff_recomputed",
    label: "Списання класу 8 закритого місяця відтворюється повторним розрахунком кроку «Списання рахунків класу 8»",
    norm: "Інструкція № 291 клас 8 абз. 5 (щомісячне списання сальдо рахунків 80–84 у кореспонденції з рахунком 23 і рахунками класу 9)",
    steps: &[super::steps::code::CLASS8_WRITEOFF],
    meta: |m: RuleMeta| {
        m.norm(Basis::verified(
            "Інструкція № 291",
            "клас 8 абз. 5",
            2025,
            12,
            23,
        ))
        .area("closing")
        .level(Level::L3)
        .gate(Gate::Integrity)
        .outcome(Outcome::Bug)
        .since("0.5.0")
        .cost(Cost::PerOrgPeriod)
        .legal_paths(&[super::MONTH_CLOSING])
        .violation_test(VIOLATION_TEST)
    },
};

/// The template's Rust test, which is the violation case of every [`StepRecompute`] rule (the
/// public API cannot make a step read outside the fingerprint).
pub const VIOLATION_TEST: &str = "engine/crates/engine/src/accounting/closing/recompute.rs::a_closed_month_whose_step_no_longer_reproduces_is_reported";

pub(crate) fn register(app: &mut crate::app::CoreBuilder<'_>) {
    app.rule(STABLE);
    app.rule(CLASS8_WRITEOFF_RECOMPUTED);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicI64, Ordering};

    use crate::prelude::*;
    use crate::testing::TestApp;

    /// A step whose amount comes from outside the books (a value the month's fingerprint does not
    /// see), like a step that reads the current date.
    struct DriftingStep(Arc<AtomicI64>);

    impl ClosingStep for DriftingStep {
        fn version(&self) -> u32 {
            1
        }
        fn code(&self) -> &str {
            "test_drifting"
        }
        fn label(&self) -> &str {
            "Тестовий крок поза відбитком"
        }
        fn order(&self) -> u32 {
            44
        }
        fn scope(&self) -> StepScope {
            StepScope::EveryMonth
        }
        fn posts_to(&self) -> &[&str] {
            &["92", "471"]
        }
        fn run(
            &self,
            _tx: &mut StepCtx<'_, '_>,
            _org: &Id,
            _period: Period,
        ) -> Result<StepOutcome> {
            let mut out = StepOutcome::default();
            let amount = Amount::from_int(self.0.load(Ordering::SeqCst));
            out.movements
                .entry(GlEntry::new("92", "471", amount).content("Тестова проводка"));
            Ok(out)
        }
    }

    fn violations(t: &mut TestApp, params: serde_json::Value) -> Vec<serde_json::Value> {
        let r = t.ok("integrity.start", params);
        r["violations"]
            .as_array()
            .into_iter()
            .chain(r["findings"].as_array())
            .flatten()
            // A violation names the rule in `code`, a finding in `rule`.
            .filter(|v| {
                v["code"] == super::CLOSING_RECOMPUTE_STABLE
                    || v["rule"] == super::CLOSING_RECOMPUTE_STABLE
            })
            .cloned()
            .collect()
    }

    fn messages(found: &[serde_json::Value]) -> Vec<String> {
        let mut out: Vec<String> = found
            .iter()
            .filter_map(|f| f["message"].as_str().map(str::to_string))
            .collect();
        out.sort();
        out
    }

    /// The violation case of `engine.closing_recompute_stable` (and of every
    /// [`super::StepRecompute`] rule): a closed month whose step wrote different rows than a dry
    /// run of its closing writes now on the same inputs is reported with that step; a month closed
    /// on stable inputs is not. The public API cannot produce this: every step of the application
    /// reads only the inputs of the fingerprint. The full check (no period) re-closes only the
    /// organization's last closed month; a check with a period re-closes every closed month in it.
    #[test]
    fn a_closed_month_whose_step_no_longer_reproduces_is_reported() {
        let value = Arc::new(AtomicI64::new(100));
        let step = value.clone();
        let mut t = TestApp::builder()
            .today(kernel::parse_date("2026-03-20").unwrap())
            .configure(move |m| {
                let mut app = m.app().core();
                app.closing_step(DriftingStep(step.clone()));
            })
            .build();
        let org = t.org("ТОВ «Відбиток»");
        for period in ["2026-01", "2026-02"] {
            let r = t.close_month(json!({"org": org, "period": period}));
            assert_eq!(r["closed"], true, "{r:#}");
        }
        let period = json!({"from": "2026-01-01", "to": "2026-02-28"});
        // Same inputs: the dry run writes the same 100,00, so neither mode reports a finding.
        let same = messages(&violations(&mut t, json!({})));
        assert!(same.is_empty(), "{same:#?}");
        let same = messages(&violations(&mut t, period.clone()));
        assert!(same.is_empty(), "{same:#?}");
        // The step now writes 150,00 for the same closed months, so the step and the closing of 92
        // to 79 after it differ.
        value.store(150, Ordering::SeqCst);
        // The full check covers only the last closed month (February).
        let last = messages(&violations(&mut t, json!({})));
        assert_eq!(
            last,
            [
                "Лютий 2026: рухи кроку «Закриття доходів і витрат на фінансовий результат» відрізняються від повторного розрахунку закриття на тих самих даних",
                "Лютий 2026: рухи кроку «Тестовий крок поза відбитком» відрізняються від повторного розрахунку закриття на тих самих даних",
            ],
            "{last:#?}"
        );
        // With a period, every closed month in it is checked.
        let all = messages(&violations(&mut t, period));
        assert_eq!(all.len(), 4, "{all:#?}");
        assert!(
            all.iter()
                .any(|m| m.starts_with("Січень 2026: рухи кроку «Тестовий крок")),
            "{all:#?}"
        );
        assert!(
            all.iter()
                .any(|m| m.starts_with("Лютий 2026: рухи кроку «Тестовий крок")),
            "{all:#?}"
        );
    }
}
