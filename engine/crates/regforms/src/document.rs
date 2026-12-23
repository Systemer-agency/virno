//! Form data and the XML serializer of a DPS document (наказ № 729) and of a Derzhstat document
//! (дод. 2 до наказу Держкомстату № 3).
//!
//! The serializer takes the order of elements **from the XSD** (`xs:sequence` of the form), not
//! from the data: a module puts values by tag in any order, and the file always follows the schema.
//! The document is written in one line without whitespace between elements, in windows-1251, with
//! the five XML special characters escaped.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use rust_decimal::Decimal;
use serde::{Deserialize, Serialize};

use crate::cp1251;
use crate::derzhstat::StatFileName;
use crate::filename::FileName;
use crate::format::XmlFormat;
use crate::forms::{Tag, standard};
use crate::period::ReportPeriod;
use crate::values::{self, FieldType, FieldValue};
use crate::xsd::body::slots;
use crate::xsd::{ElementDecl, FieldKind, Schema};

/// State of a document (`C_DOC_STAN`) and its mark in the body (`HZ` / `HZN` / `HZU`)
/// (наказ № 729; п. 50.1 ПКУ).
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default, schemars::JsonSchema,
)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformDocState")]
pub enum DocState {
    /// 1 — звітний.
    #[default]
    Original,
    /// 2 — звітний новий (before the deadline, replaces the previous one).
    New,
    /// 3 — уточнюючий (after the deadline).
    Clarifying,
}

/// The state a client gives (`state` of `regforms.preview`, `.export`, `.values.get`,
/// `.filing.set`; the codes are those of the target of the client).
impl From<engine::platform::api::target::RegformState> for DocState {
    fn from(state: engine::platform::api::target::RegformState) -> Self {
        use engine::platform::api::target::RegformState as S;
        match state {
            S::Original => DocState::Original,
            S::New => DocState::New,
            S::Clarifying => DocState::Clarifying,
        }
    }
}

impl DocState {
    pub fn code(self) -> u32 {
        match self {
            DocState::Original => 1,
            DocState::New => 2,
            DocState::Clarifying => 3,
        }
    }

    pub fn from_code(code: u32) -> Option<Self> {
        Some(match code {
            1 => DocState::Original,
            2 => DocState::New,
            3 => DocState::Clarifying,
            _ => return None,
        })
    }

    /// The state marks in the body, one per state (`HZ`, `HZN`, `HZU`).
    pub const MARKS: [Tag<bool>; 3] = [standard::HZ, standard::HZN, standard::HZU];

    /// The state mark in the body.
    pub fn mark_tag(self) -> Tag<bool> {
        match self {
            DocState::Original => standard::HZ,
            DocState::New => standard::HZN,
            DocState::Clarifying => standard::HZU,
        }
    }

    /// The tag of [`Self::mark_tag`] (`HZ` / `HZN` / `HZU`).
    pub fn mark(self) -> &'static str {
        self.mark_tag().name()
    }

    pub fn label(self) -> &'static str {
        match self {
            DocState::Original => "звітний",
            DocState::New => "звітний новий",
            DocState::Clarifying => "уточнюючий",
        }
    }
}

/// Values of one document (main form or annex) by XSD tag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFormData")]
pub struct FormData {
    /// Form code (`J0200126`, `J0200526`).
    pub code: String,
    /// Single fields: `R11GB` → 20025.
    pub values: BTreeMap<String, FieldValue>,
    /// Table columns: `RXXXXG010` → {1: 1200.00, 2: 500.00} (`ROWNUM` → value).
    pub rows: BTreeMap<String, BTreeMap<u32, FieldValue>>,
    /// `C_DOC_CNT` of this document when it is not 1 (tax invoices: the number `HNUM`;
    /// several annexes of one kind: their order number).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub doc_count: Option<u32>,
}

impl FormData {
    pub fn new(code: impl Into<String>) -> Self {
        FormData {
            code: code.into(),
            values: BTreeMap::new(),
            rows: BTreeMap::new(),
            doc_count: None,
        }
    }

    /// Sets a single field.
    pub fn set(&mut self, tag: &str, value: impl Into<FieldValue>) -> &mut Self {
        self.values.insert(tag.to_string(), value.into());
        self
    }

    /// Sets a field when the value is present.
    pub fn set_opt<V: Into<FieldValue>>(&mut self, tag: &str, value: Option<V>) -> &mut Self {
        if let Some(v) = value {
            self.set(tag, v);
        }
        self
    }

