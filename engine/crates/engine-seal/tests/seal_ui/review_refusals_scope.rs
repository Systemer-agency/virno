//! A check gets only the approval refusals of the rules of its module. `ReviewCtx::refusals` takes
//! the scope and nothing else: a module names no gate and no other module, and it cannot say whose
//! check runs.
use engine::invariants::Gate;
use engine::review::{ReviewCtx, ReviewScope};

fn of_the_closing(ctx: &ReviewCtx<'_>, scope: &ReviewScope) {
    let _ = ctx.refusals(scope, Gate::Close, "balance");
}

fn as_another_module(ctx: &ReviewCtx<'_>) {
    ctx.running("statements");
}

fn main() {
    let _ = of_the_closing;
    let _ = as_another_module;
}
