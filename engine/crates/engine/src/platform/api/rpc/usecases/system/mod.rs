//! `system.*` and `rpc.discover` (followed by the discovery levels `api.*`, [`super::api`]).

mod discover;
mod info_get;
mod reset;

pub use discover::RpcDiscover;
pub use info_get::{SystemInfoGet, SystemInfoOutput};
pub use reset::{SystemReset, SystemResetInput};

use crate::app::CoreBuilder;
use crate::usecase::{Effect, IntoMethod, Runs};

pub(crate) fn register(app: &mut CoreBuilder<'_>) {
    app.artifact(SystemInfoGet);
    // The dispatcher recreates the database for it instead of running its handler: its call plan
    // says so (`Planned::Reset`), not its name. The field belongs to the engine (`pub(crate)`), and
    // the build checks that the reset is this one method of the core with the effect `ADMIN`,
    // declared here.
    app.rpc_usecase(IntoMethod::into_method(SystemReset).with_info(|info| {
        info.ext.runs = Runs::ResetBase;
        info.ext.effect = Some(Effect::Admin);
    }));
    // The build checks that this is the one reset (`access::reset_findings`).
    app.app()
        .slot_mut::<crate::platform::api::access::CoreReset>();
    app.artifact(RpcDiscover);
    // The discovery levels come right after the full document.
    super::api::register(app);
}
