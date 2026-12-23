//! Reads filed files back: the values of a file from the submissions journal as [`FormData`] (text
//! values by tag, table cells by `ROWNUM`), so a module can compare what it filed with what its
//! books show now (the clarifying VAT calculation takes column 4 from the filed return, Порядок
//! № 21 розд. VI п. 2).

use crate::document::FormData;
use crate::values::FieldValue;
use crate::xml;

/// The body (`DECLARBODY`) of a filed file as form data of `code`. Every value is text, as in
/// the file; `FieldValue::as_decimal` reads numbers.
pub fn read_form(code: &str, bytes: &[u8]) -> Result<FormData, String> {
    let (text, _) = xml::decode(bytes).map_err(|e| e.message)?;
    let doc = xml::parse(&text).map_err(|e| e.message)?;
    let body = doc
        .root
        .child("DECLARBODY")
        .ok_or_else(|| format!("у файлі {code} немає DECLARBODY"))?;
    let mut data = FormData::new(code);
    for el in &body.children {
        let value = FieldValue::Text(el.text.clone());
        // saturate: a value without a numeric ROWNUM is a field of the body, not a row of a table
        match el.attr("ROWNUM").and_then(|r| r.trim().parse::<u32>().ok()) {
            Some(row) => {
                data.cell(&el.name, row, value);
            }
            None => {
                data.set(&el.name, value);
            }
        }
    }
    Ok(data)
}

/// A filed value as a number; `None` if absent.
pub fn number(data: &FormData, tag: &str) -> Option<rust_decimal::Decimal> {
    data.get(tag).and_then(FieldValue::as_decimal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_values_and_rows() {
        let xml = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><DECLAR><DECLARHEAD><TIN>1</TIN></DECLARHEAD><DECLARBODY><HZY>2026</HZY><R11GB>-20</R11GB><T1RXXXXG4 ROWNUM=\"2\">420000080001</T1RXXXXG4></DECLARBODY></DECLAR>";
        let bytes = crate::cp1251::encode(xml);
        let d = read_form("J0200126", &bytes).unwrap();
        assert_eq!(number(&d, "R11GB"), Some(rust_decimal::Decimal::from(-20)));
        assert_eq!(
            d.rows["T1RXXXXG4"][&2],
            FieldValue::Text("420000080001".into())
        );
    }
}
