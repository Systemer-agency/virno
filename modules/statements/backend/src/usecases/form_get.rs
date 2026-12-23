//! `statements.form.get {org, form, to, edition?}`: one financial statement form for the period
//! from 1 January to `to`: exact values (hryvnias with kopecks) and presented values (thousands of
//! hryvnias in the form's step) of every column, plus the form's diagnostics and control relations.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::model::edition;
use crate::queries::run::Builder;
use crate::queries::view::{FormView, form_json};

engine::input! {
    #[derive(Debug)]
    pub struct FormInput {
        org: ["required", "uuid"],
        form: ["required", "string"],
        to: ["required", "date"],
        edition: ["string"],
    }
}

pub struct FormGet;

impl Query for FormGet {
    const NAME: &'static str = "statements.form.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str = "Форма фінансової звітності за період з 1 січня: точні й подані значення, діагностика, контролі";
    /// An unknown organization or form; the year is not closed.
    const ERRORS: &'static [engine::usecase::ErrorCode] = &[
        engine::usecase::ErrorCode::NotFound,
        engine::usecase::ErrorCode::Business,
    ];
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("form", "Форма звітності"),
        ("to", "Кінець звітного періоду"),
        ("edition", "Видання форми"),
    ];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = FormInput;
    type Output = FormView;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: FormInput, ctx: &engine::ReadCtx<'_>) -> Result<FormView> {
        super::require_legal_org(ctx, &input.org)?;
        let form = edition::form_code(&input.form).ok_or_else(|| {
            Error::field(
                "form",
                format!(
                    "Невідома форма фінансової звітності «{}»: 1, 2, 3, 3-н, 4, 5, 1-м, 2-м, 1-мс, 2-мс",
                    input.form
                ),
            )
        })?;
        let mut b = Builder::new(ctx, &input.org)?;
        let run = b.form(form, *input.to, input.edition.as_deref())?;
        Ok(form_json(&run))
    }
}
