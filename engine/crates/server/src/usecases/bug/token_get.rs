//! `bug.token.get {}` → the state of the bug report tokens: for each of the two, whether the user
//! provided one, its last 4 characters, the GitHub login of its owner and when it was checked;
//! which token a report uses now; and the login under which the next issue will be created. Never a
//! token. Without login it works only on this computer (the report dialog on the login screen shows
//! «Від імені»), and never on a server (`ledgerd serve --data-dir`, where loopback does not mean
//! «this computer»).

use engine::Error;
use engine::usecase::NoInput;

use crate::bug_report::tokens::TokenState;
use crate::usecases::{Ctx, ServerUseCase};

#[derive(Default)]
pub struct BugTokenGet;

impl ServerUseCase for BugTokenGet {
    const NAME: &'static str = "bug.token.get";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str =
        "Токени повідомлень про проблему: ваші чи вбудовані, логін GitHub, остання перевірка";
    const READ_ONLY: bool = true;
    const APP_MODE_ONLY: bool = false;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    type Input = NoInput;
    type Output = TokenState;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: NoInput, ctx: &mut Ctx<'_>) -> Result<TokenState, Error> {
        // The dialog of a report reads it: without a login only where the report is taken.
        super::require_login_or_taken(ctx)?;
        let reporter = super::reporter(ctx)?;
        let user = match reporter.user_tokens_file() {
            Some(path) => super::load(path)?.bug_report,
            None => Default::default(),
        };
        super::state_of(ctx, &reporter, &user)
    }
}
