//! `vat.deadlineTotals.get {org, from, to}`: totals of the registration deadlines of tax invoices
//! and adjustments (`vat.deadline.list` with the same input): the penalties for late registration
//! and the sums with the sign of an adjustment. It adds up the lines that the list reads ready-made
//! (`deadline_lines`, M3 Memo).

use engine::access::ProcAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::invoices::registers::erpn::deadline_lines::deadline_lines;
use crate::invoices::registers::erpn::simulator::PeriodTotals;

use super::DeadlinesInput;

pub struct DeadlineTotalsGet;

impl Query for DeadlineTotalsGet {
    const NAME: &'static str = "vat.deadlineTotals.get";
    /// A method of the processor «Строки реєстрації»: `VIEW`, like its list.
    const ACCESS: Access = Access::processor("vat.deadline.list", ProcAction::View);
    const DESCRIPTION: &'static str =
        "Підсумки строків реєстрації ПН / РК: штрафи за несвоєчасну реєстрацію, сума з ПДВ і ПДВ";
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// The remembered lines of the list first; a computation only when they must be computed
    /// again.
    type Speed = engine::usecase::FastOrComputes;
    type Input = DeadlinesInput;
    type Output = PeriodTotals;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute<'c>(
        &self,
        input: DeadlinesInput,
        phase: &'c engine::usecase::Phase<'c>,
    ) -> Result<engine::usecase::FastOrComputesAnswer<PeriodTotals>> {
        engine::verdict::escalation::fast_or_computes(phase, |ctx| {
            super::require_org(ctx, &input.org)?;
            if input.from > input.to {
                return Err(Error::field("from", "Початок періоду пізніший за кінець"));
            }
            let lines = deadline_lines(ctx, &input.org, *input.from, *input.to)?;
            Ok(PeriodTotals::of_lines(&lines))
        })
    }
}
