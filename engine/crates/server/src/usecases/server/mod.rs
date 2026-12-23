//! `server.network.*`: access from the local network, changed only on the computer that runs the
//! program and applied after a restart. `server.agentSetup.get`: how an LLM agent reaches this
//! running server (the API address, the executable). `server.adminPassword.set`,
//! `server.journal.list`: the server administrator and the journal of server actions.
//! `server.referenceData.upload`, `server.referenceData.applyAll`: the server's reference data
//! packs. `server.consent.*`, `server.updateCheck.*`: the first-start consent and the new version
//! check of a downloadable build (`crate::consent`, `crate::update_check`).

pub mod admin_password_set;
pub mod agent_setup_get;
pub mod consent_get;
pub mod consent_set;
pub mod journal_list;
pub mod network_get;
pub mod network_set;
pub mod reference_data_apply_all;
pub mod reference_data_upload;
pub mod update_check_get;
pub mod update_check_set;

use std::net::{IpAddr, UdpSocket};

/// This computer's local network address, found without external services: a UDP `connect` to
/// TEST-NET-1 sends nothing and yields the address of the outgoing interface.
pub fn local_ip() -> Option<IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("192.0.2.1:9").ok()?;
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified() && !ip.is_loopback()).then_some(ip)
}

/// Guards a setting that belongs to the user at the computer of `ledgerd app`
/// (`ServerAccess::Local`): on `ledgerd serve` the method does not exist (−32601), and another
/// computer on the network is rejected (1007 `LOCAL_ONLY`).
pub(crate) fn desktop_only(
    ctx: &crate::usecases::Ctx<'_>,
    method: &str,
) -> Result<(), engine::Error> {
    if !ctx.services().server().profile.loopback_is_privileged() {
        return Err(engine::Error::MethodNotFound(format!(
            "Метод «{method}» недоступний на сервері (ledgerd serve --data-dir)"
        )));
    }
    ctx.require_this_computer(
        method,
        "Це налаштування змінюють лише на комп'ютері, де запущено програму",
    )
}
