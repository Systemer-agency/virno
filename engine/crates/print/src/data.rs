//! Building blocks of form data (the JSON a template reads from `/data.json`): the page frame with
//! the document state watermark, titles and file names, signatures, and tables with column widths
//! fitted to their content.
//!
//! **Form data is a structure**: a `#[derive(Serialize)]` struct whose fields are the keys of its
//! template, with this module's blocks as typed values ([`Frame`], [`Signature`], [`Table`]),
//! turned into a [`PrintSource`] by [`source`]. A key renamed in the struct but not in the template
//! is caught by the template test ([`crate::templates`]). The `Value` forms ([`document_frame`],
//! [`signature`] …) remain for the module forms until those are moved over.

use engine::meta::FieldKind;
use engine::people::Signatory;
use engine::{DocStatus, Document, PrintCtx, PrintSource, Result};
use kernel::{Amount, Decimal, Price, Qty, Rate, SignatoryName};
use serde::Serialize;
use serde_json::{Value, json};

use crate::format;

/// Watermark of a draft of a postable document.
pub const DRAFT_WATERMARK: &str = "НЕ ПРОВЕДЕНО";
/// Watermark of a document marked for deletion.
pub const DELETED_WATERMARK: &str = "ПОЗНАЧЕНО НА ВИЛУЧЕННЯ";

/// The watermark of a document: marked for deletion, or a draft of a postable type; `None` for
/// posted documents and for types that are never posted (an invoice for payment).
pub fn watermark(ctx: &PrintCtx<'_>, doc: &Document) -> Option<&'static str> {
    if doc.deletion_mark {
        return Some(DELETED_WATERMARK);
    }
    let postable = ctx
        .app()
        .document_meta(&doc.doc_type)
        .is_none_or(|m| m.postable);
    (postable && doc.status == DocStatus::Draft).then_some(DRAFT_WATERMARK)
}

/// `Видаткова накладна № РН-000012 від 15.03.2026` (footer and PDF title).
pub fn document_caption(title: &str, doc: &Document) -> String {
    let mut s = title.to_string();
    if !doc.number.is_empty() {
        s.push_str(&format!(" № {}", doc.number));
    }
    s.push_str(&format!(" від {}", format::date(doc.date)));
    s
}

/// `Видаткова накладна РН-000012 від 15.03.2026`: the file name without its extension
/// ([`engine::PrintSource::new`] adds `.pdf`).
pub fn document_file_name(title: &str, doc: &Document) -> String {
    let mut s = title.to_string();
    if !doc.number.is_empty() {
        s.push_str(&format!(" {}", doc.number));
    }
    s.push_str(&format!(" від {}", format::date(doc.date)));
    s
}

/// The [`PrintSource`] of a form from its data structure: `template` reads it from
/// `/data.json`.
pub fn source(
    template: &'static str,
    data: &impl Serialize,
    file_name: impl Into<String>,
) -> Result<PrintSource> {
    Ok(PrintSource::new(
        template,
        serde_json::to_value(data)?,
        file_name,
    ))
}

/// Page paper other than A4 (`frame.paper` in `lib.typ`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    /// A3: for wide registers (наказ МФУ № 356, п. 16).
    A3,
}

/// A form's page frame (`#show: form.with(d.frame)` in `lib.typ`): the PDF title, footer, document
/// state watermark, orientation and paper.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Frame {
    pub title: String,
    pub footer: String,
    pub watermark: Option<String>,
    pub landscape: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub paper: Option<Paper>,
}

impl Frame {
    /// The frame of a document form: «Видаткова накладна № РН-000012 від 15.03.2026» and the
    /// watermark of the state of the document ([`watermark`]).
    pub fn document(ctx: &PrintCtx<'_>, doc: &Document, title: &str) -> Self {
        let caption = document_caption(title, doc);
        Frame {
            footer: caption.clone(),
            title: caption,
            watermark: watermark(ctx, doc).map(str::to_string),
            landscape: false,
            paper: None,
        }
    }

    /// The frame of a report form, titled «Назва, підзаголовок».
    pub fn report(title: &str, subtitle: &str, landscape: bool) -> Self {
        let caption = if subtitle.is_empty() {
            title.to_string()
        } else {
            format!("{title}, {subtitle}")
        };
        Frame {
            footer: caption.clone(),
            title: caption,
            watermark: None,
            landscape,
            paper: None,
        }
    }

    /// The same frame, landscape or portrait.
    pub fn landscape(mut self, landscape: bool) -> Self {
        self.landscape = landscape;
        self
    }

    /// The same frame on A3 paper when `a3`.
    pub fn a3(mut self, a3: bool) -> Self {
        self.paper = a3.then_some(Paper::A3);
        self
    }

    /// The frame as JSON.
    pub fn to_json(&self) -> Value {
        json_of(self)
    }
}

/// Serializes to JSON a value whose `Serialize` cannot fail (plain structures of strings, numbers
/// and options); `null` otherwise.
pub(crate) fn json_of(value: &impl Serialize) -> Value {
    // saturate: a value that cannot be serialized prints as null, an empty cell; the plain structures given here always serialize
    serde_json::to_value(value).unwrap_or(Value::Null)
}

/// The page frame of a document form (`#show: form.with(d.frame)`): PDF title, footer and the
/// watermark of the document state. The JSON form of [`Frame::document`].
pub fn document_frame(ctx: &PrintCtx<'_>, doc: &Document, title: &str) -> Value {
    Frame::document(ctx, doc, title).to_json()
}

/// The page frame of a report form. The JSON form of [`Frame::report`].
pub fn report_frame(title: &str, subtitle: &str, landscape: bool) -> Value {
    Frame::report(title, subtitle, landscape).to_json()
}

