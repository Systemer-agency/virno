//! «Акт вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних
//! активів», типова форма № НА-3 (наказ Міністерства фінансів України від 22.11.2004 № 732 «Про
//! затвердження типових форм первинного обліку об'єктів права інтелектуальної власності у складі
//! нематеріальних активів», Порядок, розд. 3 п. 3.1–3.4), is the print form of «Вибуття необоротних
//! активів» (`assets.disposal`) by liquidation for the intangible assets (121–127). The tangible
//! assets of the same document are printed on ОЗ-3 ([`super::oz3::Oz3`]).
//!
//! One act per object (each from a new page; the acts of a document with several intangible assets
//! are numbered «…/1», «/2», as НА-1). The columns of the form: 1 the number; 2 the name of the
//! object; 3 the title document of the rights; 4 the date the right arose; 5 the owner of the
//! right; 6 the useful life; 7–8 the debit (account, analytical code); 9–10 the credit; 11 the date
//! of the disposal; 12 the initial (revalued) cost; 13 the residual value «на останнє число місяця
//! вибуття» (п. 3.2: the document accrues the depreciation of the month); 14 the liquidation value;
//! 15 notes. Then come the commission, the legal conditions of the disposal (п. 3.3: the reason in
//! the document), the place, the conclusion, the person responsible for the use and the mark of the
//! accounting department (п. 3.4: the first copy goes to the accounting department). The card does
//! not store columns 3–5, so they are blanks to fill in by hand.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::data::{self, Align, Col, Signature, Table};
use print::{format, words};
use serde::Serialize;

use super::oz3::{rows, written_off};
use crate::documents::asset_commissioning::print::na1::is_intangible;
use crate::documents::asset_disposal::{DisposalHeader, DisposalOpKind};
use crate::documents::{DISPOSAL, residual_account_of};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, account_of, approve,
    commission_signatures, expect_document, is_sale, na_form_ref, number_or_blank,
};

/// Code of the form.
pub const NA3: &str = "assets.na3";

const TEMPLATE: &str = include_str!("../../../../templates/na3.typ");
const TITLE: &str = "Акт вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних активів";
const LABEL: &str = "Акт вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних активів (НА-3)";

/// The data of the form (`na3.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Na3Data {
    frame: Value,
    form_ref: Value,
    org: engine::Party,
    approve: Approve,
    date: String,
    what: &'static str,
    intro: String,
    acts: Vec<Na3Act>,
    suitability: &'static str,
    conclusion: String,
    commission: Vec<Value>,
    responsible: [Value; 1],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
    comment: String,
}

/// One act: an object, its graphs and its details.
#[derive(Serialize)]
struct Na3Act {
    number: String,
    objects: Table,
    details: Vec<[String; 2]>,
    words: String,
}

/// «Акт вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних
/// активів» (НА-3).
pub struct Na3;

