//! The printed copy of an official DPS form, built from the values of its XML.
//!
//! The tax invoice and the adjustment calculation are electronic documents (п. 201.1, 201.10 ПКУ).
//! The paper copy repeats the form edition in force on the document date and shows exactly the
//! values of the file for ЄРПН, because both come from one function
//! ([`crate::invoices::regforms::j1201016::values`],
//! [`crate::invoices::regforms::j1201216::values`]). This module turns those values (XSD tags) into
//! the text of the form cells: dates `ddmmyyyy` in the form boxes, amounts `1 234,56`, marks «Х».
//!
//! A layout ([`Layout`]) names every element of the form with its tag: the head cells, the rows of
//! «Розділ А» and the columns of «Розділ Б». The tests (`tests/it/print_forms.rs`) check that every
//! element of the XSD body has its place on the form and that the printed values are those of the
//! XML.

use chrono::NaiveDate;
use engine::prelude::*;
use print::format;
use regforms::forms::Dec2;
use regforms::{FieldValue, FormData};

/// How the value of a tag is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Text as is.
    Text,
    /// A whole number without separators (sequential numbers, codes, branch numbers).
    Int,
    /// A date in the boxes of the form: `ddmmyyyy`, as in the XML.
    Date,
    /// A mark (`DGchk`): «Х».
    Mark,
    /// An amount, two decimals: `1 234,56`.
    Amount,
    /// The VAT of a row: two to six decimals (`Decimal6Column_R`).
    Vat,
    /// A quantity: up to 12 decimals, no trailing zeros (`Decimal12Column_R`).
    Qty,
    /// A price: two to 12 decimals.
    Price,
}

/// A cell of the header or footer of the form.
#[derive(Debug, Clone, Copy)]
pub struct Cell {
    pub tag: &'static str,
    pub kind: Kind,
    /// The element of the form, as the form names it.
    pub label: &'static str,
}

/// A row of «Розділ А».
#[derive(Debug, Clone, Copy)]
pub struct SectionRow {
    pub no: &'static str,
    pub label: &'static str,
    pub tag: &'static str,
}

/// A column of «Розділ Б».
#[derive(Debug, Clone, Copy)]
pub struct Graph {
    /// The number of the column on the form (`3.2.1`).
    pub no: &'static str,
    pub tag: &'static str,
    pub kind: Kind,
}

/// Everything the form shows, by tag. `graphs` is in the order of the columns.
#[derive(Debug, Clone, Copy)]
pub struct Layout {
    /// The XSD of the form (J1201016 / J1201216).
    pub form: &'static str,
    pub cells: &'static [Cell],
    pub section_a: &'static [SectionRow],
    /// The row-number column (`ROWNUM`, графа 1 / 1.1) comes first and has no tag.
    pub graphs: &'static [Graph],
}

impl Layout {
    /// Every tag the form shows.
    pub fn tags(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = self.cells.iter().map(|c| c.tag).collect();
        out.extend(self.section_a.iter().map(|r| r.tag));
        out.extend(self.graphs.iter().map(|g| g.tag));
        out
    }

    /// The kind of a layout tag.
    pub fn kind_of(&self, tag: &str) -> Option<Kind> {
        self.cells
            .iter()
            .find(|c| c.tag == tag)
            .map(|c| c.kind)
            .or_else(|| {
                self.section_a
                    .iter()
                    .any(|r| r.tag == tag)
                    .then_some(Kind::Amount)
            })
            .or_else(|| self.graphs.iter().find(|g| g.tag == tag).map(|g| g.kind))
    }

    /// The data of the form for the template: `v`, the cells by tag (empty when the XML has no such
    /// element); `sectionA`, `(no, label, value)`; `numbers`, the row of column numbers; and
    /// `rows`, the cells of «Розділ Б» by `ROWNUM`, with the number of the row first.
    pub fn data(&self, d: &FormData) -> Value {
        let mut v = serde_json::Map::new();
        for c in self.cells {
            v.insert(c.tag.into(), json!(single(d, c.tag, c.kind)));
        }
        let section_a: Vec<Value> = self
            .section_a
            .iter()
            .map(|r| json!({"no": r.no, "label": r.label, "value": single(d, r.tag, Kind::Amount)}))
            .collect();
        let mut numbers = vec![self.first_graph()];
        numbers.extend(self.graphs.iter().map(|g| g.no));
        json!({
            "v": v,
            "sectionA": section_a,
            "numbers": numbers,
            "rows": self.rows(d),
        })
    }

