//! The module's JSON-RPC methods as use cases, one file per method, named `<entity>_<verb>.rs`
//! after the method. The method name is `template.<entity>.<verb>`, under the prefix the manifest
//! owns; the input is a LIVR schema (`engine::input!`, all field errors together, 1001); the output
//! is a typed struct with `schemars::JsonSchema` (the OpenRPC document describes it).
//!
//! | method | output |
//! |---|---|
//! | `template.balance.get {org, date?, counterparty?}` | `TemplateBalance` (with `TemplateBalanceRow`) |
//! | `template.terms.get {date?}` | `Terms`: the module's norms on the date, one of each form |
//! | `template.termReminder.list {org, date?}` | `TemplateTermReminders`: the acts whose term ends within the horizon set by the module's settings |

mod balance_get;
mod term_reminder_list;
mod terms_get;

pub use balance_get::{BalanceGet, BalanceGetInput};
pub use term_reminder_list::{TermReminderList, TermReminderListInput};
pub use terms_get::{TermsGet, TermsGetInput};

use engine::prelude::*;

/// Registers the methods.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.usecase(BalanceGet)
        .usecase(TermsGet)
        .usecase(TermReminderList);
}
