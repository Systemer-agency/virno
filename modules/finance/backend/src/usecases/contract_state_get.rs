//! `finance.contractState.get {contract, date?}`: a financial contract's state at the end of a day,
//! that is the principal (current, long-term, overdue), the accrued interest, the next payment and
//! the schedule in force.

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::model::contract;
use crate::queries::contract_state::{ContractState, contract_state};

engine::input! {
    #[derive(Debug)]
    pub struct ContractStateInput {
        contract: ["required", "uuid"],
        date: ["date"],
    }
}

pub struct ContractStateGet;

impl Query for ContractStateGet {
    const NAME: &'static str = "finance.contractState.get";
    /// The state of a contract: the data of the report «Реєстр кредитів, позик, депозитів і оренди»
    /// (the baseline of the access plan, a decision of the agent).
    const ACCESS: Access = Access::report_of("finance.contracts");
    const DESCRIPTION: &'static str =
        "Стан фінансового договору на кінець дня: тіло, прострочення, відсотки, наступний платіж";
    const LABELS: &'static [(&'static str, &'static str)] =
        &[("contract", "Договір"), ("date", "Дата")];
    /// No such contract (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = ContractStateInput;
    type Output = ContractState;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ContractStateInput,
        ctx: &engine::ReadCtx<'_>,
    ) -> Result<ContractState> {
        let c = contract::required(ctx, &input.contract)?;
        let date = input
            .date
            .map(Valid::into_inner)
            .unwrap_or_else(|| ctx.today());
        contract_state(ctx, &c, date)
    }
}
