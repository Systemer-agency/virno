//! Reading the files: format recognition by content, CSV, XLSX, limits and security. Everything
//! happens in memory: files are never written to disk.

pub mod csv;
pub mod values;
pub mod xlsx;

use chrono::NaiveDate;

/// File limits.
pub mod limits {
    /// Files in one call.
    pub const MAX_FILES: usize = 20;
    /// Size of one decoded file.
    pub const MAX_FILE_BYTES: usize = 10 * 1024 * 1024;
    /// Total size of the decoded files of a call.
    pub const MAX_TOTAL_BYTES: usize = 20 * 1024 * 1024;
    // The bounds of the ZIP container (parts, unpacked bytes, ratio) are in
    // `engine::platform::zip::Limits::XLSX`, the single reader of containers.
    /// Rows of a file: of all the sheets of a workbook together, without the rows that have no cells.
    pub const MAX_ROWS: usize = 200_000;
    /// Columns of a sheet (more are cut off with a warning).
    pub const MAX_COLS: usize = 256;
    /// Characters of a cell (more are cut off with a warning).
    pub const MAX_CELL_CHARS: usize = 32_767;
    /// The number of characters in all text cells of a workbook after shared strings are resolved:
    /// a small file can refer to one long shared string from every cell (security review).
    pub const MAX_BOOK_TEXT_CHARS: usize = 50_000_000;
    /// Cells of all sheets of a workbook, including the empty ones before a filled one: a row with
    /// only its last column filled takes the room of all of them.
    pub const MAX_BOOK_CELLS: usize = 10_000_000;
    /// Sheets of a workbook.
    pub const MAX_SHEETS: usize = 1000;
    /// Depth of XML elements.
    pub const MAX_XML_DEPTH: usize = 64;
    /// Attributes of one XML element (SpreadsheetML has a few dozen at most): the bound keeps the
    /// check of repeated names, which the reader does for each attribute, cheap on any file.
    pub const MAX_ATTRIBUTES: usize = 256;
    /// Length of an XML attribute value.
    pub const MAX_ATTR_BYTES: usize = 1024 * 1024;
    /// Catalog objects created by one run.
    pub const MAX_CREATED: u32 = 50_000;
}

/// A cell value as read from the file. Formulas are never evaluated: an XLSX cell gives its
/// cached value; a text starting with `=` stays text.
#[derive(Debug, Clone, PartialEq)]
pub enum Cell {
    Empty,
    Text(String),
    /// A number of an XLSX cell, as written in the file (`"240000"`, `"0.1"`).
    Number(String),
    /// A number with a date format (converted from the Excel serial).
    Date(NaiveDate),
    Bool(bool),
}

impl Cell {
    pub fn is_empty(&self) -> bool {
        match self {
            Cell::Empty => true,
            Cell::Text(s) | Cell::Number(s) => s.trim().is_empty(),
            Cell::Date(_) | Cell::Bool(_) => false,
        }
    }

    /// The text of the cell as the accountant sees it.
    pub fn text(&self) -> String {
        match self {
            Cell::Empty => String::new(),
            Cell::Text(s) => s.trim().to_string(),
            Cell::Number(s) => s.trim().to_string(),
            Cell::Date(d) => kernel::format_date_ua(*d),
            Cell::Bool(b) => if *b { "Так" } else { "Ні" }.to_string(),
        }
    }
}

/// A row of a sheet: its number as in Excel (from 1) and the outline level of `<row>`.
#[derive(Debug, Clone)]
pub struct RawRow {
    pub num: usize,
    pub level: usize,
    pub cells: Vec<Cell>,
}

impl RawRow {
    pub fn cell(&self, i: usize) -> &Cell {
        // saturate: a column the row does not have is an empty cell
        self.cells.get(i).unwrap_or(&Cell::Empty)
    }

    pub fn text(&self, i: usize) -> String {
        self.cell(i).text()
    }

    pub fn is_blank(&self) -> bool {
        self.cells.iter().all(Cell::is_empty)
    }
}

/// A sheet of a workbook (a CSV file is one sheet).
#[derive(Debug, Clone, Default)]
pub struct RawSheet {
    pub title: String,
    pub rows: Vec<RawRow>,
    /// Some row has an outline level (`outlineLevel`).
    pub has_levels: bool,
}

/// A file read into sheets.
#[derive(Debug, Clone)]
pub struct Workbook {
    /// `csv` or `xlsx`.
    pub format: &'static str,
    /// The encoding of a CSV file (`utf-8`, `windows-1251`).
    pub encoding: Option<&'static str>,
    pub sheets: Vec<RawSheet>,
    /// Warnings of reading (cut cells, columns): the code of the catalogue and the text.
    pub warnings: Vec<(crate::report::MigrationNotice, String)>,
}

