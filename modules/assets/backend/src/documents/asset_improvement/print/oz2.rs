//! The print form of «Поліпшення (модернізація) необоротних активів» (`assets.improvement`): «Акт
//! приймання-здавання відремонтованих, реконструйованих та модернізованих об'єктів», форма № ОЗ-2
//! за зразком типової (Наказ Мінстату України від 29.12.1995 № 352 втратив чинність, наказ
//! Держстату від 22.10.2021 № 266, п. 2).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the enterprise with its ЄДРПОУ code and the
//! director's «ЗАТВЕРДЖУЮ», the number and date, the kind of works (modernization, modification,
//! completion, reconstruction) and the basis, the objects with their inventory numbers and
//! accounts, the initial cost before the improvement, the cost of the improvement and the initial
//! cost after it (П(С)БО 7 п. 14), the total in words, lines for the changes in qualitative
//! characteristics, the conclusion, and the signatures of the commission, of those who handed over
//! and accepted the objects and of the chief accountant.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Align, Col, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::asset_improvement::{ImprovementHeader, ImprovementTables};
use crate::documents::{IMPROVEMENT, improvement_kind_label};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, approve, commission_signatures,
    expect_document, form_ref, number_or_blank,
};

/// The data of the form (`oz2.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Oz2Data {
    frame: Value,
    form_ref: Value,
    org: engine::Party,
    approve: Approve,
    number: String,
    date: String,
    what: &'static str,
    info: [[String; 2]; 3],
    intro: String,
    objects: Table,
    count: usize,
    totals: [[String; 2]; 1],
    words: String,
    changes_title: &'static str,
    conclusion: String,
    commission: Vec<Value>,
    handover: [Value; 2],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
    comment: String,
}

/// Code of the form.
pub const OZ2: &str = "assets.oz2";

const TEMPLATE: &str = include_str!("../../../../templates/oz2.typ");
const TITLE: &str =
    "Акт приймання-здавання відремонтованих, реконструйованих та модернізованих об'єктів";
const LABEL: &str = "Акт приймання-здавання модернізованих об'єктів (ОЗ-2)";

/// «Акт приймання-здавання відремонтованих, реконструйованих та модернізованих об'єктів»
/// (ОЗ-2).
pub struct Oz2;

impl PrintForm for Oz2 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(OZ2, LABEL)
            .document(IMPROVEMENT)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut objects = Table::new(vec![
            Col::fixed("№ з/п", 10, Align::Center),
            Col::text("Найменування об'єкта", 1),
            Col::fixed("Інвентарний номер", 20, Align::Center),
            Col::fixed("Рахунок, субрахунок", 18, Align::Center),
            Col::fixed("Первісна вартість до поліпшення, грн", 25, Align::Right),
            Col::fixed("Вартість робіт (поліпшення), грн", 25, Align::Right),
            Col::fixed("Первісна вартість після поліпшення, грн", 25, Align::Right),
        ])
        .size(75)
        .numbers();
        let (mut before, mut amount, mut after) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let rows = doc.table_draft(ImprovementTables::F.assets).strict()?;
        for (i, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            let (b, a, c) = (
                // saturate: a blank field of a draft prints as zero, as the form shows it
                row.cost_before.unwrap_or(Amount::ZERO),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                row.amount.unwrap_or(Amount::ZERO),
                // saturate: a blank field of a draft prints as zero, as the form shows it
                row.cost_after.unwrap_or(Amount::ZERO),
            );
            before += b;
            amount += a;
            after += c;
            objects.row(vec![
                (i + 1).to_string(),
                obj.name,
                obj.inventory,
                obj.account,
                format::amount(b),
                format::amount(a),
                format::amount(c),
            ]);
        }
        let count = objects.rows.len();
        objects.bold_row(vec![
            String::new(),
            "Разом".to_string(),
            String::new(),
            String::new(),
            format::amount(before),
            format::amount(amount),
            format::amount(after),
        ]);
        objects.fit_width(data::PORTRAIT_WIDTH_MM);
        let h = ImprovementHeader::read_draft(&doc.header).strict()?;
        let kind = improvement_kind_label(h.kind);
        let date = format::date(doc.date);
        let data = Oz2Data {
            frame: data::document_frame(ctx, doc, TITLE),
            form_ref: form_ref("ОЗ-2"),
            approve: approve(&org),
            number: number_or_blank(doc),
            date: format::date_long(doc.date),
            what: "приймання-здавання відремонтованих, реконструйованих та модернізованих об'єктів",
            info: [
                ["Вид робіт".into(), kind.to_string()],
                ["Дата приймання об'єктів".into(), date.clone()],
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                ["Підстава".into(), h.reason.unwrap_or_default()],
            ],
            intro: format!(
                "Комісія, призначена {COMMISSION_ORDER}, провела огляд об'єктів після виконаних робіт (вид робіт: {}) і встановила таке:",
                kind.to_lowercase()
            ),
            objects,
            count,
            totals: [[
                "Разом вартість робіт (поліпшення)".into(),
                format::amount(amount),
            ]],
            words: words::words_uah(amount),
            changes_title: "Зміни якісних (технічних) характеристик об'єктів унаслідок робіт",
            conclusion: format!(
                "Висновок комісії: роботи виконано, об'єкти прийнято з {date}; вартість робіт збільшує первісну вартість об'єктів (НП(С)БО 7 «Основні засоби», п. 14)."
            ),
            commission: commission_signatures(),
            handover: [
                Signature::new("Об'єкти здав", "", &engine::kernel::SignatoryName::BLANK).to_json(),
                Signature::new("Об'єкти прийняв", "", &engine::kernel::SignatoryName::BLANK)
                    .to_json(),
            ],
            accounting_note: "Відмітка бухгалтерії: зміни первісної вартості внесено до інвентарних карток.",
            chief_accountant: [Signature::new(
                "Головний бухгалтер",
                "Головний бухгалтер",
                &org.accountant_name,
            )
            .to_json()],
            comment: doc.comment.clone(),
            org,
        };
        Ok(
            data::source(TEMPLATE, &data, data::document_file_name("Акт ОЗ-2", doc))?
                .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
        )
    }
}
