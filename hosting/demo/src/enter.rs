//! `guest.enter {company, answer?}`: opens a sample company for a visitor without a password.

use std::time::Instant;

use engine::Error;
use engine::kernel::Id;
use server::usecases::auth::{LoginOutput, login_trusted};
use server::usecases::{Ctx, ServerAccess, ServerReceipt, ServerUseCase};

use crate::companies::Company;
use crate::limits::{Sample, Token, address};
use crate::{Guests, bases};

pub const NAME: &str = "guest.enter";

engine::input! {
    pub struct EnterInput {
        company: ["trim", "required", "string", {"max_length": 20}],
        answer: ["string", {"max_length": 4096}],
    }
}

/// The session (as `auth.login` gives it) and what was opened.
#[derive(Debug, serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct EnterOutput {
    #[serde(flatten)]
    pub login: LoginOutput,
    /// The shared sample, to look at only, instead of an own copy.
    pub shared: bool,
}

#[derive(Default)]
pub struct Enter;

impl ServerUseCase for Enter {
    const NAME: &'static str = NAME;
    /// It opens a session.
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Access;
    const ACCESS: ServerAccess = ServerAccess::Anonymous;
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::Business];
    const DESCRIPTION: &'static str =
        "Відкриває приклад компанії без пароля: власну копію або спільний приклад для перегляду";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("company", "Компанія"), ("answer", "Відповідь перевірки")];
    const HINTS: &'static [(&'static str, &'static str)] = &[
        ("company", "trade, fop або it"),
        (
            "answer",
            "Відповідь Cloudflare Turnstile, якщо перевірку ввімкнено",
        ),
    ];
    const SECRET_PARAMS: &'static [&'static str] = &["answer"];
    const API_ONLY: Option<&'static str> =
        Some("Викликає сторінка входу в демо, а не вікно програми");
    type Input = EnterInput;
    const RECEIPT: Option<ServerReceipt> = Some(ServerReceipt::Credential);
    type Output = EnterOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: EnterInput, ctx: &mut Ctx<'_>) -> Result<EnterOutput, Error> {
        let guests = ctx
            .services()
            .extension::<Guests>()
            .ok_or_else(|| Error::business("Демо на цьому сервері немає"))?;
        let company = Company::of(&input.company)
            .ok_or_else(|| Error::field("company", "Такої компанії в демо немає"))?;
        let from = address(&ctx.caller().peer);
        let sample = {
            let mut desk = guests.desk();
            let sample = desk
                .sample(company)
                .cloned()
                .ok_or_else(|| Error::business("Демо ще готується. Спробуйте за хвилину"))?;
            desk.enter(&from, Instant::now(), &guests.limits)?;
            sample
        };
        let person = guests
            .check
            .as_ref()
            .is_none_or(|c| c.passes(input.answer.as_deref()));
        let place = person
            .then(|| {
                guests
                    .desk()
                    .take_place(&from, Instant::now(), &guests.limits)
            })
            .flatten();
        let Some(number) = place else {
            tracing::info!(company = company.code(), person, "демо: спільний приклад");
            return Ok(EnterOutput {
                login: sign_in(ctx, &sample.base, &sample.viewer)?,
                shared: true,
            });
        };
        match own_copy(ctx, guests, company, &sample, number) {
            Ok(login) => Ok(EnterOutput {
                login,
                shared: false,
            }),
            Err(e) => {
                guests.desk().not_made(&from);
                Err(e)
            }
        }
    }
}

/// Makes copy `number` of `sample` and signs the visitor in to it.
fn own_copy(
    ctx: &mut Ctx<'_>,
    guests: &Guests,
    company: Company,
    sample: &Sample,
    number: u64,
) -> Result<LoginOutput, Error> {
    let services = ctx.services();
    let made = bases::copy(ctx.app(), services, company, sample, number)?;
    match sign_in(ctx, &made.id, &sample.owner) {
        Ok(login) => {
            guests.desk().made(
                Token::of(&login.token.expose()),
                made.id.clone(),
                made.file,
                sample.size.saturating_add(guests.limits.growth),
                Instant::now(),
            );
            tracing::info!(company = company.code(), base = %made.id, "демо: власна копія");
            Ok(login)
        }
        Err(e) => {
            bases::delete(services, &made.id);
            Err(e)
        }
    }
}

fn sign_in(ctx: &mut Ctx<'_>, base: &str, user: &Id) -> Result<LoginOutput, Error> {
    let (app, services) = (ctx.app(), ctx.services());
    let user =
        services.with_base_read(app, base, |conn| engine::ReadCtx::new(app, conn).user(user))?;
    login_trusted(ctx, base, &user, &|| Ok(()))
}
