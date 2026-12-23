//! Forms that are always available:
//!
//! * [`GenericDocument`] (`generic_document`): any document, with its header fields from the
//!   metadata (references shown by their display values), table parts and GL postings;
//! * [`GenericReport`] (`generic_report`): any report result, with title, parameters, columns, an
//!   indented hierarchy and totals; landscape when there are more than 6 columns;
//! * [`AccountingNote`] (`accounting_note`): «Бухгалтерська довідка» for the core documents «Ручна
//!   операція» and «Введення залишків».

use engine::fx;
use engine::kinds::Counterparty;
use engine::meta::{FieldKind, FieldMeta};
use engine::prelude::*;
use engine::typed::{FieldValue, Ref};
use engine::{PrintEntry, ReportMeta};

use serde::Serialize;

use crate::data::{self, Col, Frame, Signature, Table};
use crate::{format, words};
use kernel::SignatoryName;

/// Code of the generic document form.
pub const GENERIC_DOCUMENT: &str = "generic_document";
/// Code of the generic report form.
pub const GENERIC_REPORT: &str = "generic_report";
/// Code of «Бухгалтерська довідка».
pub const ACCOUNTING_NOTE: &str = "accounting_note";

const GENERIC_DOCUMENT_TYP: &str = include_str!("../typ/generic_document.typ");
const GENERIC_REPORT_TYP: &str = include_str!("../typ/generic_report.typ");
const ACCOUNTING_NOTE_TYP: &str = include_str!("../typ/accounting_note.typ");

/// Text cells up to this length make a column fitted to its content.
const SHORT_TEXT: usize = 12;

/// Reports with more columns are printed in landscape orientation.
pub const PORTRAIT_MAX_COLUMNS: usize = 6;

/// Registers (reports with a two-tier header) with at least this many columns are printed on A3
/// landscape in 6 pt (наказ МФУ № 356, п. 16: «при необхідності бланк друкується у форматі
/// А3»). Other wide reports keep A4 and are split into column parts.
pub const A3_MIN_COLUMNS: usize = 17;

/// A generic document whose table has more printed columns than this is printed in landscape
/// orientation.
pub const DOCUMENT_PORTRAIT_MAX_COLUMNS: usize = 9;

/// A generic document whose table would need a font smaller than this in portrait orientation
/// (tenths of a point) is printed in landscape orientation.
const DOCUMENT_PORTRAIT_MIN_SIZE: u32 = 65;

/// Characters of the longest value per width share of a text column of a generic document. A column
/// whose longest value is short (`SHORT_TEXT`) gets a fitted width instead; a longer one takes 1
/// share up to 15 characters, 2 up to 30, and so on up to 6.
// not-a-norm: technical: characters per width share of a column, part of the print layout
const CHARS_PER_SHARE: usize = 15;

fn expect_document<'a>(input: PrintInput<'a>, form: &str) -> Result<&'a Document> {
    match input {
        PrintInput::Document(doc) => Ok(doc),
        PrintInput::Report { .. } | PrintInput::CatalogItem(_) => Err(Error::internal(format!(
            "друкована форма «{form}» друкує лише документи"
        ))),
    }
}

/// The currency code of a document: the currency of its amounts and totals (`Document.totals`). The
/// print forms and the document journal share one rule, [`fx::document_currency`] (a type kept in
/// hryvnias, the `currency` header field, the contract, the bank accounts and cash desks of the
/// header).
pub fn document_currency(ctx: &PrintCtx<'_>, doc: &Document) -> Result<String> {
    fx::document_currency(&ctx.read(), doc)
}

/// Signatures of the persons responsible for the operation and for its correct recording (Art. 9 of
/// Law 996-XIV): the director (for a ФОП, the entrepreneur; [`data::head_position`]) and the chief
/// accountant of the organization.
pub fn responsible_signatures(org: &Party) -> Vec<Value> {
    responsible(org).iter().map(Signature::to_json).collect()
}

/// [`responsible_signatures`] as structures.
pub fn responsible(org: &Party) -> Vec<Signature> {
    vec![
        Signature::head("Відповідальний за здійснення господарської операції", org),
        Signature::accountant("Відповідальний за правильність її оформлення", org),
    ]
}

