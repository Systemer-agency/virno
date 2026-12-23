//! Rules checked when an entry is written that depend on the chart of accounts (the ceiling of the
//! core and the allocation). They are registered with the platform's write API
//! ([`crate::platform::ledger::entry_rules`]) and checked again over the database by
//! [`super::rules`]:
//!
//! * `engine.analytics_ceiling`: a cost object only on a side of the `CostObject` ceiling, in
//!   `origin_carrier` only with an `origin_account` of that ceiling (the function account of class
//!   8 or the replaced account of a prior-year correction);
//! * `engine.dims_only_on_dimension_accounts`: a set of dimensions only on a side of the
//!   `CostObject` and `Dimensions` ceilings; `origin_dims` only with a function account of those
//!   ceilings, never in a correction of prior years (the core builds the sets, so a wrong one is a
//!   defect);
//! * `engine.allocation_kind`: `ALLOCATION` ⇔ the same account 23 or 24 on both sides with
//!   different keys (НП(С)БО 16 п. 13, 16);
//! * `engine.prior_year_correction_kind`: `PRIOR_YEAR_CORRECTION` ⇒ 44x against an account of
//!   classes 1–6, with the replaced account of class 7 or 9 (required when the other side has the
//!   `CostObject` ceiling), by an accounting note (a manual operation); an entry between an account
//!   of the `CostObject` ceiling and 44x without the kind is rejected (Інструкція № 291, рах. 44;
//!   НП(С)БО 6 п. 4).

use super::ceiling::{Ceiling, ceiling, cost_object_accounts_text, dimension_accounts_text};
use crate::accounting::chart::acc;
use crate::app::CoreBuilder;
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::gl::{EntryKind, GlEntry};
use crate::platform::analytics::rules::{
    ALLOCATION_KIND, ANALYTICS_CEILING, DIMS_ONLY_ON_DIMENSION_ACCOUNTS, PRIOR_YEAR_CORRECTION_KIND,
};
use crate::platform::ledger::accounts::Chart;
use crate::platform::ledger::entry_rules::{Blame, EntryCheck, EntryProblem, EntryRuleExt};
use crate::platform::typed::Account;

/// Registers the rules with the write API.
pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.app().entry_rule(judge);
}

/// The document type of an accounting note: the manual operation (its print form is
/// «Бухгалтерська довідка»).
fn is_note(ctx: &ReadCtx<'_>, recorder: &kernel::Id) -> Result<bool> {
    Ok(ctx.document_type_of(recorder)?.as_deref()
        == Some(<crate::accounting::docs::ManualOperation as crate::typed::Kind>::CODE))
}

/// The rules of an entry (see the module doc).
fn judge(ctx: &ReadCtx<'_>, check: &EntryCheck<'_>, e: &GlEntry) -> Result<Vec<EntryProblem>> {
    let mut out = Vec::new();
    if let Some((text, sides)) = carrier_problem(check.chart, e) {
        out.push(EntryProblem {
            rule: ANALYTICS_CEILING,
            text,
            sides,
            blame: Blame::Writer,
        });
    }
    if let Some((text, sides)) = dims_problem(check.chart, e) {
        out.push(EntryProblem {
            rule: DIMS_ONLY_ON_DIMENSION_ACCOUNTS,
            text,
            sides,
            blame: Blame::Core,
        });
    }
    if let Some(text) = allocation_problem(check.chart, e) {
        out.push(EntryProblem {
            rule: ALLOCATION_KIND,
            text,
            sides: Vec::new(),
            blame: Blame::Writer,
        });
    }
    let note =
        e.kind == Some(EntryKind::PriorYearCorrection) && is_note(ctx, &check.recorder.id())?;
    if let Some(text) = correction_problem(check.chart, e, note) {
        out.push(EntryProblem {
            rule: PRIOR_YEAR_CORRECTION_KIND,
            text,
            sides: Vec::new(),
            blame: Blame::Writer,
        });
    }
    Ok(out)
}

/// `engine.analytics_ceiling`: what is wrong and the sides.
pub(crate) fn carrier_problem(chart: &Chart, e: &GlEntry) -> Option<(String, Vec<String>)> {
    let mut wrong: Vec<String> = Vec::new();
    for (side, account, carrier) in [("Дт", &e.dr, e.dr_carrier), ("Кт", &e.cr, e.cr_carrier)] {
        if carrier.is_some() && !ceiling(chart, account.code()).cost_object() {
            wrong.push(format!("{side} {}", account.code()));
        }
    }
    if let Some(o) = &e.origin
        && o.carrier.is_some()
        && !ceiling(chart, o.account.code()).cost_object()
    {
        wrong.push(format!(
            "рахунок {}, який заміщує проводка",
            o.account.code()
        ));
    }
    (!wrong.is_empty()).then(|| {
        (
            format!(
                "об'єкт витрат не ставиться на {} — лише на рахунки {} (НП(С)БО 16 п. 7, 17); на інших рахунках проєкт чи замовлення — лише значення аналітики",
                wrong.join(", "),
                cost_object_accounts_text()
            ),
            wrong,
        )
    })
}

/// `engine.dims_only_on_dimension_accounts`: what is wrong and the sides.
pub(crate) fn dims_problem(chart: &Chart, e: &GlEntry) -> Option<(String, Vec<String>)> {
    let mut wrong: Vec<String> = Vec::new();
    for (side, account, dims) in [("Дт", &e.dr, e.dr_dims), ("Кт", &e.cr, e.cr_dims)] {
        if dims.is_some() && !ceiling(chart, account.code()).dimensions() {
            wrong.push(format!("{side} {}", account.code()));
        }
    }
    if let Some(o) = &e.origin
        && o.dims.is_some()
        && (!ceiling(chart, o.account.code()).dimensions()
            || e.kind == Some(EntryKind::PriorYearCorrection))
    {
        wrong.push(format!(
            "рахунок {}, який заміщує проводка",
            o.account.code()
        ));
    }
    (!wrong.is_empty()).then(|| {
        (
            format!(
                "аналітика R не ставиться на {} — лише на рахунки {} (на рахунках розрахунків і запасів похідне значення виводить читання, Закон № 996-XIV ст. 9 ч. 3)",
                wrong.join(", "),
                dimension_accounts_text()
            ),
            wrong,
        )
    })
}

