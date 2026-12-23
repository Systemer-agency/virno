//! Report `vat.register_credit_documents` «Реєстр документів (п. 201.11-1 ПКУ)»: the documents on
//! which a tax credit was recognized without a tax invoice: a transport ticket, a hotel bill, a
//! bill for communications or by meter readings (пп. «а» п. 201.11 ПКУ), a cash receipt of up to
//! 200 грн a day excluding VAT (пп. «б»).
//!
//! Norms:
//! * ПКУ п. 201.11-1 (Закон № 71-VIII, з 01.01.2015): «Платник податку веде реєстр документів,
//!   зазначених у підпунктах "а" - "в" пункту 201.11 цієї статті». The Code sets no form for the
//!   register, and no approved form was found (unverified: a letter of the DPS on its form). A row
//!   holds what пп. «а», «б» require of the document itself (the total, the VAT, the seller's tax
//!   number, the fiscal number of a receipt), with its kind, number and date, the base and the rate
//!   (lines 10.1–10.3 of the return) and the document in the books that recognized the credit;
//! * it is an accounting register, so its print form has the mandatory details of ч. 4 ст. 9 Закону
//!   № 996-XIV and of п. 3 абз. 2, п. 17 абз. 2 of наказ МФУ № 356 (the form
//!   [`crate::invoices::reports::register_print::CreditDocumentsRegisterForm`]).
//!
//! The rows are the `CREDIT_DOCUMENT` events of `vat_events`, written by the module of the document
//! (the advance report of `mod-cash`). They are dated by the credit, that is, the date of the
//! document in the books, as the return takes them into line 10 (a provisional decision: the date
//! of the advance report), so the VAT of the register for a month equals the VAT of those documents
//! in lines 10.1–10.3 of that month's return. A cash receipt above the daily limit gives no credit
//! without a tax invoice, is not a document of пп. «б» for the credit, and is not in the register.
//! Пп. «в» (the accounting note of п. 36 підрозд. 2 розд. XX ПКУ, the VAT paid before 01.07.2015,
//! within 1095 days) gets no such event from the program: the term ended in 2018.

use engine::accounting::registers::vat_events::{VatDirection, VatEventKind, VatEventRecord};
use engine::core_catalogs::CounterpartyData;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::report::{ColumnKey, period_subtitle};
use engine::typed::{FieldSet, Ref, RegisterRecord, ReportParams};
use engine::vat::VatRate;

use crate::invoices::reports::{BASE, COUNTERPARTY, DATE, KIND, RegisterParams, TOTAL, VAT};

/// Report code.
pub const CODE: &str = "vat.register_credit_documents";
/// The title of the report and of its print form.
pub const TITLE: &str = "Реєстр документів (п. 201.11-1 ПКУ)";

pub struct RegisterCreditDocuments;

const NO: ColumnKey<i64> = ColumnKey::flow("no");
const DOC_NUMBER: ColumnKey<String> = ColumnKey::flow("docNumber");
const DOC_DATE: ColumnKey<Date> = ColumnKey::flow("docDate");
const IPN: ColumnKey<String> = ColumnKey::flow("ipn");
const FISCAL_NUMBER: ColumnKey<String> = ColumnKey::flow("fiscalNumber");
const RATE: ColumnKey<String> = ColumnKey::flow("rate");
const RECORDER: ColumnKey<String> = ColumnKey::flow("recorder");

/// The kind of a п. 201.11 ПКУ document, from the code the event carries (`vatDocument`; the values
/// of «Документ для податкового кредиту» in the advance report). The subparagraph is in the
/// register title, so the column holds only the document's name. An unknown code is shown as is.
fn kind_label(code: &str) -> String {
    match CreditDocumentKind::parse(code) {
        Some(kind) => kind.label(),
        None => code,
    }
    .to_string()
}

/// The documents of п. 201.11 ПКУ that support a tax credit without a tax invoice: the
/// `vatDocument` values of the events this register reads (the advance report writes them).
#[derive(Debug, Clone, Copy, PartialEq, Eq, engine::CodeEnum)]
#[code_enum(closed)]
enum CreditDocumentKind {
    #[value(code = "TRANSPORT_TICKET", label = "Транспортний квиток")]
    TransportTicket,
    #[value(code = "HOTEL_BILL", label = "Готельний рахунок")]
    HotelBill,
    #[value(
        code = "UTILITY_BILL",
        label = "Рахунок за послуги зв'язку чи за показниками приладів обліку"
    )]
    UtilityBill,
    #[value(code = "CASH_RECEIPT", label = "Касовий чек")]
    CashReceipt,
}

/// One row of the register.
struct Row {
    /// The date of the credit (that of the document in the books).
    date: Date,
    recorder: Id,
    line_no: i64,
    kind: String,
    doc_number: String,
    doc_date: Date,
    counterparty: Option<Id>,
    fiscal_number: String,
    rate: Option<VatRate>,
    total: Amount,
    base: Amount,
    vat: Amount,
}

