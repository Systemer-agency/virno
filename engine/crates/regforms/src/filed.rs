//! Reads filed files back: the values of a file from the submissions journal as [`FormData`] (text
//! values by tag, table cells by `ROWNUM`), so a module can compare what it filed with what its
//! books show now (the clarifying VAT calculation takes column 4 from the filed return, Порядок
//! № 21 розд. VI п. 2).

use kernel::Exact;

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

/// A number of a filed value: a field the file does not have or leaves blank is `None` (the forms
/// do not write zeros); a text that is not a number is an error, never a zero — the clarifying
/// document would take the wrong «раніше подано».
pub fn number(data: &FormData, tag: &str) -> Result<Option<Exact>, String> {
    let Some(value) = data.get(tag) else {
        return Ok(None);
    };
    of_value(value).map_err(|t| format!("у файлі {} в полі {tag} не число: «{t}»", data.code))
}

/// A number of the cell `row` of a column of a filed table ([`number`]).
pub fn cell_number(data: &FormData, tag: &str, row: u32) -> Result<Option<Exact>, String> {
    let Some(value) = data.rows.get(tag).and_then(|r| r.get(&row)) else {
        return Ok(None);
    };
    of_value(value).map_err(|t| {
        format!(
            "у файлі {} в рядку {row} у полі {tag} не число: «{t}»",
            data.code
        )
    })
}

/// The number of a value, `None`: blank; the error is its text.
fn of_value(value: &FieldValue) -> Result<Option<Exact>, String> {
    if let FieldValue::Text(t) = value
        && t.trim().is_empty()
    {
        return Ok(None);
    }
    match value.as_decimal() {
        Some(d) => Ok(Some(Exact::new(d))),
        None => Err(match value {
            FieldValue::Text(t) => t.trim().to_string(),
            FieldValue::Date(_) | FieldValue::Number(_) | FieldValue::Flag(_) => {
                format!("{value:?}")
            }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rust_decimal_macros::dec;

    #[test]
    fn reads_values_and_rows() {
        let xml = "<?xml version=\"1.0\" encoding=\"windows-1251\"?><DECLAR><DECLARHEAD><TIN>1</TIN></DECLARHEAD><DECLARBODY><HZY>2026</HZY><R11GB>-20</R11GB><T1RXXXXG4 ROWNUM=\"2\">420000080001</T1RXXXXG4></DECLARBODY></DECLAR>";
        let bytes = crate::cp1251::encode(xml);
        let d = read_form("J0200126", &bytes).unwrap();
        assert_eq!(number(&d, "R11GB"), Ok(Some(Exact::new(dec!(-20)))));
        assert_eq!(
            d.rows["T1RXXXXG4"][&2],
            FieldValue::Text("420000080001".into())
        );
    }

    #[test]
    fn a_value_that_is_no_number_is_an_error_and_a_blank_one_is_none() {
        let xml = "<?xml version=\"1.0\" encoding=\"UTF-8\"?><DECLAR><DECLARBODY><R150GB>-6OO</R150GB><R170GB></R170GB><T1RXXXXG6 ROWNUM=\"1\">1 200</T1RXXXXG6><T1RXXXXG6 ROWNUM=\"2\">1200</T1RXXXXG6></DECLARBODY></DECLAR>";
        let d = read_form("J0200126", xml.as_bytes()).unwrap();
        assert_eq!(
            number(&d, "R150GB"),
            Err("у файлі J0200126 в полі R150GB не число: «-6OO»".to_string())
        );
        assert_eq!(number(&d, "R170GB"), Ok(None));
        assert_eq!(number(&d, "R180GB"), Ok(None));
        assert_eq!(
            cell_number(&d, "T1RXXXXG6", 1),
            Err("у файлі J0200126 в рядку 1 у полі T1RXXXXG6 не число: «1 200»".to_string())
        );
        assert_eq!(
            cell_number(&d, "T1RXXXXG6", 2),
            Ok(Some(Exact::new(dec!(1200))))
        );
        assert_eq!(cell_number(&d, "T1RXXXXG6", 3), Ok(None));
    }
}
