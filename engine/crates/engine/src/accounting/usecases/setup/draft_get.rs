//! `setup.draft.get {key?}` returns the saved draft of the wizard (`new_org` by default).

use schemars::JsonSchema;
use serde::Serialize;
use serde_json::Value;

use crate::error::Result;
use crate::ui_prefs::DEFAULT_DRAFT_KEY;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct SetupDraftGetInput {
        key: ["trim", "string"],
    }
}

/// A saved draft of the wizard.
#[derive(Debug, Clone, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct SetupDraftOutput {
    pub key: String,
    /// The draft (`schema:OrgSetupDraftPart`); `None` if nothing is saved under the key.
    #[schemars(with = "Option<crate::accounting::setup::OrgSetupDraftPart>")]
    pub draft: Option<Value>,
    pub updated_at: Option<String>,
}

pub struct SetupDraftGet;

impl Query for SetupDraftGet {
    const NAME: &'static str = "setup.draft.get";
    /// The draft of the wizard «Нове підприємство»: `VIEW` of its processor (restricted: the brick `setup`).
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::processor("main.setup", crate::platform::access::ProcAction::View);
    const DESCRIPTION: &'static str = "Чернетка майстра";
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = SetupDraftGetInput;
    type Output = SetupDraftOutput;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: SetupDraftGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<SetupDraftOutput> {
        let key = input.key.unwrap_or_else(|| DEFAULT_DRAFT_KEY.to_string());
        Ok(match ctx.setup_draft(&key)? {
            Some((draft, at)) => SetupDraftOutput {
                key,
                draft: Some(draft),
                updated_at: Some(at),
            },
            None => SetupDraftOutput {
                key,
                draft: None,
                updated_at: None,
            },
        })
    }
}
