//! «Звіт комісіонера про продаж товарів» (`consignment.report`), the print form of «Звіт
//! комісіонера»: the number and the date of the agent's report, its period, the committent, the
//! agent, the contract, the goods sold (item, unit, quantity, price, amount, VAT), the proceeds,
//! the agent's fee with its VAT, what was withheld and what is due to the committent; «Звіт склав
//! (комісіонер)» / «Звіт прийняв (комітент)» (ЦКУ ст. 1022 ч. 1; ст. 9 Закону № 996-XIV).

use engine::prelude::*;
use engine::typed::{Kind, TypedRow};
use print::{format, words};

use crate::documents::codes::ConsignmentReport;
use crate::documents::consignment_report::{
    ConsignmentReportHeader, ConsignmentReportTables, ReportLine,
};
use crate::documents::lines::priced_table;
use crate::print::common::{
    Form, contract_text, counterparty, document, our_signature, their_signature,
};

/// Code of the form.
pub const CONSIGNMENT_REPORT_FORM: &str = "consignment.report";

const TITLE: &str = "Звіт комісіонера про продаж товарів";
const TEMPLATE: &str = include_str!("../../../../templates/consignment_report.typ");

/// «Звіт комісіонера про продаж товарів».
pub struct ConsignmentReportForm;

impl PrintForm for ConsignmentReportForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CONSIGNMENT_REPORT_FORM, TITLE)
            .document(ConsignmentReport::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = document(input, TITLE)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let payer = ctx.is_vat_payer(&doc.org, doc.date)?;
        let f = ConsignmentReportHeader::F;
        let (table, total, vat) = priced_table(
            ctx,
            doc,
            ConsignmentReportTables::F.goods,
            ReportLine::F.price,
            f.contract,
            payer,
        )?;
        // saturate: a blank field of a draft prints as zero, as the form shows it
        let fee = doc.header.read(f.fee_amount)?.unwrap_or_default();
        // A blank field of a draft prints as zero, as the form shows it.
        let percent = doc.header.read_or_default(f.fee_percent)?;
        let fee_vat = super::super::input_vat(ctx, doc)?.vat;
        // A blank flag prints as no.
        let withheld = if doc.header.read_or_default(f.withhold_fee)? {
            fee
        } else {
            Amount::ZERO
        };
        let report = {
            // saturate: a blank text field of a draft prints blank, to be filled in by hand
            let number = doc.header.read(f.agent_report_number)?.unwrap_or_default();
            let date = doc.header.read(f.agent_report_date)?;
            match (number.trim(), date) {
                ("", None) => String::new(),
                (n, Some(d)) if !n.is_empty() => format!("№ {n} від {}", format::date(d)),
                (n, None) => format!("№ {n}"),
                (_, Some(d)) => format!("від {}", format::date(d)),
            }
        };
        let period = match (
            doc.header.read(f.period_from)?,
            doc.header.read(f.period_to)?,
        ) {
            (Some(f), Some(t)) => format!("з {} по {}", format::date(f), format::date(t)),
            _ => String::new(),
        };
        let mut totals = vec![("Разом виручка".to_string(), format::amount(total))];
        if payer {
            totals.push(("у т. ч. ПДВ".to_string(), format::amount(vat)));
        }
        let fee_label = format!(
            "Винагорода комісіонера ({} %)",
            format::decimal(percent.value(), 0, 2)
        );
        let fee_text = if fee_vat.is_zero() {
            format::amount(fee)
        } else {
            format!(
                "{}, у т. ч. ПДВ {}",
                format::amount(fee),
                format::amount(fee_vat)
            )
        };
        totals.push((fee_label, fee_text));
        totals.push(("Утримано з виручки".to_string(), format::amount(withheld)));
        totals.push((
            "До перерахування комітенту".to_string(),
            format::amount(total - withheld),
        ));
        let form = Form {
            title: TITLE.into(),
            parties: vec![
                ("Комітент".into(), Some(org.clone())),
                (
                    "Комісіонер".into(),
                    counterparty(ctx, doc, doc.header.read(f.counterparty)?)?,
                ),
            ],
            info: vec![
                (
                    "Договір комісії".into(),
                    contract_text(ctx, doc.header.read(f.contract)?)?,
                ),
                ("Звіт комісіонера".into(), report),
                ("Звітний період".into(), period),
            ],
            sections: vec![("Продані товари".into(), table)],
            totals,
            words: words::words_uah(total),
            words_label: "Разом виручка".into(),
            signatures: vec![
                their_signature("Звіт склав (комісіонер)"),
                our_signature("Звіт прийняв (комітент)", &org),
            ],
            ..Default::default()
        };
        form.source(ctx, doc, TEMPLATE)
    }
}
