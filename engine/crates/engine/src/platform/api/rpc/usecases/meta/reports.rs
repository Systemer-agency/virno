//! `meta.reports` — reports with their parameters.

use crate::app::App;
use crate::error::Result;
use crate::meta::ReportMeta;
use crate::platform::artifacts::{Artifact, OfBuild};
use crate::usecase::NoInput;

pub struct MetaReports;

impl Artifact for MetaReports {
    const NAME: &'static str = "meta.reports";
    const ACCESS: crate::usecase::Access = crate::usecase::Access::Anonymous;
    const DESCRIPTION: &'static str = "Перелік звітів з параметрами";
    type Input = NoInput;
    type Output = Vec<ReportMeta>;
    type Scope = OfBuild;
    type Speed = crate::usecase::Fast;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn build(&self, _input: NoInput, app: &App) -> Result<Vec<ReportMeta>> {
        Ok(app.report_metas().cloned().collect())
    }
}