/// Display text of a field of an enriched row, numbers formatted.
fn field_value(ctx: &PrintCtx<'_>, field: &FieldMeta, row: &Row) -> String {
    if data::is_numeric(field.kind) {
        row.get(&field.name)
            .map(|v| data::value_text(field.kind, v))
            // saturate: a numeric field absent in the row prints an empty cell
            .unwrap_or_default()
    } else {
        ctx.field_text(field, row)
    }
}

/// Whether `key` is a money column of a table part. A total of the type with that key is then the
/// sum of the column, an amount of money (not a count, such as the staff units of a staff
/// schedule).
fn is_amount_column(tables: &[engine::meta::TableMeta], key: &str) -> bool {
    tables
        .iter()
        .flat_map(|t| &t.fields)
        .any(|f| f.name == key && f.kind == FieldKind::Amount)
}

/// «Документ (загальна форма)»: the form for any document without its own, and an extra form for
/// the others.
pub struct GenericDocument;

impl GenericDocument {
    /// Builds a [`Table`] from a table part, not yet fitted to the page. Blank columns are left
    /// out; text columns get width shares by the length of their values (account columns at least
    /// 2, to fit «641 Розрахунки за податками»).
    fn table(ctx: &PrintCtx<'_>, fields: &[FieldMeta], rows: &[Row]) -> Result<Table> {
        let shown: Vec<Row> = rows
            .iter()
            .map(|r| ctx.display_row(fields, r))
            .collect::<Result<_>>()?;
        // Columns that are blank in every row (and service fields) are not printed.
        let used: Vec<&FieldMeta> = fields
            .iter()
            .filter(|f| !f.hidden)
            .filter(|f| shown.iter().any(|r| !field_value(ctx, f, r).is_empty()))
            .collect();
        let size = if used.len() > 7 { 70 } else { 80 };
        let mut cols = vec![Col::center("№")];
        for f in &used {
            cols.push(match data::kind_column(f.kind) {
                data::KindColumn::Number => Col::number(&f.label),
                data::KindColumn::Center => Col::center(&f.label),
                data::KindColumn::Text => {
                    let longest = shown
                        .iter()
                        .map(|r| field_value(ctx, f, r).chars().count())
                        .max()
                        // saturate: a table without rows has a zero longest value, so the column is a short one
                        .unwrap_or(0);
                    if longest <= SHORT_TEXT {
                        // Short values (rates, kinds, account codes) take the width they need.
                        Col::short(&f.label)
                    } else {
                        // 1–6 shares (a count beyond `u32` is beyond 6 as well)
                        let shares = u32::try_from(longest.div_ceil(CHARS_PER_SHARE))
                            // saturate: a share count beyond u32 is also above 6, so the column
                            // gets the maximum width
                            .map_or(6, |s| s.clamp(1, 6));
                        if f.kind == FieldKind::Account {
                            Col::text(&f.label, shares.max(2))
                        } else {
                            Col::text(&f.label, shares)
                        }
                    }
                }
            });
        }
        let mut t = Table::new(cols).size(size);
        for (i, r) in shown.iter().enumerate() {
            let mut cells = vec![(i + 1).to_string()];
            cells.extend(used.iter().map(|f| field_value(ctx, f, r)));
            t.row(cells);
        }
        Ok(t)
    }

    /// Whether the tables of a document need a landscape page: more than
    /// [`DOCUMENT_PORTRAIT_MAX_COLUMNS`] printed columns, or a font below 6.5 pt (or a split)
    /// to fit a portrait page.
    fn needs_landscape(tables: &[Table]) -> bool {
        tables.iter().any(|t| {
            let mut portrait = t.clone();
            portrait.fit_width(data::PORTRAIT_WIDTH_MM);
            // The first column is the row number.
            t.cols.len().saturating_sub(1) > DOCUMENT_PORTRAIT_MAX_COLUMNS
                || portrait.size_tenths < DOCUMENT_PORTRAIT_MIN_SIZE
                || !portrait.parts.is_empty()
        })
    }
}

