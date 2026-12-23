//! The side of a document entered «на підставі».
//!
//! The side of a document (the employee of a row, the counterparty, the contract) names whom the
//! settlements are kept with and whose tax is computed. A reference to the base document may drive
//! the accounting (the debt of an act being paid off, the VAT rate of an invoice taken for an
//! advance, the first event a tax invoice covers) only while the side of the document is the side
//! of its base: the data of analytical accounts are identical to the synthetic ones (Закон
//! № 996-XIV ст. 9 ч. 3), the settlements with employees are kept for each employee (Інструкція
//! № 291, рахунок 66), and a wrong bank or cash document is corrected by a storno and a new
//! document, not by putting another payee into the same record (Положення № 88 п. 4.8, 4.9).
//!
//! So the module declares the side of its type once ([`DocumentTypeMeta::base_side`]): «the field
//! `counterparty` holds the counterparty of the base». For a column of a table part, it applies to
//! the rows that refer to the base ([`BaseSide::row_ref`]). The engine checks it on every save and
//! posting ([`errors`]: a 1001 error on the field, which says what to do instead). For a document
//! that describes the very operation of its base (a tax invoice of a sale, a payment of an act:
//! [`BaseSide::fixed`]), it also shows the field read-only while the document has that base
//! ([`states`]). An ordinary edit that keeps the same side is allowed as before.
//!
//! The server may derive a side from another field of the form: a read-only field with
//! [`FieldMeta::fill_from`] links or [`FieldMeta::computed_from`] (the performer of an act is the
//! employee of its contract; the withholdings of a vacation are of its employee). The accountant
//! changes such a side through that field. So both the read-only state with its hint and the 1001
//! error also go on that field ([`edited_through`]), in the document and in its base: before
//! saving, the accountant sees which field cannot be changed, and the error appears under the field
//! they changed.
//!
//! The rule does not depend on a developer remembering it: every type with a «на підставі» source
//! decides for each source either on a side ([`BaseSide`]) or, explicitly and with the reason, that
//! the base only fills the document ([`BaseSideNone`], [`DocumentTypeMeta::base_side_none`]). A
//! source without a decision fails `App::build` ([`decision_errors`]).

use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::{DocumentTypeMeta, FieldMeta};
use crate::platform::meta::capabilities::{Capability, OptionalSource};
use crate::platform::meta::field_states::{FieldState, FieldStates, narrow};
use kernel::Id;
use std::collections::HashMap;

/// What to do instead: the ending of every message of the rule. The party to an obligation itself
/// changes only through a separate document (a succession, an assignment of a claim, a transfer of
/// a debt: «система повинна дозволяти спеціальні сценарії»; ЦКУ ст. 104, 512, 520), after which the
/// documents of the new party are entered under its own contract.
const WHAT_TO_DO: &str = "Документ з іншою стороною введіть окремо, без підстави; помилково проведений документ скасуйте («Скасувати проведення» або «Позначити на вилучення»). Якщо сторону зобов'язання замінено (правонаступництво, відступлення права вимоги, переведення боргу), спершу оформіть заміну сторони окремим документом";

/// The default message. `{field}`: the label of the field; `{base}`: the title of the base;
/// `{expected}`: the side of the base; `{value}`: the value entered.
const DEFAULT_MESSAGE: &str = "Документ введено на підставі «{base}», де «{field}» — «{expected}»: поки підстава є, сторону документа не змінюють";

/// The hint under a [`BaseSide::fixed`] field.
const FIXED_HINT: &str = "Береться з документа-підстави «{base}»: поки підстава є, не змінюється";

/// The hint under the field from which a [`BaseSide::fixed`] side is derived ([`edited_through`]).
/// `{side}`: the label of the side.
const FIXED_SOURCE_HINT: &str = "З цього поля береться «{side}» — сторона документа-підстави «{base}»: поки підстава є, не змінюється";

/// The side of a document entered «на підставі» ([`DocumentTypeMeta::base_side`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseSide {
    /// The document field: a header field, or a column of [`BaseSide::table`].
    pub field: String,
    /// The table part that has the column [`BaseSide::field`] (`None` for a header field).
    pub table: Option<String>,
    /// The column of the row that refers to a document: the rule applies to the rows whose
    /// reference is the base or blank (`None`: to every row).
    pub row_ref: Option<String>,
    /// The header field of the base that holds its side (the same name by default), or the column
    /// in [`BaseSide::base_table`].
    pub base_field: String,
    /// The table part of the base whose column [`BaseSide::base_field`] lists its sides (the
    /// employees of a payroll); the value must be one of them ([`BaseSide::base_column`]).
    pub base_table: Option<String>,
    /// The base types the rule applies to, by code or capability (empty: every base).
    pub sources: Vec<OptionalSource>,
    /// The document describes the operation of its base, so the field is read-only while the
    /// document has that base (`fieldStates`).
    pub fixed: bool,
    /// The message of the error ([`DEFAULT_MESSAGE`] when `None`), with the same placeholders.
    pub message: Option<String>,
}

impl BaseSide {
    /// The header field `field` holds the field of the base with the same name.
    pub fn header(field: impl AsRef<str>) -> Self {
        let field = field.as_ref();
        BaseSide {
            field: field.to_string(),
            table: None,
            row_ref: None,
            base_field: field.to_string(),
            base_table: None,
            sources: Vec::new(),
            fixed: false,
            message: None,
        }
    }

