//! `migration.analyze {org, files, sheets?}` recognizes files of BAS / 1С: the format and the
//! encoding, the kind of each table, its columns and fields, and the first rows; for an «ОСВ по
//! рахунку», also the account, the period, the organization, the levels and the indicators. It only
//! reads.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;

use super::{LevelChoice, SheetChoice};
use crate::access::PROCESSOR;
use crate::request::{Options, Request, decode_files};
use crate::sheet::SheetOverride;

engine::input! {
    #[derive(Debug)]
    pub struct AnalyzeInput {
        org: ["required", "uuid"],
        files: ["required", "not_empty_list", {"list_of_objects": {
            name: ["required", "trim", "string", {"max_length": 255}],
            content: ["required", "string"],
        }}],
        sheets: {"list_of_objects": {
            file: ["required", "integer"],
            sheet: [{"default": 0}, "integer"],
            kind: {"one_of": SheetChoice},
            columns: "object",
            levels: {"list_of": {"one_of": LevelChoice}},
            account: "account",
        }},
    }
    by_metadata { "sheets.columns": crate::request::ColumnMap }
}

pub struct Analyze;

impl Query for Analyze {
    const NAME: &'static str = "migration.analyze";
    const DESCRIPTION: &'static str =
        "Розпізнавання файлів BAS / 1С: формат, кодування, вид таблиці, колонки";
    /// Reading the processor's screen takes its `VIEW`.
    const ACCESS: Access = Access::processor(PROCESSOR, ProcAction::View);
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["migration.preview"],
        ..engine::usecase::Workflow::NONE
    };
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = crate::request::Files<AnalyzeInput>;
    type Output = crate::run::Analysis;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        crate::request::Files(input): crate::request::Files<AnalyzeInput>,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<crate::run::Analysis> {
        crate::run::organization(ctx, &input.org)?;
        let files: Vec<(String, String)> = input
            .files
            .into_iter()
            // saturate: a file without a name gets a blank one
            .map(|f| (f.name.unwrap_or_default(), f.content))
            .collect();
        let req = Request {
            org: *input.org,
            date: None,
            files: decode_files(&files)?,
            sheets: input
                .sheets
                // saturate: no sheet overrides means none
                .unwrap_or_default()
                .into_iter()
                .map(|s| SheetOverride {
                    // saturate: a negative number of a file names none (beyond the files)
                    file: usize::try_from(s.file).unwrap_or(usize::MAX),
                    // saturate: a negative number of a sheet is the first
                    sheet: usize::try_from(s.sheet).unwrap_or(0),
                    kind: s.kind.map(|k| k.kind()),
                    // saturate: if no columns are given, there are none
                    columns: s.columns.unwrap_or_default(),
                    levels: s.levels.map(super::levels),
                    account: s.account,
                })
                .collect(),
            accounts: Vec::new(),
            options: Options::default(),
            preview: true,
        };
        Ok(crate::run::analyze(&req))
    }
}
