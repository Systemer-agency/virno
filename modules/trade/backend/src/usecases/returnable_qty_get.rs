//! `trade.returnableQty.get {id}` — quantities of a sale or a purchase receipt left to return.

use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::ErrorCode;
use engine::usecase::{Access, Target};

use crate::queries::returnable::{ReturnableResult, returnable};

engine::input! {
    #[derive(Debug)]
    pub struct ReturnableInput {
        id: ["required", "uuid"],
    }
}

pub struct ReturnableQtyGet;

impl Query for ReturnableQtyGet {
    const NAME: &'static str = "trade.returnableQty.get";
    /// `READ` of the sale or purchase receipt of `id` (the baseline of the access
    /// plan): a document of a type without it is 1007 without its number and date.
    const ACCESS: Access = Access::document(DocAction::Read, Target::Id("id"));
    const DESCRIPTION: &'static str =
        "Кількість товарів, доступна до повернення за реалізацією або надходженням";
    const LABELS: &'static [(&'static str, &'static str)] = &[("id", "Реалізація або надходження")];
    /// An unknown document (a document that is neither a sale nor a receipt is an error of the
    /// field `id`).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ReturnableInput;
    type Output = ReturnableResult;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ReturnableInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ReturnableResult> {
        returnable(ctx, &input.id)
    }
}
