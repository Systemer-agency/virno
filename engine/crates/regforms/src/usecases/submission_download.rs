//! `regforms.submission.download {id}`: an exported package again, byte for byte as first given
//! (the journal keeps the files; a ZIP is rebuilt deterministically).

use engine::usecase::Query;
use engine::{ReadCtx, Result};

use crate::service::{self, Download};

engine::input! {
    pub struct DownloadInput {
        id: ["required", "uuid"],
    }
}

/// `regforms.submission.download`.
pub struct RegformsSubmissionDownload;

impl Query for RegformsSubmissionDownload {
    const NAME: &'static str = "regforms.submission.download";
    /// `VIEW` of the main form of the submission's package.
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::VIEW,
        engine::usecase::Target::Via("id", crate::access::submission_form),
    );
    const DESCRIPTION: &'static str =
        "Завантажити раніше вивантажений файл (пакет) з журналу подань";
    /// No such submission.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[engine::usecase::ErrorCode::NotFound];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        requires: &["regforms.submission.list"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DownloadInput;
    type Output = Download;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: DownloadInput, ctx: &ReadCtx<'_>) -> Result<Download> {
        service::download(ctx, &input.id)
    }
}