/// A signature in the `signatures` block of `lib.typ`: role («Від постачальника»), position
/// («Директор»), name («Олег БОНДАРЕНКО», a [`SignatoryName`]) and a note under it. Empty values
/// leave blank lines to fill in by hand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Signature {
    pub role: String,
    pub position: String,
    pub name: SignatoryName,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl Signature {
    pub fn new(role: &str, position: &str, name: &SignatoryName) -> Self {
        Signature {
            role: role.to_string(),
            position: position.to_string(),
            name: name.clone(),
            note: None,
        }
    }

    /// The same signature with a note printed under it.
    pub fn with_note(mut self, note: &str) -> Self {
        self.note = Some(note.to_string());
        self
    }

    /// The signature of the party's head ([`head_signature`]).
    pub fn head(role: &str, party: &engine::Party) -> Self {
        Signature::new(role, head_position(party), &party.director_name)
    }

    /// The signature of the party's chief accountant, for the role `role`.
    pub fn accountant(role: &str, party: &engine::Party) -> Self {
        Signature::new(role, ACCOUNTANT_POSITION, &party.accountant_name)
    }

    /// The signature as JSON.
    pub fn to_json(&self) -> Value {
        json_of(self)
    }

    /// The signature of someone in the organization (the materially responsible person): the
    /// position on the date and the signature name from the individual's card («Власне ім'я
    /// ПРІЗВИЩЕ»); blank lines to sign by hand if nobody is named.
    pub fn of(role: &str, person: Option<&Signatory>) -> Self {
        match person {
            Some(p) => Signature::new(role, &p.position, &p.signature()),
            None => Signature::new(role, "", &SignatoryName::BLANK),
        }
    }
}

/// [`Signature::of`] as JSON.
pub fn signatory_signature(role: &str, person: Option<&Signatory>) -> Value {
    Signature::of(role, person).to_json()
}

/// Someone in the organization named in a line of a form's requisites: «Власне ім'я ПРІЗВИЩЕ,
/// посада» (the name as under a signature). It is built only from a [`Signatory`] (the name from
/// the individual's card and the position on the date), never from text the form stores; empty if
/// nobody is named.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct PersonLine(String);

impl PersonLine {
    pub fn of(person: Option<&Signatory>) -> Self {
        PersonLine(match person {
            None => String::new(),
            Some(p) => match p.position.trim() {
                "" => p.signature().to_string(),
                position => format!("{}, {}", p.signature(), format::in_sentence(position)),
            },
        })
    }
}

impl std::fmt::Display for PersonLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// A signature of the `signatures` block: role («Від постачальника»), position («Директор») and
/// name («Олег БОНДАРЕНКО»); empty values leave blank lines to fill in by hand. The JSON form
/// of [`Signature::new`].
pub fn signature(role: &str, position: &str, name: &SignatoryName) -> Value {
    Signature::new(role, position, name).to_json()
}

/// The position printed under an individual entrepreneur's signature. A ФОП has no position: the
/// entrepreneur signs personally, with the status of an individual entrepreneur (ЦКУ ст. 50, 51;
/// Закон № 996-XIV, ст. 9 ч. 2: посада особи, відповідальної за господарську операцію — для ФОП її
/// статус) (unverified).
pub const ENTREPRENEUR_POSITION: &str = "Фізична особа — підприємець";

/// The position printed under the signature of the head of a legal entity.
pub const DIRECTOR_POSITION: &str = "Директор";

/// Position of the chief accountant under a signature.
pub const ACCOUNTANT_POSITION: &str = "Головний бухгалтер";

/// Whether the party is an individual entrepreneur: a counterparty of kind ФОП, or an organization
/// of kind ФОП (`engine::Party::is_entrepreneur`, by the `person` kind that `identify` set).
pub fn is_entrepreneur(party: &engine::Party) -> bool {
    party.is_entrepreneur()
}

/// The position of the head who signs for the party: «Директор» for a legal entity, «Фізична особа
/// — підприємець» for an individual entrepreneur (never «Директор»: the sales waybill of a ФОП is
/// not signed «Директор»).
pub fn head_position(party: &engine::Party) -> &'static str {
    if is_entrepreneur(party) {
        ENTREPRENEUR_POSITION
    } else {
        DIRECTOR_POSITION
    }
}

/// The signature of the party's head for the role `role` («Від постачальника*»): its
/// [`head_position`] and the signature name of the director (of the entrepreneur for a ФОП).
pub fn head_signature(role: &str, party: &engine::Party) -> Value {
    Signature::head(role, party).to_json()
}

/// [`signature`] with a note printed under it («за довіреністю № ____ від ________»).
pub fn signature_with_note(role: &str, position: &str, name: &SignatoryName, note: &str) -> Value {
    Signature::new(role, position, name)
        .with_note(note)
        .to_json()
}

/// Alignment of a table column.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

impl Align {
    fn code(self) -> &'static str {
        match self {
            Align::Left => "left",
            Align::Center => "center",
            Align::Right => "right",
        }
    }
}

/// Width of a table column.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Width {
    /// Fixed width in millimetres.
    Mm(u32),
    /// A share of the remaining width.
    Fr(u32),
    /// Fitted to the longest cell (numbers, codes, dates: cells that never wrap).
    Fit,
}

/// A column of a [`Table`].
#[derive(Debug, Clone, PartialEq)]
pub struct Col {
    pub title: String,
    pub width: Width,
    pub align: Align,
}

impl Col {
    /// A text column taking a share of the free width.
    pub fn text(title: &str, fr: u32) -> Self {
        Col {
            title: title.to_string(),
            width: Width::Fr(fr),
            align: Align::Left,
        }
    }

    /// A numeric column fitted to its content, right aligned.
    pub fn number(title: &str) -> Self {
        Col {
            title: title.to_string(),
            width: Width::Fit,
            align: Align::Right,
        }
    }

