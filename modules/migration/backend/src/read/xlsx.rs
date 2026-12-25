//! XLSX (Office Open XML SpreadsheetML, ECMA-376), read in memory with `zip` and `quick-xml`:
//! * the ZIP container: at most 1 000 parts, each read through `take(limit)` (the sizes in the ZIP
//!   headers are not trusted); the compression ratio of a part over 1 MB is ≤ 200 : 1; no encrypted
//!   parts; part names with `..` or an absolute path are ignored;
//! * XML: a `<!DOCTYPE>` is refused (no DTD, so no external entities and no entity expansion —
//!   OWASP XXE), only the five predefined entities and character references, depth ≤ 64, at most
//!   256 attributes per element, attribute values ≤ 1 MB;
//! * the size in memory: the rows, the cells and the text of a workbook are limited ([`limits`]), a
//!   row without cells is not kept, and a sheet has a part of its own;
//! * cells: shared strings, inline strings, cached formula values (never evaluated), numbers with a
//!   date format → dates (1900 or 1904 system), booleans; the `outlineLevel` of rows.

use std::collections::{HashMap, HashSet};

use chrono::{Duration, NaiveDate};
use quick_xml::events::Event;

use engine::platform::zip::{Limits, ZipError, ZipReader, read_zip};

use super::{Cell, RawRow, RawSheet, Workbook, limits};

type R<T> = Result<T, &'static str>;

/// A simplified XML event: names are local names (without the namespace prefix).
enum Ev {
    Start(String, Vec<(String, String)>),
    End(String),
    Text(String),
}

/// Streams the events of an XML part with the security checks.
fn scan(bytes: &[u8], mut f: impl FnMut(Ev) -> R<()>) -> R<()> {
    let mut reader = quick_xml::Reader::from_reader(bytes);
    reader.config_mut().check_end_names = true;
    let mut buf = Vec::new();
    let mut depth = 0usize;
    loop {
        let ev = reader
            .read_event_into(&mut buf)
            .map_err(|_| "xlsx_corrupt")?;
        match ev {
            Event::DocType(_) => return Err("dtd_forbidden"),
            Event::Start(e) => element(&e, false, &mut depth, &mut f)?,
            Event::Empty(e) => element(&e, true, &mut depth, &mut f)?,
            Event::End(e) => {
                depth = depth.saturating_sub(1);
                f(Ev::End(e.local_name().into_inner().to_string()))?;
            }
            Event::Text(t) => {
                f(Ev::Text(t.to_string()))?;
            }
            Event::CData(t) => {
                f(Ev::Text(t.to_string()))?;
            }
            Event::GeneralRef(r) => {
                let text = if r.is_char_ref() {
                    match r.resolve_char_ref().map_err(|_| "xlsx_corrupt")? {
                        Some(c) => c.to_string(),
                        None => return Err("xlsx_corrupt"),
                    }
                } else {
                    match &*r {
                        "lt" => "<",
                        "gt" => ">",
                        "amp" => "&",
                        "quot" => "\"",
                        "apos" => "'",
                        // There is no DTD, so there are no other entities.
                        _ => return Err("xlsx_corrupt"),
                    }
                    .to_string()
                };
                f(Ev::Text(text))?;
            }
            Event::Eof => break,
            Event::Decl(_) | Event::PI(_) | Event::Comment(_) => {}
        }
        buf.clear();
    }
    Ok(())
}

/// An opening tag (or an empty element `<x/>`, which closes at once): its name and attributes,
/// within the limits on depth, attribute count and attribute size.
fn element(
    e: &quick_xml::events::BytesStart<'_>,
    empty: bool,
    depth: &mut usize,
    f: &mut impl FnMut(Ev) -> R<()>,
) -> R<()> {
    let name = e.local_name().into_inner().to_string();
    let mut attrs = Vec::new();
    for a in e.attributes() {
        let a = a.map_err(|_| "xlsx_corrupt")?;
        if a.value.len() > limits::MAX_ATTR_BYTES || attrs.len() >= limits::MAX_ATTRIBUTES {
            return Err("xlsx_corrupt");
        }
        let key = a.key.local_name().into_inner().to_string();
        // References are resolved; the value's whitespace stays as written.
        let value = quick_xml::escape::unescape(&a.value)
            .map_err(|_| "xlsx_corrupt")?
            .into_owned();
        attrs.push((key, value));
    }
    *depth += 1;
    if *depth > limits::MAX_XML_DEPTH {
        return Err("xlsx_corrupt");
    }
    f(Ev::Start(name.clone(), attrs))?;
    if empty {
        *depth -= 1;
        f(Ev::End(name))?;
    }
    Ok(())
}

fn attr<'a>(attrs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    attrs
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
}

