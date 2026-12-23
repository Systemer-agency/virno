//! `server.updateCheck.get {}`: what the new version check of a downloadable build found
//! (`crate::update_check`): the program version, the latest release, whether a newer one is out,
//! and whether the check failed or is switched off. The client shows it in «Про програму», as a
//! header mark and as a new version notice at startup.

use engine::Error;
use engine::usecase::NoInput;

use crate::update_check::UpdateCheck;
use crate::usecases::{Ctx, ServerUseCase};

#[derive(Default)]
pub struct UpdateCheckGet;

impl ServerUseCase for UpdateCheckGet {
    const NAME: &'static str = "server.updateCheck.get";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str =
        "Нові версії програми: поточна версія, останній випуск, чи вийшла новіша";
    const READ_ONLY: bool = true;
    type Input = NoInput;
    type Output = UpdateCheck;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<UpdateCheck, Error> {
        let may_change = ctx.is_this_computer();
        Ok(match ctx.services().updates() {
            Some(updates) => updates.status(may_change),
            None => UpdateCheck::unavailable(),
        })
    }
}
