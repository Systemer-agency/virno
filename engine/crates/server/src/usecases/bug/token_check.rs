//! `bug.token.check {issuesToken?, filesToken?}` → `{state, issues?, files?}`: checks the GitHub
//! tokens used for bug reports. It checks the given tokens without saving them («Перевірити» before
//! «Зберегти»), or, if none is given, the saved ones, and records their result (login, time,
//! error). The check (`Github::check_token`) runs after the session mutex is released, with a 10 s
//! limit per request: the token must be valid, a classic token must have `repo`, and it must see
//! the repository of its kind and be able to write there. Each failure says in Ukrainian what to
//! fix and names the step of the hint «Як створити токен». Allowed only on the computer that runs
//! the program.

use engine::Error;

use crate::bug_report::github::TokenKind;
use crate::bug_report::tokens;
use crate::usecases::{Ctx, ServerUseCase};

use super::TokenCheckOutput;

engine::input! {
    pub struct TokenCheckInput {
        issuesToken: ["trim", "string", {"max_length": 255}, {"like": "^[A-Za-z0-9_]*$"}],
        filesToken: ["trim", "string", {"max_length": 255}, {"like": "^[A-Za-z0-9_]*$"}],
    }
}

#[derive(Default)]
pub struct BugTokenCheck;

impl ServerUseCase for BugTokenCheck {
    const NAME: &'static str = "bug.token.check";
    const SECRET_PARAMS: &'static [&'static str] = &["issuesToken", "filesToken"];
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::Base(engine::usecase::Access::Public);
    const DESCRIPTION: &'static str = "Перевірити токени GitHub для повідомлень про проблему: дійсні й мають доступ до репозиторіїв";
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::External;
    const APP_MODE_ONLY: bool = false;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = super::TOKEN_LABELS;
    type Input = TokenCheckInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = TokenCheckOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: TokenCheckInput,
        ctx: &mut Ctx<'_>,
    ) -> Result<TokenCheckOutput, Error> {
        super::require_local(ctx)?;
        let reporter = super::reporter(ctx)?;
        let path = super::secrets_file(&reporter)?;
        let saved = super::load(&path)?.bug_report;
        let state = super::state_of(ctx, &reporter, &saved)?;
        let issues = super::given(input.issues_token);
        let files = super::given(input.files_token);
        if issues.is_none() && files.is_none() {
            let kinds: Vec<TokenKind> = [
                saved.issues.as_ref().map(|_| TokenKind::Issues),
                saved.files.as_ref().map(|_| TokenKind::Files),
            ]
            .into_iter()
            .flatten()
            .collect();
            if kinds.is_empty() {
                return Err(Error::business(
                    "Немає ваших токенів для перевірки: вставте токен у поле й натисніть «Перевірити»",
                ));
            }
            ctx.deferred = Some(Box::new(move || {
                let out = super::check_saved(&reporter, &path, &kinds, true)?;
                Ok(serde_json::to_value(out)?)
            }));
        } else {
            let shown = state.clone();
            ctx.deferred = Some(Box::new(move || {
                let cfg = super::github_of(&reporter)?;
                let out = TokenCheckOutput {
                    state: shown,
                    issues: issues.map(|t| tokens::check(cfg, &t, TokenKind::Issues)),
                    files: files.map(|t| tokens::check(cfg, &t, TokenKind::Files)),
                };
                Ok(serde_json::to_value(out)?)
            }));
        }
        Ok(TokenCheckOutput {
            state,
            issues: None,
            files: None,
        })
    }
}
