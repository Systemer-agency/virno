//! The values of the last filed document of a submission key. A clarifying declaration repeats the
//! lines of the declaration it clarifies («нараховано за даними раніше поданої декларації», р. 4
//! J0602008, р. 3 J0303604, р. 4 розділу II J0312208) and shows the difference (п. 50.1 ПКУ). The
//! values are read back from the stored XML, which is byte for byte the file given to the user, so
//! the clarification refers to what was really filed.

use std::collections::BTreeMap;

use rust_decimal::Decimal;
use serde::Serialize;

use crate::document::DocState;
use crate::xml;

/// The values of one form (main or annex) of a filed document: `DECLARBODY` tags with their
/// texts; table cells keep their `ROWNUM`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformPreviousForm")]
pub struct PreviousForm {
    pub code: String,
    /// Tag → `(ROWNUM, text)`: first the plain fields (`ROWNUM` is `None`), then the cells of the
    /// table by `ROWNUM`; equal ones in the order of the file.
    pub values: BTreeMap<String, Vec<(Option<u32>, String)>>,
}

impl PreviousForm {
    /// Reads the body values of an XML file (windows-1251 or UTF-8). `None` for a file that is
    /// not a DPS document.
    pub fn read(code: &str, bytes: &[u8]) -> Option<Self> {
        let (text, _) = xml::decode(bytes).ok()?;
        let doc = xml::parse(&text).ok()?;
        let body = doc.root.child("DECLARBODY")?;
        let mut values: BTreeMap<String, Vec<(Option<u32>, String)>> = BTreeMap::new();
        for n in &body.children {
            // saturate: a value without a numeric ROWNUM is a field of the body, not a row of a table
            let row = n.attr("ROWNUM").and_then(|r| r.trim().parse().ok());
            values
                .entry(n.name.clone())
                .or_default()
                .push((row, n.text.trim().to_string()));
        }
        for cells in values.values_mut() {
            cells.sort_by_key(|(row, _)| *row);
        }
        Some(PreviousForm {
            code: code.to_string(),
            values,
        })
    }

    /// Text of a plain field (`None` when the field was not written).
    pub fn text(&self, tag: &str) -> Option<&str> {
        self.values
            .get(tag)?
            .iter()
            .find(|(r, t)| r.is_none() && !t.is_empty())
            .map(|(_, t)| t.as_str())
    }

    /// A plain field as a number; an absent field is zero (the forms do not write zeros), a text
    /// that is not a number is an error of the file.
    pub fn number(&self, tag: &str) -> Result<Decimal, String> {
        match self.text(tag).map(str::trim).filter(|t| !t.is_empty()) {
            None => Ok(Decimal::ZERO),
            Some(t) => t
                .parse()
                .map_err(|_| format!("у файлі {} в полі {tag} не число: «{t}»", self.code)),
        }
    }

    /// Cells of a table column in `ROWNUM` order.
    pub fn column(&self, tag: &str) -> Vec<(u32, &str)> {
        self.values
            .get(tag)
            .into_iter()
            .flatten()
            .filter_map(|(r, t)| r.map(|r| (r, t.as_str())))
            .collect()
    }

    /// The text of a table cell (`None`: the row has no such cell).
    pub fn cell(&self, tag: &str, row: u32) -> Option<&str> {
        let cells = self.values.get(tag)?;
        let first = cells.partition_point(|(r, _)| *r < Some(row));
        cells
            .get(first)
            .filter(|(r, _)| *r == Some(row))
            .map(|(_, t)| t.as_str())
    }

    /// A table cell as a number (absent — zero), a text that is not a number is an error of the
    /// file.
    pub fn cell_number(&self, tag: &str, row: u32) -> Result<Decimal, String> {
        match self.cell(tag, row).map(str::trim).filter(|t| !t.is_empty()) {
            None => Ok(Decimal::ZERO),
            Some(t) => t.parse().map_err(|_| {
                format!(
                    "у файлі {} в рядку {row} у полі {tag} не число: «{t}»",
                    self.code
                )
            }),
        }
    }
}

/// The last filed document of a key with the values of every file of its package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformPreviousFiling")]
pub struct PreviousFiling {
    pub state: DocState,
    pub c_doc_type: u32,
    pub file_name: String,
    pub d_fill: chrono::NaiveDate,
    /// The main form first, then the annexes, in the order of the package.
    pub forms: Vec<PreviousForm>,
}

impl PreviousFiling {
    /// The first file of the form `code` (main or annex).
    pub fn form(&self, code: &str) -> Option<&PreviousForm> {
        self.forms.iter().find(|f| f.code == code)
    }

    /// Every file of the form `code` (several annexes of one kind).
    pub fn forms_of<'a>(&'a self, code: &'a str) -> impl Iterator<Item = &'a PreviousForm> + 'a {
        self.forms.iter().filter(move |f| f.code == code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn values_of_a_body_are_read_with_rownum() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><DECLAR xmlns:xsi="http://www.w3.org/2001/XMLSchema-instance"><DECLARHEAD><TIN>1</TIN></DECLARHEAD><DECLARBODY><HZ>1</HZ><R03G3>30240.00</R03G3><T1RXXXXG17 ROWNUM="2">12096.00</T1RXXXXG17><T1RXXXXG17 ROWNUM="1">15120.00</T1RXXXXG17><R06G9 xsi:nil="true"/></DECLARBODY></DECLAR>"#;
        let f = PreviousForm::read("J0602008", xml.as_bytes()).unwrap();
        assert_eq!(f.text("HZ"), Some("1"));
        assert_eq!(f.number("R03G3"), Ok(dec!(30240)));
        // Absent and empty fields are zero.
        assert_eq!(f.number("R03G4"), Ok(dec!(0)));
        assert_eq!(f.number("R06G9"), Ok(dec!(0)));
        assert_eq!(
            f.column("T1RXXXXG17"),
            vec![(1, "15120.00"), (2, "12096.00")]
        );
        assert_eq!(f.cell_number("T1RXXXXG17", 2), Ok(dec!(12096)));
        assert_eq!(f.cell_number("T1RXXXXG17", 3), Ok(dec!(0)));
        assert_eq!(f.cell("T1RXXXXG17", 1), Some("15120.00"));
        assert_eq!(f.cell("T1RXXXXG17", 3), None);
        assert_eq!(f.cell("R03G3", 1), None, "a plain field is no cell");
    }

    #[test]
    fn a_text_that_is_no_number_is_an_error_not_a_zero() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?><DECLAR><DECLARBODY><R03G3>30240,00</R03G3><T1RXXXXG17 ROWNUM="1">x</T1RXXXXG17></DECLARBODY></DECLAR>"#;
        let f = PreviousForm::read("J0602008", xml.as_bytes()).unwrap();
        assert_eq!(
            f.number("R03G3"),
            Err("у файлі J0602008 в полі R03G3 не число: «30240,00»".to_string())
        );
        assert_eq!(
            f.cell_number("T1RXXXXG17", 1),
            Err("у файлі J0602008 в рядку 1 у полі T1RXXXXG17 не число: «x»".to_string())
        );
    }
}
