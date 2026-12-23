//! Test helpers for print forms, in pure Rust (no poppler): the text and page count of a PDF, and
//! rendering of the documents and reports of an `engine::testing::TestApp`. The rendering needs
//! this crate's `test-stubs` feature, which only `[dev-dependencies]` enable, because the engine
//! harness is not in the release build.
//!
//! ```no_run
//! use print::testing::{render_document, assert_text};
//! # fn demo(t: &engine::testing::TestApp, id: kernel::Id) {
//! let f = render_document(t, id, Some("sales_waybill"));
//! assert!(f.pdf.starts_with(b"%PDF"));
//! assert_eq!(f.pages, 1);
//! assert_text(&f.text, &["Видаткова накладна № РН-000001", "Разом без ПДВ"]);
//! # }
//! ```
//!
//! If the environment variable `PRINT_DUMP_DIR` is set, these helpers also write every PDF they
//! render there (`<file name>.pdf`), for inspection with `pdftoppm -r 80 -png <file> <prefix>`.

#![expect(
    clippy::expect_used,
    clippy::panic,
    reason = "helpers of the tests: bytes that are not a PDF, a failed render or an unwritable dump directory fail the test that called them"
)]

use std::collections::BTreeMap;

use engine::PrintSource;
#[cfg(any(test, feature = "test-stubs"))]
use engine::ReadCtx;
#[cfg(any(test, feature = "test-stubs"))]
use engine::testing::TestApp;
use kernel::Decimal;
#[cfg(any(test, feature = "test-stubs"))]
use kernel::Id;
use lopdf::content::Content;
use lopdf::{Dictionary, Document, Encoding, Object};
use serde_json::Value;

/// Number of pages of a PDF.
pub fn page_count(pdf: &[u8]) -> usize {
    Document::load_mem(pdf)
        .expect("the bytes must be a valid PDF")
        .get_pages()
        .len()
}

/// Text of each page. Every positioned text run starts a new line; the text of a run keeps its
/// spaces, so phrases of one line of the form stay intact.
pub fn page_texts(pdf: &[u8]) -> Vec<String> {
    let doc = Document::load_mem(pdf).expect("the bytes must be a valid PDF");
    doc.get_pages()
        .values()
        .map(|&page| {
            let mut out = String::new();
            let content = doc.get_page_content(page);
            // saturate: a page without a resources dictionary has no fonts, so its text stays undecoded and the test that compares it fails
            let (resources, inherited) = doc.get_page_resources(page).unwrap_or((None, Vec::new()));
            let mut dicts: Vec<&Dictionary> = resources.into_iter().collect();
            for id in inherited {
                if let Ok(d) = doc.get_dictionary(id) {
                    dicts.push(d);
                }
            }
            for res in dicts {
                collect_text(&doc, &content, res, &mut out, 0);
            }
            out
        })
        .collect()
}

/// The `Title` of the document information dictionary of a PDF (the tab title of a browser's
/// viewer); `None` when the PDF has none.
pub fn pdf_title(pdf: &[u8]) -> Option<String> {
    let doc = Document::load_mem(pdf).expect("the bytes must be a valid PDF");
    let info = doc.trailer.get(b"Info").ok()?;
    let info = resolve(&doc, info)?.as_dict().ok()?;
    let title = resolve(&doc, info.get(b"Title").ok()?)?;
    // saturate: a PDF whose title is not a readable text string has no title
    lopdf::decode_text_string(title).ok()
}

/// Text of all pages separated by a form feed line.
pub fn pdf_text(pdf: &[u8]) -> String {
    page_texts(pdf).join("\n\u{c}\n")
}

fn resolve<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Object> {
    match obj {
        // saturate: a reference to an object that is not in the file resolves to nothing
        Object::Reference(id) => doc.get_object(*id).ok(),
        other @ (Object::Null
        | Object::Boolean(_)
        | Object::Integer(_)
        | Object::Real(_)
        | Object::Name(_)
        | Object::String(..)
        | Object::Array(_)
        | Object::Dictionary(_)
        | Object::Stream(_)) => Some(other),
    }
}

