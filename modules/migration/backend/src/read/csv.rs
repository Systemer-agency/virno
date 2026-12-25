//! CSV / TXT saved from a table of BAS: the encoding (UTF-8 with or without BOM,
//! otherwise windows-1251), the delimiter (`;`, TAB or `,`), quotes by RFC 4180.

use super::{Cell, RawRow, RawSheet, Workbook, limits};

/// Decodes the bytes: a UTF-8 BOM or valid UTF-8 → UTF-8, otherwise windows-1251.
pub fn decode(bytes: &[u8]) -> (String, &'static str) {
    if let Some(rest) = bytes.strip_prefix(b"\xEF\xBB\xBF") {
        return (String::from_utf8_lossy(rest).into_owned(), "utf-8");
    }
    match std::str::from_utf8(bytes) {
        Ok(s) => (s.to_string(), "utf-8"),
        Err(_) => {
            let (text, _) = encoding_rs::WINDOWS_1251.decode_without_bom_handling(bytes);
            (text.into_owned(), "windows-1251")
        }
    }
}

/// Splits the text into records per RFC 4180, handling a doubled quote inside a quoted field and
/// line breaks inside quotes. `limit` is the number of records to read (`None` for all). Of a record
/// longer than [`limits::MAX_COLS`] one field more is kept, which tells that it is longer: a file of
/// separators alone is not a list of millions of empty texts.
pub fn records(text: &str, delimiter: char, limit: Option<usize>) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut at_start = true;
    let mut chars = text.chars().peekable();
    let end_field = |record: &mut Vec<String>, field: &mut String| {
        if record.len() <= limits::MAX_COLS {
            record.push(std::mem::take(field));
        } else {
            field.clear();
        }
    };
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if at_start => {
                quoted = true;
                at_start = false;
            }
            c if c == delimiter => {
                end_field(&mut record, &mut field);
                at_start = true;
            }
            '\r' => {}
            '\n' => {
                end_field(&mut record, &mut field);
                out.push(std::mem::take(&mut record));
                at_start = true;
                if limit.is_some_and(|l| out.len() >= l) {
                    return out;
                }
            }
            c => {
                field.push(c);
                at_start = false;
            }
        }
    }
    if !field.is_empty() || !record.is_empty() {
        end_field(&mut record, &mut field);
        out.push(record);
    }
    out
}

/// The delimiter that gives the most rows with the same number (≥ 2) of columns among the
/// first 20 non-empty rows; `;` when none does.
pub fn delimiter(text: &str) -> char {
    let mut best = (';', 0usize);
    for d in [';', '\t', ','] {
        let counts: Vec<usize> = records(text, d, Some(40))
            .into_iter()
            .filter(|r| r.iter().any(|f| !f.trim().is_empty()))
            .take(20)
            .map(|r| r.len())
            .collect();
        let mut modal = (0usize, 0usize);
        for &n in &counts {
            let k = counts.iter().filter(|&&m| m == n).count();
            if n >= 2 && (k > modal.1 || (k == modal.1 && n > modal.0)) {
                modal = (n, k);
            }
        }
        if modal.1 > best.1 {
            best = (d, modal.1);
        }
    }
    best.0
}

/// Reads a CSV file into one sheet.
pub fn read(bytes: &[u8]) -> Result<Workbook, &'static str> {
    let (text, encoding) = decode(bytes);
    let d = delimiter(&text);
    let mut warnings = Vec::new();
    let mut rows = Vec::new();
    // One record past the limit tells that there are more; the rest is not read.
    let bound = Some(limits::MAX_ROWS + 1);
    for (i, rec) in records(&text, d, bound).into_iter().enumerate() {
        if rows.len() >= limits::MAX_ROWS {
            return Err("too_many_rows");
        }
        let mut cells: Vec<Cell> = Vec::with_capacity(rec.len());
        for (j, f) in rec.into_iter().enumerate() {
            if j >= limits::MAX_COLS {
                warnings.push((
                    crate::report::MigrationNotice::ColumnsCut,
                    format!(
                        "рядок {}: колонки після {} не читаються",
                        i + 1,
                        limits::MAX_COLS
                    ),
                ));
                break;
            }
            let f = if f.chars().count() > limits::MAX_CELL_CHARS {
                warnings.push((
                    crate::report::MigrationNotice::CellCut,
                    format!(
                        "рядок {}, колонка {}: текст обрізано до {} символів",
                        i + 1,
                        j + 1,
                        limits::MAX_CELL_CHARS
                    ),
                ));
                f.chars().take(limits::MAX_CELL_CHARS).collect()
            } else {
                f
            };
            cells.push(if f.trim().is_empty() {
                Cell::Empty
            } else {
                Cell::Text(f)
            });
        }
        rows.push(RawRow {
            num: i + 1,
            level: 0,
            cells,
        });
    }
    Ok(Workbook {
        format: "csv",
        encoding: Some(encoding),
        sheets: vec![RawSheet {
            title: String::new(),
            rows,
            has_levels: false,
        }],
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodings() {
        assert_eq!(decode("Код".as_bytes()).1, "utf-8");
        let mut bom = b"\xEF\xBB\xBF".to_vec();
        bom.extend("Код".as_bytes());
        assert_eq!(decode(&bom), ("Код".to_string(), "utf-8"));
        let (cp, _, _) = encoding_rs::WINDOWS_1251.encode("Найменування;Код");
        assert_eq!(
            decode(&cp),
            ("Найменування;Код".to_string(), "windows-1251")
        );
    }

    #[test]
    fn delimiters() {
        assert_eq!(delimiter("a;b;c\n1;2;3\n"), ';');
        assert_eq!(delimiter("a\tb\n1\t2\n"), '\t');
        assert_eq!(delimiter("a,b\n1,2\n"), ',');
        // The decimal comma of amounts does not win over the semicolon.
        assert_eq!(delimiter("Рахунок;Сума\n361;1200,50\n631;7,00\n"), ';');
        assert_eq!(delimiter("просто текст\nще текст\n"), ';');
    }

    #[test]
    fn a_file_of_too_many_rows_is_refused() {
        let e = read("а;б\n".repeat(limits::MAX_ROWS + 1).as_bytes()).unwrap_err();
        assert_eq!(e, "too_many_rows");
    }

    /// The fields past the last column are not kept, whatever their number.
    #[test]
    fn a_line_of_separators_is_cut_while_it_is_read() {
        let text = ";".repeat(1_000_000);
        assert_eq!(
            records(&text, ';', None).first().map(Vec::len),
            Some(limits::MAX_COLS + 1)
        );
        let book = read(text.as_bytes()).unwrap();
        assert_eq!(book.sheets[0].rows[0].cells.len(), limits::MAX_COLS);
        assert_eq!(book.warnings.len(), 1);
    }

    #[test]
    fn rfc_4180_quotes() {
        let r = records("\"ТОВ \"\"Гамма\"\"\";1\n\"два\nрядки\";2\r\n", ';', None);
        assert_eq!(
            r,
            vec![
                vec!["ТОВ \"Гамма\"".to_string(), "1".to_string()],
                vec!["два\nрядки".to_string(), "2".to_string()],
            ]
        );
    }
}
