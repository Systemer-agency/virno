//! `review.attention.list {org?}` — the «Потребує уваги» panel as of today. It shows unmet
//! deadlines (what to file, pay, register): overdue ones with no lower bound, until met or until
//! their end by a norm, and future ones up to the horizon of the setting
//! `review.attention_horizon_days`. It also shows the remarks of the open months: the recorded
//! findings of the book rules (`WARNING`, `ERROR`) and the light reviews `on_panel` of the current
//! month. There is no `INFO` and nothing the caller does not see. Items are ordered by urgency:
//! overdue by deadline → `ERROR` → deadlines within the horizon by date → `WARNING` by
//! `seen.first`.
//!
//! **Remembered reads**: the deadlines of every source and the remarks of every light review on the
//! panel are remembered reads (`platform::verdict::memo`). While no class of their input has
//! changed, the panel is a few reads by key plus the recorded findings of the open months; the
//! caller's rights filter on reading. When a source or a review has to be computed again, the call
//! is a computation (`FAST_OR_COMPUTES`: the server runs it again under a computations permit).

use chrono::NaiveDate;
use kernel::Id;
use serde::Serialize;

use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::closing::Severity;
use crate::platform::integrity::{FindingFilter, Outcome};
use crate::platform::review::run::{Caller, Weight, run_checks, run_deadlines};
use crate::platform::review::{
    ATTENTION_HORIZON_DAYS, Deadline, DeadlineStatus, Remark, ReviewRegistry, ReviewScope,
};
use crate::usecase::{ErrorCode, Query};

crate::input! {
    #[derive(Debug)]
    pub struct AttentionInput {
        org: "uuid",
    }
}

/// An item of the panel: a deadline or a remark.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "ReviewAttentionItem")]
pub enum AttentionItem {
    Deadline { deadline: Deadline },
    Remark { remark: Remark },
}

#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "ReviewAttention")]
pub struct AttentionOutput {
    pub today: NaiveDate,
    pub horizon_days: i64,
    pub items: Vec<AttentionItem>,
    /// The checks and the sources of deadlines that were not done (an error of the program):
    /// the panel shows the rest.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failed: Vec<crate::platform::review::run::NotDone>,
}

/// An item's sort key: its urgency rank and its date.
fn rank(item: &AttentionItem) -> (u8, String) {
    match item {
        AttentionItem::Deadline { deadline } => match deadline.status() {
            DeadlineStatus::Overdue => (0, deadline.due().to_string()),
            DeadlineStatus::Due => (2, deadline.due().to_string()),
        },
        AttentionItem::Remark { remark } => match remark.severity() {
            Severity::Error => (1, String::new()),
            Severity::Warning | Severity::Info => (
                3,
                match &remark.seen {
                    Some(s) => s.first.clone(),
                    None => String::new(),
                },
            ),
        },
    }
}

/// The first month after `org`'s last closed month (`None` if none is closed).
fn first_open(ctx: &ReadCtx<'_>, org: &Id) -> Result<Option<String>> {
    let last = ctx.last_closed_period(org)?;
    Ok(match last {
        Some(p) => match p.parse::<kernel::Period>() {
            Ok(p) => Some(p.next().to_string()),
            Err(e) => return Err(crate::error::Error::internal(e.to_string())),
        },
        None => None,
    })
}

/// The recorded findings `WARNING` and `ERROR` of the open months of `org` the caller sees.
fn findings(ctx: &ReadCtx<'_>, caller: &Caller<'_>, org: &Id, out: &mut Vec<Remark>) -> Result<()> {
    let Some(subjects) = crate::platform::review::Subjects::of_check(
        ctx,
        crate::platform::review::sources::rules::CODE,
    ) else {
        return Ok(());
    };
    if !crate::platform::review::filter::sees_check(caller.view, &subjects) {
        return Ok(());
    }
    let registry = ctx.app().rule_registry();
    let open = first_open(ctx, org)?;
    let rules = ReviewRegistry::of(ctx.app());
    let Some(entry) = rules.get(crate::platform::review::sources::rules::CODE) else {
        return Ok(());
    };
    let scope = ReviewScope {
        org: *org,
        from: caller.today,
        to: caller.today,
        today: caller.today,
    };
    let mut titles = crate::platform::integrity::Titles::default();
    let check = crate::platform::integrity::CheckCtx::new(*ctx)?;
    // Reads only the findings of the open months (and those of no month), by the organization and
    // month index, however many years the books cover.
    for f in ctx.integrity_findings(&FindingFilter {
        org: Some(*org),
        from_period: open.clone(),
        ..Default::default()
    })? {
        if f.outcome == Outcome::Info {
            continue;
        }
        if open
            .as_ref()
            .is_some_and(|o| !f.period.is_empty() && f.period < *o)
        {
            continue;
        }
        let Some(i) = registry.position(&f.rule) else {
            continue;
        };
        let title = titles.of(&check, f.recorder)?;
        let r =
            crate::platform::review::sources::rules::remark_of_stored(registry.meta(i), &f, title);
        let r = crate::platform::review::run::finish(&entry.meta, r, &scope, caller.today)?;
        if crate::platform::review::filter::sees_remark(caller.view, &r) {
            out.push(r);
        }
    }
    Ok(())
}

