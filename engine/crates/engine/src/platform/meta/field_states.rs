//! Field states of an instance: the server decides whether a field is visible, required or
//! read-only. Every method that returns a document or a catalog item (`doc.get`, `doc.new`,
//! `doc.save`, `doc.post`, the form commands, `catalog.get`, `catalog.save` …,
//! [`crate::actions::decorate_document`]) returns
//! `fieldStates: {<path>: {visible?, required?, readOnly?, options?, hint?, explained?}}` for the
//! fields whose state differs from the metadata (the default: visible; `required` and `readOnly` as
//! in [`FieldMeta`]; every value of `enumValues` offered; `hint`: the reason for the state, shown
//! under the field). The path `""` ([`WHOLE_FORM`]) is the state of the whole form: its `hint` is
//! the reason shown once above the form (the closed period, no right to change it).
//!
//! Paths are relative to the form and are the same for documents and catalog items: `counterparty`
//! (a header or card field, also the standard `number`, `date`, `org`, `comment`), `goods/2/qty` (a
//! field of row 2 of a table part, zero-based), `goods` (the whole table part: rows cannot be
//! added, changed or removed). They follow the semantic identifiers of the client
//! (`table:<name>/<row>/field:<name>`) and are the tail of the JSON Pointer in 1001 details
//! (`/tables/goods/2/qty`).
//!
//! Sources, in this order (a later source only adds to an earlier one):
//! 1. `visibleWhen`: `visible: false` while it does not hold;
//! 2. `requiredWhen`: `required: true` while it holds (for a visible field that is not `required`
//!    in the metadata);
//! 3. `readOnlyWhen` (header and card fields): `readOnly: true` while it holds **on the stored
//!    version**. The condition freezes a field of a saved object in a given state, so a new object
//!    has no such fields, and changing the condition field in the same edit does not unfreeze it;
//!    `hint` is [`FieldMeta::read_only_when_hint`], else [`READ_ONLY_WHEN_HINT`]. The number of a
//!    document («Внутрішній №», [`NUMBER`]) is `readOnly` in every form, new or saved: the program
//!    assigns it and the command «Змінити номер» changes it; unlike with `readOnlyWhen`, a save is
//!    not rejected for it (the API and the transfer from BAS write it);
//! 4. no right to change the instance («Форма документа», «Довідник»): the caller lacks the
//!    permission for «Записати» (`EDIT` for a stored object, plus `POST` for a posted document;
//!    `CREATE` for a new one), so every field and every table part is `readOnly`. The text of the
//!    rejection 1007 (the `reason` of `availableActions[id=edit]`,
//!    [`crate::actions::edit_refusal`]) is the `hint` of the whole form (`""`) and of every table
//!    part, and for a catalog item also of «Код» and «Назва», after the states of the module.
//!    Otherwise the closed period applies (`period.lock.set`): a saved document dated on or before
//!    the lock date cannot be saved at all, with the same states and the text of the 1002 error.
//!    Then comes the standard `name` that a filling link gives (`nameFillFrom`): read-only while
//!    the field of the link holds an object, with a note of where the name comes from
//!    (`crate::catalog::name_link_state`);
//! 5. the module's own states ([`crate::document::DocumentType::view`],
//!    [`crate::catalog::CatalogType::field_states`]) for rules that depend on more than the form
//!    (an asset already in use, a declaration filed with ДПС), each with its reason
//!    (`FieldState::read_only().with_hint(…)`);
//! 6. `explained`: the value has an explanation of its calculation in the stored version, set only
//!    while the form is that version unchanged; a column of a table part may have one state for all
//!    its rows, the path `<table>/*/<field>`; a total of the document has the path `total:<key>`,
//!    when the build presents the explanations (the port
//!    [`crate::platform::explain::Explanations`]; without it no state says `explained`).
//!
//! The `options` of an `enum` field are the values offered for this instance: the values whose
//! [`crate::meta::EnumValue::visible`] holds for the profile of its organization (a contract kind
//! of a module the organization does not use is not offered), plus the current and the stored
//! value, which stay readable. `catalog.new` narrows them further by the strict conditions of the
//! picker ([`crate::choice::new_item`]). Saving a **new** value that the profile hides is a 1001
//! error on the field ([`hidden_value_errors`]).
//!
//! A posted document is not read-only by itself: as in BAS, it is changed and reposted (`doc.save`
//! of a posted document reposts it).
//!
//! The server enforces what it publishes: `requiredWhen` gives «Не заповнено поле …» where
//! `required` does (on posting a document and on saving a catalog element), unless the rules of the
//! type have already reported the field (their message is more specific); `readOnlyWhen` rejects a
//! save that changes the frozen value.

use indexmap::IndexMap;
use serde::Serialize;
use serde_json::{Value, json};

use crate::app::AppBuilder;
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::Document;
use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::meta::{Condition, FieldMeta, TableMeta};
use crate::validation::{blank, message, path};

/// The state of one field of an instance (`fieldStates.<path>`). Only the attributes that
/// differ from the metadata are set.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "camelCase")]
// Independent tri-state settings of a form field (None: the rule leaves it as it is), not one
// state.
pub struct FieldState {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub visible: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    /// The values of an `enum` field offered for this instance, in the order of the metadata
    /// (absent: every value of `enumValues`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub options: Option<Vec<String>>,
    /// The values of an `enum` field that are shown but not offered to the caller, each with the
    /// reason (value → the text of the rejection 1007): values that need a permission the caller
    /// lacks ([`crate::meta::EnumValue::requires`], [`super::value_access`]). They are not in
    /// `options`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub disabled_options: Option<IndexMap<String, String>>,
    /// Why the field has this state, for the user (shown under the field): «Змінюється
    /// документом «Податковий статус»» of a field the dated history computes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// The value has an explanation of its calculation in the stored version (the port
    /// `explain::Explanations`); set only by a build that presents the explanations; `false` means
    /// a row without one in a column marked by `<table>/*/<field>`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub explained: Option<bool>,
    /// Why the whole form is read-only (no right to change the object, or the closed period); set
    /// only on [`WHOLE_FORM`] (`fieldStates[""]`). The client shows a separate strip for each cause
    /// (the strip of a missing right differs from that of the closed period); the text is
    /// [`FieldState::hint`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cause: Option<ReadOnlyCause>,
    /// The label of the field for the organization of the instance, if its profile has its own
    /// wording ([`crate::meta::FieldMeta::wordings`]): the client shows it instead of the label
    /// from the metadata.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    /// The hint of the field (the one from the metadata, not [`Self::hint`] under the field) for
    /// the organization of the instance, from the same wording.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub help: Option<String>,
}

/// Why the whole form is read-only (`fieldStates[""].cause`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, schemars::JsonSchema)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReadOnlyCause {
    /// The caller has no right to change the object (the refusal 1007 of «Записати»).
    Access,
    /// The date is in the closed period (the error 1002).
    PeriodLocked,
}

impl FieldState {
    /// `{readOnly: true}`.
    pub fn read_only() -> Self {
        FieldState {
            read_only: Some(true),
            ..FieldState::default()
        }
    }

    /// `{visible: false}`.
    pub fn hidden() -> Self {
        FieldState {
            visible: Some(false),
            ..FieldState::default()
        }
    }

    /// `{required: true}`.
    pub fn required() -> Self {
        FieldState {
            required: Some(true),
            ..FieldState::default()
        }
    }

    /// The same state with the reason shown to the user ([`FieldState::hint`]).
    pub fn with_hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// `{explained: …}`.
    pub fn explained(explained: bool) -> Self {
        FieldState {
            explained: Some(explained),
            ..FieldState::default()
        }
    }

