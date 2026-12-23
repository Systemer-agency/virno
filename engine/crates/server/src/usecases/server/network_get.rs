//! `server.network.get {}`: returns the LAN setting, whether the server is listening on the network
//! now, the addresses for colleagues, and which settings come from the environment
//! (`fixedByEnvironment`, `crate::config`: shown read-only with the variable name).

use engine::Error;
use engine::usecase::NoInput;

use crate::paths::Settings;
use crate::usecases::{Ctx, ServerUseCase};

/// The network access of the server.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[expect(
    clippy::struct_excessive_bools,
    reason = "independent facts of the network settings in the answer of server.network.get (its JSON)"
)]
pub struct NetworkInfo {
    /// The setting: listen to the local network.
    pub enabled: bool,
    /// Whether the server is listening on the network now.
    pub active: bool,
    pub bind: String,
    pub port: u16,
    /// The addresses for colleagues.
    pub addresses: Vec<String>,
    pub hostnames: Vec<String>,
    /// Hours of inactivity after which a session ends.
    pub idle_hours: u32,
    /// The setting differs from the state: restart the program.
    pub restart_required: bool,
    /// The number of users in the current database without a password (unsafe on a network).
    pub users_without_password: usize,
    /// The caller is on this computer.
    pub local: bool,
    /// Settings given by environment variables (`OBLIK_NETWORK`, `OBLIK_ALLOW_HOSTS`,
    /// `OBLIK_SESSION_IDLE_HOURS`): they override `settings.json`, and the interface cannot change
    /// them. Absent if the environment gives none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub fixed_by_environment: Vec<crate::config::FixedSetting>,
}

#[derive(Default)]
pub struct NetworkGet;

impl ServerUseCase for NetworkGet {
    const NAME: &'static str = "server.network.get";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str =
        "Мережевий доступ: налаштування, чи слухає сервер мережу зараз, адреси для колег";
    const READ_ONLY: bool = true;
    /// Never for an agent: the whole response describes the operator's network (addresses, names,
    /// port, users without a password) and nothing from the books, and an agent's responses go to a
    /// model provider.
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    type Input = NoInput;
    type Output = NetworkInfo;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<NetworkInfo, Error> {
        let layout = ctx.services().bases()?.layout().clone();
        let server = ctx.services().server();
        // The environment over `settings.json` (`crate::config`).
        let network = server.network_env.apply(&Settings::load(&layout).network);
        let port = server.port;
        let addresses: Vec<String> = super::local_ip()
            .map(|ip| format!("http://{ip}:{port}/"))
            .into_iter()
            .chain(
                network
                    .hostnames
                    .iter()
                    .map(|h| format!("http://{h}:{port}/")),
            )
            .collect();
        let without_password = match ctx.who() {
            Some(s) => {
                let base = s.base.clone();
                crate::usecases::auth::people(ctx, &base)?
                    .0
                    .iter()
                    .filter(|u| !u.has_password)
                    .count()
            }
            None => 0,
        };
        let active = server.lan_active;
        Ok(NetworkInfo {
            enabled: network.enabled,
            active,
            bind: network.bind.clone(),
            port,
            addresses,
            hostnames: network.hostnames.clone(),
            idle_hours: network.idle_hours,
            restart_required: network.enabled != active,
            users_without_password: without_password,
            local: ctx.caller().is_local(),
            fixed_by_environment: server.network_env.fixed(),
        })
    }
}