/// Postings as a table: №, Дт with analytics, Кт with analytics, quantity, currency, amount,
/// content, fitted to a portrait page. Returns the table and the total amount.
pub fn entries_table(entries: &[PrintEntry]) -> (Value, Amount) {
    entries_table_fit(entries, data::PORTRAIT_WIDTH_MM)
}

/// [`entries_table_fit`] as a [`Table`] (fitted) and the total amount.
pub fn entries_table_of(entries: &[PrintEntry], available_mm: u32) -> (Table, Amount) {
    let with_qty = entries.iter().any(|e| e.qty.is_some_and(|q| !q.is_zero()));
    let with_cur = entries
        .iter()
        .any(|e| e.cur_amount.is_some_and(|a| !a.is_zero()));
    let mut cols = vec![
        Col::center("№"),
        Col::text("Дебет", 3),
        Col::text("Кредит", 3),
    ];
    if with_qty {
        cols.push(Col::number("Кількість"));
    }
    if with_cur {
        cols.push(Col::number("Сума у валюті"));
    }
    cols.push(Col::number("Сума, грн"));
    cols.push(Col::text("Зміст", 3));
    let mut t = Table::new(cols).size(75);
    let mut total = Amount::ZERO;
    for (i, e) in entries.iter().enumerate() {
        total += e.amount;
        let mut cells = vec![
            (i + 1).to_string(),
            entry_side(&e.dr, &e.dr_name, &e.dr_subs),
            entry_side(&e.cr, &e.cr_name, &e.cr_subs),
        ];
        if with_qty {
            // saturate: an entry without a quantity prints an empty cell
            cells.push(e.qty.map(format::qty_or_blank).unwrap_or_default());
        }
        if with_cur {
            cells.push(match (e.cur_amount, &e.currency) {
                (Some(a), Some(c)) if !a.is_zero() => format!("{} {c}", format::amount(a.amount())),
                _ => String::new(),
            });
        }
        cells.push(format::amount(e.amount));
        // The kind of the entry and the replaced account of a correction of the prior years.
        cells.push(if e.note.is_empty() {
            e.content.clone()
        } else if e.content.is_empty() {
            format!("({})", e.note)
        } else {
            format!("{} ({})", e.content, e.note)
        });
        t.row(cells);
    }
    if !entries.is_empty() {
        let mut cells = vec![String::new(), "Разом".to_string(), String::new()];
        if with_qty {
            cells.push(String::new());
        }
        if with_cur {
            cells.push(String::new());
        }
        cells.push(format::amount(total));
        cells.push(String::new());
        t.bold_row(cells);
    }
    t.fit_width(available_mm);
    (t, total)
}

/// An account of a posting: «401 Статутний капітал», with the analytics after a colon: «361
/// Розрахунки з вітчизняними покупцями: ТОВ «Альфа»; Договір № 1».
pub fn entry_side(account: &str, name: &str, subs: &[String]) -> String {
    let mut s = if name.is_empty() {
        account.to_string()
    } else {
        format!("{account} {name}")
    };
    if !subs.is_empty() {
        s.push_str(": ");
        s.push_str(&subs.join("; "));
    }
    s
}

/// [`entries_table`] fitted to `available_mm` ([`data::LANDSCAPE_WIDTH_MM`] on a landscape page).
pub fn entries_table_fit(entries: &[PrintEntry], available_mm: u32) -> (Value, Amount) {
    let (t, total) = entries_table_of(entries, available_mm);
    (t.to_json(), total)
}

/// A table part of the generic document form.
#[derive(Serialize)]
struct LabeledTable {
    label: String,
    table: Table,
}

/// The data of `generic_document.typ`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct GenericDocumentData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    /// `[label, requisites]`: the organization, then the counterparties of the header.
    parties: Vec<(&'a str, Party)>,
    /// `[label, text]` of the other header fields.
    fields: Vec<(String, String)>,
    tables: Vec<LabeledTable>,
    /// `[label, amount]`.
    totals: Vec<(String, String)>,
    words: Option<String>,
    /// The label of the amount in words: the total label set by the type
    /// (`DocumentTypeMeta::total`); `None` means «Усього на суму».
    #[serde(skip_serializing_if = "Option::is_none")]
    words_label: Option<String>,
    vat_words: Option<String>,
    entries: Option<Table>,
    entries_title: &'static str,
    comment: &'a str,
    signatures: Vec<Signature>,
}