    /// A short left-aligned column fitted to its content (short names, enumerations).
    pub fn short(title: &str) -> Self {
        Col {
            title: title.to_string(),
            width: Width::Fit,
            align: Align::Left,
        }
    }

    /// A short centered column fitted to its content (codes, units, dates).
    pub fn center(title: &str) -> Self {
        Col {
            title: title.to_string(),
            width: Width::Fit,
            align: Align::Center,
        }
    }

    /// A fixed-width column.
    pub fn fixed(title: &str, mm: u32, align: Align) -> Self {
        Col {
            title: title.to_string(),
            width: Width::Mm(mm),
            align,
        }
    }
}

/// A table for `data-table` in `lib.typ`: header, column widths (fitted columns are measured here,
/// from the text of their cells), alignment, rows, bold rows and indentation levels.
///
/// Numbers never wrap. [`Table::fit_width`] splits a table that is too wide for the page even in
/// the smallest font into column parts printed one after another. As in printed wide spreadsheets,
/// every part repeats the leading key columns of the rows (account, name).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Table {
    pub cols: Vec<Col>,
    pub rows: Vec<Vec<String>>,
    pub bold_rows: Vec<usize>,
    /// Indentation level of each row (hierarchical reports): the first left-aligned column
    /// ([`Table::indent_col`]) is indented by [`INDENT_MM`] per level.
    pub levels: Vec<u32>,
    /// Font size in tenths of a point (80 = 8 pt).
    pub size_tenths: u32,
    /// Print the row of column numbers under the header.
    pub numbers: bool,
    /// Column parts of a table too wide for the page (set by [`Table::fit_width`]): the column
    /// indexes of each part, repeated key columns first. If empty, the table is printed whole.
    pub parts: Vec<Vec<usize>>,
    /// The group header of each column (a two-tier header: «З кредиту рахунку 30 в дебет рахунків»
    /// over the columns of the corresponding accounts); empty for a one-tier header.
    pub groups: Vec<Option<String>>,
    /// Conditional formatting of cells `(row, column, style)`: `NEGATIVE`, `BOLD`,
    /// `HIGHLIGHT`, `MUTED`, `GOOD`, `WARNING`.
    pub styles: Vec<(usize, usize, String)>,
}

/// Width of the text area of an A4 page with the margins of `lib.typ` (20 + 15 mm), portrait.
pub const PORTRAIT_WIDTH_MM: u32 = 175;
/// Same for landscape.
pub const LANDSCAPE_WIDTH_MM: u32 = 262;
/// Same for an A3 landscape page (420 − 20 − 15 mm): wide registers (наказ МФУ № 356, п. 16:
/// «при необхідності бланк друкується у форматі А3»).
pub const A3_LANDSCAPE_WIDTH_MM: u32 = 385;
/// Indent of one hierarchy level in millimetres (`line-table` of `lib.typ`).
pub const INDENT_MM: u32 = 3;
/// Minimum width of one share (`1fr`) of the text columns after fitting.
const MIN_FR_MM: u32 = 10;
/// Smallest font size [`Table::fit_width`] goes down to, in tenths of a point.
const MIN_SIZE_TENTHS: u32 = 50;
/// Font size of the parts of a split table, in tenths of a point: splitting makes room, so the
/// parts are printed larger than the smallest font.
const SPLIT_SIZE_TENTHS: u32 = 65;
/// Width of a letter of Liberation Sans for the estimates, in thousandths of an em (letters of
/// codes and headers are 0.5–0.75 em).
const LETTER_EM: u64 = 600;

/// The width of a Liberation Sans character (metrics of Arial, the same in regular and bold) in
/// thousandths of an em: exact for digits and number punctuation, [`LETTER_EM`] for other
/// characters.
fn glyph_em(c: char) -> u64 {
    match c {
        // not-a-norm: technical: the metrics of the glyphs of the font (thousandths of an em) for the layout of the print
        '0'..='9' => 556,
        ' ' | '\u{a0}' | ',' | '.' | ':' | ';' | '/' => 278,
        '-' | '(' | ')' => 333,
        '−' | '+' | '=' | '×' => 584,
        '%' => 889,
        _ => LETTER_EM,
    }
}

impl Table {
    pub fn new(cols: Vec<Col>) -> Self {
        Table {
            cols,
            size_tenths: 80,
            ..Default::default()
        }
    }

    /// Font size in tenths of a point (`75` = 7.5 pt).
    pub fn size(mut self, tenths: u32) -> Self {
        self.size_tenths = tenths;
        self
    }

    pub fn numbers(mut self) -> Self {
        self.numbers = true;
        self
    }

    /// Two-tier header: the group of every column (adjacent columns with equal groups share one
    /// header cell; a column without a group takes both tiers).
    pub fn header_groups(mut self, groups: Vec<Option<String>>) -> Self {
        self.groups = if groups.iter().any(Option::is_some) {
            groups
        } else {
            Vec::new()
        };
        self
    }

    /// Runs of the group header over the columns `cols`: `[label or null, span]`.
    fn group_runs(&self, cols: &[usize]) -> Option<Value> {
        if self.groups.is_empty() {
            return None;
        }
        let group = |i: usize| self.groups.get(i).cloned().flatten();
        if !cols.iter().any(|&i| group(i).is_some()) {
            return None;
        }
        let mut runs: Vec<(Option<String>, usize)> = Vec::new();
        for &i in cols {
            let g = group(i);
            match runs.last_mut() {
                Some((last, span)) if g.is_some() && *last == g => *span += 1,
                _ => runs.push((g, 1)),
            }
        }
        Some(json!(
            runs.into_iter()
                .map(|(g, span)| json!([g, span]))
                .collect::<Vec<_>>()
        ))
    }

