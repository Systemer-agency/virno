//! `statements.comparatives.import {org, base64}`: imports the XML of the previous year's
//! statements that another program filed (J0901107, J0901205, J0900108, J0900207, J0900904): the
//! balance at the end of the year becomes the column «на початок звітного року», and the income
//! statement and the cash flow become «за аналогічний період попереднього року».

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use serde::Serialize;

use crate::queries::store::{self, Comparative};
use crate::regforms::import::{decode_base64, read_filed, store_imported};

engine::input! {
    #[derive(Debug)]
    pub struct ImportComparativesInput {
        org: ["required", "uuid"],
        base64: ["required", "string"],
    }
}

/// The import response: the file's form and period, the number of comparatives stored and the
/// year's imported comparatives as the database holds them.
#[derive(Debug, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "StatementsImported")]
pub struct ImportedOutput {
    /// The DPS code of the filed form (`J0901107`, …).
    pub form: String,
    pub period_year: i32,
    pub period_month: u32,
    /// Number of the comparatives stored.
    pub lines: usize,
    /// The imported comparatives of the next year (`source: import`), in the order of the
    /// store: form, month, column, line.
    pub comparatives: Vec<Comparative>,
}

engine::receipt! {
    /// What the import stored: the DPS code of the filed form, its period and the number of the
    /// comparatives stored.
    pub struct Imported {
        pub org: Id,
        pub form: engine::usecase::Code,
        pub period_year: i64,
        pub period_month: u32,
        pub lines: usize,
    }
}

pub struct ComparativesImport;

impl Command for ComparativesImport {
    const NAME: &'static str = "statements.comparatives.import";
    /// A method of the screen «Фінансова звітність: комплект і затвердження» that writes, so it
    /// needs `RUN` on the processor.
    const ACCESS: Access = Access::processor("statements.packageScreen", ProcAction::Run);
    const DESCRIPTION: &'static str =
        "Імпортувати порівняльні показники з XML поданої фінзвітності попереднього року (J09…)";
    const LABELS: &'static [(&'static str, &'static str)] = &[("base64", "Файл XML (Base64)")];
    /// It replaces the comparative columns the file fills.
    const EFFECT: WriteEffect = WriteEffect::Reporting;
    type Input = ImportComparativesInput;
    /// The file imported; the answer reads the imported comparatives again.
    type Output = Imported;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ImportedOutput>()
    }

    fn respond(&self, done: &Imported, ctx: &dyn InteractiveReads) -> Result<Value> {
        let year = i32::try_from(done.period_year + 1)
            .map_err(|_| Error::internal(format!("рік {}", done.period_year)))?;
        let comparatives = store::comparatives(ctx, &done.org, None, year)?
            .into_iter()
            .filter(|c| c.source == store::ComparativeSource::Import)
            .collect();
        Ok(serde_json::to_value(ImportedOutput {
            form: done.form.as_str().to_string(),
            period_year: year - 1,
            period_month: done.period_month,
            lines: done.lines,
            comparatives,
        })?)
    }

    fn execute(&self, input: ImportComparativesInput, ctx: &mut WriteCtx<'_>) -> Result<Imported> {
        super::require_legal_org(ctx, &input.org)?;
        let bytes = decode_base64(&input.base64)
            .ok_or_else(|| Error::field("base64", "Вміст файлу не є коректним Base64"))?;
        let imported = read_filed(&bytes)?;
        let n = store_imported(ctx, &input.org, &imported)?;
        Ok(Imported {
            org: *input.org,
            form: engine::usecase::Code::new(imported.code)?,
            period_year: i64::from(imported.period_year),
            period_month: imported.period_month,
            lines: n,
        })
    }
}