    /// The column `field` of the table part `table` holds the field of the base with the same name
    /// (in every row, or in the rows of [`BaseSide::row_ref`]).
    pub fn column(table: impl AsRef<str>, field: impl AsRef<str>) -> Self {
        BaseSide {
            table: Some(table.as_ref().to_string()),
            ..BaseSide::header(field)
        }
    }

    /// The header field of the base that holds its side.
    pub fn base_field(mut self, field: impl AsRef<str>) -> Self {
        self.base_field = field.as_ref().to_string();
        self
    }

    /// The sides of the base are the values of the column `field` in its table part `table` (the
    /// employees an accrual pays); the value of the document must be one of them.
    pub fn base_column(mut self, table: impl AsRef<str>, field: impl AsRef<str>) -> Self {
        self.base_table = Some(table.as_ref().to_string());
        self.base_field = field.as_ref().to_string();
        self
    }

    /// Only the rows whose column `column` refers to the base, or is blank.
    pub fn row_ref(mut self, column: impl AsRef<str>) -> Self {
        self.row_ref = Some(column.as_ref().to_string());
        self
    }

    /// Only the bases of these types.
    pub fn of(mut self, types: &[&str]) -> Self {
        self.sources
            .extend(types.iter().map(|t| OptionalSource::Type(t.to_string())));
        self
    }

    /// Only the bases whose type declares the capability.
    pub fn of_capability(mut self, cap: impl Into<Capability>) -> Self {
        self.sources.push(OptionalSource::Capability(cap.into()));
        self
    }

    /// The document describes the operation of its base: read-only while the document has that
    /// base.
    pub fn fixed(mut self) -> Self {
        self.fixed = true;
        self
    }

    /// The error message (placeholders `{field}`, `{base}`, `{expected}`, `{value}`); the engine
    /// appends what to do instead.
    pub fn message(mut self, text: &str) -> Self {
        self.message = Some(text.to_string());
        self
    }

    /// Whether the rule applies to a base of `doc_type`.
    fn applies(&self, ctx: &ReadCtx<'_>, doc_type: &str) -> bool {
        self.applies_in(ctx.app(), doc_type)
    }

    /// Whether the rule applies to a base of `doc_type` in the application `app`.
    pub fn applies_in(&self, app: &crate::App, doc_type: &str) -> bool {
        self.sources.is_empty()
            || self.sources.iter().any(|s| match s {
                OptionalSource::Type(t) => t == doc_type,
                OptionalSource::Capability(c) => app.document_has(doc_type, c.clone()),
            })
    }

    /// The side of the base: its header field, or the distinct values of the column in its table
    /// part (empty: the base has no side, so nothing is checked).
    ///
    /// The deal party of the base (`base_field` `counterparty`, a header field) is found by its
    /// role (`party.settles`): a base of another module, chosen by a capability, names that field
    /// as its metadata say, not necessarily `counterparty`.
    fn expected(&self, app: &crate::App, base: &Document) -> Result<Vec<String>> {
        Ok(match &self.base_table {
            None if self.base_field == crate::meta::party::DEAL_PARTY_FIELD => {
                crate::document::party::deal_party(app, base)?
                    .into_iter()
                    .collect()
            }
            None => {
                let label = app.doc_field_label(&base.doc_type, None, &self.base_field);
                base.header
                    .opt_text_of(&self.base_field, &label)?
                    .into_iter()
                    .collect()
            }
            Some(t) => {
                let label = app.doc_field_label(&base.doc_type, Some(t), &self.base_field);
                let mut out: Vec<String> = Vec::new();
                for r in base.rows(t) {
                    if let Some(v) = r.opt_text_of(&self.base_field, &label)?
                        && !out.contains(&v)
                    {
                        out.push(v);
                    }
                }
                out
            }
        })
    }

    /// Whether a row is bound to the base: its reference is the base or blank.
    fn binds(&self, meta: &DocumentTypeMeta, row: &Row, base: &Id) -> Result<bool> {
        Ok(match &self.row_ref {
            None => true,
            Some(c) => row
                .opt_text_of(c, &field_label(meta, self.table.as_deref(), c))?
                .is_none_or(|v| v == base.to_string()),
        })
    }

    /// Whether a row refers to the base explicitly (a [`BaseSide::fixed`] column is read-only
    /// there; a blank reference leaves the row free to be filled).
    fn refers(&self, meta: &DocumentTypeMeta, row: &Row, base: &Id) -> Result<bool> {
        Ok(match &self.row_ref {
            None => true,
            Some(c) => row
                .opt_text_of(c, &field_label(meta, self.table.as_deref(), c))?
                .is_some_and(|v| v == base.to_string()),
        })
    }

    /// Whether the side is derived from other fields of the document `meta` ([`edited_through`]):
    /// the recalculation sets it, so it is checked again after it.
    pub fn derived(&self, meta: &DocumentTypeMeta) -> bool {
        !edited_through(meta, self.table.as_deref(), &self.field).is_empty()
    }

    /// The label of the field in the document metadata.
    fn label(&self, meta: &DocumentTypeMeta) -> String {
        field_label(meta, self.table.as_deref(), &self.field)
    }
}

/// The fields of a form of `meta`: the header fields (`table` is `None`) or the columns of a table
/// part.
fn form_fields<'m>(meta: &'m DocumentTypeMeta, table: Option<&str>) -> &'m [FieldMeta] {
    match table {
        None => meta.fields.as_slice(),
        Some(t) => meta
            .tables
            .iter()
            .find(|x| x.name == t)
            .map(|x| x.fields.as_slice())
            // saturate: a document without the table has no fields of it
            .unwrap_or_default(),
    }
}