    /// Sets a mark (`true` → `1`).
    pub fn flag(&mut self, tag: &str, on: bool) -> &mut Self {
        if on {
            self.set(tag, true);
        } else {
            self.values.remove(tag);
        }
        self
    }

    /// Sets a table cell: column `tag`, row `rownum` (from 1).
    pub fn cell(&mut self, tag: &str, rownum: u32, value: impl Into<FieldValue>) -> &mut Self {
        self.rows
            .entry(tag.to_string())
            .or_default()
            .insert(rownum, value.into());
        self
    }

    /// `C_DOC_CNT` of the document.
    pub fn with_doc_count(mut self, n: u32) -> Self {
        self.doc_count = Some(n);
        self
    }

    pub fn get(&self, tag: &str) -> Option<&FieldValue> {
        self.values.get(tag)
    }

    pub fn is_set(&self, tag: &str) -> bool {
        self.values.contains_key(tag) || self.rows.contains_key(tag)
    }

    /// Numeric value of a single field (0 when empty).
    pub fn number(&self, tag: &str) -> Decimal {
        self.values
            .get(tag)
            .and_then(FieldValue::as_decimal)
            // saturate: an empty field of a form is zero (the DPS forms leave zero fields empty)
            .unwrap_or_default()
    }

    /// Sum of a table column (0 when empty).
    pub fn column_sum(&self, tag: &str) -> Decimal {
        self.rows
            .get(tag)
            .map(|r| r.values().filter_map(FieldValue::as_decimal).sum())
            // saturate: a table the form does not fill sums to zero
            .unwrap_or_default()
    }

    /// Number of rows of the table (maximum `ROWNUM` among the given columns).
    pub fn row_count(&self) -> u32 {
        self.rows
            .values()
            .filter_map(|r| r.keys().next_back().copied())
            .max()
            // saturate: a table without rows has no last row number (0)
            .unwrap_or(0)
    }
}

/// A link of `LINKED_DOCS`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformLinkedDoc")]
pub struct LinkedDoc {
    pub num: u32,
    /// 1 — main document → annex; 2 — annex → main document.
    pub link_type: u32,
    pub code: String,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub c_doc_stan: u32,
    pub file_name: String,
}

/// `DECLARHEAD` values.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformHead")]
pub struct Head {
    pub tin: String,
    pub c_doc_type: u32,
    pub c_doc_cnt: u32,
    pub c_reg: u32,
    pub c_raj: u32,
    pub period: ReportPeriod,
    pub c_sti_orig: u32,
    pub state: DocState,
    pub linked: Vec<LinkedDoc>,
    pub d_fill: NaiveDate,
    pub software: Option<String>,
}

impl Head {
    /// The file name of a document of form `schema` with this head.
    pub fn file_name(&self, schema: &Schema) -> Result<FileName, String> {
        let fixed = |f: &str| {
            schema
                .head_fixed(f)
                .map(str::to_string)
                .ok_or_else(|| format!("XSD {} не задає {f}", schema.code))
        };
        Ok(FileName {
            c_reg: self.c_reg,
            c_raj: self.c_raj,
            tin: self.tin.clone(),
            c_doc: fixed("C_DOC")?,
            c_doc_sub: fixed("C_DOC_SUB")?,
            c_doc_ver: fixed("C_DOC_VER")?
                .parse()
                .map_err(|_| format!("XSD {}: C_DOC_VER не число", schema.code))?,
            c_doc_stan: self.state.code(),
            c_doc_type: self.c_doc_type,
            c_doc_cnt: self.c_doc_cnt,
            period_type: u32::from(self.period.kind().code()),
            period_month: self.period.end().month(),
            period_year: self.period.year_of().get(),
            c_sti_orig: self.c_sti_orig,
        })
    }

    /// The file name (with `.xml`) of a document of the form `schema`, in the form's format: 43
    /// positions by наказ № 729, or 37 positions by the Derzhstat format.
    pub fn file_name_text(&self, schema: &Schema) -> Result<String, String> {
        match crate::schemas::format_of(&schema.code) {
            XmlFormat::Dps => self.file_name(schema)?.render().map_err(|e| e.0),
            XmlFormat::Derzhstat => self.stat_file_name(schema)?.render().map_err(|e| e.0),
        }
    }

