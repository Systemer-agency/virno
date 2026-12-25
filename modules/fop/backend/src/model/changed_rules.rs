//! The rules of the income of a ФОП that a release changed and that a database of an earlier release
//! takes up from the first period not closed and not declared ([`engine::rule_start`]).

use engine::app::Seed;
use engine::prelude::*;
use engine::rule_start::{ChangedRule, adopt};

use crate::documents::fop_declaration::DeclForm;

/// The fee withheld by a commission agent and the proceeds settled by an offset are income booked
/// by the program (`fop.commission_income`). Formerly the accountant entered them by hand.
pub const COMMISSION_INCOME: ChangedRule = ChangedRule {
    code: "fop.commission_income",
};

/// The declarations of the income of a ФОП on the single tax.
const FORMS: [&str; 2] = [DeclForm::F0103309.code(), DeclForm::F0103407.code()];

/// Registers the seeder that records the start of the rule in a database of an earlier release.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.seed(Seed::run("fop.rule_start.commission_income", |ctx| {
        adopt(ctx, &COMMISSION_INCOME, |ctx, org| {
            if !regforms::in_app(ctx.app()) {
                return Ok(None);
            }
            regforms::filing::last_period_given(ctx, org, &FORMS)
        })
    }));
}
