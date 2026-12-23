//! «Акт приймання-передачі (внутрішнього переміщення) основних засобів», форма № ОЗ-1 за зразком
//! типової (Наказ Мінстату України від 29.12.1995 № 352 втратив чинність, наказ Держстату від
//! 22.10.2021 № 266, п. 2), is the default print form of «Введення в експлуатацію необоротних
//! активів» (`assets.commissioning`).
//!
//! Under Мінстат order № 352 an act is drawn up for every object; one act may cover a group of
//! identical objects of the same value. So the form prints one act (on its own page) per object and
//! joins only identical objects (name, account, tax group, cost and depreciation terms); the acts
//! of a document with several objects are numbered «ВЕ-000001/1», «/2», … Intangible assets of the
//! document are not printed here: they go on НА-1 ([`super::na1::Na1`]).
//!
//! Mandatory details (Art. 9 of Law 996-XIV): the title with the number and the date, the
//! enterprise with its ЄДРПОУ code and «ЗАТВЕРДЖУЮ» of the director, the operation (commissioning),
//! the place of use and the materially responsible person, the objects with inventory and serial
//! numbers, accounts and initial values (columns 1–6), the depreciation terms in accounting
//! (methods, useful lives, residual values) and in tax accounting (groups of ПКУ п. 138.3.3), the
//! total in words, the conclusion and the signatures of the commission, of the persons who handed
//! over and accepted the objects and of the chief accountant.

use engine::people::Signatory;
use engine::prelude::*;
use print::data::{self, Align, Col, PersonLine, Signature, Table};
use print::{format, words};
use serde::Serialize;

use crate::documents::COMMISSIONING;
use crate::documents::asset_commissioning::{CommissioningHeader, CommissioningTables};
use crate::print::common::{
    ASSETS_TYP, ASSETS_TYP_PATH, Approve, COMMISSION_ORDER, Obj, account_of, approve,
    commission_signatures, expect_document, form_ref, method_text, number_or_blank,
    tax_method_text,
};
use engine::typed::FieldSet;

/// The data of the form (`oz1.typ`).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Oz1Data {
    frame: Value,
    form_ref: Value,
    org: engine::Party,
    approve: Approve,
    date: String,
    what: &'static str,
    acts: Vec<Act>,
    comment: String,
}

/// The data of one act: its objects (graphs 1–6), the depreciation terms, totals and
/// signatures.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Act {
    number: String,
    info: [[String; 2]; 5],
    intro: String,
    objects: Table,
    accounting_title: &'static str,
    accounting: Option<Table>,
    tax_title: &'static str,
    tax: Option<Table>,
    count: usize,
    totals: [[String; 2]; 1],
    words: String,
    conclusion: String,
    commission: Vec<Value>,
    handover: [Value; 2],
    accounting_note: &'static str,
    chief_accountant: [Value; 1],
}

/// Code of the form.
pub const OZ1: &str = "assets.oz1";

const TEMPLATE: &str = include_str!("../../../../templates/oz1.typ");
const TITLE: &str = "Акт приймання-передачі (внутрішнього переміщення) основних засобів";
const LABEL: &str = "Акт приймання-передачі (внутрішнього переміщення) необоротних активів";

/// «Акт приймання-передачі (внутрішнього переміщення) основних засобів» (ОЗ-1).
pub struct Oz1;

/// An object of a row with the cost of the row.
struct Line {
    index: usize,
    obj: Obj,
    cost: Amount,
}

/// The objects printed in one act: identical objects with the same account, tax group, cost and
/// depreciation terms (Мінстат order № 352 allows one act for a group of identical objects of the
/// same value; any other object gets its own act).
fn group_key(l: &Line) -> Option<String> {
    let c = l.obj.card.as_ref()?;
    Some(format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        l.obj.name,
        l.obj.account,
        c.tax_group.code,
        l.cost,
        c.method.code(),
        c.life,
        c.residual,
        c.tax_method.code(),
        c.tax_life,
        c.tax_residual
    ))
}

/// Whether a row's asset is a tangible one (fixed assets and other tangible non-current assets
/// are printed on ОЗ-1, intangible assets on НА-1).
pub(crate) fn is_tangible(account: &str) -> bool {
    crate::model::groups::asset_class(account)
        .is_some_and(|c| c.group_kind != crate::model::groups::GroupKind::Intangible)
}

