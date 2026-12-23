//! «Довідка-розрахунок податку на виведений капітал», the default print form of the document
//! `closing.capital_withdrawal`.
//!
//! Mandatory details of a primary document (ст. 9 Закону № 996-XIV): the title, number and date,
//! the organization, the content of the operation (its kind, the counterparty, the basis document),
//! its measures (the base, the rate, the non-resident's income tax that reduces the tax, the tax
//! and the tax in words), the accounting entry, and the positions and names of the persons
//! responsible for the operation (the head and the chief accountant).

use chrono::Datelike;
use engine::prelude::*;
use engine::typed::{FieldSet, Kind};
use kernel::{Percent, Rounding};
use print::correspondence::Correspondence;
use print::data::{self, Col, Frame, Table};
use print::{format, words};

use crate::documents::capital_withdrawal::{CapitalWithdrawal, WithdrawalHeader, rate_or_none};
use crate::print::common::{CertificateData, certificate_signatures, info};
use crate::queries::capital_tax::{
    CapitalTaxPeriod, Deduction, WithdrawalKind, deadlines, tax_period, used_credit,
};

/// Code of the form.
pub const CAPITAL_WITHDRAWAL_PRINT: &str = "closing.capital_withdrawal_certificate";

const TEMPLATE: &str = include_str!("../../../../templates/capital_withdrawal.typ");

/// Title of the form.
const TITLE: &str = "Довідка-розрахунок податку на виведений капітал";

pub struct CapitalWithdrawalCertificate;

/// «Видаткова накладна № РН-000001 від 20.11.2026» of the basis document.
fn basis_text(
    ctx: &PrintCtx<'_>,
    basis: Option<engine::typed::Link<engine::links::Executes, engine::typed::AnyDoc>>,
) -> Result<Option<String>> {
    let Some(id) = basis else {
        return Ok(None);
    };
    let Some(basis) = ctx.document_opt(&id.id())? else {
        return Ok(None);
    };
    let label = ctx
        .app()
        .document_meta(&basis.doc_type)
        .map(|m| m.label.clone())
        // saturate: a basis of a type without metadata prints without its kind
        .unwrap_or_default();
    Ok(Some(format!(
        "{label} № {} від {}",
        basis.number,
        format::date(basis.date)
    )))
}

/// Form data.
pub fn certificate_data(ctx: &PrintCtx<'_>, doc: &Document) -> Result<CertificateData> {
    let org = ctx.organization(&doc.org, doc.date)?;
    let names = ctx.names();
    let h = WithdrawalHeader::read_draft(&doc.header).strict()?;
    // saturate: the print of a draft without its kind yet
    let kind = h.kind.unwrap_or(WithdrawalKind::Other);
    // saturate: the print of a draft without its kind yet
    let base = h.base.unwrap_or(Amount::ZERO);
    // saturate: the print of a draft without its kind yet
    let credit = h.nonresident_tax.unwrap_or(Amount::ZERO);
    // saturate: the print of a draft without its kind yet
    let tax = h.tax.unwrap_or(Amount::ZERO);
    // saturate: a draft on a date without the rate prints 0 (its posting refuses)
    let rate = rate_or_none(&ctx.read(), Some(kind), doc.date)?.unwrap_or(Percent::ZERO);
    let rate_text = format!("{}%", rate.value().normalize()).replace('.', ",");
    let used = used_credit(base, rate, credit);
    let mut lines = vec![
        info("Дата операції", format::date(doc.date)),
        info("Вид операції", kind.label()),
    ];
    if let Some(cp) = h.counterparty {
        lines.push(info("Контрагент", names.get(&cp.id().to_string())));
    }
    if let Some(b) = basis_text(ctx, h.basis)? {
        lines.push(info("Документ-підстава", b));
    }
    lines.push(info(
        "Підстава нарахування",
        "резидент Дія Сіті — платник податку на особливих умовах (п. 141.10, п. 135.2 ПКУ)",
    ));
    lines.push(info(
        "Ставка податку",
        format!("{rate_text} ({})", kind.rate_basis()),
    ));
    let mut t = Table::new(vec![Col::text("Показник", 4), Col::number("Сума, грн")]).size(90);
    // The whole payment and the deductions that the base is computed from.
    // saturate: an operation with the base entered without a payment has no payment line
    let payment = h.payment.unwrap_or(Amount::ZERO);
    if payment.is_positive() {
        t.row(vec!["Сума виплати".into(), format::amount(payment)]);
        for d in Deduction::ALL {
            let amount = d.amount_of(&h);
            if amount.is_positive() {
                t.row(vec![
                    format!("Вирахування: {}", d.label()),
                    format::amount(amount),
                ]);
            }
        }
        // The reduction of the dividends by the taxable object of the year of the profit, shown so
        // that the payment, the deductions and the reduction add up to the base.
        if let Some(reduction) = h.pre_transition_reduction.filter(|r| r.is_positive()) {
            t.row(vec![
                "Зменшення на об'єкт оподаткування року прибутку (абз. 2 п. 60 підрозд. 4 розд. XX ПКУ)"
                    .into(),
                format::amount(reduction),
            ]);
        }
    }
    t.row(vec!["База оподаткування".into(), format::amount(base)]);
    t.row(vec![
        format!("Податок за ставкою {rate_text} (база × ставка)"),
        format::amount(base.percent(rate, Rounding::Kopeck)),
    ]);
    if !credit.is_zero() {
        t.row(vec![
            "Податок на доходи нерезидента, нарахований (сплачений) за п. 141.4 ПКУ".into(),
            format::amount(credit),
        ]);
        t.row(vec![
            "  з нього зменшує податок операції (не більше суми податку, пп. 137.10.1 ПКУ)".into(),
            format::amount(used),
        ]);
    }
    t.bold_row(vec![
        "Податок на виведений капітал".into(),
        format::amount(tax),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    let entries = Correspondence::document(ctx, doc)?.lines();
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
        note: deadline_note(ctx, doc)?,
    })
}

