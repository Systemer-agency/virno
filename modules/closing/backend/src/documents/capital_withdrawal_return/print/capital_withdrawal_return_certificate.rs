//! «Довідка-розрахунок зменшення податку на виведений капітал», the default print form of the
//! document `closing.capital_withdrawal_return` (пп. 137.10.5 ПКУ).
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the content of the operation (what came back, the operation it follows, the
//! counterparty), its measures (the base and the tax of the operation, the earlier returns, the
//! returned amount, the decrease and the decrease in words, the row of the appendix ДІЯ), the
//! accounting entry, and the positions and names of the persons responsible for the operation (the
//! head and the chief accountant).

use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, Table};
use print::{format, words};

use crate::documents::capital_withdrawal_return::{
    CapitalWithdrawalReturn, ReturnHeader, operation_of,
};
use crate::print::common::{CertificateData, certificate_signatures, info};

/// Code of the form.
pub const CAPITAL_WITHDRAWAL_RETURN_PRINT: &str = "closing.capital_withdrawal_return_certificate";

const TEMPLATE: &str = include_str!("../../../../templates/capital_withdrawal_return.typ");

/// Title of the form.
const TITLE: &str = "Довідка-розрахунок зменшення податку на виведений капітал";

pub struct CapitalWithdrawalReturnCertificate;

/// Form data.
pub fn certificate_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<CertificateData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let read = ctx.read();
    let op = operation_of(&read, doc)?;
    let h = ReturnHeader::read_draft(&doc.header).strict()?;
    // saturate: a draft without its amount yet prints as 0
    let amount = h.amount.unwrap_or(Amount::ZERO);
    // saturate: a draft without its amount yet prints as 0
    let tax = h.tax.unwrap_or(Amount::ZERO);
    // saturate: printing a draft without the kind of the return yet gives an empty label and row
    let (label, row) = h.return_kind.map_or(("", ""), |k| (k.label(), k.row()));
    let mut lines = vec![
        info("Дата повернення", format::date(doc.date)),
        info("Що повернуто", label),
    ];
    if let Some(o) = &op {
        lines.push(info(
            "Операція",
            format!(
                "{} № {} від {}",
                o.kind.label(),
                o.doc.number,
                format::date(o.doc.date)
            ),
        ));
    }
    if let Some(cp) = h.counterparty {
        lines.push(info("Контрагент", names.get(&cp.id().to_string())));
    }
    lines.push(info(
        "Підстава",
        "резидент Дія Сіті — платник податку на особливих умовах: сплачений податок у відповідній сумі зменшує податкові зобов'язання періоду повернення (пп. 137.10.5 ПКУ)",
    ));
    lines.push(info(
        "Додаток ДІЯ",
        format!("рядок {row} (зі знаком «–»), рядок 41"),
    ));
    let mut t = Table::new(vec![Col::text("Показник", 4), Col::number("Сума, грн")]).size(90);
    if let Some(o) = &op {
        t.row(vec![
            "База оподаткування операції".into(),
            format::amount(o.base),
        ]);
        t.row(vec![
            "Податок на виведений капітал за операцією".into(),
            format::amount(o.tax),
        ]);
        if !o.returned_before.is_zero() {
            t.row(vec![
                "Повернуто раніше".into(),
                format::amount(o.returned_before),
            ]);
        }
    }
    t.row(vec![
        "Повернуто цим документом".into(),
        format::amount(amount),
    ]);
    t.bold_row(vec![
        "Зменшення податку (податок операції × повернуто / база)".into(),
        format::amount(tax),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let entries: Vec<String> = Correspondence::document(ctx, doc)?
        .lines()
        .into_iter()
        .map(|l| format!("{l} (сторно)"))
        .collect();
    Ok(CertificateData {
        frame: Frame::document(ctx, doc, TITLE),
        title: TITLE,
        number: doc.number.clone(),
        date: format::date_long(doc.date),
        signatures: certificate_signatures(&org),
        org,
        info: lines,
        calc: t,
        entries,
        words: words::words_uah(tax),
        note: format!(
            "Зменшення відображається в декларації за податковий (звітний) період, у якому повернуто кошти або майно ({} рік): додаток ДІЯ, рядки {row} і 41, графа 6 рядка 41 — від'ємне значення.",
            chrono::Datelike::year(&doc.date)
        ),
    })
}

impl PrintForm for CapitalWithdrawalReturnCertificate {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CAPITAL_WITHDRAWAL_RETURN_PRINT, TITLE)
            .document(CapitalWithdrawalReturn::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "довідка-розрахунок друкується з документа «Повернення за операцією з виведення капіталу (Дія Сіті)»",
            ));
        };
        data::source(
            TEMPLATE,
            &certificate_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}