impl PrintForm for GenericDocument {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(GENERIC_DOCUMENT, "Документ (загальна форма)")
            .any_document()
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, GENERIC_DOCUMENT)?;
        let meta = ctx
            .app()
            .document_meta(&doc.doc_type)
            .cloned()
            .ok_or_else(|| Error::internal(format!("невідомий тип документа {}", doc.doc_type)))?;
        let org = ctx.organization(&doc.org, doc.date)?;
        let header = ctx.display_row(&meta.fields, &doc.header)?;
        let mut parties = vec![("Організація", org.clone())];
        let mut fields = Vec::new();
        for f in meta.fields.iter().filter(|f| !f.hidden) {
            let text = field_value(ctx, f, &header);
            if text.is_empty() {
                continue;
            }
            // Counterparties are printed with their details; a field that holds no id is an error
            // on that field, named by its label.
            let party = if f.kind == FieldKind::Ref && f.ref_type.as_deref() == Some("counterparty")
            {
                <Ref<Counterparty> as FieldValue>::read_labeled(
                    &f.name,
                    &f.label,
                    doc.header.get(&f.name),
                )?
                .map(|r| r.id())
            } else {
                None
            };
            match party {
                Some(id) => parties.push((f.label.as_str(), ctx.party(&id, doc.date)?)),
                None => fields.push((f.label.clone(), text)),
            }
        }
        if let Some(b) = doc.based_on {
            fields.push(("Підстава".to_string(), ctx.repr(&b.to_string())?));
        }
        let mut parts = Vec::new();
        for t in &meta.tables {
            let rows = doc.rows(&t.name);
            if rows.is_empty() {
                continue;
            }
            parts.push((t.label.clone(), Self::table(ctx, &t.fields, rows)?));
        }
        let landscape =
            Self::needs_landscape(&parts.iter().map(|(_, t)| t.clone()).collect::<Vec<_>>());
        let width = if landscape {
            data::LANDSCAPE_WIDTH_MM
        } else {
            data::PORTRAIT_WIDTH_MM
        };
        let tables: Vec<LabeledTable> = parts
            .into_iter()
            .map(|(label, mut table)| {
                table.fit_width(width);
                LabeledTable { label, table }
            })
            .collect();
        let currency = document_currency(ctx, doc)?;
        // The totals the engine stored: a missing one is zero; an unreadable one means the document
        // is damaged, which is an error rather than a form printed without its total or VAT.
        let amount = stored_total(doc, "amount", "Сума")?;
        let total = stored_total(doc, "total", "Усього")?;
        // A zero total is no total: the amount is printed instead.
        let (total_key, total) = if total.is_zero() {
            ("amount", amount)
        } else {
            ("total", total)
        };
        // The type labels its totals (`DocumentTypeMeta::total`): the total of a customs
        // declaration is its customs payments (duty + excise + VAT, Митний кодекс ст. 4 ч. 1
        // п. 27), not the amount of a supply, so it prints as «Митні платежі» rather than «Усього»
        // / «Усього на суму».
        let total_label = meta
            .totals
            .iter()
            .find(|t| t.key == total_key)
            .map(|t| t.label.clone());
        // Totals are in the document currency, the `…Uah` ones in hryvnias. The VAT included in the
        // total is shown in the document currency with the hryvnia tax next to it («у т. ч. ПДВ:
        // 200,00 USD (8 250,00 грн)»), never the hryvnia amount in words as dollars. A zero VAT
        // prints no VAT line.
        let vat = stored_total(doc, "vat", "ПДВ")?;
        let foreign = currency != "UAH";
        // The VAT in hryvnias of a document in a currency, next to the VAT (a zero one is not
        // printed).
        let vat_uah =
            Some(stored_total(doc, "vatUah", "ПДВ у гривнях")?).filter(|a| foreign && !a.is_zero());
        let suffix = if foreign {
            format!(", {currency}")
        } else {
            String::new()
        };
        let mut totals = Vec::new();
        let mut words_line = None;
        let mut vat_line = None;
        if !total.is_zero() {
            let t = total;
            // saturate: a type of document without a label of its total calls it «Усього»
            let label = total_label.as_deref().unwrap_or("Усього");
            totals.push((format!("{label}{suffix}"), format::amount(t)));
            if !vat.is_zero() {
                let text = match vat_uah {
                    Some(uah) => format!("{} ({} грн)", format::amount(vat), format::amount(uah)),
                    None => format::amount(vat),
                };
                totals.push(("у т. ч. ПДВ".to_string(), text));
                vat_line = Some(words::vat_words_of_code(vat, &currency));
            }
            words_line = Some(words::words_of_code(t, &currency));
        }
        // After the total come the other money totals the type labels: sums of its amount columns
        // in the document currency (the customs value, duty, excise and VAT base of a customs
        // declaration; the personal income tax of dividends). Zero ones are left out, like blank
        // columns, and so is an `amount` that only repeats the total (dividends: `amount` =
        // `total`).
        for t in &meta.totals {
            let repeats = t.key == "amount" && amount == total;
            if t.key == total_key
                || repeats
                || t.key == "vat"
                || t.key.ends_with("Uah")
                || !is_amount_column(&meta.tables, &t.key)
            {
                continue;
            }
            // A blank or zero total is not printed; a non-numeric one is an error on that total,
            // named by its label.
            if let Some(a) =
                <Amount as FieldValue>::read_labeled(&t.key, &t.label, doc.totals.get(&t.key))?
                    .filter(|a| !a.is_zero())
            {
                totals.push((format!("{}{suffix}", t.label), format::amount(a)));
            }
        }
        let entries = ctx.document_entries(doc)?;
        let entries = (!entries.is_empty()).then(|| entries_table_of(&entries, width).0);
        let data = GenericDocumentData {
            frame: Frame::document(ctx, doc, &meta.label).landscape(landscape),
            title: &meta.label,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            parties,
            fields,
            tables,
            totals,
            words: words_line,
            words_label: total_label,
            vat_words: vat_line,
            entries,
            entries_title: if doc.status == DocStatus::Posted {
                "Бухгалтерські проводки"
            } else {
                "Бухгалтерські проводки (після проведення)"
            },
            comment: &doc.comment,
            signatures: responsible(&org),
        };
        data::source(
            GENERIC_DOCUMENT_TYP,
            &data,
            data::document_file_name(&meta.label, doc),
        )
    }
}

