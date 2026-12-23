//! `meta.closingSteps` — the registered month closing steps in order, with the module of each step
//! and the accounts it declares to post to (CONS-1 checks the order rules on this registry with
//! [`crate::platform::closing::order_violations`]).

use crate::app::App;
use crate::app::ClosingStepInfo;
use crate::error::Result;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

pub struct MetaClosingSteps;

impl Artifact for MetaClosingSteps {
    const NAME: &'static str = "meta.closingSteps";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Кроки закриття місяця: модуль і рахунки";
    type Input = NoInput;
    type Output = Vec<ClosingStepInfo>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<ClosingStepInfo>> {
        Ok(app.closing_step_infos())
    }
}
