//! `retail.salesReport.reserveCashOrderNumber {doc}` is a command of the Z-report form. It takes
//! the next number from the organization's continuous numbering of cash orders (the method
//! `cash.orderNumber.reserve` of mod-cash; Положення НБУ № 148, п. 39 розд. IV: every receipt of
//! the cash desk is recorded in the cash book under the number of its order) and returns it as the
//! value of the report's field «Номер касового ордера» (`{cashOrderNumber}`; `null` means nothing
//! was reserved, because the report already has a number or no cash moved). The client puts it into
//! the form and recalculates the form as after typing (a command answers what it wrote). The order
//! is a receipt order (ПКО) for net cash proceeds, or an expense order (ВКО) when the cash refunds
//! exceed the cash sales. A number already given is kept.

use engine::access::DocAction;
use engine::prelude::*;
use engine::typed::TypedRow;
use engine::usecase::{Access, Rule, Target};
use engine::usecase::{DocInput, DocNumber, DryRun, ErrorCode};

use crate::documents::codes::RETAIL_SALES_REPORT;
use crate::documents::retail_sales_report::{
    CASH_ORDER_FIELD, RESERVE_CASH_ORDER, reserve_cash_order,
};

pub struct SalesReportReserveCashOrderNumber;

impl Command for SalesReportReserveCashOrderNumber {
    const NAME: &'static str = RESERVE_CASH_ORDER;
    /// A command of the Z-report form: it requires `EDIT` on the report in the body, or `CREATE`
    /// for an unsaved one. A nested call (`cash.orderNumber.reserve`) reserves the number of the
    /// cash order and checks no permission, since permissions are checked at the entry.
    const ACCESS: Access =
        Access::document(DocAction::Edit, Target::Body("doc")).rule(Rule::New("doc"));
    const DESCRIPTION: &'static str = "Присвоїти Z-звіту номер прибуткового (видаткового) касового ордера з наскрізної нумерації каси";
    /// Not in the journal of changes: reserves the next number of a cash order for an unsaved form (the counter only).
    const AUDIT: AuditPolicy = AuditPolicy::Skip;
    /// The cash order counter moves, which is a write of accounting data, though not a journaled
    /// one. A read-only agent token must not take a number out of the continuous numbering
    /// (Положення НБУ № 148, п. 39 розд. IV).
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    /// No such store, cash desk or organization (1004); the numbering of the cash orders is not
    /// available without mod-cash (1006).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound, ErrorCode::Business];
    type Input = DocInput;
    /// The receipt: the reserved number; `None` if the report keeps its number or moved no cash.
    type Output = Option<DocNumber>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<CashOrderNumberAnswer>()
    }

    fn execute(&self, input: DocInput, ctx: &mut WriteCtx<'_>) -> Result<Option<DocNumber>> {
        input.run(ctx, |ctx, mut doc| {
            if doc.doc_type != RETAIL_SALES_REPORT {
                return Err(Error::field(
                    "doc.type",
                    "Номер касового ордера присвоюється лише Z-звіту",
                ));
            }
            let before = doc.header.read(CASH_ORDER_FIELD)?;
            reserve_cash_order(ctx, &mut doc)?;
            let after = doc.header.read(CASH_ORDER_FIELD)?;
            // A number given before is kept and no new one is reserved; if no cash moved, there is
            // none at all.
            Ok(if after == before {
                None
            } else {
                after.map(DocNumber)
            })
        })
    }

    /// The value of the form field: `{cashOrderNumber}`.
    fn respond(&self, done: &Option<DocNumber>, _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(CashOrderNumberAnswer {
            cash_order_number: done.as_ref().map(|n| n.0.clone()),
        })?)
    }
}

/// The answer of the reservation: the value of the form field [`CASH_ORDER_FIELD`] (the test below
/// checks its name); `null` if the report keeps its number or moved no cash.
#[derive(serde::Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RetailCashOrderNumber")]
struct CashOrderNumberAnswer {
    cash_order_number: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The client puts the answer into the form by its key: the key is the form field.
    #[test]
    fn the_answer_is_the_field_of_the_form() {
        let answer = serde_json::to_value(CashOrderNumberAnswer {
            cash_order_number: None,
        })
        .unwrap();
        let keys: Vec<&str> = answer
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        assert_eq!(keys, [CASH_ORDER_FIELD.name()]);
    }
}
