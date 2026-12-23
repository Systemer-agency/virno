//! `vat.dataTable.get {org}`: a VAT payer's data table (goods codes by УКТЗЕД / ДКПП and activity
//! codes by КВЕД, used by the ЄРПН risk criteria).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::invoices::registers::erpn::data_table::{self, DataTable};

engine::input! {
    #[derive(Debug)]
    pub struct DataTableGetInput {
        org: ["required", "uuid"],
    }
}

pub struct DataTableGet;

impl Query for DataTableGet {
    const NAME: &'static str = "vat.dataTable.get";
    /// A method of the processor «Таблиця даних платника ПДВ»: `VIEW`.
    const ACCESS: Access = Access::processor("vat.dataTable", ProcAction::View);
    const DESCRIPTION: &'static str = "Таблиця даних платника ПДВ";
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = DataTableGetInput;
    type Output = DataTable;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: DataTableGetInput, ctx: &engine::ReadCtx<'_>) -> Result<DataTable> {
        super::require_org(ctx, &input.org)?;
        data_table::load(ctx, &input.org)
    }
}
