//! `review.signal.list {org, section, period?, signals?, cost?}` — the «Потребує уваги» panel of a
//! section's workplace. For every signal of the section that the caller sees (`workspace.signals`
//! of `meta.sections`, with the same rights and profile filter), it returns the count, amount,
//! date, tone, explanation and the screen it leads to. It is one pass over a database snapshot
//! without a write lock. A signal that fails goes to `failed`, and the others are still returned.
//!
//! `period` is the working period (`YYYY-MM`, the month of the business date by default) for
//! signals with `scope: PERIOD`; `signals` limits the answer to these codes (to reload one tile);
//! `cost: LIGHT` limits it to light signals (the refresh after a write). A signal the caller does
//! not see is not counted at all and is no error: it is not in the answer.

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;

use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::platform::review::run::Caller;
use crate::platform::review::signal::order_for;
use crate::platform::review::signal_run::{SignalFailed, SignalView, run_signals};
use crate::platform::review::{ATTENTION_HORIZON_DAYS, ReviewRegistry, SignalCost, SignalScope};
use crate::usecase::{ErrorCode, Phase, Query};

/// Which signals `review.signal.list` counts (`cost`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum CostFilter {
    /// The light ones only: the refresh after a write.
    #[value(code = SignalCost::Light.code())]
    Light,
    /// Every signal (the default).
    #[value(code = "ALL")]
    All,
}

crate::input! {
    #[derive(Debug)]
    pub struct SignalListInput {
        org: ["required", "uuid"],
        section: ["required", "string", {"max_length": 64}],
        period: "period",
        signals: {"list_of": ["required", "string", {"max_length": 100}]},
        cost: {"one_of": CostFilter},
    }
}

/// The signals of a section.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewSignals")]
pub struct SignalListOutput {
    pub org: Id,
    pub section: String,
    /// The working period (`YYYY-MM`).
    pub period: String,
    /// The business date.
    pub today: NaiveDate,
    /// The setting «Строки панелі, днів наперед» the groups of deadlines count with.
    pub horizon_days: i64,
    /// In the order of the section's panel.
    pub signals: Vec<SignalView>,
    /// The signals that were not counted (an error of the program).
    pub failed: Vec<SignalFailed>,
}

pub struct ReviewSignalList;

impl Query for ReviewSignalList {
    const NAME: &'static str = "review.signal.list";
    /// Light signals are read by key and heavy ones from remembered results (Memo). The call is a
    /// computation only when a heavy signal must be recomputed, so a call with `cost: LIGHT` never
    /// is one.
    type Speed = crate::usecase::FastOrComputes;
    /// Program metadata: every signal is filtered by the rights needed to see it (`subjects`), and
    /// a deadline of a group by its own.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Що потребує уваги в розділі: числа робочого місця";
    const DETAILS: &'static str = "Для кожного показника розділу, який бачить викликач (workspace.signals у meta.sections): скільки, сума, дата, тон, пояснення й ціль target. Непроведені документи — за робочий період; строки — на сьогодні з горизонтом «Строки панелі, днів наперед». Невдалий показник — у failed, решта на місці.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("section", "Розділ"),
        ("signals", "Показники"),
        ("cost", "Які показники рахувати"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[
        ("section", "Код розділу (meta.sections)"),
        (
            "period",
            "Робочий період РРРР-ММ; типово — місяць сьогоднішньої дати",
        ),
        (
            "signals",
            "Лише ці коди (workspace.signals розділу): повторити один показник",
        ),
        (
            "cost",
            "LIGHT — лише легкі (оновлення після запису документа); ALL — усі (типово)",
        ),
    ];
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    const WORKFLOW: crate::usecase::Workflow = crate::usecase::Workflow {
        next: &["ui.target.resolve"],
        ..crate::usecase::Workflow::NONE
    };
    type Input = SignalListInput;
    type Output = SignalListOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: SignalListInput,
        phase: &'c Phase<'c>,
    ) -> Result<crate::usecase::FastOrComputesAnswer<SignalListOutput>> {
        crate::platform::verdict::escalation::fast_or_computes(phase, |ctx| signals(ctx, &input))
    }
}

