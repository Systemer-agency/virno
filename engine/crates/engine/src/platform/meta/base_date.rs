//! The date of a document entered «на підставі».
//!
//! A primary document records an operation that took place (Закон № 996-XIV ст. 1, ст. 9 ч. 1), in
//! the period in which it took place (ст. 9 ч. 5). Two kinds of documents are entered «на
//! підставі»:
//!
//! - a document that **consumes** what its base accrued: a payment of an act, of an accrual, a
//!   vacation or a dismissal; a return of a sale or of a receipt; an adjustment of a tax invoice;
//!   the results of an inventory count. Before the date of the base there is nothing to consume (no
//!   fee accrued, no goods sold), so such a document is never dated before its base
//!   ([`BaseDate::consumes`]): the engine rejects it on every save and posting ([`errors`]: a 1001
//!   error on «Дата», or on the reference of a row that names another base), shows the bound under
//!   «Дата» ([`states`]), keeps the base from moving past it ([`reverse_errors`]), and the rule
//!   `engine.base_date_not_before` finds data saved before the rule existed;
//! - a document that **may precede** its base ([`BaseDate::may_precede`]): a payment of an invoice
//!   or of a sale dated before them is a legal advance, which the settlements kept by dates set off
//!   against the debt on the date of the base; or a document that the base only fills.
//!
//! The rule does not depend on a developer remembering it: every type with a «на підставі» source
//! decides for each source which of the two it is, with the reason ([`decision_errors`],
//! `App::build`), as it does for the side of the document ([`super::base_side`]).

use crate::ctx::ReadCtx;
use crate::document::{DocFilter, DocStatus, Document};
use crate::error::{FieldError, Result};
use crate::fields::Fields;
use crate::meta::{DocumentTypeMeta, FieldKind, RefKind};
use crate::platform::meta::capabilities::{Capability, OptionalSource};
use crate::platform::meta::field_states::{FieldState, FieldStates, narrow};
use chrono::NaiveDate;
use kernel::Id;
use std::collections::HashMap;

/// The default message of [`BaseDate::consumes`]. `{base}`: the title of the base («Акт … від
/// 30.11.2026»); `{baseDate}`: its date; `{bound}`: the earliest date the document may have (the
/// date of the base, or the working day before it, [`BaseDate::from_last_workday`]); `{date}`: the
/// date of the document; `{reason}`: what the document consumes.
const DEFAULT_MESSAGE: &str = "Документ введено на підставі «{base}», а його дата {date} — раніша: {reason}. Поставте дату не ранішу за {bound}";

/// The hint under «Дата» of a document that consumes its base: only the bound, which is short
/// enough for the narrow field. With the title of the base («Не раніше дати підстави «Нарахування
/// зарплати НЗ-000009 від 30.09.2026»») it would take five lines in the «Виплата зарплати» column;
/// the base itself is shown in the «Підстава» field of the form.
const DATE_HINT: &str = "Не раніше {baseDate} — дати підстави";

/// The hint under «Дата» when the bound is the working day before the date of the base: the base is
/// dated on a day off, and a pay day on a day off moves to the working day before (ст. 115 ч. 2
/// КЗпП).
const WORKDAY_HINT: &str = "Не раніше {bound}: підстава від {baseDate} — вихідний";

/// The production calendar by which the date rule shifts the date of a base
/// ([`BaseDate::from_last_workday`]). It is a port (`app.provide::<dyn WorkCalendar>(…)`) of the
/// module that keeps the calendar (holidays, martial law). There is one provider: a second one is a
/// `build` error (D08) rather than a silent replacement of the first. Without a provider every
/// weekday is a working day.
#[engine_macros::scoped]
pub trait WorkCalendar: Send + Sync {
    /// Whether `day` is a working day (the calendar reads only: [`PostingReads`]).
    fn is_working_day(&self, r: &dyn crate::posting::BoundedReads, day: NaiveDate) -> Result<bool>;
}