/// The note on the term of payment by the reporting period in force on the date of the
/// operation (parameter `closing.diia_capital_tax_period`): the year or the quarter.
fn deadline_note(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    let read = ctx.read();
    // From which day the 10 days of payment count (the policy option).
    let count = engine::calendar::PaymentCount::of_policy(&read.policy(&doc.org, doc.date)?)?;
    let cal = engine::calendar::NormCalendar::load(&read)?;
    if let Some(end) = crate::queries::capital_tax::loss_of_status_end(&read, &doc.org, doc.date)?
        .filter(|e| doc.date <= *e)
    {
        // пп. 137.10.8 «б»: the annual declaration covers the period ending with the quarter in
        // which the status is lost, and the 60 days of пп. 49.18.3 count from the end of that
        // quarter.
        let (filing, payment) =
            crate::queries::capital_tax::loss_of_status_deadlines(&cal, end, count)?;
        return Ok(format!(
            "Податок нараховано датою операції. Статус резидента Дія Сіті втрачено, особливі умови діють до {}. Сплата — у строк {}: подання до {}, сплата до {} (пп. 49.18.3, п. 49.20, п. 57.1 ПКУ).",
            format::date(end),
            crate::queries::capital_tax::loss_of_status_declaration(end),
            format::date(filing),
            format::date(payment)
        ));
    }
    let period = tax_period(&read, doc.date)?;
    let (end, text) = match period {
        CapitalTaxPeriod::Year => (
            kernel::dates::last_day_of_year(doc.date),
            format!("річної декларації за {} рік", doc.date.year()),
        ),
        CapitalTaxPeriod::Quarter => {
            let q = (doc.date.month() - 1) / 3 + 1;
            let end = Period::new(doc.date.year(), q * 3)
                .map_err(|e| Error::internal(e.to_string()))?
                .last_day();
            (
                end,
                format!(
                    "декларації за звітний період, що закінчується {}",
                    format::date(end)
                ),
            )
        }
    };
    let (filing, payment) = deadlines(&cal, end, period, count)?;
    Ok(format!(
        "Податок нараховано датою операції. Сплата — у строк {text}: подання до {}, сплата до {} (п. 49.18, п. 57.1 ПКУ).",
        format::date(filing),
        format::date(payment)
    ))
}

impl PrintForm for CapitalWithdrawalCertificate {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(CAPITAL_WITHDRAWAL_PRINT, TITLE)
            .document(CapitalWithdrawal::CODE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "довідка-розрахунок друкується з документа «Операція з виведення капіталу (Дія Сіті)»",
            ));
        };
        data::source(
            TEMPLATE,
            &certificate_data(ctx, doc)?,
            data::document_file_name(TITLE, doc),
        )
    }
}
