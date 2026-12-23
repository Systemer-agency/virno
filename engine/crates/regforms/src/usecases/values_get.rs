//! `regforms.values.get {form, org, period, state?, document?, params?}` — the values of one
//! registered form as its module computed them, with the standard header fields added, without XML
//! and without the journal (a preview of the data). It is one method for all registered forms;
//! `regforms.form.list` lists the forms and their modules.

use engine::platform::api::target::RegformState;
use engine::usecase::{ErrorCode, Query};
use engine::{ReadCtx, Result};
use serde::Serialize;

use crate::package::Filled;
use crate::service::BuildParams;
use crate::{autofill, registry, schemas, service};

engine::input! {
    pub struct ValuesInput {
        form: ["trim", "to_uc", "required", {"like": "^[JFS][0-9]{7}$"}],
        org: ["required", "uuid"],
        period: ["trim", "required", "string"],
        state: {"one_of": RegformState},
        document: "uuid",
        params: "object",
    }
    by_metadata { params: crate::api::FormParams }
}

/// The filled values of a form.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformValues")]
pub struct Values {
    pub form: String,
    pub title: String,
    #[serde(flatten)]
    pub filled: Filled,
}

/// `regforms.values.get`.
pub struct RegformsValuesGet;

impl Query for RegformsValuesGet {
    const NAME: &'static str = "regforms.values.get";
    /// `VIEW` of the form `form`.
    const ACCESS: engine::usecase::Access = engine::usecase::Access::object(
        &crate::access::REGFORM,
        crate::access::VIEW,
        engine::usecase::Target::Param("form"),
    );
    const DESCRIPTION: &'static str =
        "Заповнені значення полів форми звітності (без XML і без журналу)";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    /// A form the application does not register.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ValuesInput;
    type Output = Values;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ValuesInput, ctx: &ReadCtx<'_>) -> Result<Values> {
        let form = registry::require(ctx, &input.form)?;
        let p = BuildParams {
            org: *input.org,
            form: form.package.code.clone(),
            period: super::period(&input.period)?,
            state: super::state(input.state),
            doc_id: input.document.map(|d| *d),
            // saturate: no parameters of the form — the form without parameters
            params: input.params.unwrap_or_default(),
        };
        let req = service::request(ctx, &form, &p)?;
        let mut filled = (form.fill)(ctx, &req)?;
        if form.package.auto_fill {
            let per_doc = form.package.per_document.is_some();
            if let Ok(s) = schemas::schema(&filled.main.code) {
                autofill::apply(&s, &mut filled.main, &req, per_doc);
            }
            for a in &mut filled.annexes {
                if let Ok(s) = schemas::schema(&a.code) {
                    autofill::apply(&s, a, &req, per_doc);
                }
            }
        }
        Ok(Values {
            form: form.package.code.clone(),
            title: form.package.title.clone(),
            filled,
        })
    }
}