impl PrintForm for Na3 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(NA3, LABEL)
            .document(DISPOSAL)
            .default_form()
    }

    /// A liquidation with an intangible asset.
    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        if is_sale(doc)? {
            return Ok(false);
        }
        for row in rows(doc)? {
            if let Some(asset) = row.asset
                && let Some(item) = ctx.catalog_item_opt(&asset.id())?
                && is_intangible(&account_of(&item)?)
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let values = written_off(ctx, doc)?;
        let h = DisposalHeader::read_draft(&doc.header).strict()?;
        let residual_account = residual_account_of(h.expense.as_ref(), DisposalOpKind::Liquidation);
        // saturate: with no reason entered, the line of the legal conditions is left blank to fill
        // in
        let reason = h.reason.unwrap_or_default().trim().to_string();
        let date = format::date(doc.date);
        let number = number_or_blank(doc);
        let mut objects: Vec<(usize, Id, Obj)> = Vec::new();
        for (index, row) in rows(doc)?.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            if is_intangible(&obj.account) {
                objects.push((index, asset.id(), obj));
            }
        }
        let several = objects.len() > 1;
        let mut acts = Vec::with_capacity(objects.len());
        for (n, (index, id, obj)) in objects.into_iter().enumerate() {
            // saturate: an object the document does not write off yet (a draft) prints zeros
            let w = values.get(&id).copied().unwrap_or_default();
            let (life, liquidation) = match &obj.card {
                Some(c) => (format!("{} міс.", c.life), format::amount(c.residual)),
                // A card that fails validation (a draft may refer to one) gives blanks.
                None => (String::new(), String::new()),
            };
            let mut t = Table::new(vec![
                Col::fixed("1. № з/п", 9, Align::Center),
                Col::text("2. Назва об'єкта права інтелектуальної власності", 1),
                Col::fixed("3. Документ, що підтверджує майнові права", 28, Align::Left),
                Col::fixed("6. Строк корисного використання", 18, Align::Center),
                Col::fixed("7–8. Дебет: рахунок, субрахунок", 18, Align::Center),
                Col::fixed("9–10. Кредит: рахунок, субрахунок", 18, Align::Center),
                Col::fixed("11. Дата вибуття (ліквідації)", 20, Align::Center),
                Col::fixed("12. Первісна (переоцінена) вартість, грн", 22, Align::Right),
                Col::fixed("13. Залишкова вартість, грн", 22, Align::Right),
                Col::fixed("14. Ліквідаційна вартість, грн", 20, Align::Right),
            ])
            .size(70)
            .numbers();
            t.row(vec![
                (index + 1).to_string(),
                obj.name.clone(),
                String::new(),
                life,
                residual_account.clone(),
                obj.account.clone(),
                date.clone(),
                format::amount(w.cost),
                format::amount(w.residual),
                liquidation,
            ]);
            t.fit_width(data::PORTRAIT_WIDTH_MM);
            let details = vec![
                ["Інвентарний номер".to_string(), obj.inventory.clone()],
                ["4. Дата виникнення права".to_string(), String::new()],
                ["5. Власник об'єкта права".to_string(), String::new()],
                [
                    "Правові умови вибуття (ліквідації) об'єкта права інтелектуальної власності"
                        .to_string(),
                    reason.clone(),
                ],
                ["Місце вибуття (ліквідації)".to_string(), String::new()],
                ["15. Примітки".to_string(), String::new()],
            ];
            acts.push(Na3Act {
                number: if several && !number.is_empty() {
                    format!("{number}/{}", n + 1)
                } else {
                    number.clone()
                },
                objects: t,
                details,
                words: words::words_uah(w.residual),
            });
        }
        let data = Na3Data {
            frame: data::document_frame(ctx, doc, TITLE),
            form_ref: na_form_ref("НА-3"),
            approve: approve(&org),
            date: format::date_long(doc.date),
            what: "вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних активів",
            intro: format!(
                "Комісія, яка створена на підставі {COMMISSION_ORDER}, розглянула документи щодо вибуття (ліквідації) об'єкта права інтелектуальної власності у складі нематеріальних активів і встановила таке:"
            ),
            acts,
            suitability: "Об'єкт права інтелектуальної власності придатний / непридатний для реалізації та підлягає / не підлягає ліквідації. Існує / не існує економічна вигода від реалізації об'єкта (непотрібне закреслити).",
            conclusion: format!(
                "Висновок комісії: об'єкт права інтелектуальної власності вибуває (ліквідується) {date}; залишкова вартість визначена за даними бухгалтерського обліку на останнє число місяця вибуття як різниця між первісною вартістю і сумою нарахованої амортизації (Порядок, затверджений наказом Мінфіну № 732, п. 3.2)."
            ),
            commission: commission_signatures(),
            responsible: [Signature::new(
                "Особа, що була відповідальною за використання об'єкта права інтелектуальної власності",
                "",
                &engine::kernel::SignatoryName::BLANK,
            )
            .to_json()],
            accounting_note: "Відмітка бухгалтерії про запис про вибуття в інвентарній картці (форма № НА-2): «____» ______________ 20____ р., інвентарна картка № ________.",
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
            data::source(TEMPLATE, &data, data::document_file_name("Акт НА-3", doc))?
                .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
        )
    }
}