    /// The number of the first graph: «1» of the tax invoice, «1.1» of the adjustment.
    fn first_graph(&self) -> &'static str {
        if self.graphs.first().is_some_and(|g| g.no.starts_with("1.")) {
            "1.1"
        } else {
            "1"
        }
    }

    /// The rows of «Розділ Б»: every `ROWNUM` of any column, in order.
    pub fn rows(&self, d: &FormData) -> Vec<Vec<String>> {
        let mut nums: Vec<u32> = self
            .graphs
            .iter()
            .filter_map(|g| d.rows.get(g.tag))
            .flat_map(|c| c.keys().copied())
            .collect();
        nums.sort_unstable();
        nums.dedup();
        nums.into_iter()
            .map(|n| {
                let mut row = vec![n.to_string()];
                row.extend(
                    self.graphs
                        .iter()
                        .map(|g| text(d.rows.get(g.tag).and_then(|c| c.get(&n)), g.kind)),
                );
                row
            })
            .collect()
    }
}

/// An amount of the form (`DGdecimal2`) as a number. An element the file leaves out is zero,
/// because a zero amount that is not required is not written.
pub fn amount(v: Option<Dec2>) -> Amount {
    match v {
        Some(v) => Amount::new(v.decimal()),
        None => Amount::ZERO,
    }
}

/// A single (non-table) cell: a zero amount stays blank, as the file leaves such an element out
/// (`regforms` does not write a zero amount that is not required).
fn single(d: &FormData, tag: &str, kind: Kind) -> String {
    match d.get(tag) {
        Some(FieldValue::Number(n)) if n.is_zero() && kind == Kind::Amount => String::new(),
        v => text(v, kind),
    }
}

/// The text of a value in a cell of the form.
pub fn text(v: Option<&FieldValue>, kind: Kind) -> String {
    let Some(v) = v else {
        return String::new();
    };
    match (v, kind) {
        (FieldValue::Flag(on), _) => mark(*on).into(),
        (FieldValue::Date(d), _) => d.format("%d%m%Y").to_string(),
        (FieldValue::Text(s), Kind::Mark) => mark(!s.is_empty()).into(),
        (FieldValue::Text(s), _) => s.clone(),
        (FieldValue::Number(n), k) => number(*n, k),
    }
}

fn number(n: Decimal, kind: Kind) -> String {
    match kind {
        Kind::Amount => format::decimal(n, 2, 2),
        Kind::Vat => format::decimal(n, 2, 6),
        Kind::Qty => format::decimal(n, 0, 12),
        Kind::Price => format::decimal(n, 2, 12),
        Kind::Mark => mark(!n.is_zero()).into(),
        Kind::Int | Kind::Text | Kind::Date => n.normalize().to_string(),
    }
}

/// «Х» for a ticked box of the form.
pub fn mark(on: bool) -> &'static str {
    if on { "Х" } else { "" }
}

/// An edition of a form: the date from which it is in force and the text of its grif.
#[derive(Debug, Clone, Copy)]
pub struct Edition {
    /// The first day the edition applies (the document date).
    pub valid_from: (i32, u32, u32),
    /// The grif in the top right corner, line by line, as the form states it.
    pub grif: &'static [&'static str],
    /// The order of the edition, for the reference line of a document dated before it.
    pub order: &'static str,
}

impl Edition {
    pub fn from(&self) -> NaiveDate {
        let (y, m, d) = self.valid_from;
        // saturate: the editions are constants with valid dates; never the minimum
        NaiveDate::from_ymd_opt(y, m, d).unwrap_or(NaiveDate::MIN)
    }
}

/// The edition of the form for a document of `date` (`editions` are in the order of their dates)
/// and, for a document dated before the first known edition, the reference line saying that the
/// earlier form is not printed.
pub fn edition_on(editions: &'static [Edition], date: NaiveDate) -> (&'static Edition, String) {
    let first = &editions[0];
    let found = editions.iter().rev().find(|e| e.from() <= date);
    match found {
        Some(e) => (e, String::new()),
        None => (
            first,
            format!(
                "документ датовано до {}: програма друкує його за бланком {}, попередньої редакції бланка в програмі немає",
                format::date(first.from()),
                first.order
            ),
        ),
    }
}

