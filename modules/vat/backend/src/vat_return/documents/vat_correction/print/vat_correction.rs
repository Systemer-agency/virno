//! «Уточнюючий розрахунок податкових зобов'язань з ПДВ» (`vat.correction`): the printed copy of the
//! clarifying calculation (наказ МФУ від 28.01.2016 № 21 у ред. наказу № 400). It has the reporting
//! period and the period being clarified (рядки 02, 03, 031), the payer (рядки 04–06), the return
//! lines in columns 4 «Показник, який уточнюється», 5 «Уточнений показник», 6 «Різниця» for both
//! columns А (volume) and Б (VAT), the fine (рядок 18.1), line 18.2 and the signatures of the
//! director and the chief accountant (рядки HBOS, HBUH; ст. 9 Закону № 996-XIV: посади, підписи
//! осіб, відповідальних за операцію). The electronic form is filed as J0217026 / F0217026
//! (`regforms`).

use engine::prelude::*;
use print::data::{self, Col, Table};
use print::format;

use engine::typed::FieldSet;

use crate::vat_return::documents::vat_correction::{
    LINES_TABLE, VAT_CORRECTION, VatCorrectionHeader,
};
use crate::vat_return::domain::lines::{L15, L19_1, Line};

pub const VAT_CORRECTION_FORM: &str = "vat.correction";

const TEMPLATE: &str = include_str!("../../../../../templates/vat_correction.typ");

pub struct VatCorrectionForm;

/// The code and text of a line in the clarifying calculation form where they differ from the
/// return: line 15 of the return is line 15.1 of the calculation (the clarifying calculation form,
/// наказ № 21 у ред. наказу № 400). The program does not fill line 15.2, the recalculation of the
/// share of non-current assets bought before 01.07.2015.
fn clarified_row(line: &Line) -> Option<(&'static str, &'static str)> {
    (*line == L15).then_some((
        "15.1",
        "Коригування податкового кредиту згідно з підпунктом 192.1.1 пункту 192.1 статті 192 розділу V Кодексу у випадку повернення товару/послуги або суми попередньої оплати за відсутності реєстрації розрахунку коригування в Єдиному реєстрі податкових накладних",
    ))
}

fn blank_zero(a: Amount) -> String {
    if a.is_zero() {
        String::new()
    } else {
        format::amount(a)
    }
}

