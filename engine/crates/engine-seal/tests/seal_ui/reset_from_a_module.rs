//! Only the core's registration declares the plan «recreate the database». Module code does not see
//! the field that says so, neither on the description of a method it registers (`with_info`), nor
//! on a description in hand, nor by updating a core description with its value, so no method of a
//! module becomes a database reset (and the build rejects one that is not the method of the core
//! with the effect `ADMIN`, D05).
use engine::prelude::*;
use engine::usecase::{EngineExt, IntoMethod, RpcMethod};

/// The probe: a use case of the core wrapped into a method of the module, marked as
/// the reset with the value of `system.reset`.
fn wrapped(app: &App) -> RpcMethod {
    let reset = app.rpc_method("system.reset").expect("the core");
    IntoMethod::into_method(engine::rpc::usecases::changes::ChangesSince).with_info(|i| {
        i.name = "probe.wipe".into();
        i.ext.runs = reset.ext().runs;
    })
}

fn by_the_field(mut info: engine::usecase::MethodInfo, reset: &EngineExt) -> engine::usecase::MethodInfo {
    info.ext.runs = reset.runs;
    info
}

fn by_the_update(ext: &EngineExt, reset: &EngineExt) -> EngineExt {
    EngineExt {
        runs: reset.runs,
        ..ext.clone()
    }
}

fn main() {
    let _ = (wrapped, by_the_field, by_the_update);
}
