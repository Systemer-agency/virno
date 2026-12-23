//! Only the engine's access module (`platform::api::access::key`, a leaf) makes the key of a
//! checked call. Outside it, a key cannot be built from its parts, and the proof of access is made
//! only from a key.
use engine::platform::api::access::key::Key;
use engine::prelude::*;
use engine::usecase::{Granted, RpcMethod};

fn forge<'m>(method: &'m RpcMethod, actor: &'m engine::Actor) -> Granted<'m> {
    let key = Key {
        method,
        actor,
        params: Value::Null,
    };
    Granted::from_key(key)
}

fn main() {
    let _ = forge;
}
