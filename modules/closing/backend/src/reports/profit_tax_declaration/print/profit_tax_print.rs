//! «Декларація з податку на прибуток»: the print form of the profit tax return, used by default for
//! the report `closing.profit_tax_declaration`.
//!
//! Source of the structure: податкова декларація з податку на прибуток підприємств (J0100130, наказ
//! Мінфіну від 20.10.2015 № 897 у ред. наказу від 20.02.2023 № 101). It prints the header (type,
//! reporting period cumulative from 1 January, payer, ЄДРПОУ, tax address), the filled lines of the
//! main part (01, 02, 03 РІ, 04, 06, 06.1 КІК, 06.3 ДІЯ, 17, 18, 19), the filled lines of додаток
//! РІ, the table of додаток АМ (rows by tax group, графи 3–5) and the lines of додаток ДІЯ (each
//! appendix under its own heading), the remarks of the computation, the tax in words and the
//! signatures. The return is filed as the electronic document J0100130 (`regforms`). The printout
//! shows the same amounts on paper, in whole hryvnias as in the DPS file (the format J0100130 and
//! ЗІР 102.20.02 № 29725; the form of наказ № 897 names only the unit «грн»). The date of filling
//! is left blank, because it is the day the return is signed, not the day it is printed.

use engine::kinds::Organization;
use engine::prelude::*;
use engine::typed::Kind;
use print::data::{self, Align, Col, Frame, Table};
use print::format;
use print::words::{self, Gender};
use regforms::forms::Dec0;
use serde::Serialize;

use crate::print::common::{BLANK_FILLING_DATE, CLOSING_TYP, CLOSING_TYP_PATH, head_signatures};
use crate::reports::profit_tax_declaration::{
    DeclarationLine, ProfitTaxDeclaration, declaration_params, profit_tax_declaration,
};

/// Code of the form.
pub const PROFIT_TAX_PRINT: &str = "closing.profit_tax_print";

const TEMPLATE: &str = include_str!("../../../../templates/profit_tax.typ");

/// «Декларація з податку на прибуток».
pub struct ProfitTaxPrint;

/// Lines printed in bold: the object of taxation and the tax.
const TOTAL_LINES: &[&str] = &["04", "06", "17", "19"];

/// An amount in whole hryvnias, rounded half away from zero: `251 979,49` → 251 979,
/// `251 979,50` → 251 980, `-0,50` → −1.
pub fn hryvnias(a: Amount) -> i64 {
    let kopecks = a.to_scaled();
    let (q, r) = (kopecks / 100, kopecks % 100);
    if r.abs() * 2 >= 100 {
        q + r.signum()
    } else {
        q
    }
}

/// Whole hryvnias for a declaration line: `251 980`, `-3 000`, zero is a declared `0`.
fn uah(v: i64) -> String {
    format::int(v)
}

/// Whole hryvnias in words without kopecks: «Сорок п'ять тисяч триста п'ятдесят шість гривень».
pub fn hryvnias_in_words(v: i64) -> String {
    let n = v.unsigned_abs();
    let text = format!(
        "{}{} {}",
        if v < 0 { "мінус " } else { "" },
        words::number_in_words(n, Gender::Feminine),
        words::plural(n, ["гривня", "гривні", "гривень"])
    );
    let mut chars = text.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().collect::<String>() + chars.as_str(),
        None => text,
    }
}

fn lines_table(lines: &[&DeclarationLine]) -> Table {
    let mut t = Table::new(vec![
        Col::fixed("Код рядка", 15, Align::Center),
        Col::text("Показники", 1),
        Col::fixed("Сума, грн", 32, Align::Right),
    ])
    .numbers();
    for l in lines {
        let cells = vec![
            l.code.clone(),
            l.label.clone(),
            // A declaration line shows zero as «0», because it is a declared value.
            uah(hryvnias(l.amount)),
        ];
        if TOTAL_LINES.contains(&l.code.as_str()) {
            t.bold_row(cells);
        } else {
            t.row(cells);
        }
    }
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    t
}

