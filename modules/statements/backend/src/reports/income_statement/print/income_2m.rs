//! «Звіт про фінансові результати» — the default print form of the report
//! `statements.income_statement`, for every edition of the forms № 2 (НП(С)БО 1, додаток 1, ДКУД
//! 1801003), № 2-м (НП(С)БО 25, додаток 1, ДКУД 1801007) and № 2-мс (НП(С)БО 25, додаток 2).
//!
//! The form reproduces the official header, the lines with their codes and the columns «Стаття»,
//! «Код рядка», «За звітний період», «За аналогічний період попереднього року» numbered 1–4.
//! Expenses and losses are printed in parentheses; the presented values are rounded by algorithm R,
//! so the arithmetic of the form holds as printed and the net result (2350) is the rounded net
//! result in hryvnias. Section IV of form 2 (earnings per share) is printed in hryvnias with
//! kopecks.

use engine::prelude::*;

use crate::model::edition::Framework;
use crate::print::common::statement_header;

use crate::print::common::line_form_source;
pub use crate::print::common::statement_period_label;
use crate::queries::run::{Builder, StatementPeriod};
use crate::reports::income_statement::income_statement_params;

/// Code of the form.
pub const INCOME_2M: &str = "statements.income_2m";

/// «Звіт про фінансові результати (форми № 2, 2-м, 2-мс)».
pub struct Income2m;

impl PrintForm for Income2m {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            INCOME_2M,
            "Звіт про фінансові результати (форми № 2, 2-м, 2-мс)",
        )
        .report("statements.income_statement")
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "форма «Звіт про фінансові результати» друкується зі звіту",
            ));
        };
        let p = income_statement_params(ctx, params)?;
        let mut b = Builder::new(ctx, &p.org)?;
        let run = b.form_for(
            p.form,
            StatementPeriod {
                from: p.from,
                to: p.to,
            },
            p.edition.as_deref(),
        )?;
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
