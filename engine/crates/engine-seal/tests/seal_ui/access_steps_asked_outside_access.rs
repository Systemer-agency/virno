//! The step of the static part of the
//! access and the mark of a checked call with its actor are made only by the access module of the
//! engine for the dispatcher; module code asks neither.
use engine::platform::api::access::key::Static;
use engine::prelude::*;
use engine::usecase::{Granted, RpcMethod};

fn ask_static<'m>(app: &App, method: &'m RpcMethod, actor: &'m engine::Actor) -> Result<Static<'m>> {
    let view = app.system_view();
    engine::platform::api::access::key::check_static(app, view, method, actor, Value::Null)
}

// The mark of the proof of a call is available only inside `Granted::run`.
fn mark(granted: Granted<'_>, actor: &engine::Actor) {
    granted.run(|inside, _call| {
        let _within = engine::platform::api::access::key::within(inside, actor);
    });
}

fn main() {
    let _ = (ask_static, mark);
}