    /// The file name of a Derzhstat document (п. 2 формату). `C_DOC_STAN` is 1, since таблиця 3
    /// формату has only «1 — звітний документ»; a corrected report differs in `C_DOC_TYPE`.
    pub fn stat_file_name(&self, schema: &Schema) -> Result<StatFileName, String> {
        let fixed = |f: &str| {
            schema
                .head_fixed(f)
                .map(str::to_string)
                .ok_or_else(|| format!("XSD {} не задає {f}", schema.code))
        };
        Ok(StatFileName {
            c_reg: self.c_reg,
            c_raj: self.c_raj,
            tin: self.tin.clone(),
            c_doc: fixed("C_DOC")?,
            c_doc_sub: fixed("C_DOC_SUB")?,
            c_doc_ver: fixed("C_DOC_VER")?
                .parse()
                .map_err(|_| format!("XSD {}: C_DOC_VER не число", schema.code))?,
            c_doc_stan: 1,
            c_doc_type: self.c_doc_type,
            c_doc_cnt: self.c_doc_cnt,
            period_month: self.period.end().month(),
            period_year: self.period.year_of().get(),
        })
    }
}

/// A field on the official form: its line (and graph) or table column, its name as the form gives
/// it, its overrides of the XSD and the requirement of the form.
// The place and the name are both required: a tag shown in «Показники», in a message or on the
// reconciliation printout is named as the official form names it («рядок 1.1 «Операції за основною
// ставкою»»), never as a bare XML tag. Overrides: the type and keeping a zero; the requirement is
// [`Required`]. This is a plain comment because of the size budget of `api.module regforms`
// (`MODULE_FULL_BUDGET`).
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformFieldSpec")]
pub struct FieldSpec {
    pub tag: String,
    /// Where the tag is on the official form.
    #[serde(flatten)]
    pub place: Place,
    /// The name of the line or column as printed on the official form.
    pub label: String,
    /// Type override (by default the XSD type decides).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ty: Option<FieldType>,
    /// Write a zero value of an optional amount field (the filling rules require the line).
    pub keep_zero: bool,
    /// The module report the value of the line comes from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<crate::package::ReportSource>,
    /// A note on the official form requires the field, whatever the XSD says (the ДПС schemas
    /// mostly have `minOccurs="0"`): a package without it is not exported.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<Required>,
}

/// Where a tag is on the paper form.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(untagged)]
#[schemars(rename = "RegformPlace")]
pub enum Place {
    /// A line of the official form (`1.1`, `01`, `1100`), in a graph if the line has several (the
    /// three months of a quarter in F0500111 are графи 3, 4, 5; the single tax rates are графи 3,
    /// 4); [`crate::FormPackage::graphs`] names them.
    Line {
        line: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        graph: Option<String>,
    },
    /// A column (графа) of a table on the official form ([`crate::blank::TableSpec`], found by its
    /// `id`).
    Column { table: String, graph: String },
}

/// A requirement of the official form: the note that makes the field required, and when.
// A field that the official form requires in every document comes from the schema overlay
// (`engine/crates/regforms/xsd/<package>/blank-required.tsv`, `crate::forms::BLANK_REQUIRED`): it
// is a field of `<Form>Required` in the generated structure, and the package sets the requirement
// itself when the field is described (`crate::blank::with_blank_requirement`). A requirement that
// depends on the fields of the document goes into the module's `FieldSpec::required_with`.
#[derive(Debug, Clone, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformRequired")]
pub struct Required {
    /// The note of the official form, quoted for the accountant («примітка 3 до додатка 1: …»).
    pub note: String,
    /// The condition on the document under which the field is required; `None` means always.
    #[serde(skip)]
    #[schemars(skip)]
    pub when: Option<RequiredWhen>,
    /// The field is required only in some documents ([`FieldSpec::required_with`]).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub conditional: bool,
}

/// The condition of a requirement of the official form, checked over the filled document: any of
/// these fields is filled (графа 3 of a month in annex 1 of the single tax is required when графа 2
/// or графа 4 of that month is filled); see [`FieldSpec::required_with`].
#[derive(Debug, Clone)]
pub struct RequiredWhen(pub Vec<String>);

impl Required {
    /// The field must be filled in `data`.
    pub fn applies(&self, data: &FormData) -> bool {
        self.when.as_ref().is_none_or(|RequiredWhen(tags)| {
            tags.iter()
                .any(|t| data.values.contains_key(t) || data.rows.contains_key(t))
        })
    }
}

impl FieldSpec {
    /// A line of the official form: the tag, the line code as printed, and its name.
    pub fn new(tag: &str, line: &str, label: &str) -> Self {
        FieldSpec {
            tag: tag.to_string(),
            place: Place::Line {
                line: line.to_string(),
                graph: None,
            },
            label: label.to_string(),
            ty: None,
            keep_zero: false,
            source: None,
            required: None,
        }
    }

