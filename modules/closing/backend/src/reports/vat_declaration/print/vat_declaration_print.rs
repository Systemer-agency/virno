//! «Декларація з ПДВ»: the print form of the VAT return, used by default for the report
//! `closing.vat_declaration`.
//!
//! Source of the structure: податкова декларація з податку на додану вартість (J0200126, наказ
//! Мінфіну від 28.01.2016 № 21 у ред. наказу від 09.08.2024 № 400). It prints the header of the
//! declaration (type, reporting period, payer, ЄДРПОУ, ІПН, tax address), section I «Податкові
//! зобов'язання» with supply volumes and VAT, section II «Податковий кредит» with purchase volumes
//! and VAT, section III «Розрахунки з бюджетом» (18 payable, 19 negative value, 21 carried
//! forward), the remarks of the VAT module, the amount payable in words and the signatures. The
//! return is filed as the electronic document J0200126, which the VAT module builds.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use print::data::{self, Align, Col, Frame, Table};
use print::{format, words};
use serde::Serialize;

use crate::print::common::{
    BLANK_FILLING_DATE, CLOSING_TYP, CLOSING_TYP_PATH, amount_text, head_signatures,
};
use crate::reports::vat_declaration::{
    SECTIONS, TOTAL_LINES, VatDeclaration, section_of, vat_declaration, vat_declaration_params,
};

/// Code of the form.
pub const VAT_DECLARATION_PRINT: &str = "closing.vat_declaration_print";

const TEMPLATE: &str = include_str!("../../../../templates/vat_declaration.typ");

/// «Декларація з ПДВ».
pub struct VatDeclarationPrint;

fn section_table(decl: &VatDeclaration, section: u8) -> Option<Table> {
    let lines: Vec<_> = decl
        .lines
        .iter()
        .filter(|l| section_of(&l.code) == section)
        .collect();
    if lines.is_empty() {
        return None;
    }
    let mut cols = vec![
        Col::fixed("Рядок", 13, Align::Center),
        Col::text("Показники", 1),
    ];
    // In розділ III only р. 19.1 has a second column: графа 3 holds the amount of п. 200¹.3 ПКУ at
    // the moment of filing (`R191G3`, наказ № 21 у ред. № 400). It is printed when the XML has it;
    // like the XML, only when the period has a negative value (р. 19).
    let third = section == 3 && !decl.negative.is_zero() && lines.iter().any(|l| !l.base.is_zero());
    match section {
        1 => cols.push(Col::fixed("Обсяги постачання (без ПДВ)", 32, Align::Right)),
        2 => cols.push(Col::fixed("Обсяги придбання (без ПДВ)", 32, Align::Right)),
        3 if third => cols.push(Col::fixed(
            "Сума за п. 200¹.3 ПКУ (графа 3)",
            32,
            Align::Right,
        )),
        _ => {}
    }
    cols.push(Col::fixed(
        if section == 3 {
            "Сума, грн"
        } else {
            "Сума ПДВ"
        },
        30,
        Align::Right,
    ));
    let mut t = Table::new(cols).numbers();
    for l in lines {
        let mut cells = vec![l.code.clone(), l.label.clone()];
        if section != 3 || third {
            cells.push(amount_text(if section == 3 && l.code != "19.1" {
                Amount::ZERO
            } else {
                l.base
            }));
        }
        cells.push(amount_text(l.vat));
        if TOTAL_LINES.contains(&l.code.as_str()) {
            t.bold_row(cells);
        } else {
            t.row(cells);
        }
    }
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    Some(t)
}

/// A section of the declaration with its lines.
#[derive(Serialize)]
pub struct VatSection {
    title: &'static str,
    table: Table,
}

/// The data of the form (the keys of `vat_declaration.typ`).
#[derive(Serialize)]
pub struct VatDeclarationData {
    frame: Frame,
    title: &'static str,
    subtitle: String,
    remark: &'static str,
    /// The header of the declaration: label and value.
    head: [[String; 2]; 6],
    sections: Vec<VatSection>,
    /// The result lines: label and amount.
    summary: Vec<[String; 2]>,
    words: String,
    notes: Vec<String>,
    filled: &'static str,
    signatures: Value,
}