/// `engine.allocation_kind` of an entry: what is wrong, without the title of the entry.
pub(crate) fn allocation_problem(chart: &Chart, e: &GlEntry) -> Option<String> {
    let wip = [acc::PRODUCTION.any(), acc::PRODUCTION_DEFECTS.any()];
    let same_wip = !e.dr.is_empty()
        && e.dr == e.cr
        && wip.iter().any(|a| chart.is_under(e.dr.code(), a.code()));
    let keys_differ = (&e.dr_sub, e.dr_carrier, e.dr_dims) != (&e.cr_sub, e.cr_carrier, e.cr_dims);
    let allocation = e.kind == Some(EntryKind::Allocation);
    if allocation == (same_wip && keys_differ) {
        return None;
    }
    Some(if allocation {
        "внутрішній оборот розподілу — лише між різними об'єктами (ключами) того самого рахунку 23 чи 24".to_string()
    } else {
        format!(
            "перенесення витрат між об'єктами рахунку {} — внутрішній оборот: позначте проводку видом «внутрішній оборот розподілу» (НП(С)БО 16 п. 13, 16)",
            e.dr.code()
        )
    })
}

/// `engine.prior_year_correction_kind` for one entry (`note`: the recorder is an accounting note):
/// what is wrong, without the title of the entry.
pub(crate) fn correction_problem(chart: &Chart, e: &GlEntry, note: bool) -> Option<String> {
    let side_44 =
        |a: &Account| !a.is_empty() && chart.is_under(a.code(), acc::RETAINED_EARNINGS.code());
    let class_of = |a: &Account| a.code().chars().next().and_then(|c| c.to_digit(10));
    if e.kind != Some(EntryKind::PriorYearCorrection) {
        let cost_object = |a: &Account| ceiling(chart, a.code()) == Ceiling::CostObject;
        return ((cost_object(&e.dr) && side_44(&e.cr)) || (cost_object(&e.cr) && side_44(&e.dr)))
            .then(|| "проводка між рахунком об'єкта витрат і рахунком 44 — виправлення помилки минулих років: позначте її цим видом і вкажіть рахунок минулого року, який вона заміщує (НП(С)БО 6 п. 4)".to_string());
    }
    let (other, ok_sides) = match (side_44(&e.dr), side_44(&e.cr)) {
        (true, false) => (&e.cr, true),
        (false, true) => (&e.dr, true),
        _ => (&e.dr, false),
    };
    let replaced = match e.origin.as_ref() {
        Some(o) => class_of(&o.account).is_some_and(|c| c == 7 || c == 9),
        None => ceiling(chart, other.code()) != Ceiling::CostObject,
    };
    if !ok_sides || !class_of(other).is_some_and(|c| (1..=6).contains(&c)) {
        Some("виправлення помилки минулих років — кореспонденція рахунку 44 з рахунком класів 1–6 (Інструкція № 291, рах. 44; НП(С)БО 6 п. 4)".to_string())
    } else if !replaced {
        Some("виправлення доходу чи собівартості об'єкта витрат минулого року називає рахунок минулого року (класу 7 чи 9), який заміщує сторона 44".to_string())
    } else if !note {
        Some(
            "виправлення помилки минулих років записує бухгалтерська довідка (ручна операція)"
                .to_string(),
        )
    } else {
        None
    }
}

/// Problems with the kinds of `org`'s entries dated within `[from, to]` (the database check):
/// `(rule, recorder, date, text)`.
pub(crate) fn kind_findings(
    ctx: &ReadCtx<'_>,
    org: &kernel::Id,
    from: Option<chrono::NaiveDate>,
    to: Option<chrono::NaiveDate>,
) -> Result<Vec<(&'static str, kernel::Id, chrono::NaiveDate, String)>> {
    let chart = ctx.chart()?;
    let entries = crate::platform::ledger::gl::kind_candidates(
        ctx,
        org,
        from,
        to,
        acc::RETAINED_EARNINGS.code(),
    )?;
    let mut notes: std::collections::HashMap<kernel::Id, bool> = std::collections::HashMap::new();
    let mut out = Vec::new();
    for s in entries {
        let e = &s.entry;
        let title = format!(
            "Проводка Дт {} Кт {} ({})",
            if e.dr.is_empty() { "—" } else { e.dr.code() },
            if e.cr.is_empty() { "—" } else { e.cr.code() },
            kernel::format_date_ua(s.moment.date)
        );
        if let Some(why) = allocation_problem(&chart, e) {
            out.push((
                ALLOCATION_KIND,
                s.recorder_id,
                s.moment.date,
                format!("{title}: {why}"),
            ));
        }
        let note = if e.kind == Some(EntryKind::PriorYearCorrection) {
            match notes.get(&s.recorder_id) {
                Some(n) => *n,
                None => {
                    let n = is_note(ctx, &s.recorder_id)?;
                    notes.insert(s.recorder_id, n);
                    n
                }
            }
        } else {
            false
        };
        if let Some(why) = correction_problem(&chart, e, note) {
            out.push((
                PRIOR_YEAR_CORRECTION_KIND,
                s.recorder_id,
                s.moment.date,
                format!("{title}: {why}"),
            ));
        }
    }
    Ok(out)
}