/// The container's parts, read within the limits (`engine::platform::zip`, [`Limits::XLSX`]: the
/// bounds in `limits`).
struct Package<'a> {
    zip: ZipReader<'a>,
}

/// The error code for a container that cannot be read.
fn zip_error(e: ZipError) -> &'static str {
    match e {
        ZipError::TooLarge => "zip_limits",
        ZipError::Corrupt | ZipError::Encrypted => "xlsx_corrupt",
    }
}

impl<'a> Package<'a> {
    fn open(bytes: &'a [u8]) -> R<Package<'a>> {
        Ok(Package {
            zip: read_zip(bytes, Limits::XLSX).map_err(zip_error)?,
        })
    }

    fn has(&self, name: &str) -> bool {
        self.zip.has(name)
    }

    /// A part by name; `None` when absent.
    fn part(&mut self, name: &str) -> R<Option<Vec<u8>>> {
        self.zip.part(name).map_err(zip_error)
    }
}

/// Built-in number formats that are dates (ECMA-376 Part 1, §18.8.30).
fn builtin_date(id: u32) -> bool {
    (14..=22).contains(&id) || (45..=47).contains(&id) || (27..=36).contains(&id)
}

/// A custom format code is a date when it has `d`, `m` or `y` outside quotes and brackets.
fn custom_date(code: &str) -> bool {
    let mut quoted = false;
    let mut bracket = false;
    for c in code.chars() {
        match c {
            '"' => quoted = !quoted,
            '[' if !quoted => bracket = true,
            ']' if !quoted => bracket = false,
            'd' | 'D' | 'm' | 'M' | 'y' | 'Y' if !quoted && !bracket => return true,
            _ => {}
        }
    }
    false
}

/// Date styles of `cellXfs` by index.
fn date_styles(xml: &[u8]) -> R<Vec<bool>> {
    let mut custom: HashMap<u32, bool> = HashMap::new();
    let mut styles = Vec::new();
    let mut in_xfs = false;
    scan(xml, |ev| {
        match ev {
            Ev::Start(n, a) if n == "numFmt" => {
                if let (Some(id), Some(code)) = (
                    // saturate: a style without a number format is the general one (ECMA-376: id 0)
                    attr(&a, "numFmtId").and_then(|v| v.parse().ok()),
                    attr(&a, "formatCode"),
                ) {
                    custom.insert(id, custom_date(code));
                }
            }
            Ev::Start(n, _) if n == "cellXfs" => in_xfs = true,
            Ev::End(n) if n == "cellXfs" => in_xfs = false,
            Ev::Start(n, a) if n == "xf" && in_xfs => {
                let id: u32 = attr(&a, "numFmtId")
                    // saturate: a style without a number format is the general one (ECMA-376: id 0)
                    .and_then(|v| v.parse().ok())
                    // saturate: a style without a number format is the general one (ECMA-376: id 0)
                    .unwrap_or(0);
                styles.push(custom.get(&id).copied().unwrap_or_else(|| builtin_date(id)));
            }
            Ev::Start(..) | Ev::End(_) | Ev::Text(_) => {}
        }
        Ok(())
    })?;
    Ok(styles)
}

fn shared_strings(xml: &[u8]) -> R<Vec<String>> {
    let mut out = Vec::new();
    // The string being read and its length in characters, updated as it grows: counting the whole
    // string on every text run would be quadratic in the number of runs.
    let mut cur: Option<(String, usize)> = None;
    let mut in_t = false;
    let mut skip = 0usize; // inside <rPh> (phonetic runs)
    scan(xml, |ev| {
        match ev {
            Ev::Start(n, _) if n == "si" => cur = Some((String::new(), 0)),
            Ev::End(n) if n == "si" => {
                // A shared string is there for a cell.
                if out.len() >= limits::MAX_BOOK_CELLS {
                    return Err("xlsx_too_large");
                }
                // saturate: a shared string without a text is empty
                out.push(cur.take().map(|(s, _)| s).unwrap_or_default());
            }
            Ev::Start(n, _) if n == "rPh" => skip += 1,
            Ev::End(n) if n == "rPh" => skip = skip.saturating_sub(1),
            Ev::Start(n, _) if n == "t" => in_t = true,
            Ev::End(n) if n == "t" => in_t = false,
            Ev::Text(t) if in_t && skip == 0 => {
                // A cell never holds more than MAX_CELL_CHARS, so cut the shared string too.
                if let Some((c, len)) = cur.as_mut()
                    && *len < limits::MAX_CELL_CHARS
                {
                    for ch in t.chars().take(limits::MAX_CELL_CHARS - *len) {
                        c.push(ch);
                        *len += 1;
                    }
                }
            }
            Ev::Start(..) | Ev::End(_) | Ev::Text(_) => {}
        }
        Ok(())
    })?;
    Ok(out)
}

/// Column index (from 0) of a cell reference like `AB12`.
fn column_of(r: &str) -> Option<usize> {
    let letters = r.bytes().take_while(u8::is_ascii_alphabetic);
    let mut n = 0usize;
    for c in letters {
        n = n * 26 + usize::from(c.to_ascii_uppercase() - b'A') + 1;
        if n > 16_384 {
            return None;
        }
    }
    // Without letters there is no column.
    n.checked_sub(1)
}

/// The serial of 31.12.9999, the last date Excel has.
const MAX_EXCEL_SERIAL: i64 = 2_958_465;

/// An Excel serial date (1900 system: serial 1 = 01.01.1900, and 60 is the non-existent 29.02.1900;
/// 1904 system: serial 0 = 01.01.1904).
pub fn excel_date(serial: &str, date1904: bool) -> Option<NaiveDate> {
    let v: rust_decimal::Decimal = serial.trim().parse().ok()?;
    let days = v.trunc();
    let days: i64 = days.try_into().ok()?;
    // Excel's last date is 31.12.9999 (serial 2 958 465); anything beyond is not a date and
    // must not reach `Duration`, which panics on overflow (security review).
    if !(-1_000..=MAX_EXCEL_SERIAL).contains(&days) {
        return None;
    }
    if date1904 {
        // not-a-norm: technical: the Excel 1904 date epoch
        return NaiveDate::from_ymd_opt(1904, 1, 1)?.checked_add_signed(Duration::try_days(days)?);
    }
    match days {
        d if d < 1 => None,
        60 => None,
        d if d < 60 => {
            // not-a-norm: technical: the Excel 1900 date epoch (with its 29.02.1900)
            NaiveDate::from_ymd_opt(1899, 12, 31)?.checked_add_signed(Duration::try_days(d)?)
        }
        // not-a-norm: technical: the Excel 1900 date epoch (with its 29.02.1900)
        d => NaiveDate::from_ymd_opt(1899, 12, 30)?.checked_add_signed(Duration::try_days(d)?),
    }
}

struct SheetCtx<'a> {
    strings: &'a [String],
    /// Characters of text cells resolved so far in the workbook ([limits::MAX_BOOK_TEXT_CHARS]).
    text_chars: std::cell::Cell<usize>,
    /// Cells of the workbook so far ([limits::MAX_BOOK_CELLS]).
    cells: std::cell::Cell<usize>,
    /// Rows of the workbook so far ([limits::MAX_ROWS]).
    rows: std::cell::Cell<usize>,
    dates: &'a [bool],
    date1904: bool,
}

