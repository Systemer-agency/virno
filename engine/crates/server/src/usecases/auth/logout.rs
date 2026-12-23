//! `auth.logout {}`: ends the caller's session («Вийшов» in the database journal, a `session`
//! change in its feed).

use engine::Error;
use engine::usecase::NoInput;
use serde_json::json;

use crate::usecases::{Ctx, Done, ServerUseCase};

#[derive(Default)]
pub struct Logout;

impl ServerUseCase for Logout {
    const NAME: &'static str = "auth.logout";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str = "Вихід: завершує сеанс";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        inverse: Some("auth.login"),
        ..engine::usecase::Workflow::NONE
    };
    const APP_MODE_ONLY: bool = false;
    type Input = NoInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        let s = ctx.session_info()?;
        let (app, services) = (ctx.app(), ctx.services());
        // The session row, «Вийшов» and the `session` change in the feed are written in one
        // transaction.
        ctx.with_base(&s.base, |conn| {
            services.auth.write(conn, |tx| {
                tx.end(&s, "LOGOUT", None)?;
                let conn = tx.conn();
                app.write_user_event(
                    conn,
                    &s.actor(),
                    "auth.logout",
                    &s.user_id,
                    "LOGOUT",
                    json!({"sessionId": s.id, "peer": s.peer, "reason": "LOGOUT"}),
                )?;
                crate::usecases::session::record_change(app, conn, &s.actor(), &s.id, "LOGOUT")
            })
        })?;
        // What the session had open went with it (`TokenLifeTx::end`).
        Ok(Done::ok())
    }
}
