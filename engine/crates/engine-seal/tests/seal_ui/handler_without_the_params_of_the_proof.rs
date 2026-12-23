//! The handler of a checked call gets exactly the params that the access check saw. The proof gives
//! no handler separately from them, either alone or beside the params, and its one call takes no
//! other params.
use engine::prelude::*;
use engine::usecase::Granted;

fn other_params(granted: Granted<'_>, ctx: &mut WriteCtx<'_>) -> Result<Value> {
    let handler = granted.handler();
    handler(ctx, json!({"id": "another"}))
}

fn beside(granted: Granted<'_>, ctx: &mut WriteCtx<'_>) -> Result<Value> {
    let (handler, _checked) = granted.into_call();
    handler(ctx, json!({"id": "another"}))
}

fn with_other(granted: Granted<'_>, ctx: &mut WriteCtx<'_>) -> Result<Value> {
    granted.run(|_inside, call| call.invoke_with(ctx, json!({"id": "another"})))
}

fn main() {
    let _ = (other_params, beside, with_other);
}