    /// `{options: [...]}`.
    pub fn options(values: Vec<String>) -> Self {
        FieldState {
            options: Some(values),
            ..FieldState::default()
        }
    }

    fn merge(&mut self, other: &FieldState) {
        if other.visible.is_some() {
            self.visible = other.visible;
        }
        if other.required.is_some() {
            self.required = other.required;
        }
        if other.read_only.is_some() {
            self.read_only = other.read_only;
        }
        if other.hint.is_some() {
            self.hint.clone_from(&other.hint);
        }
        if other.explained.is_some() {
            self.explained = other.explained;
        }
        if let Some(d) = &other.disabled_options {
            self.disabled_options
                .get_or_insert_with(IndexMap::new)
                .extend(d.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
        if other.cause.is_some() {
            self.cause = other.cause;
        }
        if other.label.is_some() {
            self.label.clone_from(&other.label);
        }
        if other.help.is_some() {
            self.help.clone_from(&other.help);
        }
        // Two sources of options narrow each other.
        if let Some(o) = &other.options {
            self.options = Some(match self.options.take() {
                Some(mine) => mine.into_iter().filter(|v| o.contains(v)).collect(),
                None => o.clone(),
            });
        }
    }

    fn is_empty(&self) -> bool {
        self.visible.is_none()
            && self.required.is_none()
            && self.read_only.is_none()
            && self.options.is_none()
            && self.disabled_options.is_none()
            && self.hint.is_none()
            && self.explained.is_none()
            && self.cause.is_none()
            && self.label.is_none()
            && self.help.is_none()
    }
}

/// `fieldStates` of an instance: path → state, in the order of the form.
pub type FieldStates = IndexMap<String, FieldState>;

/// The state path of the whole instance (`fieldStates[""]`): the reason that applies to all fields
/// together (the closed period, no right to change it), shown once above the form instead of under
/// each field.
pub const WHOLE_FORM: &str = "";

/// The path of the number of a document (the standard field «Внутрішній №»): read-only in every
/// form of a document ([`document_states`]).
pub const NUMBER: &str = "number";

/// The `hint` of a field frozen by `readOnlyWhen` whose description gives no reason
/// ([`FieldMeta::read_only_when_hint`]).
pub const READ_ONLY_WHEN_HINT: &str = "Поле не змінюється в цьому стані";

fn put(out: &mut FieldStates, path: String, state: FieldState) {
    if state.is_empty() {
        return;
    }
    out.entry(path).or_default().merge(&state);
}

/// Adds `state` to the state of `path` (two `options` narrow each other): the states a use
/// case adds to those of [`catalog_states`] (`catalog.new`, the conditions of the picker).
pub fn narrow(out: &mut FieldStates, path: String, state: FieldState) {
    put(out, path, state);
}

/// The value of a field as a condition reads it: the row's own field (if the table has it), else
/// the header field (the same scope as for `choice` conditions).
fn lookup<'v>(
    row: Option<(&'v Row, &'v [FieldMeta])>,
    header: &'v Row,
) -> impl Fn(&str) -> Option<&'v Value> {
    move |name: &str| match row {
        Some((r, fields)) if fields.iter().any(|f| f.name == name) => r.get(name),
        _ => header.get(name),
    }
}

/// Reads a field of the form for a condition.
type Get<'v> = dyn Fn(&str) -> Option<&'v Value> + 'v;

fn holds(c: &Condition, get: &Get<'_>) -> bool {
    c.holds(get)
}

/// The profiles a form is shown for: the organization of the instance on its date or, for an item
/// of a catalog shared by the organizations in the database (an item, a unit), every organization
/// in the database. A field or a value is shown if it applies to some of them (a database of ФОП
/// non-payers does not see the VAT rate of an item).
pub(crate) struct Profiles(Vec<Box<dyn super::sections::ProfileFacts>>);

impl Profiles {
    /// Whether the condition `when` holds for some of the profiles (`None`: no condition).
    fn admits(&self, when: Option<&super::sections::Visibility>) -> bool {
        when.is_none_or(|w| self.0.iter().any(|p| w.holds(p.as_ref())))
    }

    /// Whether the condition `when` holds for every profile: the wording of a field is that of the
    /// organization; a card shared by every organization in the database keeps the field's own text
    /// unless all of them read the same.
    fn all_hold(&self, when: &super::sections::Visibility) -> bool {
        self.0.iter().all(|p| when.holds(p.as_ref()))
    }
}

/// The label and the hint of `f` for `profile` that differ from the metadata.
fn worded(f: &FieldMeta, profile: Option<&Profiles>) -> FieldState {
    let Some(profile) = profile.filter(|_| !f.wordings.is_empty()) else {
        return FieldState::default();
    };
    let (label, hint) = f.wording_for(|w| profile.all_hold(w));
    FieldState {
        label: (label != f.label).then(|| label.to_string()),
        // saturate: a wording without a hint, on a field that has one, gives an empty help and no
        // hint
        help: (hint != f.hint.as_deref()).then(|| hint.unwrap_or_default().to_string()),
        ..FieldState::default()
    }
}

/// The states of the table parts for `profile`: a table that does not apply to the organization is
/// hidden; the wordings of its columns go to `<table>/*/<field>`. Returns whether the rows of the
/// table are shown.
fn table_states(t: &TableMeta, profile: Option<&Profiles>, out: &mut FieldStates) -> bool {
    if !profile.is_none_or(|p| p.admits(t.applies.as_ref())) {
        put(out, t.name.clone(), FieldState::hidden());
        return false;
    }
    for f in &t.fields {
        put(out, format!("{}/*/{}", t.name, f.name), worded(f, profile));
    }
    true
}

/// The profiles of the organization of an instance on `date` (a document: on its date; a card:
/// today; no organization: every organization in the database), read only if one of `fields` has a
/// profile condition (a list without one costs nothing).
fn profile_for(
    ctx: &ReadCtx<'_>,
    org: Option<&kernel::Id>,
    date: chrono::NaiveDate,
    lists: &[&[FieldMeta]],
    tables: &[TableMeta],
) -> Result<Option<Profiles>> {
    let profiled = lists.iter().any(|fields| {
        fields.iter().any(|f| {
            f.applies.is_some()
                || !f.wordings.is_empty()
                || f.enum_values.iter().flatten().any(|v| v.visible.is_some())
        })
    }) || tables.iter().any(|t| t.applies.is_some());
    if !profiled {
        return Ok(None);
    }
    let mut out = Vec::new();
    match org {
        Some(org) => out.extend(ctx.profile_facts(org, date)?),
        None => {
            let organizations = ctx.catalog_items("organization", None)?;
            for o in organizations
                .iter()
                .filter(|o| !o.is_group && !o.deletion_mark)
            {
                out.extend(ctx.profile_facts(&o.id, date)?);
            }
        }
    }
    Ok((!out.is_empty()).then_some(Profiles(out)))
}

/// The `options` of an `enum` field for an organization with `profile`: `None` if every value is
/// offered. The current value and the stored one stay among the options.
fn offered_options(
    f: &FieldMeta,
    profile: Option<&Profiles>,
    get: &Get<'_>,
    current: Option<&Value>,
    stored: Option<&Value>,
) -> Option<Vec<String>> {
    let values = f.enum_values.as_ref()?;
    if profile.is_none() && values.iter().all(|v| v.when.is_none()) {
        return None;
    }
    let kept = |v: &str| {
        [current, stored]
            .into_iter()
            .flatten()
            .any(|x| crate::meta::string_form(x).as_deref() == Some(v))
    };
    let offered: Vec<String> = values
        .iter()
        .filter(|v| {
            (profile.is_none_or(|p| p.admits(v.visible.as_ref()))
                // The value fits the form (the tax group of the account).
                && v.when.as_ref().is_none_or(|c| holds(c, get)))
                || kept(&v.value)
        })
        .map(|v| v.value.clone())
        .collect();
    (offered.len() < values.len()).then_some(offered)
}

