//! `setup.preview {draft}` returns what `org.create` of the draft would create and post: the same
//! steps run by the same code ([`run_setup`] in the mode [`DryRun`]), in a dry run of the
//! transaction that is rolled back. The wizard's «Підсумок» and the control of 00 on «Залишки» show
//! this response: the entries of the documents, the balance of 00, and the warnings and errors of
//! the draft with their paths, not a computation by the client.

use serde_json::Value;

use crate::accounting::setup::{DryRun, SetupResult, run_setup};
use crate::ctx::WriteCtx;
use crate::error::Result;
use crate::usecase::Trial;

crate::input! {
    #[derive(Debug)]
    pub struct SetupPreviewInput {
        draft: ["required", "object"],
    }
    objects { draft: crate::accounting::setup::OrgSetupDraft }
}

pub struct SetupPreview;

impl Trial for SetupPreview {
    /// The wizard summary that the user waits for (`x-holdsWriter`).
    const CLASS: crate::usecase::TrialClass = crate::usecase::TrialClass::Interactive;
    const NAME: &'static str = "setup.preview";
    /// The same access as `org.create`: the preview runs the creation.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::accounting::access::SETUP);
    const DESCRIPTION: &'static str = "Перегляд створення";
    const LABELS: &'static [(&'static str, &'static str)] = &[("draft", "Чернетка майстра")];
    /// A service method of the wizard («Підсумок», the control of 00), as `setup.draft.*`.
    const AUDIENCE: crate::usecase::Audience = crate::usecase::Audience::Client;
    type Input = SetupPreviewInput;
    type Output = SetupResult;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: SetupPreviewInput, ctx: &mut WriteCtx<'_>) -> Result<SetupResult> {
        run_setup::<DryRun>(ctx, &Value::Object(input.draft))
    }
}
