//! The cost written off by a posted waybill: read by the write-off act and the reports.

use engine::prelude::*;

use super::meta::T;
use crate::calculators::fuel_conditional as conditional;

/// The cost written off by a posted waybill: `(within the norm, above the norm, the account of the
/// norm part, the account of the part above)`, taken from the entries that the `costing` calculator
/// made for its lines after the refuel rows.
pub fn amounts(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<WaybillAmounts> {
    let n = kernel::count::len_i64(doc.rows(T.refuels.name()).len());
    let mut out = WaybillAmounts::default();
    if !doc.is_posted() {
        return Ok(out);
    }
    for e in ctx.recorder_entries(&doc.id)? {
        if e.source != engine::stock::COSTING {
            continue;
        }
        if e.line_no == n + 1 {
            out.norm += e.entry.amount;
            out.norm_account = e.entry.dr.to_string();
        } else if e.line_no == n + 2 {
            out.over += e.entry.amount;
            out.over_account = e.entry.dr.to_string();
        }
    }
    for e in ctx.recorder_entries(&doc.id)? {
        if e.source == conditional::CODE {
            out.vat += e.entry.amount;
        }
    }
    Ok(out)
}

/// The amounts of a posted waybill.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WaybillAmounts {
    pub norm: Amount,
    pub over: Amount,
    pub vat: Amount,
    pub norm_account: String,
    pub over_account: String,
}

impl WaybillAmounts {
    pub fn total(&self) -> Amount {
        self.norm + self.over
    }

    /// The expense accounts of the waybill: «92», «92, 949».
    pub fn accounts_text(&self) -> String {
        let mut accounts = vec![self.norm_account.clone()];
        if !self.over_account.is_empty() && self.over_account != self.norm_account {
            accounts.push(self.over_account.clone());
        }
        accounts.retain(|s| !s.is_empty());
        accounts.join(", ")
    }
}