impl SheetCtx<'_> {
    /// Counts resolved text against the workbook budget; over it the file is refused.
    fn spend(&self, chars: usize) -> R<()> {
        let total = self.text_chars.get().saturating_add(chars);
        if total > limits::MAX_BOOK_TEXT_CHARS {
            return Err("xlsx_too_large");
        }
        self.text_chars.set(total);
        Ok(())
    }

    /// Counts the cells a row grows by against the workbook budget, before it grows.
    fn grow(&self, cells: usize) -> R<()> {
        let total = self.cells.get().saturating_add(cells);
        if total > limits::MAX_BOOK_CELLS {
            return Err("xlsx_too_large");
        }
        self.cells.set(total);
        Ok(())
    }

    /// Counts a row that is kept against the workbook budget.
    fn keep_row(&self) -> R<()> {
        if self.rows.get() >= limits::MAX_ROWS {
            return Err("too_many_rows");
        }
        self.rows.set(self.rows.get() + 1);
        Ok(())
    }
}

fn sheet(
    xml: &[u8],
    cx: &SheetCtx<'_>,
    warnings: &mut Vec<(crate::report::MigrationNotice, String)>,
) -> R<RawSheet> {
    let mut out = RawSheet::default();
    let mut row: Option<RawRow> = None;
    let mut next_row = 1usize;
    // The current cell: column, type, style, value text, inline text.
    let mut cell: Option<(usize, String, usize)> = None;
    let mut value = String::new();
    let mut in_v = false;
    let mut in_is_t = false;
    let mut next_col = 0usize;
    let mut cut_cols = false;
    scan(xml, |ev| {
        match ev {
            Ev::Start(n, a) if n == "row" => {
                let num = attr(&a, "r")
                    // saturate: a row without its number follows the previous one (ECMA-376)
                    .and_then(|v| v.parse::<usize>().ok())
                    // saturate: a row without its number follows the previous one (ECMA-376)
                    .unwrap_or(next_row);
                let level = attr(&a, "outlineLevel")
                    // saturate: a row without an outline level is on the first (ECMA-376: 0)
                    .and_then(|v| v.parse::<usize>().ok())
                    // saturate: a row without an outline level is on the first (ECMA-376: 0)
                    .unwrap_or(0);
                if level > 0 {
                    out.has_levels = true;
                }
                next_row = num.checked_add(1).ok_or("xlsx_corrupt")?;
                next_col = 0;
                row = Some(RawRow {
                    num,
                    level,
                    cells: Vec::new(),
                });
            }
            Ev::End(n) if n == "row" => {
                // A row without cells says nothing: Excel writes one only for its height or style,
                // and leaves it out otherwise. The rows after it keep their numbers.
                if let Some(r) = row.take().filter(|r| !r.cells.is_empty()) {
                    cx.keep_row()?;
                    out.rows.push(r);
                }
            }
            Ev::Start(n, a) if n == "c" => {
                // saturate: a cell without its reference follows the previous one (ECMA-376)
                let col = attr(&a, "r").and_then(column_of).unwrap_or(next_col);
                next_col = col + 1;
                // saturate: a cell without its type is a number (ECMA-376: «n»)
                let t = attr(&a, "t").unwrap_or("n").to_string();
                // saturate: a cell without a style has the default one (ECMA-376: 0)
                let s = attr(&a, "s").and_then(|v| v.parse().ok()).unwrap_or(0);
                cell = Some((col, t, s));
                value.clear();
            }
            Ev::Start(n, _) if n == "v" => in_v = true,
            Ev::End(n) if n == "v" => in_v = false,
            Ev::Start(n, _) if n == "t" && cell.is_some() => in_is_t = true,
            Ev::End(n) if n == "t" => in_is_t = false,
            Ev::Text(t) if in_v || in_is_t => value.push_str(&t),
            Ev::End(n) if n == "c" => {
                if let (Some((col, t, s)), Some(r)) = (cell.take(), row.as_mut()) {
                    if col >= limits::MAX_COLS {
                        if !cut_cols {
                            cut_cols = true;
                            warnings.push((
                                crate::report::MigrationNotice::ColumnsCut,
                                format!("колонки після {} не читаються", limits::MAX_COLS),
                            ));
                        }
                        return Ok(());
                    }
                    let mut v = std::mem::take(&mut value);
                    if v.chars().count() > limits::MAX_CELL_CHARS {
                        warnings.push((
                            crate::report::MigrationNotice::CellCut,
                            format!(
                                "рядок {}: текст обрізано до {} символів",
                                r.num,
                                limits::MAX_CELL_CHARS
                            ),
                        ));
                        v = v.chars().take(limits::MAX_CELL_CHARS).collect();
                    }
                    let c = match t.as_str() {
                        _ if v.is_empty() => Cell::Empty,
                        "s" => match v
                            .trim()
                            .parse::<usize>()
                            // saturate: a shared string index that is not a number is an empty cell
                            .ok()
                            .and_then(|i| cx.strings.get(i))
                        {
                            Some(s) => {
                                cx.spend(s.chars().count())?;
                                Cell::Text(s.clone())
                            }
                            None => return Err("xlsx_corrupt"),
                        },
                        "inlineStr" | "str" | "e" => {
                            cx.spend(v.chars().count())?;
                            Cell::Text(v)
                        }
                        "b" => Cell::Bool(v.trim() == "1"),
                        _ => {
                            // saturate: a style outside the table is not a date
                            if cx.dates.get(s).copied().unwrap_or(false)
                                && let Some(d) = excel_date(&v, cx.date1904)
                            {
                                Cell::Date(d)
                            } else {
                                Cell::Number(v)
                            }
                        }
                    };
                    if r.cells.len() <= col {
                        cx.grow(col + 1 - r.cells.len())?;
                        r.cells.resize(col + 1, Cell::Empty);
                    }
                    r.cells[col] = c;
                }
            }
            Ev::Start(..) | Ev::End(_) | Ev::Text(_) => {}
        }
        Ok(())
    })?;
    Ok(out)
}

