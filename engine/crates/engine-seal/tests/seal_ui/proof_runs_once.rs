//! One proof of a
//! checked call is one call of its handler. `Granted::run` consumes the proof, so a second call
//! needs a second check.
use engine::prelude::*;
use engine::usecase::Granted;

fn twice(granted: Granted<'_>, ctx: &mut WriteCtx<'_>) -> Result<Value> {
    let _ = granted.run(|_inside, call| call.invoke(ctx))?;
    granted.run(|_inside, call| call.invoke(ctx))
}

fn main() {
    let _ = twice;
}
