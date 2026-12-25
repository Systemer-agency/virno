//! Named causes of the re-closing of a closed month: what changed since the month was closed («що,
//! ким, коли»), so that the impact report says «Курс EUR на 31.12.2026: 49,1800 → 49,2180 (Іван
//! Петренко, 05.01.2027)» instead of «змінилися дані місяця».
//!
//! The causes are read from what the month keeps and from the journal of changes after the record
//! of its closing (`pri_core_audit_entries` after the month's `CLOSE_MONTH` or `TRIAL_KEPT` entry:
//! a trial re-closing ([`super::trial`]) that found the closing unchanged moves the baseline):
//!
//! * a version of a closing step that the month was closed by changed ([`Staleness::steps`]);
//! * a norm that the month read changed its value on a date the month read it on
//!   ([`Staleness::norms`]);
//! * the inputs changed ([`Staleness::inputs`]): the exchange rates on a date up to the end of the
//!   month, the accounting policy from a date up to it, a `closing_input` field of the organization
//!   card (the classes of `#[field(…)]`, `App::card_field_classes`), the documents of the
//!   organization dated up to it that were posted, reposted, unposted or marked for deletion.
//!
//! A change of the inputs that the journal does not name (a table of a module, a write outside the
//! program) is a cause too ([`ChangedInput::Unattributed`]): a month that «потребує перезакриття»
//! never goes without a cause.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use kernel::{Id, Period};
use rusqlite::OptionalExtension;
use serde_json::Value;

use super::fingerprint::{ChangedInput, RecloseCause, Staleness};
use crate::ctx::ReadCtx;
use crate::error::Result;
use crate::platform::ledger::info::EXCHANGE_RATES;
use crate::platform::sql::{Sql, SqlParams};

/// The number of documents named one by one; the month's other documents are given as a count.
const MAX_DOCUMENTS: usize = 10;

/// The register of the accounting policy as a cause names it.
pub const ACCOUNTING_POLICY: &str = "accounting_policy";

/// Where the journal of changes of a month begins: after the record of its closing (or of the trial
/// re-closing that kept it), or, for a closing without such a record (one made by the code, not by
/// a call), after the moment of the closing.
enum Since {
    Entry(i64),
    Moment(String),
}

impl Since {
    fn of(ctx: &ReadCtx<'_>, org: &Id, period: Period, closed_at: &str) -> Result<Since> {
        let id: Option<i64> = ctx.conn().query_row(
            "SELECT max(id) FROM pri_core_audit_entries
              WHERE entity = 'PERIOD' AND entity_id = ?1 AND action IN ('CLOSE_MONTH', 'TRIAL_KEPT')",
            [format!("{org}:{period}")],
            |r| r.get(0),
        )?;
        Ok(match id {
            Some(id) => Since::Entry(id),
            None => Since::Moment(closed_at.to_string()),
        })
    }

    /// The condition on the entry `a`, its parameter pushed to `p`.
    fn condition(&self, p: &mut SqlParams) -> Sql {
        match self {
            Since::Entry(id) => crate::sql!("a.id > {}", p.push(*id)),
            Since::Moment(at) => crate::sql!("a.at > {}", p.push(at.clone())),
        }
    }
}

/// One entry of the journal a cause is read from.
struct Entry {
    entity_id: String,
    action: String,
    label: String,
    details: Value,
    by: Option<String>,
    at: String,
    /// The version of the object after the change (`0` if none).
    version: i64,
}

