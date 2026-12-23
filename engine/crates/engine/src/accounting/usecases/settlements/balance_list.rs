//! `settlements.balance.list {org, date?, counterparty?, contract?, side?}` returns the settlement
//! balances per contract at the end of a day.

use crate::prelude::*;
use crate::settlements::Side;
use crate::settlements::balance::{BalanceParams, BalanceResult, settlements_balance};
use crate::usecase::ErrorCode;

crate::input! {
    #[derive(Debug)]
    pub struct BalanceListInput {
        org: ["required", "uuid"],
        date: "date",
        counterparty: "uuid",
        contract: "uuid",
        side: {"one_of": Side},
    }
}

pub struct SettlementsBalanceList;

impl Query for SettlementsBalanceList {
    const NAME: &'static str = "settlements.balance.list";
    /// The balances of the settlements with the counterparties: the core does not name the report of the module `trade` (D06), so reading the counterparties.
    const ACCESS: crate::usecase::Access = crate::usecase::Access::cat::<
        crate::accounting::kinds::Counterparty,
    >(crate::platform::access::CatAction::Read);
    const DESCRIPTION: &'static str = "Залишки розрахунків з контрагентами за договорами";
    /// An unknown organization.
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = BalanceListInput;
    type Output = BalanceResult;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: BalanceListInput,
        ctx: &crate::ctx::ReadCtx<'_>,
    ) -> Result<BalanceResult> {
        settlements_balance(
            ctx,
            BalanceParams {
                org: *input.org,
                date: input.date.map(Valid::into_inner),
                counterparty: input.counterparty.map(Valid::into_inner),
                contract: input.contract.map(Valid::into_inner),
                side: input.side.map(|s| s.get()),
            },
        )
    }
}
