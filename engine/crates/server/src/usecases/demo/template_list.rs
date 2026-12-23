//! `infobase.template.list` →
//! `[{code, label, description, available, reason?, years, workingPeriodHint}]`: the demo companies
//! a database can be created from. The server always answers it, even when no database is open (the
//! first start), with the demo module's list (its `demo.template.list`, run on the metadata
//! database) or, while the module has none, with the server's own.

use engine::Error;

use crate::templates::Template;
use crate::usecases::{Ctx, ServerUseCase};

engine::input! {
    pub struct TemplatesInput {}
}

#[derive(Default)]
pub struct InfobaseTemplateList;

impl ServerUseCase for InfobaseTemplateList {
    const NAME: &'static str = "infobase.template.list";
    const ACCESS: crate::usecases::ServerAccess = crate::usecases::ServerAccess::Anonymous;
    const DESCRIPTION: &'static str = "Шаблони демо-підприємств для нової бази";
    const APP_MODE_ONLY: bool = false;
    const READ_ONLY: bool = true;
    type Input = TemplatesInput;
    type Output = Vec<Template>;

    fn result_schema() -> Option<serde_json::Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, _input: TemplatesInput, ctx: &mut Ctx<'_>) -> Result<Vec<Template>, Error> {
        crate::usecases::infobase::templates(ctx)
    }
}