/// A row of a block: label and value.
fn pair(label: &str, value: impl Into<String>) -> [String; 2] {
    [label.to_string(), value.into()]
}

/// Form data.
pub fn vat_declaration_data(
    ctx: &PrintCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<VatDeclarationData> {
    let decl = vat_declaration(ctx, org, period)?;
    let party = ctx.organization(org, period.last_day())?;
    let sections: Vec<VatSection> = (1..=3u8)
        .filter_map(|s| {
            section_table(&decl, s).map(|table| VatSection {
                title: SECTIONS[usize::from(s - 1)],
                table,
            })
        })
        .collect();
    let mut summary = vec![
        pair(
            "Податкові зобов'язання (рядок 9)",
            format::amount(decl.liabilities),
        ),
        pair("Податковий кредит (рядок 17)", format::amount(decl.credit)),
    ];
    if !decl.carried_in.is_zero() {
        summary.push(pair(
            "Від'ємне значення попереднього періоду (рядок 16.1)",
            format::amount(decl.carried_in),
        ));
    }
    summary.push(pair(
        "Підлягає сплаті до бюджету (рядок 18)",
        format::amount(decl.payable),
    ));
    if !decl.negative.is_zero() {
        summary.push(pair(
            "Від'ємне значення звітного періоду (рядок 19)",
            format::amount(decl.negative),
        ));
    }
    if !decl.refundable.is_zero() {
        summary.push(pair(
            "Переноситься до складу податкового кредиту наступного періоду (рядок 21)",
            format::amount(decl.refundable),
        ));
    }
    // The reporting period of the return: a month, or the quarter of a ФОП (п. 202.3 ПКУ).
    let period_text = if decl.period_label.is_empty() {
        format::period(period)
    } else {
        decl.period_label.clone()
    };
    Ok(VatDeclarationData {
        frame: Frame::report(
            "Декларація з ПДВ",
            &format!("{} за {period_text}", party.name),
            false,
        ),
        title: "Податкова декларація з податку на додану вартість",
        subtitle: format!("за {period_text}"),
        remark: "Друкований вигляд заповнених рядків декларації. До контролюючого органу декларація подається електронним документом J0200126 (розділ «Регламентована звітність»).",
        head: [
            pair("Тип декларації", "Звітна"),
            pair("Звітний (податковий) період", period_text.clone()),
            pair("Найменування платника", party.full_name.clone()),
            pair(
                &crate::domain::format::upper_first(party.code_caption()),
                party.code.clone(),
            ),
            pair(
                "Індивідуальний податковий номер платника ПДВ",
                party.ipn.clone(),
            ),
            pair("Податкова адреса платника", party.address.clone()),
        ],
        sections,
        summary,
        words: words::words_uah(decl.payable),
        notes: decl.notes,
        // The return is signed and dated by hand, so printing does not depend on today's date.
        filled: BLANK_FILLING_DATE,
        signatures: head_signatures(&party, "Керівник (уповноважена особа)"),
    })
}

impl PrintForm for VatDeclarationPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            VAT_DECLARATION_PRINT,
            "Декларація з ПДВ (друкований вигляд)",
        )
        .report("closing.vat_declaration")
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "декларація з ПДВ друкується зі звіту «Декларація з ПДВ»",
            ));
        };
        let (org, period) = vat_declaration_params(params)?;
        let data = vat_declaration_data(ctx, &org, period)?;
        let name = ctx.catalog_item_of(Organization::CODE, &org)?.name;
        Ok(data::source(
            TEMPLATE,
            &data,
            format!("Декларація з ПДВ {name} за {}", format::period(period)),
        )?
        .with_file(CLOSING_TYP_PATH, CLOSING_TYP))
    }
}
