//! `statements.statement_notes` — «Примітки до річної фінансової звітності», the sections of form 5, with
//! its print form `statements.fs_notes`.

pub mod print {
    pub mod fs_notes;
}

use chrono::Datelike;
use engine::app::{ItemRef, Menu};
use engine::prelude::*;
use engine::typed::ReportParams;
use serde::Serialize;

use crate::model::edition::FormKind;
use crate::model::forms::notes::Section;
use crate::queries::run::Builder;

use super::common::*;

/// Sections of form 5 in this edition.
const NOTES_SECTIONS: &[(&str, &str)] = &[
    (Section::Intangible.code(), Section::Intangible.label()),
    (Section::FixedAssets.code(), Section::FixedAssets.label()),
    (
        Section::CapitalInvestments.code(),
        Section::CapitalInvestments.label(),
    ),
    (
        Section::IncomeAndExpenses.code(),
        Section::IncomeAndExpenses.label(),
    ),
    (Section::Cash.code(), Section::Cash.label()),
    (Section::Provisions.code(), Section::Provisions.label()),
    (Section::Inventories.code(), Section::Inventories.label()),
    (Section::Receivables.code(), Section::Receivables.label()),
    (Section::Shortages.code(), Section::Shortages.label()),
    (Section::ProfitTax.code(), Section::ProfitTax.label()),
    (
        Section::DepreciationUse.code(),
        Section::DepreciationUse.label(),
    ),
];

/// The parameters of `statements.statement_notes`; `form` is not on the form (the report is form 5).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct NotesParams {
    #[field(flatten)]
    pub annual: AnnualParams,
    #[field(label = "Форма", no_meta)]
    pub form: Option<String>,
    #[field(
        label = "Розділ",
        ctor = enumeration(NOTES_SECTIONS),
        default_value(json!(DEFAULT_SECTION))
    )]
    pub section: Option<String>,
    #[field(flatten)]
    pub view: ViewParam,
}

/// The section shown when none is requested.
const DEFAULT_SECTION: &str = Section::FixedAssets.code();

/// The totals of `statements.statement_notes`: the section shown.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct NotesTotals<'a> {
    section: &'a str,
}

pub struct NotesReport;

impl Report for NotesReport {
    fn meta(&self) -> ReportMeta {
        annual_meta::<NotesParams>(
            "statements.statement_notes",
            "Примітки до річної фінансової звітності, форма № 5",
        )
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let fp = annual_params(ctx, params, FormKind::Notes)?;
        let p: NotesParams = read_params(params)?;
        let section = match p.section.as_deref() {
            None => DEFAULT_SECTION.to_string(),
            Some(s) if NOTES_SECTIONS.iter().any(|(c, _)| *c == s) => s.to_string(),
            Some(s) => {
                return Err(Error::field(
                    NotesParams::F.section.name(),
                    format!("Розділу «{s}» форми № 5 немає серед сформованих"),
                ));
            }
        };
        let mut b = Builder::new(ctx, &fp.org)?;
        let run = b.form("5", fp.period.to, fp.edition.as_deref())?;
        let (cols, rows) = table_rows(&run, &section, fp.view);
        let title = NOTES_SECTIONS
            .iter()
            .find(|(c, _)| *c == section)
            .map(|(_, t)| *t)
            // saturate: a section outside the list has no title (the report shows section II by default)
            .unwrap_or("");
        let mut r = ReportResult::new(
            format!("Примітки до річної фінансової звітності, {title}"),
            format!(
                "{} за {} рік",
                organization_name(ctx, &fp.org)?,
                fp.period.to.year()
            ),
            cols,
        );
        r.rows = rows;
        r.rows.extend(diagnostics_rows(&run));
        put_totals(&mut r, &NotesTotals { section: &section })?;
        put_common_totals(&mut r, &run)?;
        Ok(r)
    }
}

/// Registers the report and its print form.
pub fn register(m: &mut ModuleBuilder<'_>) {
    m.report(NotesReport).print(print::fs_notes::NotesPrint);
    m.menu(Menu::place(
        ItemRef::report("statements.statement_notes"),
        placement(86, true),
    ));
}