fn font_encodings<'a>(
    doc: &'a Document,
    resources: &'a Dictionary,
) -> BTreeMap<Vec<u8>, Encoding<'a>> {
    let mut out = BTreeMap::new();
    let Some(fonts) = resources
        .get(b"Font")
        // saturate: a resources dictionary without /Font has no fonts to decode text with
        .ok()
        .and_then(|f| resolve(doc, f))
        // saturate: a /Font entry that is not a dictionary has no fonts to decode text with
        .and_then(|f| f.as_dict().ok())
    else {
        return out;
    };
    for (name, font) in fonts.iter() {
        // saturate: a font that is not a dictionary is skipped, and its text then stays undecoded
        if let Some(dict) = resolve(doc, font).and_then(|f| f.as_dict().ok())
            && let Ok(enc) = dict.get_font_encoding(doc)
        {
            out.insert(name.clone(), enc);
        }
    }
    out
}

/// The content stream operators the text readers follow (ISO 32000-1: §8.4.4 graphics state,
/// §9.3–9.4 text); the others draw nothing that the readers read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Op {
    /// `q` — save the graphics state.
    Save,
    /// `Q`: restore the graphics state.
    Restore,
    /// `cm` — concatenate a matrix to the current transformation.
    Concat,
    /// `BT` — begin a text object.
    BeginText,
    /// `ET`: end the text object.
    EndText,
    /// `Td` — move to the next line by an offset.
    Move,
    /// `TD`: like `Td`, also setting the leading.
    MoveLeading,
    /// `Tm` — set the text matrix.
    TextMatrix,
    /// `T*` — move to the next line.
    NextLine,
    /// `Tf` — select a font.
    Font,
    /// `Tj` — show a string.
    Show,
    /// `TJ` — show strings with offsets.
    ShowArray,
    /// `'` — move to the next line and show a string.
    NextShow,
    /// `"`: like `'`, also setting the spacing.
    NextShowSpaced,
    /// `Do` — draw an XObject.
    Draw,
}

impl Op {
    /// Parses an operator name; `None` for an operator the readers do not follow.
    fn parse(name: &str) -> Option<Op> {
        Some(match name {
            "q" => Op::Save,
            "Q" => Op::Restore,
            "cm" => Op::Concat,
            "BT" => Op::BeginText,
            "ET" => Op::EndText,
            "Td" => Op::Move,
            "TD" => Op::MoveLeading,
            "Tm" => Op::TextMatrix,
            "T*" => Op::NextLine,
            "Tf" => Op::Font,
            "Tj" => Op::Show,
            "TJ" => Op::ShowArray,
            "'" => Op::NextShow,
            "\"" => Op::NextShowSpaced,
            "Do" => Op::Draw,
            _ => return None,
        })
    }
}

