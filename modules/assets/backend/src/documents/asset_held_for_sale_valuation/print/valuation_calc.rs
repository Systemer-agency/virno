//! «Розрахунок оцінки необоротних активів, утримуваних для продажу» is the print form of «Оцінка
//! утримуваних для продажу» (`assets.held_for_sale_valuation`): an accounting statement
//! (бухгалтерська довідка). There is no standard form, so the statement carries the mandatory
//! details of Art. 9 of Law 996-XIV: the enterprise with its ЄДРПОУ code and «ЗАТВЕРДЖУЮ» of the
//! director, the number and the date (the balance sheet date), the content of the operation
//! (НП(С)БО 27 розд. II п. 9–11: the lower of the carrying amount and the net realizable value),
//! the objects with their carrying amounts, the expected prices, the costs to sell, the net
//! realizable values, the markdowns and the recoveries with the entries, and the signatures of the
//! persons who made and checked it.

use engine::prelude::*;
use engine::typed::FieldSet;
use print::correspondence::Correspondence;
use print::data::{self, Align, Col, Signature, Table};
use print::format;

use crate::model::accounts::HELD_ACCOUNT;
use serde::Serialize;

use crate::documents::asset_held_for_sale_valuation::{
    HELD_FOR_SALE_VALUATION, MARKDOWN_ACCOUNT, RECOVERY_ACCOUNT, ValuationHeader, ValuationTables,
};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, Obj, approve, expect_document, number_or_blank,
};

/// The data of the form (`valuation_calc.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ValuationData {
    frame: Value,
    org: engine::Party,
    approve: Approve,
    number: String,
    date: String,
    what: &'static str,
    info: [[String; 2]; 2],
    intro: &'static str,
    objects: Table,
    totals: [[String; 2]; 2],
    conclusion: &'static str,
    signers: [Value; 2],
    comment: String,
}

/// Code of the form.
pub const VALUATION_CALC: &str = "assets.held_for_sale_valuation_calc";

const TEMPLATE: &str = include_str!("../../../../templates/valuation_calc.typ");
const TITLE: &str = "Розрахунок оцінки необоротних активів, утримуваних для продажу";
const LABEL: &str = "Розрахунок оцінки утримуваних для продажу";

/// «Розрахунок оцінки необоротних активів, утримуваних для продажу».
pub struct ValuationCalc;

impl PrintForm for ValuationCalc {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(VALUATION_CALC, LABEL)
            .document(HELD_FOR_SALE_VALUATION)
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, LABEL)?;
        let org = ctx.organization(&doc.org, doc.date)?;
        // The columns of the markdown and the recovery name the account pairs of the document's
        // entries.
        let entries = Correspondence::document(ctx, doc)?;
        let markdown = entries.select(|p| p.is(MARKDOWN_ACCOUNT.code(), HELD_ACCOUNT.code()));
        let recovery = entries.select(|p| p.is(HELD_ACCOUNT.code(), RECOVERY_ACCOUNT.code()));
        let mut objects = Table::new(vec![
            Col::fixed("№ з/п", 9, Align::Center),
            Col::text("Об'єкт (інв. №)", 1),
            Col::fixed("Балансова вартість (286), грн", 24, Align::Right),
            Col::fixed("Очікувана ціна без ПДВ, грн", 24, Align::Right),
            Col::fixed("Витрати на продаж, грн", 22, Align::Right),
            Col::fixed("Чиста вартість реалізації, грн", 24, Align::Right),
            Col::fixed(
                &format!("{}, грн", markdown.labelled("Уцінка")),
                22,
                Align::Right,
            ),
            Col::fixed(
                &format!("{}, грн", recovery.labelled("Відновлення")),
                24,
                Align::Right,
            ),
        ])
        .size(75)
        .numbers();
        let (mut down, mut up) = (Amount::ZERO, Amount::ZERO);
        let rows = doc.table_draft(ValuationTables::F.assets).strict()?;
        for (i, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            // saturate: a draft not recalculated yet prints no adjustment
            let adjustment = row.adjustment.unwrap_or(Amount::ZERO);
            let (markdown, recovery) = if adjustment.is_negative() {
                (-adjustment, Amount::ZERO)
            } else {
                (Amount::ZERO, adjustment)
            };
            down += markdown;
            up += recovery;
            // saturate: an empty cell for a value not entered or not computed yet
            let amount = |a: Option<Amount>| a.map(format::amount).unwrap_or_default();
            let title = if obj.inventory.is_empty() {
                obj.name
            } else {
                format!("{} (інв. № {})", obj.name, obj.inventory)
            };
            objects.row(vec![
                (i + 1).to_string(),
                title,
                amount(row.book_value),
                amount(row.expected_price),
                amount(row.costs_to_sell),
                amount(row.net_realizable_value),
                format::amount(markdown),
                format::amount(recovery),
            ]);
        }
        objects.fit_width(data::PORTRAIT_WIDTH_MM);
        let h = ValuationHeader::read_draft(&doc.header).strict()?;
        let data = ValuationData {
            frame: data::document_frame(ctx, doc, TITLE),
            approve: approve(&org),
            number: number_or_blank(doc),
            date: format::date_long(doc.date),
            what: "розрахунок оцінки необоротних активів, утримуваних для продажу",
            info: [
                ["Дата балансу".into(), format::date(doc.date)],
                // saturate: no basis entered leaves a blank to fill in
                ["Підстава".into(), h.reason.unwrap_or_default()],
            ],
            intro: "Необоротні активи, утримувані для продажу, оцінено на дату балансу за найменшою з двох величин — балансовою вартістю або чистою вартістю реалізації (очікувана ціна продажу мінус витрати на продаж); НП(С)БО 27, розд. II п. 9.",
            objects,
            totals: [
                [
                    "Разом уцінка (інші операційні витрати)".into(),
                    format::amount(down),
                ],
                [
                    "Разом відновлення (інші операційні доходи)".into(),
                    format::amount(up),
                ],
            ],
            conclusion: "Уцінку визнано іншими операційними витратами (НП(С)БО 27 розд. II п. 10), відновлення — іншими операційними доходами в межах попередніх уцінок (п. 11).",
            signers: [
                Signature::new(
                    "Розрахунок склав",
                    "Бухгалтер",
                    &engine::kernel::SignatoryName::BLANK,
                )
                .to_json(),
                Signature::new("Перевірив", "Головний бухгалтер", &org.accountant_name).to_json(),
            ],
            comment: doc.comment.clone(),
            org,
        };
        Ok(data::source(
            TEMPLATE,
            &data,
            data::document_file_name("Розрахунок оцінки утримуваних для продажу", doc),
        )?
        .with_file(ASSETS_TYP_PATH, ASSETS_TYP))
    }
}
