//! The handler of a registered method is not
//! reachable without the proof of a checked call. A method of the registry gives its description,
//! never its handler; module code that finds a method by its name cannot run it past the access
//! of the dispatcher.
use engine::prelude::*;

fn run(ctx: &mut WriteCtx<'_>) -> Result<Value> {
    let m = ctx.app().rpc_method("doc.post").expect("registered");
    let handler = m.handler.clone();
    handler(ctx, Value::Null)
}

fn main() {
    let _ = run;
}