fn rows(
    ctx: &ReadCtx<'_>,
    org: Id,
    from: Date,
    to: Date,
    cp: Option<Ref<Counterparty>>,
) -> Result<Vec<Row>> {
    let f = VatEventRecord::F;
    let mut out = Vec::new();
    for m in ctx.movements(
        &MovementQuery::new(engine::vat::VAT_EVENTS, org)
            .filter(
                DimFilter::new()
                    .dim(f.direction, &VatDirection::In)
                    .dim(f.event, &VatEventKind::DocumentCredit),
            )
            .after(MomentBound::start_of_day(from))
            .through(MomentBound::end_of_day(to)),
    )? {
        let e = VatEventRecord::from_movement(&m)?;
        let counterparty = e.counterparty.map(|r| r.id());
        if cp.is_some() && e.counterparty != cp {
            continue;
        }
        let attrs = m.attrs_as::<engine::vat::attrs::VatEventAttrs>()?;
        // saturate: a detail the event does not carry (a report posted before the field existed) is an empty cell of the register
        let text = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or_default().to_string();
        // A reversal of the event counts as negative.
        let sign = |a: Amount| if m.sign < 0 { -a } else { a };
        // saturate: for an event of a report posted before the writer stored the base and the
        // document date, take the event's amount without VAT and its date
        let base = attrs.base.unwrap_or(e.amount_with_vat - e.vat_amount);
        // saturate: the same — the date of the event
        let doc_date = attrs.doc_date.unwrap_or(m.moment.date);
        out.push(Row {
            date: m.moment.date,
            recorder: m.recorder_id,
            line_no: m.line_no,
            kind: kind_label(&text(&attrs.vat_document)),
            doc_number: text(&attrs.doc_number),
            doc_date,
            counterparty,
            fiscal_number: text(&attrs.fiscal_number),
            rate: attrs.vat_rate,
            total: sign(e.amount_with_vat),
            base: sign(base),
            vat: sign(e.vat_amount),
        });
    }
    // The order of the credit, then of the documents: by date, the document of the books, its row.
    out.sort_by(|a, b| {
        (a.date, a.doc_date, a.recorder, a.line_no)
            .cmp(&(b.date, b.doc_date, b.recorder, b.line_no))
    });
    Ok(out)
}

impl Report for RegisterCreditDocuments {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CODE, TITLE).params(RegisterParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = RegisterParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let mut r = ReportResult::new(
            TITLE,
            period_subtitle(from, to),
            vec![
                NO.column("№ з/п"),
                DATE.column("Дата податкового кредиту"),
                KIND.column("Вид документа"),
                DOC_NUMBER.column("Номер документа"),
                DOC_DATE.column("Дата документа"),
                COUNTERPARTY.column("Продавець (постачальник)"),
                IPN.column("Податковий номер продавця"),
                FISCAL_NUMBER.column("Фіскальний номер РРО (ПРРО)"),
                RATE.column("Ставка ПДВ"),
                TOTAL.column("Загальна сума з ПДВ"),
                BASE.column("Обсяг без ПДВ"),
                VAT.column("ПДВ (податковий кредит)"),
                RECORDER.column("Документ обліку"),
            ],
        );
        let names = ctx.names();
        let mut totals = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for (i, row) in rows(ctx, org, from, to, p.counterparty)?
            .into_iter()
            .enumerate()
        {
            totals.0 += row.total;
            totals.1 += row.base;
            totals.2 += row.vat;
            let (name, ipn) = match row.counterparty {
                Some(id) => (
                    names.get(&id.to_string()),
                    match ctx.catalog_item_opt(&id)? {
                        Some(c) => c.data_draft::<CounterpartyData>().strict()?.ipn,
                        None => None,
                    }
                    .map(|n| n.trim().to_string())
                    // saturate: a seller card without an IPN shows an empty IPN cell, the row stays
                    .unwrap_or_default(),
                ),
                None => (String::new(), String::new()),
            };
            // saturate: a recorder without a title shows an empty cell; the row keeps its link to the document
            let recorder = ctx.document_title(&row.recorder)?.unwrap_or_default();
            // saturate: the row number of a register never reaches i64::MAX
            let no = i64::try_from(i + 1).unwrap_or(i64::MAX);
            // saturate: an event without a rate shows an empty rate cell
            let rate = row.rate.map(|r| r.label().to_string()).unwrap_or_default();
            r.rows.push(
                ReportRow::new(0)
                    .put(&NO, &no)
                    .put(&DATE, &row.date)
                    .put(&KIND, &row.kind)
                    .put(&DOC_NUMBER, &row.doc_number)
                    .put(&DOC_DATE, &row.doc_date)
                    .put(&COUNTERPARTY, &name)
                    .put(&IPN, &ipn)
                    .put(&FISCAL_NUMBER, &row.fiscal_number)
                    .put(&RATE, &rate)
                    .put(&TOTAL, &row.total)
                    .put(&BASE, &row.base)
                    .put(&VAT, &row.vat)
                    .put(&RECORDER, &recorder)
                    .drill_row(
                        RECORDER.key(),
                        &[DOC_NUMBER.key(), TOTAL.key(), BASE.key(), VAT.key()],
                        &Drill::document(row.recorder),
                    ),
            );
        }
        r.totals.put(TOTAL.key(), totals.0);
        r.totals.put(BASE.key(), totals.1);
        r.totals.put(VAT.key(), totals.2);
        Ok(r)
    }
}

#[cfg(test)]
mod tests {
    use super::kind_label;

    /// Each kind of «Документ для податкового кредиту» in the advance report that gives a credit
    /// without a tax invoice has its name; any other code stays visible as is.
    #[test]
    fn kinds_of_the_documents_of_201_11() {
        assert_eq!(kind_label("HOTEL_BILL"), "Готельний рахунок");
        assert_eq!(kind_label("TRANSPORT_TICKET"), "Транспортний квиток");
        assert_eq!(kind_label("CASH_RECEIPT"), "Касовий чек");
        assert_eq!(
            kind_label("UTILITY_BILL"),
            "Рахунок за послуги зв'язку чи за показниками приладів обліку"
        );
        assert_eq!(kind_label("X"), "X");
    }
}
