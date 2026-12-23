//! `bug.token.set {issuesToken?, filesToken?}` → `{state, issues?, files?}`: saves the user's own
//! GitHub tokens for bug reports in `secrets.json` of the data directory, then checks the saved
//! tokens against GitHub (after the call, without any database mutex) and records the owner's
//! login. A token not given stays unchanged; each token replaces only the program's token of its
//! kind. A token that fails the check is kept (so the user sees why), but the report shows the
//! error. Allowed only on the computer that runs the program, with the server administrator
//! password (`serverPassword`).

use engine::Error;

use crate::bug_report::github::TokenKind;
use crate::secrets::StoredToken;
use crate::usecases::{Ctx, ServerUseCase};

use super::TokenCheckOutput;

engine::input! {
    pub struct TokenSetInput {
        issuesToken: ["trim", "string", {"max_length": 255}, {"like": "^[A-Za-z0-9_]*$"}],
        filesToken: ["trim", "string", {"max_length": 255}, {"like": "^[A-Za-z0-9_]*$"}],
    }
}

#[derive(Default)]
pub struct BugTokenSet;

impl ServerUseCase for BugTokenSet {
    const NAME: &'static str = "bug.token.set";
    const SECRET_PARAMS: &'static [&'static str] = &["issuesToken", "filesToken"];
    const ACCESS: crate::usecases::ServerAccess =
        crate::usecases::ServerAccess::ServerAdmin(crate::usecases::Origin::Local);
    const DESCRIPTION: &'static str =
        "Зберегти власні токени GitHub для повідомлень про проблему й перевірити їх";
    const EFFECT: engine::usecase::Effect = engine::usecase::Effect::Admin;
    const APP_MODE_ONLY: bool = false;
    const AGENT: engine::usecase::AgentPolicy = engine::usecase::AgentPolicy::Never;
    const LABELS: &'static [(&'static str, &'static str)] = super::TOKEN_LABELS;
    type Input = TokenSetInput;
    const RECEIPT: Option<crate::usecases::ServerReceipt> =
        Some(crate::usecases::ServerReceipt::Record);
    type Output = TokenCheckOutput;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: TokenSetInput, ctx: &mut Ctx<'_>) -> Result<TokenCheckOutput, Error> {
        // The dispatcher has checked both this computer and the server administrator password
        // (`ServerAccess::ServerAdmin(Origin::Local)`).
        let issues = super::given(input.issues_token);
        let files = super::given(input.files_token);
        if issues.is_none() && files.is_none() {
            return Err(Error::field(
                "issuesToken",
                "Вставте токен хоча б в одне поле: «Токен для повідомлень» або «Токен для файлів»",
            ));
        }
        let reporter = super::reporter(ctx)?;
        let path = super::secrets_file(&reporter)?;
        let _locked = super::lock(&path)?;
        let mut secrets = super::load(&path)?;
        let mut kinds = Vec::new();
        if let Some(t) = &issues {
            secrets.bug_report.issues = Some(StoredToken::new(t));
            kinds.push(TokenKind::Issues);
        }
        if let Some(t) = &files {
            secrets.bug_report.files = Some(StoredToken::new(t));
            kinds.push(TokenKind::Files);
        }
        super::save(&path, &secrets)?;
        let state = super::state_of(ctx, &reporter, &secrets.bug_report)?;
        super::audit(ctx, Self::NAME, &state)?;
        ctx.deferred = Some(Box::new(move || {
            let out = super::check_saved(&reporter, &path, &kinds, true)?;
            Ok(serde_json::to_value(out)?)
        }));
        Ok(TokenCheckOutput {
            state,
            issues: None,
            files: None,
        })
    }
}