/// Appendix АМ as on the official form: the row code, the group, the balance value at the beginning
/// and at the end of the reporting period (графи 3, 4) and the tax depreciation of the period
/// (графа 5); the totals А17 and Н7, and line 1.2.1.
fn am_table(am: &crate::regforms::j0110630::AmValues) -> Table {
    let mut t = Table::new(vec![
        Col::fixed("Код рядка", 14, Align::Center),
        Col::text("Група", 1),
        Col::fixed(
            "Балансова вартість на початок періоду, грн",
            30,
            Align::Right,
        ),
        Col::fixed(
            "Балансова вартість на кінець періоду, грн",
            30,
            Align::Right,
        ),
        Col::fixed(
            "Амортизація за період (п. 138.3 ПКУ), грн",
            30,
            Align::Right,
        ),
    ])
    .numbers();
    let cells = |code: &str, label: &str, v: [Dec0; 3]| {
        let mut c = vec![code.to_string(), label.to_string()];
        c.extend(v.iter().map(|x| uah(hryvnias(Amount::new(x.decimal())))));
        c
    };
    let fixed: Vec<_> = am.rows.iter().filter(|r| r.group.is_none()).collect();
    let intangible: Vec<_> = am.rows.iter().filter(|r| r.group.is_some()).collect();
    for r in &fixed {
        t.row(cells(&r.code, &r.label, [r.begin, r.end, r.depreciation]));
    }
    if !fixed.is_empty() {
        t.bold_row(cells("А17", "Основні засоби — сума рядків А1–А16", am.a17));
    }
    for r in &intangible {
        t.row(cells(&r.code, &r.label, [r.begin, r.end, r.depreciation]));
    }
    if !intangible.is_empty() {
        t.bold_row(cells(
            "Н7",
            "Нематеріальні активи — сума рядків Н1–Н6",
            am.n7,
        ));
    }
    t.bold_row(vec![
        "1.2.1".to_string(),
        "Усього (рядок А17 + рядок Н7), переноситься до рядка 1.2.1 АМ додатка РІ".to_string(),
        String::new(),
        String::new(),
        uah(hryvnias(Amount::new(am.r00121.decimal()))),
    ]);
    t.fit_width(data::PORTRAIT_WIDTH_MM);
    t
}

fn reference_rows(d: &ProfitTaxDeclaration) -> Vec<[String; 2]> {
    let mut out = Vec::new();
    if let Some(loss) = d.loss_carried_forward.filter(|l| !l.is_zero()) {
        out.push([
            format!(
                "Від'ємне значення об'єкта оподаткування, що переноситься на 01.01.{}",
                d.year + 1
            ),
            uah(hryvnias(loss)),
        ]);
    }
    out
}

/// The data of the form (the keys of `profit_tax.typ`).
#[derive(Serialize)]
pub struct ProfitTaxData {
    frame: Frame,
    title: &'static str,
    subtitle: String,
    remark: &'static str,
    /// The header of the declaration: label and value.
    head: Vec<[String; 2]>,
    main: Table,
    ri: Option<Table>,
    dia: Option<Table>,
    am: Option<Table>,
    reference: Vec<[String; 2]>,
    words: String,
    notes: Vec<String>,
    filled: &'static str,
    signatures: Value,
}

/// A row of the header: label and value.
fn pair(label: &str, value: impl Into<String>) -> [String; 2] {
    [label.to_string(), value.into()]
}