    /// A line given by its typed code ([`kernel::FormLine`]) from the catalog of a form's lines
    /// that a module keeps ([`crate::FormPackage::lines_from`]), under the number the official form
    /// prints ([`kernel::FormLine::printed`]).
    pub fn at<F: kernel::Form>(tag: &str, line: &kernel::FormLine<F>, label: &str) -> Self {
        // The line number as printed on the official form (J0103509: «1», while the code is «01»).
        FieldSpec::new(tag, line.printed(), label)
    }

    /// The description of the line with the typed tag `tag` of a form structure
    /// (`FieldSpec::of(forms::J0200126::R11GB, "1.1", "…")`, [`crate::forms`]).
    pub fn of<T>(tag: Tag<T>, line: &str, label: &str) -> Self {
        FieldSpec::new(tag.name(), line, label)
    }

    /// A column of a table on the official form: its graph and name.
    /// [`crate::blank::TableSpec::column`] puts it into its table.
    pub fn column(tag: &str, graph: &str, label: &str) -> Self {
        FieldSpec {
            place: Place::Column {
                table: String::new(),
                graph: graph.to_string(),
            },
            ..FieldSpec::new(tag, "", label)
        }
    }

    /// Puts the line in graph `graph` of the official form (the name of the graph comes from
    /// [`crate::FormPackage::graphs`]). A column already has its graph.
    pub fn graph(mut self, graph: &str) -> Self {
        if let Place::Line { graph: g, .. } = &mut self.place {
            *g = Some(graph.to_string());
        }
        self
    }

    /// The module report the value of the line comes from (`{report, params}`).
    pub fn source(mut self, report: &str, params: serde_json::Value) -> Self {
        self.source = Some(crate::package::ReportSource {
            report: report.to_string(),
            params,
        });
        self
    }

    pub fn ty(mut self, ty: FieldType) -> Self {
        self.ty = Some(ty);
        self
    }

    pub fn keep_zero(mut self) -> Self {
        self.keep_zero = true;
        self
    }

    /// Required by the note `note` in the documents where any of the fields `tags` is filled
    /// (графа 3 of a line when графа 2 or графа 4 of the line is).
    pub fn required_with(mut self, tags: &[&str], note: &str) -> Self {
        self.required = Some(Required {
            note: note.to_string(),
            when: Some(RequiredWhen(tags.iter().map(ToString::to_string).collect())),
            conditional: true,
        });
        self
    }

    /// The code of the line (a column has none).
    pub fn line(&self) -> Option<&str> {
        match &self.place {
            Place::Line { line, .. } => Some(line),
            Place::Column { .. } => None,
        }
    }

    /// The graph of the line or the column.
    pub fn graph_code(&self) -> Option<&str> {
        match &self.place {
            Place::Line { graph, .. } => graph.as_deref(),
            Place::Column { graph, .. } => Some(graph),
        }
    }

    /// The table of a column.
    pub fn table(&self) -> Option<&str> {
        match &self.place {
            Place::Line { .. } => None,
            Place::Column { table, .. } => Some(table),
        }
    }

    /// The place on the official form, for messages: «рядок 1.1», «рядок 1, графа 4», «таблиця 1.1,
    /// графа 5».
    pub fn place_text(&self) -> String {
        match &self.place {
            Place::Line { line, graph: None } => format!("рядок {line}"),
            Place::Line {
                line,
                graph: Some(g),
            } => format!("рядок {line}, графа {g}"),
            Place::Column { table, graph } => format!("таблиця {table}, графа {graph}"),
        }
    }

    /// The place code for [`Issue::line`]: the line, or `графа N` for a column.
    pub fn issue_line(&self) -> String {
        match &self.place {
            Place::Line { line, graph: None } => line.clone(),
            Place::Line {
                line,
                graph: Some(g),
            } => format!("{line}, гр. {g}"),
            Place::Column { table, graph } => format!("табл. {table}, гр. {graph}"),
        }
    }
}

/// Severity of a problem: errors block the export, warnings are shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformSeverity")]
pub enum Severity {
    Error,
    Warning,
}

/// Where a problem was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
#[schemars(rename = "RegformIssueSource")]
pub enum IssueSource {
    /// Form data: a value that does not fit its field, or a missing detail.
    Data,
    /// Arithmetic or cross-form control of the package.
    Check,
    /// XSD validation of the generated file.
    Xsd,
}