/// The entries of `entity` after `since`, oldest first. `extra` is a further condition on `a`; its
/// parameters are appended to the parameters of the query.
fn entries(
    ctx: &ReadCtx<'_>,
    since: &Since,
    entity: &'static str,
    extra: impl FnOnce(&mut SqlParams) -> Sql,
) -> Result<Vec<Entry>> {
    let mut p = SqlParams::new();
    let after = since.condition(&mut p);
    let entity = p.push(entity);
    let extra = extra(&mut p);
    let sql = format!(
        "SELECT a.entity_id, a.action, a.label, a.details, o.user_name, a.at,
                coalesce(a.version, 0)
           FROM pri_core_audit_entries a
           LEFT JOIN pri_core_audit_operations o ON o.id = a.op_id
          WHERE {} AND a.entity = {entity} AND ({})
          ORDER BY a.id",
        after.sql_text(),
        extra.sql_text()
    );
    let mut stmt = ctx.conn().prepare_cached(&sql)?;
    let refs = p.refs();
    let rows = stmt.query_map(refs.as_slice(), |r| {
        Ok(Entry {
            entity_id: r.get(0)?,
            action: r.get(1)?,
            label: r.get(2)?,
            // saturate: details that are not JSON name nothing, and a cause reads none of them
            details: serde_json::from_str(&r.get::<_, String>(3)?).unwrap_or(Value::Null),
            by: r.get(4)?,
            at: r.get(5)?,
            version: r.get(6)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The causes of a re-closing of the closed month `period` of `org` whose staleness is `stale`
/// (`closed_at` is the moment of its closing): those the module documentation lists, in that order.
/// Empty only for a current month.
pub fn causes(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    closed_at: &str,
    stale: &Staleness,
    sections: Option<&str>,
) -> Result<Vec<RecloseCause>> {
    let mut out = Vec::new();
    out.extend(stale.steps.iter().map(|s| step_cause(ctx, s)));
    for n in &stale.norms {
        out.push(RecloseCause::NormChanged {
            norm: n.code.clone(),
            from: n.from,
            before: n.before.clone(),
            after: n.after.clone(),
        });
    }
    if stale.inputs {
        let since = Since::of(ctx, org, period, closed_at)?;
        let named = out.len();
        rates(ctx, &since, period, &mut out)?;
        policy(ctx, &since, org, period, &mut out)?;
        card(ctx, &since, org, &mut out)?;
        documents(ctx, &since, org, period, &mut out)?;
        if let Some(kept) = sections {
            unnamed(ctx, org, period, kept, named, &mut out)?;
        }
        if out.len() == named {
            out.push(RecloseCause::InputChanged {
                input: ChangedInput::Unattributed,
                by: None,
                at: None,
            });
        }
    }
    if stale.analytics_only() {
        out.push(RecloseCause::AnalyticsOnly);
    }
    Ok(out)
}

/// The parts of the inputs that changed since the closing ([`super::fingerprint::section_digests`]
/// against `kept`, the digests the closing kept) and that no change named from the journal
/// (`out[named..]`) covers. The tables of the modules and the records of an information register
/// get a [`ChangedInput::ModuleInput`] cause each. The ledger rows without a named document, the
/// closing documents and the card without a named field get one [`ChangedInput::Other`] cause with
/// their sources. Nothing that changed is lost from the impact report.
fn unnamed(
    ctx: &ReadCtx<'_>,
    org: &Id,
    period: Period,
    kept: &str,
    named: usize,
    out: &mut Vec<RecloseCause>,
) -> Result<()> {
    let kept: BTreeMap<String, String> = serde_json::from_str(kept)?;
    let now = super::fingerprint::section_digests(ctx, org, period)?;
    let names: Vec<&ChangedInput> = out[named..]
        .iter()
        .filter_map(|c| match c {
            RecloseCause::InputChanged { input, .. } => Some(input),
            RecloseCause::StepVersion { .. }
            | RecloseCause::NormChanged { .. }
            | RecloseCause::AnalyticsOnly => None,
        })
        .collect();
    let has_documents = names.iter().any(|i| {
        matches!(
            i,
            ChangedInput::Document { .. } | ChangedInput::MoreDocuments { .. }
        )
    });
    let has_record = |register: &str| {
        names
            .iter()
            .any(|i| matches!(i, ChangedInput::Record { register: r, .. } if r == register))
    };
    let has_card = names
        .iter()
        .any(|i| matches!(i, ChangedInput::CardField { .. }));
    let keys: std::collections::BTreeSet<&String> = kept.keys().chain(now.keys()).collect();
    let mut sources = Vec::new();
    let mut modules = Vec::new();
    for key in keys {
        if kept.get(key) == now.get(key) {
            continue;
        }
        if key == "ledger" {
            if !has_documents {
                sources.push("проводки й рухи регістрів".to_string());
            }
        } else if key == "excluded" {
            sources.push("документи закриття місяців".to_string());
        } else if key.starts_with("cards:") {
            sources.push("картки, на які посилаються проводки".to_string());
        } else if key == "org" {
            if !has_card {
                sources.push("картка організації".to_string());
            }
        } else if let Some(register) = key.strip_prefix("info:") {
            let covered = match register {
                EXCHANGE_RATES => has_record(EXCHANGE_RATES),
                crate::platform::ledger::info::ACCOUNTING_POLICY => has_record(ACCOUNTING_POLICY),
                _ => false,
            };
            if covered {
                continue;
            }
            let app = ctx.app();
            let label = app
                .info_register_def(register)
                .map_or_else(|| register.to_string(), |d| d.label.clone());
            let module = app
                .info_register_module(register)
                .map_or_else(|| "engine".to_string(), str::to_string);
            modules.push((module, format!("записи регістру «{label}»")));
        } else if let Some(code) = key.strip_prefix("module:") {
            let module = super::hooks::ClosingHooks::inputs(ctx.app())
                .iter()
                .find(|c| c.item().code() == code)
                .map_or_else(|| code.to_string(), |c| c.module().as_str().to_string());
            modules.push((module, format!("таблиця «{code}»")));
        }
    }
    for (module, label) in modules {
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::ModuleInput { module, label },
            by: None,
            at: None,
        });
    }
    if !sources.is_empty() {
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::Other { sources },
            by: None,
            at: None,
        });
    }
    Ok(())
}

/// The exchange rates set on a date up to the end of the month: one cause per currency and date,
/// the value before the first change and after the last.
fn rates(
    ctx: &ReadCtx<'_>,
    since: &Since,
    period: Period,
    out: &mut Vec<RecloseCause>,
) -> Result<()> {
    type Change = (Option<Value>, Option<Value>, (Option<String>, String));
    let mut by_key: BTreeMap<(String, NaiveDate), Change> = BTreeMap::new();
    for e in entries(ctx, since, "RATES", |p| {
        crate::sql!("a.on_date <= {}", p.push(period.last_day().to_string()))
    })? {
        // An entry without a readable date names no rate of a day.
        let Some(Ok(date)) = e.details["date"].as_str().map(str::parse::<NaiveDate>) else {
            continue;
        };
        let before = Some(e.details["before"].clone()).filter(|v| !v.is_null());
        let after = Some(e.details["after"].clone()).filter(|v| !v.is_null());
        by_key
            .entry((e.entity_id.clone(), date))
            .and_modify(|(_, last, by_at)| {
                *last = after.clone();
                *by_at = (e.by.clone(), e.at.clone());
            })
            .or_insert((before, after, (e.by.clone(), e.at.clone())));
    }
    for ((currency, date), (before, after, (by, at))) in by_key {
        if before == after {
            continue;
        }
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::Record {
                register: EXCHANGE_RATES.to_string(),
                label: format!("Курс {currency}"),
                period: date,
                before,
                after,
            },
            by,
            at: Some(at),
        });
    }
    Ok(())
}