/// The redaction of наказ № 1307 that the form of the tax invoice follows.
// not-a-norm: form: the start of the printed tax invoice form's edition (наказ № 1307 у ред. з
// 01.10.2024; XSD J1201016), which is the form edition boundary
const ORDER_1307_REDACTION: kernel::trace::Redaction = (2024, 10, 1);

/// Editions of the forms of the tax invoice and of додаток 2 (наказ Мінфіну від 31.12.2015 № 1307).
/// The edition of наказ № 400 від 09.08.2024 (зі змінами наказу № 418 від 28.08.2024, z1343-24:
/// «набирає чинності з 01 числа місяця, що настає за місяцем його офіційного опублікування»)
/// applies from 01.10.2024 (https://zakon.rada.gov.ua/laws/show/z0137-16, редакція від 01.10.2024).
/// The XSD J1201016 / J1201216 (`C_DOC_VER` 16) belong to the same edition.
pub const TAX_INVOICE_EDITIONS: &[Edition] = &[Edition {
    valid_from: ORDER_1307_REDACTION,
    grif: &[
        "ЗАТВЕРДЖЕНО",
        "Наказ Міністерства фінансів України",
        "31 грудня 2015 року № 1307",
        "(у редакції наказу Міністерства фінансів України",
        "від 09 серпня 2024 року № 400)",
    ],
    order: "у редакції наказу Мінфіну від 09.08.2024 № 400",
}];

/// The grif of додаток 2 is its reference to the tax invoice; its edition follows the tax invoice
/// form ([`TAX_INVOICE_EDITIONS`]).
pub const ADJUSTMENT_GRIF: &[&str] = &["Додаток 2", "до податкової накладної"];

/// The elements of `DECLARBODY` of a DPS file as `(tag, ROWNUM, text)`, with entities decoded. A
/// small reader for the flat body of J1201016 / J1201216, used to compare the printed form with the
/// file ([`mismatches`]).
pub fn xml_body_values(xml: &str) -> Vec<(String, Option<u32>, String)> {
    let Some((body, _)) = xml
        .split_once("<DECLARBODY>")
        .and_then(|(_, after)| after.split_once("</DECLARBODY>"))
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut rest = body;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((open, after)) = after.split_once('>') else {
            break;
        };
        rest = after;
        if open.starts_with('/') || open.starts_with('?') || open.starts_with('!') {
            continue;
        }
        let self_closing = open.ends_with('/');
        let open = open.trim_end_matches('/');
        let mut parts = open.split_whitespace();
        // saturate: an open tag has a name; blank otherwise
        let tag = parts.next().unwrap_or_default().to_string();
        let row = parts
            .find_map(|a| a.strip_prefix("ROWNUM=\""))
            // saturate: an attribute ROWNUM that is not a number is no row
            .and_then(|n| n.trim_end_matches('"').parse().ok());
        let nil = open.contains("xsi:nil");
        let text = if self_closing {
            String::new()
        } else {
            let close = format!("</{tag}>");
            let Some((t, after)) = rest.split_once(close.as_str()) else {
                break;
            };
            rest = after;
            unescape(t)
        };
        if !nil {
            out.push((tag, row, text));
        }
    }
    out
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Whether a printed cell shows the value of the file: the same text, the same number for numbers
/// (`1 234,50` ↔ `1234.50`), and «Х» for the mark `1`.
fn same(kind: Kind, printed: &str, xml: &str) -> bool {
    match kind {
        Kind::Mark => (printed == "Х") == (xml == "1"),
        Kind::Amount if printed.is_empty() => {
            xml.trim().parse::<Decimal>().is_ok_and(|x| x.is_zero())
        }
        Kind::Amount | Kind::Vat | Kind::Qty | Kind::Price => {
            let p: Option<Decimal> = printed
                .replace([' ', '\u{a0}'], "")
                .replace(',', ".")
                .parse()
                // saturate: a printed text that is not a number does not match (false right below)
                .ok();
            // saturate: a value of the file that is not a number does not match (false right below)
            let x: Option<Decimal> = xml.trim().parse().ok();
            p.is_some() && p == x
        }
        Kind::Text | Kind::Int | Kind::Date => printed == xml.trim(),
    }
}

