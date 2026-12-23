//! Report `hr.military_check_journal` «Журнал обліку результатів перевірок військового обліку»
//! (Порядок № 1487, п. 34, додаток 9, 5 columns): the reconciliations of the personal military
//! registration, printed by the form `hr.military_check_journal`.

pub mod print {
    pub mod military_check_journal;
}

use engine::prelude::*;
use engine::typed::FieldSet;

use crate::domain::text::fmt_date;
use crate::hr::queries::military::{journal_columns, journal_row, reconciliations};
use crate::hr::reports::common::{RangeParams, read_params};

/// `hr.military_check_journal` «Журнал обліку результатів перевірок» (додаток 9 Порядку № 1487,
/// К-13): the posted checks and reconciliations of a period.
pub struct MilitaryCheckJournal;

impl Report for MilitaryCheckJournal {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "hr.military_check_journal",
            "Журнал обліку результатів перевірок військового обліку",
        )
        .params(RangeParams::field_metas())
        .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        // The order of the period's dates is not checked: a reversed period gives an empty journal.
        let p: RangeParams = read_params(params)?;
        let (org, from, to) = (p.org.id(), p.from, p.to);
        let mut result = ReportResult::new(
            "Журнал обліку результатів перевірки стану військового обліку",
            format!(
                "{}–{} (додаток 9 Порядку № 1487)",
                fmt_date(from),
                fmt_date(to)
            ),
            journal_columns(),
        );
        for d in reconciliations(ctx, &org, from, to)? {
            result.rows.push(journal_row(ctx, &d)?);
        }
        Ok(result)
    }
}

/// Registers the report and its print forms.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(MilitaryCheckJournal).place("hr", 72);
    // The journal prints the report and the reconciliation: a form of two targets, by the verb.
    m.print_form(print::military_check_journal::MilitaryCheckJournalPrint);
}
