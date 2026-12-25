//! The rules of the payroll that a release changed and that a database of an earlier release takes
//! up from the first month not closed ([`engine::rule_start`]).

use engine::app::Seed;
use engine::prelude::*;
use engine::rule_start::{ChangedRule, adopt};

/// The salary of a week longer than the normal one at critical infrastructure grows in proportion
/// (ч. 7 ст. 6 Закону № 2136-IX). Formerly the program paid the salary of the card, and the
/// accountant entered it already increased: the recalculation of the past months must not raise it
/// once more in the months closed that way.
pub const LONGER_WEEK_SALARY: ChangedRule = ChangedRule {
    code: "payroll.longer_week_salary",
};

/// Registers the seeder that records the start of the rule in a database of an earlier release.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.seed(Seed::run("payroll.rule_start.longer_week_salary", |ctx| {
        adopt(ctx, &LONGER_WEEK_SALARY, |_, _| Ok(None))
    }));
}