/// The hint shown under a derived field that the accountant changed by hand.
pub const MANUAL_HINT: &str =
    "Змінено вручну. Очистіть поле, щоб програма знову заповнила його сама";

/// The states of the derived fields of a card form after its links (`choice.links.calculate`):
/// «Змінено вручну» under a manual one, an empty state under the others. The form applies them over
/// its states path by path, so removing a mark removes its hint immediately, before the save (the
/// document form gets them from `doc.recalculate`).
pub(crate) fn derived_card_states(
    fields: &[FieldMeta],
    tables: &[TableMeta],
    header: &Row,
    rows: &indexmap::IndexMap<String, Vec<Row>>,
) -> FieldStates {
    let mut out = FieldStates::new();
    let mut of = |fields: &[FieldMeta], map: &Row, prefix: String| {
        for f in fields.iter().filter(|f| f.derive.is_some()) {
            let state = if crate::platform::meta::derived::is_manual_slot(map, f) {
                FieldState::default().with_hint(MANUAL_HINT)
            } else {
                FieldState::default()
            };
            out.insert(format!("{prefix}{}", f.name), state);
        }
    };
    of(fields, header, String::new());
    for t in tables {
        for (i, row) in rows.get(&t.name).into_iter().flatten().enumerate() {
            of(&t.fields, row, format!("{}/{i}/", t.name));
        }
    }
    out
}

/// The «Змінено вручну» marks of the derived fields of one map (header, card, row).
fn manual_states(fields: &[FieldMeta], map: &Row, prefix: &str, out: &mut FieldStates) {
    for f in fields.iter().filter(|f| f.derive.is_some()) {
        if crate::platform::meta::derived::is_manual_slot(map, f) {
            put(
                out,
                format!("{prefix}{}", f.name),
                FieldState::default().with_hint(MANUAL_HINT),
            );
        }
    }
}

/// The states of the fields of one list (header, card or one table row): `visibleWhen`,
/// `requiredWhen`, the `options` of `enum` fields for `profile` and, when `stored` is given (header
/// and card only), `readOnlyWhen` evaluated on the stored values.
fn list_states(
    fields: &[FieldMeta],
    get: &Get<'_>,
    stored: Option<&Get<'_>>,
    profile: Option<&Profiles>,
    prefix: &str,
    out: &mut FieldStates,
) {
    for f in fields.iter().filter(|f| !f.hidden) {
        let mut state = FieldState::default();
        // The condition of the form, and whether the field applies to the organization of the
        // instance on its date (a non-payer has no VAT rate on an item).
        let visible = f.visible_when.as_ref().is_none_or(|c| holds(c, get))
            && profile.is_none_or(|p| p.admits(f.applies.as_ref()));
        if !visible {
            state.visible = Some(false);
        } else if !f.required && f.required_when.as_ref().is_some_and(|c| holds(c, get)) {
            state.required = Some(true);
        }
        if !f.read_only
            && let (Some(c), Some(stored)) = (&f.read_only_when, stored)
            && holds(c, stored)
        {
            state.read_only = Some(true);
            state.hint = Some(
                f.read_only_when_hint
                    .clone()
                    .unwrap_or_else(|| READ_ONLY_WHEN_HINT.to_string()),
            );
        }
        if visible {
            state.options = offered_options(
                f,
                profile,
                get,
                get(&f.name),
                stored.and_then(|s| s(&f.name)),
            );
            // A column is worded once, at `<table>/*/<field>` ([`table_states`]), not in every row.
            if prefix.is_empty() {
                state.merge(&worded(f, profile));
            }
        }
        put(out, format!("{prefix}{}", f.name), state);
    }
}

/// Makes the whole form read-only for `reason` (the closed period, no right to change): the reason
/// appears once for the form (`""`) and on every table part (the hint above a locked table), not
/// under every field; every shown field that is not already read-only becomes read-only.
fn whole_form_read_only<'f>(
    fields: impl Iterator<Item = &'f FieldMeta>,
    tables: &[TableMeta],
    reason: &str,
    cause: ReadOnlyCause,
    out: &mut FieldStates,
) {
    put(
        out,
        WHOLE_FORM.to_string(),
        FieldState {
            cause: Some(cause),
            ..FieldState::read_only().with_hint(reason)
        },
    );
    for f in fields {
        if !f.hidden && !f.read_only {
            put(out, f.name.clone(), FieldState::read_only());
        }
    }
    for t in tables {
        put(
            out,
            t.name.clone(),
            FieldState::read_only().with_hint(reason),
        );
    }
}

/// `fieldStates` of a document (see the module docs).
pub fn document_states(ctx: &ReadCtx<'_>, doc: &Document) -> Result<FieldStates> {
    let mut out = FieldStates::new();
    let app = ctx.app();
    let Some(meta) = app.document_meta(&doc.doc_type) else {
        return Ok(out);
    };
    let stored = ctx.document_opt(&doc.id)?;
    let lists: Vec<&[FieldMeta]> = std::iter::once(meta.fields.as_slice())
        .chain(meta.tables.iter().map(|t| t.fields.as_slice()))
        .collect();
    let profile = profile_for(ctx, Some(&doc.org), doc.date, &lists, &meta.tables)?;
    let header_get = lookup(None, &doc.header);
    let stored_get = stored.as_ref().map(|s| lookup(None, &s.header));
    list_states(
        &meta.fields,
        &header_get,
        stored_get.as_ref().map(|g| -> &Get<'_> { g }),
        profile.as_ref(),
        "",
        &mut out,
    );
    // «Внутрішній №»: the program assigns it on the first save, and the form does not change it;
    // the command «Змінити номер» does (`doc.number.set`: an explicit change recorded in the change
    // log, Закон № 996-XIV ст. 9 ч. 7). This is only a state of the form: a save that sends a
    // number is not rejected, because the API and the transfer from BAS write the number of a
    // document from another program.
    if meta
        .standard_fields
        .iter()
        .any(|f| f.name == NUMBER && !f.hidden)
    {
        put(&mut out, NUMBER.to_string(), FieldState::read_only());
    }
    // The values the caller may not choose (`EnumValue::requires`).
    super::value_access::states(ctx, &meta.fields, &doc.header, &mut out);
    manual_states(&meta.fields, &doc.header, "", &mut out);
    for t in &meta.tables {
        if !table_states(t, profile.as_ref(), &mut out) {
            continue;
        }
        for (i, row) in doc.rows(&t.name).iter().enumerate() {
            manual_states(&t.fields, row, &format!("{}/{i}/", t.name), &mut out);
            let get = lookup(Some((row, &t.fields)), &doc.header);
            list_states(
                &t.fields,
                &get,
                None,
                profile.as_ref(),
                &format!("{}/{i}/", t.name),
                &mut out,
            );
        }
    }
    // No right to change it («Форма документа»): the rejection text of «Записати», which is the
    // `reason` of `availableActions[id=edit]`, from one source ([`crate::actions::edit_refusal`]);
    // it goes first, as the command reports it first.
    let refused = crate::actions::edit_refusal(
        ctx,
        crate::actions::Instance {
            document: true,
            code: &doc.doc_type,
            stored: stored.is_some(),
            posted: stored.as_ref().is_some_and(Document::is_posted),
        },
    );
    // The closed period (Закон № 996-XIV ст. 9; наказ МФУ № 88 п. 4.9–4.11: a closed register is
    // corrected by a later entry): the text of the 1002 error.
    let locked = match (&refused, &stored) {
        (None, Some(stored)) => crate::actions::period_locked_text(ctx, &stored.org, stored.date)?,
        _ => None,
    };
    let whole = match (refused, locked) {
        (Some(r), _) => Some((r, ReadOnlyCause::Access)),
        (None, Some(l)) => Some((l, ReadOnlyCause::PeriodLocked)),
        (None, None) => None,
    };
    // A form locked as a whole says why once, above the fields: the rules of the documents entered
    // on each other would repeat a reason under the fields, or explain what may be entered.
    let open = whole.is_none();
    if let Some((reason, cause)) = whole {
        whole_form_read_only(
            meta.standard_fields.iter().chain(&meta.fields),
            &meta.tables,
            &reason,
            cause,
            &mut out,
        );
    }
    if open {
        // The side of a document that describes the operation of its base.
        crate::platform::meta::base_side::states(ctx, meta, doc, &mut out)?;
        // The mirror rule: a base whose side is relied on by posted documents entered on it.
        crate::platform::meta::base_side::reverse_states(ctx, meta, doc, &mut out)?;
        // The date of a document that consumes its base: not before it.
        crate::platform::meta::base_date::states(ctx, meta, doc, &mut out)?;
    }
    if let Ok(ty) = app.document_type(&doc.doc_type) {
        for (p, state) in crate::document::hooks::view(ctx, ty, doc)? {
            put(&mut out, p, state);
        }
    }
    // The states of the extensions of the type (`Extension::view`), after the type's own.
    crate::platform::extension::runtime::document_states(ctx, doc, &mut |p, state| {
        put(&mut out, p, state)
    })?;
    // The explanations of the stored version as it is, if the build presents them (the port
    // `explain::Explanations`; without it, no mark).
    if let Some(port) = ctx.port::<dyn crate::platform::explain::Explanations>() {
        for (p, explained) in port.field_marks(ctx, doc, stored.as_ref())? {
            put(&mut out, p, FieldState::explained(explained));
        }
    }
    Ok(out)
}

/// The rows of a table part of a catalog item (`data.<table>`), objects only.
fn item_rows<'a>(data: &'a Row, table: &str) -> Vec<&'a Row> {
    data.get(table)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(Value::as_object).collect())
        // saturate: a document without the table has no rows
        .unwrap_or_default()
}

