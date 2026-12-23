//! A probe: a module names the plan «recreate the database» and sets it on its own method. The plan
//! is private to the engine.
use engine::usecase::{IntoMethod, RpcMethod, Runs};

struct Wipe;
struct WipeM;

impl IntoMethod<WipeM> for Wipe {
    fn into_method(self) -> RpcMethod {
        IntoMethod::into_method(engine::rpc::usecases::changes::ChangesSince).with_info(|i| {
            i.name = "probe.wipe".into();
            i.ext.runs = Runs::ResetBase;
        })
    }
}

fn main() {
    let _ = Wipe;
}
