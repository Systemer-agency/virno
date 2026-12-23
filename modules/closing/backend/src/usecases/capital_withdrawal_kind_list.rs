//! `profitTax.capitalWithdrawalKind.list`: the kinds of operations equated to the withdrawal of
//! capital, which the document «Операція, прирівняна до виведення капіталу» uses. The `profitTax`
//! prefix is the module's (one prefix, one owner); the list is the enumeration of the module,
//! [`WithdrawalKind`], code by code in its order.

use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::NoInput;
use serde::Serialize;

use crate::domain::withdrawal::WithdrawalKind;

/// A kind of operation equated to the withdrawal of capital.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[schemars(rename = "CapitalWithdrawalKind")]
pub struct KindOption {
    pub code: &'static str,
    pub label: &'static str,
}

pub struct CapitalWithdrawalKindList;

impl Query for CapitalWithdrawalKindList {
    const NAME: &'static str = "profitTax.capitalWithdrawalKind.list";
    /// The list of operation kinds is schema data: anyone who has logged in may read it.
    const ACCESS: Access = Access::Public;
    const DESCRIPTION: &'static str =
        "Види операцій, прирівняних до виведення капіталу (податок на виведений капітал)";
    type Speed = engine::usecase::Fast;
    type Input = NoInput;
    type Output = Vec<KindOption>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        _input: NoInput,
        _ctx: &dyn engine::InteractiveReads,
    ) -> Result<Vec<KindOption>> {
        Ok(WithdrawalKind::OPTIONS
            .iter()
            .map(|(code, label)| KindOption { code, label })
            .collect())
    }
}
