//! «Акт про зміну стану необоротних активів», the print form of «Зміна стану необоротного активу»
//! (`assets.state_change`), lists the assets taken for reconstruction, modernization, completion,
//! additional equipment or conservation, or returned to use. There is no standard form (the samples
//! of наказ Мінстату № 352 have none; BAS prints «Зміна стану ОЗ»): the act has the mandatory
//! details of Art. 9 of Law 996-XIV: the enterprise with its ЄДРПОУ code and the director's
//! «ЗАТВЕРДЖУЮ», the number and date, the content of the operation (the kind, the basis, the date
//! the depreciation stops or starts again, НП(С)БО 7 п. 29 абз. 3, 4), the objects with their
//! inventory numbers, accounts and carrying amounts, and the signatures of the commission, the
//! materially responsible person and the chief accountant.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Align, Col, Signature, Table};
use print::format;
use serde::Serialize;

use crate::documents::STATE_CHANGE;
use crate::documents::asset_state_change::{StateChangeHeader, StateChangeKind, StateChangeTables};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, approve, commission_signatures,
    expect_document, number_or_blank,
};
use crate::queries::state;

/// The data of the form (`state_change_act.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct StateChangeData {
    frame: Value,
    org: engine::Party,
    approve: Approve,
    number: String,
    date: String,
    what: &'static str,
    info: [[String; 2]; 3],
    intro: String,
    objects: Table,
    count: usize,
    conclusion: String,
    commission: Vec<Value>,
    responsible: [Value; 1],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
    comment: String,
}

/// Code of the form.
pub const STATE_CHANGE_ACT: &str = "assets.state_change_act";

const TEMPLATE: &str = include_str!("../../../../templates/state_change_act.typ");
const TITLE: &str = "Акт про зміну стану необоротних активів";
const LABEL: &str = "Акт про зміну стану необоротних активів";

/// «Акт про зміну стану необоротних активів».
pub struct StateChangeAct;

/// What the commission states about the depreciation, by the kind.
fn conclusion(kind: Option<StateChangeKind>, date: &str) -> String {
    match kind {
        Some(StateChangeKind::Reconstruction | StateChangeKind::Conservation) => format!(
            "Висновок комісії: об'єкти з {date} не використовуються в господарській діяльності; нарахування амортизації (бухгалтерської й податкової) припиняється з місяця, наступного за місяцем переведення (НП(С)БО 7 «Основні засоби», п. 29 абз. 4; ПКУ пп. 138.3.1)."
        ),
        Some(StateChangeKind::Return) | None => format!(
            "Висновок комісії: об'єкти з {date} придатні для корисного використання; нарахування амортизації відновлюється з місяця, наступного за місяцем повернення в експлуатацію, на решту строку корисного використання (НП(С)БО 7 «Основні засоби», п. 29 абз. 3)."
        ),
    }
}

impl PrintForm for StateChangeAct {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(STATE_CHANGE_ACT, LABEL)
            .document(STATE_CHANGE)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let mut objects = Table::new(vec![
            Col::fixed("№ з/п", 10, Align::Center),
            Col::text("Найменування об'єкта", 1),
            Col::fixed("Інвентарний номер", 22, Align::Center),
            Col::fixed("Рахунок, субрахунок", 20, Align::Center),
            Col::fixed("Первісна вартість, грн", 28, Align::Right),
            Col::fixed("Знос, грн", 26, Align::Right),
            Col::fixed("Залишкова вартість, грн", 28, Align::Right),
        ])
        .size(75)
        .numbers();
        let at = MomentBound::start_of_day(doc.date);
        let rows = doc.table_draft(StateChangeTables::F.assets).strict()?;
        for (i, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            let amounts = match &obj.card {
                Some(card) => {
                    let b = state::balances(ctx, &doc.org, card, at)?;
                    [
                        format::amount(b.cost),
                        format::amount(b.accumulated),
                        format::amount(b.book_value()),
                    ]
                }
                None => [String::new(), String::new(), String::new()],
            };
            let [cost, accumulated, book] = amounts;
            objects.row(vec![
                (i + 1).to_string(),
                obj.name,
                obj.inventory,
                obj.account,
                cost,
                accumulated,
                book,
            ]);
        }
        let count = objects.rows.len();
        objects.fit_width(data::PORTRAIT_WIDTH_MM);
        let h = StateChangeHeader::read_draft(&doc.header).strict()?;
        // saturate: a draft without the kind prints a blank to fill in
        let kind_label = h.kind.map_or("", StateChangeKind::label);
        let date = format::date(doc.date);
        let data = StateChangeData {
            frame: data::document_frame(ctx, doc, TITLE),
            approve: approve(&org),
            number: number_or_blank(doc),
            date: format::date_long(doc.date),
            what: "про зміну стану необоротних активів",
            info: [
                ["Вид зміни стану".into(), kind_label.to_string()],
                ["Дата".into(), date.clone()],
                // saturate: with no basis entered, prints a blank to fill in
                ["Підстава".into(), h.reason.unwrap_or_default()],
            ],
            intro: format!(
                "Комісія, призначена {COMMISSION_ORDER}, розглянула стан об'єктів (вид зміни стану: {}) і встановила таке:",
                kind_label.to_lowercase()
            ),
            objects,
            count,
            conclusion: conclusion(h.kind, &date),
            commission: commission_signatures(),
            responsible: [Signature::new(
                "Матеріально відповідальна особа",
                "",
                &engine::kernel::SignatoryName::BLANK,
            )
            .to_json()],
            accounting_note: "Відмітка бухгалтерії: зміну стану внесено до інвентарних карток.",
            chief_accountant: [Signature::new(
                "Головний бухгалтер",
                "Головний бухгалтер",
                &org.accountant_name,
            )
            .to_json()],
            comment: doc.comment.clone(),
            org,
        };
        Ok(data::source(
            TEMPLATE,
            &data,
            data::document_file_name("Акт про зміну стану", doc),
        )?
        .with_file(ASSETS_TYP_PATH, ASSETS_TYP))
    }
}
