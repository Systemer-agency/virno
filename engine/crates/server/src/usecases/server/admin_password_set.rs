//! `server.adminPassword.set {password, serverPassword?}`: sets the server administrator password.
//! The first one is set at the first start, only from this computer in `ledgerd app` (never on
//! `serve --data-dir`, which uses the environment variable or the console). Changing it requires
//! the current one (`serverPassword`). A password set in the environment
//! (`OBLIK_SERVER_ADMIN_PASSWORD`) cannot be changed here: 1006 `FIXED_BY_ENVIRONMENT`. The catalog
//! stores its argon2id hash; the server journal records that it was set, never its value.

use engine::Error;

use crate::server_admin::Write;
use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct AdminPasswordSetInput {
        password: ["required", "string", {"max_length": 128}],
    }
}

#[derive(Default)]
pub struct AdminPasswordSet;

impl ServerUseCase for AdminPasswordSet {
    const NAME: &'static str = "server.adminPassword.set";
    const SECRET_PARAMS: &'static [&'static str] = &["password"];
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::ServerSetup;
    const ERRORS: &'static [engine::usecase::ErrorCode] =
        &[engine::usecase::ErrorCode::Refused("FIXED_BY_ENVIRONMENT")];
    const DESCRIPTION: &'static str =
        "Задає пароль адміністратора програми: уперше — на цьому комп'ютері, далі — з чинним";
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("password", "Пароль адміністратора програми"),
        ("serverPassword", "Чинний пароль адміністратора програми"),
    ];
    type Input = AdminPasswordSetInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: AdminPasswordSetInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        // The dispatcher let the call in (`ServerAccess::ServerSetup`): the first password from
        // this computer, or the current one checked.
        let write = if ctx.server_admin() {
            Write::Change
        } else {
            Write::First
        };
        let catalog = ctx.services().bases()?.catalog().clone();
        crate::server_admin::set(
            &catalog,
            &input.password,
            &write,
            Some((ctx.caller(), ctx.who())),
        )?;
        tracing::info!(peer = %ctx.caller().peer, "задано пароль адміністратора програми");
        Ok(Done::ok())
    }
}