fn collect_text(
    doc: &Document,
    content: &[u8],
    resources: &Dictionary,
    out: &mut String,
    depth: u32,
) {
    let Ok(content) = Content::decode(content) else {
        return;
    };
    let encodings = font_encodings(doc, resources);
    let xobjects = resources
        .get(b"XObject")
        // saturate: resources without /XObject have no nested forms
        .ok()
        .and_then(|x| resolve(doc, x))
        // saturate: an /XObject entry that is not a dictionary has no nested forms
        .and_then(|x| x.as_dict().ok());
    let mut current: Option<&Encoding> = None;
    let newline = |out: &mut String| {
        if !out.is_empty() && !out.ends_with('\n') {
            out.push('\n');
        }
    };
    for op in &content.operations {
        match Op::parse(op.operator.as_str()) {
            Some(Op::Font) => {
                current = op
                    .operands
                    .first()
                    // saturate: a Tf operator whose first operand is not a name selects no font
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| encodings.get(n));
            }
            Some(
                Op::BeginText
                | Op::EndText
                | Op::Move
                | Op::MoveLeading
                | Op::TextMatrix
                | Op::NextLine,
            ) => newline(out),
            Some(kind @ (Op::Show | Op::NextShow | Op::NextShowSpaced | Op::ShowArray)) => {
                if matches!(kind, Op::NextShow | Op::NextShowSpaced) {
                    newline(out);
                }
                let Some(enc) = current else { continue };
                for operand in &op.operands {
                    push_strings(operand, enc, out);
                }
            }
            Some(Op::Draw) if depth < 8 => {
                // saturate: a Do operator whose first operand is not a name draws no form
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                    continue;
                };
                let Some(stream) = xobjects
                    // saturate: a name that is not in /XObject draws no form
                    .and_then(|x| x.get(name).ok())
                    .and_then(|o| resolve(doc, o))
                    // saturate: an XObject that is not a stream draws no form
                    .and_then(|o| o.as_stream().ok())
                else {
                    continue;
                };
                // saturate: an XObject without a readable /Subtype is not a form and is skipped
                if stream.dict.get(b"Subtype").and_then(|s| s.as_name()).ok() != Some(b"Form") {
                    continue;
                }
                let inner = stream
                    .decompressed_content()
                    .unwrap_or_else(|_| stream.content.clone());
                let inner_res = stream
                    .dict
                    .get(b"Resources")
                    // saturate: a form without /Resources is read as having no resources
                    .ok()
                    .and_then(|r| resolve(doc, r))
                    // saturate: a form whose /Resources is not a dictionary is read as having no
                    // resources
                    .and_then(|r| r.as_dict().ok())
                    // saturate: a form without its own resources uses those of the page that draws
                    // it
                    .unwrap_or(resources);
                newline(out);
                collect_text(doc, &inner, inner_res, out, depth + 1);
            }
            // The graphics state and a form too deep move no text.
            Some(Op::Save | Op::Restore | Op::Concat | Op::Draw) | None => {}
        }
    }
}

fn push_strings(operand: &Object, enc: &Encoding, out: &mut String) {
    match operand {
        Object::String(bytes, _) => {
            if let Ok(s) = Document::decode_text(enc, bytes) {
                out.push_str(&s);
            }
        }
        Object::Array(items) => {
            for item in items {
                push_strings(item, enc, out);
            }
        }
        // No text in the other operands.
        Object::Null
        | Object::Boolean(_)
        | Object::Integer(_)
        | Object::Real(_)
        | Object::Name(_)
        | Object::Dictionary(_)
        | Object::Stream(_)
        | Object::Reference(_) => {}
    }
}

/// A text run on a PDF page, with the position of its start in points (to 0.01 pt): `x` from the
/// left edge of the page, `y` (the baseline) from its top edge. `size` is the size of the letters,
/// zero for text rotated from the horizontal (a watermark, the caption of a cut line). Decimals,
/// not floats, because the crate forbids float arithmetic.
#[derive(Debug, Clone, PartialEq)]
pub struct TextRun {
    pub text: String,
    pub x: Decimal,
    pub y: Decimal,
    pub size: Decimal,
}

/// Affine matrix `[a b c d e f]` of PDF.
type Matrix = [Decimal; 6];

const IDENTITY: Matrix = [
    Decimal::ONE,
    Decimal::ZERO,
    Decimal::ZERO,
    Decimal::ONE,
    Decimal::ZERO,
    Decimal::ZERO,
];

/// A number operand of PDF.
fn number(o: &Object) -> Option<Decimal> {
    match o {
        Object::Integer(i) => Some(Decimal::from(*i)),
        // saturate: a real number that does not fit a decimal (infinity, NaN) is not a number, so the operator reading it is skipped
        Object::Real(r) => Decimal::try_from(*r).ok(),
        Object::Null
        | Object::Boolean(_)
        | Object::Name(_)
        | Object::String(..)
        | Object::Array(_)
        | Object::Dictionary(_)
        | Object::Stream(_)
        | Object::Reference(_) => None,
    }
}

