//! The closed months that a change to a norm's versions touches. This covers the trial write and
//! the confirmation of every write to the accountant's layer (`norms.versions.set`,
//! `norms.versions.withdraw`, `norms.versions.acceptBuiltin`, `norms.series.import`):
//!
//! * **which months**: a closed month whose stamp names the norm (it used it) and where the change
//!   alters the state of the norm at the month's end ([`ReadCtx::norm_stamp`]) on a date the month
//!   read it on (`led_core_norm_usage`: values, not versions). The month then becomes «потребує
//!   перезакриття», or current again when the change returns the norm to the values the month was
//!   closed with (`restored`). This is the same comparison as `closing::staleness`
//!   (`norm_usage::changes`), for one norm, before and after the write in the transaction of the
//!   call;
//! * **the trial** (`trial: true`): the write runs in a dry run that is rolled back, and the answer
//!   names the months by organization and the warning the dialog shows before the write;
//! * **the write** that touches closed months needs `special:norm_closed_period` («Версія норми в
//!   закритому періоді», in the brick `period_closing`) in addition to `special:setup`. Without it,
//!   the rejection 1007 names the months (`data.months`); with it but without
//!   `confirmClosedMonths: true`, the rejection 1006 `CLOSED_MONTHS` names them too. The call's
//!   transaction rolls the write back.

use kernel::{Id, Period};
use serde::Serialize;

use crate::codes::CodeEnum;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::error::{Error, Result};
use crate::platform::access::{NORM_CLOSED_PERIOD, Perm, PermCode, SETUP};
use crate::platform::closing::ClosingState;
use crate::platform::ledger::norm_usage::{NormReads, NormStamp, changes};

/// The closed months of one organization a change of a norm touches.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClosedMonthsOfOrg {
    pub org: Id,
    /// The organization's name (empty if its card no longer exists).
    pub org_name: String,
    /// The months that will need re-closing («потребує перезакриття»).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub periods: Vec<Period>,
    /// The months that become current again: the change returns the norm to its state when they
    /// were closed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub restored: Vec<Period>,
}

/// The result of a write to the accountant's layer.
#[derive(Debug, Clone, PartialEq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NormWriteResult {
    /// Whether the change is saved (`false` for a trial, which saves nothing).
    pub ok: bool,
    /// Whether this is the answer of a trial.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub trial: bool,
    /// The closed months the change touches, by organization.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub closed_months: Vec<ClosedMonthsOfOrg>,
    /// The warning for the dialog before the write («Після збереження «потребує перезакриття»: …»)
    /// as a catalogue notice (`engine.norm_change_touches_closed_months`), with its code, its
    /// action and the confirmation the write needs (`confirmClosedMonths`); empty if no closed
    /// month is touched.
    #[serde(skip_serializing_if = "crate::notice::Notices::is_empty")]
    pub notices: crate::notice::Notices,
    /// The caller may write a change that touches closed months (`special:norm_closed_period`).
    pub may_touch_closed: bool,
    /// Why the change cannot be saved: the text of the 1007 rejection the write would get, because
    /// it touches closed months and the caller lacks `special:norm_closed_period`. The trial dialog
    /// shows it under the disabled write button.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
}

/// How a write to the accountant's layer runs.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct WriteMode {
    /// Only show the closed months: the write is rolled back.
    pub trial: bool,
    /// The accountant confirmed the closed months of the warning.
    pub confirm: bool,
}

/// A closed month that used the norm: its stored state of the norm, the state before the write
/// and the dates the month read the norm on.
struct Month {
    org: Id,
    period: Period,
    stored: NormStamp,
    before: NormStamp,
    reads: NormReads,
}

/// The closed months that used a norm, with its state before a write.
pub(crate) struct ClosedMonths {
    code: String,
    months: Vec<Month>,
}