/// A field the accountant changes a side through ([`edited_through`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Source {
    /// The table part of the field (`None` for a header field).
    table: Option<String>,
    name: String,
    /// A column in the same row as the side; otherwise a column in every row of [`Source::table`]
    /// (the withholdings of a payroll come from all its accruals).
    same_row: bool,
}

impl Source {
    /// The paths of the field for `fieldStates` (`table/i/field` for a column); `row` is the row of
    /// the side.
    fn state_paths(&self, doc: &Document, row: Option<usize>) -> Vec<String> {
        match (&self.table, self.same_row) {
            (None, _) => vec![self.name.clone()],
            (Some(t), true) => row
                .map(|i| format!("{t}/{i}/{}", self.name))
                .into_iter()
                .collect(),
            (Some(t), false) => (0..doc.rows(t).len())
                .map(|i| format!("{t}/{i}/{}", self.name))
                .collect(),
        }
    }

    /// The path of an error under the field: `table[i].field` in the row of the side, or the table
    /// part itself when the field is taken from every row.
    fn error_path(&self, row: Option<usize>) -> String {
        match (&self.table, self.same_row, row) {
            (None, _, _) => self.name.clone(),
            (Some(t), true, Some(i)) => format!("{t}[{i}].{}", self.name),
            (Some(t), _, _) => t.clone(),
        }
    }

    /// Whether the value of the field differs between two versions of a document.
    fn changed(&self, old: &Document, new: &Document) -> bool {
        match &self.table {
            None => old.header.get(&self.name) != new.header.get(&self.name),
            Some(t) => {
                let values = |d: &Document| -> Vec<Option<serde_json::Value>> {
                    d.rows(t)
                        .iter()
                        .map(|r| r.get(&self.name).cloned())
                        .collect()
                };
                values(old) != values(new)
            }
        }
    }

    /// The label of the column alone (`Працівник`).
    fn plain_label(&self, meta: &DocumentTypeMeta) -> String {
        field_label(meta, self.table.as_deref(), &self.name)
    }

    /// The label for a message: «Договір»; for a column of another table part, «Працівник» (таблиця
    /// «Нарахування»).
    fn label(&self, meta: &DocumentTypeMeta, side_table: Option<&str>) -> String {
        let plain = format!("«{}»", self.plain_label(meta));
        match &self.table {
            Some(t) if !(self.same_row && side_table == Some(t.as_str())) => {
                let table = meta
                    .tables
                    .iter()
                    .find(|x| &x.name == t)
                    .map(|x| x.label.clone())
                    .unwrap_or_else(|| t.clone());
                format!("{plain} (таблиця «{table}»)")
            }
            _ => plain,
        }
    }
}

/// The fields that the side `field` of a form of `meta` is derived from
/// ([`FieldMeta::derived_from`]: a read-only field that the server fills or computes from them,
/// such as the performer of an act from its contract or the withholdings of a vacation from its
/// employee). The accountant changes the side through them, so they carry its read-only state and
/// its errors. A source that is itself derived is followed back to the field the accountant edits.
/// Empty: the side is changed in its own field.
fn edited_through(meta: &DocumentTypeMeta, table: Option<&str>, field: &str) -> Vec<Source> {
    resolve(meta, table, field, 0)
}

fn resolve(meta: &DocumentTypeMeta, table: Option<&str>, field: &str, depth: u8) -> Vec<Source> {
    let fields = form_fields(meta, table);
    let Some(f) = fields.iter().find(|f| f.name == field) else {
        return Vec::new();
    };
    if !f.read_only {
        return Vec::new();
    }
    let column = |t: &str, c: &str| Source {
        same_row: table == Some(t),
        table: Some(t.to_string()),
        name: c.to_string(),
    };
    let header = |c: &str| Source {
        table: None,
        name: c.to_string(),
        same_row: false,
    };
    // `fill_from`: a field of the same row first (as the choice links read it), else the
    // header; `computed_from`: a header field, or `table.column`
    let fill = f.fill_from.iter().map(|l| {
        if table.is_some() && fields.iter().any(|c| c.name == l.field) {
            // saturate: guarded just above: table is Some on this branch
            column(table.unwrap_or_default(), &l.field)
        } else {
            header(&l.field)
        }
    });
    let computed = f.computed_from.iter().map(|n| match n.split_once('.') {
        Some((t, c)) => column(t, c),
        None => header(n),
    });
    let mut out: Vec<Source> = Vec::new();
    for src in fill.chain(computed) {
        if src.table.as_deref() == table && src.name == field {
            continue;
        }
        let further = if depth < 4 {
            resolve(meta, src.table.as_deref(), &src.name, depth + 1)
        } else {
            Vec::new()
        };
        if further.is_empty() {
            if !out.contains(&src) {
                out.push(src);
            }
            continue;
        }
        for mut next in further {
            // A source taken from every row of a table and derived within its own row: its sources
            // are taken from every row too.
            if src.table.is_some() && !src.same_row && next.table == src.table {
                next.same_row = false;
            }
            if !out.contains(&next) {
                out.push(next);
            }
        }
    }
    out
}