/// `m1 × m2` (PDF row-vector convention: `cm` makes `CTM' = M × CTM`).
fn mul(m1: &Matrix, m2: &Matrix) -> Matrix {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn matrix_of(operands: &[Object]) -> Option<Matrix> {
    let v: Vec<Decimal> = operands.iter().filter_map(number).collect();
    (v.len() == 6).then(|| [v[0], v[1], v[2], v[3], v[4], v[5]])
}

/// Text runs of each page with their positions, to check the layout of a form: lines of
/// signatures on one level, a cell on the baseline of its row.
pub fn text_runs(pdf: &[u8]) -> Vec<Vec<TextRun>> {
    let doc = Document::load_mem(pdf).expect("the bytes must be a valid PDF");
    doc.get_pages()
        .values()
        .map(|&page| {
            let height = doc
                .get_dictionary(page)
                // saturate: an object of a page that is not a dictionary has no MediaBox
                .ok()
                // saturate: a page dictionary without /MediaBox has no page size
                .and_then(|d| d.get(b"MediaBox").ok())
                .and_then(|b| resolve(&doc, b))
                // saturate: a /MediaBox that is not an array has no page size
                .and_then(|b| b.as_array().ok())
                .and_then(|b| b.get(3))
                .and_then(number)
                // saturate: a page without a readable MediaBox is as high as A4 (842 pt)
                .unwrap_or(Decimal::from(842));
            let content = doc.get_page_content(page);
            // saturate: a page without a resources dictionary has no fonts, so its text stays undecoded and the test that compares it fails
            let (resources, inherited) = doc.get_page_resources(page).unwrap_or((None, Vec::new()));
            let mut dicts: Vec<&Dictionary> = resources.into_iter().collect();
            for id in inherited {
                if let Ok(d) = doc.get_dictionary(id) {
                    dicts.push(d);
                }
            }
            let mut out = Vec::new();
            for res in dicts {
                collect_runs(&doc, &content, res, IDENTITY, &mut out, 0);
            }
            for r in &mut out {
                r.y = (height - r.y).round_dp_with_strategy(2, kernel::ROUNDING);
                r.x = r.x.round_dp_with_strategy(2, kernel::ROUNDING);
                r.size = r.size.round_dp_with_strategy(2, kernel::ROUNDING);
            }
            out
        })
        .collect()
}

fn collect_runs(
    doc: &Document,
    content: &[u8],
    resources: &Dictionary,
    ctm: Matrix,
    out: &mut Vec<TextRun>,
    depth: u32,
) {
    let Ok(content) = Content::decode(content) else {
        return;
    };
    let encodings = font_encodings(doc, resources);
    let xobjects = resources
        .get(b"XObject")
        // saturate: resources without /XObject have no nested forms
        .ok()
        .and_then(|x| resolve(doc, x))
        // saturate: an /XObject entry that is not a dictionary has no nested forms
        .and_then(|x| x.as_dict().ok());
    let mut stack = Vec::new();
    let mut ctm = ctm;
    let (mut tm, mut tlm) = (IDENTITY, IDENTITY);
    let mut current: Option<&Encoding> = None;
    let mut font_size = Decimal::ZERO;
    for op in &content.operations {
        match Op::parse(op.operator.as_str()) {
            Some(Op::Save) => stack.push(ctm),
            // saturate: a Q operator without a saved matrix keeps the current matrix
            Some(Op::Restore) => ctm = stack.pop().unwrap_or(ctm),
            Some(Op::Concat) => {
                if let Some(m) = matrix_of(&op.operands) {
                    ctm = mul(&m, &ctm);
                }
            }
            Some(Op::BeginText) => (tm, tlm) = (IDENTITY, IDENTITY),
            Some(Op::TextMatrix) => {
                if let Some(m) = matrix_of(&op.operands) {
                    (tm, tlm) = (m, m);
                }
            }
            Some(Op::Move | Op::MoveLeading) => {
                let v: Vec<Decimal> = op.operands.iter().filter_map(number).collect();
                if v.len() == 2 {
                    let shift = [
                        Decimal::ONE,
                        Decimal::ZERO,
                        Decimal::ZERO,
                        Decimal::ONE,
                        v[0],
                        v[1],
                    ];
                    tlm = mul(&shift, &tlm);
                    tm = tlm;
                }
            }
            Some(Op::Font) => {
                current = op
                    .operands
                    .first()
                    // saturate: a Tf operator whose first operand is not a name selects no font
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| encodings.get(n));
                // saturate: a Tf operator without a size keeps the size of the font before it
                font_size = op.operands.get(1).and_then(number).unwrap_or(font_size);
            }
            Some(Op::Show | Op::ShowArray) => {
                let Some(enc) = current else { continue };
                let mut text = String::new();
                for operand in &op.operands {
                    push_strings(operand, enc, &mut text);
                }
                let at = mul(&tm, &ctm);
                let turned = !at[1].is_zero() || !at[2].is_zero();
                out.push(TextRun {
                    text,
                    x: at[4],
                    y: at[5],
                    size: if turned {
                        Decimal::ZERO
                    } else {
                        (font_size * at[3]).abs()
                    },
                });
            }
            Some(Op::Draw) if depth < 8 => {
                // saturate: a Do operator whose first operand is not a name draws no form
                let Some(name) = op.operands.first().and_then(|o| o.as_name().ok()) else {
                    continue;
                };
                let Some(stream) = xobjects
                    // saturate: a name that is not in /XObject draws no form
                    .and_then(|x| x.get(name).ok())
                    .and_then(|o| resolve(doc, o))
                    // saturate: an XObject that is not a stream draws no form
                    .and_then(|o| o.as_stream().ok())
                else {
                    continue;
                };
                // saturate: an XObject without a readable /Subtype is not a form and is skipped
                if stream.dict.get(b"Subtype").and_then(|s| s.as_name()).ok() != Some(b"Form") {
                    continue;
                }
                let inner = stream
                    .decompressed_content()
                    .unwrap_or_else(|_| stream.content.clone());
                let inner_res = stream
                    .dict
                    .get(b"Resources")
                    // saturate: a form without /Resources is read as having no resources
                    .ok()
                    .and_then(|r| resolve(doc, r))
                    // saturate: a form whose /Resources is not a dictionary is read as having no
                    // resources
                    .and_then(|r| r.as_dict().ok())
                    // saturate: a form without its own resources uses those of the page that draws
                    // it
                    .unwrap_or(resources);
                let form_matrix = stream
                    .dict
                    .get(b"Matrix")
                    // saturate: a form without /Matrix is read as having no matrix
                    .ok()
                    .and_then(|m| resolve(doc, m))
                    // saturate: a form whose /Matrix is not an array is read as having no matrix
                    .and_then(|m| m.as_array().ok())
                    .and_then(|m| matrix_of(m))
                    // saturate: a form without a valid matrix is not transformed (the identity matrix)
                    .unwrap_or(IDENTITY);
                collect_runs(
                    doc,
                    &inner,
                    inner_res,
                    mul(&form_matrix, &ctm),
                    out,
                    depth + 1,
                );
            }
            // Runs are placed by the matrices, so the end of a text object, a line break without an
            // offset and the strings of `'` and `"` move nothing here (the run readers take only
            // `Tj` and `TJ`); a form nested too deep is skipped.
            Some(Op::EndText | Op::NextLine | Op::NextShow | Op::NextShowSpaced | Op::Draw)
            | None => {}
        }
    }
}

