//! Report `hr.sick_register` «Реєстр листків непрацездатності (ЕЛН)».

use chrono::NaiveDate;
use engine::prelude::*;
use engine::typed::{FieldSet, ReportRowValues, TypedRow};
use kernel::Days;

use crate::domain::text::fmt_date;
use crate::hr::queries::employment::doc_types;
use crate::hr::reports::common::{RangeParams, order_text, read_params};
use crate::payroll::{MaternityLeaveHeader, SickLeaveHeader};

/// A register row: a sick-leave or maternity certificate (ЕЛН). A zero amount is left blank.
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
pub struct SickRegisterRow {
    #[column(label = "№ з/п")]
    pub n: i64,
    #[column(label = "Працівник")]
    pub name: String,
    #[column(label = "Табельний номер")]
    pub tab_number: String,
    #[column(label = "Номер ЕЛН")]
    pub certificate: String,
    #[column(label = "Причина")]
    pub cause: String,
    #[column(label = "З")]
    pub from: NaiveDate,
    #[column(label = "По")]
    pub to: NaiveDate,
    #[column(label = "Календарних днів")]
    pub days: Days,
    #[column(label = "Днів роботодавця")]
    pub employer_days: Days,
    #[column(label = "Сума роботодавця")]
    pub employer_amount: Option<Amount>,
    #[column(label = "Днів ПФУ")]
    pub pfu_days: Days,
    #[column(label = "Сума ПФУ")]
    pub pfu_amount: Option<Amount>,
    #[column(label = "ЕЛН сформовано")]
    pub eln_formed_on: Option<NaiveDate>,
    #[column(label = "Заяву-розрахунок подано")]
    pub claim_date: Option<NaiveDate>,
    #[column(label = "Документ")]
    pub document: String,
}

/// The register totals (zeros included).
#[derive(engine::typed::ReportRow, Debug, Clone, PartialEq)]
struct SickRegisterTotals {
    #[column(label = "Сума роботодавця")]
    employer_amount: Amount,
    #[column(label = "Сума ПФУ")]
    pfu_amount: Amount,
}

/// A money cell of a flow column: a zero is left blank (`ReportRow::amount`).
fn flow(a: Amount) -> Option<Amount> {
    (!a.is_zero()).then_some(a)
}

/// `hr.sick_register` «Реєстр листків непрацездатності (ЕЛН)».
pub struct SickRegister;

impl Report for SickRegister {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of("hr.sick_register", "Реєстр листків непрацездатності (ЕЛН)")
            .params(RangeParams::field_metas())
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: RangeParams = read_params(params)?;
        let org = p.org.id();
        let (from, to) = p.range()?;
        let mut result = ReportResult::new(
            "Реєстр листків непрацездатності (ЕЛН)",
            format!(
                "{}–{}; перші 5 днів — за рахунок роботодавця (абз. 2 ч. 2 ст. 15 Закону № 1105-XIV), за нещасного випадку на виробництві з 04.04.2025 — 17 днів (абз. 3 ч. 3 ст. 36); решта — ПФУ за заявою-розрахунком (ст. 26)",
                fmt_date(from),
                fmt_date(to)
            ),
            SickRegisterRow::columns(),
        );
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![
                doc_types::SICK_LEAVE.into(),
                doc_types::MATERNITY_LEAVE.into(),
            ]),
            status: Some(DocStatus::Posted),
            include_deleted: Some(false),
            ascending: true,
            ..Default::default()
        })?;
        let mut list: Vec<(NaiveDate, String, Document)> = Vec::new();
        for d in docs {
            let (Some(s), Some(e)) = (
                d.header.get_date("startDate")?,
                d.header.get_date("endDate")?,
            ) else {
                continue;
            };
            if e < from || s > to {
                continue;
            }
            let name = d
                .header
                .get_id("employee")?
                .map(|id| ctx.repr(&id.to_string()))
                .transpose()?
                // saturate: a report or a read method shows a missing value as empty (0 / blank);
                // it writes nothing to the books
                .unwrap_or_default();
            list.push((s, name, d));
        }
        list.sort_by_cached_key(|(start, name, _)| (*start, engine::catalog::uk_sort_key(name)));
        let (mut te, mut tp) = (Amount::ZERO, Amount::ZERO);
        for (n, (s, name, d)) in list.into_iter().enumerate() {
            let sick = d.doc_type == doc_types::SICK_LEAVE;
            // saturate: a report or a read method shows a missing value as empty (0 / blank);
            // it writes nothing to the books
            let e = d.header.get_date("endDate")?.unwrap_or(s);
            let tab = match d.header.get_id("employee")? {
                Some(id) => ctx
                    .catalog_item_opt(&id)?
                    .map(|i| i.code)
                    // saturate: a report or a read method shows a missing value as empty (0 / blank);
                    // it writes nothing to the books
                    .unwrap_or_default(),
                None => String::new(),
            };
            let cause = if sick {
                crate::hr::print::common::enum_label(
                    crate::payroll::SICK_CAUSES,
                    &d.header.text_at(SickLeaveHeader::F.cause)?,
                )
            } else {
                "Вагітність і пологи".into()
            };
            let (employer_days, employer, pfu_days, pfu, certificate) = if sick {
                let f = SickLeaveHeader::F;
                (
                    // saturate: blank days count as none (0), as the form shows them
                    d.header.read(f.employer_days)?.map_or(0, Days::get),
                    // saturate: a blank amount means none (0), as the form shows it
                    d.header.read(f.employer_amount)?.unwrap_or(Amount::ZERO),
                    // saturate: blank days count as none (0), as the form shows them
                    d.header.read(f.pfu_days)?.map_or(0, Days::get),
                    // saturate: a blank amount means none (0), as the form shows it
                    d.header.read(f.pfu_amount)?.unwrap_or(Amount::ZERO),
                    d.header.read_or_default(f.certificate)?,
                )
            } else {
                let f = MaternityLeaveHeader::F;
                (
                    0,
                    Amount::ZERO,
                    (e - s).num_days() + 1,
                    // saturate: a blank amount means none (0), as the form shows it
                    d.header.read(f.amount)?.unwrap_or(Amount::ZERO),
                    d.header.read_or_default(f.certificate)?,
                )
            };
            te += employer;
            tp += pfu;
            // The payroll documents «Тимчасова непрацездатність» and «Відпустка у зв'язку з
            // вагітністю та пологами» (m-pay): read by their keys.
            let row = SickRegisterRow {
                n: kernel::count::line_no(n),
                name,
                tab_number: tab,
                certificate,
                cause,
                from: s,
                to: e,
                days: Days::new((e - s).num_days() + 1),
                employer_days: Days::new(employer_days),
                employer_amount: flow(employer),
                pfu_days: Days::new(pfu_days),
                pfu_amount: flow(pfu),
                eln_formed_on: d.header.get_date("elnFormedOn")?,
                claim_date: d.header.get_date("claimDate")?,
                document: order_text(&d),
            };
            result.rows.push(
                ReportRow::of(0, &row).drill(SickRegisterRow::F.document, Drill::document(d.id)),
            );
        }
        result.totals = SickRegisterTotals {
            employer_amount: te,
            pfu_amount: tp,
        }
        .cells();
        Ok(result)
    }
}