/// The «… не змінюють» phrase of the mirror rule, for the fields the accountant changed (`sources`)
/// instead of the side `label`: «Договір» не змінюють — з цього поля береться «Виконавець».
fn sources_text(
    meta: &DocumentTypeMeta,
    side_table: Option<&str>,
    sources: &[Source],
    label: &str,
) -> String {
    let names = sources
        .iter()
        .map(|s| s.label(meta, side_table))
        .collect::<Vec<_>>()
        .join(", ");
    if sources.iter().all(|s| s.plain_label(meta) == label) {
        format!("{names} не змінюють")
    } else {
        format!("{names} не змінюють — з цього поля береться «{label}»")
    }
}

/// The explicit decision that a base only fills the document
/// ([`DocumentTypeMeta::base_side_none`]): the accounting, the print forms and the lookups read the
/// side and the document's own reference fields, never its base, so a side different from that of
/// the base is simply a different, consistent operation. Without [`BaseSideNone::of`] /
/// [`BaseSideNone::of_capability`] the decision covers every source of the type that no
/// [`BaseSide`] covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseSideNone {
    /// Why the base only fills the document (what reads the side instead), for whoever reads the
    /// code next; required.
    pub reason: String,
    /// The base types the decision covers, by code or capability (empty: every base without a
    /// [`BaseSide`]).
    pub sources: Vec<OptionalSource>,
}

impl BaseSideNone {
    /// The base only fills the document; `reason` says why.
    pub fn because(reason: &str) -> Self {
        BaseSideNone {
            reason: reason.to_string(),
            sources: Vec::new(),
        }
    }

    /// Only the bases of these types.
    pub fn of(mut self, types: &[&str]) -> Self {
        self.sources
            .extend(types.iter().map(|t| OptionalSource::Type(t.to_string())));
        self
    }

    /// Only the bases whose type declares the capability.
    pub fn of_capability(mut self, cap: impl Into<Capability>) -> Self {
        self.sources.push(OptionalSource::Capability(cap.into()));
        self
    }
}

impl From<&str> for BaseSideNone {
    fn from(reason: &str) -> Self {
        BaseSideNone::because(reason)
    }
}

/// Whether a source list (empty: every type) accepts a base of `doc_type` whose capabilities are
/// `caps` (the registered types of the build).
fn takes(
    sources: &[OptionalSource],
    doc_type: &str,
    caps: &HashMap<String, Vec<Capability>>,
) -> bool {
    sources.is_empty()
        || sources.iter().any(|s| match s {
            OptionalSource::Type(t) => t == doc_type,
            OptionalSource::Capability(c) => caps.get(doc_type).is_some_and(|v| v.contains(c)),
        })
}

/// The errors in the side decisions of a document type (`App::build`, after the optional sources
/// are resolved; `caps`: the capabilities of every registered document type). Every source in
/// `based_on` must be covered by either a [`BaseSide`] or a [`BaseSideNone`], not both, and every
/// [`BaseSideNone`] must give its reason.
pub(crate) fn decision_errors(
    meta: &DocumentTypeMeta,
    caps: &HashMap<String, Vec<Capability>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for n in &meta.base_side_none {
        if n.reason.trim().is_empty() {
            out.push(format!(
                "document `{}`: `.base_side_none(…)` without a reason — write why the base only fills the document: what reads the side instead of the base",
                meta.code
            ));
        }
    }
    for src in &meta.based_on {
        let side = meta.base_sides.iter().any(|s| takes(&s.sources, src, caps));
        // A blanket decision covers the sources without a side; a decision for named sources must
        // not contradict a side of the same source.
        let named = meta
            .base_side_none
            .iter()
            .any(|n| !n.sources.is_empty() && takes(&n.sources, src, caps));
        let blanket = meta.base_side_none.iter().any(|n| n.sources.is_empty());
        if side && named {
            out.push(format!(
                "document `{}`: the base `{src}` has both `.base_side(…)` and `.base_side_none(…)` — keep one: the side when the accounting, a print form or a lookup reads the base, otherwise «only fills»",
                meta.code
            ));
        } else if !side && !named && !blanket {
            out.push(format!(
                "document `{}` is entered «на підставі» `{src}` without a decision on its side: declare `.base_side(BaseSide::…)` if the accounting, a print form or a lookup reads the base, or `.base_side_none(\"<why the base only fills the document>\")` if it does not",
                meta.code
            ));
        }
    }
    out
}

/// The base of a document whose type declares a side; `None` if there is no base or no rule.
fn base_of(ctx: &ReadCtx<'_>, meta: &DocumentTypeMeta, doc: &Document) -> Result<Option<Document>> {
    if meta.base_sides.is_empty() {
        return Ok(None);
    }
    match &doc.based_on {
        Some(id) => ctx.document_opt(id),
        None => Ok(None),
    }
}

/// The side of the base for a message (placed inside «…»): one value, or a list of its first three
/// followed by «… (ще N)».
fn expected_repr(ctx: &ReadCtx<'_>, expected: &[String]) -> Result<String> {
    let mut names = Vec::new();
    for v in expected.iter().take(3) {
        names.push(ctx.repr(v)?);
    }
    if expected.len() > 3 {
        names.push(format!("… (ще {})", expected.len() - 3));
    }
    Ok(names.join("», «"))
}

fn fill(text: &str, field: &str, base: &str, expected: &str, value: &str) -> String {
    text.replace("{field}", field)
        .replace("{base}", base)
        .replace("{expected}", expected)
        .replace("{value}", value)
}