/// The first run of a page whose (normalized) text equals `text`.
#[track_caller]
pub fn run_of<'a>(runs: &'a [TextRun], text: &str) -> &'a TextRun {
    runs.iter()
        .find(|r| normalize(&r.text) == normalize(text))
        .unwrap_or_else(|| {
            panic!(
                "no text run «{text}» among {:?}",
                runs.iter().map(|r| &r.text).collect::<Vec<_>>()
            )
        })
}

/// The last whitespace-separated token of a text.
fn last_token(s: &str) -> &str {
    // saturate: a text without words has an empty last word
    s.split_whitespace().last().unwrap_or("")
}

fn all_digits(t: &str) -> bool {
    !t.is_empty() && t.chars().all(|c| c.is_ascii_digit())
}

/// «600,00» (with any punctuation after it): a group of 3 digits and decimals.
fn decimal_group(t: &str) -> bool {
    t.split_once(',').is_some_and(|(i, f)| {
        i.len() == 3 && all_digits(i) && f.starts_with(|c: char| c.is_ascii_digit())
    })
}

/// Whether line `b` continues what line `a` ends with: a number («40» / «600,00», «2 614» /
/// «900,00», «1» / «234 567,89»), a date («2024» / «р.») or an amount with its currency («766,67» /
/// «грн»).
fn number_continues(a: &str, b: &str) -> bool {
    let end = last_token(a);
    let mut next = b.split_whitespace();
    let Some(first) = next.next() else {
        return false;
    };
    let numeric_end = end
        .split_once(',')
        // saturate: a token without a comma is numeric when it is all digits, with no fraction to check
        .map_or(all_digits(end), |(i, f)| all_digits(i) && all_digits(f));
    if numeric_end && first.starts_with("грн") {
        return true;
    }
    if end.len() == 4 && all_digits(end) && first.starts_with("р.") {
        return true;
    }
    if !(1..=3).contains(&end.len()) || !all_digits(end) {
        return false;
    }
    // Whole groups up to the decimal one.
    let mut t = first;
    loop {
        if decimal_group(t) {
            return true;
        }
        if !(t.len() == 3 && all_digits(t)) {
            return false;
        }
        match next.next() {
            Some(n) => t = n,
            None => return false,
        }
    }
}

