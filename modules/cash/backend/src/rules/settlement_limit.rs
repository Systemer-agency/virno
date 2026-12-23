//! `cash.settlement_limit` (template Т4 `Bounded`, a document rule): the cash settlements with one
//! counterparty in one direction during a day are not above the limit. The key is (контрагент,
//! день, напрям).
//!
//! **Basis.** Положення НБУ № 148 розд. II п. 6: during one day an enterprise settles in cash up to
//! 10 000 грн inclusive with another business and up to 50 000 грн inclusive with an individual, by
//! one or several payment documents; п. 8 lists the settlements the limits do not apply to (the
//! budgets and the funds, wages, the cash of a business trip). The limits are the regulatory
//! parameters `cash.limit_business` / `cash.limit_individual` with their dates
//! ([`crate::domain::limits`]). What is counted is in [`crate::queries::limits`]: the cash orders
//! of hryvnia desks with a settlement operation and the rows of advance reports paid to suppliers
//! in cash, but not the rows of a trip report.
//!
//! **What is judged.** A posted cash order or advance report: the day totals that its own cash
//! payments take part in. The excess is attributed to the document that completes it (the last of
//! the day in moment order), so one excess is one finding. It is a warning (`Cm·Warn`), because the
//! fact has to be recorded (Закон № 996-XIV ст. 9 ч. 1): the document posts and the finding goes to
//! `led_core_integrity_findings`; the closing step `cash.control` shows the findings of its month.
//! The policy option `cash.cashLimitControl = ERROR` rejects the document itself (1001); the option
//! `OFF` hides the warning of the document form, not the rule.
//!
//! **The setting.** The rows of advance reports count for a day when the report is dated within the
//! window of the setting `cash.advance_report_window_days` after that day, whichever document is
//! judged ([`crate::queries::limits`]); a finding names the setting and its value
//! (`details.settings`, a `SETTING` source of the trace, and its cause).

use std::collections::BTreeMap;
use std::rc::Rc;

use engine::invariants::templates::bounded::{Key, Scope};
use engine::invariants::{Aggregate, Bound, BoundBreach, Bounded, CheckCtx};
use engine::prelude::*;
use engine::{Basis, Cost, Finding, Gate, Level, Outcome, RuleMeta};

use super::{NBU148, SINCE};
use crate::documents::{CASH_EXPENSE, CASH_RECEIPT};
use crate::domain::limits::{Excess, excess_text};
use crate::model::ops::Direction;
use crate::model::settings::ADVANCE_REPORT_WINDOW_DAYS;
use kernel::trace::Source;

/// Code of the rule.
pub const CODE: &str = "cash.settlement_limit";