/// The editions of the accounting policy effective from a date up to the end of the month.
fn policy(
    ctx: &ReadCtx<'_>,
    since: &Since,
    org: &Id,
    period: Period,
    out: &mut Vec<RecloseCause>,
) -> Result<()> {
    for e in entries(ctx, since, "ORGANIZATION", |p| {
        crate::sql!(
            "a.action = 'SET_POLICY' AND a.entity_id = {} AND a.on_date <= {}",
            p.push(org.to_string()),
            p.push(period.last_day().to_string())
        )
    })? {
        // An entry without a readable date of validity names no change of the policy.
        let Some(Ok(from)) = e.details["validFrom"].as_str().map(str::parse::<NaiveDate>) else {
            continue;
        };
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::Record {
                register: ACCOUNTING_POLICY.to_string(),
                label: "Облікова політика".to_string(),
                period: from,
                before: Some(e.details["before"].clone()).filter(|v| !v.is_null()),
                after: Some(e.details["after"].clone()).filter(|v| !v.is_null()),
            },
            by: e.by,
            at: Some(e.at),
        });
    }
    Ok(())
}

/// The `closing_input` fields of the organization card changed since then: the version of the card
/// before the first change and after the last (`pri_core_catalog_versions`), compared by the keys
/// of the class (`App::card_field_classes`).
fn card(ctx: &ReadCtx<'_>, since: &Since, org: &Id, out: &mut Vec<RecloseCause>) -> Result<()> {
    let changes = entries(ctx, since, "CATALOG", |p| {
        crate::sql!(
            "a.entity_id = {} AND a.version IS NOT NULL",
            p.push(org.to_string())
        )
    })?;
    let (Some(first), Some(last)) = (changes.first(), changes.last()) else {
        return Ok(());
    };
    let body = |version: i64| -> Result<Value> {
        let text: Option<String> = ctx
            .conn()
            .query_row(
                "SELECT body FROM pri_core_catalog_versions WHERE item_id = ?1 AND version = ?2",
                rusqlite::params![org, version],
                |r| r.get(0),
            )
            .optional()?;
        Ok(match text {
            Some(t) => serde_json::from_str::<Value>(&t)?["data"].take(),
            None => Value::Null,
        })
    };
    let before = body(first.version.saturating_sub(1))?;
    let after = body(last.version)?;
    let meta = ctx.app().catalog_meta("organization");
    let label_of = |key: &str| -> String {
        meta.and_then(|m| m.fields.iter().find(|f| f.name == key))
            .map_or_else(|| key.to_string(), |f| f.label.clone())
    };
    for class in ctx
        .app()
        .card_field_classes("organization")
        .filter(|c| c.class == crate::typed::DataClass::ClosingInput)
    {
        let b = before.get(class.key).cloned().filter(|v| !v.is_null());
        let a = after.get(class.key).cloned().filter(|v| !v.is_null());
        if b == a {
            continue;
        }
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::CardField {
                key: class.key.to_string(),
                label: label_of(class.key),
                before: b,
                after: a,
            },
            by: last.by.clone(),
            at: Some(last.at.clone()),
        });
    }
    Ok(())
}