/// The side rule errors of a document (1001, on the field; the rows of a table part are prefixed
/// «<таблиця>, рядок N»): the side differs from the side of its base. A blank value in the document
/// or in the base is not checked here (the required fields report it).
pub fn errors(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    let Some(base) = base_of(ctx, meta, doc)? else {
        return Ok(out);
    };
    let mut title: Option<String> = None;
    for s in meta
        .base_sides
        .iter()
        .filter(|s| s.applies(ctx, &base.doc_type))
    {
        let expected = s.expected(ctx.app(), &base)?;
        if expected.is_empty() {
            continue;
        }
        let mut message = |value: &str| -> Result<String> {
            let base_title = match &title {
                Some(t) => t.clone(),
                None => {
                    let t = ctx
                        .document_title(&base.id)?
                        .unwrap_or_else(|| base.number.clone());
                    title = Some(t.clone());
                    t
                }
            };
            let text = fill(
                // saturate: a rule without its own message takes the default one
                s.message.as_deref().unwrap_or(DEFAULT_MESSAGE),
                &s.label(meta),
                &base_title,
                &expected_repr(ctx, &expected)?,
                &ctx.repr(value)?,
            );
            Ok(format!("{text}. {WHAT_TO_DO}"))
        };
        // A side derived from other fields: the error is under the fields the accountant changes.
        let through = edited_through(meta, s.table.as_deref(), &s.field);
        match &s.table {
            None => {
                if let Some(v) = doc
                    .header
                    .opt_text_of(&s.field, &field_label(meta, None, &s.field))?
                    && !expected.contains(&v)
                {
                    let text = message(&v)?;
                    if through.is_empty() {
                        out.push(FieldError::new(&s.field, text));
                    } else {
                        for src in &through {
                            out.push(FieldError::new(src.error_path(None), text.clone()));
                        }
                    }
                }
            }
            Some(t) => {
                let table_label = meta
                    .tables
                    .iter()
                    .find(|x| &x.name == t)
                    .map(|x| x.label.clone())
                    .unwrap_or_else(|| t.clone());
                let label = field_label(meta, Some(t), &s.field);
                for (i, row) in doc.rows(t).iter().enumerate() {
                    if !s.binds(meta, row, &base.id)? {
                        continue;
                    }
                    if let Some(v) = row.opt_text_of(&s.field, &label)?
                        && !expected.contains(&v)
                    {
                        let text = format!("{table_label}, рядок {}: {}", i + 1, message(&v)?);
                        if through.is_empty() {
                            out.push(FieldError::new(format!("{t}[{i}].{}", s.field), text));
                        } else {
                            for src in &through {
                                out.push(FieldError::new(src.error_path(Some(i)), text.clone()));
                            }
                        }
                    }
                }
            }
        }
    }
    Ok(out)
}