    /// Adds a row (missing cells are blank).
    pub fn row(&mut self, cells: Vec<String>) -> &mut Self {
        self.rows.push(cells);
        self.levels.push(0);
        self
    }

    /// Formats a cell of the last added row; `style` is a `CellStyle` name.
    pub fn style_cell(&mut self, col: usize, style: &str) -> &mut Self {
        if let Some(row) = self.rows.len().checked_sub(1) {
            self.styles.push((row, col, style.to_string()));
        }
        self
    }

    fn styles_json(&self, cols: &[usize]) -> Option<Value> {
        let list: Vec<Value> = self
            .styles
            .iter()
            .filter_map(|(r, c, st)| {
                cols.iter()
                    .position(|i| i == c)
                    .map(|pos| json!([r, pos, st]))
            })
            .collect();
        (!list.is_empty()).then(|| json!(list))
    }

    /// Adds a bold row (totals).
    pub fn bold_row(&mut self, cells: Vec<String>) -> &mut Self {
        self.bold_rows.push(self.rows.len());
        self.row(cells)
    }

    /// Adds a row of a hierarchy, indented by its level; `bold` for group and total rows.
    pub fn level_row(&mut self, level: u32, bold: bool, cells: Vec<String>) -> &mut Self {
        if bold {
            self.bold_rows.push(self.rows.len());
        }
        self.rows.push(cells);
        self.levels.push(level);
        self
    }

    /// The column indented by row level: the first left-aligned one (a line's name, not its
    /// centered or right-aligned code); `None` if no column is indented.
    pub fn indent_col(&self) -> Option<usize> {
        self.cols.iter().position(|c| c.align == Align::Left)
    }

    /// Thousandths of a millimetre taken by `em_milli` thousandths of an em in the table font.
    fn micro_mm(&self, em_milli: u64) -> u64 {
        // Em × size pt × 0.3528 mm/pt.
        em_milli * u64::from(self.size_tenths) * 3528 / 100_000
    }

    /// The width of a fitted column in millimetres: the longest cell (including its level indent in
    /// the indented column), but no narrower than the longest header word or half the header, plus
    /// the cell insets.
    fn fitted_mm(&self, index: usize) -> u32 {
        let indented = self.indent_col() == Some(index);
        let longest_cell = self
            .rows
            .iter()
            .enumerate()
            .filter_map(|(ri, r)| {
                let cell = r.get(index)?;
                let level = if indented {
                    // saturate: a row without a recorded level is not indented
                    self.levels.get(ri).copied().unwrap_or(0)
                } else {
                    0
                };
                Some(
                    self.micro_mm(cell.chars().map(glyph_em).sum())
                        + u64::from(level * INDENT_MM) * 1000,
                )
            })
            .max()
            // saturate: a column without cells has a zero width of its cells, and the width of the header decides
            .unwrap_or(0);
        let title = &self.cols[index].title;
        // saturate: a header without words has a zero longest word
        let longest_word = title.split_whitespace().map(char_count).max().unwrap_or(0);
        // The (bold) header takes at most two lines.
        let half_title = char_count(title).div_ceil(2) + 1;
        let header_chars = longest_word.max(half_title).max(2);
        let header = self.micro_mm(header_chars * LETTER_EM);
        // Rounded up, plus 3 mm for the cell insets (2 × 3 pt) and the rules.
        saturating_u32(longest_cell.max(header).div_ceil(1000)).saturating_add(3)
    }

    /// Minimum width in millimetres of the columns `cols`: fixed and fitted widths plus
    /// [`MIN_FR_MM`] per share of the text columns.
    fn min_width(&self, cols: &[usize]) -> u32 {
        cols.iter()
            .map(|&i| match self.cols[i].width {
                Width::Mm(mm) => mm,
                Width::Fr(fr) => fr * MIN_FR_MM,
                Width::Fit => self.fitted_mm(i),
            })
            .sum()
    }

    /// Fits the table into `available_mm` (see [`PORTRAIT_WIDTH_MM`]): reduces the font (down to 5
    /// pt) until the fixed and fitted columns leave at least 10 mm per share for the text columns.
    /// A table too wide even in the smallest font is split into column parts ([`Table::parts`])
    /// printed in 6.5 pt; numbers never wrap.
    pub fn fit_width(&mut self, available_mm: u32) -> &mut Self {
        self.parts.clear();
        let original = self.size_tenths;
        let all: Vec<usize> = (0..self.cols.len()).collect();
        loop {
            if self.min_width(&all) <= available_mm {
                self.widen_to_headers(available_mm);
                return self;
            }
            if self.size_tenths <= MIN_SIZE_TENTHS {
                break;
            }
            self.size_tenths = (self.size_tenths.saturating_sub(5)).max(MIN_SIZE_TENTHS);
        }
        self.size_tenths = original.min(SPLIT_SIZE_TENTHS);
        self.parts = self.split(available_mm);
        if self.parts.is_empty() {
            self.size_tenths = MIN_SIZE_TENTHS;
        }
        self
    }

    /// Width in thousandths of a millimetre of the longest word of the (bold) header of a column
    /// plus the cell insets: a header word does not wrap.
    fn header_word_micro(&self, index: usize) -> u64 {
        let longest = self.cols[index]
            .title
            .split_whitespace()
            .map(char_count)
            .max()
            // saturate: a header without words has a zero longest word
            .unwrap_or(0);
        // Bold Cyrillic letters are 0.55–0.8 em: 0.65 on average.
        self.micro_mm(longest * 650) + 3000
    }

