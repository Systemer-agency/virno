//! `hr.military_check_journal`: «Журнал обліку результатів перевірок» (додаток 9 Порядку № 1487),
//! for the report `hr.military_check_journal` and the document `hr.military_reconciliation`.
//!
//! The columns are those of the text of the Порядок.

use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::format;
use serde::Serialize;

use crate::hr::documents::military_reconciliation::MILITARY_RECONCILIATION;
use crate::hr::print::common::data_value;
use crate::hr::queries::military::journal_row;
use crate::hr::reports::common::{OrgParams, read_params};
use crate::print::common::{org_block, source};

/// The data of the template `military_check_journal.typ`.
#[derive(Serialize, Debug, Clone, PartialEq)]
struct CheckJournalData {
    frame: Value,
    org: Value,
    caption: String,
    subtitle: &'static str,
    rows: Value,
}

pub const MILITARY_CHECK_JOURNAL: &str = "hr.military_check_journal";

const CHECK_JOURNAL_TEMPLATE: &str =
    include_str!("../../../../../templates/military_check_journal.typ");

/// «Журнал обліку результатів перевірки стану військового обліку…» (додаток 9 Порядку № 1487).
pub struct MilitaryCheckJournalPrint;

impl PrintForm for MilitaryCheckJournalPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            MILITARY_CHECK_JOURNAL,
            "Журнал обліку результатів перевірок (додаток 9)",
        )
        .report("hr.military_check_journal")
        .document(MILITARY_RECONCILIATION)
        .default_form()
        .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let (org_id, caption, rows, file) = match input {
            PrintInput::Report { params, result, .. } => {
                let p: OrgParams = read_params(params)?;
                (
                    p.id(),
                    result.subtitle.clone(),
                    result.rows.clone(),
                    format!("Журнал перевірок військового обліку {}", result.subtitle),
                )
            }
            PrintInput::Document(doc) => (
                doc.org,
                format!("{} від {}", doc.number, format::date(doc.date)),
                vec![journal_row(ctx, doc)?],
                data::document_file_name("Журнал перевірок військового обліку", doc),
            ),
            PrintInput::CatalogItem(_) => {
                return Err(Error::internal(
                    "Журнал друкується зі звіту або документа звіряння",
                ));
            }
        };
        let org = ctx.organization(&org_id, ctx.today())?;
        let mut t = Table::new(vec![
            Col::fixed("Дата перевірки (звіряння)", 22, Align::Center),
            Col::text("Найменування посади, ініціали (ініціал власного імені) та прізвище особи, яка провела перевірку (звіряння)", 3),
            Col::text("Результати проведеної перевірки (звіряння), недоліки, висновки та пропозиції", 4),
            Col::text("Рішення керівника", 2),
            Col::text("Відмітка про усунення виявлених недоліків", 2),
        ])
        .size(80)
        .numbers();
        for r in &rows {
            let cell = |k: &str| match r.cells.get(k) {
                Some(Value::String(s)) => s.clone(),
                _ => String::new(),
            };
            let date = kernel::parse_date(&cell("date"))
                .map(format::date)
                // saturate: print: a missing or unreadable value prints as a blank cell (the
                // document was checked when posted)
                .unwrap_or_default();
            let result = [cell("kind"), cell("result")]
                .into_iter()
                .filter(|x| !x.is_empty())
                .collect::<Vec<_>>()
                .join(": ");
            t.row(vec![
                date,
                cell("checkedBy"),
                result,
                cell("decision"),
                cell("fixed"),
            ]);
        }
        t.fit_width(data::LANDSCAPE_WIDTH_MM);
        let title = "Журнал обліку результатів перевірки стану військового обліку";
        let data = CheckJournalData {
            frame: data::report_frame(title, &caption, true),
            org: org_block(&org),
            caption,
            // The columns are those of додаток 9 до Порядку № 1487 (ред. від 27.06.2026, checked
            // against zakon.rada.gov.ua 14.11.2026).
            subtitle: "Додаток 9 до Порядку № 1487",
            rows: t.to_json(),
        };
        Ok(source(CHECK_JOURNAL_TEMPLATE, data_value(&data), file))
    }
}
