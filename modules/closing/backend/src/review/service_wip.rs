//! The «Закриття» signal «Незавершене виробництво без руху», a reminder from the program. It lists
//! the cost objects (a service or a project in the «Номенклатура» subconto of 23) whose work in
//! progress has had neither a cost nor a write-off for more than the number of months set in
//! [`STALE_MONTHS`] (3 by default), as of today. If the recovery of the costs is not probable, they
//! are an expense of the period (НП(С)БО 15 «Дохід» п. 14); the count «Інвентаризація незавершених
//! послуг» with the flag «Відшкодування не очікується» writes them off.
//!
//! An organization whose production module keeps 23 itself has no such signal (the port
//! `OverheadDistributor`, as for the step).

use chrono::Months;
use engine::Severity;
use engine::access::{Perm, ProcAction};
use engine::closing::sections::MONTH_PROCESSOR;
use engine::norms::NormGroup;
use engine::platform::api::target::Target;
use engine::prelude::*;
use engine::review::{ReviewCtx, SignalMeta, SignalScope, SignalSource, SignalValue};
use engine::sections::Section;
use engine::settings::{Setting, SettingDef, about, bounds};
use kernel::Months as MonthCount;

use crate::closing::overhead_distributed_elsewhere;
use crate::domain::format::money;
use crate::queries::services_cost::{balances, movements, net_of};

/// The code of «Незавершене виробництво без руху».
pub const STALE_SERVICE_WIP: &str = "closing.stale_service_wip";

/// Who sees it: as the signals of the months (`closing_view`).
const SUBJECTS: &[Perm] = &[Perm::processor(MONTH_PROCESSOR, ProcAction::View)];

/// How many objects a text names one by one.
const NAMED: usize = 3;

/// The number of months without a movement after which an object's work in progress is «без руху»:
/// 3 months. It is not a norm (no law sets a date for work in progress) but a setting: how soon the
/// program reminds of it. Only this signal reads it: a setting changes no entry, so the closing
/// does not read it.
pub const STALE_MONTHS: Setting<MonthCount> = Setting::months(
    about(
        "closing.service_wip_stale_months",
        "Незавершене виробництво без руху, місяців",
        "Через скільки місяців без витрат і без доходу за послугою чи проєктом «Потребує уваги» попереджає, що незавершене виробництво на рахунку 23 без руху: якщо відшкодування витрат не очікується, їх списує інвентаризація незавершених послуг з позначкою «Відшкодування не очікується» (НП(С)БО 15 п. 14)",
    ),
    3,
    bounds(1, 24),
)
.group(NormGroup::General);

/// Declarations of the module's settings.
const SETTING_DEFS: &[SettingDef] = &[STALE_MONTHS.def()];

/// «3 місяці», «5 місяців».
pub fn month_words(months: u32) -> Result<String> {
    let n = usize::try_from(months).map_err(Error::internal)?;
    Ok(kernel::words::counted(n, ["місяць", "місяці", "місяців"]))
}

/// Returns the first day of the earliest month in which a movement still keeps the work in progress
/// «moving»: the month `months − 1` before `period` (with 3 months, two months before `period` and
/// the month itself).
pub fn moving_since(period: Period, months: u32) -> Option<Date> {
    period
        .first_day()
        .checked_sub_months(Months::new(months.saturating_sub(1)))
}

struct StaleServiceWip;

impl SignalSource for StaleServiceWip {
    fn meta(&self) -> SignalMeta {
        SignalMeta::new(
            STALE_SERVICE_WIP,
            "Незавершене виробництво без руху",
            "Послуги чи проєкти, витрати яких лишаються на рахунку 23 без нових витрат і без \
             доходу понад 3 місяці. Якщо відшкодування витрат не очікується, вони — витрати \
             періоду (НП(С)БО 15 п. 14): оформіть інвентаризацію незавершених послуг з позначкою \
             «Відшкодування не очікується»",
            SUBJECTS,
        )
        .task("Перевірити незавершене виробництво")
        .place(Section::Closing, 50)
        .today()
        .heavy()
    }

    fn count(&self, ctx: &ReviewCtx<'_>, scope: &SignalScope) -> Result<SignalValue> {
        let read = ctx.read();
        let month = Period::of(scope.today);
        let none = || {
            SignalValue::new(
                0,
                String::new(),
                Severity::Warning,
                Target::Closing {
                    period: Some(month.prev()),
                    year: None,
                },
            )
        };
        if overhead_distributed_elsewhere(&read, &scope.org, scope.today)? {
            return Ok(none());
        }
        let months = STALE_MONTHS.get(&read)?.get();
        let Some(before) = moving_since(month, months) else {
            return Ok(none());
        };
        let moves = movements(&read, &scope.org, scope.today)?;
        let names = read.names();
        let mut stale: Vec<(String, Amount, Option<Date>)> = Vec::new();
        for (key, rows) in balances(&read, &scope.org, MomentBound::end_of_day(scope.today))? {
            let Some(item) = key.item() else { continue };
            let balance = net_of(&rows);
            let last = moves.by_key.get(&key).and_then(|m| m.last_month);
            if balance.is_positive() && last.is_some_and(|l| l < before) {
                stale.push((names.opt(Some(item)), balance, last));
            }
        }
        if stale.is_empty() {
            return Ok(none());
        }
        stale.sort_by_key(|(_, _, last)| *last);
        let shown: Vec<String> = stale
            .iter()
            .take(NAMED)
            .map(|(name, amount, _)| format!("«{name}» {}", money(*amount)))
            .collect();
        let text = if stale.len() > NAMED {
            format!(
                "Без руху понад {} — {}: {}…",
                month_words(months)?,
                kernel::words::counted(stale.len(), ["об'єкт", "об'єкти", "об'єктів"]),
                shown.join(", ")
            )
        } else {
            format!(
                "Без руху понад {}: {}",
                month_words(months)?,
                shown.join(", ")
            )
        };
        let count = u32::try_from(stale.len()).map_err(Error::internal)?;
        let mut v = SignalValue::new(
            count,
            text,
            Severity::Warning,
            Target::Closing {
                period: Some(month.prev()),
                year: None,
            },
        );
        if let Some(last) = stale.first().and_then(|(_, _, l)| *l) {
            v = v.date(last);
        }
        Ok(v)
    }
}

pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.settings(SETTING_DEFS);
    m.signals(StaleServiceWip);
}
