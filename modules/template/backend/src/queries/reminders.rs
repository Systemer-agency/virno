//! Storage term reminders: the posted acceptance acts whose term («Строк зберігання до») ends
//! within the horizon of the organization's
//! [`TERM_REMINDER_DAYS`](crate::model::settings::TERM_REMINDER_DAYS) setting and, depending on the
//! setting [`REMIND_OVERDUE`](crate::model::settings::REMIND_OVERDUE), those whose term has already
//! ended. The response names both settings with the values it used (the sources of a trace,
//! `Source::Setting`), so anyone asking «чому цього акта немає» can see the horizon.
//!
//! A reminder lists acts, not the values still held: checking whether they were returned is the job
//! of the rule `template.custody_returned_by_term`.

use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::typed::{FieldSet, Ref};
use kernel::trace::Source;
use schemars::JsonSchema;
use serde::Serialize;

use crate::documents::template_operation::OperationHeader;
use crate::domain::Operation;
use crate::model::settings::{REMIND_OVERDUE, TERM_REMINDER_DAYS};
use crate::rules::posted_operations;

/// An act of acceptance whose term ends soon or has ended.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TemplateTermReminder")]
pub struct Reminder {
    pub document: Id,
    pub number: String,
    pub date: Date,
    /// The owner (поклажодавець).
    pub counterparty: Id,
    #[serde(rename = "counterparty$")]
    pub counterparty_name: String,
    /// The last day of the storage.
    pub term: Date,
    /// Days from the reminder date to the term; negative if the term has ended.
    pub days_left: i64,
}

/// The reminders of an organization on a date.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "TemplateTermReminders")]
pub struct Reminders {
    pub org: Id,
    pub date: Date,
    /// The horizon of the reminders, days (the setting `template.term_reminder_days`).
    pub horizon_days: i64,
    /// Whether the acts with an ended term are shown (the setting `template.remind_overdue`).
    pub overdue_included: bool,
    /// The settings the answer followed, with their values.
    pub settings: Vec<Source>,
    /// By the term, then by the number.
    pub items: Vec<Reminder>,
}

/// The reminders of `org` on `date`.
pub fn reminders(ctx: &ReadCtx<'_>, org: &Id, date: Date) -> Result<Reminders> {
    let (horizon, horizon_source) = TERM_REMINDER_DAYS.sourced_for(ctx, org)?;
    let (overdue, overdue_source) = REMIND_OVERDUE.sourced(ctx)?;
    let last = kernel::dates::add_days(date, horizon.get());
    let names = ctx.names();
    let mut items = Vec::new();
    for doc in posted_operations(ctx, org, None)? {
        let h = OperationHeader::read(&doc.header)?;
        let (Operation::Receipt, Some(term)) = (h.kind, h.term) else {
            continue;
        };
        let ended = term < date;
        if term > last || (ended && !overdue) {
            continue;
        }
        let counterparty: Ref<Counterparty> = h.counterparty;
        let owner = counterparty.id();
        items.push(Reminder {
            document: doc.id,
            number: doc.number.clone(),
            date: doc.date,
            counterparty: owner,
            counterparty_name: names.get(&owner.to_string()),
            term,
            days_left: (term - date).num_days(),
        });
    }
    items.sort_by(|a, b| (a.term, &a.number).cmp(&(b.term, &b.number)));
    Ok(Reminders {
        org: *org,
        date,
        horizon_days: horizon.get(),
        overdue_included: overdue,
        settings: vec![horizon_source, overdue_source],
        items,
    })
}
