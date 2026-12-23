//! The import of the filed XML of the statements (J0901107, J0901205, J0900108, J0900207 and the
//! others that [`read_filed`] reads) into the comparatives of the next year: an enterprise that
//! begins its accounting in the program keeps the figures of the previous year that it filed with
//! another program.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use rust_decimal::Decimal;

use crate::model::edition::{self, LineKind};
use crate::queries::run::Thousands;
use crate::queries::store::{self, Comparative};

use super::StatementsXml;

/// The value of a character of the standard Base64 alphabet (RFC 4648, table 1).
fn b64_value(c: u8) -> Option<u8> {
    match c {
        b'A'..=b'Z' => Some(c - b'A'),
        b'a'..=b'z' => Some(c - b'a' + 26),
        b'0'..=b'9' => Some(c - b'0' + 52),
        b'+' => Some(62),
        b'/' => Some(63),
        _ => None,
    }
}

/// Decodes standard Base64 (RFC 4648, padding optional, whitespace ignored).
pub fn decode_base64(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    let mut buf: u32 = 0;
    let mut bits = 0;
    for c in text.bytes() {
        if c.is_ascii_whitespace() || c == b'=' {
            continue;
        }
        buf = (buf << 6) | u32::from(b64_value(c)?);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            // The lowest byte of what is left above the unread bits.
            let [.., byte] = (buf >> bits).to_be_bytes();
            out.push(byte);
        }
    }
    Some(out)
}

/// Comparatives read from a filed XML.
#[derive(Debug, Clone, PartialEq)]
pub struct Imported {
    pub code: String,
    pub period_year: i32,
    pub period_month: u32,
    pub comparatives: Vec<Comparative>,
}

/// Reads a filed XML of the statements (J0901107, J0901205, J0900108, J0900207, J0900904) of
/// the previous year: the end-of-period balance (G4) becomes the column «на початок звітного
/// року» of the next year, the income statement and the cash flow of the reporting period (G3)
/// become the column «за аналогічний період попереднього року».
pub fn read_filed(bytes: &[u8]) -> Result<Imported> {
    let (text, _) = regforms::xml::decode(bytes)
        .map_err(|e| Error::field("base64", format!("Файл не є XML: {e}")))?;
    let doc = regforms::xml::parse(&text)
        .map_err(|e| Error::field("base64", format!("Файл не є коректним XML: {e}")))?;
    let head = doc.root.child("DECLARHEAD").ok_or_else(|| {
        Error::field(
            "base64",
            "У файлі немає DECLARHEAD: це не файл звітності ДПС",
        )
    })?;
    let text_of = |n: &regforms::xml::Node, tag: &str| {
        n.child(tag)
            .map(|c| c.text.trim().to_string())
            // saturate: a tag missing from the file is an empty text
            .unwrap_or_default()
    };
    let code = format!(
        "{}{}{:0>2}",
        text_of(head, "C_DOC"),
        text_of(head, "C_DOC_SUB"),
        text_of(head, "C_DOC_VER")
    );
    let Some(forms) = StatementsXml::parse(&code).map(StatementsXml::forms) else {
        return Err(Error::field(
            "base64",
            format!(
                "Форма {code} не є фінансовою звітністю, яку можна імпортувати (J0901107, J0901205, J0900108, J0900207, J0900904)"
            ),
        ));
    };
    let year: i32 = text_of(head, "PERIOD_YEAR")
        .parse()
        .map_err(|_| Error::field("base64", "Некоректний PERIOD_YEAR"))?;
    let month: u32 = text_of(head, "PERIOD_MONTH")
        .parse()
        .map_err(|_| Error::field("base64", "Некоректний PERIOD_MONTH"))?;
    let body = doc
        .root
        .child("DECLARBODY")
        .ok_or_else(|| Error::field("base64", "У файлі немає DECLARBODY"))?;
    let mut values: BTreeMap<(String, String), Decimal> = BTreeMap::new();
    for n in &body.children {
        let name = n.name.as_str();
        let Some(rest) = name.strip_prefix('R') else {
            continue;
        };
        let Some((line, col)) = rest.split_once('G') else {
            continue;
        };
        let text = n.text.trim();
        // An empty cell (`xsi:nil`) is a cell without a value; text that is not a number is named,
        // never imported as an empty line.
        if text.is_empty() {
            continue;
        }
        let value = text.parse::<Decimal>().map_err(|_| {
            Error::field(
                "base64",
                format!("Рядок {line}, графа {col}: «{text}» — не число"),
            )
        })?;
        values.insert((line.to_string(), col.to_string()), value);
    }
    let to = NaiveDate::from_ymd_opt(year, month, 1)
        .and_then(|d| d.checked_add_months(chrono::Months::new(1)))
        .and_then(|d| d.pred_opt())
        .ok_or_else(|| Error::field("base64", "Некоректний звітний період"))?;
    let mut out = Vec::new();
    for form in forms {
        let ed = edition::select(form, to, None).map_err(Error::business)?;
        let (col, cmp_month, xml_col) = match ed.kind {
            edition::FormKind::Balance => ("begin", 0, "4"),
            edition::FormKind::Income
            | edition::FormKind::CashFlow
            | edition::FormKind::CashFlowIndirect
            | edition::FormKind::Equity
            | edition::FormKind::Notes => ("previous", month, "3"),
        };
        if ed.kind == edition::FormKind::Balance && month != 12 {
            // A quarterly balance sheet is not a beginning of a year.
            continue;
        }
        for l in ed.value_lines() {
            if l.kind != LineKind::Accounts
                && l.kind != LineKind::Formula
                && l.kind != LineKind::Memo
            {
                continue;
            }
            if let Some(v) = values.get(&(l.code.clone(), xml_col.to_string())) {
                out.push(Comparative {
                    form: (*form).to_string(),
                    edition: ed.edition.clone(),
                    year: year + 1,
                    month: cmp_month,
                    column: col.to_string(),
                    line: l.code.clone(),
                    exact: None,
                    presented: Some(Thousands::as_filed(*v)),
                    source: store::ComparativeSource::Import,
                    comment: format!("Імпорт {code} за {year} рік"),
                });
            }
        }
        // Result pairs of form 2: profit − loss into the signed line.
        for l in ed.lines.iter().filter(|l| l.kind == LineKind::Result) {
            let profit = values.get(&(l.code.clone(), xml_col.to_string())).copied();
            let loss = l
                .loss
                .as_ref()
                .and_then(|x| values.get(&(x.clone(), xml_col.to_string())).copied());
            if profit.is_some() || loss.is_some() {
                out.push(Comparative {
                    form: (*form).to_string(),
                    edition: ed.edition.clone(),
                    year: year + 1,
                    month: cmp_month,
                    column: col.to_string(),
                    line: l.code.clone(),
                    exact: None,
                    // For a pair with only one side filed, the other side is zero (left blank on
                    // the form).
                    presented: Some(Thousands::as_filed(
                        // saturate: a tag the file does not have counts as zero
                        profit.unwrap_or_default() - loss.unwrap_or_default(),
                    )),
                    source: store::ComparativeSource::Import,
                    comment: format!("Імпорт {code} за {year} рік"),
                });
            }
        }
    }
    Ok(Imported {
        code,
        period_year: year,
        period_month: month,
        comparatives: out,
    })
}