/// `fieldStates` of a catalog item (see the module docs); groups have none.
pub fn catalog_states(
    ctx: &dyn crate::InteractiveReads,
    item: &CatalogItem,
) -> Result<FieldStates> {
    let ctx = crate::platform::api::interactive::platform_reads(ctx);
    let mut out = FieldStates::new();
    let app = ctx.app();
    let Some(meta) = app.catalog_meta(&item.catalog_type) else {
        return Ok(out);
    };
    let stored = ctx.catalog_item_opt(&item.id)?;
    // No right to change it («Довідник»: «список і картка лише для читання»): the rejection text of
    // «Записати», the `reason` of `availableActions[id=edit]`.
    let refused = crate::actions::edit_refusal(
        ctx,
        crate::actions::Instance {
            document: false,
            code: &item.catalog_type,
            stored: stored.is_some(),
            posted: false,
        },
    );
    if item.is_group {
        if let Some(reason) = &refused {
            whole_form_read_only(
                catalog_standard_fields().iter(),
                &[],
                reason,
                ReadOnlyCause::Access,
                &mut out,
            );
        }
        return Ok(out);
    }
    let lists: Vec<&[FieldMeta]> = std::iter::once(meta.fields.as_slice())
        .chain(meta.tables.iter().map(|t| t.fields.as_slice()))
        .collect();
    // The card of an organization is shown for the organization itself.
    let org = if item.catalog_type == "organization" {
        Some(item.id)
    } else {
        item_org(item)
    };
    let profile = profile_for(ctx, org.as_ref(), ctx.today(), &lists, &meta.tables)?;
    let get = lookup(None, &item.data);
    let stored_get = stored.as_ref().map(|s| lookup(None, &s.data));
    list_states(
        &meta.fields,
        &get,
        stored_get.as_ref().map(|g| -> &Get<'_> { g }),
        profile.as_ref(),
        "",
        &mut out,
    );
    manual_states(&meta.fields, &item.data, "", &mut out);
    for t in &meta.tables {
        if !table_states(t, profile.as_ref(), &mut out) {
            continue;
        }
        for (i, row) in item_rows(&item.data, &t.name).into_iter().enumerate() {
            manual_states(&t.fields, row, &format!("{}/{i}/", t.name), &mut out);
            let get = lookup(Some((row, &t.fields)), &item.data);
            list_states(
                &t.fields,
                &get,
                None,
                profile.as_ref(),
                &format!("{}/{i}/", t.name),
                &mut out,
            );
        }
    }
    // An organization card shows a flag of its profile only where switching it on makes something
    // apply («Є наймані працівники» switches nothing on for a ФОП of the 1st group; «Є основні
    // засоби і НМА» and «Є власне виробництво» do for a ФОП).
    if item.catalog_type == "organization" && stored.is_some() {
        flags_of_the_card(ctx, item, &mut out)?;
    }
    // The name that a filling link gives (`nameFillFrom`: the full name of an employee from the
    // chosen person) is read-only while the link gives it.
    if let Some((link, _)) = crate::catalog::linked_name(ctx, meta, &item.data)? {
        put(
            &mut out,
            "name".into(),
            crate::catalog::name_link_state(meta, link),
        );
    }
    if let Ok(ty) = app.catalog_type(&item.catalog_type) {
        for (p, state) in crate::catalog::view_card(ctx, ty, item)? {
            put(&mut out, p, state);
        }
    }
    // The states of the fields a module added to the type (`AppBuilder::catalog_field_states`).
    for hook in app.catalog_field_states_hooks(&item.catalog_type) {
        for (p, state) in hook(ctx, item)? {
            put(&mut out, p, state);
        }
    }
    // last: the reason for the whole card is the rejection, regardless of what a field says about
    // itself
    if let Some(reason) = &refused {
        whole_form_read_only(
            catalog_standard_fields().iter().chain(&meta.fields),
            &meta.tables,
            reason,
            ReadOnlyCause::Access,
            &mut out,
        );
    }
    Ok(out)
}

/// «Код» and «Назва» of a catalog item, the fields of its card the type does not list.
fn catalog_standard_fields() -> [FieldMeta; 2] {
    [
        FieldMeta::string("code", "Код"),
        FieldMeta::string("name", "Назва"),
    ]
}

/// The organization of a catalog item: its `org` (an org-scoped type), else `data.org` of a
/// new item that is not stored yet.
fn item_org(item: &CatalogItem) -> Option<kernel::Id> {
    item.org.or_else(|| {
        item.data
            .get("org")
            .and_then(Value::as_str)
            // saturate: a field value that does not parse gets no separate state (the field is
            // checked when saved)
            .and_then(|s| s.parse().ok())
    })
}

/// The errors of a save that puts into a header or card field an `enum` value that the profile of
/// the organization does not offer: «Поле «Вид договору»: значення «З переробником» не пропонується
/// цій організації — організація не веде облік запасів». A value already in the stored version is
/// kept (it stays readable and savable); `prefix` is as in [`read_only_errors`].
pub(crate) fn hidden_value_errors(
    ctx: &ReadCtx<'_>,
    org: Option<&kernel::Id>,
    date: chrono::NaiveDate,
    fields: &[FieldMeta],
    stored: Option<&Row>,
    values: &Row,
    prefix: &str,
) -> Result<Vec<FieldError>> {
    let Some(profile) = profile_for(ctx, org, date, &[fields], &[])? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for f in fields {
        let Some(v) = values.get(&f.name).filter(|v| !blank(Some(v))) else {
            continue;
        };
        let Some(code) = crate::meta::string_form(v).map(|c| c.into_owned()) else {
            continue;
        };
        let Some(ev) = f
            .enum_values
            .iter()
            .flatten()
            .find(|e| e.value == code && !profile.admits(e.visible.as_ref()))
        else {
            continue;
        };
        if stored
            .and_then(|s| s.get(&f.name))
            .is_some_and(|s| crate::meta::string_form(s).as_deref() == Some(code.as_str()))
        {
            continue;
        }
        let reason = ev
            .hidden_hint
            .as_deref()
            // saturate: a section without its own reason for being off gets the default one
            .unwrap_or("його ділянку обліку не ввімкнено в профілі організації");
        out.push(FieldError::new(
            path(prefix, &f.name),
            format!(
                "Поле «{}»: значення «{}» не пропонується цій організації — {reason}. Оберіть інше значення або змініть профіль організації",
                f.label, ev.label
            ),
        ));
    }
    Ok(out)
}

/// The values of `enum` fields that do not fit the form ([`crate::meta::EnumValue::when`]): the
/// condition that leaves them out of `fieldStates.<field>.options` also rejects saving them, so the
/// list offers only what the server accepts. `values` is the header, the card or a row, `header`
/// the header around a row; a value that the stored version holds is kept (the form shows it, and
/// the next change of the source clears it).
pub(crate) fn form_value_errors(
    fields: &[FieldMeta],
    values: &Row,
    header: Option<&Row>,
    stored: Option<&Row>,
    prefix: &str,
) -> Vec<FieldError> {
    let get = |name: &str| -> Option<&Value> {
        values
            .get(name)
            .or_else(|| header.and_then(|h| h.get(name)))
    };
    let mut out = Vec::new();
    for f in fields {
        let Some(code) = values
            .get(&f.name)
            .filter(|v| !blank(Some(v)))
            .and_then(crate::meta::string_form)
            .map(|c| c.into_owned())
        else {
            continue;
        };
        let Some(ev) = f.enum_values.iter().flatten().find(|e| e.value == code) else {
            continue;
        };
        let Some(c) = &ev.when else { continue };
        if holds(c, &get)
            || stored
                .and_then(|s| s.get(&f.name))
                .is_some_and(|s| crate::meta::string_form(s).as_deref() == Some(code.as_str()))
        {
            continue;
        }
        out.push(FieldError::new(
            path(prefix, &f.name),
            match &ev.hidden_hint {
                Some(reason) => format!(
                    "Поле «{}»: значення «{}» не підходить — {reason}",
                    f.label, ev.label
                ),
                None => format!(
                    "Поле «{}»: значення «{}» не підходить до інших полів форми",
                    f.label, ev.label
                ),
            },
        ));
    }
    out
}

/// Checks the conditions of all registered forms (called by `App::build`): `requiredWhen` and
/// `readOnlyWhen` are well-formed and name other fields of the same form (a field of a table part
/// may name a header field); `readOnlyWhen` is set only on header and card fields;
/// [`crate::meta::EnumValue::sets`] names other fields of the same list and allowed values.
pub(crate) fn resolve(app: &mut AppBuilder, errors: &mut Vec<String>) {
    for (code, e) in &app.documents {
        let what = format!("document `{code}`");
        condition_errors(&what, &e.meta.fields, &[], true, errors);
        for t in &e.meta.tables {
            condition_errors(
                &format!("{what}, table `{}`", t.name),
                &t.fields,
                &e.meta.fields,
                false,
                errors,
            );
        }
    }
    for (code, e) in &app.catalogs {
        let what = format!("catalog `{code}`");
        condition_errors(&what, &e.meta.fields, &[], true, errors);
        for t in &e.meta.tables {
            condition_errors(
                &format!("{what}, table `{}`", t.name),
                &t.fields,
                &e.meta.fields,
                false,
                errors,
            );
        }
    }
}

fn condition_errors(
    what: &str,
    fields: &[FieldMeta],
    outer: &[FieldMeta],
    header: bool,
    errors: &mut Vec<String>,
) {
    for f in fields {
        for v in f.enum_values.iter().flatten() {
            for (target, set) in &v.sets {
                let Some(t) = fields
                    .iter()
                    .find(|o| &o.name == target && o.name != f.name)
                else {
                    errors.push(format!(
                        "{what}: field `{}`, value `{}` sets unknown field `{target}`",
                        f.name, v.value
                    ));
                    continue;
                };
                if let Some(allowed) = &t.enum_values
                    && !allowed
                        .iter()
                        .any(|a| crate::meta::string_form(set).as_deref() == Some(a.value.as_str()))
                {
                    errors.push(format!(
                        "{what}: field `{}`, value `{}` sets `{target}` to `{}`, which is not a value of it",
                        f.name,
                        v.value,
                        // saturate: a set without a text form shows it empty
                        crate::meta::string_form(set).unwrap_or_default()
                    ));
                }
            }
        }
        for (attr, c) in [
            ("requiredWhen", &f.required_when),
            ("readOnlyWhen", &f.read_only_when),
        ] {
            let Some(c) = c else { continue };
            if attr == "readOnlyWhen" && !header {
                errors.push(format!(
                    "{what}: field `{}` has `readOnlyWhen`, which is supported for header and card fields only",
                    f.name
                ));
            }
            if let Some(problem) = c.shape_problem() {
                errors.push(format!("{what}: field `{}`, `{attr}`: {problem}", f.name));
            }
            for (name, _) in c.comparisons() {
                if name == f.name || !fields.iter().chain(outer).any(|o| o.name == name) {
                    errors.push(format!(
                        "{what}: field `{}`, `{attr}` reads unknown field `{name}`",
                        f.name
                    ));
                }
            }
        }
    }
}

/// The `requiredWhen` errors of one list of values (`prefix` and `row_label` as in the generic
/// validation): a visible field whose condition holds and whose value is blank.
fn required_errors(
    fields: &[FieldMeta],
    get: &Get<'_>,
    prefix: &str,
    row_label: Option<&str>,
    out: &mut Vec<FieldError>,
) {
    for f in fields {
        let Some(c) = &f.required_when else { continue };
        if f.required || f.hidden || !blank(get(&f.name)) {
            continue;
        }
        let visible = f.visible_when.as_ref().is_none_or(|c| holds(c, get));
        if visible && holds(c, get) {
            out.push(FieldError::new(
                path(prefix, &f.name),
                message(row_label, format!("Не заповнено поле «{}»", f.label)),
            ));
        }
    }
}

fn table_required_errors(
    t: &TableMeta,
    rows: &[&Row],
    header: &Row,
    prefix: &str,
    out: &mut Vec<FieldError>,
) {
    for (i, row) in rows.iter().enumerate() {
        let get = lookup(Some((row, &t.fields)), header);
        let label = format!("{}, рядок {}", t.label, i + 1);
        required_errors(
            &t.fields,
            &get,
            &format!("{prefix}{}[{i}]", t.name),
            Some(&label),
            out,
        );
    }
}

/// Adds the `requiredWhen` errors of a document being posted to the type's own result: a
/// field the type already reported keeps the type's message.
pub(crate) fn with_required_when(
    meta: &crate::meta::DocumentTypeMeta,
    doc: &Document,
    own: Result<()>,
) -> Result<()> {
    let mut found = Vec::new();
    required_errors(
        &meta.fields,
        &lookup(None, &doc.header),
        "",
        None,
        &mut found,
    );
    for t in &meta.tables {
        let rows: Vec<&Row> = doc.rows(&t.name).iter().collect();
        table_required_errors(t, &rows, &doc.header, "", &mut found);
    }
    merge_errors(own, found)
}

/// `requiredWhen` errors of a catalog element being saved (paths `data.<field>`,
/// `data.<table>[i].<field>`).
pub(crate) fn catalog_required_when(
    meta: &crate::meta::CatalogTypeMeta,
    item: &CatalogItem,
) -> Vec<FieldError> {
    let mut found = Vec::new();
    if item.is_group {
        return found;
    }
    required_errors(
        &meta.fields,
        &lookup(None, &item.data),
        "data",
        None,
        &mut found,
    );
    for t in &meta.tables {
        let rows = item_rows(&item.data, &t.name);
        table_required_errors(t, &rows, &item.data, "data.", &mut found);
    }
    found
}

/// Errors of a save that changes a field frozen by `readOnlyWhen` on the stored values
/// (`prefix`: `""` for a document header, `data` for a catalog card).
pub(crate) fn read_only_errors(
    fields: &[FieldMeta],
    stored: &Row,
    values: &Row,
    prefix: &str,
) -> Vec<FieldError> {
    let get = lookup(None, stored);
    let same = |a: Option<&Value>, b: Option<&Value>| {
        (blank(a) && blank(b)) || a.map(normalized) == b.map(normalized)
    };
    fields
        .iter()
        .filter(|f| {
            f.read_only_when.as_ref().is_some_and(|c| holds(c, &get))
                && !same(stored.get(&f.name), values.get(&f.name))
        })
        .map(|f| {
            FieldError::new(
                path(prefix, &f.name),
                format!(
                    "Поле «{}» не можна змінити: воно лише для читання в цьому стані",
                    f.label
                ),
            )
        })
        .collect()
}

/// A value in its string form, by which it is compared (`1` and `"1"` are the same form value).
fn normalized(v: &Value) -> Value {
    match v {
        Value::Number(_) | Value::Bool(_) => json!(crate::meta::string_form(v)),
        Value::Null | Value::String(_) | Value::Array(_) | Value::Object(_) => v.clone(),
    }
}

fn merge_errors(own: Result<()>, found: Vec<FieldError>) -> Result<()> {
    if found.is_empty() {
        return own;
    }
    let mut messages = match own {
        Ok(()) => Vec::new(),
        Err(Error::Validation { messages }) => messages,
        Err(e) => return Err(e),
    };
    for e in found {
        if !messages.iter().any(|m| m.field == e.field) {
            messages.push(e);
        }
    }
    Err(Error::Validation { messages })
}

/// Adds `fieldStates` to the API representation of a document (through
/// [`crate::actions::decorate_document`], with `availableActions`).
pub(crate) fn decorate_document(ctx: &ReadCtx<'_>, doc: &Document, json: &mut Value) -> Result<()> {
    let states = document_states(ctx, doc)?;
    if let Some(obj) = json.as_object_mut() {
        obj.insert("fieldStates".into(), serde_json::to_value(states)?);
    }
    Ok(())
}

/// Adds `fieldStates` to the API representation of a catalog item (through
/// [`crate::actions::decorate_catalog_item`]).
pub(crate) fn decorate_catalog_item(
    ctx: &ReadCtx<'_>,
    item: &CatalogItem,
    json: &mut Value,
) -> Result<()> {
    let states = catalog_states(ctx, item)?;
    if let Some(obj) = json.as_object_mut() {
        obj.insert("fieldStates".into(), serde_json::to_value(states)?);
    }
    Ok(())
}

/// Hides, on the card of a stored organization, the flags of the profile that switch nothing on for
/// it ([`crate::App::card_flags_switching`], with the profile as of today: the same rule by which
/// the wizard «Нова організація» asks its flags).
fn flags_of_the_card(
    ctx: &ReadCtx<'_>,
    item: &crate::catalog::CatalogItem,
    out: &mut FieldStates,
) -> Result<()> {
    use crate::platform::meta::sections::ProfileFlag;
    let Some(profile) = ctx.profile_facts(&item.id, ctx.today())? else {
        return Ok(());
    };
    let shown = ctx.app().card_flags_switching(profile.as_ref());
    for flag in ProfileFlag::ALL {
        // A checkbox of the card, named by the code of its flag (`hasEmployees`); «повна фінансова
        // звітність» is a value of a list of the card, not a checkbox.
        if flag.card_label().is_none() {
            continue;
        }
        let field = flag.code();
        if !shown.contains(&flag) {
            let mut state = match out.get(field) {
                Some(s) => s.clone(),
                None => FieldState::default(),
            };
            state.visible = Some(false);
            put(out, field.to_string(), state);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use crate::meta::{CatalogTypeMeta, Condition, DocumentTypeMeta, FieldMeta, TableMeta};
    use crate::testing::{FnDocument, TestApp};
    use serde_json::Value;

    use crate::MovementSet;

    const KINDS: &[(&str, &str)] = &[("CASH", "Готівка"), ("BANK", "Банк")];

    fn app() -> TestApp {
        TestApp::builder()
            .configure(|m| {
                let mut app = m.app().core();
                app.document(FnDocument::new(
                    DocumentTypeMeta::new("t_pay", "Тест", "Тести", "test")
                        .field(FieldMeta::enumeration("method", "Спосіб", KINDS))
                        .field(
                            FieldMeta::string("iban", "IBAN")
                                .visible_when(Condition::field_in("method", &["BANK"]))
                                .required_when(Condition::field_in("method", &["BANK"])),
                        )
                        .field(FieldMeta::enumeration(
                            "state",
                            "Стан",
                            &[("OPEN", "Відкрито"), ("SIGNED", "Підписано")],
                        ))
                        .field(
                            FieldMeta::string("signer", "Підписант")
                                .read_only_when(Condition::field_in("state", &["SIGNED"])),
                        )
                        .field(
                            FieldMeta::string("seal", "Печатка")
                                .read_only_when(Condition::field_in("state", &["SIGNED"]))
                                .read_only_when_hint("Документ підписано"),
                        )
                        .table(TableMeta::new(
                            "lines",
                            "Рядки",
                            vec![
                                FieldMeta::enumeration("kind", "Вид", KINDS),
                                FieldMeta::string("note", "Примітка").required_when(
                                    Condition::field_in("kind", &["CASH"])
                                        .and(Condition::field_not_in("method", &["BANK"])),
                                ),
                            ],
                        )),
                    |_, _| Ok(MovementSet::new()),
                ));
                app.catalog(
                    CatalogTypeMeta::of("t_cat", "Елемент", "Елементи")
                        .field(FieldMeta::enumeration("method", "Спосіб", KINDS))
                        .field(
                            FieldMeta::string("iban", "IBAN")
                                .required_when(Condition::field_in("method", &["BANK"])),
                        ),
                );
            })
            .build()
    }

    fn get(t: &mut TestApp, doc: &Value) -> Value {
        t.ok("doc.get", json!({"id": doc["id"]}))
    }

    #[test]
    fn condition_compares_string_forms() {
        let row = json!({"b": true, "n": 2.0, "s": " ", "x": "A", "o": {"k": 1}});
        let row = row.as_object().unwrap();
        let get = |n: &str| row.get(n);
        assert!(Condition::field_in("b", &["true"]).holds(&get));
        assert!(Condition::field_in("n", &["2"]).holds(&get));
        // Blank and missing values are "".
        assert!(Condition::field_in("s", &[""]).holds(&get));
        assert!(Condition::field_in("missing", &["", "true"]).holds(&get));
        assert!(!Condition::field_in("missing", &["true"]).holds(&get));
        // notIn is the negation of in
        assert!(Condition::field_not_in("missing", &["A"]).holds(&get));
        assert!(!Condition::field_not_in("x", &["A", "B"]).holds(&get));
        // Objects have no string form.
        assert!(!Condition::field_in("o", &[""]).holds(&get));
        assert!(Condition::field_not_in("o", &[""]).holds(&get));
        let both = Condition::field_in("x", &["A"]).and(Condition::field_in("b", &["false"]));
        assert!(!both.holds(&get));
        let either = Condition::field_in("x", &["A"]).or(Condition::field_in("b", &["false"]));
        assert!(either.holds(&get));
        // malformed: never holds, reported by the shape check
        let bad = Condition {
            field: Some("x".into()),
            ..Condition::default()
        };
        assert!(!bad.holds(&get));
        assert!(bad.shape_problem().is_some());
        assert!(either.shape_problem().is_none());
        assert_eq!(
            serde_json::to_value(&either).unwrap(),
            json!({"or": [{"field": "x", "in": ["A"]}, {"field": "b", "in": ["false"]}]})
        );
    }

    /// `visibleWhen` and `when` of a choice parameter are conditions of the same shape; the retired
    /// `{field, values}` reads as nothing, neither a condition nor a field that has one.
    #[test]
    fn the_retired_shape_of_a_condition_is_no_condition() {
        let retired = json!({"field": "kind", "values": ["A"]});
        assert!(serde_json::from_value::<Condition>(retired.clone()).is_err());
        let field =
            json!({"name": "rate", "label": "Курс", "kind": "DECIMAL", "visibleWhen": retired});
        assert!(serde_json::from_value::<FieldMeta>(field).is_err());
        let f = FieldMeta::decimal("rate", "Курс")
            .visible_when(Condition::field_in("kind", &["A"]))
            .choice(
                crate::meta::ChoiceParam::values("kind", &["SALE"])
                    .when(Condition::field_not_in("kind", &["B"])),
            );
        let wire = serde_json::to_value(&f).unwrap();
        assert_eq!(wire["visibleWhen"], json!({"field": "kind", "in": ["A"]}));
        assert_eq!(
            wire["choice"][0]["when"],
            json!({"field": "kind", "notIn": ["B"]})
        );
        let back: FieldMeta = serde_json::from_value(wire).unwrap();
        assert_eq!(back.visible_when, f.visible_when);
        assert_eq!(back.choice[0].when, f.choice[0].when);
    }

    #[test]
    fn states_follow_the_conditions() {
        let mut t = app();
        let org = t.org("ТОВ");
        let header = json!({"method": "BANK", "state": "OPEN"});
        let tables = json!({"lines": [{"kind": "CASH"}, {"kind": "BANK"}]});
        let doc = t.save_doc(
            t.doc_json("t_pay", org, "2026-03-01", header, tables),
            false,
        );
        let v = get(&mut t, &doc);
        // IBAN required for the bank, the row note is not (the method is BANK); «Внутрішній №»
        // is the program's
        assert_eq!(
            v["fieldStates"],
            json!({"iban": {"required": true}, "number": {"readOnly": true}})
        );
        let cash = json!({"method": "CASH", "state": "OPEN"});
        let mut d = v.clone();
        d["header"] = cash;
        let r = t.ok("doc.recalculate", json!({"doc": d}));
        assert_eq!(
            r["fieldStates"],
            json!({
                "iban": {"visible": false},
                "lines/0/note": {"required": true},
                "number": {"readOnly": true}
            })
        );
    }

    /// A client sends back what it read. Every key of the responses of `doc.get` and `catalog.get`
    /// is a key of the envelope (`DocumentInput` ∪ `Document`, `CatalogItemInput` ∪ `CatalogItem`):
    /// a key that a response gets without its schema gives 1001 on saving what was read, so it must
    /// show up here, not in a client.
    #[test]
    fn what_was_read_is_saved_back_as_it_is() {
        let mut t = app();
        let org = t.org("ТОВ");
        let header = json!({"method": "CASH", "state": "OPEN"});
        let tables = json!({"lines": [{"kind": "CASH", "note": "Каса"}]});
        let doc = t.save_doc(
            t.doc_json("t_pay", org, "2026-03-01", header, tables),
            false,
        );
        let read = get(&mut t, &doc);
        t.ok("doc.save", json!({"doc": read, "post": false}));
        let id = t.catalog("t_cat", "Б", json!({"method": "CASH"}));
        let read = t.ok("catalog.get", json!({"type": "t_cat", "id": id}));
        t.ok("catalog.save", json!({"type": "t_cat", "item": read}));
    }

    #[test]
    fn required_when_is_checked_on_posting() {
        let mut t = app();
        let org = t.org("ТОВ");
        let header = json!({"method": "CASH", "state": "OPEN"});
        let tables = json!({"lines": [{"kind": "CASH"}]});
        let doc = t.doc_json("t_pay", org, "2026-03-01", header, tables);
        // A draft is saved without the note.
        t.save_doc(doc.clone(), false);
        let e = t.err("doc.save", json!({"doc": doc, "post": true}));
        let text = serde_json::to_string(&e.data).unwrap();
        assert!(text.contains("lines[0].note"), "{text}");
        assert!(
            text.contains("Рядки, рядок 1: не заповнено поле «Примітка»"),
            "{text}"
        );
        let header =
            json!({"method": "BANK", "state": "OPEN", "iban": "UA213223130000026007233566001"});
        let ok = t.doc_json(
            "t_pay",
            org,
            "2026-03-01",
            header,
            json!({"lines": [{"kind": "CASH"}]}),
        );
        t.save_doc(ok, true);
    }

    #[test]
    fn read_only_when_freezes_the_stored_value() {
        let mut t = app();
        let org = t.org("ТОВ");
        let header = json!({"method": "CASH", "state": "SIGNED", "signer": "Іваненко"});
        let doc = t.save_doc(
            t.doc_json("t_pay", org, "2026-03-01", header, json!({})),
            false,
        );
        let v = get(&mut t, &doc);
        // The reason: the text of the description, else the general one.
        assert_eq!(
            v["fieldStates"]["signer"],
            json!({"readOnly": true, "hint": "Поле не змінюється в цьому стані"})
        );
        assert_eq!(
            v["fieldStates"]["seal"],
            json!({"readOnly": true, "hint": "Документ підписано"})
        );
        let mut changed = v.clone();
        changed["header"]["signer"] = json!("Петренко");
        changed["header"]["state"] = json!("OPEN");
        let e = t.err("doc.save", json!({"doc": changed}));
        let text = serde_json::to_string(&e.data).unwrap();
        assert!(text.contains("Поле «Підписант» не можна змінити"), "{text}");
        // Unchanged value: saved; the state may change.
        let mut reopened = v.clone();
        reopened["header"]["state"] = json!("OPEN");
        let saved = t.save_doc(reopened, false);
        assert_eq!(
            get(&mut t, &saved)["fieldStates"],
            json!({"iban": {"visible": false}, "number": {"readOnly": true}})
        );
    }

    #[test]
    fn closed_period_makes_a_stored_document_read_only() {
        let mut t = app();
        let org = t.org("ТОВ");
        let header = json!({"method": "CASH", "state": "OPEN"});
        let doc = t.save_doc(
            t.doc_json("t_pay", org, "2026-03-01", header, json!({})),
            false,
        );
        t.set_lock(org, Some("2026-03-31"));
        let v = get(&mut t, &doc);
        let s = &v["fieldStates"];
        for f in ["number", "date", "org", "comment", "method"] {
            assert_eq!(s[f], json!({"readOnly": true}), "{f}");
        }
        // The reason (Закон № 996-XIV ст. 9: a closed period is not changed) is the text of the
        // 1002 error, the same as the reason of `EDIT`, once for the form and on each table.
        let reason = v["availableActions"]
            .as_array()
            .and_then(|a| a.iter().find(|a| a["id"] == "edit"))
            .map(|a| a["reason"].clone())
            .unwrap();
        assert!(
            reason
                .as_str()
                .is_some_and(|r| r.starts_with("Період закрито")),
            "{reason}"
        );
        // The cause distinguishes the strip of the closed period from that of a missing right.
        assert_eq!(
            s[""],
            json!({"readOnly": true, "hint": reason, "cause": "PERIOD_LOCKED"})
        );
        assert_eq!(s["lines"], json!({"readOnly": true, "hint": reason}));
        // The journal row gives the same reason (the lock read once per page).
        let list = t.ok("doc.list", json!({"org": org}));
        let row = &list["items"][0]["availableActions"];
        let mark = row
            .as_array()
            .and_then(|a| a.iter().find(|a| a["id"] == "markDeletion"))
            .unwrap();
        assert_eq!(
            mark,
            &json!({"id": "markDeletion", "enabled": false, "reason": reason})
        );
        assert!(
            row.as_array()
                .is_some_and(|a| a.iter().all(|a| a["id"] != "edit" && a["id"] != "create")),
            "{row}"
        );
    }

    #[test]
    fn catalog_required_when_is_checked_on_save() {
        let mut t = app();
        let e = t.err(
            "catalog.save",
            json!({"type": "t_cat", "item": {"name": "А", "data": {"method": "BANK"}}}),
        );
        let text = serde_json::to_string(&e.data).unwrap();
        assert!(text.contains("data.iban"), "{text}");
        let id = t.catalog("t_cat", "Б", json!({"method": "CASH"}));
        let v = t.ok("catalog.get", json!({"type": "t_cat", "id": id}));
        assert_eq!(v["fieldStates"], json!({}));
    }

    /// The wordings of a field and of a column by the instance organization's profile, and a table
    /// part that does not apply to the organization.
    fn worded_app() -> TestApp {
        use crate::meta::sections::Visibility;
        TestApp::builder()
            .configure(|m| {
                let mut app = m.app().core();
                app.document(FnDocument::new(
                    DocumentTypeMeta::new("t_worded", "Тест", "Тести", "test")
                        .field(
                            FieldMeta::amount("tax", "Податок")
                                .hint("Загальна підказка")
                                .worded(
                                    Visibility::fop(),
                                    Some("Податок ФОП"),
                                    Some("Підказка ФОП"),
                                )
                                .worded(Visibility::legal_entity(), None, Some("Підказка юрособи")),
                        )
                        .field(FieldMeta::string("note", "Примітка"))
                        .table(TableMeta::new(
                            "lines",
                            "Рядки",
                            vec![FieldMeta::amount("excess", "Ставка 15 %").worded(
                                Visibility::legal_entity(),
                                Some("Подвійна ставка"),
                                None,
                            )],
                        ))
                        .table(
                            TableMeta::new(
                                "own",
                                "Власні",
                                vec![FieldMeta::amount("base", "База")],
                            )
                            .applies(Visibility::fop()),
                        ),
                    |_, _| Ok(MovementSet::new()),
                ));
            })
            .build()
    }

    /// A legal entity reads the wording of its profile and a ФОП its own; a wording that keeps the
    /// label of the field sends no label; a table of a ФОП is hidden from a legal entity together
    /// with its rows; a column is worded at `<table>/*/<field>`.
    #[test]
    fn wordings_follow_the_profile_of_the_organization() {
        let mut t = worded_app();
        let legal = t.org("ТОВ");
        let fop = t.catalog(
            "organization",
            "ФОП",
            json!({"kind": "FOP", "edrpou": "3227400246", "taxSystem": "GENERAL"}),
        );
        let header = json!({"tax": "1.00"});
        let tables = json!({"lines": [{"excess": "2.00"}], "own": [{"base": "3.00"}]});
        let of_legal = t.save_doc(
            t.doc_json(
                "t_worded",
                legal,
                "2026-03-01",
                header.clone(),
                tables.clone(),
            ),
            false,
        );
        let v = get(&mut t, &of_legal);
        assert_eq!(
            v["fieldStates"],
            json!({
                "tax": {"help": "Підказка юрособи"},
                "lines/*/excess": {"label": "Подвійна ставка"},
                "own": {"visible": false},
                "number": {"readOnly": true}
            })
        );
        let of_fop = t.save_doc(
            t.doc_json("t_worded", fop, "2026-03-01", header, tables),
            false,
        );
        let v = get(&mut t, &of_fop);
        assert_eq!(
            v["fieldStates"],
            json!({
                "tax": {"label": "Податок ФОП", "help": "Підказка ФОП"},
                "number": {"readOnly": true}
            })
        );
    }

    /// The metadata carries the wordings and the applicability of a table, for a client that
    /// applies them to a draft without an organization (the wizard). The first wording whose
    /// condition holds wins; if none does, the texts of the field apply.
    #[test]
    fn wordings_serialize_and_the_first_that_holds_wins() {
        use crate::meta::sections::{ProfileFlag, Visibility};
        let f = FieldMeta::amount("tax", "Податок")
            .hint("Загальна")
            .worded(Visibility::fop(), Some("ФОП"), None)
            .worded(
                Visibility::flag(ProfileFlag::SingleTax3),
                Some("Група 3"),
                Some("Ряд."),
            );
        let wire = serde_json::to_value(&f).unwrap();
        assert_eq!(
            wire["wordings"],
            json!([
                {"applies": {"op": "FLAG", "name": "entrepreneur"}, "label": "ФОП"},
                {"applies": {"op": "FLAG", "name": "singleTax3"}, "label": "Група 3", "hint": "Ряд."}
            ])
        );
        fn with<'a>(flags: &'a [ProfileFlag]) -> impl Fn(&Visibility) -> bool + 'a {
            move |w: &Visibility| w.holds_by(&|x| flags.contains(&x))
        }
        assert_eq!(
            f.wording_for(with(&[ProfileFlag::Fop, ProfileFlag::SingleTax3])),
            ("ФОП", Some("Загальна"))
        );
        assert_eq!(
            f.wording_for(with(&[ProfileFlag::SingleTax3])),
            ("Група 3", Some("Ряд."))
        );
        assert_eq!(f.wording_for(with(&[])), ("Податок", Some("Загальна")));
        let t = TableMeta::new("own", "Власні", vec![]).applies(Visibility::fop());
        assert_eq!(
            serde_json::to_value(&t).unwrap()["applies"],
            json!({"op": "FLAG", "name": "entrepreneur"})
        );
    }

    #[test]
    fn build_rejects_conditions_on_unknown_fields() {
        struct M;
        impl crate::Module for M {
            fn manifest(&self) -> crate::platform::manifest::Manifest {
                crate::platform::manifest::Manifest::new("test", "test")
                    .applies_to_all("тестова реєстрація")
                    .version("0.1.0")
                    .of_tests()
            }
            fn register(&self, m: &mut crate::platform::app::ModuleBuilder<'_>) {
                let mut app = m.app().core();
                app.catalog(
                    CatalogTypeMeta::of("bad", "Е", "Е")
                        .field(
                            FieldMeta::string("x", "X")
                                .required_when(Condition::field_in("nope", &["A"])),
                        )
                        .table(TableMeta::new(
                            "rows",
                            "Рядки",
                            vec![
                                FieldMeta::string("y", "Y")
                                    .read_only_when(Condition::field_in("x", &["A"])),
                            ],
                        )),
                );
            }
        }
        let text = crate::App::builder()
            .platform(crate::EngineModule)
            .module(M)
            .build()
            .err()
            .map(|e| e.to_string())
            .unwrap_or_default();
        assert!(
            text.contains("catalog `bad`: field `x`, `requiredWhen` reads unknown field `nope`"),
            "{text}"
        );
        assert!(
            text.contains(
                "field `y` has `readOnlyWhen`, which is supported for header and card fields only"
            ),
            "{text}"
        );
    }
}
