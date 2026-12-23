//! The constructors of a key — the one of the
//! dispatcher after the object part of the access, and the named one of a call of a method from
//! code — belong to the access module of the engine; module code asks neither, not even with a
//! context of a checked call in hand.
use engine::platform::api::access::key::Key;
use engine::prelude::*;
use engine::usecase::RpcMethod;

fn ask<'m>(ctx: &ReadCtx<'m>, method: &'m RpcMethod) -> Result<Key<'m>> {
    engine::platform::api::access::key::nested(ctx, method, Value::Null)
}

fn main() {
    let _ = ask;
}
