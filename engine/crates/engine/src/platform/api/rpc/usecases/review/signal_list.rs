//! `review.signal.list {org, section?, period?, signals?, cost?}` — the «Потребує уваги» panel of a
//! section's workplace or, without `section`, the list «Що зробити» of the desktop: the signals of
//! every section of the caller's menu, each counted once. For every signal of the section that the caller sees (`workspace.signals`
//! of `meta.sections`, with the same rights and profile filter), it returns the count, amount,
//! date, tone, explanation and the screen it leads to. It is one pass over a database snapshot
//! without a write lock. A signal that fails goes to `failed`, and the others are still returned.
//!
//! `period` is the working period (`YYYY-MM`, the month of the business date by default) for
//! signals with `scope: PERIOD`; `signals` limits the answer to these codes (to reload one tile);
//! `cost: LIGHT` limits it to light signals (the refresh after a write). A signal the caller does
//! not see is not counted at all and is no error: it is not in the answer.

use std::collections::BTreeSet;

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;

use crate::ctx::ReadCtx;
use crate::error::{Error, FieldError, Result};
use crate::platform::meta::workspace::journal_types;
use crate::platform::review::run::Caller;
use crate::platform::review::signal::{Counter, SignalEntry, order_for};
use crate::platform::review::signal_run::{Counted, SignalFailed, SignalView, run_signals};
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
        section: ["string", {"max_length": 64}],
        period: "period",
        signals: {"list_of": ["required", "string", {"max_length": 100}]},
        cost: {"one_of": CostFilter},
    }
}

/// The signals of a section, or of every section together.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewSignals")]
pub struct SignalListOutput {
    pub org: Id,
    /// The section asked for; absent when the signals of every section are counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    /// The working period (`YYYY-MM`).
    pub period: String,
    /// The business date.
    pub today: NaiveDate,
    /// The setting «Строки панелі, днів наперед» the groups of deadlines count with.
    pub horizon_days: i64,
    /// In the order of the section's panel; for every section together, in the order of the menu.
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
    const DESCRIPTION: &'static str = "Що потребує уваги в розділі чи в усіх розділах разом";
    const DETAILS: &'static str = "Для кожного показника розділу, який бачить викликач (workspace.signals у meta.sections): скільки, сума, дата, тон, що зробити (task), пояснення й ціль target. Без розділу — показники всіх розділів меню, кожен один раз: список «Що зробити» робочого столу. Непроведені документи — за робочий період; строки — на сьогодні з горизонтом «Строки панелі, днів наперед». Невдалий показник — у failed, решта на місці.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("section", "Розділ"),
        ("signals", "Показники"),
        ("cost", "Які показники рахувати"),
    ];
    const HINTS: &'static [(&'static str, &'static str)] = &[
        (
            "section",
            "Код розділу (meta.sections); без нього — усі розділи разом",
        ),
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
    let asked = input.section.as_deref();
    // Reports all field errors at once (1001), then checks the organization (1004).
    let mut errors: Vec<FieldError> = Vec::new();
    let known = asked.is_none_or(|code| app.sections().iter().any(|s| s.code == code));
    if let (Some(code), false) = (asked, known) {
        errors.push(FieldError::new(
            "section",
            format!("Розділу «{code}» немає (meta.sections)"),
        ));
    }
    let named = input.signals.clone();
    for (i, code) in named.iter().flatten().enumerate() {
        match (
            registry.signals.iter().find(|e| &e.meta.code == code),
            asked,
        ) {
            (None, _) => errors.push(FieldError::new(
                format!("signals[{i}]"),
                format!(
                    "Невідомий показник «{code}»: перелік — workspace.signals розділу в \
                     meta.sections"
                ),
            )),
            (Some(e), Some(section)) if known && e.meta.order_in(section, true).is_none() => {
                errors.push(FieldError::new(
                    format!("signals[{i}]"),
                    format!("Показник «{code}» не належить розділу «{section}»"),
                ));
            }
            (Some(_), _) => {}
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
    let caller = Caller { view, today };
    let scope = |section: Option<String>, types: Vec<String>| SignalScope {
        org,
        section,
        from: month.first_day(),
        to: month.last_day(),
        today,
        horizon_days: horizon,
        types,
        caller: view.clone(),
    };
    let wanted = |e: &SignalEntry| {
        named.as_ref().is_none_or(|n| n.contains(&e.meta.code))
            && !(input.cost.is_some_and(|c| c.get() == CostFilter::Light)
                && e.meta.cost != SignalCost::Light)
    };
    let mut out = SignalListOutput {
        org,
        section: input.section.clone(),
        period,
        today,
        horizon_days: horizon,
        signals: Vec::new(),
        failed: Vec::new(),
    };
    // The signals already taken: one placed in several sections (a tax invoice is in «ПДВ» and in
    // «Продаж») is counted in the first of them.
    let mut taken: BTreeSet<&str> = BTreeSet::new();
    // The documents of every section together are one count of the core, not one per section.
    let mut documents: Option<(&SignalEntry, Vec<String>)> = None;
    for section in menu.iter().filter(|s| asked.is_none_or(|a| s.code == a)) {
        let types = journal_types(app, section);
        let mut chosen: Vec<(u32, &SignalEntry)> = Vec::new();
        for e in registry.signals.iter().filter(|e| wanted(e)) {
            let Some(order) = order_for(app, Some(profile.as_ref()), view, section, e) else {
                continue;
            };
            if asked.is_none() && matches!(e.counter, Counter::Unposted) {
                let (_, all) = documents.get_or_insert_with(|| (e, Vec::new()));
                all.extend(
                    types
                        .iter()
                        .filter(|t| !all.contains(t))
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                continue;
            }
            if taken.insert(&e.meta.code) {
                chosen.push((order, e));
            }
        }
        chosen.sort_by_key(|(order, _)| *order);
        let entries: Vec<&SignalEntry> = chosen.into_iter().map(|(_, e)| e).collect();
        if !entries.is_empty() {
            let scope = scope(Some(section.code.clone()), types);
            out.add(run_signals(ctx, &caller, &scope, &entries)?);
        }
    }
    if let Some((e, types)) = documents {
        out.add(run_signals(ctx, &caller, &scope(None, types), &[e])?);
    }
    Ok(out)
}

impl SignalListOutput {
    fn add(&mut self, counted: Counted) {
        self.signals.extend(counted.signals);
        self.failed.extend(counted.failed);
    }
}