/// Form data.
pub fn profit_tax_data(ctx: &PrintCtx<'_>, d: &ProfitTaxDeclaration) -> Result<ProfitTaxData> {
    let party = ctx.organization(&d.org, d.to)?;
    let main: Vec<&DeclarationLine> = d.lines.iter().filter(|l| l.level == 0).collect();
    // The rows of appendix ДІЯ (codes «ДІЯ …») go under their own heading, not under «Додаток РІ».
    let is_dia = |l: &&DeclarationLine| l.code.starts_with("ДІЯ");
    // Appendix АМ has its own table with the form's columns (`am_table`).
    let is_am = |l: &&DeclarationLine| l.code.starts_with("АМ ");
    let ri: Vec<&DeclarationLine> = d
        .lines
        .iter()
        .filter(|l| l.level > 0 && !is_dia(l) && !is_am(l))
        .collect();
    let dia: Vec<&DeclarationLine> = d
        .lines
        .iter()
        .filter(|l| l.level > 0 && is_dia(l))
        .collect();
    let tax = hryvnias(d.tax);
    let period = format!(
        "{} (наростаючим підсумком з {} по {})",
        d.period_label,
        format::date(d.from),
        format::date(d.to)
    );
    let mut head = vec![
        pair("Тип декларації", "Звітна"),
        pair("Звітний (податковий) період", period),
        pair("Найменування платника", party.full_name.clone()),
        pair(
            &crate::domain::format::upper_first(party.code_caption()),
            party.code.clone(),
        ),
        pair("Податкова адреса платника", party.address.clone()),
    ];
    // Prints the form's field «Наявність рішення» (примітка 19).
    if let Some(text) = &d.differences_decision {
        head.push(pair(
            "Наявність рішення",
            format!("{} — {text}", crate::regforms::j0100130::DECISION_LABEL),
        ));
    }
    Ok(ProfitTaxData {
        frame: Frame::report(
            "Декларація з податку на прибуток",
            &format!("{} за {}", party.name, d.period_label),
            false,
        ),
        title: "Податкова декларація з податку на прибуток підприємств",
        subtitle: format!("за {}", d.period_label),
        remark: "Друкований вигляд заповнених рядків декларації. До контролюючого органу декларація подається електронним документом J0100130 (розділ «Регламентована звітність»). Рядок 02.1 ЄП заповнює лише юридична особа — платник єдиного податку четвертої групи (наказ Мінфіну від 11.05.2026 № 249).",
        head,
        main: lines_table(&main),
        ri: (!ri.is_empty()).then(|| lines_table(&ri)),
        dia: (!dia.is_empty()).then(|| lines_table(&dia)),
        am: d.values.am.as_ref().filter(|a| a.is_filled()).map(am_table),
        reference: reference_rows(d),
        words: hryvnias_in_words(tax),
        notes: d.notes.messages().map(str::to_string).collect(),
        filled: BLANK_FILLING_DATE,
        signatures: head_signatures(&party, "Керівник (уповноважена особа)"),
    })
}

impl PrintForm for ProfitTaxPrint {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(
            PROFIT_TAX_PRINT,
            "Декларація з податку на прибуток (друкований вигляд)",
        )
        .report("closing.profit_tax_declaration")
        .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report { params, .. } = input else {
            return Err(Error::internal(
                "декларація з податку на прибуток друкується зі звіту «Декларація з податку на прибуток»",
            ));
        };
        let (org, year, quarter) = declaration_params(params)?;
        let d = profit_tax_declaration(ctx, &org, year, quarter)?;
        let data = profit_tax_data(ctx, &d)?;
        let name = ctx.catalog_item_of(Organization::CODE, &org)?.name;
        Ok(data::source(
            TEMPLATE,
            &data,
            format!(
                "Декларація з податку на прибуток {name} за {}",
                d.period_label
            ),
        )?
        .with_file(CLOSING_TYP_PATH, CLOSING_TYP))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }

    #[test]
    fn whole_hryvnias_round_half_away_from_zero() {
        assert_eq!(hryvnias(a("251979.94")), 251_980);
        assert_eq!(hryvnias(a("45356.39")), 45_356);
        assert_eq!(hryvnias(a("0.49")), 0);
        assert_eq!(hryvnias(a("0.50")), 1);
        assert_eq!(hryvnias(a("-0.50")), -1);
        assert_eq!(hryvnias(a("-3000.00")), -3000);
    }

    #[test]
    fn whole_hryvnias_in_words() {
        assert_eq!(
            hryvnias_in_words(45_356),
            "Сорок п'ять тисяч триста п'ятдесят шість гривень"
        );
        assert_eq!(hryvnias_in_words(1), "Одна гривня");
        assert_eq!(hryvnias_in_words(182), "Сто вісімдесят дві гривні");
        assert_eq!(hryvnias_in_words(0), "Нуль гривень");
    }
}