/// Reads all sheets of a workbook.
pub fn read(bytes: &[u8]) -> R<Workbook> {
    let mut pkg = Package::open(bytes)?;
    if !pkg.has("[Content_Types].xml") || !pkg.has("xl/workbook.xml") {
        return Err("xlsx_corrupt");
    }
    // The content types are only checked for a DTD.
    if let Some(ct) = pkg.part("[Content_Types].xml")? {
        scan(&ct, |_| Ok(()))?;
    }
    let workbook = pkg.part("xl/workbook.xml")?.ok_or("xlsx_corrupt")?;
    let mut date1904 = false;
    let mut sheets: Vec<(String, String)> = Vec::new();
    scan(&workbook, |ev| {
        match ev {
            Ev::Start(n, a) if n == "workbookPr" => {
                date1904 = matches!(attr(&a, "date1904"), Some("1" | "true"));
            }
            Ev::Start(n, a) if n == "sheet" => {
                if sheets.len() >= limits::MAX_SHEETS {
                    return Err("xlsx_too_large");
                }
                sheets.push((
                    // saturate: a missing sheet name or id stays blank
                    attr(&a, "name").unwrap_or_default().to_string(),
                    // saturate: a missing sheet name or id stays blank
                    attr(&a, "id").unwrap_or_default().to_string(),
                ));
            }
            Ev::Start(..) | Ev::End(_) | Ev::Text(_) => {}
        }
        Ok(())
    })?;
    let mut targets: HashMap<String, String> = HashMap::new();
    if let Some(rels) = pkg.part("xl/_rels/workbook.xml.rels")? {
        scan(&rels, |ev| {
            if let Ev::Start(n, a) = ev
                && n == "Relationship"
                && let (Some(id), Some(target)) = (attr(&a, "Id"), attr(&a, "Target"))
            {
                let path = match target.strip_prefix('/') {
                    Some(abs) => abs.to_string(),
                    None => format!("xl/{target}"),
                };
                targets.insert(id.to_string(), path);
            }
            Ok(())
        })?;
    }
    let strings = match pkg.part("xl/sharedStrings.xml")? {
        Some(x) => shared_strings(&x)?,
        None => Vec::new(),
    };
    let dates = match pkg.part("xl/styles.xml")? {
        Some(x) => date_styles(&x)?,
        None => Vec::new(),
    };
    let cx = SheetCtx {
        strings: &strings,
        text_chars: std::cell::Cell::new(0),
        cells: std::cell::Cell::new(0),
        rows: std::cell::Cell::new(0),
        dates: &dates,
        date1904,
    };
    let mut warnings = Vec::new();
    let mut out = Vec::new();
    let mut read_parts: HashSet<String> = HashSet::new();
    for (i, (title, rid)) in sheets.iter().enumerate() {
        let path = targets
            .get(rid)
            .cloned()
            .unwrap_or_else(|| format!("xl/worksheets/sheet{}.xml", i + 1));
        let Some(xml) = pkg.part(&path)? else {
            continue;
        };
        // Excel gives every sheet a part of its own: one read again for another sheet would make a
        // small file large in the memory.
        if !read_parts.insert(path) {
            return Err("xlsx_corrupt");
        }
        let mut s = sheet(&xml, &cx, &mut warnings)?;
        s.title = title.clone();
        out.push(s);
    }
    if out.is_empty() {
        return Err("xlsx_corrupt");
    }
    Ok(Workbook {
        format: "xlsx",
        encoding: None,
        sheets: out,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Cursor, Write};

    /// Security review: a huge serial is not a date and never panics.
    #[test]
    fn huge_date_serials_are_not_dates() {
        assert_eq!(excel_date("9999999999999", false), None);
        assert_eq!(excel_date("-9999999999999", true), None);
        assert_eq!(excel_date("2958466", false), None);
        assert_eq!(
            excel_date("2958465", false),
            NaiveDate::from_ymd_opt(9999, 12, 31)
        );
        assert_eq!(
            excel_date("45658", false),
            NaiveDate::from_ymd_opt(2025, 1, 1)
        );
    }

    /// Security review: a shared string is cut to the cell limit when parsed, and the resolved text
    /// of a workbook has a budget. Many tiny runs in one shared string stay linear.
    #[test]
    fn many_runs_in_a_shared_string_are_cheap() {
        let runs = "<r><t>я</t></r>".repeat(200_000);
        let xml = format!("<sst><si>{runs}</si></sst>");
        let started = std::time::Instant::now();
        let ss = shared_strings(xml.as_bytes()).unwrap();
        assert_eq!(ss[0].chars().count(), limits::MAX_CELL_CHARS);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    /// An element with a flood of attributes is rejected rather than compared name by name
    /// (RUSTSEC-2026-0194); a value keeps its whitespace as written.
    #[test]
    fn the_attributes_of_an_element_are_bounded() {
        let element = |n: usize| {
            let attrs: String = (0..n).map(|i| format!(" a{i}=\"&lt;\t{i}\"")).collect();
            format!("<x{attrs}/>")
        };
        let read = |n: usize| {
            let mut found = Vec::new();
            scan(element(n).as_bytes(), |ev| {
                if let Ev::Start(_, attrs) = ev {
                    found = attrs;
                }
                Ok(())
            })
            .map(|()| found)
        };
        let attrs = read(limits::MAX_ATTRIBUTES).unwrap();
        assert_eq!(attrs.len(), limits::MAX_ATTRIBUTES);
        assert_eq!(attrs[7], ("a7".to_string(), "<\t7".to_string()));
        assert_eq!(read(limits::MAX_ATTRIBUTES + 1), Err("xlsx_corrupt"));
        let started = std::time::Instant::now();
        assert_eq!(read(200_000), Err("xlsx_corrupt"));
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
    }

    #[test]
    fn shared_strings_and_resolved_text_are_bounded() {
        let long = "я".repeat(limits::MAX_CELL_CHARS + 10);
        let xml = format!("<sst><si><t>{long}</t></si><si><r><t>{long}</t></r></si></sst>");
        let ss = shared_strings(xml.as_bytes()).unwrap();
        assert!(
            ss.iter()
                .all(|s| s.chars().count() == limits::MAX_CELL_CHARS)
        );
        let cx = SheetCtx {
            strings: &ss,
            text_chars: std::cell::Cell::new(0),
            cells: std::cell::Cell::new(0),
            rows: std::cell::Cell::new(0),
            dates: &[],
            date1904: false,
        };
        assert!(cx.spend(limits::MAX_BOOK_TEXT_CHARS).is_ok());
        assert_eq!(cx.spend(1), Err("xlsx_too_large"));
    }

    fn book(sheet_xml: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
        book_of(
            r#"<sheet name="Аркуш" sheetId="1" r:id="rId1"/>"#,
            sheet_xml,
            extra,
        )
    }

    fn book_of(sheets: &str, sheet_xml: &str, extra: &[(&str, &[u8])]) -> Vec<u8> {
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default();
            let parts: Vec<(&str, Vec<u8>)> = vec![
                ("[Content_Types].xml", b"<Types/>".to_vec()),
                (
                    "xl/workbook.xml",
                    format!(r#"<workbook xmlns:r="r"><workbookPr/><sheets>{sheets}</sheets></workbook>"#).into_bytes(),
                ),
                (
                    "xl/_rels/workbook.xml.rels",
                    br#"<Relationships><Relationship Id="rId1" Target="worksheets/sheet1.xml"/></Relationships>"#.to_vec(),
                ),
                (
                    "xl/sharedStrings.xml",
                    "<sst><si><t>Найменування</t></si><si><r><t>ТОВ </t></r><r><t>«Альфа»</t></r><rPh><t>x</t></rPh></si></sst>".as_bytes().to_vec(),
                ),
                (
                    "xl/styles.xml",
                    "<styleSheet><numFmts><numFmt numFmtId=\"164\" formatCode=\"dd.mm.yyyy\"/><numFmt numFmtId=\"165\" formatCode=\"#,##0.00&quot;грн&quot;\"/></numFmts><cellXfs><xf numFmtId=\"0\"/><xf numFmtId=\"14\"/><xf numFmtId=\"164\"/><xf numFmtId=\"165\"/></cellXfs></styleSheet>".as_bytes().to_vec(),
                ),
                ("xl/worksheets/sheet1.xml", sheet_xml.as_bytes().to_vec()),
            ];
            for (name, data) in parts {
                z.start_file(name, o).unwrap();
                z.write_all(&data).unwrap();
            }
            for (name, data) in extra {
                z.start_file(*name, o).unwrap();
                z.write_all(data).unwrap();
            }
            z.finish().unwrap();
        }
        buf
    }

    /// The cells of a workbook have a budget, the empty ones before a filled one included.
    #[test]
    fn the_cells_of_a_workbook_are_bounded() {
        let rows = 20_000;
        let xml = format!(
            "<worksheet><sheetData>{}</sheetData></worksheet>",
            r#"<row><c r="IV1"/></row>"#.repeat(rows)
        );
        let fits = limits::MAX_BOOK_CELLS / (rows * limits::MAX_COLS);
        let read_sheets = |n: usize| read(&book_of_parts(&vec![xml.as_str(); n]));
        assert_eq!(read_sheets(fits).unwrap().sheets.len(), fits);
        assert_eq!(read_sheets(fits + 1).unwrap_err(), "xlsx_too_large");
        let one = r#"<sheet name="А" sheetId="1" r:id="rId1"/>"#;
        assert_eq!(
            read(&book_of(
                &one.repeat(limits::MAX_SHEETS + 1),
                "<worksheet/>",
                &[]
            ))
            .unwrap_err(),
            "xlsx_too_large"
        );
    }

    #[test]
    fn an_element_of_too_many_attributes_and_a_row_past_the_last_are_refused() {
        let attrs: String = (0..200_000).map(|i| format!(" a{i}=\"\"")).collect();
        assert_eq!(
            read(&book(&format!("<worksheet{attrs}/>"), &[])).unwrap_err(),
            "xlsx_corrupt"
        );
        let last = format!(
            r#"<worksheet><sheetData><row r="{}"/></sheetData></worksheet>"#,
            usize::MAX
        );
        assert_eq!(read(&book(&last, &[])).unwrap_err(), "xlsx_corrupt");
    }

    #[test]
    fn cells_of_all_types() {
        let xml = r#"<worksheet><sheetData>
            <row r="1"><c r="A1" t="s"><v>0</v></c><c r="C1" t="s"><v>1</v></c></row>
            <row r="2" outlineLevel="2"><c r="A2" s="1"><v>45901</v></c><c r="B2" s="2"><v>45901</v></c>
              <c r="C2" s="3"><v>1500.5</v></c><c r="D2" t="inlineStr"><is><t>=SUM(A1)</t></is></c>
              <c r="E2" t="str"><f>A1&amp;"x"</f><v>кеш &lt;1&gt;</v></c><c r="F2" t="b"><v>1</v></c><c r="G2"><v></v></c></row>
            </sheetData></worksheet>"#;
        let wb = read(&book(xml, &[])).unwrap();
        let s = &wb.sheets[0];
        assert_eq!(s.title, "Аркуш");
        assert!(s.has_levels);
        assert_eq!(s.rows[0].cells[0], Cell::Text("Найменування".into()));
        assert_eq!(s.rows[0].cells[1], Cell::Empty);
        assert_eq!(s.rows[0].cells[2], Cell::Text("ТОВ «Альфа»".into()));
        let r = &s.rows[1];
        assert_eq!(r.level, 2);
        let d = NaiveDate::from_ymd_opt(2025, 9, 1).unwrap();
        assert_eq!(r.cells[0], Cell::Date(d));
        assert_eq!(r.cells[1], Cell::Date(d));
        // A currency format with «грн» in quotes is not a date.
        assert_eq!(r.cells[2], Cell::Number("1500.5".into()));
        // Formulas are never evaluated: an inline string stays text, and a formula gives its cached
        // value.
        assert_eq!(r.cells[3], Cell::Text("=SUM(A1)".into()));
        assert_eq!(r.cells[4], Cell::Text("кеш <1>".into()));
        assert_eq!(r.cells[5], Cell::Bool(true));
        assert_eq!(r.cells[6], Cell::Empty);
    }

    #[test]
    fn excel_dates() {
        let d = |y, m, dd| NaiveDate::from_ymd_opt(y, m, dd);
        assert_eq!(excel_date("1", false), d(1900, 1, 1));
        assert_eq!(excel_date("59", false), d(1900, 2, 28));
        assert_eq!(excel_date("60", false), None);
        assert_eq!(excel_date("61", false), d(1900, 3, 1));
        assert_eq!(excel_date("45901", false), d(2025, 9, 1));
        assert_eq!(excel_date("45901.75", false), d(2025, 9, 1));
        assert_eq!(excel_date("0", true), d(1904, 1, 1));
        assert_eq!(excel_date("44439", true), d(2025, 9, 1));
    }

    #[test]
    fn dtd_is_refused() {
        let xml = r#"<?xml version="1.0"?><!DOCTYPE worksheet [<!ENTITY a "aaaa"><!ENTITY b "&a;&a;">]><worksheet><sheetData><row r="1"><c t="inlineStr"><is><t>&b;</t></is></c></row></sheetData></worksheet>"#;
        assert_eq!(read(&book(xml, &[])).unwrap_err(), "dtd_forbidden");
    }

    #[test]
    fn unknown_entities_and_depth() {
        let xml = r#"<worksheet><sheetData><row r="1"><c t="inlineStr"><is><t>&ext;</t></is></c></row></sheetData></worksheet>"#;
        assert_eq!(read(&book(xml, &[])).unwrap_err(), "xlsx_corrupt");
        let deep = format!("{}{}", "<a>".repeat(65), "</a>".repeat(65));
        assert_eq!(read(&book(&deep, &[])).unwrap_err(), "xlsx_corrupt");
    }

    #[test]
    fn zip_bomb_is_refused_before_it_is_unpacked() {
        // 101 MB of spaces compress to about 100 KB: the part is refused at 100 MB read
        let mut buf = Vec::new();
        {
            let mut z = zip::ZipWriter::new(Cursor::new(&mut buf));
            let o = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            z.start_file("[Content_Types].xml", o).unwrap();
            z.write_all(b"<Types/>").unwrap();
            z.start_file("xl/workbook.xml", o).unwrap();
            let chunk = vec![b' '; 1024 * 1024];
            for _ in 0..101 {
                z.write_all(&chunk).unwrap();
            }
            z.finish().unwrap();
        }
        assert!(buf.len() < 10 * 1024 * 1024);
        assert_eq!(read(&buf).unwrap_err(), "zip_limits");
    }

    #[test]
    fn ratio_over_200_is_refused() {
        // 2 MB of spaces: ratio ≫ 200 : 1, but under the 100 MB part limit
        let spaces = vec![b' '; 2 * 1024 * 1024];
        let mut xml = b"<worksheet>".to_vec();
        xml.extend(&spaces);
        xml.extend(b"</worksheet>");
        let xml = String::from_utf8(xml).unwrap();
        assert_eq!(read(&book(&xml, &[])).unwrap_err(), "zip_limits");
    }

    #[test]
    fn too_many_parts_and_relative_paths() {
        let names: Vec<String> = (0..1001).map(|i| format!("x/{i}.xml")).collect();
        let extra: Vec<(&str, &[u8])> = names.iter().map(|n| (n.as_str(), &b"<a/>"[..])).collect();
        let xml = "<worksheet><sheetData/></worksheet>";
        assert_eq!(read(&book(xml, &extra)).unwrap_err(), "zip_limits");
        let bytes = book(xml, &[("../x.xml", b"<a/>")]);
        let mut pkg = Package::open(&bytes).unwrap();
        assert_eq!(pkg.part("../x.xml").unwrap(), None);
    }

    #[test]
    fn broken_container() {
        assert_eq!(read(b"PK\x03\x04garbage").unwrap_err(), "xlsx_corrupt");
    }

    #[test]
    fn columns() {
        assert_eq!(column_of("A1"), Some(0));
        assert_eq!(column_of("Z9"), Some(25));
        assert_eq!(column_of("AA10"), Some(26));
        assert_eq!(column_of("12"), None);
    }

    /// A workbook of `parts` as its sheets, one after another, stored without compression.
    fn book_of_parts(parts: &[&str]) -> Vec<u8> {
        let sheets: String = (1..=parts.len())
            .map(|i| format!(r#"<sheet name="А{i}" sheetId="{i}"/>"#))
            .collect();
        let mut z = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let o = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Stored);
        let workbook = format!("<workbook><sheets>{sheets}</sheets></workbook>");
        let mut put = |name: &str, data: &str| {
            z.start_file(name, o).unwrap();
            z.write_all(data.as_bytes()).unwrap();
        };
        put("[Content_Types].xml", "<Types/>");
        put("xl/workbook.xml", &workbook);
        for (i, part) in parts.iter().enumerate() {
            put(&format!("xl/worksheets/sheet{}.xml", i + 1), part);
        }
        z.finish().unwrap().into_inner()
    }

    fn sheet_of(rows: &str) -> String {
        format!("<worksheet><sheetData>{rows}</sheetData></worksheet>")
    }

    /// The rows of all the sheets share one budget.
    #[test]
    fn the_rows_of_a_workbook_are_bounded() {
        let half = sheet_of(&"<row><c><v>1</v></c></row>".repeat(limits::MAX_ROWS / 2));
        let one = sheet_of("<row><c><v>1</v></c></row>");
        let fits = read(&book_of_parts(&[&half, &half])).unwrap();
        assert_eq!(fits.sheets[1].rows.len(), limits::MAX_ROWS / 2);
        assert_eq!(
            read(&book_of_parts(&[&half, &half, &one])).unwrap_err(),
            "too_many_rows"
        );
    }

    /// A row without cells is not kept, however many there are; the numbers and the outline of the
    /// rows around it stay as in the file.
    #[test]
    fn rows_without_cells_are_not_kept() {
        let xml = sheet_of(
            r#"<row/><row r="3" outlineLevel="1"/><row><c><v>1</v></c></row><row r="9"/><row outlineLevel="2"><c><v>2</v></c></row>"#,
        );
        let wb = read(&book_of_parts(&[&xml])).unwrap();
        let rows: Vec<_> = wb.sheets[0].rows.iter().map(|r| (r.num, r.level)).collect();
        assert_eq!(rows, [(4, 0), (10, 2)]);
        assert!(wb.sheets[0].has_levels);
        let grouped = sheet_of(r#"<row outlineLevel="1"/><row><c><v>1</v></c></row>"#);
        assert!(read(&book_of_parts(&[&grouped])).unwrap().sheets[0].has_levels);

        engine::testing::in_own_process(module_path!(), "rows_without_cells_are_not_kept", || {
            let empty = sheet_of(&"<row/>".repeat(limits::MAX_ROWS));
            let bytes = book_of_parts(&vec![empty.as_str(); 20]);
            let (wb, peak) = engine::testing::peak_memory_of(|| read(&bytes).unwrap());
            eprintln!("file {} KiB, peak {peak:?}", bytes.len() / 1024);
            assert!(wb.sheets.iter().all(|s| s.rows.is_empty()));
            assert!(peak.is_none_or(|p| p < 50 * 1024 * 1024), "{peak:?}");
        });
    }

    #[test]
    fn a_part_of_two_sheets_is_refused() {
        let xml = sheet_of("<row><c><v>1</v></c></row>");
        let one = r#"<sheet name="А" sheetId="1" r:id="rId1"/>"#;
        assert_eq!(read(&book_of(one, &xml, &[])).unwrap().sheets.len(), 1);
        assert_eq!(
            read(&book_of(&one.repeat(2), &xml, &[])).unwrap_err(),
            "xlsx_corrupt"
        );
    }
}