/// Texts written over one another in a PDF (such as the caption «прізвище, ім'я, по батькові» over
/// the department line in П-1): the capitals of a run reach the descenders of a run on the line
/// above. Each finding is «page N: "…" / "…"»; empty for a good form.
///
/// The heights are those of Liberation Sans, the font of the forms: a capital is 0.69 of the size,
/// a descender 0.21. An overlap of half a descender is let through: the tightest text of the forms
/// (the notes of a tax invoice, the headings of a timesheet: 0.94 of the size from line to line,
/// rows 1.5 pt apart) reads well, whereas the capitals of the defect in П-1 stood on the baseline
/// of the caption above them. The width of a run is taken as 0.4 of the size per letter, less than
/// any text has, so neighbours on one line are never taken for an overlap. The note marks (up to
/// 3.5 pt) are raised into the line above on purpose.
pub fn overlapping_texts(pdf: &[u8]) -> Vec<String> {
    let capital = Decimal::new(69, 2);
    let descender = Decimal::new(10, 2);
    let end = |r: &TextRun| {
        r.x + Decimal::from(r.text.trim_end().chars().count()) * r.size * Decimal::new(4, 1)
    };
    let mut out = Vec::new();
    for (p, runs) in text_runs(pdf).iter().enumerate() {
        let mut runs: Vec<&TextRun> = runs
            .iter()
            .filter(|r| !r.text.trim().is_empty() && r.size > Decimal::new(35, 1))
            .collect();
        runs.sort_by_key(|r| r.y);
        for (i, upper) in runs.iter().enumerate() {
            for lower in &runs[i + 1..] {
                let step = lower.y - upper.y;
                if step > upper.size + lower.size {
                    break;
                }
                let apart = lower.size * capital + upper.size * descender;
                let beside = end(upper) <= lower.x || end(lower) <= upper.x;
                if step >= Decimal::ONE && step < apart && !beside {
                    out.push(format!(
                        "page {}: {:?} / {:?}",
                        p + 1,
                        normalize(&upper.text),
                        normalize(&lower.text)
                    ));
                }
            }
        }
    }
    out
}

/// Finds formatted numbers and dates broken across lines in a PDF: a run ending with a group of
/// digits followed, on a lower line, by a run starting with the rest of the number («40» / «600,00
/// грн», «2 614» / «900,00», «2024» / «р.», «766,67» / «грн»). Each finding reads «page N: "…" /
/// "…"»; a good form yields none. Cells of one table row are on one line, so they are never taken
/// for a broken number.
pub fn broken_numbers(pdf: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    for (p, runs) in text_runs(pdf).iter().enumerate() {
        let runs: Vec<&TextRun> = runs.iter().filter(|r| !r.text.trim().is_empty()).collect();
        for pair in runs.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if b.y > a.y + Decimal::ONE && number_continues(&a.text, &b.text) {
                out.push(format!(
                    "page {}: {:?} / {:?}",
                    p + 1,
                    normalize(&a.text),
                    normalize(&b.text)
                ));
            }
        }
    }
    out
}

