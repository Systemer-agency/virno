//! A point is read only by its arity: a service (`One`) with `service`, an optional point with
//! `port`, the contributions to a `Many` with `contributions`. Reading a service as optional (and
//! the other mixes) does not compile: the reader cannot pick the behaviour without a contribution,
//! which the point defines.
fn read(ctx: &engine::ReadCtx<'_>) {
    let _ = ctx.port::<dyn engine::stock::CostingProvider>();
    let _ = ctx.service::<engine::policy_checks::PolicyChecks>();
    let _ = ctx.contributions::<dyn engine::ports::DebtSettlement>();
}

fn main() {
    let _ = read;
}
