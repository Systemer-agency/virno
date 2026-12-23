//! `vat.erpnStatusTotals.get {org, period}`: a month's totals of the register of tax invoices and
//! adjustments (`vat.erpnStatus.list` with the same input): the amount with VAT and the VAT, with
//! the sign of an adjustment, and the penalties for late registration.

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::invoices::registers::erpn::simulator::{PeriodTotals, issued_documents, period_totals};

use super::ErpnStatusInput;

pub struct ErpnStatusTotalsGet;

impl Query for ErpnStatusTotalsGet {
    const NAME: &'static str = "vat.erpnStatusTotals.get";
    /// A method of the processor «Реєстр ПН і ЄРПН»: `VIEW`, like its list.
    const ACCESS: Access = Access::processor("vat.registry", ProcAction::View);
    const DESCRIPTION: &'static str = "Підсумки реєстру ПН / РК за період: сума з ПДВ і ПДВ (РК на зменшення — з мінусом), штрафи за несвоєчасну реєстрацію";
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ErpnStatusInput;
    type Output = PeriodTotals;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: ErpnStatusInput, ctx: &engine::ReadCtx<'_>) -> Result<PeriodTotals> {
        super::require_org(ctx, &input.org)?;
        let docs = issued_documents(
            ctx,
            &input.org,
            input.period.first_day(),
            input.period.last_day(),
        )?;
        period_totals(ctx, &docs, ctx.today())
    }
}