/// Asserts that no formatted number or date of the PDF is broken across lines
/// ([`broken_numbers`]).
#[track_caller]
pub fn assert_numbers_whole(pdf: &[u8]) {
    let broken = broken_numbers(pdf);
    assert!(
        broken.is_empty(),
        "numbers broken across lines: {broken:#?}"
    );
}

/// Collapses runs of whitespace (spaces, line breaks, non-breaking spaces) into single spaces.
pub fn normalize(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Asserts that the text (normalized: whitespace collapsed) contains every needle; the panic
/// message lists the missing ones and the extracted text.
#[track_caller]
pub fn assert_text(text: &str, needles: &[&str]) {
    let hay = normalize(text);
    let missing: Vec<&&str> = needles
        .iter()
        .filter(|n| !hay.contains(&normalize(n)))
        .collect();
    assert!(
        missing.is_empty(),
        "PDF text lacks {missing:?}\n--- text ---\n{text}"
    );
}

/// Number of (non-overlapping) occurrences of `needle` in the normalized text.
pub fn count(text: &str, needle: &str) -> usize {
    normalize(text).matches(&normalize(needle)).count()
}

/// A rendered form with everything tests look at.
#[derive(Debug, Clone)]
pub struct RenderedForm {
    pub source: PrintSource,
    pub pdf: Vec<u8>,
    pub pages: usize,
    /// Text of all pages ([`pdf_text`]).
    pub text: String,
    /// Text of each page.
    pub page_texts: Vec<String>,
}

impl RenderedForm {
    /// The JSON data of the form.
    pub fn data(&self) -> &Value {
        &self.source.data
    }
}

/// Renders a source, failing the test on template errors and on Typst warnings (missing glyphs,
/// unknown fonts); writes the PDF to `PRINT_DUMP_DIR` when it is set.
#[track_caller]
pub fn render_checked(source: PrintSource) -> RenderedForm {
    let r = crate::render(&source).unwrap_or_else(|e| panic!("render failed: {e}"));
    assert!(
        r.warnings.is_empty(),
        "Typst warnings for {}: {:?}",
        source.file_name,
        r.warnings
    );
    assert!(r.pdf.starts_with(b"%PDF"), "not a PDF");
    if let Some(dir) = std::env::var_os("PRINT_DUMP_DIR") {
        let dir = std::path::PathBuf::from(dir);
        std::fs::create_dir_all(&dir).expect("PRINT_DUMP_DIR must be writable");
        std::fs::write(dir.join(&source.file_name), &r.pdf).expect("write the PDF");
    }
    let page_texts = page_texts(&r.pdf);
    assert_eq!(page_texts.len(), r.pages, "page count of the PDF");
    RenderedForm {
        text: page_texts.join("\n\u{c}\n"),
        page_texts,
        pages: r.pages,
        pdf: r.pdf,
        source,
    }
}

/// Builds the source of a document form inside the test app (`None` picks the default form).
#[cfg(any(test, feature = "test-stubs"))]
#[track_caller]
pub fn document_source(t: &TestApp, id: Id, form: Option<&str>) -> PrintSource {
    t.read(|ctx: &ReadCtx<'_>| ctx.print_document_source(&id, form))
}

/// Builds and renders a document form ([`render_checked`]).
#[cfg(any(test, feature = "test-stubs"))]
#[track_caller]
pub fn render_document(t: &TestApp, id: Id, form: Option<&str>) -> RenderedForm {
    render_checked(document_source(t, id, form))
}

/// Builds the source of a report form.
#[cfg(any(test, feature = "test-stubs"))]
#[track_caller]
pub fn report_source(t: &TestApp, code: &str, params: Value, form: Option<&str>) -> PrintSource {
    t.read(|ctx: &ReadCtx<'_>| ctx.print_report_source(code, &params, form))
}

/// Builds and renders a report form ([`render_checked`]).
#[cfg(any(test, feature = "test-stubs"))]
#[track_caller]
pub fn render_report(t: &TestApp, code: &str, params: Value, form: Option<&str>) -> RenderedForm {
    render_checked(report_source(t, code, params, form))
}
