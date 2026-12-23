//! Per diem above the tax-free norm in the posted advance reports of a period: the read model of
//! `cash.accountableExcess.list` and of the closing step `cash.control`. For payroll it is an
//! additional benefit taxed with ПДФО and military levy (пп. 164.2.11, 170.9.1 ПКУ).

use crate::documents::advance_report::model::{AdvanceReportHeader, AdvanceReportKind};
use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use schemars::JsonSchema;
use serde::Serialize;

/// Per-diem above the norm in one advance report.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "CashExcessPerDiem")]
pub struct ExcessLine {
    #[serde(rename = "docId")]
    pub doc: Id,
    pub number: String,
    pub date: Date,
    pub employee: Id,
    #[serde(rename = "employee$")]
    pub employee_name: String,
    pub amount: Amount,
}

/// Posted advance reports of a period with per-diem above the tax-free norm (for payroll: an
/// additional benefit taxed with ПДФО and military levy).
pub fn excess_per_diem(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: Date,
    to: Date,
) -> Result<Vec<ExcessLine>> {
    let docs = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![AdvanceReportKind::CODE.into()]),
        from: Some(from),
        to: Some(to),
        status: Some(DocStatus::Posted),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for d in docs {
        let h = AdvanceReportHeader::F;
        // saturate: a report without the excess of the per diem has none, as the form shows it
        let amount = d.header.read(h.excess_per_diem)?.unwrap_or(Amount::ZERO);
        let Some(employee) = d.header.read(h.employee)?.map(|r| r.id()) else {
            continue;
        };
        if amount.is_positive() {
            out.push(ExcessLine {
                doc: d.id,
                number: d.number.clone(),
                date: d.date,
                employee,
                employee_name: ctx.repr(&employee.to_string())?,
                amount,
            });
        }
    }
    Ok(out)
}