    /// Gives more shares to text columns whose share of the free width is narrower than the
    /// longest word of their header («Субконто» over a column of short values).
    fn widen_to_headers(&mut self, available_mm: u32) {
        for _ in 0..4 {
            let mut fixed = 0u64;
            let mut shares = 0u64;
            for (i, c) in self.cols.iter().enumerate() {
                match c.width {
                    Width::Mm(mm) => fixed += u64::from(mm) * 1000,
                    Width::Fr(fr) => shares += u64::from(fr),
                    Width::Fit => fixed += u64::from(self.fitted_mm(i)) * 1000,
                }
            }
            let free = (u64::from(available_mm) * 1000).saturating_sub(fixed);
            if shares == 0 || free == 0 {
                return;
            }
            let per_share = free / shares;
            let mut changed = false;
            for i in 0..self.cols.len() {
                if let Width::Fr(fr) = self.cols[i].width {
                    let need = self.header_word_micro(i);
                    if u64::from(fr) * per_share < need {
                        let more = saturating_u32(need.div_ceil(per_share.max(1)));
                        self.cols[i].width = Width::Fr(more.max(fr + 1));
                        changed = true;
                    }
                }
            }
            if !changed {
                return;
            }
        }
    }

    /// Column parts that fit `available_mm`: the key columns (those before the first numeric column
    /// if they take at most half of the width, otherwise the first column) are repeated in every
    /// part, and the other columns are split into as few parts as fit, with about the same number
    /// of columns each. Empty if there is nothing to split.
    fn split(&self, available_mm: u32) -> Vec<Vec<usize>> {
        let n = self.cols.len();
        let first_number = self
            .cols
            .iter()
            .position(|c| c.align == Align::Right)
            // saturate: a table without a right-aligned column has one key column (the first)
            .unwrap_or(1)
            .clamp(1, n.max(1));
        let mut keys: Vec<usize> = (0..first_number.min(n)).collect();
        if self.min_width(&keys) > available_mm / 2 {
            keys.truncate(1);
        }
        let rest: Vec<usize> = (keys.len()..n).collect();
        if rest.len() < 2 {
            return Vec::new();
        }
        let room = available_mm.saturating_sub(self.min_width(&keys));
        let fits = |part: &[usize]| self.min_width(part) <= room;
        // The fewest parts, filling each in turn.
        let mut greedy: Vec<Vec<usize>> = Vec::new();
        let mut last: Vec<usize> = Vec::new();
        for &c in &rest {
            last.push(c);
            if last.len() > 1 && !fits(&last) {
                last.pop();
                greedy.push(std::mem::replace(&mut last, vec![c]));
            }
        }
        greedy.push(last);
        // Tries the same number of parts, or one more, with the columns spread evenly.
        let even = (greedy.len()..=rest.len())
            .map(|k| {
                let (base, extra) = (rest.len() / k, rest.len() % k);
                let mut start = 0;
                (0..k)
                    .map(|p| {
                        let len = base + usize::from(p < extra);
                        let part = rest[start..start + len].to_vec();
                        start += len;
                        part
                    })
                    .collect::<Vec<_>>()
            })
            .take(2)
            .find(|parts| parts.iter().all(|p| fits(p)));
        // saturate: when no spread of the columns into the same number of parts fits, the greedy split stays
        even.unwrap_or(greedy)
            .into_iter()
            .map(|p| keys.iter().copied().chain(p).collect())
            .collect()
    }

    /// The JSON of columns `cols` (all of them, or one part). A table without text columns that
    /// share the free width still spans the page: its first left-aligned fitted column (or its last
    /// column) takes the rest.
    fn cols_json(&self, cols: &[usize]) -> Value {
        let filler = if cols
            .iter()
            .any(|&i| matches!(self.cols[i].width, Width::Fr(_)))
        {
            None
        } else {
            cols.iter()
                .position(|&i| {
                    self.cols[i].width == Width::Fit && self.cols[i].align == Align::Left
                })
                .or(cols.len().checked_sub(1))
        };
        let widths: Vec<String> = cols
            .iter()
            .enumerate()
            .map(|(k, &i)| match self.cols[i].width {
                _ if Some(k) == filler => "1fr".to_string(),
                Width::Mm(mm) => format!("{mm}mm"),
                Width::Fr(fr) => format!("{fr}fr"),
                Width::Fit => format!("{}mm", self.fitted_mm(i)),
            })
            .collect();
        let mut j = json!({
            "header": cols.iter().map(|&i| self.cols[i].title.clone()).collect::<Vec<_>>(),
            "widths": widths,
            "aligns": cols.iter().map(|&i| self.cols[i].align.code()).collect::<Vec<_>>(),
            "boldRows": self.bold_rows,
            "levels": self.levels,
            "size": self.size_tenths,
        });
        if let Some(groups) = self.group_runs(cols) {
            j["groups"] = groups;
        }
        j
    }

    /// The table as JSON (`data-table` in `lib.typ`). A split table also has `parts`, each with its
    /// own columns, rows, caption («Частина 1 з 2 (графи «10» – «66»)») and the numbers of its
    /// columns in the whole table.
    pub fn to_json(&self) -> Value {
        let all: Vec<usize> = (0..self.cols.len()).collect();
        let mut j = self.cols_json(&all);
        j["rows"] = json!(self.rows);
        j["numbers"] = json!(self.numbers);
        if let Some(st) = self.styles_json(&all) {
            j["styles"] = st;
        }
        if !self.parts.is_empty() {
            let count = self.parts.len();
            let parts: Vec<Value> = self
                .parts
                .iter()
                .enumerate()
                .map(|(p, cols)| {
                    let mut part = self.cols_json(cols);
                    part["rows"] = json!(
                        self.rows
                            .iter()
                            .map(|r| cols
                                .iter()
                                // saturate: a row shorter than the columns of a part prints an empty cell
                                .map(|&i| r.get(i).cloned().unwrap_or_default())
                                .collect::<Vec<_>>())
                            .collect::<Vec<_>>()
                    );
                    part["numbers"] = if self.numbers {
                        json!(cols.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>())
                    } else {
                        json!(false)
                    };
                    part["caption"] = json!(self.part_caption(p, count, cols));
                    if let Some(st) = self.styles_json(cols) {
                        part["styles"] = st;
                    }
                    part
                })
                .collect();
            j["parts"] = json!(parts);
        }
        j
    }

