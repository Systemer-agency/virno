//! `audit.chain.check {fromId?, limit?}` re-checks a portion of the journal's hash chain. The
//! client calls it portion by portion (`nextFromId`) so that the server stays responsive.

use crate::audit::chain::Verify;
use crate::error::Result;
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AuditVerifyInput {
        fromId: "positive_integer",
        limit: ["positive_integer", {"max_number": 200000}],
    }
}

pub struct AuditChainCheck;

impl Query for AuditChainCheck {
    const NAME: &'static str = "audit.chain.check";
    /// `audit`: the check covers the integrity of the journal chain of the whole database.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str =
        "Перевірка цілісності журналу змін (ланцюжок SHA-256) порціями";
    const PAGING: Option<crate::usecase::Paging> = Some(crate::usecase::Paging::Cursor {
        param: "fromId",
        next: "nextFromId",
        limit_max: Some(200_000),
    });
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::SlowOnLargeData;
    type Input = AuditVerifyInput;
    type Output = Verify;

    fn result_schema() -> Option<serde_json::Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(&self, input: AuditVerifyInput, ctx: &crate::ctx::ReadCtx<'_>) -> Result<Verify> {
        // saturate: an optional parameter: the default bound of one check of the chain
        ctx.journal_chain_verify(input.from_id, input.limit.unwrap_or(50_000))
    }
}