/// The change journal actions that change the rows of a document in the books.
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
enum BooksAction {
    #[value(code = "POST")]
    Post,
    #[value(code = "REPOST")]
    Repost,
    #[value(code = "UNPOST")]
    Unpost,
    #[value(code = "MARK_DELETED")]
    MarkDeleted,
    #[value(code = "UNMARK_DELETED")]
    UnmarkDeleted,
}

/// The organization's documents dated up to the end of the month whose ledger rows have changed
/// since then (posted, reposted, unposted, marked for deletion or unmarked): the last change of
/// each, with at most [`MAX_DOCUMENTS`] of them named and the others counted.
fn documents(
    ctx: &ReadCtx<'_>,
    since: &Since,
    org: &Id,
    period: Period,
    out: &mut Vec<RecloseCause>,
) -> Result<()> {
    let changes = entries(ctx, since, "DOCUMENT", |p| {
        crate::sql!(
            "a.org_id = {} AND a.on_date <= {}
                 AND a.action IN ('POST', 'REPOST', 'UNPOST', 'MARK_DELETED', 'UNMARK_DELETED')
                 AND a.object_type <> {}",
            p.push(org.to_string()),
            p.push(period.last_day().to_string()),
            p.push(super::MONTH_CLOSING.to_string())
        )
    })?;
    let mut last: BTreeMap<String, Entry> = BTreeMap::new();
    let mut order: Vec<String> = Vec::new();
    for e in changes {
        if !last.contains_key(&e.entity_id) {
            order.push(e.entity_id.clone());
        }
        last.insert(e.entity_id.clone(), e);
    }
    let total = order.len();
    for id in order.into_iter().take(MAX_DOCUMENTS) {
        let Some(e) = last.remove(&id) else { continue };
        // The journal of document changes keeps the id of each document (written by the server): a
        // text that is not an id means a damaged database, not a cause to leave unnamed.
        let Some(doc) = crate::document::stored_id(Some(&id), "запис журналу змін документів")?
        else {
            continue;
        };
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::Document {
                id: doc,
                title: e.label,
                action: e.action,
            },
            by: e.by,
            at: Some(e.at),
        });
    }
    if total > MAX_DOCUMENTS {
        out.push(RecloseCause::InputChanged {
            input: ChangedInput::MoreDocuments {
                count: total - MAX_DOCUMENTS,
            },
            by: None,
            at: None,
        });
    }
    Ok(())
}

/// A rate as the cause shows it: four decimals with the comma (`49,1800`).
fn rate_text(v: &Value) -> String {
    let raw = v.as_str().map_or_else(|| v.to_string(), str::to_string);
    match raw.split_once('.') {
        Some((int, frac)) => format!("{int},{frac:0<4}"),
        None => format!("{raw},0000"),
    }
}

/// A value of a field of the card as the cause shows it.
fn value_text(v: Option<&Value>) -> String {
    match v {
        None => "—".to_string(),
        Some(Value::Bool(true)) => "так".to_string(),
        Some(Value::Bool(false)) => "ні".to_string(),
        Some(Value::String(s)) if s.is_empty() => "—".to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(other) => other.to_string(),
    }
}

/// «(Іван Петренко, 05.12.2026)» — who and when, as far as the journal knows.
fn who_when(by: Option<&str>, at: Option<&str>) -> String {
    let date = at
        .and_then(|a| a.get(..10))
        // saturate: a moment stored unreadably in the journal is shown without its date
        .and_then(|d| d.parse::<NaiveDate>().ok())
        .map(kernel::format_date_ua);
    match (by.filter(|b| !b.is_empty()), date) {
        (Some(b), Some(d)) => format!(" ({b}, {d})"),
        (Some(b), None) => format!(" ({b})"),
        (None, Some(d)) => format!(" ({d})"),
        (None, None) => String::new(),
    }
}

