//! The `payroll.work_schedules` step of `org.create` (the «Нове підприємство» wizard) creates the
//! default work schedules of an organization with employees, «П'ятиденка 40 год» (`5x40`) and
//! «Шестиденка 40 год» (`6x40`), as the seeder `payroll.work_schedules_default` does for the
//! organizations of a database that already has employees. Without it a new database would have no
//! schedule at all: the «Графік роботи» picker of the hire order would be empty, and the schedule
//! would have to be created by hand. The standard working week is 40 hours (ст. 50 КЗпП); the
//! calendar of the five-day week is the program's default (`work_schedule.rs`).

use engine::prelude::*;
use engine::{SetupDraft, SetupState, SetupStep};

/// See the module documentation.
pub struct WorkSchedulesStep;

impl SetupStep for WorkSchedulesStep {
    fn code(&self) -> &str {
        "payroll.work_schedules"
    }

    /// Runs after the organization (10) and its policy (20); no other part of the setup reads the
    /// schedules.
    fn order(&self) -> u32 {
        25
    }

    fn run(
        &self,
        ctx: &mut WriteCtx<'_>,
        draft: &SetupDraft,
        state: &mut SetupState,
    ) -> Result<()> {
        if !draft.flag(
            engine::core_catalogs::OrganizationData::F.has_employees,
            false,
        )? {
            return Ok(());
        }
        let org = state.org()?;
        crate::hr::model::catalogs::work_schedule::ensure_defaults(ctx, &org)
    }
}