pub struct ReviewAttentionList;

impl Query for ReviewAttentionList {
    const NAME: &'static str = "review.attention.list";
    /// Remembered deadlines and remarks come first; the call is a computation only when one of them
    /// must be recomputed (Memo).
    type Speed = crate::usecase::FastOrComputes;
    /// Program metadata: every deadline and remark is filtered by the right needed to see it.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Public;
    const DESCRIPTION: &'static str = "Панель «Потребує уваги»";
    const DETAILS: &'static str = "Строки подання, сплати й реєстрації (прострочені — завжди, майбутні — за налаштуванням «Строки панелі, днів наперед») і помилки та попередження відкритих місяців, за терміновістю. Без організації — усі організації.";
    const SINCE: &'static str = crate::usecase::API_NEXT;
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Input = AttentionInput;
    type Output = AttentionOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: AttentionInput,
        phase: &'c crate::usecase::Phase<'c>,
    ) -> Result<crate::usecase::FastOrComputesAnswer<AttentionOutput>> {
        crate::platform::verdict::escalation::fast_or_computes(phase, |ctx| attention(ctx, &input))
    }
}

/// Builds the panel for `input` (see the module docs).
fn attention(ctx: &ReadCtx<'_>, input: &AttentionInput) -> Result<AttentionOutput> {
    let orgs: Vec<Id> = match input.org {
        Some(o) => {
            ctx.catalog_item_of("organization", &o)?;
            vec![*o]
        }
        None => {
            // Every organization in the database, ordered by id.
            let mut orgs: Vec<Id> = ctx.organizations()?.into_iter().map(|o| o.id).collect();
            orgs.sort_by_key(ToString::to_string);
            orgs
        }
    };
    // The norm versions are read once for the whole panel, since a read use case writes nothing.
    let _norms = ctx.memo_norms();
    let caller = Caller {
        view: ctx.access(),
        today: ctx.today(),
    };
    let horizon = ATTENTION_HORIZON_DAYS.get(ctx)?.get();
    let to = caller
        .today
        .checked_add_signed(chrono::Duration::days(horizon))
        .ok_or_else(|| crate::error::Error::internal("горизонт панелі поза календарем"))?;
    let first = kernel::Period::of(caller.today).first_day();
    let mut items: Vec<AttentionItem> = Vec::new();
    let mut failed = Vec::new();
    for org in &orgs {
        for d in run_deadlines(ctx, &caller, org, to, horizon, &mut failed)? {
            items.push(AttentionItem::Deadline { deadline: d });
        }
        let mut remarks = Vec::new();
        findings(ctx, &caller, org, &mut remarks)?;
        let scope = ReviewScope {
            org: *org,
            from: first,
            to: caller.today,
            today: caller.today,
        };
        let panel = run_checks(ctx, &caller, &scope, Weight::Light, &|m| m.on_panel, None)?;
        failed.extend(
            panel
                .summary
                .iter()
                .filter_map(|s| {
                    s.failed
                        .as_ref()
                        .map(|text| crate::platform::review::run::NotDone {
                            check: s.check.clone(),
                            label: s.label.clone(),
                            text: text.clone(),
                        })
                })
                .filter(|n| {
                    !failed
                        .iter()
                        .any(|f: &crate::platform::review::run::NotDone| f.check == n.check)
                })
                .collect::<Vec<_>>(),
        );
        // A recorded finding of a rule that a review on the panel already showed appears only once.
        remarks.retain(|r| !crate::platform::review::run::hidden_as_shown(r, &panel.shown));
        remarks.extend(panel.remarks);
        for r in remarks {
            if r.severity() != Severity::Info {
                items.push(AttentionItem::Remark { remark: r });
            }
        }
    }
    items.sort_by_key(rank);
    Ok(AttentionOutput {
        today: caller.today,
        horizon_days: horizon,
        items,
        failed,
    })
}