impl ClosedMonths {
    /// Before the write of a version of the norm `code`.
    pub(crate) fn before(ctx: &ReadCtx<'_>, code: &str) -> Result<ClosedMonths> {
        let code = code.trim().to_string();
        let mut months = Vec::new();
        let mut stmt = ctx.conn().prepare_cached(
            "SELECT org_id, period, norms FROM pri_core_closing_periods
             WHERE state = ?1 AND norms IS NOT NULL ORDER BY org_id, period",
        )?;
        let rows = stmt.query_map([ClosingState::Closed.sql()], |r| {
            Ok((
                r.get::<_, Id>(0)?,
                r.get::<_, Period>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (org, period, norms) = row?;
            let mut stamp: NormStamp = serde_json::from_str(&norms)?;
            if let Some(stored) = stamp.0.remove(&code) {
                let before = ctx.norm_stamp(std::slice::from_ref(&code), period.last_day())?;
                let reads = ctx
                    .norm_reads(&org, period)?
                    .into_iter()
                    .filter(|(c, _)| *c == code)
                    .collect();
                months.push(Month {
                    org,
                    period,
                    stored: NormStamp([(code.clone(), stored)].into_iter().collect()),
                    before,
                    reads,
                });
            }
        }
        Ok(ClosedMonths { code, months })
    }

    /// After the write: the months whose norm state it changed, by organization.
    pub(crate) fn touched(&self, ctx: &ReadCtx<'_>) -> Result<Vec<ClosedMonthsOfOrg>> {
        let mut out: Vec<ClosedMonthsOfOrg> = Vec::new();
        for m in &self.months {
            let now = ctx.norm_stamp(std::slice::from_ref(&self.code), m.period.last_day())?;
            if changes(&m.before, &now, &m.reads, m.period.last_day()).is_empty() {
                continue;
            }
            let restored = changes(&m.stored, &now, &m.reads, m.period.last_day()).is_empty();
            let at = match out.iter().position(|o| o.org == m.org) {
                Some(i) => i,
                None => {
                    let org_name = match ctx.catalog_item_opt(&m.org)? {
                        Some(o) => o.name,
                        None => String::new(),
                    };
                    out.push(ClosedMonthsOfOrg {
                        org: m.org,
                        org_name,
                        periods: Vec::new(),
                        restored: Vec::new(),
                    });
                    out.len() - 1
                }
            };
            if restored {
                out[at].restored.push(m.period);
            } else {
                out[at].periods.push(m.period);
            }
        }
        Ok(out)
    }
}

crate::receipt! {
    /// One organization's closed months that a write to the accountant's layer touched
    /// ([`NormWritten`]).
    pub struct TouchedMonths {
        pub org: Id,
        pub periods: Vec<Period>,
        pub restored: Vec<Period>,
    }
}

crate::receipt! {
    /// What a write to the accountant's layer did: a trial or a write, whether the caller may touch
    /// closed months, and the closed months it touched. These are computed against the state before
    /// the write, which is gone after the commit. [`norm_answer`] builds the answer from it.
    pub struct NormWritten {
        pub trial: bool,
        pub may_touch_closed: bool,
        pub closed_months: Vec<TouchedMonths>,
    }
}

/// Runs `write` (a change to the versions of norm `code` in the accountant's layer) according to
/// `mode` (see the module doc): a trial, or a write that checks the closed months it touches.
/// Returns the receipt and what `write` returned.
pub(crate) fn write_checked<'a, T>(
    ctx: &mut WriteCtx<'a>,
    code: &str,
    method: &str,
    mode: WriteMode,
    write: impl FnOnce(&mut WriteCtx<'a>) -> Result<T>,
) -> Result<(NormWritten, T)> {
    let probe = ClosedMonths::before(ctx, code)?;
    let may_touch_closed = ctx.access().can(Perm::special(&NORM_CLOSED_PERIOD));
    let (written, months) = if mode.trial {
        ctx.probe(|c| {
            let written = write(c)?;
            Ok((written, probe.touched(c)?))
        })?
    } else {
        let written = write(ctx)?;
        (written, probe.touched(ctx)?)
    };
    if !mode.trial && !months.is_empty() {
        let data = months_data(&months);
        if !may_touch_closed {
            let mut err = refusal(ctx.access(), method, &months);
            if let Error::Auth {
                data: Some(data_of),
                ..
            } = &mut err
            {
                data_of["months"] = data;
            }
            return Err(err);
        }
        if !mode.confirm {
            return Err(Error::refused(
                format!(
                    "{} Підтвердьте запис, щоб зберегти зміну",
                    touch_text(&months)
                ),
                serde_json::json!({"kind": "CLOSED_MONTHS", "months": data}),
            ));
        }
    }
    Ok((
        NormWritten {
            trial: mode.trial,
            may_touch_closed,
            closed_months: months
                .into_iter()
                .map(|o| TouchedMonths {
                    org: o.org,
                    periods: o.periods,
                    restored: o.restored,
                })
                .collect(),
        },
        written,
    ))
}

/// Builds the answer of `method`'s write to the accountant's layer from its receipt; the
/// organization names, the warning and the rejection reason are read after the commit.
pub(crate) fn norm_answer(
    ctx: &dyn crate::InteractiveReads,
    method: &str,
    done: &NormWritten,
) -> Result<NormWriteResult> {
    let mut months = Vec::with_capacity(done.closed_months.len());
    for o in &done.closed_months {
        let org_name = match ctx.catalog_item_opt(&o.org)? {
            Some(item) => item.name,
            None => String::new(),
        };
        months.push(ClosedMonthsOfOrg {
            org: o.org,
            org_name,
            periods: o.periods.clone(),
            restored: o.restored.clone(),
        });
    }
    let reason = (!done.may_touch_closed && !months.is_empty())
        .then(|| message_of(refusal(ctx.access(), method, &months)));
    let notices = warning_text(&months)
        .map(|w| {
            crate::platform::notice::Notice::new(
                crate::platform::notices::PlatformNotice::NormChangeTouchesClosedMonths,
                w,
            )
        })
        .into_iter()
        .collect();
    Ok(NormWriteResult {
        ok: !done.trial,
        trial: done.trial,
        notices,
        closed_months: months,
        may_touch_closed: done.may_touch_closed,
        reason,
    })
}

/// The refusal 1007 of a write of `method` that touches the closed `months` without
/// `special:norm_closed_period`.
fn refusal(
    access: &crate::platform::access::AccessView,
    method: &str,
    months: &[ClosedMonthsOfOrg],
) -> Error {
    crate::platform::api::access::refusal::no_permission_because(
        access,
        Some(method),
        &PermCode::from(Perm::special(&NORM_CLOSED_PERIOD)),
        // The rejection message adds its own full stop after the sentence.
        touch_text(months).trim_end_matches('.'),
    )
}

/// The text of a rejection shown to the accountant.
fn message_of(err: Error) -> String {
    if let Error::Auth { message, .. } = err {
        message
    } else {
        err.to_string()
    }
}

/// Why the caller cannot change norm versions (writes need `special:setup`): the text of the 1007
/// rejection of `method`, used as the reason on the disabled actions of `norms.list` and
/// `norms.versions.list` (`availableActions`). `None` if the caller may.
pub(crate) fn write_refusal(ctx: &dyn crate::InteractiveReads, method: &str) -> Option<String> {
    if ctx.access().can(Perm::special(&SETUP)) {
        return None;
    }
    Some(message_of(
        crate::platform::api::access::refusal::no_permission(
            ctx.access(),
            Some(method),
            Some(&PermCode::from(Perm::special(&SETUP))),
        ),
    ))
}

/// `[{org, period, restored?}]` of the refusals.
fn months_data(months: &[ClosedMonthsOfOrg]) -> serde_json::Value {
    let mut out = Vec::new();
    for o in months {
        for p in &o.periods {
            out.push(serde_json::json!({"org": o.org.to_string(), "period": p.to_string()}));
        }
        for p in &o.restored {
            out.push(
                serde_json::json!({"org": o.org.to_string(), "period": p.to_string(),
                                        "restored": true}),
            );
        }
    }
    serde_json::Value::Array(out)
}

/// Formats an organization's months as «ТОВ «…» — березень–жовтень 2026» (with the name as on its
/// card).
fn org_text(o: &ClosedMonthsOfOrg, periods: &[Period]) -> String {
    if o.org_name.is_empty() {
        months_text(periods)
    } else {
        format!("{} — {}", o.org_name, months_text(periods))
    }
}

/// The text of the refusals: which months will need re-closing and which become current again.
fn touch_text(months: &[ClosedMonthsOfOrg]) -> String {
    let stale: Vec<String> = months
        .iter()
        .filter(|o| !o.periods.is_empty())
        .map(|o| org_text(o, &o.periods))
        .collect();
    let restored: Vec<String> = months
        .iter()
        .filter(|o| !o.restored.is_empty())
        .map(|o| org_text(o, &o.restored))
        .collect();
    let mut parts = Vec::new();
    if !stale.is_empty() {
        parts.push(format!(
            "Версія зачіпає закриті місяці, які потребуватимуть перезакриття: {}.",
            stale.join("; ")
        ));
    }
    if !restored.is_empty() {
        parts.push(format!(
            "Зміна повертає норму до стану, з яким закрито місяці: {} — вони знову стануть \
             закритими без перезакриття.",
            restored.join("; ")
        ));
    }
    parts.join(" ")
}

/// The warning of the dialog before the write: «Після збереження «потребує перезакриття»: ТОВ «…» —
/// березень–жовтень 2026; …»; `None` if no closed month is touched.
fn warning_text(months: &[ClosedMonthsOfOrg]) -> Option<String> {
    (!months.is_empty()).then(|| {
        let stale: Vec<String> = months
            .iter()
            .filter(|o| !o.periods.is_empty())
            .map(|o| org_text(o, &o.periods))
            .collect();
        let restored: Vec<String> = months
            .iter()
            .filter(|o| !o.restored.is_empty())
            .map(|o| org_text(o, &o.restored))
            .collect();
        let mut parts = Vec::new();
        if !stale.is_empty() {
            parts.push(format!(
                "Після збереження «потребує перезакриття»: {}",
                stale.join("; ")
            ));
        }
        if !restored.is_empty() {
            // With only restored months, the warning opens with a full sentence.
            let lead = if stale.is_empty() {
                "Після збереження знову закриті"
            } else {
                "знову закриті"
            };
            parts.push(format!("{lead} без перезакриття: {}", restored.join("; ")));
        }
        parts.join("; ")
    })
}

/// Months as the accountant reads them: runs of consecutive months become ranges («березень 2026»,
/// «березень–жовтень 2026», «листопад 2025 – лютий 2026»), joined by «, ».
pub(crate) fn months_text(periods: &[Period]) -> String {
    let mut sorted = periods.to_vec();
    sorted.sort();
    sorted.dedup();
    let mut runs: Vec<(Period, Period)> = Vec::new();
    for p in sorted {
        match runs.last_mut() {
            Some((_, last)) if last.next() == p => *last = p,
            _ => runs.push((p, p)),
        }
    }
    runs.iter()
        .map(|(from, to)| {
            if from == to {
                from.label_ua()
            } else if from.year() == to.year() {
                format!("{}–{}", from.month_of().label_ua(), to.label_ua())
            } else {
                format!("{} – {}", from.label_ua(), to.label_ua())
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Period {
        s.parse().unwrap()
    }

    #[test]
    fn months_are_written_as_ranges() {
        assert_eq!(months_text(&[p("2026-03")]), "березень 2026");
        assert_eq!(
            months_text(&[p("2026-05"), p("2026-03"), p("2026-04"), p("2026-10")]),
            "березень–травень 2026, жовтень 2026"
        );
        assert_eq!(
            months_text(&[p("2025-11"), p("2025-12"), p("2026-01"), p("2026-02")]),
            "листопад 2025 – лютий 2026"
        );
    }
}
