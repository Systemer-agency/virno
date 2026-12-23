//! «Баланс» — the default print form of the report `statements.balance_sheet`, for every edition of
//! the balance sheet forms: № 1 (НП(С)БО 1, додаток 1, ДКУД 1801001), № 1-м (НП(С)БО 25, додаток 1,
//! ДКУД 1801006) and № 1-мс (НП(С)БО 25, додаток 2).
//!
//! The form reproduces the official header (enterprise, ЄДРПОУ, КАТОТТГ, КОПФГ, КВЕД, average
//! number of employees, address, unit of measure, date), the lines with their codes and the columns
//! «Актив / Пасив», «Код рядка», «На початок звітного року», «На кінець звітного періоду» numbered
//! 1–4, and the signatures of the director and the chief accountant.
//!
//! Amounts are printed in the presented units of the form (0,1 тис. грн for 1-м and 1-мс, 1 тис.
//! грн for form 1), rounded by algorithm R, so every printed total equals the sum of its printed
//! lines and the assets equal the equity and liabilities.

use engine::prelude::*;

use crate::model::edition::Framework;
use crate::print::common::statement_header;

use crate::print::common::line_form_source;
use crate::queries::run::Builder;
use crate::reports::balance_sheet::balance_form_params;

/// Code of the form.
pub const BALANCE_1M: &str = "statements.balance_1m";

/// «Баланс (форми № 1, 1-м, 1-мс)».
pub struct Balance1m;

impl PrintForm for Balance1m {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(BALANCE_1M, "Баланс (форми № 1, 1-м, 1-мс)")
            .report("statements.balance_sheet")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "форма «Баланс» друкується зі звіту «Баланс»",
            ));
        };
        let fp = balance_form_params(ctx, params)?;
        let mut b = Builder::new(ctx, &fp.org)?;
        let run = b.form(fp.form, fp.period.to, fp.edition.as_deref())?;
        // Simplified statements: the header of the closing forms fills in the mandatory details
        // missing from the organization card (КОПФГ from the full name, the settlement).
        let base = match run.edition.framework {
            Framework::Small | Framework::Micro => {
                Some(statement_header(ctx, &run.org, run.period.to)?)
            }
            Framework::Full => None,
        };
        line_form_source(ctx, &run, base.as_ref())
    }
}
