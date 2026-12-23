//! `audit.operation.get {id}` — one operation with all its records, their details and the redacted
//! params.

use serde_json::Value;

use crate::error::{Error, Result};
use crate::usecase::Query;

crate::input! {
    #[derive(Debug)]
    pub struct AuditGetInput {
        id: ["required", "positive_integer"],
    }
}

pub struct AuditOperationGet;

impl Query for AuditOperationGet {
    const NAME: &'static str = "audit.operation.get";
    /// An operation touches several objects, so this needs access to the journal of the whole
    /// database (`audit`); the history of one object is `audit.entry.list`.
    const ACCESS: crate::usecase::Access =
        crate::usecase::Access::special(&crate::platform::access::AUDIT);
    const DESCRIPTION: &'static str = "Операція журналу змін з усіма записами об'єктів";
    const LABELS: &'static [(&'static str, &'static str)] = super::LABELS;
    type Speed = crate::usecase::Fast;
    type Input = AuditGetInput;
    type Output = super::AuditOperation;

    fn result_schema() -> Option<Value> {
        crate::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: AuditGetInput,
        ctx: &dyn crate::InteractiveReads,
    ) -> Result<super::AuditOperation> {
        let mut found = None;
        ctx.journal_operation(input.id, &mut |r| {
            found = Some(super::op_of(ctx, r, None)?);
            Ok(false)
        })?;
        match found {
            Some(op) => Ok(op),
            None => Err(Error::not_found(
                "auditOp",
                input.id,
                format!("Операцію № {} журналу змін не знайдено", input.id),
            )),
        }
    }
}
