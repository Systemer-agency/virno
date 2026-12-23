//! `setup.draft.set {key?, draft}` saves the draft of the wizard; `null` removes it.

use serde_json::Value;

use crate::ctx::WriteCtx;
use crate::error::{Error, Result};
use crate::ui_prefs::DEFAULT_DRAFT_KEY;
use crate::usecase::{Code, Command};

crate::input! {
    #[derive(Debug)]
    pub struct SetupDraftSetInput {
        key: ["trim", "string"],
        draft: "object",
    }
    // The input check verifies the structure of the draft against its type; the draft is kept as
    // the client sent it, with the client's keys that the wizard resumes from (`setup.draft.get`).
    objects { draft: crate::accounting::setup::OrgSetupDraftPart }
}

crate::receipt! {
    /// The key the draft is saved (or removed) under: also the receipt.
    #[derive(schemars::JsonSchema)]
    pub struct SetupDraftKey {
        #[schemars(with = "String")]
        pub key: Code,
    }
}

pub struct SetupDraftSet;

impl Command for SetupDraftSet {
    /// The draft is kept in the database: it is a write, though not a journaled one, and a
    /// read-only agent token must not leave a trace there.
    const EFFECT: crate::usecase::WriteEffect = crate::usecase::WriteEffect::Preferences;
    const NAME: &'static str = "setup.draft.set";
    /// Writing the draft of the wizard: `RUN` of its processor (the brick `setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::processor("main.setup", crate::platform::access::ProcAction::Run);
    const DESCRIPTION: &'static str = "Збереження чернетки майстра";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    /// Not in the journal of changes: a draft of the «Нове підприємство» wizard.
    const AUDIT: crate::usecase::AuditPolicy = crate::usecase::AuditPolicy::Skip;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Input = SetupDraftSetInput;
    type Output = SetupDraftKey;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: SetupDraftSetInput, ctx: &mut WriteCtx<'_>) -> Result<SetupDraftKey> {
        let key = input.key.unwrap_or_else(|| DEFAULT_DRAFT_KEY.to_string());
        // The key is a code: it is kept in the receipt of the call.
        let key = Code::new(key).map_err(|_| {
            Error::field(
                "key",
                "Ключ чернетки — латинські літери, цифри та знаки _ . - :, до 64 символів",
            )
        })?;
        let draft = input.draft.map(Value::Object);
        ctx.set_setup_draft(key.as_str(), draft.as_ref())?;
        Ok(SetupDraftKey { key })
    }
}