/// The calendar is a platform extension point, `Optional`: without it there is no «production
/// calendar» concept and every weekday is a working day; a second calendar is D08.
// surface: The calendar is a point of the platform
impl crate::platform::app::Point for dyn WorkCalendar {
    type Item = dyn WorkCalendar;
    type Arity = crate::platform::app::Optional;
    const NAME: &'static str = "work_calendar";

    // The contributor runs on behalf of its own module (the guard of the module tables).
    fn scoped(
        item: std::sync::Arc<dyn WorkCalendar>,
        scope: crate::platform::acting::ModuleScope,
    ) -> std::sync::Arc<dyn WorkCalendar> {
        std::sync::Arc::new(scope.wrap(item))
    }
}

impl<T: WorkCalendar + 'static> crate::platform::app::Accepts<T> for dyn WorkCalendar {
    fn item(value: T) -> std::sync::Arc<dyn WorkCalendar> {
        std::sync::Arc::new(value)
    }
}

/// `d`, or the nearest working day before it according to `working` (ч. 2 ст. 115 КЗпП: a pay day
/// that falls on a day off moves to the working day before it). This is the single rule for pay
/// days: it gives the bound of a payout «на підставі» ([`BaseDate::from_last_workday`]), the latest
/// salary day (`mod-payroll` `pay_terms`) and the pay day of the demo companies
/// (`demo::DemoDay::PayDay`). A run of days off is never longer than two weeks; beyond that the
/// result is `d` itself.
pub fn working_on_or_before(
    d: NaiveDate,
    working: &mut dyn FnMut(NaiveDate) -> Result<bool>,
) -> Result<NaiveDate> {
    let mut day = d;
    for _ in 0..14 {
        if working(day)? {
            return Ok(day);
        }
        match day.pred_opt() {
            Some(p) => day = p,
            None => break,
        }
    }
    Ok(d)
}

/// Whether `d` is a working day according to the calendar of the build (the port [`WorkCalendar`];
/// without it, every weekday is).
pub fn is_working_day(ctx: &ReadCtx<'_>, d: NaiveDate) -> Result<bool> {
    use chrono::{Datelike, Weekday};
    match ctx.port::<dyn WorkCalendar>() {
        Some(calendar) => calendar.is_working_day(ctx, d),
        None => Ok(!matches!(d.weekday(), Weekday::Sat | Weekday::Sun)),
    }
}

/// Whether a document may be dated before its base.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseDateKind {
    /// The document consumes what the base accrued, so it is not dated before the base.
    Consumes,
    /// The document may precede its base (an advance; the base only fills it).
    MayPrecede,
}

/// The decision on the date of a document entered «на підставі» ([`DocumentTypeMeta::base_date`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BaseDate {
    pub kind: BaseDateKind,
    /// Why. For [`BaseDateKind::Consumes`]: what the document consumes, the `{reason}` of the
    /// message («повертають товари, продані цією реалізацією»). For [`BaseDateKind::MayPrecede`]:
    /// why an earlier date is legal. Required.
    pub reason: String,
    /// The base types the decision covers, by code or capability (empty: every base without another
    /// decision).
    pub sources: Vec<OptionalSource>,
    /// Header fields that reference a document of these sources and that the document also consumes
    /// (the field «Реалізація» of a return): (the field, `true` if the error goes on «Дата» instead
    /// of the field). A base named by such a field is reported once, there.
    pub fields: Vec<(String, bool)>,
    /// Table part columns that reference a document of these sources which a row consumes (the
    /// «Акт» column of a payment row). The error is checked on that column of the row, unless the
    /// document is the base of this one (then it is reported once, on «Дата»).
    pub columns: Vec<(String, String)>,
    /// The message ([`DEFAULT_MESSAGE`] when `None`), with the same placeholders.
    pub message: Option<String>,
    /// The earliest date is the last working day on or before the date of the base
    /// ([`BaseDate::from_last_workday`]), not the date itself.
    pub last_workday: bool,
}