/// A problem with a form, with a message for the accountant. Code outside this crate cannot build
/// it with a literal (`#[non_exhaustive]`), so a warning comes only from a catalogue notice
/// ([`Issue::notice`]) or from the finding of a rule (`Filled::filing`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[non_exhaustive]
#[serde(rename_all = "camelCase")]
#[schemars(rename = "RegformIssue")]
pub struct Issue {
    pub severity: Severity,
    pub source: IssueSource,
    /// Form code the problem belongs to.
    pub form: String,
    /// XSD tag of the field, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// `ROWNUM` of a table cell.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub row: Option<String>,
    /// Line code of the paper form.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    pub message: String,
    /// A warning the accountant must confirm before the export (`regforms.export` with
    /// `confirmed: true`): the package may be filed, but the program does not do so without
    /// confirmation (a VAT return that does not match the books).
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub confirm: bool,
    /// The notice catalogue code of a remark made from a notice ([`Issue::notice`]), or the rule
    /// code of a finding at the filing gate; `None` for a data or XSD error (every warning has a
    /// code).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    /// The object the remark is about, built from the link of its notice («Стать не задано» leads
    /// to the individual's card); the client opens it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub link: Option<engine::Link>,
}

impl Issue {
    pub fn error(source: IssueSource, form: &str, message: impl Into<String>) -> Self {
        Issue::of(Severity::Error, source, form, message)
    }

    /// A remark of the severity `severity` of the package `form`, without a code.
    pub(crate) fn of(
        severity: Severity,
        source: IssueSource,
        form: &str,
        message: impl Into<String>,
    ) -> Self {
        Issue {
            severity,
            source,
            form: form.to_string(),
            field: None,
            row: None,
            line: None,
            message: message.into(),
            confirm: false,
            code: None,
            link: None,
        }
    }

    /// A remark of the package `form` made from a catalogue notice. It takes the code of the
    /// notice, and the kind of the notice sets the severity: a rule error blocks the export, a
    /// notice to confirm is a warning that the export asks to confirm ([`Issue::confirm`]), and the
    /// rest are warnings.
    pub fn notice(form: &str, n: engine::notice::Notice) -> Self {
        use engine::notice::NoticeKind;
        let kind = n.kind();
        let code = Some(n.code().to_string());
        let field = n.field().map(str::to_string);
        let link = n.linked().cloned();
        let message = n.message().to_string();
        let issue = match kind {
            NoticeKind::Error => Issue::error(IssueSource::Check, form, message),
            NoticeKind::Confirm { .. } => Issue {
                confirm: true,
                ..Issue::of(Severity::Warning, IssueSource::Check, form, message)
            },
            NoticeKind::Info | NoticeKind::Warning => {
                Issue::of(Severity::Warning, IssueSource::Check, form, message)
            }
        };
        Issue {
            code,
            field,
            link,
            ..issue
        }
    }

    pub fn at(mut self, field: &str) -> Self {
        self.field = Some(field.to_string());
        self
    }

    pub fn row(mut self, row: Option<String>) -> Self {
        self.row = row;
        self
    }

    pub fn is_error(&self) -> bool {
        self.severity == Severity::Error
    }
}

/// «Поле R11GB (рядок 1.1 «Операції за основною ставкою»)».
pub fn field_title(tag: &str, row: Option<u32>, spec: Option<&FieldSpec>) -> String {
    let mut s = format!("Поле {tag}");
    if let Some(r) = row {
        s.push_str(&format!(", рядок таблиці {r}"));
    }
    if let Some(spec) = spec {
        s.push_str(&format!(" ({} «{}»)", spec.place_text(), spec.label));
    }
    s
}

/// Names of the body fields of a form in XSD order.
pub fn body_tags(schema: &Schema) -> Vec<String> {
    slots(schema, "DECLARBODY")
        .map(|s| s.iter().map(|s| s.decl.name.clone()).collect())
        // saturate: a schema without DECLARBODY has no body fields to order
        .unwrap_or_default()
}

/// The XSD tag `tag` is a field of the body.
pub fn has_body_tag(schema: &Schema, tag: &str) -> bool {
    schema
        .decl_at(&["DECLAR", "DECLARBODY"])
        .and_then(|b| schema.child_decl(b, tag))
        .is_some()
}

/// The effective type of a body field.
pub fn field_type(schema: &Schema, decl: &ElementDecl, spec: Option<&FieldSpec>) -> FieldType {
    if let Some(t) = spec.and_then(|s| s.ty) {
        return t;
    }
    FieldType::from(FieldKind::of_element(schema, decl))
}