/// The differences between the printed form (`data` of the print form: `v`, `sectionA`, `rows`) and
/// the body of the file `xml`: an element of the file that the form does not show or shows
/// differently, and a filled cell of the form that the file does not have. Empty when the paper
/// copy shows exactly the file.
pub fn mismatches(layout: &Layout, data: &Value, xml: &str) -> Vec<String> {
    let mut out = Vec::new();
    let printed_cell = |tag: &str, row: Option<u32>| -> Option<String> {
        if let Some(n) = row {
            let col = layout.graphs.iter().position(|g| g.tag == tag)? + 1;
            let r = data["rows"]
                .as_array()?
                .iter()
                .find(|r| r[0].as_str() == Some(n.to_string().as_str()))?;
            return r[col].as_str().map(str::to_string);
        }
        if let Some(i) = layout.section_a.iter().position(|r| r.tag == tag) {
            return data["sectionA"][i]["value"].as_str().map(str::to_string);
        }
        data["v"][tag].as_str().map(str::to_string)
    };
    let values = xml_body_values(xml);
    for (tag, row, text) in &values {
        let Some(kind) = layout.kind_of(tag) else {
            out.push(format!("{tag}: елемента файлу немає на бланку"));
            continue;
        };
        match printed_cell(tag, *row) {
            Some(p) if same(kind, &p, text) => {}
            Some(p) => out.push(format!(
                "{tag}{}: на бланку «{p}», у файлі «{text}»",
                // saturate: a cell outside the table has no row
                row.map(|n| format!("[{n}]")).unwrap_or_default()
            )),
            None => out.push(format!(
                "{tag}{}: у файлі «{text}», на бланку клітинки немає",
                // saturate: a cell outside the table has no row
                row.map(|n| format!("[{n}]")).unwrap_or_default()
            )),
        }
    }
    let in_file =
        |tag: &str, row: Option<u32>| values.iter().any(|(t, r, _)| t == tag && *r == row);
    for c in layout.cells {
        // saturate: in the check of the form against the file, a cell the form leaves empty is
        // compared as empty
        let p = data["v"][c.tag].as_str().unwrap_or_default();
        if !p.is_empty() && !in_file(c.tag, None) {
            out.push(format!(
                "{}: на бланку «{p}», у файлі елемента немає",
                c.tag
            ));
        }
    }
    for (i, r) in layout.section_a.iter().enumerate() {
        // saturate: in the check of the form against the file, a cell the form leaves empty is
        // compared as empty
        let p = data["sectionA"][i]["value"].as_str().unwrap_or_default();
        if !p.is_empty() && !in_file(r.tag, None) {
            out.push(format!(
                "{}: на бланку «{p}», у файлі елемента немає",
                r.tag
            ));
        }
    }
    for row in data["rows"].as_array().into_iter().flatten() {
        // saturate: a row of the form without its number matches the cells outside the table
        let n: Option<u32> = row[0].as_str().and_then(|s| s.parse().ok());
        for (i, g) in layout.graphs.iter().enumerate() {
            // saturate: in the check of the form against the file, a cell the form leaves empty is
            // compared as empty
            let p = row[i + 1].as_str().unwrap_or_default();
            if !p.is_empty() && !in_file(g.tag, n) {
                out.push(format!(
                    "{}[{}]: на бланку «{p}», у файлі елемента немає",
                    g.tag,
                    // saturate: a row of the form without its number is called row 0 in the message
                    n.unwrap_or(0)
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invoices::documents::tax_adjustment::print::vat_adjustment::{
        LAYOUT as RK, VAT_ADJUSTMENT_TEMPLATE,
    };
    use crate::invoices::documents::tax_invoice::print::tax_invoice::{
        LAYOUT as PN, TAX_INVOICE_TEMPLATE,
    };

    /// Every element of the XSD body has its place on the form, the form has no cell without an XSD
    /// element, and the template shows every head cell.
    #[test]
    fn every_element_of_the_xsd_is_a_cell_of_the_blank() {
        for (layout, template) in [(PN, TAX_INVOICE_TEMPLATE), (RK, VAT_ADJUSTMENT_TEMPLATE)] {
            let schema = regforms::schemas::schema(layout.form).unwrap();
            let mut xsd = regforms::document::body_tags(&schema);
            xsd.sort();
            let mut blank: Vec<String> = layout.tags().iter().map(|t| t.to_string()).collect();
            blank.sort();
            let dup = blank.windows(2).find(|w| w[0] == w[1]);
            assert!(dup.is_none(), "{}: {dup:?} twice", layout.form);
            assert_eq!(blank, xsd, "{}: the blank and the XSD", layout.form);
            // The template with the shared blocks; the registered documents of додаток 2 are shown
            // by the prefix of their tags (`"R0301"` + `"G1D"`).
            let text = format!("{template}{}", super::super::common::VAT_TYP);
            let shown = |tag: &str| {
                text.contains(&format!("\"{tag}\""))
                    || text.contains(&format!("\"{}\"", tag.split('G').next().unwrap_or(tag)))
            };
            let missing: Vec<&str> = layout
                .cells
                .iter()
                .map(|c| c.tag)
                .filter(|t| !shown(t))
                .collect();
            assert!(
                missing.is_empty(),
                "{}: the template does not show {missing:?}",
                layout.form
            );
        }
    }

    #[test]
    fn the_body_of_a_file_is_read_and_compared() {
        let xml = r#"<?xml version="1.0"?><DECLAR><DECLARHEAD><TIN>1</TIN></DECLARHEAD><DECLARBODY><HFILL>10032026</HFILL><HNAMESEL>ТОВ &quot;А&quot;</HNAMESEL><R04G11>3000.00</R04G11><RXXXXG32 ROWNUM="1">1</RXXXXG32><RXXXXG5 ROWNUM="1">2.5</RXXXXG5><HNUM1 xsi:nil="true"/></DECLARBODY></DECLAR>"#;
        let v = xml_body_values(xml);
        assert_eq!(v[1], ("HNAMESEL".into(), None, "ТОВ \"А\"".into()));
        assert_eq!(v[3], ("RXXXXG32".into(), Some(1), "1".into()));
        assert_eq!(v.len(), 5);
        let mut data =
            json!({"v": {}, "sectionA": [], "rows": [["1", "", "", "Х", "", "", "", "", "2,5"]]});
        data["v"]["HFILL"] = json!("10032026");
        data["v"]["HNAMESEL"] = json!("ТОВ \"А\"");
        data["sectionA"] = json!([{"value": "3 000,00"}]);
        assert_eq!(mismatches(&PN, &data, xml), Vec::<String>::new());
        data["v"]["HKSEL"] = json!("123");
        data["sectionA"][0]["value"] = json!("3 000,01");
        assert_eq!(
            mismatches(&PN, &data, xml),
            vec![
                "R04G11: на бланку «3 000,01», у файлі «3000.00»".to_string(),
                "HKSEL: на бланку «123», у файлі елемента немає".to_string(),
            ]
        );
    }

    #[test]
    fn texts_of_cells() {
        let d = NaiveDate::from_ymd_opt(2026, 3, 10).unwrap();
        assert_eq!(text(Some(&FieldValue::Date(d)), Kind::Date), "10032026");
        assert_eq!(text(Some(&FieldValue::Flag(true)), Kind::Mark), "Х");
        assert_eq!(text(Some(&FieldValue::Flag(false)), Kind::Mark), "");
        let n = |s: &str| FieldValue::Number(s.parse().unwrap());
        assert_eq!(text(Some(&n("3133.75")), Kind::Amount), "3 133,75");
        assert_eq!(text(Some(&n("-80")), Kind::Amount), "-80,00");
        assert_eq!(text(Some(&n("2.500")), Kind::Qty), "2,5");
        assert_eq!(text(Some(&n("400")), Kind::Price), "400,00");
        assert_eq!(
            text(Some(&n("333.333333333333")), Kind::Price),
            "333,333333333333"
        );
        assert_eq!(text(Some(&n("8.75")), Kind::Vat), "8,75");
        assert_eq!(text(Some(&n("12")), Kind::Int), "12");
        assert_eq!(text(None, Kind::Amount), "");
    }

    #[test]
    fn editions_by_date() {
        let on = |s: &str| NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap();
        let (e, note) = edition_on(TAX_INVOICE_EDITIONS, on("2024-10-01"));
        assert_eq!(e.grif[4], "від 09 серпня 2024 року № 400)");
        assert_eq!(note, "");
        let (_, note) = edition_on(TAX_INVOICE_EDITIONS, on("2024-09-30"));
        assert!(
            note.starts_with("документ датовано до 01.10.2024"),
            "{note}"
        );
    }
}