/// The cause of a closing step the program changed, with the label of the step.
pub(super) fn step_cause(
    ctx: &ReadCtx<'_>,
    change: &super::fingerprint::StepVersionChange,
) -> RecloseCause {
    let label = ctx
        .app()
        .closing_steps()
        .iter()
        .find(|step| step.code() == change.step)
        .map_or_else(|| change.step.clone(), |step| step.label().to_string());
    RecloseCause::StepVersion {
        step: change.step.clone(),
        label,
        from: change.from,
        to: change.to,
    }
}

/// The cause for the accountant in one line. A changed norm has its own, longer text
/// ([`super::impact::reasons`]: the source of the value and the dates the month read it on).
pub fn cause_text(cause: &RecloseCause) -> String {
    match cause {
        RecloseCause::StepVersion {
            label, from, to, ..
        } => match (from, to) {
            (0, _) => format!("Оновлення програми додало крок закриття «{label}»"),
            (_, 0) => format!("Оновлення програми прибрало крок закриття «{label}»"),
            _ => format!(
                "Оновлення програми змінило розрахунок кроку «{label}» (версія {from} → {to})"
            ),
        },
        RecloseCause::NormChanged { norm, from, .. } => format!(
            "Змінилося значення норми «{norm}» з {}",
            kernel::format_date_ua(*from)
        ),
        RecloseCause::AnalyticsOnly => {
            "Змінилася лише аналітика місяця: регламентовані суми й затверджена звітність ті самі"
                .to_string()
        }
        RecloseCause::InputChanged { input, by, at } => {
            let tail = who_when(by.as_deref(), at.as_deref());
            match input {
                ChangedInput::Record {
                    register,
                    label,
                    period,
                    before,
                    after,
                } if register == EXCHANGE_RATES => {
                    let was = before.as_ref().map_or_else(|| "—".to_string(), rate_text);
                    let now = after.as_ref().map_or_else(|| "—".to_string(), rate_text);
                    format!(
                        "{label} на {}: {was} → {now}{tail}",
                        kernel::format_date_ua(*period)
                    )
                }
                ChangedInput::Record { label, period, .. } => format!(
                    "{label} з {}: зміна після закриття{tail}",
                    kernel::format_date_ua(*period)
                ),
                ChangedInput::CardField {
                    label,
                    before,
                    after,
                    ..
                } => format!(
                    "Картка організації, «{label}»: {} → {}{tail}",
                    value_text(before.as_ref()),
                    value_text(after.as_ref())
                ),
                ChangedInput::Document { title, action, .. } => {
                    let what = match BooksAction::parse(action) {
                        Some(BooksAction::Post) => "проведено",
                        Some(BooksAction::Repost) => "перепроведено",
                        Some(BooksAction::Unpost) => "скасовано проведення",
                        Some(BooksAction::MarkDeleted) => "позначено на вилучення",
                        Some(BooksAction::UnmarkDeleted) => "знято позначку на вилучення",
                        // An answer kept by another version of the program.
                        None => "змінено",
                    };
                    format!("{title}: {what} після закриття{tail}")
                }
                ChangedInput::MoreDocuments { count } => {
                    format!("І ще документів, змінених після закриття: {count}")
                }
                ChangedInput::ModuleInput { module, label } => {
                    format!("Змінилися дані, які читає закриття: {label} (модуль «{module}»){tail}")
                }
                ChangedInput::Other { sources } => {
                    format!("Та інші зміни після закриття: {}", sources.join(", "))
                }
                ChangedInput::Unattributed => "Змінилися дані місяця після закриття: документи, курси, облікова політика, дані організації або модулів".to_string(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rate_is_shown_with_four_decimals_and_the_comma() {
        assert_eq!(rate_text(&Value::String("49.18".into())), "49,1800");
        assert_eq!(rate_text(&serde_json::json!(49.218)), "49,2180");
        assert_eq!(rate_text(&Value::String("41".into())), "41,0000");
    }

    #[test]
    fn a_rate_cause_names_the_currency_the_date_both_values_who_and_when() {
        let cause = RecloseCause::InputChanged {
            input: ChangedInput::Record {
                register: EXCHANGE_RATES.to_string(),
                label: "Курс EUR".into(),
                period: "2026-12-31".parse().unwrap(),
                before: Some(Value::String("49.18".into())),
                after: Some(Value::String("49.218".into())),
            },
            by: Some("Іван Петренко".into()),
            at: Some("2027-01-05T09:12:00Z".into()),
        };
        assert_eq!(
            cause_text(&cause),
            "Курс EUR на 31.12.2026: 49,1800 → 49,2180 (Іван Петренко, 05.01.2027)"
        );
    }
}
