//! `vat.erpnReceipt.list {id}`: a document's ЄРПН receipts.

use chrono::NaiveDate;
use engine::access::DocAction;
use engine::prelude::*;
use engine::usecase::Access;
use engine::usecase::ErrorCode;
use engine::usecase::Target;
use schemars::JsonSchema;
use serde::Serialize;

use crate::invoices::registers::erpn::simulator::ErpnAction;
use crate::invoices::registers::erpn::{self, ErpnStatus};

engine::input! {
    #[derive(Debug)]
    pub struct ErpnHistoryInput {
        id: ["required", "uuid"],
    }
}

/// One receipt of the (simulated) ЄРПН: what was done with the document on a date and the state
/// it got.
#[derive(Debug, Clone, PartialEq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "VatErpnReceipt")]
pub struct ErpnReceipt {
    pub date: NaiveDate,
    /// `SUBMIT`: sent for registration; `EXPLAIN`: an explanation of a suspended document;
    /// `BUYER_REGISTER`: registered by the buyer; `RECORD`: the state entered from M.E.Doc
    /// (`vat.erpn.record`).
    #[schemars(extend("enum" = <ErpnAction as engine::codes::CodeEnum>::CODES))]
    pub action: String,
    pub status: ErpnStatus,
    pub status_label: String,
    pub reason: String,
}

pub struct ErpnReceiptList;

impl Query for ErpnReceiptList {
    const NAME: &'static str = "vat.erpnReceipt.list";
    /// A tax invoice's history of ЄРПН receipts needs `READ` on the document (the access plan
    /// baseline).
    const ACCESS: Access = Access::document(DocAction::Read, Target::Id("id"));
    const DESCRIPTION: &'static str = "Квитанції ЄРПН документа";
    const STABILITY: engine::usecase::Stability = engine::usecase::Stability::Beta;
    const LABELS: &'static [(&'static str, &'static str)] = super::ERPN_LABELS;
    /// No such document (1004).
    const ERRORS: &'static [ErrorCode] = &[ErrorCode::NotFound];
    type Speed = engine::usecase::Fast;
    type Input = ErpnHistoryInput;
    type Output = Vec<ErpnReceipt>;

    fn result_schema() -> Option<Value> {
        engine::usecase::result_schema_of::<Self::Output>()
    }

    fn execute(
        &self,
        input: ErpnHistoryInput,
        ctx: &dyn engine::InteractiveReads,
    ) -> Result<Vec<ErpnReceipt>> {
        ctx.document(&input.id)?;
        Ok(erpn::history(ctx, &input.id)?
            .into_iter()
            .map(|(date, action, status, reason)| ErpnReceipt {
                date,
                action,
                status,
                status_label: status.label().to_string(),
                reason,
            })
            .collect())
    }
}