impl BaseDate {
    /// The document consumes what its base accrued, so it is not dated before the base; `reason`
    /// says what it consumes, for the message.
    pub fn consumes(reason: &str) -> Self {
        BaseDate {
            kind: BaseDateKind::Consumes,
            reason: reason.to_string(),
            sources: Vec::new(),
            fields: Vec::new(),
            columns: Vec::new(),
            message: None,
            last_workday: false,
        }
    }

    /// The document may be dated before its base because of `reason` (a legal advance, set off on
    /// the date of the base; the base only fills the document).
    pub fn may_precede(reason: &str) -> Self {
        BaseDate {
            kind: BaseDateKind::MayPrecede,
            ..BaseDate::consumes(reason)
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

    /// The header field `field` references a document the document consumes too: the error is
    /// on the field (where the accountant picks another document).
    pub fn field(mut self, field: &str) -> Self {
        self.fields.push((field.to_string(), false));
        self
    }

    /// Like [`BaseDate::field`], but the error is on «Дата», where the fix usually is: a
    /// declaration or an adjustment is dated by its own event.
    pub fn field_on_date(mut self, field: &str) -> Self {
        self.fields.push((field.to_string(), true));
        self
    }

    /// The column `column` of the table part `table` references a document its row consumes.
    pub fn column(mut self, table: &str, column: &str) -> Self {
        self.columns.push((table.to_string(), column.to_string()));
        self
    }

    /// The message of the error (placeholders `{base}`, `{baseDate}`, `{bound}`, `{date}`,
    /// `{reason}`).
    pub fn message(mut self, text: &str) -> Self {
        self.message = Some(text.to_string());
        self
    }

    /// The document may be dated as early as the last working day on or before the date of its base
    /// (by the production calendar, [`WorkCalendar`]). For example, the wages of a month accrued on
    /// its last calendar day, a Saturday, are paid on the Friday before (ст. 115 ч. 2 КЗпП: a pay
    /// day on a day off moves to the day before).
    pub fn from_last_workday(mut self) -> Self {
        self.last_workday = true;
        self
    }

    /// The earliest date of a document consuming a base dated `base_date`.
    fn bound(&self, ctx: &ReadCtx<'_>, base_date: NaiveDate) -> Result<NaiveDate> {
        if self.last_workday {
            return working_on_or_before(base_date, &mut |day| is_working_day(ctx, day));
        }
        Ok(base_date)
    }

    /// Whether the decision applies to a base of `doc_type`.
    fn applies(&self, ctx: &ReadCtx<'_>, doc_type: &str) -> bool {
        self.sources.is_empty()
            || self.sources.iter().any(|s| match s {
                OptionalSource::Type(t) => t == doc_type,
                OptionalSource::Capability(c) => ctx.app().document_has(doc_type, c.clone()),
            })
    }

    fn text(&self, base: &str, base_date: NaiveDate, bound: NaiveDate, date: NaiveDate) -> String {
        self.message
            .as_deref()
            // saturate: a base date rule without its own message uses the default one
            .unwrap_or(DEFAULT_MESSAGE)
            .replace("{base}", base)
            .replace("{baseDate}", &kernel::format_date_ua(base_date))
            .replace("{bound}", &kernel::format_date_ua(bound))
            .replace("{date}", &kernel::format_date_ua(date))
            .replace("{reason}", &self.reason)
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

/// The errors in the date decisions of a document type (`App::build`, after the optional sources
/// are resolved; `caps`: the capabilities of every registered document type). Every source in
/// `based_on` must have exactly one decision (a named one takes precedence over a blanket one), and
/// every decision must give its reason.
pub(crate) fn decision_errors(
    meta: &DocumentTypeMeta,
    caps: &HashMap<String, Vec<Capability>>,
) -> Vec<String> {
    let mut out = Vec::new();
    for d in &meta.base_dates {
        if d.reason.trim().is_empty() {
            out.push(format!(
                "document `{}`: `.base_date(…)` without a reason — write what the document consumes of its base, or why it may precede it",
                meta.code
            ));
        }
    }
    let blanket = meta
        .base_dates
        .iter()
        .filter(|d| d.sources.is_empty())
        .count();
    if blanket > 1 {
        out.push(format!(
            "document `{}`: more than one `.base_date(…)` for every source — keep one",
            meta.code
        ));
    }
    for src in &meta.based_on {
        let named: Vec<&BaseDate> = meta
            .base_dates
            .iter()
            .filter(|d| !d.sources.is_empty() && takes(&d.sources, src, caps))
            .collect();
        if named.len() > 1 && named.iter().any(|d| d.kind != named[0].kind) {
            out.push(format!(
                "document `{}`: the base `{src}` is both consumed and may be preceded (`.base_date(…)`) — keep one",
                meta.code
            ));
        } else if named.is_empty() && blanket == 0 {
            out.push(format!(
                "document `{}` is entered «на підставі» `{src}` without a decision on its date: declare `.base_date(BaseDate::consumes(\"<what the document consumes of the base>\"))` if it spends what the base accrued (not dated before the base), or `.base_date(BaseDate::may_precede(\"<why an earlier date is legal>\"))`",
                meta.code
            ));
        }
    }
    out
}

/// The metadata errors of the date decisions (`App::build`): their fields and columns must exist
/// and reference documents, and only a consumed base may have them.
pub(crate) fn meta_errors(meta: &DocumentTypeMeta) -> Vec<String> {
    let mut out = Vec::new();
    let is_doc_ref = |f: &crate::meta::FieldMeta| {
        f.kind == FieldKind::Ref && f.ref_kind == Some(RefKind::Document)
    };
    for d in &meta.base_dates {
        if d.kind == BaseDateKind::MayPrecede && (!d.fields.is_empty() || !d.columns.is_empty()) {
            out.push(format!(
                "document `{}`: `.base_date(BaseDate::may_precede(…))` with fields or columns — they name a consumed document",
                meta.code
            ));
        }
        for (name, _) in &d.fields {
            if !meta.fields.iter().any(|f| &f.name == name && is_doc_ref(f)) {
                out.push(format!(
                    "document `{}`: base date of unknown reference field `{name}`",
                    meta.code
                ));
            }
        }
        for (t, c) in &d.columns {
            let ok = meta
                .tables
                .iter()
                .find(|x| &x.name == t)
                .is_some_and(|x| x.fields.iter().any(|f| &f.name == c && is_doc_ref(f)));
            if !ok {
                out.push(format!(
                    "document `{}`: base date of unknown reference column `{t}.{c}`",
                    meta.code
                ));
            }
        }
    }
    out
}

/// The consuming decision that applies to a base of `doc_type` (a named one takes precedence over a
/// blanket one).
fn consumed<'m>(
    ctx: &ReadCtx<'_>,
    meta: &'m DocumentTypeMeta,
    doc_type: &str,
) -> Option<&'m BaseDate> {
    let named = meta
        .base_dates
        .iter()
        .find(|d| !d.sources.is_empty() && d.applies(ctx, doc_type));
    named
        .or_else(|| meta.base_dates.iter().find(|d| d.sources.is_empty()))
        .filter(|d| d.kind == BaseDateKind::Consumes)
}

/// The label of the field `key` in `fields`. The reference fields of a decision are read with it,
/// so a damaged field is named by its label.
fn label_of<'f>(fields: &'f [crate::meta::FieldMeta], key: &'f str) -> &'f str {
    fields
        .iter()
        .find(|x| x.name == key)
        // saturate: a field of a decision is a field of its type (checked when the app is built); without it the key is shown
        .map_or(key, |x| x.label.as_str())
}

/// A document referenced by a field or a column of a consumed decision: (the path of the error,
/// the prefix of the message, the document).
type Consumed = (String, String, Document);

/// The documents that a document consumes (those named by its reference fields and columns, and its
/// base if no field names it), each once and with the decision that applies.
fn consumed_documents<'m>(
    ctx: &ReadCtx<'_>,
    meta: &'m DocumentTypeMeta,
    doc: &Document,
) -> Result<Vec<(Consumed, &'m BaseDate)>> {
    let mut out: Vec<(Consumed, &'m BaseDate)> = Vec::new();
    if !meta
        .base_dates
        .iter()
        .any(|d| d.kind == BaseDateKind::Consumes)
    {
        return Ok(out);
    }
    let mut seen: Vec<Id> = Vec::new();
    let consuming = || {
        meta.base_dates
            .iter()
            .filter(|d| d.kind == BaseDateKind::Consumes)
    };
    for d in consuming() {
        for (f, on_date) in &d.fields {
            if let Some(id) = doc.header.opt_id_of(f, label_of(&meta.fields, f))?
                && !seen.contains(&id)
                && let Some(base) = ctx.document_opt(&id)?
                && d.applies(ctx, &base.doc_type)
            {
                seen.push(id);
                let path = if *on_date { "date" } else { f.as_str() };
                out.push(((path.to_string(), String::new(), base), d));
            }
        }
    }
    if let Some(id) = &doc.based_on
        && !seen.contains(id)
        && let Some(base) = ctx.document_opt(id)?
        && let Some(d) = consumed(ctx, meta, &base.doc_type)
    {
        seen.push(base.id);
        out.push((("date".to_string(), String::new(), base), d));
    }
    for d in consuming() {
        for (t, c) in &d.columns {
            let table = meta.tables.iter().find(|x| &x.name == t);
            let table_label = table.map(|x| x.label.clone()).unwrap_or_else(|| t.clone());
            // saturate: a declared column is a column of its table; without it the key is shown
            let column_label = table.map_or(c.as_str(), |x| label_of(&x.fields, c));
            for (i, row) in doc.rows(t).iter().enumerate() {
                let Some(id) = row.opt_id_of(c, column_label)? else {
                    continue;
                };
                // The base of the document is reported once, on «Дата».
                if doc.based_on == Some(id) && seen.contains(&id) {
                    continue;
                }
                if let Some(base) = ctx.document_opt(&id)?
                    && d.applies(ctx, &base.doc_type)
                {
                    out.push((
                        (
                            format!("{t}[{i}].{c}"),
                            format!("{table_label}, рядок {}: ", i + 1),
                            base,
                        ),
                        d,
                    ));
                }
            }
        }
    }
    Ok(out)
}

/// The errors of the date rule (1001): the document is dated before a document it consumes. The
/// error is on «Дата» for the base, on the field for a document that a reference field names
/// (unless the decision puts it on the date), and on the column of the row for a document that a
/// row references.
pub fn errors(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
) -> Result<Vec<FieldError>> {
    let mut out = Vec::new();
    for ((path, prefix, base), d) in consumed_documents(ctx, meta, doc)? {
        if doc.date >= base.date {
            continue;
        }
        let bound = d.bound(ctx, base.date)?;
        if doc.date >= bound {
            continue;
        }
        let title = ctx
            .document_title(&base.id)?
            .unwrap_or_else(|| base.number.clone());
        out.push(FieldError::new(
            path,
            format!("{prefix}{}", d.text(&title, base.date, bound, doc.date)),
        ));
    }
    Ok(out)
}

/// `fieldStates` of «Дата» of a document that consumes its base: the bound in the hint.
pub fn states(
    ctx: &ReadCtx<'_>,
    meta: &DocumentTypeMeta,
    doc: &Document,
    out: &mut FieldStates,
) -> Result<()> {
    let Some(id) = &doc.based_on else {
        return Ok(());
    };
    if !meta
        .base_dates
        .iter()
        .any(|d| d.kind == BaseDateKind::Consumes)
    {
        return Ok(());
    }
    let Some(base) = ctx.document_opt(id)? else {
        return Ok(());
    };
    let Some(d) = consumed(ctx, meta, &base.doc_type) else {
        return Ok(());
    };
    let bound = d.bound(ctx, base.date)?;
    let hint = if bound == base.date {
        DATE_HINT
    } else {
        WORKDAY_HINT
    }
    .replace("{bound}", &kernel::format_date_ua(bound))
    .replace("{baseDate}", &kernel::format_date_ua(base.date));
    narrow(
        out,
        "date".to_string(),
        FieldState::default().with_hint(hint),
    );
    Ok(())
}

/// The types that consume a base of `doc_type` and how they name it, as (dependent type, decision)
/// pairs. Empty for most types, and then nothing is read.
fn rules_on<'a>(ctx: &'a ReadCtx<'_>, doc_type: &str) -> Vec<(&'a DocumentTypeMeta, BaseDate)> {
    let mut out = Vec::new();
    for m in ctx.app().document_metas() {
        let based = m.based_on.iter().any(|s| s == doc_type);
        for d in m
            .base_dates
            .iter()
            .filter(|d| d.kind == BaseDateKind::Consumes && d.applies(ctx, doc_type))
        {
            if based || !d.fields.is_empty() || !d.columns.is_empty() {
                out.push((m, d.clone()));
            }
        }
    }
    out
}

/// The posted documents (not marked for deletion) that consume `base` and are dated before the
/// bound their decision gives for the date `date` of the base. They are entered on the base, or
/// name it in a reference field or a row; the latter are searched among the documents dated from
/// the old date of the base, `from`, up to `date`.
fn dated_before(
    ctx: &ReadCtx<'_>,
    base: &Document,
    from: NaiveDate,
    date: NaiveDate,
) -> Result<Vec<Document>> {
    let rules = rules_on(ctx, &base.doc_type);
    if rules.is_empty() {
        return Ok(Vec::new());
    }
    let mut out: Vec<Document> = Vec::new();
    let live = |d: &Document| d.is_posted() && !d.deletion_mark && d.date < date;
    for d in ctx.documents_based_on(&base.id)? {
        if live(&d)
            && rules.iter().any(|(m, _)| m.code == d.doc_type)
            && let Some(m) = ctx.app().document_meta(&d.doc_type)
            && let Some(r) = consumed(ctx, m, &base.doc_type)
            && d.date < r.bound(ctx, date)?
        {
            out.push(d);
        }
    }
    let by_ref: Vec<&(&DocumentTypeMeta, BaseDate)> = rules
        .iter()
        .filter(|(_, d)| !d.fields.is_empty() || !d.columns.is_empty())
        .collect();
    if by_ref.is_empty() || from >= date {
        return Ok(out);
    }
    let mut types: Vec<String> = by_ref.iter().map(|(m, _)| m.code.clone()).collect();
    types.dedup();
    let docs = ctx.all_documents(&DocFilter {
        org: Some(base.org),
        types: Some(types),
        status: Some(DocStatus::Posted),
        from: Some(from),
        to: date.pred_opt(),
        include_deleted: Some(false),
        ascending: true,
        ..Default::default()
    })?;
    let key = base.id.to_string();
    for d in docs {
        if !live(&d) || out.iter().any(|x| x.id == d.id) {
            continue;
        }
        let mut names = None;
        for e in by_ref.iter().filter(|(m, _)| m.code == d.doc_type) {
            let (m, r) = (&e.0, &e.1);
            let mut named = false;
            for (f, _) in &r.fields {
                named = named
                    || d.header
                        .opt_text_of(f, &m.field_label(None, f))?
                        .is_some_and(|v| v == key);
            }
            for (t, c) in &r.columns {
                let label = m.field_label(Some(t), c);
                for row in d.rows(t) {
                    named = named || row.opt_text_of(c, &label)?.is_some_and(|v| v == key);
                }
            }
            if named {
                names = Some(e);
                break;
            }
        }
        if let Some((_, r)) = names
            && d.date < r.bound(ctx, date)?
        {
            out.push(d);
        }
    }
    Ok(out)
}

/// The titles of documents for a message: the first three and «… (ще N)».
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

/// The mirror rule when a base is saved (1001 on «Дата»): a base cannot be moved past the posted
/// documents that consume it. `old` is the stored version, `new` the one being saved.
pub fn reverse_errors(
    ctx: &ReadCtx<'_>,
    old: &Document,
    new: &Document,
) -> Result<Vec<FieldError>> {
    if new.date <= old.date {
        return Ok(Vec::new());
    }
    let mut deps = dated_before(ctx, new, old.date, new.date)?;
    if deps.is_empty() {
        return Ok(Vec::new());
    }
    deps.sort_by_key(|d| (d.date, d.seq));
    let latest = deps[0].date;
    Ok(vec![FieldError::new(
        "date",
        format!(
            "Цей документ витрачено документами {}, датованими раніше за {}: документ, що витрачає нараховане підставою, не буває ранішим за неї. Поставте дату не пізнішу за {} або спершу скасуйте їх проведення",
            titles(ctx, &deps)?,
            kernel::format_date_ua(new.date),
            kernel::format_date_ua(latest),
        ),
    )])
}

#[cfg(test)]
mod tests {
    use crate::app::{AppBuilder, Module};
    use crate::document::MovementSet;
    use crate::meta::DocumentTypeMeta;
    use crate::platform::meta::base_date::BaseDate;
    use crate::platform::meta::base_side::BaseSideNone;
    use crate::platform::meta::capabilities::Capability;
    use crate::testing::FnDocument;