    /// «Частина 1 з 2 (графи «10» – «66»)»: the first and the last column of the part that are
    /// not repeated key columns.
    fn part_caption(&self, index: usize, count: usize, cols: &[usize]) -> String {
        // The key columns are the common beginning of all parts.
        let keys = (0..cols.len())
            .take_while(|&k| self.parts.iter().all(|p| p.get(k) == cols.get(k)))
            .count();
        let own: Vec<&str> = cols[keys..]
            .iter()
            .map(|&i| self.cols[i].title.as_str())
            .collect();
        let span = match own.as_slice() {
            [] => String::new(),
            [one] => format!(" (графа «{one}»)"),
            [first, .., last] => format!(" (графи «{first}» – «{last}»)"),
        };
        format!("Частина {} з {count}{span}", index + 1)
    }
}

/// A table in the data structure of a form is its JSON ([`Table::to_json`]): fit it first.
impl Serialize for Table {
    fn serialize<S: serde::Serializer>(
        &self,
        serializer: S,
    ) -> std::result::Result<S::Ok, S::Error> {
        self.to_json().serialize(serializer)
    }
}

/// Formats a JSON value for printing by its field kind: amounts as `1 234,50`, quantities without
/// trailing zeros, prices, rates, decimals, ints; other kinds as text. Values may be decimal
/// strings or JSON numbers; unparsable values are printed as they are.
pub fn value_text(kind: FieldKind, value: &Value) -> String {
    let raw = match value {
        Value::Null => return String::new(),
        Value::String(s) => s.trim().to_string(),
        other @ (Value::Bool(_) | Value::Number(_) | Value::Array(_) | Value::Object(_)) => {
            other.to_string()
        }
    };
    if raw.is_empty() {
        return raw;
    }
    match kind {
        // saturate: an amount that does not parse is printed as is
        FieldKind::Amount => raw.parse::<Amount>().map(format::amount).unwrap_or(raw),
        // saturate: a quantity that does not parse is printed as is
        FieldKind::Qty => raw.parse::<Qty>().map(format::qty).unwrap_or(raw),
        // saturate: a price that does not parse is printed as is
        FieldKind::Price => raw.parse::<Price>().map(format::price).unwrap_or(raw),
        // saturate: a rate that does not parse is printed as is
        FieldKind::Rate => raw.parse::<Rate>().map(format::rate).unwrap_or(raw),
        FieldKind::Decimal => raw
            .parse::<Decimal>()
            .map(|d| format::decimal(d, 0, 4))
            // saturate: a decimal that does not parse is printed as is
            .unwrap_or(raw),
        // saturate: an integer that does not parse is printed as is
        FieldKind::Int => raw.parse::<i64>().map(int_text).unwrap_or(raw),
        // Printed as they come: the presentation of a reference, an enum or a composite is already
        // its text.
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Date
        | FieldKind::Period
        | FieldKind::Bool
        | FieldKind::Enum
        | FieldKind::Ref
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => raw,
    }
}

/// Formats an integer field: four-digit numbers are written without a space, as Ukrainian
/// typography requires and as years are written («Рік: 2025»); longer ones are grouped (`12 345`).
fn int_text(value: i64) -> String {
    if (1000..=9999).contains(&value.unsigned_abs()) {
        value.to_string()
    } else {
        format::int(value)
    }
}

/// How a column of a field kind is printed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KindColumn {
    /// Numbers, right aligned.
    Number,
    /// Dates, months and marks, centred.
    Center,
    /// Text: as wide as its values need.
    Text,
}

/// The column for a field kind ([`KindColumn`]); every kind is listed, so a new one has to be
/// placed explicitly.
pub fn kind_column(kind: FieldKind) -> KindColumn {
    match kind {
        FieldKind::Amount
        | FieldKind::Qty
        | FieldKind::Price
        | FieldKind::Rate
        | FieldKind::Decimal
        | FieldKind::Int => KindColumn::Number,
        FieldKind::Date | FieldKind::Period | FieldKind::Bool => KindColumn::Center,
        FieldKind::String
        | FieldKind::Text
        | FieldKind::Enum
        | FieldKind::Ref
        | FieldKind::Account
        | FieldKind::Composite
        | FieldKind::Analytics
        | FieldKind::CostAddress
        | FieldKind::AnalyticsSplit => KindColumn::Text,
    }
}

/// Whether a field kind is numeric (printed right aligned).
pub fn is_numeric(kind: FieldKind) -> bool {
    kind_column(kind) == KindColumn::Number
}

/// The number of characters of a text, counted as `u64` (the widths of the columns are
/// computed in thousandths of a millimetre).
fn char_count(text: &str) -> u64 {
    text.chars().map(|_| 1u64).sum()
}