impl PrintForm for Oz1 {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(OZ1, LABEL)
            .document(COMMISSIONING)
            .default_form()
    }

    /// ОЗ-1 is the act for tangible assets; a commissioning of intangible assets only is printed
    /// on НА-1 (наказ Мінфіну від 22.11.2004 № 732).
    fn applies(&self, ctx: &PrintCtx<'_>, doc: &Document) -> Result<bool> {
        for line in doc.table_draft(CommissioningTables::F.assets).strict()? {
            if let Some(asset) = line.asset
                && let Some(item) = ctx.catalog_item_opt(&asset.id())?
                && is_tangible(&account_of(&item)?)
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
        let mut lines: Vec<Line> = Vec::new();
        let rows = doc.table_draft(CommissioningTables::F.assets).strict()?;
        for (index, row) in rows.into_iter().enumerate() {
            let Some(asset) = row.asset else {
                continue;
            };
            let obj = Obj::load(ctx, &asset.id())?;
            if !is_tangible(&obj.account) {
                continue;
            }
            // saturate: a blank field of a draft prints as zero, as the form shows it
            let cost = row.cost.unwrap_or(Amount::ZERO);
            lines.push(Line { index, obj, cost });
        }
        // Acts follow the order of the rows; an identical object joins the act of the first one.
        let mut groups: Vec<(Option<String>, Vec<Line>)> = Vec::new();
        for l in lines {
            let key = group_key(&l);
            match groups.iter_mut().find(|(k, _)| k.is_some() && *k == key) {
                Some((_, g)) => g.push(l),
                None => groups.push((key, vec![l])),
            }
        }
        let based_on = match doc.based_on {
            // saturate: a document without a title (deleted) shows blank
            Some(b) => ctx.document_title(&b)?.unwrap_or_default(),
            None => String::new(),
        };
        let h = CommissioningHeader::read_draft(&doc.header).strict()?;
        let location = match h.location {
            Some(d) => ctx.repr(&d.id().to_string())?,
            None => String::new(),
        };
        // Reads the name from the person card and the position on the date of commissioning.
        let responsible = engine::people::signatory_of(ctx, h.responsible, doc.date)?;
        let date = format::date(doc.date);
        let number = number_or_blank(doc);
        let several = groups.len() > 1;
        let mut acts = Vec::with_capacity(groups.len());
        for (n, (_, group)) in groups.iter().enumerate() {
            let act_number = if several && !number.is_empty() {
                format!("{number}/{}", n + 1)
            } else {
                number.clone()
            };
            acts.push(act(
                group,
                mnma,
                act_number,
                &date,
                [&location, &based_on],
                responsible.as_ref(),
                &org,
            ));
        }
        let data = Oz1Data {
            frame: data::document_frame(ctx, doc, TITLE),
            form_ref: form_ref("ОЗ-1"),
            approve: approve(&org),
            org,
            date: format::date_long(doc.date),
            what: "приймання-передачі (внутрішнього переміщення) основних засобів",
            acts,
            comment: doc.comment.clone(),
        };
        Ok(
            data::source(TEMPLATE, &data, data::document_file_name(TITLE, doc))?
                .with_file(ASSETS_TYP_PATH, ASSETS_TYP),
        )
    }
}