/// Builds the signals for `input` (see the module docs).
fn signals(ctx: &ReadCtx<'_>, input: &SignalListInput) -> Result<SignalListOutput> {
    let app = ctx.app();
    let registry = ReviewRegistry::of(app);
    let section_code = input.section.clone();
    // Reports all field errors at once (1001), then checks the organization (1004).
    let mut errors: Vec<FieldError> = Vec::new();
    let section_meta = app.sections().into_iter().find(|s| s.code == section_code);
    if section_meta.is_none() {
        errors.push(FieldError::new(
            "section",
            format!("Розділу «{section_code}» немає (meta.sections)"),
        ));
    }
    let named = input.signals.clone();
    for (i, code) in named.iter().flatten().enumerate() {
        match registry.signals.iter().find(|e| &e.meta.code == code) {
                None => errors.push(FieldError::new(
                    format!("signals[{i}]"),
                    format!("Невідомий показник «{code}»: перелік — workspace.signals розділу в meta.sections"),
                )),
                Some(e) if section_meta.is_some() && e.meta.order_in(&section_code, true).is_none() => {
                    errors.push(FieldError::new(
                        format!("signals[{i}]"),
                        format!("Показник «{code}» не належить розділу «{section_code}»"),
                    ));
                }
                Some(_) => {}
            }
    }
    Error::check(errors)?;
    let org = *input.org;
    ctx.catalog_item_of("organization", &org)?;
    let today = ctx.today();
    let profile = ctx
        .profile_facts(&org, today)?
        .ok_or_else(|| Error::not_found("organization", org, "Організацію не знайдено"))?;
    let period = match &input.period {
        Some(p) => p.to_string(),
        None => kernel::Period::of(today).to_string(),
    };
    let month: kernel::Period = period
        .parse()
        .map_err(|_| Error::field("period", "Робочий період має формат РРРР-ММ"))?;
    let horizon = ATTENTION_HORIZON_DAYS.get(ctx)?.get();
    let view = ctx.access();
    // The caller's menu for the organization: the section as the caller sees it (its journals).
    let menu = crate::platform::meta::sections::sections_with(
        app,
        Some(profile.as_ref()),
        false,
        &[],
        &crate::platform::meta::sections::PastData::default(),
        view,
    );
    let mut chosen: Vec<(u32, &crate::platform::review::signal::SignalEntry)> = Vec::new();
    let mut types: Vec<String> = Vec::new();
    if let Some(section) = menu.iter().find(|s| s.code == section_code) {
        types = crate::platform::meta::workspace::journal_types(app, section);
        for e in &registry.signals {
            let Some(order) = order_for(app, Some(profile.as_ref()), view, section, e) else {
                continue;
            };
            if named.as_ref().is_some_and(|n| !n.contains(&e.meta.code)) {
                continue;
            }
            if input.cost.is_some_and(|c| c.get() == CostFilter::Light)
                && e.meta.cost != SignalCost::Light
            {
                continue;
            }
            chosen.push((order, e));
        }
    }
    chosen.sort_by_key(|(order, _)| *order);
    let entries: Vec<&crate::platform::review::signal::SignalEntry> =
        chosen.into_iter().map(|(_, e)| e).collect();
    let scope = SignalScope {
        org,
        section: section_code.clone(),
        from: month.first_day(),
        to: month.last_day(),
        today,
        horizon_days: horizon,
        types,
        caller: view.clone(),
    };
    let caller = Caller { view, today };
    let counted = run_signals(ctx, &caller, &scope, &entries)?;
    Ok(SignalListOutput {
        org,
        section: section_code,
        period,
        today,
        horizon_days: horizon,
        signals: counted.signals,
        failed: counted.failed,
    })
}
