//! `regforms.preview {org, form, period, state?, document?, params?}`: builds a form's package from
//! the books without saving anything, giving the file names, the XML of every file and the problems
//! (data, controls, XSD). The client shows it before export.

use engine::platform::api::target::RegformState;
use engine::usecase::Query;
use engine::{ReadCtx, Result};

use crate::service::{self, BuildParams, Built};

engine::input! {
    pub struct BuildInput {
        org: ["required", "uuid"],
        form: ["trim", "to_uc", "required", {"like": "^[JFS][0-9]{7}$"}],
        period: ["trim", "required", "string"],
        state: {"one_of": RegformState},
        document: "uuid",
        params: "object",
    }
    by_metadata { params: crate::api::FormParams }
}

impl BuildInput {
    /// The domain parameters of the build.
    pub fn params(self) -> Result<BuildParams> {
        Ok(BuildParams {
            org: *self.org,
            form: self.form,
            period: super::period(&self.period)?,
            state: super::state(self.state),
            doc_id: self.document.map(|d| *d),
            // saturate: without form parameters, the form is built with none
            params: self.params.unwrap_or_default(),
        })
    }
}

/// `regforms.preview`.
pub struct RegformsPreview;

impl Query for RegformsPreview {
    const NAME: &'static str = "regforms.preview";
    /// `VIEW` of the form `form`.
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::VIEW,
        engine::usecase::Target::Param("form"),
    );
    const DESCRIPTION: &'static str = "Сформувати пакет форми звітності для перегляду (без збереження): імена файлів, XML, помилки";
    /// An unknown form, organization or document; the form cannot be built.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["regforms.export"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = BuildInput;
    type Output = Built;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: BuildInput, ctx: &ReadCtx<'_>) -> Result<Built> {
        service::build(ctx, &input.params()?)
    }
}
