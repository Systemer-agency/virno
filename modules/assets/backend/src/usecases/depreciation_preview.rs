//! `assets.depreciation.preview {org, period}` — the depreciation of a month as the closing step
//! would accrue it (П(С)БО 7, пп. 138.3 ПКУ), without saving.

use engine::access::ProcAction;
use engine::assets::FixedAsset;
use engine::prelude::*;
use engine::typed::{Account, DocFields, FieldSet, Ref};
use engine::usecase::Access;
use engine::usecase::{ErrorCode, OutputSchema};

use crate::domain::method::Method;
use crate::queries::depreciation_preview::{DepreciationMonth, depreciation_preview};

/// The columns of the rows of the output (`/rows`, the `PreviewRow` of the query): their
/// metadata for the client.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct PreviewColumns {
    #[field(label = "Необоротний актив")]
    pub asset: Option<Ref<FixedAsset>>,
    #[field(label = "Інвентарний номер")]
    pub inventory_number: Option<String>,
    #[field(label = "Метод")]
    pub method: Option<Method>,
    #[field(label = "Рахунок витрат")]
    pub expense_account: Option<Account>,
    #[field(label = "Місяців використання")]
    pub months_used: Option<i64>,
    #[field(label = "Первісна вартість")]
    pub cost: Option<Amount>,
    #[field(label = "Знос на початок місяця")]
    pub accumulated_before: Option<Amount>,
    #[field(label = "Амортизація (бухгалтерський облік)")]
    pub accounting: Option<Amount>,
    #[field(label = "Податкова вартість")]
    pub tax_cost: Option<Amount>,
    #[field(label = "Податковий знос на початок місяця")]
    pub tax_accumulated_before: Option<Amount>,
    #[field(label = "Амортизація (податковий облік)")]
    pub tax: Option<Amount>,
}

engine::input! {
    #[derive(Debug)]
    pub struct DepreciationPreviewInput {
        org: ["required", "uuid"],
        period: ["required", "period"],
    }
}

pub struct DepreciationPreview;

impl Query for DepreciationPreview {
    const NAME: &'static str = "assets.depreciation.preview";
    /// The access of the method of the processor «Попередній перегляд амортизації»: it writes
    /// nothing, so it needs `VIEW`.
    const ACCESS: Access = Access::processor("assets.depreciation.preview", ProcAction::View);
    const DESCRIPTION: &'static str = "Попередній розрахунок амортизації за місяць без запису";
    const WORKFLOW: engine::usecase::Workflow = engine::usecase::Workflow {
        next: &["closing.month.close"],
        ..engine::usecase::Workflow::NONE
    };
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DepreciationPreviewInput;
    type Output = DepreciationMonth;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn output() -> Option<OutputSchema> {
        Some(OutputSchema::table(
            "/rows",
            "Амортизація за місяць",
            PreviewColumns::field_metas(),
        ))
    }

    fn execute(
        &self,
        input: DepreciationPreviewInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<DepreciationMonth> {
        depreciation_preview(ctx, &input.org, *input.period)
    }
}
