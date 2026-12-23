//! The methods whose dry run is open to an agent token for reading are a closed list of the core
//! (saving and posting a document). Module code does not see the field of the description that says
//! so, neither on a method it registers (`with_info`), nor on a description in hand, nor by
//! updating a description from the value of `doc.save`, so no method of a module joins the list
//! that way (and the build rejects the mark that a use case of a module declares, D05).
use engine::prelude::*;
use engine::usecase::{EngineExt, IntoMethod, RpcMethod};

/// A writing use case of the core wrapped into a method of the module, marked as `doc.save` is.
fn wrapped(app: &App) -> RpcMethod {
    let save = app.rpc_method("doc.save").expect("the core");
    IntoMethod::into_method(engine::rpc::usecases::changes::ChangesSince).with_info(|i| {
        i.name = "probe.try".into();
        i.ext.read_token_dry_run = save.ext().read_token_dry_run();
    })
}

fn by_the_field(mut info: engine::usecase::MethodInfo) -> engine::usecase::MethodInfo {
    info.ext.read_token_dry_run = true;
    info
}

fn by_the_update(ext: &EngineExt, save: &EngineExt) -> EngineExt {
    EngineExt {
        read_token_dry_run: save.read_token_dry_run,
        ..ext.clone()
    }
}

fn main() {
    let _ = (wrapped, by_the_field, by_the_update);
}
