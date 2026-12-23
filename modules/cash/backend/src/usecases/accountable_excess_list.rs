//! `cash.accountableExcess.list {org, from, to}`: the posted advance reports of a period with per
//! diem above the tax-free norm (for payroll, an additional benefit taxed with ПДФО and the
//! military levy, пп. 164.2.11, 170.9.1 ПКУ).

use crate::documents::advance_report::model::AdvanceReportKind;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;

use crate::queries::{ExcessLine, excess_per_diem};

engine::input! {
    #[derive(Debug)]
    pub struct AccountableExcessInput {
        org: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

pub struct AccountableExcessList;

impl Query for AccountableExcessList {
    const NAME: &'static str = "cash.accountableExcess.list";
    /// The data come from the advance reports: `READ` of the type (a decision of the agent).
    const ACCESS: Access = Access::doc::<AdvanceReportKind>(DocAction::Read);
    const DESCRIPTION: &'static str = "Перевищення норм добових за авансовими звітами (надміру витрачені кошти на відрядження для зарплати)";
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = AccountableExcessInput;
    type Output = Vec<ExcessLine>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AccountableExcessInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<Vec<ExcessLine>> {
        if input.from > input.to {
            return Err(Error::field("from", "Початок періоду пізніший за кінець"));
        }
        excess_per_diem(ctx, &input.org, *input.from, *input.to)
    }
}
