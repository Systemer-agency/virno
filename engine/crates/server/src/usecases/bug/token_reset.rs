//! `bug.token.reset {}` → the state: removes the user's own bug report tokens, so reports go with
//! the program's tokens again. `secrets.json` is deleted if nothing else is left in it. Allowed
//! only on the computer that runs the program, with the server administrator password
//! (`serverPassword`).

use engine::Error;
use engine::usecase::NoInput;

use crate::bug_report::tokens::TokenState;
use crate::usecases::{Ctx, ServerUseCase};

#[derive(Default)]
pub struct BugTokenReset;

impl ServerUseCase for BugTokenReset {
    const NAME: &'static str = "bug.token.reset";
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Local);
    const DESCRIPTION: &'static str =
        "Скинути власні токени повідомлень про проблему: знову вбудовані токени програми";
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Admin;
    const APP_MODE_ONLY: bool = false;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    type Input = NoInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = TokenState;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<TokenState, Error> {
        // The dispatcher has checked both this computer and the server administrator password
        // (`ServerAccess::ServerAdmin(Origin::Local)`).
        let reporter = super::reporter(ctx)?;
        let path = super::secrets_file(&reporter)?;
        let _locked = super::lock(&path)?;
        // A broken file is reset too: that is the way out suggested by the `load` error
        // saturate: a broken secrets file is reset too, as the comment above says.
        let mut secrets = crate::secrets::Secrets::load(&path).unwrap_or_default();
        secrets.bug_report = Default::default();
        super::save(&path, &secrets)?;
        let state = super::state_of(ctx, &reporter, &secrets.bug_report)?;
        super::audit(ctx, Self::NAME, &state)?;
        Ok(state)
    }
}
