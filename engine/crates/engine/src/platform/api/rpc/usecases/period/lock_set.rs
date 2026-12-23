//! `period.lock.set {org, date|null, reason?}` — sets or clears the lock date. Moving it back into
//! a year whose annual financial statements are filed reopens that year to changes. This needs a
//! reason, which the journal records (the accounting core sets the guard
//! [`crate::platform::integrity::PeriodOpenGuard`]).

use super::{LockOutput, lock_output};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Command;
use crate::usecase::Consent;

crate::input! {
    #[derive(Debug)]
    pub struct PeriodSetLockInput {
        org: ["required", "uuid"],
        date: "date",
        reason: ["trim", "string", {"max_length": 1000}],
    }
}

pub struct PeriodLockSet;

impl Command for PeriodLockSet {
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Data;
    const DRY_RUN: crate::usecase::DryRun = crate::usecase::DryRun::Person;
    const NAME: &'static str = "period.lock.set";
    /// The period lock date (`period_lock`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::PERIOD_LOCK);
    const DESCRIPTION: &'static str = "Встановлення або зняття дати заборони змін";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("date", "Дата заборони змін"),
        (
            "reason",
            "Причина перенесення дати в рік з поданою фінзвітністю",
        ),
    ];
    const CONSENT: Consent = Consent::Ask(
        "Змінити дату заборони змін: закриті місяці стануть доступні для змін (або навпаки)",
    );
    type Input = PeriodSetLockInput;
    type Output = LockOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: PeriodSetLockInput, ctx: &mut WriteCtx<'_>) -> Result<LockOutput> {
        let date = input.date.map(|v| v.into_inner());
        let before = ctx.lock_date(&input.org)?;
        // The days the change opens: after the new date up to the old one.
        let filed = match before {
            Some(old) if date.is_none_or(|d| d < old) => {
                let from = date
                    .and_then(|d| d.succ_opt())
                    // saturate: without a locked date, the locked range starts at the earliest date
                    .unwrap_or(chrono::NaiveDate::MIN);
                let read = ctx.read();
                let guard = read
                    .app()
                    .slot::<crate::platform::integrity::PeriodGuardSlot>()
                    .and_then(|s| s.0.as_deref());
                match guard {
                    Some(guard) => {
                        guard.check(&read, &input.org, from, old, input.reason.as_deref())?
                    }
                    None => None,
                }
            }
            _ => None,
        };
        ctx.set_period_lock(&input.org, date)?;
        if let Some(f) = filed {
            let org_name = ctx
                .catalog_item_opt(&input.org)?
                .map(|o| o.name)
                // saturate: an organization that is gone shows no name in the message
                .unwrap_or_default();
            ctx.audit_entry(crate::audit::AuditEntry {
                action: "UNLOCK_FILED_YEAR",
                entity: crate::audit::AuditEntity::Period.into(),
                entity_id: format!("{}:{}", input.org, f.year),
                object_type: "year".into(),
                label: format!("{} рік ({org_name})", f.year),
                org: Some(*input.org),
                version: None,
                details: serde_json::json!({
                    "reason": f.reason,
                    "filedYear": f.year,
                    "before": before,
                    "after": date,
                }),
            })?;
        }
        lock_output(&ctx.read(), &input.org)
    }
}
