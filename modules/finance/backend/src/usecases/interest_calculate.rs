//! `finance.interest.calculate {contract, from, to}`: the interest of a financial contract for the
//! days `[from, to]` by segments of equal balance and rate, the basis of «Довідка-розрахунок
//! відсотків».

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;

use crate::model::contract;
use crate::queries::interest_calc::{InterestCalc, interest_calc};

engine::input! {
    #[derive(Debug)]
    pub struct InterestCalcInput {
        contract: ["required", "uuid"],
        from: ["required", "date"],
        to: ["required", "date"],
    }
}

pub struct InterestCalculate;

impl Query for InterestCalculate {
    const NAME: &'static str = "finance.interest.calculate";
    /// The calculation of the interest: the data of the report «Довідка-розрахунок відсотків» (the
    /// baseline of the access plan, a decision of the agent).
    const ACCESS: Access = Access::report_of("finance.interest_statement");
    const DESCRIPTION: &'static str =
        "Розрахунок відсотків за договором за днями: відрізки з однаковим залишком і ставкою";
    const LABELS: &'static [(&'static str, &'static str)] = &[
        ("contract", "Договір"),
        ("from", "Початок періоду"),
        ("to", "Кінець періоду"),
    ];
    /// No such contract (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::SlowOnLargeData;
    type Input = InterestCalcInput;
    type Output = InterestCalc;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: InterestCalcInput, ctx: &engine::ReadCtx<'_>) -> Result<InterestCalc> {
        let (from, to) = (*input.from, *input.to);
        if to < from {
            return Err(Error::field("to", "Кінець періоду раніший за початок"));
        }
        let c = contract::required(ctx, &input.contract)?;
        interest_calc(ctx, &c, from, to)
    }
}
