//! `session.end {id}`: ends another user's session in the same database. Its owner gets 1007
//! `{reason: "ENDED_BY", by}` on the next call (the `changes.since` poll, within seconds) and sees
//! the login screen.

use engine::Error;
use engine::usecase::{Consent, Irreversibility};

use crate::usecases::{Ctx, Done, ServerUseCase};

engine::input! {
    pub struct EndInput {
        id: ["trim", "required", "string"],
    }
}

#[derive(Default)]
pub struct End;

impl ServerUseCase for End {
    const NAME: &'static str = "session.end";
    /// Who can sign in to the database (`x-effect: ACCESS`).
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::SelfOr(
            &engine::access::ADMIN_USERS,
            engine::usecase::Subject::Via("id", crate::usecases::SESSION_USER),
        ));
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const CONSENT: Consent = Consent::Irreversible(
        "Завершити сеанс іншого користувача: незбережені зміни в його вікнах буде втрачено",
        Irreversibility::LosesUnsavedWork,
    );
    const DESCRIPTION: &'static str = "Завершити сеанс іншого користувача цієї бази";
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Сеанс")];
    const APP_MODE_ONLY: bool = false;
    type Input = EndInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::None);
    type Output = Done;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: EndInput, ctx: &mut Ctx<'_>) -> Result<Done, Error> {
        let me = ctx.session_info()?;
        if input.id == me.id {
            return Err(Error::business("Щоб вийти самому, натисніть «Вийти»"));
        }
        let services = ctx.services();
        let target = ctx
            .with_base(&me.base, |conn| {
                services.auth.by_id(conn, &me.base, &input.id)
            })?
            .ok_or_else(|| {
                Error::not_found("session", &input.id, "Сеанс не знайдено або вже завершено")
            })?;
        super::end_session(ctx.app(), ctx.services(), &target, "ENDED_BY", &me.actor());
        Ok(Done::ok())
    }
}
