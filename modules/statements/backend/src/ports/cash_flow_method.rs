//! The provider of [`CashFlowMethod`]: the method of the cash flow statement is the option
//! `cashFlowMethod` of the financial statements section of the policy (НП(С)БО 1: форма № 3 by the
//! direct method, форма № 3-н by the indirect one), the same choice as in the package of the
//! statements ([`crate::queries::package::forms_of`]). The profit tax return of the closing module
//! lists the form among the statements filed with it.

use engine::ports::CashFlowMethod;
use engine::prelude::*;

use crate::model::policy::{CashFlowMethod as Method, StatementsPolicy};

/// The method from the organization's policy on the date.
struct OfPolicy;

impl CashFlowMethod for OfPolicy {
    fn indirect(&self, ctx: &dyn PostingReads, org: &Id, date: Date) -> Result<bool> {
        let policy = StatementsPolicy::of(&ctx.policy(org, date)?)?;
        Ok(policy.cash_flow_method == Method::Indirect)
    }
}

/// The contribution of the port (`m.contribute::<dyn CashFlowMethod>(…)`).
pub(crate) fn port() -> impl CashFlowMethod + 'static {
    OfPolicy
}