/// «Звіт (загальна форма)»: any report result.
pub struct GenericReport;

/// Display text of a report cell by the column type.
pub fn report_cell(col_type: &str, value: &Value) -> String {
    let kind = match col_type {
        "amount" => FieldKind::Amount,
        "qty" => FieldKind::Qty,
        "price" => FieldKind::Price,
        "rate" => FieldKind::Rate,
        "int" => FieldKind::Int,
        "date" => FieldKind::Date,
        "period" => FieldKind::Period,
        _ => FieldKind::String,
    };
    let text = data::value_text(kind, value);
    match col_type {
        // saturate: a date cell that does not parse is printed as it came
        "date" => kernel::parse_date(&text).map(format::date).unwrap_or(text),
        "period" => match text.split_once('-') {
            Some((y, m)) if y.len() == 4 && m.len() == 2 => format!("{m}.{y}"),
            _ => text,
        },
        _ => text,
    }
}

/// The report parameters as `(label, text)` lines: references by name, dates as `DD.MM.YYYY`, flags
/// as «Так»/«Ні». The organization is left out (forms print it above the title), and so are hidden
/// parameters, which are not part of the form the user fills in: the report builder's variant id
/// and spec, and the key of a drilled cell (a printed register shows no ids; the variant name is
/// its title).
pub fn report_params(
    ctx: &PrintCtx<'_>,
    meta: &ReportMeta,
    params: &Value,
) -> Result<Vec<(String, String)>> {
    let Some(obj) = params.as_object() else {
        return Ok(Vec::new());
    };
    let shown = ctx.display_row(&meta.params, obj)?;
    let mut out = Vec::new();
    for f in &meta.params {
        // The organization is printed above the title with its code.
        if f.ref_type.as_deref() == Some("organization") || f.hidden {
            continue;
        }
        let text = if data::is_numeric(f.kind) {
            shown
                .get(&f.name)
                .map(|v| data::value_text(f.kind, v))
                // saturate: a field absent in the row prints an empty cell
                .unwrap_or_default()
        } else {
            ctx.field_text(f, &shown)
        };
        if !text.is_empty() {
            out.push((f.label.clone(), text));
        }
    }
    Ok(out)
}