/// A file that cannot be read: a code and the Ukrainian text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileError {
    pub code: &'static str,
    pub message: String,
}

impl FileError {
    pub fn new(code: &'static str, file: &str) -> Self {
        let message = match code {
            "empty_file" => format!("Файл «{file}» порожній"),
            "xlsx_corrupt" => {
                format!("Файл «{file}» пошкоджений або не є книгою Excel (XLSX)")
            }
            "dtd_forbidden" => format!(
                "Файл «{file}» містить оголошення DTD — з міркувань безпеки такі файли не приймаються"
            ),
            "file_too_large" => format!("Файл «{file}» більший за 10 МБ"),
            "xlsx_too_large" => format!(
                "Файл «{file}» містить забагато тексту в клітинках — розділіть файл або приберіть зайві колонки"
            ),
            "zip_limits" => format!(
                "Файл «{file}» розпаковується в завеликий обсяг — можливо, це не книга Excel"
            ),
            "too_many_rows" => {
                format!("Файл «{file}»: понад 200 000 рядків — розділіть файл")
            }
            "header_not_found" => format!(
                "Файл «{file}»: не знайдено рядка заголовків таблиці — перший рядок має містити назви колонок (наприклад, «Найменування», «Рахунок»)"
            ),
            "sheet_kind_unknown" => format!(
                "Файл «{file}»: не вдалося визначити, що містить таблиця — виберіть вид на кроці «Розпізнавання»"
            ),
            _ => format!("Файл «{file}» не читається"),
        };
        FileError { code, message }
    }

    fn unsupported(file: &str, what: &str) -> Self {
        let message = match what {
            "mxl" => format!(
                "Файл «{file}»: формат MXL (табличний документ BAS / 1С) не читається. Відкрийте його в BAS і збережіть його як «Лист Excel 2007-… (*.xlsx)»"
            ),
            "xls" => format!(
                "Файл «{file}»: формат XLS (Excel 97–2003) не читається. Збережіть файл як XLSX"
            ),
            _ => format!(
                "Файл «{file}»: XML-вивантаження 1С ще не підтримується — збережіть списки й ОСВ у XLSX"
            ),
        };
        FileError {
            code: "unsupported_format",
            message,
        }
    }
}

// not-a-norm: technical: the signature of a file, the header of OLE2 (.xls)
const OLE2: &[u8] = &[0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// Reads a file recognized by its content, not by its extension.
pub fn read_file(name: &str, bytes: &[u8]) -> Result<Workbook, FileError> {
    if bytes.is_empty() {
        return Err(FileError::new("empty_file", name));
    }
    if bytes.len() > limits::MAX_FILE_BYTES {
        return Err(FileError::new("file_too_large", name));
    }
    if bytes.starts_with(b"PK\x03\x04") {
        return xlsx::read(bytes).map_err(|code| FileError::new(code, name));
    }
    if bytes.starts_with(OLE2) {
        return Err(FileError::unsupported(name, "xls"));
    }
    if bytes.starts_with(b"MOXCEL") {
        return Err(FileError::unsupported(name, "mxl"));
    }
    // saturate: a file without the byte order mark stays as is
    let body = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    let start = body
        .iter()
        .position(|b| !b.is_ascii_whitespace())
        // saturate: a file without a header line starts at its first byte
        .map_or(&body[..0], |p| &body[p..]);
    if start.is_empty() {
        return Err(FileError::new("empty_file", name));
    }
    if start.starts_with(b"<") {
        return Err(FileError::unsupported(name, "xml"));
    }
    csv::read(bytes).map_err(|code| FileError::new(code, name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_are_recognized_by_content() {
        assert_eq!(read_file("a", b"").unwrap_err().code, "empty_file");
        assert_eq!(read_file("a", b"  \n").unwrap_err().code, "empty_file");
        let mut xls = OLE2.to_vec();
        xls.extend([0u8; 20]);
        let e = read_file("a.xls", &xls).unwrap_err();
        assert_eq!(e.code, "unsupported_format");
        assert!(e.message.contains("XLS (Excel 97–2003)"));
        let e = read_file("a.mxl", b"MOXCEL\0\0").unwrap_err();
        assert!(e.message.contains("збережіть його як «Лист Excel 2007"));
        let e = read_file("a.xml", b"<?xml version=\"1.0\"?><a/>").unwrap_err();
        assert!(e.message.contains("XML-вивантаження"));
        assert_eq!(
            read_file("a.xlsx", b"PK\x03\x04broken").unwrap_err().code,
            "xlsx_corrupt"
        );
        let wb = read_file("a.csv", "Найменування;Код\nА;1\n".as_bytes()).unwrap();
        assert_eq!(wb.format, "csv");
    }
}
