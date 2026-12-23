//! `cash.orderNumber.reserve {org, date, kind}` — reserves the next number of a cash order
//! (`receipt` — ПКО, `expense` — ВКО) from the sequence of the documents «Прибутковий / Видатковий
//! касовий ордер», for a document of another module that receives or pays out cash without a
//! cash order of its own (the Z-report of a shop). The number goes to the header
//! field `cashOrderNumber` of that document ([`engine::cash::orders`]).

use crate::documents::cash_expense::model::CashExpense;
use crate::documents::cash_receipt::model::CashReceipt;
use engine::access::DocAction;
use engine::access::Perm;
use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use engine::usecase::Access;
use engine::usecase::{DocNumber, DryRun, ErrorCode};
use schemars::JsonSchema;
use serde::Serialize;

use engine::cash::{ORDER_NUMBER_FIELD, OrderKind, require_order_number};

engine::input! {
    #[derive(Debug)]
    pub struct ReserveOrderNumberInput {
        org: ["required", "uuid"],
        date: ["required", "date"],
        kind: ["required", {"one_of": OrderKind}],
    }
}

/// The reserved number.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CashReservedNumber")]
pub struct ReservedNumber {
    pub number: String,
    /// Header field the caller stores the number in.
    pub field: &'static str,
}

pub struct OrderNumberReserve;

impl Command for OrderNumberReserve {
    const NAME: &'static str = "cash.orderNumber.reserve";
    /// Reserving a cash order number needs `CREATE` of «Прибутковий касовий ордер» (`RECEIPT`) or
    /// of «Видатковий касовий ордер» (`EXPENSE`), by the kind (`Switch`). A module that reserves a
    /// number for its own document calls the method nested, without this check.
    const ACCESS: Access = Access::switch(
        "kind",
        &[
            (
                Some(OrderKind::Receipt.code()),
                &[Perm::document::<CashReceipt>(DocAction::Create)],
            ),
            (
                Some(OrderKind::Expense.code()),
                &[Perm::document::<CashExpense>(DocAction::Create)],
            ),
        ],
    );
    /// Why this method has no screen (`x-apiOnly`).
    const API_ONLY: Option<&'static str> = Some(
        "Номер ордера для документа іншого модуля резервує команда форми того документа («Присвоїти номер касового ордера» звіту про роздрібні продажі); окремого екрана немає",
    );
    const DESCRIPTION: &'static str = "Резервування номера прибуткового (видаткового) касового ордера з наскрізної нумерації каси для документа іншого модуля";
    /// Not in the journal of changes: reserves the next number of a cash order for an unsaved form
    /// (the counter only).
    const AUDIT: AuditPolicy = AuditPolicy::Skip;
    /// Advances the cash order counter: this writes accounting data, although it is not journaled.
    /// A read-only agent token must not take a number out of the continuous numbering (Положення
    /// НБУ № 148, п. 39 розд. IV).
    const EFFECT: WriteEffect = WriteEffect::Data;
    const DRY_RUN: DryRun = DryRun::Person;
    const LABELS: &'static [(&'static str, &'static str)] = &[("kind", "Вид касового ордера")];
    type Input = ReserveOrderNumberInput;
    /// No such organization (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    /// The receipt: the number taken out of the continuous numbering.
    type Output = DocNumber;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<ReservedNumber>()
    }

    fn execute(&self, input: ReserveOrderNumberInput, ctx: &mut WriteCtx<'_>) -> Result<DocNumber> {
        ctx.read().catalog_item_of(Organization::CODE, &input.org)?;
        Ok(DocNumber(require_order_number(
            ctx,
            &input.org,
            input.kind.get(),
            *input.date,
        )?))
    }

    /// The number and the header field the caller stores it in.
    fn respond(&self, done: &DocNumber, _ctx: &dyn InteractiveReads) -> Result<Value> {
        Ok(serde_json::to_value(ReservedNumber {
            number: done.0.clone(),
            field: ORDER_NUMBER_FIELD,
        })?)
    }
}