/// The table of a report result as the generic form prints it: hierarchy levels, bold group
/// and total rows, the totals line «Разом», the two-tier header of grouped columns, fitted to
/// the page (A4 portrait / landscape, A3 landscape for wide registers).
pub struct ReportTable {
    pub table: Table,
    pub landscape: bool,
    pub a3: bool,
}

/// See [`ReportTable`].
pub fn report_table(result: &ReportResult) -> ReportTable {
    report_table_on(result, false)
}

/// [`report_table`] that, with `landscape`, uses a landscape page even when the columns would fit a
/// portrait one: for forms whose official form is landscape, such as the journals of наказ № 356.
pub fn report_table_on(result: &ReportResult, landscape: bool) -> ReportTable {
    let grouped = result.columns.iter().any(|c| c.group.is_some());
    let a3 = grouped && result.columns.len() >= A3_MIN_COLUMNS;
    let landscape = landscape || result.columns.len() > PORTRAIT_MAX_COLUMNS;
    let size = match result.columns.len() {
        // not-a-norm: technical: the font size by the number of columns, part of the print layout
        0..=6 => 80,
        7..=9 => 75,
        10..=12 => 70,
        _ if a3 => 60,
        _ => 65,
    };
    // Rows first: short text columns are fitted to their content.
    let mut lines: Vec<(u32, bool, Vec<String>)> = Vec::new();
    // Conditional formatting of the cells of every line: (column, style).
    let mut line_styles: Vec<Vec<(usize, String)>> = Vec::new();
    fn walk(
        rows: &[ReportRow],
        columns: &[Column],
        out: &mut Vec<(u32, bool, Vec<String>)>,
        styles: &mut Vec<Vec<(usize, String)>>,
    ) {
        for r in rows {
            let cells: Vec<String> = columns
                .iter()
                .map(|c| {
                    r.cells
                        .get(&c.key)
                        .map(|v| report_cell(&c.col_type, v))
                        // saturate: a report row without the cell of a column prints an empty cell
                        .unwrap_or_default()
                })
                .collect();
            let own: Vec<(usize, String)> = columns
                .iter()
                .enumerate()
                .filter_map(|(i, c)| {
                    let st = r.cell_formats.get(&c.key).copied().or(r.format)?;
                    let name = serde_json::to_value(st).ok()?.as_str()?.to_string();
                    Some((i, name))
                })
                .collect();
            out.push((r.level, r.style != RowStyle::Normal, cells));
            styles.push(own);
            walk(&r.children, columns, out, styles);
        }
    }
    walk(&result.rows, &result.columns, &mut lines, &mut line_styles);
    let is_number = |t: &str| matches!(t, "amount" | "qty" | "price" | "rate" | "int");
    // «Код рядка» of the statements: short codes printed centered, as on the official forms
    let is_code = |i: usize| {
        let c = &result.columns[i];
        c.label.starts_with("Код")
            && !is_number(&c.col_type)
            && lines
                .iter()
                .all(|(_, _, cells)| cells[i].chars().count() <= SHORT_TEXT)
    };
    // The levels indent the first text column (Table::indent_col): the name of a line, not its
    // code.
    let indent_col = (0..result.columns.len()).find(|&i| {
        let t = result.columns[i].col_type.as_str();
        !is_number(t) && !matches!(t, "date" | "period") && !is_code(i)
    });
    let totals: Vec<String> = result
        .columns
        .iter()
        .map(|c| {
            result
                .totals
                .get(&c.key)
                .map(|v| report_cell(&c.col_type, v))
                // saturate: a report without the total of a column prints an empty cell
                .unwrap_or_default()
        })
        .collect();
    let cols: Vec<Col> = result
        .columns
        .iter()
        .enumerate()
        .map(|(i, c)| match c.col_type.as_str() {
            t if is_number(t) => Col::number(&c.label),
            "date" | "period" => Col::center(&c.label),
            _ if is_code(i) => Col::center(&c.label),
            _ if lines.iter().all(|(level, _, cells)| {
                // 3 mm of indent per level ≈ 2 characters (a level beyond `usize` is not short
                // either)
                let indent = if Some(i) == indent_col {
                    // saturate: a level beyond usize is huge too, so it gets the largest indent
                    usize::try_from(*level).map_or(usize::MAX, |l| l.saturating_mul(2))
                } else {
                    0
                };
                cells[i].chars().count().saturating_add(indent) <= SHORT_TEXT
            }) =>
            {
                Col::short(&c.label)
            }
            _ if i == 0 => Col::text(&c.label, 3),
            _ => Col::text(&c.label, 2),
        })
        .collect();
    let mut table = Table::new(cols)
        .size(size)
        .header_groups(result.columns.iter().map(|c| c.group.clone()).collect());
    for ((level, bold, cells), styles) in lines.into_iter().zip(line_styles) {
        table.level_row(level, bold, cells);
        for (col, st) in styles {
            table.style_cell(col, &st);
        }
    }
    let fit_to = if a3 {
        data::A3_LANDSCAPE_WIDTH_MM
    } else if landscape {
        data::LANDSCAPE_WIDTH_MM
    } else {
        data::PORTRAIT_WIDTH_MM
    };
    if totals.iter().any(|t| !t.is_empty()) {
        let mut cells = totals;
        if let Some(first) = cells.first_mut()
            && first.is_empty()
        {
            *first = "Разом".to_string();
        }
        table.bold_row(cells);
    }
    table.fit_width(fit_to);
    ReportTable {
        table,
        landscape,
        a3,
    }
}