impl PrintForm for VatCorrectionForm {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(VAT_CORRECTION_FORM, "Уточнюючий розрахунок з ПДВ")
            .document(VAT_CORRECTION)
            .default_form()
            .landscape()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Document(doc) = input else {
            return Err(Error::internal(
                "«Уточнюючий розрахунок» друкується з документа",
            ));
        };
        let title = "Уточнюючий розрахунок з ПДВ";
        let org = ctx.organization(&doc.org, doc.date)?;
        let h = VatCorrectionHeader::read_draft(&doc.header).strict()?;
        let fig = &h.figures;
        let clarified: Option<Period> = h.period;
        let mut t = Table::new(vec![
            Col::center("Код рядка"),
            Col::text("Рядки декларації", 6),
            Col::center("Колонка"),
            Col::number("Показник, який уточнюється (4)"),
            Col::number("Уточнений показник (5)"),
            Col::number("Різниця (6)"),
        ])
        .numbers();
        for r in doc.table(LINES_TABLE)? {
            let is_19_1 = r.code.as_ref() == Some(&L19_1);
            let (code, label) = match r.code.as_ref().and_then(clarified_row) {
                Some((code, label)) => (code.to_string(), label.to_string()),
                None => (
                    // saturate: a row without a code prints blank
                    r.code.map(|c| c.to_string()).unwrap_or_default(),
                    // saturate: a row without a label prints blank
                    r.label.unwrap_or_default(),
                ),
            };
            let (bb, ba, bd) = (r.base_before, r.base_after, r.base_diff);
            let (vb, va, vd) = (r.vat_before, r.vat_after, r.vat_diff);
            let has_a = !(bb.is_zero() && ba.is_zero());
            let has_b = !(vb.is_zero() && va.is_zero());
            if !has_a && !has_b {
                continue;
            }
            if has_a {
                t.row(vec![
                    code.clone(),
                    label.clone(),
                    if is_19_1 { "графа 3" } else { "А" }.to_string(),
                    blank_zero(bb),
                    blank_zero(ba),
                    blank_zero(bd),
                ]);
            }
            if has_b {
                t.row(vec![
                    if has_a { String::new() } else { code.clone() },
                    if has_a { String::new() } else { label.clone() },
                    "Б".to_string(),
                    blank_zero(vb),
                    blank_zero(va),
                    blank_zero(vd),
                ]);
            }
        }
        // saturate: no penalty: zero
        let penalty = fig.penalty.unwrap_or(Amount::ZERO);
        // saturate: no reduction of the liability: zero
        let reduction = fig.liability_reduction_applied.unwrap_or(Amount::ZERO);
        let mut summary = vec![
            json!(["18.1. Сума штрафу (графа 6)", blank_zero(penalty)]),
            json!([
                "Підстава штрафу",
                // saturate: no penalty note: blank
                fig.penalty_note.clone().unwrap_or_default()
            ]),
        ];
        if reduction.is_positive() {
            summary.push(json!([
                "18.2. Зменшення несплаченого залишку податкових зобов'язань",
                format::amount(reduction)
            ]));
            summary.push(json!([
                "Залишок, не сплачений на момент подання (довідково)",
                // saturate: a blank field of a draft prints as zero, as the form shows it
                format::amount(fig.unpaid_liabilities.unwrap_or(Amount::ZERO))
            ]));
        }
        summary.push(json!([
            "Різниця рядка 21",
            // saturate: no carry mode: blank
            fig.carry_mode.map(|m| m.label()).unwrap_or_default()
        ]));
        if let Some(f) = fig.interest_forecast
            && f.is_positive()
        {
            summary.push(json!(["Прогноз пені (нараховує ДПС)", format::amount(f)]));
        }
        let head = vec![
            json!([
                "02. Звітний (податковий) період",
                Period::of(doc.date).label_ua()
            ]),
            json!([
                "03. Звітний (податковий) період, що уточнюється",
                // saturate: no clarified period: blank
                clarified.map(Period::label_ua).unwrap_or_default()
            ]),
            json!([
                "031. Показники періоду вже уточнювалися",
                // saturate: a blank mark means not corrected before
                if fig.already_corrected.unwrap_or(false) {
                    "так"
                } else {
                    "ні"
                }
            ]),
            json!(["04. Платник", org.full_name.clone()]),
            json!([format!("041. {}", org.code_label), org.code.clone()]),
            json!(["05. ІПН платника ПДВ", org.ipn.clone()]),
            json!(["06. Податкова адреса", org.address.clone()]),
            // saturate: a blank field of a draft prints blank
            json!(["Що уточнюється", fig.basis.clone().unwrap_or_default()]),
            json!([
                "Документ в обліку",
                format!("{} від {}", doc.number, format::date(doc.date))
            ]),
        ];
        let mut frame = data::document_frame(ctx, doc, title);
        frame["landscape"] = json!(true);
        let data = json!({
            "frame": frame,
            "formRef": [
                "ЗАТВЕРДЖЕНО",
                "Наказ Міністерства фінансів України",
                "28 січня 2016 року № 21",
                "(у редакції наказу Міністерства фінансів України",
                "від 09 серпня 2024 року № 400)",
            ],
            "title": "Уточнюючий розрахунок податкових зобов'язань з податку на додану вартість у зв'язку з виправленням самостійно виявлених помилок",
            "head": head,
            "lines": t.to_json(),
            "summary": summary,
            "signatures": print::generic::responsible_signatures(&org),
            "note": "Уточнюючий розрахунок подається в електронній формі (J0217026 / F0217026) з кваліфікованим електронним підписом (п. 49.4 ПКУ). Цей примірник — друкований вигляд.",
        });
        Ok(PrintSource::new(
            TEMPLATE,
            data,
            data::document_file_name(title, doc),
        ))
    }
}