/// Stores the imported comparatives (replacing the earlier ones of the same columns).
pub fn store_imported(ctx: &mut WriteCtx<'_>, org: &Id, imp: &Imported) -> Result<usize> {
    let mut groups: BTreeMap<(String, String, i32, u32, String), Vec<Comparative>> =
        BTreeMap::new();
    for c in &imp.comparatives {
        groups
            .entry((
                c.form.clone(),
                c.edition.clone(),
                c.year,
                c.month,
                c.column.clone(),
            ))
            .or_default()
            .push(c.clone());
    }
    let mut n = 0;
    for ((form, ed, year, month, col), lines) in groups {
        n += lines.len();
        store::set_comparatives(ctx, org, (&form, &ed, year, month, &col), &lines)?;
    }
    Ok(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_roundtrip() {
        assert_eq!(decode_base64("TWFu").unwrap(), b"Man");
        assert_eq!(decode_base64("TWE=").unwrap(), b"Ma");
        assert_eq!(decode_base64("TQ==\n").unwrap(), b"M");
        assert!(decode_base64("@@@").is_none());
    }

    #[test]
    fn imports_the_sample_of_a_small_enterprise() {
        let bytes = include_bytes!("../../../../../engine/crates/regforms/xsd/J0901107/sample.xml");
        let imp = read_filed(bytes).unwrap();
        assert_eq!(imp.code, "J0901107");
        assert_eq!(imp.period_year, 2026);
        let get = |form: &str, line: &str| {
            imp.comparatives
                .iter()
                .find(|c| c.form == form && c.line == line)
                .and_then(|c| c.presented)
        };
        // Balance at the end of 2026 → the beginning of 2027.
        let t = |v: i64| Some(Thousands::as_filed(Decimal::new(v, 1)));
        assert_eq!(get("1-м", "1300"), t(12005));
        assert_eq!(get("1-м", "1420"), t(6505));
        // Income statement 2026 → the previous year of 2027.
        assert_eq!(get("2-м", "2350"), t(3280));
        assert!(imp.comparatives.iter().all(|c| c.year == 2027));
    }

    /// A cell with non-numeric text is named with its line, never imported as an empty line.
    #[test]
    fn a_cell_that_is_no_number_is_refused_with_its_line() {
        let bytes = include_bytes!("../../../../../engine/crates/regforms/xsd/J0901107/sample.xml");
        // The balance of line 1300 with the letter «O» in place of the zeros.
        let (cell, typo) = (b"<R1300G4>1200.5<", b"<R1300G4>12OO.5<");
        let at = bytes
            .windows(cell.len())
            .position(|w| w == cell)
            .expect("line 1300 of the sample");
        let mut damaged = bytes.to_vec();
        damaged[at..at + typo.len()].copy_from_slice(typo);
        let err = read_filed(&damaged).expect_err("a text in a cell");
        let text = format!("{err} {}", err.data());
        assert!(
            text.contains("Рядок 1300, графа 4: «12OO.5» — не число"),
            "{text}"
        );
    }
}
