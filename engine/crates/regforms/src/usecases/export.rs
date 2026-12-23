//! `regforms.export {org, form, period, state?, document?, params?, confirmed?, fingerprint?}`:
//! records the package the accountant saw in `regforms.preview` (the read that builds it, with its
//! values, field types and remarks). The package is built again and, if it has no errors, every
//! file is written into the journal of submissions. The response, read from the journal after the
//! commit, gives the recorded files and the file for download: one XML, or a ZIP of the package
//! with annexes. If there are errors, nothing is saved and the response is error 1001 with every
//! problem. With the `fingerprint` of the preview, a build that gives different files
//! now (another number, a document posted since) is rejected with 1006, so the recorded file is the
//! one the accountant was shown; without it (an agent, the demo data) the package is recorded as
//! built. A package with warnings the accountant must confirm (`confirm` of `regforms.preview`) is
//! exported only if `confirmed` lists every one of them, word for word as the preview gave them:
//! the accountant confirms the warnings they have seen, not whatever the package says now. A
//! warning that changed since the preview (another sum after a document was posted) or a new one
//! rejects the export with 1006
//! `{kind: CONFIRMATION_REQUIRED, confirm: [...], unconfirmed: [...]}`.

use engine::platform::api::target::RegformState;
use engine::usecase::{Command, WriteEffect};
use engine::{InteractiveReads, Result, WriteCtx};
use kernel::Id;

use crate::service::{self, BuildParams, Exported};

engine::input! {
    pub struct ExportInput {
        org: ["required", "uuid"],
        form: ["trim", "to_uc", "required", {"like": "^[JFS][0-9]{7}$"}],
        period: ["trim", "required", "string"],
        state: {"one_of": RegformState},
        document: "uuid",
        params: "object",
        confirmed: {"list_of": "string"},
        fingerprint: ["trim", "string", {"max_length": 64}],
    }
    by_metadata { params: crate::api::FormParams }
}

impl ExportInput {
    /// The domain parameters of the build, the texts of the warnings the accountant confirmed
    /// (`confirm` of `regforms.preview`) and the fingerprint of the files he saw.
    pub fn into_parts(self) -> Result<(BuildParams, Vec<String>, Option<String>)> {
        let params = BuildParams {
            org: *self.org,
            form: self.form,
            period: super::period(&self.period)?,
            state: super::state(self.state),
            doc_id: self.document.map(|d| *d),
            // A form without parameters of the request.
            params: match self.params {
                Some(p) => p,
                None => serde_json::Map::new(),
            },
        };
        // No list means the accountant confirmed nothing; an empty item confirms nothing.
        let confirmed = match self.confirmed {
            Some(list) => list.into_iter().flatten().collect(),
            None => Vec::new(),
        };
        let seen = self.fingerprint.filter(|f| !f.is_empty());
        Ok((params, confirmed, seen))
    }
}

/// `regforms.export`.
pub struct RegformsExport;

impl Command for RegformsExport {
    const NAME: &'static str = "regforms.export";
    /// `EXPORT` of the form `form`.
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::EXPORT,
        engine::usecase::Target::Param("form"),
    );
    const DESCRIPTION: &'static str =
        "Вивантажити форму звітності: запис у журнал подань і файл XML або ZIP пакета";
    /// An unknown form, organization or document; or (1006) the numbering of the submissions
    /// forbids the export, the files changed since the preview, or the warnings to confirm are not
    /// confirmed.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
        engine::usecase::ErrorCode::Refused(crate::service::CONFIRMATION_REQUIRED),
    ];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["regforms.submission.list"],
        preview: Some("regforms.preview"),
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// It writes the files of the package into the journal of submissions.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = ExportInput;
    /// The recorded package; the answer reads it from the journal ([`service::exported`]).
    type Output = Id;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Exported>()
    }

    fn respond(&self, package: &Id, ctx: &dyn InteractiveReads) -> Result<serde_json::Value> {
        Ok(serde_json::to_value(service::exported(ctx, package)?)?)
    }

    fn execute(&self, input: ExportInput, ctx: &mut WriteCtx<'_>) -> Result<Id> {
        let (params, confirmed, seen) = input.into_parts()?;
        service::export(ctx, &params, &confirmed, seen.as_deref())
    }
}
