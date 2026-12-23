//! `template.termReminder.list {org, date?}`: the acceptance acts whose storage term ends within
//! the horizon of the setting `template.term_reminder_days` (and, depending on the setting
//! `template.remind_overdue`, those whose term has ended). A thin use case over
//! `queries::reminders`: program settings are read here, when reading data, never during posting.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::{Access, ErrorCode};

use crate::model::access::TERM_REMINDERS;
use crate::queries::{Reminders, reminders};

engine::input! {
    #[derive(Debug)]
    pub struct TermReminderListInput {
        org: ["required", "uuid"],
        date: ["date"],
    }
}

/// The method.
pub struct TermReminderList;

impl Query for TermReminderList {
    const NAME: &'static str = "template.termReminder.list";
    const DESCRIPTION: &'static str = "Нагадування про кінець строку зберігання: акти приймання, строк яких закінчується в межах налаштування";
    /// The special permission of the module (`crate::model::access::TERM_REMINDERS`): the reminders are
    /// no object of the menu.
    const ACCESS: Access = Access::special(&TERM_REMINDERS);
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("org", "Організація"), ("date", "Дата")];
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = TermReminderListInput;
    type Output = Reminders;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: TermReminderListInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Reminders> {
        let org = ctx.catalog_item_of(Organization::CODE, &input.org)?.id;
        let date = match input.date {
            Some(d) => d.into_inner(),
            None => ctx.today(),
        };
        reminders(ctx, &org, date)
    }
}