    const PAID: Capability = Capability::new("TEST_DATE_PAID");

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
            app.document(doc(DocumentTypeMeta::new("t_act", "Акт", "Акти", "")));
            app.document(doc((self.0)(
                DocumentTypeMeta::new("t_pay", "Оплата", "Оплати", "")
                    .based_on(&["t_act"])
                    .based_on_capability(PAID)
                    .base_side_none(BaseSideNone::because("fills")),
            )));
        }
    }

    fn build(pay: fn(DocumentTypeMeta) -> DocumentTypeMeta) -> Option<String> {
        match AppBuilder::new().module(M(pay)).build() {
            Err(e) => Some(e.to_string()),
            Ok(_) => None,
        }
    }

    #[test]
    fn a_source_without_a_date_decision_fails_the_build() {
        let err = build(|m| m).expect("must fail");
        for src in ["t_act", "t_bill"] {
            assert!(
                err.contains(&format!(
                    "document `t_pay` is entered «на підставі» `{src}` without a decision on its date"
                )),
                "{err}"
            );
        }
    }

    #[test]
    fn a_decision_per_source_or_a_blanket_one_decides_every_source() {
        assert_eq!(
            build(|m| m
                .base_date(BaseDate::consumes("pays the act").of(&["t_act"]))
                .base_date(BaseDate::may_precede("an advance").of_capability(PAID))),
            None
        );
        assert_eq!(
            build(|m| m
                .base_date(BaseDate::consumes("pays the act").of(&["t_act"]))
                .base_date(BaseDate::may_precede("an advance"))),
            None
        );
        let err = build(|m| m.base_date(BaseDate::consumes("pays the act").of(&["t_act"])))
            .expect("must fail");
        assert!(
            err.contains("`t_bill` without a decision on its date"),
            "{err}"
        );
        assert!(
            !err.contains("`t_act` without a decision on its date"),
            "{err}"
        );
    }

    #[test]
    fn a_decision_needs_a_reason_and_no_contradiction() {
        let err = build(|m| m.base_date(BaseDate::consumes(" "))).expect("must fail");
        assert!(err.contains("`.base_date(…)` without a reason"), "{err}");
        let err = build(|m| {
            m.base_date(BaseDate::consumes("pays").of(&["t_act", "t_bill"]))
                .base_date(BaseDate::may_precede("advance").of_capability(PAID))
        })
        .expect("must fail");
        assert!(
            err.contains("the base `t_bill` is both consumed and may be preceded"),
            "{err}"
        );
    }

    #[test]
    fn a_column_must_reference_a_document() {
        let err = build(|m| m.base_date(BaseDate::consumes("pays").column("rows", "act")))
            .expect("must fail");
        assert!(
            err.contains("base date of unknown reference column `rows.act`"),
            "{err}"
        );
    }
}
