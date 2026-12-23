//! The operations of the composition root are the platform's: checking the rules of the books
//! before the commit (`check_invariants`, which takes the touched recorders and seals the ledger),
//! creating a user bypassing `user.create` (its rights and the journal of the call) and stamping
//! the rule set of a closed month. A module's use case reaches none of them: the dispatcher,
//! `App::init` and `App::write_as_module` check the rules, and the use cases of the core create
//! users and close months.
use engine::prelude::*;
use engine::users::NewUser;

fn execute(ctx: &mut WriteCtx<'_>, org: &Id, period: Period, user: NewUser) -> Result<()> {
    ctx.check_invariants()?;
    ctx.create_user(user)?;
    ctx.stamp_rule_set(org, period)?;
    ctx.unstamp_rule_set(org, period)?;
    Ok(())
}

fn main() {
    let _ = execute;
}
