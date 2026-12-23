//! The steps of
//! the access belong to the access module of the engine. Module code neither builds the proof of
//! the static part (the key of the dispatcher takes only it), nor pairs the mark of a checked call
//! with an actor of its choice (a call from code is for the actor of the mark).
use engine::platform::api::access::key::{Outer, Static, Within};
use engine::prelude::*;
use engine::usecase::RpcMethod;

fn forge_static<'m>(method: &'m RpcMethod, actor: &'m engine::Actor) -> Static<'m> {
    Static {
        method,
        actor,
        params: Value::Null,
    }
}

fn another_actor<'g>(outer: Outer<'g>, actor: &'g engine::Actor) -> Within<'g> {
    let Outer { _inside, .. } = outer;
    Within::Call(Outer { _inside, actor })
}

fn main() {
    let _ = (forge_static, another_actor);
}