/// The effective type of every body field that `data` fills (single fields and table columns), used
/// to display the values: a code typed as text in the XSD (a code of the classifier of professions
/// «2132.2», the КВЕД «62.01») is not a sum, though it looks like one. Tags that the schema does
/// not have are left out.
pub fn field_types(
    schema: &Schema,
    data: &FormData,
    specs: &[FieldSpec],
) -> BTreeMap<String, FieldType> {
    let Ok(body) = slots(schema, "DECLARBODY") else {
        return BTreeMap::new();
    };
    data.values
        .keys()
        .chain(data.rows.keys())
        .filter_map(|tag| {
            let slot = body.iter().find(|s| &s.decl.name == tag)?;
            let spec = specs.iter().find(|s| &s.tag == tag);
            Some((tag.clone(), field_type(schema, slot.decl, spec)))
        })
        .collect()
}

fn text_value(
    form: &str,
    title: &str,
    text: &str,
    issues: &mut Vec<Issue>,
    tag: &str,
    row: Option<u32>,
) -> Option<String> {
    match cp1251::prepare(text) {
        Ok(t) => Some(values::escape(&t)),
        Err(bad) => {
            let chars: Vec<String> = bad.iter().map(cp1251::Unencodable::describe).collect();
            issues.push(
                Issue::error(
                    IssueSource::Data,
                    form,
                    format!(
                        "{title}: {} не можна записати в кодуванні windows-1251 — замініть у вихідних даних",
                        chars.join(", ")
                    ),
                )
                .at(tag)
                .row(row.map(|r| r.to_string())),
            );
            None
        }
    }
}

fn element(out: &mut String, tag: &str, attrs: &str, value: &str) {
    out.push('<');
    out.push_str(tag);
    out.push_str(attrs);
    out.push('>');
    out.push_str(value);
    out.push_str("</");
    out.push_str(tag);
    out.push('>');
}

/// An element of a DPS file header (`DECLARHEAD`, `common_types.xsd`; наказ № 729, `DECLARHEAD`)
/// that the program fills: the XSD fixes the form code, and the rest comes from [`Head`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HeadElement {
    Tin,
    /// `C_DOC`, `C_DOC_SUB`, `C_DOC_VER`: the fixed values of the XSD.
    FormCode,
    CDocType,
    CDocCnt,
    CReg,
    CRaj,
    PeriodMonth,
    PeriodType,
    PeriodYear,
    CStiOrig,
    CDocStan,
    DFill,
    Software,
    LinkedDocs,
}

impl HeadElement {
    /// The element for a tag; `None` for a header tag the program does not fill.
    fn parse(tag: &str) -> Option<HeadElement> {
        Some(match tag {
            "TIN" => HeadElement::Tin,
            "C_DOC" | "C_DOC_SUB" | "C_DOC_VER" => HeadElement::FormCode,
            "C_DOC_TYPE" => HeadElement::CDocType,
            "C_DOC_CNT" => HeadElement::CDocCnt,
            "C_REG" => HeadElement::CReg,
            "C_RAJ" => HeadElement::CRaj,
            "PERIOD_MONTH" => HeadElement::PeriodMonth,
            "PERIOD_TYPE" => HeadElement::PeriodType,
            "PERIOD_YEAR" => HeadElement::PeriodYear,
            "C_STI_ORIG" => HeadElement::CStiOrig,
            "C_DOC_STAN" => HeadElement::CDocStan,
            "D_FILL" => HeadElement::DFill,
            "SOFTWARE" => HeadElement::Software,
            "LINKED_DOCS" => HeadElement::LinkedDocs,
            _ => return None,
        })
    }
}