/// `fieldStates` of the [`BaseSide::fixed`] fields of a document with a base: read-only, with the
/// base named in the hint (for a column, in the rows that refer to the base). If the side is
/// derived from other fields, those get the same state ([`edited_through`]).
pub fn states(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
    out: &mut FieldStates,
) -> Result<()> {
    if !meta.base_sides.iter().any(|s| s.fixed) {
        return Ok(());
    }
    let Some(base) = base_of(ctx, meta, doc)? else {
        return Ok(());
    };
    let title = ctx
        .document_title(&base.id)?
        .unwrap_or_else(|| base.number.clone());
    let hint = FIXED_HINT.replace("{base}", &title);
    for s in meta
        .base_sides
        .iter()
        .filter(|s| s.fixed && s.applies(ctx, &base.doc_type))
    {
        if s.expected(ctx.app(), &base)?.is_empty() {
            continue;
        }
        let through = edited_through(meta, s.table.as_deref(), &s.field);
        let source_hint = FIXED_SOURCE_HINT
            .replace("{side}", &s.label(meta))
            .replace("{base}", &title);
        match &s.table {
            None => {
                narrow(
                    out,
                    s.field.clone(),
                    FieldState::read_only().with_hint(&hint),
                );
                for path in through.iter().flat_map(|src| src.state_paths(doc, None)) {
                    narrow(out, path, FieldState::read_only().with_hint(&source_hint));
                }
            }
            Some(t) => {
                for (i, row) in doc.rows(t).iter().enumerate() {
                    if s.refers(meta, row, &base.id)? {
                        narrow(
                            out,
                            format!("{t}/{i}/{}", s.field),
                            FieldState::read_only().with_hint(&hint),
                        );
                        for path in through.iter().flat_map(|src| src.state_paths(doc, Some(i))) {
                            narrow(out, path, FieldState::read_only().with_hint(&source_hint));
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

/// The mirror rule: a base keeps its side while documents entered on it rely on it. The result is
/// the rules of other types that apply to a base of `doc_type`, as (dependent type, rule) pairs.
/// Empty for most types, and then nothing is read.
fn rules_on(ctx: &ReadCtx<'_>, doc_type: &str) -> Vec<(String, BaseSide)> {
    let mut out = Vec::new();
    for m in ctx.app().document_metas() {
        for s in m.base_sides.iter().filter(|s| s.applies(ctx, doc_type)) {
            out.push((m.code.clone(), s.clone()));
        }
    }
    out
}

/// The posted documents (not marked for deletion) entered «на підставі» `base` whose type declares
/// one of `rules`. Drafts are excluded, because posting them checks the side again ([`errors`]).
fn dependents(ctx: &ReadCtx<'_>, base: &Id, rules: &[(String, BaseSide)]) -> Result<Vec<Document>> {
    Ok(ctx
        .documents_based_on(base)?
        .into_iter()
        .filter(|d| {
            d.is_posted() && !d.deletion_mark && rules.iter().any(|(t, _)| t == &d.doc_type)
        })
        .collect())
}

/// The titles of the dependent documents for a message: the first three and «… (ще N)».
fn titles(ctx: &ReadCtx<'_>, docs: &[Document]) -> Result<String> {
    let mut names = Vec::new();
    for d in docs.iter().take(3) {
        names.push(format!(
            "«{}»",
            ctx.document_title(&d.id)?
                .unwrap_or_else(|| d.number.clone())
        ));
    }
    if docs.len() > 3 {
        names.push(format!("… (ще {})", docs.len() - 3));
    }
    Ok(names.join(", "))
}

/// The label of a header field or of a column of a table part of `meta`.
fn field_label(meta: &DocumentTypeMeta, table: Option<&str>, field: &str) -> String {
    meta.field_label(table, field)
}

/// The sides of the base `base` that the `relying` documents hold under the rules for the base side
/// `key` (the same `base_table` / `base_field`): their header field, or the column in their rows
/// bound to the base. For a payment on a payroll, these are the employees it pays, not every
/// employee of the payroll.
fn relied(
    ctx: &ReadCtx<'_>,
    rules: &[(String, BaseSide)],
    key: &BaseSide,
    base: &Id,
    relying: &[Document],
) -> Result<Vec<String>> {
    let mut out: Vec<String> = Vec::new();
    for d in relying {
        for (_, r) in rules.iter().filter(|(t, r)| {
            t == &d.doc_type && r.base_table == key.base_table && r.base_field == key.base_field
        }) {
            let Some(meta) = ctx.app().document_meta(&d.doc_type) else {
                return Err(crate::error::Error::internal(format!(
                    "тип документа «{}» не зареєстровано",
                    d.doc_type
                )));
            };
            let label = field_label(meta, r.table.as_deref(), &r.field);
            let values: Vec<String> = match &r.table {
                None => d
                    .header
                    .opt_text_of(&r.field, &label)?
                    .into_iter()
                    .collect(),
                Some(t) => {
                    let mut values = Vec::new();
                    for row in d.rows(t) {
                        if r.binds(meta, row, base)?
                            && let Some(v) = row.opt_text_of(&r.field, &label)?
                        {
                            values.push(v);
                        }
                    }
                    values
                }
            };
            for v in values {
                if !out.contains(&v) {
                    out.push(v);
                }
            }
        }
    }
    Ok(out)
}

/// The errors of the mirror rule when a base is saved (1001 on the field). While posted documents
/// entered on it declare a side of it ([`DocumentTypeMeta::base_side`] of their type), the side of
/// the base does not change: a header field keeps its value, and a column of
/// [`BaseSide::base_column`] keeps every value it had (a new one may be added). If the side is
/// derived from other fields ([`edited_through`]: the performer of an act from its contract), the
/// error goes under whichever of them changed, or under the side itself if none did (the value of
/// the source changed elsewhere). `old` is the stored version, `new` the recalculated one being
/// saved.
pub fn reverse_errors(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    old: &Document,
    new: &Document,
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    let rules = rules_on(ctx, &new.doc_type);
    if rules.is_empty() {
        return Ok(out);
    }
    let mut seen: Vec<(Option<String>, String)> = Vec::new();
    let mut deps: Option<Vec<Document>> = None;
    for (_, s) in &rules {
        let key = (s.base_table.clone(), s.base_field.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let before = s.expected(ctx.app(), old)?;
        let after = s.expected(ctx.app(), new)?;
        let lost: Vec<&String> = before.iter().filter(|v| !after.contains(v)).collect();
        if lost.is_empty() {
            continue;
        }
        if deps.is_none() {
            deps = Some(dependents(ctx, &new.id, &rules)?);
        }
        let relying: Vec<Document> = deps
            .as_ref()
            .map(|d| {
                d.iter()
                    .filter(|d| {
                        rules.iter().any(|(t, r)| {
                            t == &d.doc_type
                                && r.base_table == s.base_table
                                && r.base_field == s.base_field
                        })
                    })
                    .cloned()
                    .collect()
            })
            // saturate: a document without the table has no rows
            .unwrap_or_default();
        // Only a side the posted documents hold: an employee of a payroll whom no payment on it
        // pays may still be removed.
        let held = relied(ctx, &rules, s, &new.id, &relying)?;
        let lost: Vec<String> = lost
            .into_iter()
            .filter(|v| held.contains(v))
            .cloned()
            .collect();
        if lost.is_empty() {
            continue;
        }
        let label = field_label(meta, s.base_table.as_deref(), &s.base_field);
        let changed: Vec<Source> = edited_through(meta, s.base_table.as_deref(), &s.base_field)
            .into_iter()
            .filter(|src| src.changed(old, new))
            .collect();
        let side = if changed.is_empty() {
            format!("«{label}» не змінюють")
        } else {
            sources_text(meta, s.base_table.as_deref(), &changed, &label)
        };
        let text = format!(
            "На підставі цього документа введено {}, і їхня сторона — «{}»: поки вони проведені, {side}. Спершу скасуйте їх проведення або позначте на вилучення, або введіть документ з іншою стороною окремо",
            titles(ctx, &relying)?,
            expected_repr(ctx, &lost)?,
        );
        let mut paths: Vec<String> = Vec::new();
        for path in changed.iter().map(|c| c.error_path(None)) {
            if !paths.contains(&path) {
                paths.push(path);
            }
        }
        if paths.is_empty() {
            paths.push(match &s.base_table {
                None => s.base_field.clone(),
                Some(t) => t.clone(),
            });
        }
        for path in paths {
            out.push(FieldError::new(path, text.clone()));
        }
    }
    Ok(out)
}

/// `fieldStates` of the mirror rule: a header field that holds the side of posted documents entered
/// on this one is read-only, and the hint names them. For a side derived from other fields, the
/// fields that the accountant changes it through are read-only ([`edited_through`]: the contract of
/// an act, whose performer is the side; the employee of a vacation, the employees of the accruals
/// of a payroll, whose withholdings list the sides of [`BaseSide::base_column`]).
pub fn reverse_states(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
    out: &mut FieldStates,
) -> Result<()> {
    let rules = rules_on(ctx, &doc.doc_type);
    if rules.is_empty() {
        return Ok(());
    }
    let deps = dependents(ctx, &doc.id, &rules)?;
    let mut done: Vec<(Option<String>, String)> = Vec::new();
    for (_, s) in &rules {
        let key = (s.base_table.clone(), s.base_field.clone());
        if done.contains(&key) {
            continue;
        }
        done.push(key);
        let relying: Vec<Document> = deps
            .iter()
            .filter(|d| {
                rules.iter().any(|(t, r)| {
                    t == &d.doc_type && r.base_table == s.base_table && r.base_field == s.base_field
                })
            })
            .cloned()
            .collect();
        if relying.is_empty() {
            continue;
        }
        let names = titles(ctx, &relying)?;
        let hint = format!(
            "На підставі цього документа введено {names}: поки вони проведені, поле не змінюється"
        );
        // The side itself is a header field (a column of the base lists several sides; its fields
        // are read-only already because the table is computed).
        if s.base_table.is_none() {
            narrow(
                out,
                s.base_field.clone(),
                FieldState::read_only().with_hint(&hint),
            );
        }
        // A column of the base: its sources in every row.
        let through: Vec<Source> = edited_through(meta, s.base_table.as_deref(), &s.base_field)
            .into_iter()
            .map(|mut src| {
                src.same_row &= s.base_table.is_none();
                src
            })
            .collect();
        let label = field_label(meta, s.base_table.as_deref(), &s.base_field);
        let held = relied(ctx, &rules, s, &doc.id, &relying)?;
        for src in &through {
            let source_hint = if src.plain_label(meta) == label {
                hint.clone()
            } else {
                format!("{hint} — з нього береться «{label}», сторона цих документів")
            };
            let mut paths = src.state_paths(doc, None);
            // For a column in every row (the accruals hold the employees of the withholdings), only
            // the rows with the sides the documents hold become read-only, or all rows if the
            // column holds only other values.
            if let Some(t) = src.table.as_deref().filter(|_| !src.same_row) {
                let mut rows: Vec<usize> = Vec::new();
                let label = field_label(meta, Some(t), &src.name);
                for (i, r) in doc.rows(t).iter().enumerate() {
                    if r.opt_text_of(&src.name, &label)?
                        .is_some_and(|v| held.contains(&v))
                    {
                        rows.push(i);
                    }
                }
                if !rows.is_empty() {
                    paths = rows
                        .into_iter()
                        .map(|i| format!("{t}/{i}/{}", src.name))
                        .collect();
                }
            }
            for path in paths {
                narrow(out, path, FieldState::read_only().with_hint(&source_hint));
            }
        }
    }
    Ok(())
}

/// The metadata errors of the side rules of a document type (`App::build`): the field and the row
/// reference must exist in the document; every [`FieldMeta::computed_from`] must name a field of
/// the document and belong to a read-only field.
pub(crate) fn meta_errors(meta: &DocumentTypeMeta) -> Vec<String> {
    let mut out = Vec::new();
    let forms = std::iter::once(meta.fields.as_slice())
        .chain(meta.tables.iter().map(|t| t.fields.as_slice()));
    for fields in forms {
        for f in fields.iter().filter(|f| !f.computed_from.is_empty()) {
            if !f.read_only {
                out.push(format!(
                    "document `{}`: `{}` is computed from other fields (`computed_from`) but not read-only",
                    meta.code, f.name
                ));
            }
            for name in &f.computed_from {
                let known = match name.split_once('.') {
                    Some((t, c)) => form_fields(meta, Some(t)).iter().any(|x| x.name == c),
                    None => meta.fields.iter().any(|x| &x.name == name),
                };
                if !known {
                    out.push(format!(
                        "document `{}`: `{}` is computed from the unknown field `{name}`",
                        meta.code, f.name
                    ));
                }
            }
        }
    }
    for s in &meta.base_sides {
        if s.fixed && s.base_table.is_some() {
            out.push(format!(
                "document `{}`: a fixed base side of the column `{}` of the base — the base lists several sides, which one to show is unknown",
                meta.code, s.base_field
            ));
        }
        let fields = match &s.table {
            None => Some(meta.fields.as_slice()),
            Some(t) => meta
                .tables
                .iter()
                .find(|x| &x.name == t)
                .map(|x| x.fields.as_slice()),
        };
        let Some(fields) = fields else {
            out.push(format!(
                "document `{}`: base side of unknown table `{}`",
                meta.code,
                // saturate: a rule of the header has no table (an empty name in the message)
                s.table.as_deref().unwrap_or("")
            ));
            continue;
        };
        for name in std::iter::once(&s.field).chain(s.row_ref.iter()) {
            if !fields.iter().any(|f| &f.name == name) {
                out.push(format!(
                    "document `{}`: base side of unknown field `{name}`",
                    meta.code
                ));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use crate::app::{AppBuilder, Module};
    use crate::document::MovementSet;
    use crate::meta::DocumentTypeMeta;
    use crate::platform::meta::base_side::{BaseSide, BaseSideNone};
    use crate::platform::meta::capabilities::Capability;
    use crate::testing::FnDocument;

    const PAID: Capability = Capability::new("TEST_PAID");

    /// A module of the source types and of one type `t_pay` entered «на підставі» them, as
    /// `pay` declares it.
    struct M(fn(DocumentTypeMeta) -> DocumentTypeMeta);

    fn doc(meta: DocumentTypeMeta) -> FnDocument {
        FnDocument::new(meta, |_, _| Ok(MovementSet::new()))
    }

    impl Module for M {
        fn manifest(&self) -> crate::platform::manifest::Manifest {
            crate::platform::manifest::Manifest::new("m", "m")
                .applies_to_all("тестова реєстрація")
                .version("0.1.0")
                .of_tests()
        }
        fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
            let mut app = m.app().core();
            app.document(doc(DocumentTypeMeta::new(
                "t_bill",
                "Рахунок",
                "Рахунки",
                "",
            )
            .capability(PAID)));
            app.document(doc(DocumentTypeMeta::new("t_report", "Звіт", "Звіти", "")));
            app.document(doc((self.0)(
                DocumentTypeMeta::new("t_pay", "Оплата", "Оплати", "")
                    .field(crate::meta::FieldMeta::reference(
                        "counterparty",
                        "Контрагент",
                        "counterparty",
                    ))
                    .based_on(&["t_report"])
                    .based_on_capability(PAID)
                    // The date decision is not what these tests check.
                    .base_date(crate::platform::meta::base_date::BaseDate::may_precede(
                        "the test bases only fill the payment",
                    )),
            )));
        }
    }

    /// The error of `App::build` for the declaration `pay`, or `None` when it builds.
    fn build(pay: fn(DocumentTypeMeta) -> DocumentTypeMeta) -> Option<String> {
        match AppBuilder::new().module(M(pay)).build() {
            Err(e) => Some(e.to_string()),
            Ok(_) => None,
        }
    }

    #[test]
    fn a_source_without_a_side_decision_fails_the_build() {
        let err = build(|m| m).expect("must fail");
        for src in ["t_report", "t_bill"] {
            assert!(
                err.contains(&format!(
                    "document `t_pay` is entered «на підставі» `{src}` without a decision on its side: declare `.base_side(BaseSide::…)` if the accounting, a print form or a lookup reads the base, or `.base_side_none(\"<why the base only fills the document>\")` if it does not"
                )),
                "{err}"
            );
        }
    }

    #[test]
    fn a_side_of_one_source_leaves_the_other_undecided() {
        let err = build(|m| m.base_side(BaseSide::header("counterparty").of_capability(PAID)))
            .expect("must fail");
        assert!(
            err.contains("«на підставі» `t_report` without a decision"),
            "{err}"
        );
        assert!(!err.contains("`t_bill` without a decision"), "{err}");
    }

    #[test]
    fn a_side_and_a_blanket_only_fills_decide_every_source() {
        assert_eq!(
            build(|m| m
                .base_side(BaseSide::header("counterparty").of_capability(PAID))
                .base_side_none(
                    "the report only fills the employee; the payment is booked by its own fields"
                )),
            None
        );
        assert_eq!(
            build(|m| m.base_side_none("both bases only fill the header")),
            None
        );
    }

    #[test]
    fn a_named_only_fills_decision_covers_its_sources_only() {
        let err = build(|m| m.base_side_none(BaseSideNone::because("fills").of(&["t_report"])))
            .expect("must fail");
        assert!(err.contains("`t_bill` without a decision"), "{err}");
        assert!(!err.contains("`t_report` without a decision"), "{err}");
        assert_eq!(
            build(|m| m
                .base_side_none(BaseSideNone::because("fills").of(&["t_report"]))
                .base_side_none(BaseSideNone::because("fills").of_capability(PAID))),
            None
        );
    }

    #[test]
    fn an_only_fills_decision_needs_a_reason() {
        let err = build(|m| m.base_side_none("  ")).expect("must fail");
        assert!(
            err.contains("document `t_pay`: `.base_side_none(…)` without a reason"),
            "{err}"
        );
    }

    #[test]
    fn a_side_and_an_only_fills_decision_of_one_source_contradict() {
        let err = build(|m| {
            m.base_side(BaseSide::header("counterparty").of_capability(PAID))
                .base_side_none(BaseSideNone::because("fills").of(&["t_bill", "t_report"]))
        })
        .expect("must fail");
        assert!(
            err.contains("document `t_pay`: the base `t_bill` has both `.base_side(…)` and `.base_side_none(…)`"),
            "{err}"
        );
        assert!(!err.contains("`t_report` has both"), "{err}");
    }
}
