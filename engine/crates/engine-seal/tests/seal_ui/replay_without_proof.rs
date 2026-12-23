//! The stored answer of a `requestId` is looked up only with the call's proof of access
//! (`&Granted`), so only after the object part of the access: an answer is never given to someone
//! to whom the call would be refused. The proof of the static part alone is not enough, and neither
//! are the params.
use engine::platform::api::access::key::Static;
use engine::platform::api::rpc::plan::{CallPlan, Commit};
use engine::platform::api::rpc::replay;
use engine::platform::api::rpc::tx::CallTx;
use engine::prelude::*;

fn before_the_object_part(
    passed: &Static<'_>,
    tx: &CallTx<'_>,
    plan: &CallPlan<Commit>,
) -> Result<Option<Value>> {
    replay::stored(passed, tx, plan)
}

fn by_the_params(params: &Value, tx: &CallTx<'_>, plan: &CallPlan<Commit>) -> Result<Option<Value>> {
    replay::stored(params, tx, plan)
}

fn main() {
    let _ = (before_the_object_part, by_the_params);
}