fn render_head(schema: &Schema, head: &Head, out: &mut String, issues: &mut Vec<Issue>) {
    let code = schema.code.as_str();
    // Derzhstat writes the territory codes zero-padded: «значення елемента C_REG, доповненого зліва
    // нулями до 2 знаків», C_RAJ — до 3 знаків (п. 2, приклад п. 15 формату)
    let stat = crate::schemas::format_of(code) == XmlFormat::Derzhstat;
    let slots = match slots(schema, "DECLARHEAD") {
        Ok(s) => s,
        Err(e) => {
            issues.push(Issue::error(IssueSource::Data, code, e));
            return;
        }
    };
    out.push_str("<DECLARHEAD>");
    for slot in slots {
        let name = slot.decl.name.as_str();
        let v: Option<String> = match HeadElement::parse(name) {
            Some(HeadElement::Tin) => Some(head.tin.clone()),
            Some(HeadElement::FormCode) => slot.decl.fixed.clone(),
            Some(HeadElement::CDocType) => Some(head.c_doc_type.to_string()),
            Some(HeadElement::CDocCnt) => Some(head.c_doc_cnt.to_string()),
            Some(HeadElement::CReg) if stat => Some(format!("{:02}", head.c_reg)),
            Some(HeadElement::CRaj) if stat => Some(format!("{:03}", head.c_raj)),
            Some(HeadElement::CReg) => Some(head.c_reg.to_string()),
            Some(HeadElement::CRaj) => Some(head.c_raj.to_string()),
            Some(HeadElement::PeriodMonth) => Some(head.period.end().month().to_string()),
            Some(HeadElement::PeriodType) => Some(head.period.kind().code().to_string()),
            Some(HeadElement::PeriodYear) => Some(head.period.year_of().get().to_string()),
            Some(HeadElement::CStiOrig) => Some(head.c_sti_orig.to_string()),
            Some(HeadElement::CDocStan) => Some(head.state.code().to_string()),
            Some(HeadElement::DFill) => Some(head.d_fill.format("%d%m%Y").to_string()),
            Some(HeadElement::Software) => head
                .software
                .as_ref()
                .and_then(|s| text_value(code, "Поле SOFTWARE", s, issues, "SOFTWARE", None)),
            Some(HeadElement::LinkedDocs) => {
                if !head.linked.is_empty() {
                    out.push_str("<LINKED_DOCS>");
                    for l in &head.linked {
                        // saturate: a linked form without an embedded schema has no fixed values of its head (the link keeps its code)
                        let target = crate::schemas::schema(&l.code).ok();
                        let fx = |f: &str| {
                            target
                                .as_ref()
                                .and_then(|s| s.head_fixed(f).map(str::to_string))
                                // saturate: a linked form without an embedded schema has no fixed values of its head (the link keeps its code)
                                .unwrap_or_default()
                        };
                        out.push_str(&format!("<DOC NUM=\"{}\" TYPE=\"{}\">", l.num, l.link_type));
                        element(out, "C_DOC", "", &fx("C_DOC"));
                        element(out, "C_DOC_SUB", "", &fx("C_DOC_SUB"));
                        element(out, "C_DOC_VER", "", &fx("C_DOC_VER"));
                        element(out, "C_DOC_TYPE", "", &l.c_doc_type.to_string());
                        element(out, "C_DOC_CNT", "", &l.c_doc_cnt.to_string());
                        element(out, "C_DOC_STAN", "", &l.c_doc_stan.to_string());
                        element(out, "FILENAME", "", &values::escape(&l.file_name));
                        out.push_str("</DOC>");
                    }
                    out.push_str("</LINKED_DOCS>");
                }
                continue;
            }
            None => {
                if slot.required {
                    issues.push(Issue::error(
                        IssueSource::Data,
                        code,
                        format!("XSD {code}: невідоме обов'язкове поле заголовка {name}"),
                    ));
                }
                None
            }
        };
        if let Some(v) = v {
            element(out, name, "", &v);
        }
    }
    out.push_str("</DECLARHEAD>");
}

