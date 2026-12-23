//! «Акт введення в господарський оборот об'єкта права інтелектуальної власності у складі
//! нематеріальних активів», типова форма № НА-1 (наказ Міністерства фінансів України від 22.11.2004
//! № 732 «Про затвердження типових форм первинного обліку об'єктів права інтелектуальної власності
//! у складі нематеріальних активів»), is the print form of «Введення в експлуатацію необоротних
//! активів» (`assets.commissioning`) for intangible assets (121–127). Fixed assets and other
//! tangible assets of the same document are printed on ОЗ-1.
//!
//! One act per object (each from a new page): the acts of a document with several intangible assets
//! are numbered «ВЕ-000001/1», «/2», … Mandatory details (Art. 9 of Law 996-XIV): the enterprise
//! with its ЄДРПОУ code and «ЗАТВЕРДЖУЮ» of the director, the number and date, the place of use and
//! the materially responsible person, the object (name, inventory number, account, initial value,
//! the term of the right by the title document), the depreciation terms in accounting (П(С)БО 8)
//! and in tax accounting (groups of ПКУ п. 138.3.4), the total in words, the conclusion and the
//! signatures of the commission, of the person who accepted the object and of the chief accountant.

use engine::prelude::*;
use print::data::{self, Align, Col, Table};
use print::{format, words};

use engine::assets::FixedAssetData;
use engine::typed::FieldSet;
use print::data::{PersonLine, Signature};
use serde::Serialize;

use crate::documents::COMMISSIONING;
use crate::documents::asset_commissioning::{CommissioningHeader, CommissioningTables};
use crate::model::catalogs::fixed_asset::DepreciationFields;
use crate::model::groups::{self, GroupKind};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, account_of, approve,
    commission_signatures, expect_document, method_text, na_form_ref, number_or_blank,
    tax_method_text,
};

/// The data of the form (`na1.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Na1Data {
    frame: Value,
    form_ref: Value,
    org: engine::Party,
    approve: Approve,
    date: String,
    what: &'static str,
    info: [[String; 2]; 4],
    intro: String,
    acts: Vec<Na1Act>,
    conclusion: String,
    commission: Vec<Value>,
    accepted: [Value; 1],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
    comment: String,
}

/// One act: an object, its terms and its cost.
#[derive(Serialize)]
struct Na1Act {
    number: String,
    objects: Table,
    terms: Vec<[String; 2]>,
    totals: [[String; 2]; 1],
    words: String,
}

/// One line of an act's terms.
fn term(label: &str, value: impl Into<String>) -> [String; 2] {
    [label.to_string(), value.into()]
}

/// Code of the form.
pub const NA1: &str = "assets.na1";

const TEMPLATE: &str = include_str!("../../../../templates/na1.typ");
const TITLE: &str = "Акт введення в господарський оборот об'єкта права інтелектуальної власності у складі нематеріальних активів";
const LABEL: &str = "Акт введення в господарський оборот НМА (НА-1)";

/// Whether an account holds intangible assets (121–127).
pub(crate) fn is_intangible(account: &str) -> bool {
    groups::asset_class(account).is_some_and(|c| c.group_kind == GroupKind::Intangible)
}

/// «Акт введення в господарський оборот об'єкта права інтелектуальної власності у складі
/// нематеріальних активів» (НА-1).
pub struct Na1;