/// The excesses a document completes (once per document and check).
fn completed(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<Rc<Vec<Excess>>> {
    let Scope::Document { doc } = scope else {
        return Ok(Rc::new(Vec::new()));
    };
    let id = doc.id;
    let found = ctx.shared_typed(&format!("{CODE}:{id}"), || {
        let run = || -> Result<Vec<Excess>> {
            let Some(document) = ctx.read.document_opt(&id)? else {
                return Ok(Vec::new());
            };
            if document.status != DocStatus::Posted || document.deletion_mark {
                return Ok(Vec::new());
            }
            Ok(
                crate::queries::limits::document_excesses(&ctx.read, &document)?
                    .into_iter()
                    .filter(|e| e.documents.last() == Some(&id))
                    .collect(),
            )
        };
        // The error as it was (not its text made internal).
        run()
    });
    match found.as_ref() {
        Ok(list) => Ok(Rc::new(list.clone())),
        Err(e) => Err(e.clone()),
    }
}

/// The key of an excess: the counterparty, the day, the direction.
fn key_of(e: &Excess) -> Key {
    vec![
        e.counterparty.to_string(),
        e.date.to_string(),
        match e.direction {
            Direction::In => "IN".into(),
            Direction::Out => "OUT".into(),
        },
    ]
}

fn totals(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(completed(ctx, scope)?
        .iter()
        .map(|e| (key_of(e), e.total.decimal()))
        .collect())
}

fn limits(ctx: &CheckCtx<'_>, scope: &Scope<'_>) -> Result<BTreeMap<Key, Decimal>> {
    Ok(completed(ctx, scope)?
        .iter()
        .map(|e| (key_of(e), e.limit.decimal()))
        .collect())
}

/// The same text as the warning of the document («Розрахунки готівкою з … за … (отримано): …»).
fn message(b: &BoundBreach<'_>) -> String {
    // saturate: a part of the key that the breakdown does not have is blank
    let part = |i: usize| b.key.get(i).map(|k| k.value.clone()).unwrap_or_default();
    // saturate: a part of the key that the breakdown does not have is blank
    let name = b.key.first().map(|k| k.name.clone()).unwrap_or_default();
    // The key as the rule wrote it: a part that is not a date is shown as is.
    let day = part(1);
    let date = day
        .parse::<Date>()
        .map_or_else(|_| day.clone(), kernel::format_date_ua);
    let direction = if part(2) == "OUT" {
        Direction::Out
    } else {
        Direction::In
    };
    excess_text(
        &name,
        &date,
        direction,
        Amount::new(b.subject.decimal()),
        Amount::new(b.limit.decimal()),
    )
}

/// The setting the search of the advance reports follows, with its value.
fn settings(ctx: &CheckCtx<'_>, _scope: &Scope<'_>) -> Result<Vec<Source>> {
    Ok(vec![ADVANCE_REPORT_WINDOW_DAYS.sourced(&ctx.read)?.1])
}

/// The cause with the window the advance reports were searched in.
fn cause_with_window(cause: Option<String>, b: &BoundBreach<'_>) -> Option<String> {
    let def = ADVANCE_REPORT_WINDOW_DAYS.def();
    let days = b.settings.iter().find_map(|s| {
        if let Source::Setting { code, value } = s
            && code == def.code
        {
            Some(value.clone())
        } else {
            None
        }
    });
    match (cause, days) {
        (Some(cause), Some(days)) => Some(format!(
            "{cause}. Авансові звіти з оплатами дня враховано, якщо їх складено протягом вікна пошуку після нього (налаштування «{}»: {days})",
            def.label
        )),
        (cause, _) => cause,
    }
}

/// Adds the key (контрагент, день, напрям), the figures under their names and the window of the
/// search to the finding.
fn finish(mut f: Finding, b: &BoundBreach<'_>) -> Finding {
    f.cause = cause_with_window(f.cause.take(), b);
    // saturate: a part of the key that the breakdown does not have is blank
    let part = |i: usize| b.key.get(i).map(|k| k.value.clone()).unwrap_or_default();
    let key = json!({"counterparty": part(0), "date": part(1), "direction": part(2)});
    f.key(key.clone()).details(json!({
        "key": key,
        "total": Amount::new(b.subject.decimal()),
        "limit": Amount::new(b.limit.decimal()),
        "excess": Amount::new(b.excess.decimal()),
    }))
}

fn meta(m: RuleMeta) -> RuleMeta {
    m.norm(Basis::verified(
        "Положення НБУ № 148",
        "розд. II п. 6, 8",
        NBU148.0,
        NBU148.1,
        NBU148.2,
    ))
    .area("cash")
    .level(Level::L2)
    .gate(Gate::Commit)
    .outcome(Outcome::Warn)
    .since(SINCE)
    .cost(Cost::PerRecorder)
    .registers(&["cash", "accountable"])
    .legal_paths(&[CASH_RECEIPT.code, CASH_EXPENSE.code, "cash.advance_report"])
}

/// The rule declaration (see the module documentation).
pub const SETTLEMENT_LIMIT: Bounded = Bounded::per_document(
    CODE,
    "Розрахунки готівкою з контрагентом протягом дня не перевищують граничної суми",
    "Положення НБУ № 148 розд. II п. 6 (10 000 грн між суб'єктами господарювання, 50 000 грн з фізичною особою протягом дня за одним або кількома документами), п. 8 (на що обмеження не поширюються)",
)
.bounds(&[Bound::at_most(Aggregate::Custom(totals), Aggregate::Custom(limits))
    .named("розрахунки готівкою", "гранична сума")])
.message(message)
.cause("Розрахунки готівкою з одним контрагентом протягом дня (одним або кількома документами) перевищили граничну суму: 10 000 грн із суб'єктом господарювання, 50 000 грн із фізичною особою")
.fix("Проведіть суму понад граничну безготівково; санкцій за порушення граничної суми програма не рахує")
.finish(finish)
.settings(settings)
.meta(meta);