/// Serializes one document. Returns the XML text (Unicode; [`cp1251::encode`] gives the file
/// bytes) or the problems that prevent writing it. `specs` describe fields for messages and
/// override types.
pub fn render(
    schema: &Schema,
    head: &Head,
    data: &FormData,
    specs: &[FieldSpec],
) -> Result<String, Vec<Issue>> {
    let code = schema.code.as_str();
    // A zero of a Derzhstat report is written («Якщо значення показника дорівнює нулю, то воно
    // записується як 0 або 0.00», п. 14 формату): the module sets only the lines it fills.
    let write_zeros = crate::schemas::format_of(code) == XmlFormat::Derzhstat;
    let mut issues = Vec::new();
    let body = match slots(schema, "DECLARBODY") {
        Ok(s) => s,
        Err(e) => {
            return Err(vec![Issue::error(
                IssueSource::Data,
                code,
                format!("XSD {code}: {e}"),
            )]);
        }
    };
    // Every tag of the data must exist in the schema.
    let tags: std::collections::BTreeSet<&String> =
        data.values.keys().chain(data.rows.keys()).collect();
    for tag in tags {
        match body.iter().find(|s| &s.decl.name == tag) {
            None => issues.push(
                Issue::error(
                    IssueSource::Data,
                    code,
                    format!("Поле {tag} не передбачене формою {code} (XSD)"),
                )
                .at(tag),
            ),
            Some(slot) => {
                let is_rows = data.rows.contains_key(tag);
                if slot.column && !is_rows {
                    issues.push(
                        Issue::error(
                            IssueSource::Data,
                            code,
                            format!("Поле {tag} — колонка таблиці: заповнюйте його в рядках"),
                        )
                        .at(tag),
                    );
                } else if !slot.column && is_rows {
                    issues.push(
                        Issue::error(
                            IssueSource::Data,
                            code,
                            format!(
                                "Поле {tag} не є колонкою таблиці: рядки для нього не заповнюються"
                            ),
                        )
                        .at(tag),
                    );
                }
            }
        }
    }
    if let Some((tag, _)) = data.rows.iter().find(|(_, r)| r.contains_key(&0)) {
        issues.push(
            Issue::error(
                IssueSource::Data,
                code,
                format!("Поле {tag}: номери рядків таблиці починаються з 1"),
            )
            .at(tag),
        );
    }
    let mut out = String::with_capacity(2048);
    out.push_str("<?xml version=\"1.0\" encoding=\"windows-1251\"?>");
    out.push_str(&format!(
        "<DECLAR xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:noNamespaceSchemaLocation=\"{code}.xsd\">"
    ));
    render_head(schema, head, &mut out, &mut issues);
    out.push_str("<DECLARBODY>");
    for slot in &body {
        let tag = slot.decl.name.as_str();
        let spec = specs.iter().find(|s| s.tag == tag);
        let ty = field_type(schema, slot.decl, spec);
        let mut write = |value: &FieldValue, row: Option<u32>, out: &mut String| {
            let title = field_title(tag, row, spec);
            match values::format(value, ty) {
                Ok(Some(s)) => {
                    let s = if ty == FieldType::Text {
                        match text_value(code, &title, &s, &mut issues, tag, row) {
                            Some(s) => s,
                            None => return,
                        }
                    } else {
                        values::escape(&s)
                    };
                    // saturate: a field outside a table has no ROWNUM attribute
                    let attrs = row.map(|r| format!(" ROWNUM=\"{r}\"")).unwrap_or_default();
                    element(out, tag, &attrs, &s);
                }
                Ok(None) => {}
                Err(p) => issues.push(
                    Issue::error(IssueSource::Data, code, format!("{title}: {}", p.0))
                        .at(tag)
                        .row(row.map(|r| r.to_string())),
                ),
            }
        };
        if slot.column {
            if let Some(rows) = data.rows.get(tag) {
                for (r, v) in rows {
                    write(v, Some(*r), &mut out);
                }
            }
        } else if let Some(v) = data.values.get(tag) {
            // A field the official form requires is written even when it is zero.
            let skip_zero = !write_zeros
                && ty.is_amount()
                && values::is_zero(v)
                && !slot.required
                && crate::forms::blank_required(code, tag).is_none()
                && !spec.is_some_and(|s| s.keep_zero);
            if !skip_zero {
                write(v, None, &mut out);
            }
        }
    }
    out.push_str("</DECLARBODY></DECLAR>");
    if issues.is_empty() {
        Ok(out)
    } else {
        Err(issues)
    }
}

#[cfg(test)]
mod field_types_tests {
    use super::*;

    /// In Д5, the code of the classifier of professions (графа 14, `KOD_KPColumn`) is text; the
    /// sums of 4ДФ are in kopecks; dates are dates.
    #[test]
    fn the_types_of_the_values_follow_the_xsd() {
        let d5 = crate::schemas::schema("J0510511").expect("XSD Д5");
        let mut data = FormData::new("J0510511");
        data.cell("T1RXXXXG14S", 1, "2132.2")
            .cell(
                "T1RXXXXG101D",
                1,
                NaiveDate::from_ymd_opt(2026, 11, 16).unwrap(),
            )
            .cell("T1RXXXXG7", 1, 1i64)
            .cell("UNKNOWN", 1, "x");
        let types = field_types(&d5, &data, &[]);
        assert_eq!(types.get("T1RXXXXG14S"), Some(&FieldType::Text));
        assert_eq!(types.get("T1RXXXXG101D"), Some(&FieldType::Date));
        assert!(!types.contains_key("UNKNOWN"));
        let df = crate::schemas::schema("J0510411").expect("XSD 4ДФ");
        let mut data = FormData::new("J0510411");
        data.cell("T1RXXXXG03A", 1, "100.00")
            .cell("T1RXXXXG02", 1, "3000000381");
        let types = field_types(&df, &data, &[]);
        assert_eq!(types.get("T1RXXXXG03A"), Some(&FieldType::Kop));
        assert!(matches!(
            types.get("T1RXXXXG02"),
            Some(FieldType::Text | FieldType::Integer)
        ));
    }
}