impl PrintForm for Na1 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(NA1, LABEL).document(COMMISSIONING)
    }

    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        for line in doc.table_draft(CommissioningTables::F.assets).strict()? {
            if let Some(asset) = line.asset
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
        let mnma =
            crate::model::policy::AssetsPolicy::from_policy(&ctx.policy(&doc.org, doc.date)?)?
                .mnma_method;
        let h = CommissioningHeader::read_draft(&doc.header).strict()?;
        let location = match h.location {
            Some(d) => ctx.repr(&d.id().to_string())?,
            None => String::new(),
        };
        // Reads the name from the person card and the position on the date of commissioning.
        let responsible = engine::people::signatory_of(ctx, h.responsible, doc.date)?;
        let based_on = match doc.based_on {
            // saturate: a document without a title (deleted) shows blank
            Some(b) => ctx.document_title(&b)?.unwrap_or_default(),
            None => String::new(),
        };
        let date = format::date(doc.date);
        let number = number_or_blank(doc);
        let mut objects: Vec<(usize, Obj, Amount, Row)> = Vec::new();
        let rows = doc.table_draft(CommissioningTables::F.assets).strict()?;
        for (index, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let item = ctx.catalog_item(&asset.id())?;
            let obj = Obj::load(ctx, &asset.id())?;
            if !is_intangible(&obj.account) {
                continue;
            }
            // saturate: a blank field of a draft prints as zero, as the form shows it
            objects.push((index, obj, row.cost.unwrap_or(Amount::ZERO), item.data));
        }
        let several = objects.len() > 1;
        let mut acts = Vec::with_capacity(objects.len());
        for (n, (index, obj, cost, card_data)) in objects.iter().enumerate() {
            let mut t = Table::new(vec![
                Col::fixed("№ з/п", 10, Align::Center),
                Col::text("Найменування об'єкта права інтелектуальної власності", 1),
                Col::fixed("Інвентарний номер", 22, Align::Center),
                Col::fixed("Рахунок, субрахунок", 20, Align::Center),
                Col::fixed("Первісна вартість, грн", 26, Align::Right),
            ])
            .size(75)
            .numbers();
            t.row(vec![
                (index + 1).to_string(),
                obj.name.clone(),
                obj.inventory.clone(),
                obj.account.clone(),
                format::amount(*cost),
            ]);
            t.fit_width(data::PORTRAIT_WIDTH_MM);
            let core = FixedAssetData::read_draft(card_data).strict()?;
            let legal = DepreciationFields::read_draft(card_data)
                .strict()?
                .legal_term_months;
            let legal = legal
                .map(|m| format!("{m} міс."))
                .unwrap_or_else(|| "не встановлено".to_string());
            let mut terms = vec![
                // saturate: a blank text field of a draft prints blank, to be filled in by hand
                term("Опис об'єкта", core.description.unwrap_or_default().trim()),
                term("Строк дії права за правовстановлюючим документом", legal),
            ];
            if let Some(card) = &obj.card {
                terms.push(term(
                    "Метод амортизації (НП(С)БО 8)",
                    method_text(card, mnma),
                ));
                terms.push(term(
                    "Строк корисного використання, міс.",
                    card.life.to_string(),
                ));
                terms.push(term(
                    "Ліквідаційна вартість, грн",
                    format::amount(card.residual),
                ));
                terms.push(term(
                    "Група (п. 138.3.4 Податкового кодексу України)",
                    card.tax_group.label,
                ));
                terms.push(term(
                    "Метод амортизації (податковий облік)",
                    tax_method_text(card, mnma),
                ));
                terms.push(term(
                    "Строк корисного використання (податковий облік), міс.",
                    card.tax_life.to_string(),
                ));
            }
            acts.push(Na1Act {
                number: if several && !number.is_empty() {
                    format!("{number}/{}", n + 1)
                } else {
                    number.clone()
                },
                objects: t,
                terms,
                totals: [["Первісна вартість".into(), format::amount(*cost)]],
                words: words::words_uah(*cost),
            });
        }
        let data = Na1Data {
            frame: data::document_frame(ctx, doc, TITLE),
            form_ref: na_form_ref("НА-1"),
            approve: approve(&org),
            date: format::date_long(doc.date),
            what: "введення в господарський оборот об'єкта права інтелектуальної власності у складі нематеріальних активів",
            info: [
                ["Дата введення в господарський оборот".into(), date.clone()],
                ["Місце використання (підрозділ)".into(), location],
                [
                    "Матеріально відповідальна особа".into(),
                    PersonLine::of(responsible.as_ref()).to_string(),
                ],
                ["Підстава".into(), based_on],
            ],
            intro: format!(
                "Комісія, призначена {COMMISSION_ORDER}, розглянула документи, що підтверджують право на об'єкт права інтелектуальної власності, і його готовність до використання та встановила таке:"
            ),
            acts,
            conclusion: format!(
                "Висновок комісії: об'єкт права інтелектуальної власності придатний до використання за призначенням і вводиться в господарський оборот у складі нематеріальних активів з {date}."
            ),
            commission: commission_signatures(),
            accepted: [Signature::of("Об'єкт прийняв", responsible.as_ref())
                .with_note("(матеріально відповідальна особа)")
                .to_json()],
            accounting_note: "Відмітка бухгалтерії: інвентарну картку обліку об'єкта (форма № НА-2) відкрито.",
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
            data::source(TEMPLATE, &data, data::document_file_name("Акт НА-1", doc))?
                .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
        )
    }
}
