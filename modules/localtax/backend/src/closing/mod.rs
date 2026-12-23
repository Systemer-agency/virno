//! Closing steps of the module: one step per file, and the input of the fingerprint of a closed
//! month that the step reads outside the ledger.

pub mod local_taxes;

use engine::prelude::*;

use engine::closing::{ClosingInput, ClosingInputs};

pub fn register(m: &mut ModuleBuilder<'_>) {
    m.closing_step(local_taxes::LocalTaxStep);
    m.contribute::<ClosingInputs>(MonthAccruals);
}

/// The input `localtax.month` of the closing fingerprint (`engine::closing::hooks`).
///
/// The step reads the cards of the objects (land plots, real estate, vehicles with the luxury list
/// of the year), the rates of the communities and the dated norms — not the ledger. What it would
/// accrue for the month now is an input of the fingerprint of the closing: a change of these data
/// after the closing (for example, the car is now marked as being in the list of Мінекономіки,
/// пп. 267.2.1 ПКУ) marks the month «потребує перезакриття» (`engine.closed_month_is_current`). Fed
/// only when the month has accruals or diagnostics, so the fingerprints of organizations without
/// local taxes stay the same as without this input.
struct MonthAccruals;

impl ClosingInput for MonthAccruals {
    fn code(&self) -> &str {
        "localtax.month"
    }

    fn feed(
        &self,
        ctx: &dyn PostingReads,
        org: &Id,
        period: Period,
        sink: &mut dyn FnMut(&[u8]),
    ) -> Result<()> {
        let rows = match local_taxes::month(ctx, org, period) {
            Ok(m) => {
                let mut rows: Vec<String> = m
                    .accruals
                    .iter()
                    .map(|a| {
                        // The codes and the ids are written in the same form as before they became
                        // typed, so the fingerprints of the closed months do not change.
                        format!(
                            "{}|{}|{}|{}|{:?}|{}|{}",
                            a.tax.code(),
                            a.community.id(),
                            a.object,
                            a.object_name,
                            a.expense,
                            a.expense_item.code(),
                            a.amount
                        )
                    })
                    .collect();
                rows.extend(
                    m.diagnostics
                        .iter()
                        .map(|d| format!("{}|{}", d.code(), d.message)),
                );
                // The texts of `localtax.rate_present` go in with the code of the former diagnostic
                // of the step, so the fingerprint of the month stays as before the rule.
                rows.extend(
                    m.rate_missing
                        .iter()
                        .map(|t| format!("localtax_rate_missing|{t}")),
                );
                rows
            }
            Err(e) => vec![format!("error|{e}")],
        };
        if rows.is_empty() {
            return Ok(());
        }
        sink(b"localtax.month");
        for r in rows {
            sink(&[0x1d]);
            sink(r.as_bytes());
        }
        Ok(())
    }
}
