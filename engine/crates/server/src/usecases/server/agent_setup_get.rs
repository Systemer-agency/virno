//! `server.agentSetup.get {}`: what a user needs to connect an LLM agent to this running server. It
//! returns the actual address of `POST /rpc` (the port the server is listening on now, not the
//! default), which is the `{{url}}` of `api.prompt {transport: "HTTP"}`; the addresses of the agent
//! channels the server mounted (none in a build without channels); and the path of the `ledgerd`
//! executable with the program's data directory, for an agent program that starts a `ledgerd`
//! command itself, since a downloaded build has no `ledgerd` in `PATH`. Each channel's own client
//! says what it needs from these (a slot of the client, not of the program).
//!
//! Only a person may call it: `x-agent: NEVER` rejects every agent token (1007 `FORBIDDEN`), and a
//! server that requires login rejects a caller without a session. The executable and data directory
//! paths usually contain the OS user name (the home directory), so they go only to a caller on this
//! computer and are never logged or written to the database: neither the change journal nor bug
//! report context sees them (`server/tests/it/agents.rs`).

use std::net::IpAddr;

use engine::Error;
use engine::usecase::NoInput;
use schemars::JsonSchema;
use serde::Serialize;

use crate::usecases::{Ctx, ServerUseCase};

/// How to reach this server from an agent.
#[derive(Debug, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct AgentSetup {
    /// The JSON-RPC address (`POST`) of this running server: the `{{url}}` of
    /// `api.prompt {transport: "HTTP"}`; the agent token goes in `Authorization: Bearer`.
    pub rpc_url: String,
    /// The agent channels this server mounted, in route order. Empty in a build without channels,
    /// where an agent calls `POST /rpc` with its token.
    pub channels: Vec<ChannelAddress>,
    /// The absolute path of the running `ledgerd`, for an agent program that starts its commands;
    /// `null` for a caller on another computer, because the agent works where the program runs.
    pub executable: Option<String>,
    /// The absolute path of the running program's data directory (`OBLIK_DATA_DIR`; through its
    /// lock file a `ledgerd` command finds the program whichever port it runs on); `null` for a
    /// caller on another computer and for a server without a data directory (`ledgerd serve`).
    pub data_dir: Option<String>,
    /// The caller is on the computer that runs the program.
    pub local: bool,
}

/// An agent channel of this running server.
#[derive(Debug, Serialize, JsonSchema)]
pub struct ChannelAddress {
    /// The channel name; its route is `/{name}`.
    pub name: String,
    /// Its address (`POST`); the agent token goes in `Authorization: Bearer`.
    pub url: String,
}

/// The API host to give a caller: loopback for a caller on this computer (unless the server listens
/// on only one address), otherwise the local network address.
fn host(bind: Option<IpAddr>, local: bool) -> String {
    let literal = |ip: IpAddr| match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => format!("[{v6}]"),
    };
    match bind {
        // The server listens on one address: only it answers.
        Some(ip) if !ip.is_unspecified() => literal(ip),
        _ if local => "127.0.0.1".to_string(),
        _ => super::local_ip().map_or_else(|| "127.0.0.1".to_string(), literal),
    }
}

#[derive(Default)]
pub struct AgentSetupGet;

impl ServerUseCase for AgentSetupGet {
    const NAME: &'static str = "server.agentSetup.get";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str =
        "Підключення ШІ-агента: справжня адреса API цього сервера і шлях до програми ledgerd";
    const DETAILS: &'static str = "Адреса `POST /rpc` з фактичним портом запущеного сервера — для підстановки `{{url}}` у тексті `api.prompt` і для агента, що сам надсилає запити з токеном у `Authorization: Bearer`; `channels` — канали агентів, які змонтувала ця збірка (назва й адреса; порожньо, якщо каналів у збірці немає). `executable` — шлях до виконуваного файла `ledgerd`, `dataDir` — тека даних запущеної програми (`OBLIK_DATA_DIR`; `null` у `ledgerd serve`, де теки даних немає): для програми-агента, що сама запускає команду `ledgerd`. Лише для людини: токену агента — 1007 `FORBIDDEN`. Шляхи повертаються тільки на комп'ютері, де запущено програму (`local: true`), не потрапляють у журнал змін і у повідомлення про проблему.";
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const SINCE: &'static str = engine::usecase::API_NEXT;
    type Input = NoInput;
    type Output = AgentSetup;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<AgentSetup, Error> {
        let server = ctx.services().server();
        if server.port == 0 {
            return Err(Error::business(
                "Адреса сервера невідома: його запущено без порту (ledgerd app або ledgerd serve задають його самі)",
            ));
        }
        let local = ctx.caller().is_local();
        let executable = local
            .then(|| {
                server
                    .executable
                    .clone()
                    // saturate: if the running executable's path is unknown, the field is left
                    // empty
                    .or_else(|| std::env::current_exe().ok())
            })
            .flatten()
            .map(|p| p.display().to_string());
        // The directory whose lock file identifies the running instance, which is what a command
        // reads.
        let data_dir = local
            .then(|| {
                server.data_dir.clone().or_else(|| {
                    ctx.services()
                        .bases()
                        // saturate: a server without a database directory leaves the data directory
                        // empty
                        .ok()
                        .map(|dir| dir.layout().root().to_path_buf())
                })
            })
            .flatten()
            .map(|p| p.display().to_string());
        let address = format!("http://{}:{}", host(server.bind, local), server.port);
        Ok(AgentSetup {
            rpc_url: format!("{address}/rpc"),
            channels: server
                .channels
                .iter()
                .map(|name| ChannelAddress {
                    name: (*name).to_string(),
                    url: format!("{address}/{name}"),
                })
                .collect(),
            executable,
            data_dir,
            local,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_is_the_loopback_for_a_local_caller() {
        let any: IpAddr = "0.0.0.0".parse().unwrap();
        let one: IpAddr = "192.0.2.7".parse().unwrap();
        let v6: IpAddr = "::1".parse().unwrap();
        assert_eq!(host(None, true), "127.0.0.1");
        assert_eq!(host(Some(any), true), "127.0.0.1");
        assert_eq!(host(Some("127.0.0.1".parse().unwrap()), true), "127.0.0.1");
        // A server bound to one address answers only there, also to a caller of this computer.
        assert_eq!(host(Some(one), true), "192.0.2.7");
        assert_eq!(host(Some(one), false), "192.0.2.7");
        assert_eq!(host(Some(v6), true), "[::1]");
    }
}