/// Converts a width in millimetres or a number of shares to `u32`; a value beyond its range (never
/// reached by a page) stays at the maximum and never wraps to a narrow one.
fn saturating_u32(value: u64) -> u32 {
    // saturate: a width beyond u32 (never reached by a page) stays the largest and never wraps to a narrow one
    u32::try_from(value).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn party(kind: &str, signatory: &str) -> engine::Party {
        // Who the party is, as `PrintCtx::organization` / `party` identify it.
        let entrepreneur = kind == "FOP" || signatory.starts_with("ФОП");
        engine::Party {
            kind: kind.into(),
            person: Some(if entrepreneur {
                engine::print::PartyPerson::Entrepreneur
            } else {
                engine::print::PartyPerson::Legal
            }),
            director: "Левченко Ірина Петрівна".into(),
            director_name: SignatoryName::of("Левченко Ірина Петрівна"),
            signatory: signatory.into(),
            ..Default::default()
        }
    }

    #[test]
    fn an_entrepreneur_signs_without_the_position_of_a_director() {
        let fop = party("organization", "ФОП Ірина ЛЕВЧЕНКО");
        assert!(is_entrepreneur(&fop));
        assert_eq!(head_position(&fop), "Фізична особа — підприємець");
        assert_eq!(
            head_signature("Від постачальника*", &fop),
            json!({"role": "Від постачальника*", "position": "Фізична особа — підприємець",
                   "name": "Ірина ЛЕВЧЕНКО"})
        );
        assert_eq!(head_position(&party("FOP", "")), ENTREPRENEUR_POSITION);
        let legal = party("organization", "Ірина ЛЕВЧЕНКО");
        assert!(!is_entrepreneur(&legal));
        assert_eq!(head_position(&legal), "Директор");
        assert_eq!(head_position(&party("LEGAL", "")), "Директор");
    }

    #[test]
    fn values_are_printed_by_kind() {
        assert_eq!(value_text(FieldKind::Amount, &json!("1234.5")), "1 234,50");
        assert_eq!(value_text(FieldKind::Amount, &json!(12)), "12,00");
        assert_eq!(value_text(FieldKind::Qty, &json!("2.000")), "2");
        assert_eq!(value_text(FieldKind::Price, &json!("10.2500")), "10,25");
        assert_eq!(value_text(FieldKind::Rate, &json!("41.25")), "41,2500");
        assert_eq!(value_text(FieldKind::Int, &json!(15)), "15");
        assert_eq!(value_text(FieldKind::Decimal, &json!("0.125")), "0,125");
        assert_eq!(value_text(FieldKind::String, &json!(" a ")), "a");
        assert_eq!(value_text(FieldKind::Amount, &json!("abc")), "abc");
        assert_eq!(value_text(FieldKind::Amount, &Value::Null), "");
    }

    #[test]
    fn four_digit_ints_are_not_grouped() {
        assert_eq!(value_text(FieldKind::Int, &json!(2025)), "2025");
        assert_eq!(value_text(FieldKind::Int, &json!("1000")), "1000");
        assert_eq!(value_text(FieldKind::Int, &json!(-1500)), "-1500");
        assert_eq!(value_text(FieldKind::Int, &json!(999)), "999");
        assert_eq!(value_text(FieldKind::Int, &json!(12345)), "12 345");
    }

    #[test]
    fn fitted_columns_follow_the_longest_cell() {
        let mut t = Table::new(vec![Col::text("Найменування", 1), Col::number("Сума")]);
        t.row(vec!["Цукор".into(), "1 234 567,89".into()]);
        t.bold_row(vec!["Разом".into(), "1 234 567,89".into()]);
        let j = t.to_json();
        // 9 digits × 0.556 em + 2 spaces and a comma × 0.278 em = 5.838 em;
        // × 8 pt × 0.3528 mm = 16.48 mm → 17 + 3 mm of insets
        assert_eq!(j["widths"], json!(["1fr", "20mm"]));
        assert_eq!(j["aligns"], json!(["left", "right"]));
        assert_eq!(j["boldRows"], json!([1]));
        assert_eq!(j["levels"], json!([0, 0]));
        assert!(j.get("parts").is_none());
        // A short column is at least as wide as the longest word of its header.
        let mut t = Table::new(vec![Col::center("Од."), Col::text("Назва", 1)]).size(80);
        t.row(vec!["кг".into(), "Цукор".into()]);
        // 3 chars × 0.6 × 8 × 0.3528 = 5.08 mm → 6 + 3 mm
        assert_eq!(t.to_json()["widths"], json!(["9mm", "1fr"]));
        // Without shared columns the first left-aligned fitted column fills the page.
        let mut t = Table::new(vec![
            Col::center("№"),
            Col::short("Назва"),
            Col::number("Сума"),
        ]);
        t.row(vec!["1".into(), "Цукор".into(), "1,00".into()]);
        assert_eq!(t.to_json()["widths"][1], "1fr");
    }

    #[test]
    fn the_indent_of_levels_goes_to_the_first_left_column_and_its_width() {
        // A centered code before the name: the name is indented, not the code.
        let t = Table::new(vec![
            Col::center("Код"),
            Col::text("Стаття", 1),
            Col::number("Сума"),
        ]);
        assert_eq!(t.indent_col(), Some(1));
        let t = Table::new(vec![Col::center("Код"), Col::number("Сума")]);
        assert_eq!(t.indent_col(), None);
        // An account code of level 3: 3 digits × 0.556 em × 8 pt × 0.3528 mm = 4.71 mm + 3 × 3 mm
        // of indent = 13.71 → 14 + 3 mm; wider than the header «Рахунок» (7 × 0.6 × 8 × 0.3528 =
        // 11.85 → 12 + 3 mm).
        let mut t = Table::new(vec![
            Col::short("Рахунок"),
            Col::text("Назва", 1),
            Col::number("Сума"),
        ]);
        t.level_row(
            0,
            true,
            vec!["10".into(), "Основні засоби".into(), "1,00".into()],
        );
        t.level_row(3, false, vec!["104".into(), "Машини".into(), "1,00".into()]);
        assert_eq!(t.to_json()["widths"][0], "17mm");
        assert_eq!(t.to_json()["levels"], json!([0, 3]));
    }

    #[test]
    fn wide_tables_shrink_the_font() {
        let mut cols = vec![Col::text("Рахунок", 2)];
        cols.extend((0..8).map(|i| Col::number(&format!("К{i}"))));
        let mut t = Table::new(cols);
        t.row(
            std::iter::once("361".to_string())
                .chain((0..8).map(|_| "1 234 567,89".to_string()))
                .collect(),
        );
        // 8 pt: 8 × 20 mm + 2 × 10 mm = 180 > 175 mm; 7.5 pt: 5.838 em × 7.5 × 0.3528 = 15.45
        // → 16 + 3 = 19 mm; 8 × 19 + 20 = 172 ≤ 175
        t.fit_width(PORTRAIT_WIDTH_MM);
        assert_eq!(t.size_tenths, 75);
        assert!(t.parts.is_empty());
        assert!(t.to_json().get("parts").is_none());
    }

    #[test]
    fn text_columns_are_not_narrower_than_their_header_words() {
        let mut t = Table::new(vec![
            Col::number("Сума"),
            Col::text("Зміст операції", 8),
            Col::text("Субконто", 1),
        ]);
        t.row(vec!["1,00".into(), "Оплата".into(), "ПДВ".into()]);
        t.fit_width(PORTRAIT_WIDTH_MM);
        // «Сума» (header 4 × 0.6 × 8 × 0.3528 = 6.77 → 7 + 3 = 10 mm) leaves 165 mm, 18.3 mm per
        // share; «Субконто» needs 8 × 0.65 × 8 × 0.3528 + 3 = 17.68 mm — one share is enough
        assert_eq!(t.cols[2].width, Width::Fr(1));
        // With 12 shares for the content column, the other text column gets 165 / 13 = 12.7 mm,
        // less than 17.68, so it takes 2 shares (165 / 14 = 11.8 per share → 23.6 mm).
        let mut t = Table::new(vec![
            Col::number("Сума"),
            Col::text("Зміст операції", 12),
            Col::text("Субконто", 1),
        ]);
        t.row(vec!["1,00".into(), "Оплата".into(), "ПДВ".into()]);
        t.fit_width(PORTRAIT_WIDTH_MM);
        assert_eq!(t.size_tenths, 80);
        assert_eq!(t.cols[2].width, Width::Fr(2));
        assert_eq!(t.cols[1].width, Width::Fr(12));
    }

    /// A chess sheet: an account column and 30 columns of amounts.
    fn chess(n: usize) -> Table {
        let mut cols = vec![Col::short("Дт \\ Кт")];
        cols.extend((0..n).map(|i| Col::number(&(10 + i).to_string())));
        let mut t = Table::new(cols).size(65);
        t.row(
            std::iter::once("10".to_string())
                .chain((0..n).map(|_| "432 000,00".to_string()))
                .collect(),
        );
        t.bold_row(
            std::iter::once("Разом".to_string())
                .chain((0..n).map(|_| "2 614 900,00".to_string()))
                .collect(),
        );
        t
    }

    #[test]
    fn too_wide_tables_are_split_into_column_parts_and_numbers_never_wrap() {
        let mut t = chess(30);
        t.fit_width(PORTRAIT_WIDTH_MM);
        // 5 pt: «2 614 900,00» = 5.838 em × 5 × 0.3528 = 10.3 → 11 + 3 = 14 mm; 30 × 14 > 175
        // → parts in 6.5 pt: 5.838 × 6.5 × 0.3528 = 13.39 → 14 + 3 = 17 mm per column; the key
        // column «Разом» 5 × 0.6 × 6.5 × 0.3528 = 6.88 → 7 + 3 = 10 mm; (175 − 10) / 17 = 9
        // columns per part at most: 9 + 9 + 9 + 3 → 4 parts, spread evenly 8 + 8 + 7 + 7
        assert_eq!(t.size_tenths, 65);
        assert_eq!(t.parts.len(), 4);
        assert_eq!(t.parts[0], (0..=8).collect::<Vec<_>>());
        assert_eq!(t.parts[1][0], 0, "the key column repeats");
        assert_eq!(t.parts[1][1..], (9..=16).collect::<Vec<_>>());
        assert_eq!(
            t.parts[3],
            std::iter::once(0).chain(24..=30).collect::<Vec<_>>()
        );
        let j = t.to_json();
        // The whole table keeps its rows for the data.
        assert_eq!(j["rows"][1][30], "2 614 900,00");
        let p = &j["parts"][0];
        assert_eq!(p["caption"], "Частина 1 з 4 (графи «10» – «17»)");
        assert_eq!(
            j["parts"][3]["caption"],
            "Частина 4 з 4 (графи «33» – «39»)"
        );
        assert_eq!(p["header"][0], "Дт \\ Кт");
        assert_eq!(p["header"][8], "17");
        // The key column fills the rest of the width, amounts are fitted.
        assert_eq!(p["widths"][0], "1fr");
        assert_eq!(p["widths"][1], "17mm");
        assert_eq!(p["rows"][1][0], "Разом");
        assert_eq!(p["rows"][1][8], "2 614 900,00");
        assert_eq!(p["boldRows"], json!([1]));
        assert_eq!(p["size"], 65);
        assert_eq!(p["numbers"], false);

        // landscape: (262 − 10) / 17 = 14 columns per part: 14 + 14 + 2 → 3 parts of 10
        let mut t = chess(30);
        t.fit_width(LANDSCAPE_WIDTH_MM);
        assert_eq!(
            t.parts.iter().map(Vec::len).collect::<Vec<_>>(),
            vec![11, 11, 11]
        );
        // Column numbers of the parts are those of the whole table.
        let mut t = chess(30).numbers();
        t.fit_width(LANDSCAPE_WIDTH_MM);
        assert_eq!(t.to_json()["parts"][1]["numbers"][0], "1");
        assert_eq!(t.to_json()["parts"][1]["numbers"][1], "12");
    }
}