/// The data of one act: its objects (graphs 1–6), the depreciation terms, totals and
/// signatures.
fn act(
    group: &[Line],
    mnma: crate::domain::method::MnmaMethod,
    number: String,
    date: &str,
    [location, based_on]: [&String; 2],
    responsible: Option<&Signatory>,
    org: &engine::Party,
) -> Act {
    // Fixed widths of the graphs (175 mm in total at 7.5 pt): the text columns take the rest.
    let mut objects = Table::new(vec![
        Col::fixed("№ з/п", 10, Align::Center),
        Col::text("Найменування об'єкта", 1),
        Col::fixed("Інвентарний номер", 20, Align::Center),
        Col::fixed("Заводський номер", 24, Align::Center),
        Col::fixed("Рахунок, субрахунок", 18, Align::Center),
        Col::fixed("Первісна вартість, грн", 25, Align::Right),
    ])
    .size(75)
    .numbers();
    let mut accounting = Table::new(vec![
        Col::fixed("№ з/п", 10, Align::Center),
        Col::fixed("Інвентарний номер", 20, Align::Center),
        Col::text("Метод амортизації", 1),
        Col::fixed("Строк корисного використання, міс.", 24, Align::Center),
        Col::fixed("Ліквідаційна вартість, грн", 25, Align::Right),
    ])
    .size(75);
    let mut tax = Table::new(vec![
        Col::fixed("№ з/п", 10, Align::Center),
        Col::fixed("Інвентарний номер", 20, Align::Center),
        Col::text("Група (п. 138.3.3 ПКУ)", 3),
        Col::text("Метод амортизації", 2),
        Col::fixed("Строк корисного використання, міс.", 24, Align::Center),
        Col::fixed("Ліквідаційна вартість, грн", 25, Align::Right),
    ])
    .size(75);
    let mut total = Amount::ZERO;
    for l in group {
        let obj = &l.obj;
        total += l.cost;
        let n = (l.index + 1).to_string();
        objects.row(vec![
            n.clone(),
            obj.name.clone(),
            obj.inventory.clone(),
            obj.serial.clone(),
            obj.account.clone(),
            format::amount(l.cost),
        ]);
        let Some(card) = &obj.card else {
            continue;
        };
        let one_off = card.class.one_off;
        let life = |l: u32| {
            if one_off || l == 0 {
                "—".to_string()
            } else {
                l.to_string()
            }
        };
        let residual = |r: Amount| {
            if one_off {
                "—".to_string()
            } else {
                format::amount(r)
            }
        };
        accounting.row(vec![
            n.clone(),
            obj.inventory.clone(),
            method_text(card, mnma),
            life(card.life.get()),
            residual(card.residual),
        ]);
        tax.row(vec![
            n,
            obj.inventory.clone(),
            card.tax_group.label.to_string(),
            tax_method_text(card, mnma),
            life(card.tax_life.get()),
            residual(card.tax_residual),
        ]);
    }
    let count = objects.rows.len();
    objects.bold_row(vec![
        String::new(),
        "Разом".to_string(),
        String::new(),
        String::new(),
        String::new(),
        format::amount(total),
    ]);
    for t in [&mut objects, &mut accounting, &mut tax] {
        t.fit_width(data::PORTRAIT_WIDTH_MM);
    }
    let objects_kind = if group.iter().all(|l| l.obj.one_off()) {
        "малоцінних необоротних матеріальних активів"
    } else {
        "основних засобів"
    };
    let one = count == 1;
    Act {
        number,
        info: [
            ["Вид операції".into(), "Введення в експлуатацію".into()],
            ["Дата введення в експлуатацію".into(), date.to_string()],
            ["Місце експлуатації (підрозділ)".into(), location.clone()],
            [
                "Матеріально відповідальна особа".into(),
                PersonLine::of(responsible).to_string(),
            ],
            ["Підстава".into(), based_on.clone()],
        ],
        intro: format!(
            "Комісія, призначена {COMMISSION_ORDER}, провела огляд {} {objects_kind}, що {} в експлуатацію, і встановила таке:",
            if one {
                "об'єкта"
            } else {
                "однотипних об'єктів"
            },
            if one {
                "приймається"
            } else {
                "приймаються"
            }
        ),
        objects,
        accounting_title: "Амортизація в бухгалтерському обліку (НП(С)БО 7)",
        accounting: (!accounting.rows.is_empty()).then_some(accounting),
        tax_title: "Амортизація в податковому обліку (ст. 138 Податкового кодексу України)",
        tax: (!tax.rows.is_empty()).then_some(tax),
        count,
        totals: [["Разом первісна вартість".into(), format::amount(total)]],
        words: words::words_uah(total),
        conclusion: format!(
            "Висновок комісії: {} технічним умовам, {}, {} до використання за призначенням і {} в експлуатацію з {date}.",
            if one {
                "об'єкт відповідає"
            } else {
                "об'єкти відповідають"
            },
            if one {
                "укомплектований"
            } else {
                "укомплектовані"
            },
            if one {
                "придатний"
            } else {
                "придатні"
            },
            if one {
                "введений"
            } else {
                "введені"
            },
        ),
        commission: commission_signatures(),
        handover: [
            Signature::new("Об'єкти здав", "", &engine::kernel::SignatoryName::BLANK).to_json(),
            Signature::of("Об'єкти прийняв", responsible)
                .with_note("(матеріально відповідальна особа)")
                .to_json(),
        ],
        accounting_note: "Відмітка бухгалтерії: інвентарні картки відкрито (зроблено записи в інвентарних картках).",
        chief_accountant: [Signature::new(
            "Головний бухгалтер",
            "Головний бухгалтер",
            &org.accountant_name,
        )
        .to_json()],
    }
}