impl PrintForm for GenericReport {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(GENERIC_REPORT, "Звіт (загальна форма)")
            .any_report()
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let PrintInput::Report {
            code,
            params,
            result,
        } = input
        else {
            return Err(Error::internal(
                "загальна друкована форма звіту друкує лише звіти",
            ));
        };
        let meta = ctx
            .app()
            .report_meta(code)
            .cloned()
            .ok_or_else(|| Error::internal(format!("невідомий звіт {code}")))?;
        let title = if result.title.trim().is_empty() {
            meta.label.clone()
        } else {
            result.title.clone()
        };
        let ReportTable {
            table,
            landscape,
            a3,
        } = report_table(result);
        let org = match params
            .get("org")
            .and_then(Value::as_str)
            // saturate(input): the params of the report this call prints (the report checked them
            // when it ran); without an organization the form is printed without one
            .and_then(|s| Id::parse(s).ok())
        {
            Some(org) => match ctx.catalog_item_opt(&org)? {
                Some(item) if item.catalog_type == "organization" => {
                    Some(ctx.organization(&org, ctx.today())?)
                }
                _ => None,
            },
            None => None,
        };
        let empty = result.rows.is_empty();
        // An accounting register (a ready-made register, or a builder variant with signatures) gets
        // the details required by наказ МФУ № 356, п. 3 абз. 2 (ред. наказу № 408: назва,
        // підприємство, період, одиниця виміру, посади, прізвища, підписи) and п. 4 (підписи
        // виконавця і головного бухгалтера); Положення № 88, п. 3.2 (електронні регістри —
        // відтворення у зручному для читання вигляді: PDF / XLSX).
        let register = if crate::xlsx::signatures_of(&ctx.read(), code, params) {
            let req = crate::xlsx::requisites(ctx, code, params)?;
            let org_line = match (req.org_name.is_empty(), req.code.is_empty()) {
                (true, _) => None,
                (false, true) => Some(format!("Підприємство: {}", req.org_name)),
                (false, false) => Some(format!(
                    "Підприємство: {}, {} {}",
                    req.org_name, req.code_caption, req.code
                )),
            };
            // saturate: a register without a named preparer prints an empty position and name on the signature line
            let (position, name) = req.prepared_by.clone().unwrap_or_default();
            Some(RegisterBlock {
                org: org_line,
                generated: format!(
                    "Сформовано: {}. {}",
                    req.generated_at,
                    crate::registers::UNIT_LINE
                ),
                signatures: vec![
                    Signature::new("Склав", &position, &name),
                    Signature::new(
                        "",
                        "Головний бухгалтер",
                        // saturate: a register without a named chief accountant prints an empty name on the signature line
                        &req.chief_accountant.clone().unwrap_or_default(),
                    ),
                ],
            })
        } else {
            None
        };
        let data = GenericReportData {
            frame: Frame::report(&title, &result.subtitle, landscape).a3(a3),
            title: &title,
            subtitle: &result.subtitle,
            org,
            params: report_params(ctx, &meta, params)?,
            table,
            empty,
            landscape,
            register,
        };
        let file_name = if result.subtitle.trim().is_empty() {
            title.clone()
        } else {
            format!("{title} {}", result.subtitle)
        };
        data::source(GENERIC_REPORT_TYP, &data, file_name)
    }
}

