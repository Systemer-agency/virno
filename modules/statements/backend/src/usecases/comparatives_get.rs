//! `statements.comparatives.get {org, year, form?}`: comparative figures for the `year` statements,
//! entered manually or imported (for enterprises with no history in the system).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::model::edition;
use crate::queries::store::{self, Comparative};

engine::input! {
    #[derive(Debug)]
    pub struct ComparativesInput {
        org: ["required", "uuid"],
        year: ["required", "integer"],
        form: ["string"],
    }
}

pub struct ComparativesGet;

impl Query for ComparativesGet {
    const NAME: &'static str = "statements.comparatives.get";
    /// A method of the screen «Фінансова звітність: комплект і затвердження». It writes nothing, so
    /// it needs `VIEW` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Порівняльні показники фінзвітності року (введені вручну або імпортовані)";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("year", "Рік"), ("form", "Форма звітності")];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ComparativesInput;
    type Output = Vec<Comparative>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ComparativesInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<Comparative>> {
        super::require_legal_org(ctx, &input.org)?;
        let year = super::check_year(input.year)?;
        let form = match input.form.as_deref().filter(|s| !s.trim().is_empty()) {
            Some(f) => Some(edition::form_code(f).ok_or_else(|| {
                Error::field("form", format!("Невідома форма фінансової звітності «{f}»"))
            })?),
            None => None,
        };
        store::comparatives(ctx, &input.org, form, year)
    }
}