/// The details of an accounting register printed by the generic report form (наказ МФУ № 356,
/// п. 3–4).
#[derive(Serialize)]
struct RegisterBlock {
    org: Option<String>,
    generated: String,
    signatures: Vec<Signature>,
}

/// The data of `generic_report.typ`.
#[derive(Serialize)]
struct GenericReportData<'a> {
    frame: Frame,
    title: &'a str,
    subtitle: &'a str,
    org: Option<Party>,
    /// `[label, value]` of the parameters ([`report_params`]).
    params: Vec<(String, String)>,
    table: Table,
    empty: bool,
    landscape: bool,
    register: Option<RegisterBlock>,
}

/// The data of `accounting_note.typ`.
#[derive(Serialize)]
struct AccountingNoteData<'a> {
    frame: Frame,
    title: &'a str,
    number: &'a str,
    date: String,
    org: &'a Party,
    operation: &'a str,
    content: &'a str,
    entries: Option<Table>,
    total: String,
    words: String,
    signatures: Vec<Signature>,
}

/// «Бухгалтерська довідка» of a manual operation or of the opening balances: the postings with
/// the content of the operation, the total in words, signatures.
pub struct AccountingNote;

impl PrintForm for AccountingNote {
    fn meta(&self) -> PrintFormMeta {
        PrintFormMeta::new(ACCOUNTING_NOTE, "Бухгалтерська довідка")
            .document("manual_operation")
            .document("opening_balance")
            .default_form()
    }

    fn build(&self, ctx: &PrintCtx<'_>, input: PrintInput<'_>) -> Result<PrintSource> {
        let doc = expect_document(input, ACCOUNTING_NOTE)?;
        let label = ctx
            .app()
            .document_meta(&doc.doc_type)
            .map(|m| m.label.clone())
            // saturate: a document type without metadata has an empty label
            .unwrap_or_default();
        let org = ctx.organization(&doc.org, doc.date)?;
        let entries = ctx.document_entries(doc)?;
        let (table, total) = entries_table_of(&entries, data::PORTRAIT_WIDTH_MM);
        let content = if doc.comment.trim().is_empty() {
            label.clone()
        } else {
            doc.comment.trim().to_string()
        };
        let title = "Бухгалтерська довідка";
        let data = AccountingNoteData {
            frame: Frame::document(ctx, doc, title),
            title,
            number: &doc.number,
            date: format::date_long(doc.date),
            org: &org,
            operation: &label,
            content: &content,
            entries: (!entries.is_empty()).then_some(table),
            total: format::amount(total),
            // The postings are in hryvnias.
            words: words::words_uah(total),
            signatures: vec![
                Signature::new("Склав", "Бухгалтер", &SignatoryName::BLANK),
                Signature::accountant("Перевірив", &org),
            ],
        };
        data::source(
            ACCOUNTING_NOTE_TYP,
            &data,
            data::document_file_name(title, doc),
        )
    }
}

/// Reads the total `key` of a stored document; `label` is its name in the error message. A missing
/// total is zero; a non-numeric value means the document is damaged, an error that names the total.
fn stored_total(doc: &Document, key: &str, label: &str) -> Result<Amount> {
    doc.totals.get_amount(key).map_err(|_| {
        Error::internal(format!(
            "у збереженому документі «{}» пошкоджений підсумок «{label}». Перепроведіть документ \
             або відновіть базу з резервної копії",
            doc.number
        ))
    })
}
