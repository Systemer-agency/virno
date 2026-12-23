//! Catalogs (довідники): generic storage in `pri_core_catalog_items`, validation by metadata and
//! type-specific hooks.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use kernel::Id;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::ctx::{ReadCtx, WriteCtx, now_ts};
use crate::error::{Error, FieldError, Result};
use crate::fields::{Fields, Row};
use crate::meta::CatalogTypeMeta;
use crate::platform::sql::{self, Sql, SqlParams};
use crate::platform::verdict::capture;
use crate::validation;

/// What [`CatalogType::check`] reports: errors and warnings in call order, with item paths
/// (`data.<field>`, `data.<table>[i].<field>`, `name`, `code`). It is the same collector that a
/// document's owner has ([`crate::document::DocChecks`]): in [`Phase::Edit`] everything becomes a
/// warning in the response; in [`Phase::Commit`] and [`Phase::Withdraw`] errors block (1001).
pub type CardChecks = crate::document::DocChecks;

/// What [`CatalogType::view`] adds to the card shown through the API: the states of its fields
/// (`fieldStates` of `catalog.get`; form-relative paths: `account`, `children/0/name`). It is the
/// same collector that a document's owner has ([`crate::document::DocView`]).
pub type CardView = crate::document::DocView;

pub use crate::platform::extension::Phase;

/// Behaviour of a catalog type: its metadata and its owner's methods, modeled on those of an
/// extension and of a document owner: [`CatalogType::fill`], [`CatalogType::check`] in a [`Phase`]
/// and [`CatalogType::view`] with `&dyn PostingReads`. They can read but not write. Declarative
/// types can register a bare [`CatalogTypeMeta`].
///
/// | method | when | was |
/// |---|---|---|
/// | `fill` | `catalog.save`, before the generic checks, before `fill` of the extensions | `before_save` |
/// | `check(Phase::Edit)` | every card the API returns (`warnings` next to `data`), after the field checks of the metadata and before the extensions | `warnings` |
/// | `check(Phase::Commit)` | `catalog.save`, with the generic checks of the card (without the values they refuse): errors block (1001), before the invariants and the extensions | `validate` |
/// | `check(Phase::Withdraw)` | the deletion mark of a card, before the extensions | — |
/// | `view` | `fieldStates` of `catalog.get`, after the generic states and before those of the extensions | `field_states` |
///
/// The methods in the «was» column no longer exist: a type that still implements one does not
/// compile, so a check it intends is never silently dropped. A hook that writes through the
/// connection does not compile either.
///
/// ```
/// # use engine::prelude::*;
/// use engine::catalog::{CardChecks, Phase};
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn fill(&self, _: &dyn PostingReads, item: &mut CatalogItem) -> Result<()> {
///         item.name = item.name.trim().to_string();
///         Ok(())
///     }
///     fn check(&self, _: &dyn BoundedReads, item: &CatalogItem, phase: Phase, out: &mut CardChecks) -> Result<()> {
///         match phase {
///             Phase::Commit => {}
///             Phase::Edit | Phase::Withdraw => return Ok(()),
///         }
///         if item.code.len() != 2 {
///             out.error(FieldError::new("code", "Код має дві цифри"));
///         }
///         Ok(())
///     }
/// }
/// ```
///
/// A hook reads through `&dyn PostingReads`, which has no connection:
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// use engine::catalog::{CardChecks, Phase};
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn check(&self, r: &dyn PostingReads, _: &CatalogItem, _: Phase, _: &mut CardChecks) -> Result<()> {
///         r.conn().execute("INSERT INTO yy_data (v) VALUES ('x')", [])?;
///         Ok(())
///     }
/// }
/// ```
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn fill(&self, r: &dyn PostingReads, _: &mut CatalogItem) -> Result<()> {
///         r.conn().execute("INSERT INTO yy_data (v) VALUES ('x')", [])?;
///         Ok(())
///     }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn before_save(&self, _: &ReadCtx<'_>, _: &mut CatalogItem) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn validate(&self, _: &ReadCtx<'_>, _: &CatalogItem) -> Result<()> { Ok(()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn warnings(&self, _: &ReadCtx<'_>, _: &CatalogItem) -> Result<Vec<FieldError>> { Ok(Vec::new()) }
/// }
/// ```
///
/// ```compile_fail,E0407
/// # use engine::prelude::*;
/// struct T;
/// impl CatalogType for T {
///     fn meta(&self) -> CatalogTypeMeta {
///         CatalogTypeMeta::of("t", "Т", "Т")
///     }
///     fn field_states(&self, _: &ReadCtx<'_>, _: &CatalogItem) -> Result<Vec<(String, engine::field_states::FieldState)>> { Ok(Vec::new()) }
/// }
/// ```
#[engine_macros::scoped]
pub trait CatalogType: Send + Sync {
    fn meta(&self) -> CatalogTypeMeta;

    /// Fills the card fields of a new item from the text typed in a picker (`catalog.new {name}`),
    /// for a type that composes its name on save ([`CatalogTypeMeta::name_computed`]): «Шевчук
    /// Олена» → a person's last and first name. Does nothing by default.
    fn fill_from_name(&self, _item: &mut CatalogItem, _name: &str) {}

    /// Normalizes an item before its checks on `catalog.save` (uppercase a code, fill derived
    /// data). An [`Error::Validation`] rejects the item before the generic checks. Default:
    /// nothing to fill.
    fn fill(&self, _r: &dyn crate::posting::PostingReads, _item: &mut CatalogItem) -> Result<()> {
        Ok(())
    }

    /// The item's checks in a phase (the engine does the generic required/format checks).
    /// [`Phase::Edit`]: the warnings of every card the API returns (they never block; `warnings`
    /// next to `data`); the field checks of the metadata, [`crate::meta::FieldMeta::check`], come
    /// before them. [`Phase::Commit`]: the rules of `catalog.save`, run once the card fields are
    /// valid. [`Phase::Withdraw`]: before a card gets the deletion mark. Paths are item paths:
    /// `data.<field>`, `name`, `code`. Default: nothing to check.
    fn check(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _item: &CatalogItem,
        _phase: Phase,
        _out: &mut CardChecks,
    ) -> Result<()> {
        Ok(())
    }

    /// Item checks that read the history of the books or other objects (the scans of
    /// [`crate::posting::PostingReads`]). They run only in `catalog.save` ([`Phase::Commit`]),
    /// after [`CatalogType::check`]; never for a displayed card and never for the deletion mark,
    /// whose rule `availableActions` shows on every row of a list and which therefore reads by key.
    /// Default: nothing to check.
    fn check_books(
        &self,
        _r: &dyn crate::posting::PostingReads,
        _item: &CatalogItem,
        _phase: Phase,
        _out: &mut CardChecks,
    ) -> Result<()> {
        Ok(())
    }

    /// A card that the item must reference and that the save links or creates before its checks:
    /// the natural person of an employee, made from the full name and РНОКПП, no matter how the
    /// employee is written (the card, `Ins` from an order, the API, a seeder). The type decides
    /// from reads and the save does the writing ([`LinkedCard`]), so the type stays read-only.
    /// `None` means there is nothing to link (the field is filled, or the data do not allow it, and
    /// then the type's own rules say what is missing). Not asked for a group. Default: nothing.
    fn linked_card(
        &self,
        _r: &dyn crate::posting::PostingReads,
        _item: &CatalogItem,
    ) -> Result<Option<LinkedCard>> {
        Ok(None)
    }

    /// The states of the card fields that depend on more than the form (`fieldStates` of
    /// `catalog.get`, [`crate::field_states`]): form-relative paths (`account`,
    /// `children/0/name`). The type enforces them in `check(Commit)` itself. Default: the form
    /// alone.
    fn view(
        &self,
        _r: &dyn crate::posting::BoundedReads,
        _item: &CatalogItem,
        _out: &mut CardView,
    ) -> Result<()> {
        Ok(())
    }
}

/// The warnings for a card a user saves: [`CatalogType::check`] and [`CatalogType::check_books`] of
/// its type in [`Phase::Commit`] with the warnings shown, then those of its extensions. They run
/// after the save, for the `catalog.save` response (the card's form does not include the warnings
/// that read other objects). The save has already judged the errors. The hooks of the pass share
/// one read-only window (`ReadOnlyPhase`), however many extensions there are.
pub(crate) fn save_warnings(
    r: &crate::ctx::ReadCtx<'_>,
    item: &CatalogItem,
) -> Result<Vec<crate::error::FieldError>> {
    let _hold = crate::posting::ReadOnlyPhase::begin(r.conn());
    let mut out = Vec::new();
    if let Ok(ty) = r.app().catalog_type(&item.catalog_type) {
        let mut checks = CardChecks::showing(Phase::Commit);
        ty.check(r, item, Phase::Commit, &mut checks)?;
        ty.check_books(r, item, Phase::Commit, &mut checks)?;
        out.extend(checks.warnings_only());
    }
    out.extend(crate::platform::extension::runtime::card_save_warnings(
        r, item,
    )?);
    Ok(out)
}

/// The card an item must reference ([`CatalogType::linked_card`]). The save puts the id of an
/// existing card or of a new one into `field`. It saves a new card first, with that card's own
/// checks, in the item's transaction, so a rejected item leaves no new card.
#[derive(Debug, Clone)]
pub enum LinkedCard {
    /// An existing card (the person with the same РНОКПП).
    Existing { field: &'static str, id: Id },
    /// A new card of `catalog_type`.
    New {
        field: &'static str,
        catalog_type: &'static str,
        input: CatalogItemInput,
    },
}

/// [`CatalogType::check`] of `ty` in a blocking phase ([`Phase::Commit`], [`Phase::Withdraw`]):
/// `Err` with the errors (exactly the returned result when none is added).
pub(crate) fn check_card_blocking(
    r: &dyn crate::posting::PostingReads,
    ty: &dyn CatalogType,
    item: &CatalogItem,
    phase: Phase,
) -> Result<()> {
    let mut out = CardChecks::new(phase);
    let res = match ty.check(r, item, phase, &mut out) {
        // The history scans run in `catalog.save` only, not when setting the deletion mark.
        Ok(()) if phase == Phase::Commit => ty.check_books(r, item, phase, &mut out),
        e => e,
    };
    out.into_result(res)
}

/// [`CatalogType::check`] of `ty` in [`Phase::Edit`]: the warnings of the answer.
pub(crate) fn check_card_edit(
    r: &dyn crate::posting::BoundedReads,
    ty: &dyn CatalogType,
    item: &CatalogItem,
) -> Result<Vec<FieldError>> {
    let mut out = CardChecks::new(Phase::Edit);
    let res = ty.check(r, item, Phase::Edit, &mut out);
    out.into_warnings(res)
}

/// [`CatalogType::view`] of `ty`: the states of the fields, in order.
pub(crate) fn view_card(
    r: &dyn crate::posting::BoundedReads,
    ty: &dyn CatalogType,
    item: &CatalogItem,
) -> Result<Vec<(String, crate::field_states::FieldState)>> {
    let mut out = CardView::new();
    ty.view(r, item, &mut out)?;
    Ok(out.states)
}

/// What [`fill_card`] does with a step that refuses the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FillRun {
    /// `catalog.save`: the refusal is the answer (the card is not saved).
    Save,
    /// The form before the save (`choice.links.calculate`). The card is half typed, so a step that
    /// rejects it changes nothing and the next step runs; a program failure is still returned.
    Preview,
}

/// Computes the derived data of a card in the order `catalog.save` uses: [`CatalogType::fill`] of
/// the type, then the `fill` of the extensions and other modules
/// ([`crate::app::App::catalog_before_save_hooks`]). The same pipeline shows the form what the save
/// will write ([`FillRun::Preview`]): «Рахунок зносу» of a fixed asset after «Рахунок обліку», «МФО
/// банку» after the IBAN.
pub(crate) fn fill_card(
    ctx: &ReadCtx<'_>,
    ty: &dyn CatalogType,
    item: &mut CatalogItem,
    run: FillRun,
) -> Result<()> {
    let app = ctx.app();
    let meta = app.catalog_meta(&item.catalog_type);
    let step = |item: &mut CatalogItem, f: &dyn Fn(&mut CatalogItem) -> Result<()>| match run {
        FillRun::Save => f(item).map_err(|e| match meta {
            Some(meta) => in_card_paths(meta, e),
            None => e,
        }),
        FillRun::Preview => {
            let mut next = item.clone();
            match f(&mut next) {
                Ok(()) => {
                    *item = next;
                    Ok(())
                }
                // The step rejects the card data: the save will report it.
                Err(e) if refuses_card(&e) => Ok(()),
                Err(e) => Err(e),
            }
        }
    };
    // Non-manual derived fields are computed before the type fills the rest, and only by their own
    // rules: the fill of the type and of the hooks leaves them unchanged.
    let meta = app.catalog_meta(&item.catalog_type).filter(|m| {
        !item.is_group && crate::platform::meta::derived::has_derived(&m.fields, &m.tables)
    });
    let before = match meta {
        Some(m) => {
            derive_card(ctx, m, item)?;
            Some(card_derived(m, item))
        }
        None => None,
    };
    // Only the derive pass writes the marks of the derived fields: a step that drops or changes
    // them is a program fault (the manual mark and the stamp of an extension field must not be
    // lost, as on the employee card).
    let marks = |i: &CatalogItem| {
        [
            crate::platform::meta::derived::MANUAL,
            crate::platform::meta::derived::DERIVED,
        ]
        .map(|k| i.data.get(k).cloned())
    };
    let kept = |i: &CatalogItem, before: &[Option<Value>; 2], what: &str| -> Result<()> {
        if meta.is_some() && marks(i) != *before {
            return Err(Error::Internal(format!(
                "catalog `{}`: {what} changed the marks of the derived fields (`manualFields`, `derivedValues`)",
                i.catalog_type
            )));
        }
        Ok(())
    };
    let before_marks = marks(item);
    step(item, &|i| ty.fill(ctx, i))?;
    kept(item, &before_marks, "the fill of the type")?;
    for (n, hook) in app
        .catalog_before_save_hooks(&item.catalog_type.clone())
        .enumerate()
    {
        step(item, &|i| hook(ctx, i))?;
        kept(item, &before_marks, &format!("the before-save hook #{n}"))?;
    }
    if let (Some(m), Some(before)) = (meta, &before) {
        crate::platform::meta::derived::guard_unchanged(
            &format!("catalog `{}`", m.code),
            before,
            &card_derived(m, item),
        )?;
    }
    Ok(())
}

/// The rows of a card's tables that have derived columns, split out of `data` (they are stored in
/// `data.<table>`).
fn card_tables(meta: &CatalogTypeMeta, data: &Row) -> indexmap::IndexMap<String, Vec<Row>> {
    meta.tables
        .iter()
        .filter(|t| t.fields.iter().any(|f| f.derive.is_some()))
        .map(|t| {
            let rows = match data.get(&t.name) {
                Some(Value::Array(rows)) => {
                    rows.iter().filter_map(|r| r.as_object().cloned()).collect()
                }
                // saturate: a card without the table has no rows
                _ => Vec::new(),
            };
            (t.name.clone(), rows)
        })
        .collect()
}

/// The derived fields of a card that are not manual ([`crate::platform::meta::derived`]),
/// on the day of the program.
pub(crate) fn derive_card(
    ctx: &ReadCtx<'_>,
    meta: &CatalogTypeMeta,
    item: &mut CatalogItem,
) -> Result<()> {
    let mut tables = card_tables(meta, &item.data);
    // Comparing with the stored card shows what the user typed: a value the stored card already
    // holds is stale.
    let stored = ctx.catalog_item_opt(&item.id)?;
    let stored_tables = stored.as_ref().map(|s| card_tables(meta, &s.data));
    crate::platform::meta::derived::derive_form(
        ctx,
        crate::platform::meta::derived::FormOf {
            form: &meta.code,
            id: Some(item.id),
            based_on: None,
            org: match item.org {
                Some(org) => Some(org),
                None => item.data.get_id("org")?,
            },
            date: Some(ctx.today()),
            code: Some(item.code.as_str()).filter(|c| !c.is_empty()),
        },
        &meta.fields,
        &meta.tables,
        &mut item.data,
        &mut tables,
        crate::platform::meta::derived::StoredForm::of_card(
            stored.as_ref().map(|s| &s.data),
            stored_tables.as_ref(),
        ),
    )?;
    for (name, rows) in tables {
        item.data.insert(
            name,
            Value::Array(rows.into_iter().map(Value::Object).collect()),
        );
    }
    Ok(())
}

/// Rewrites the field names in a card data error to card paths. A strict read of the data
/// (`data_draft().strict()`, `TypedRow`) in a save step names a field by its bare key
/// (`counterparty`). Such steps are the `fill` of the type and of other modules ([`fill_card`]),
/// the linked card (`CatalogType::linked_card`) and the rules of the type and of other modules
/// (`WriteCtx::card_rule_errors`). The save responds with card paths (`data.counterparty`), so the
/// message merges with the generic error of the same field (one per field) and the form shows it at
/// that field. A key belongs to the data if the card declares it (a field, a table part or a
/// service key of `meta`, including the extensions'), so the probe without the rejected values gets
/// the same names. A path of the card itself (`name`, `code`, `parent`, `subtype`) or one already
/// under `data` stays unchanged.
pub(crate) fn in_card_paths(meta: &CatalogTypeMeta, e: Error) -> Error {
    let Error::Validation { messages } = e else {
        return e;
    };
    Error::Validation {
        messages: messages
            .into_iter()
            .map(|m| in_card_path(meta, m))
            .collect(),
    }
}

/// [`in_card_paths`] of one message.
pub(crate) fn in_card_path(meta: &CatalogTypeMeta, m: FieldError) -> FieldError {
    // The field key: `goods[0].qty` → `goods`, `address.city` → `address`.
    let key = match m.field.split_once(['[', '.']) {
        Some((key, _)) => key,
        None => m.field.as_str(),
    };
    let of_data = meta.fields.iter().any(|f| f.name == key)
        || meta.tables.iter().any(|t| t.name == key)
        || meta.service_keys.iter().any(|k| k == key);
    if of_data && !m.field.starts_with("data.") {
        FieldError {
            field: format!("data.{}", m.field),
            ..m
        }
    } else {
        m
    }
}

/// Removes from the data of `item` every value that the messages in `refused` name (`data.<field>`,
/// `data.<table>[i].<field>`; naming a part of a composite field removes the whole field). The
/// result is the probe of `catalog.save`: the type's own rules judge it alongside the generic card
/// checks, so all field errors come at once. Messages about the card itself (`name`, `code`,
/// `parent`) remove nothing.
pub(crate) fn without_refused_values<'e>(
    item: &mut CatalogItem,
    refused: impl IntoIterator<Item = &'e FieldError>,
) {
    use crate::platform::meta::choice::{Loc, parse_path};
    for m in refused {
        let Some(path) = m.field.strip_prefix("data.") else {
            continue;
        };
        let Some((loc, field)) = parse_path(path) else {
            continue;
        };
        let key = match field.split_once('.') {
            Some((whole, _)) => whole,
            None => &field,
        };
        match loc {
            Loc::Header => {
                item.data.remove(key);
            }
            Loc::Row(table, i) => {
                if let Some(Value::Object(row)) = item
                    .data
                    .get_mut(&table)
                    .and_then(Value::as_array_mut)
                    .and_then(|rows| rows.get_mut(i))
                {
                    row.remove(key);
                }
            }
        }
    }
}

fn card_derived(meta: &CatalogTypeMeta, item: &CatalogItem) -> Vec<(String, Option<Value>, bool)> {
    crate::platform::meta::derived::snapshot(
        &meta.fields,
        &meta.tables,
        &item.data,
        &card_tables(meta, &item.data),
    )
}

/// Whether `e` is a rejection of the card data (the save will report it) rather than a program
/// failure. The form before the save ([`FillRun::Preview`], [`shown_data`] of a half typed card)
/// skips such errors.
pub(crate) fn refuses_card(e: &Error) -> bool {
    match e {
        Error::Validation { .. }
        | Error::NotFound { .. }
        | Error::Business(_)
        | Error::Refused { .. }
        | Error::Conflict { .. }
        | Error::PeriodLocked { .. }
        | Error::InsufficientStock { .. }
        // An unreadable stored value of the card: the save that fixes the card reports it.
        | Error::Damaged { .. } => true,
        Error::InvalidParams(_)
        | Error::MethodNotFound(_)
        | Error::Internal(_)
        | Error::Fatal(_)
        | Error::Integrity { .. }
        | Error::Auth { .. }
        | Error::Busy { .. } => false,
    }
}

/// The data of `item` as the API shows it: the stored data with the type's computed fields
/// ([`crate::AppBuilder::catalog_computed`]: the `values` of the extensions, for example the method
/// of the accounting policy on a card of low-value assets). `catalog.get`, `catalog.list` and the
/// form before the save ([`crate::choice::card_preview`]) show the same.
pub(crate) fn shown_data(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Row> {
    let mut data = item.data.clone();
    for hook in ctx.app().catalog_computed_hooks(&item.catalog_type) {
        hook(ctx, item, &mut data)?;
    }
    Ok(data)
}

/// The name that a filling link of the type ([`CatalogTypeMeta::name_fill_from`]) currently gives
/// the card, together with that link: the first link whose field holds an object with a non-blank
/// `attr`. While there is one, the card takes the object's name, which is read-only on the form
/// ([`name_link_state`]) and written on save. `None` means the name is typed.
pub(crate) fn linked_name<'m>(
    ctx: &ReadCtx<'_>,
    meta: &'m CatalogTypeMeta,
    data: &Row,
) -> Result<Option<(&'m crate::meta::FillFrom, String)>> {
    for link in &meta.name_fill_from {
        // saturate(input): validating the field reports a damaged reference (the save fills the
        // name before it validates); such a reference names no card to fill from
        let Ok(Some(id)) = data.get_id(&link.field) else {
            continue;
        };
        if let Some(name) = ctx
            .catalog_item_opt(&id)?
            .map(|s| s.attr_text(&link.attr).trim().to_string())
            .filter(|n| !n.is_empty())
        {
            return Ok(Some((link, name)));
        }
    }
    Ok(None)
}

/// The name from a filling link ([`linked_name`]) plus the bracketed note of the current name
/// («Бондар Олег Іванович (сумісництво)» stays that way with the individual «Бондар Олег
/// Іванович»).
pub(crate) fn with_record_note(linked: String, current: &str) -> String {
    let current = current.trim();
    // The note starts at an ASCII space: a boundary of a character.
    match current.rfind(" (").and_then(|i| current.get(i..)) {
        Some(note) if note.ends_with(')') && !linked.ends_with(')') => format!("{linked}{note}"),
        Some(_) | None => linked,
    }
}

/// The state of the standard `name` field while a filling link provides it ([`linked_name`]):
/// read-only, with its source, the card that the link field points to («Фізична особа»).
pub(crate) fn name_link_state(
    meta: &CatalogTypeMeta,
    link: &crate::meta::FillFrom,
) -> crate::field_states::FieldState {
    // `App::build` checks that the field of a link is a field of the type
    let source = match meta.fields.iter().find(|f| f.name == link.field) {
        Some(f) => f.label.as_str(),
        None => link.field.as_str(),
    };
    crate::field_states::FieldState::read_only().with_hint(format!(
        "Заповнюється з картки «{source}» і змінюється в ній"
    ))
}

impl CatalogType for CatalogTypeMeta {
    fn meta(&self) -> CatalogTypeMeta {
        self.clone()
    }
}

/// A stored catalog item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItem {
    pub id: Id,
    #[serde(rename = "type")]
    pub catalog_type: String,
    pub code: String,
    pub name: String,
    pub parent: Option<Id>,
    pub is_group: bool,
    /// The type of the item within its catalog (the column `subtype`): the code of the analytic
    /// type of an `analytic_object`, `None` for every other catalog
    /// ([`crate::meta::CatalogTypeMeta::subtyped`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtype: Option<String>,
    /// Organization of org-scoped types (mirrors `data.org`).
    pub org: Option<Id>,
    pub deletion_mark: bool,
    pub data: Row,
    pub created_at: String,
    pub updated_at: String,
    /// Optimistic lock and the number of the last version in `pri_core_catalog_versions`.
    #[serde(default = "first_version")]
    pub version: i64,
    #[serde(default, skip_serializing)]
    pub created_by: Option<Id>,
    #[serde(default, skip_serializing)]
    pub updated_by: Option<Id>,
}

fn first_version() -> i64 {
    1
}

impl CatalogItem {
    /// A new, unsaved item.
    pub fn new(catalog_type: &str, name: &str) -> Self {
        CatalogItem {
            id: Id::new(),
            catalog_type: catalog_type.to_string(),
            code: String::new(),
            name: name.to_string(),
            parent: None,
            is_group: false,
            subtype: None,
            org: None,
            deletion_mark: false,
            data: Row::new(),
            created_at: String::new(),
            updated_at: String::new(),
            version: 1,
            created_by: None,
            updated_by: None,
        }
    }

    /// The text of an attribute of the item as filling links read it: the standard `code` and
    /// `name`, else the data field (empty when absent).
    pub fn attr_text(&self, attr: &str) -> String {
        match attr {
            "code" => self.code.clone(),
            "name" => self.name.clone(),
            _ => match self.data.get(attr) {
                Some(Value::String(s)) => s.clone(),
                Some(Value::Null) | None => String::new(),
                Some(v) => v.to_string(),
            },
        }
    }

    pub fn with_code(mut self, code: &str) -> Self {
        self.code = code.to_string();
        self
    }

    pub fn with_data(mut self, data: Value) -> Self {
        if let Value::Object(m) = data {
            self.data = m;
        }
        self
    }
}

/// Input of `catalog.save`.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogItemInput {
    #[serde(default)]
    pub id: Option<Id>,
    #[serde(default)]
    pub code: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub parent: Option<Id>,
    #[serde(default)]
    pub is_group: Option<bool>,
    /// The item's type within its catalog (subtyped catalogs only): set when the item is created;
    /// for a stored item it can change only while the item is unused.
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub data: Option<Row>,
    /// The version the form is based on: a different stored version is a conflict (1005).
    /// Without it the item is saved without the check (YAML, seeders, older clients).
    #[serde(default)]
    pub version: Option<i64>,
}

/// Filter of [`ReadCtx::catalog_list`].
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
// Independent switches of a list request of a catalog (two of them tri-state), each a parameter of
// the API.
pub struct CatalogFilter {
    #[serde(rename = "type")]
    pub catalog_type: String,
    #[serde(default)]
    pub org: Option<Id>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub parent: Option<Id>,
    #[serde(default)]
    pub include_deleted: bool,
    #[serde(default)]
    pub groups_only: bool,
    /// The items of one type within a subtyped catalog.
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub offset: Option<i64>,
    /// «One of» on data fields: `{"kind": ["PURCHASE", "OTHER"]}`. Field names must be fields of
    /// the catalog type (`code` and `name` are columns, not data); values compare as JSON text.
    /// An empty list matches nothing.
    #[serde(default)]
    pub data_in: IndexMap<String, Vec<Value>>,
    /// «None of» on data fields (a missing field matches).
    #[serde(default)]
    pub data_not_in: IndexMap<String, Vec<Value>>,
    /// Value of a data field missing in a stored item (the metadata default) for
    /// `data_in` / `data_not_in`: `COALESCE(json_extract(data, '$.f'), default)`.
    #[serde(default)]
    pub data_defaults: IndexMap<String, Value>,
    /// Only these items (`Some(empty)` matches nothing).
    #[serde(default)]
    pub ids: Option<HashSet<Id>>,
    /// Never these items.
    #[serde(default)]
    pub ids_not: HashSet<Id>,
    /// Only groups (`Some(true)`) or only elements (`Some(false)`).
    #[serde(default)]
    pub is_group: Option<bool>,
    /// Sort key: `code`, `name` or a data field of the type; `None` sorts by name. Groups always
    /// come first (as in 1C); ties are broken by name and id.
    #[serde(default)]
    pub order_by: Option<String>,
    /// Direction of `order_by`; `None` means ascending.
    #[serde(default)]
    pub ascending: Option<bool>,
    /// Without `offset`, returns the page with this item in its middle (a picker opens on the value
    /// of its field, as in BAS). If the filter excludes the item, returns the first page.
    #[serde(default)]
    pub around: Option<Id>,
}

impl CatalogFilter {
    /// Adds a picker's resolved choice conditions (`catalog.list {choice}`) to the filter: lists
    /// for the same field are intersected, and the organization in the conditions wins.
    pub fn apply_conds(&mut self, conds: &crate::choice::ListConds) {
        if conds.nothing {
            self.ids = Some(HashSet::new());
        }
        if conds.org.is_some() {
            self.org = conds.org;
        }
        // The list of one analytic type shows only its items, regardless of the `subtype` the
        // client sends.
        if let Some(subtype) = &conds.catalog_subtype {
            match &self.subtype {
                Some(own) if own != subtype => self.ids = Some(HashSet::new()),
                _ => self.subtype = Some(subtype.clone()),
            }
        }
        merge_in(&mut self.data_in, &conds.data_in);
        for (k, v) in &conds.data_not_in {
            let e = self.data_not_in.entry(k.clone()).or_default();
            e.extend(
                v.iter()
                    .filter(|x| !e.contains(x))
                    .cloned()
                    .collect::<Vec<_>>(),
            );
        }
        for (k, v) in &conds.data_defaults {
            self.data_defaults
                .entry(k.clone())
                .or_insert_with(|| v.clone());
        }
        merge_ids(&mut self.ids, conds.ids.as_ref());
        self.ids_not.extend(conds.ids_not.iter().copied());
        if let Some(g) = conds.is_group {
            match self.is_group {
                Some(own) if own != g => self.ids = Some(HashSet::new()),
                _ => self.is_group = Some(g),
            }
        }
    }
}

/// `into[k] ∩= from[k]` for every key of `from`.
pub(crate) fn merge_in(
    into: &mut IndexMap<String, Vec<Value>>,
    from: &IndexMap<String, Vec<Value>>,
) {
    for (k, v) in from {
        match into.get_mut(k) {
            Some(own) => own.retain(|x| v.contains(x)),
            None => {
                into.insert(k.clone(), v.clone());
            }
        }
    }
}

/// `into ∩= from` for optional id sets (`None`: no restriction).
pub(crate) fn merge_ids(into: &mut Option<HashSet<Id>>, from: Option<&HashSet<Id>>) {
    if let Some(from) = from {
        *into = Some(match into.take() {
            Some(own) => own.intersection(from).copied().collect(),
            None => from.clone(),
        });
    }
}

/// Parses `dataIn` into `{field: [values]}`: a single value counts as a one-element list, `null`
/// drops the field.
pub fn values_in(map: serde_json::Map<String, Value>) -> IndexMap<String, Vec<Value>> {
    map.into_iter()
        .filter_map(|(k, v)| match v {
            Value::Array(values) => Some((k, values)),
            Value::Null => None,
            single @ (Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                Some((k, vec![single]))
            }
        })
        .collect()
}

/// The SQL of a page of [`ReadCtx::catalog_list`] (`catalog_list_query`).
struct CatalogListQuery {
    p: SqlParams,
    where_sql: String,
    /// The parameters the conditions read (the first of `p`).
    where_params: usize,
    /// The sort terms, `(expression, ascending)`.
    order: Vec<(String, bool)>,
    order_sql: String,
    limit: i64,
    /// The parameters the page reads (the conditions and the rank of the search).
    select_params: usize,
    /// The placeholder for the item the page opens on (the last parameter).
    around: Option<String>,
    /// ` INDEXED BY <the index of the key>` for the first «one of» condition on a card key, so the
    /// list reads only the cards with those values instead of every card of the type in name order;
    /// empty if there is no such condition.
    indexed: String,
}

pub(crate) const ITEM_COLS: &str = "id, type, code, name, parent_id, is_group, org_id, data, deletion_mark, created_at, updated_at, version, created_by, updated_by, subtype";

pub(crate) fn row_to_item(r: &rusqlite::Row<'_>) -> rusqlite::Result<CatalogItem> {
    let data: String = r.get(7)?;
    Ok(CatalogItem {
        id: r.get(0)?,
        catalog_type: r.get(1)?,
        code: r.get(2)?,
        name: r.get(3)?,
        parent: r.get(4)?,
        is_group: r.get(5)?,
        org: r.get(6)?,
        // The platform writes item data as a JSON object: data that does not parse means a damaged
        // row and a read error, not an item without data.
        data: serde_json::from_str(&data)
            .map_err(|_| crate::error::DamagedRow::at(7, "дані елемента довідника"))?,
        deletion_mark: r.get(8)?,
        created_at: r.get(9)?,
        updated_at: r.get(10)?,
        version: r.get(11)?,
        created_by: r.get(12)?,
        updated_by: r.get(13)?,
        subtype: r.get(14)?,
    })
}

/// The rows of a catalog item's table part (`data.<table>`) that are sets of fields, each with its
/// index in the table. Other rows are skipped (the save reports them: «рядок N: очікується набір
/// полів»), and the rows after them keep their numbers.
fn table_rows<'a>(data: &'a Row, table: &str) -> impl Iterator<Item = (usize, &'a Row)> {
    data.get(table)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, r)| r.as_object().map(|r| (i, r)))
}

/// Whether the card fill error `m` refers to the table `table` (`data.<table>`, one of its rows or
/// a value in a row).
fn names_table(m: &FieldError, table: &str) -> bool {
    m.field
        .strip_prefix("data.")
        .and_then(|rest| rest.strip_prefix(table))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('['))
}

/// Removes the display keys the server computes from an object: `field$` and the document party
/// roles `field$role`, `field$role$`.
pub(crate) fn strip_display(row: &mut Row) {
    row.retain(|k, _| !k.ends_with('$') && !k.ends_with(crate::document::party::ROLE_SUFFIX));
}

impl ReadCtx<'_> {
    /// Catalog item by id (any type).
    pub fn catalog_item_opt(&self, id: &Id) -> Result<Option<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "catalog_item_opt");
        let item = self
            .conn()
            .prepare_cached(&format!(
                "SELECT {ITEM_COLS} FROM pri_core_catalog_items WHERE id = ?1"
            ))?
            .query_row([id], row_to_item)
            .optional()?;
        // The read class for a verdict is the card's catalog (every catalog if the card is not
        // found, `platform::verdict::capture::own`).
        if let Some(item) = &item {
            capture::note_cards(
                self.capture_key(),
                &item.catalog_type,
                capture::Rows::of_card(item.org.as_ref()),
            );
            capture::note_card_id(self.capture_key(), &item.catalog_type, &item.id);
        }
        Ok(item)
    }

    /// Records which cards a read of `catalog_type` with `org` covers
    /// (`platform::verdict::capture`).
    pub(crate) fn cards_read(&self, catalog_type: &str, org: Option<&Id>) {
        let scoped = self
            .app()
            .catalog_meta(catalog_type)
            .is_some_and(|m| m.org_scoped);
        capture::note_cards(
            self.capture_key(),
            catalog_type,
            capture::Rows::of(scoped, org),
        );
        capture::note_cards_bulk(self.capture_key(), catalog_type);
    }

    /// [`ReadCtx::cards_read`] of a list found by the values of its fields (`catalog_list` with
    /// `data_in`): the cards are not read in bulk ([`capture::note_cards_by_field`]).
    fn cards_read_by_field(&self, catalog_type: &str, org: Option<&Id>) {
        let scoped = self
            .app()
            .catalog_meta(catalog_type)
            .is_some_and(|m| m.org_scoped);
        capture::note_cards(
            self.capture_key(),
            catalog_type,
            capture::Rows::of(scoped, org),
        );
    }

    /// Catalog item by id; `NotFound` when missing.
    pub fn catalog_item(&self, id: &Id) -> Result<CatalogItem> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "catalog_item");
        self.catalog_item_opt(id)?.ok_or_else(|| {
            Error::not_found("catalog", id, format!("Елемент довідника {id} не знайдено"))
        })
    }

    /// Catalog item of a given type by id; `NotFound` when missing or of another type.
    pub fn catalog_item_of(&self, catalog_type: &str, id: &Id) -> Result<CatalogItem> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "catalog_item_of");
        match self.catalog_item_opt(id)? {
            Some(item) if item.catalog_type == catalog_type => Ok(item),
            _ => {
                let label = self
                    .app()
                    .catalog_meta(catalog_type)
                    .map(|m| m.label.clone())
                    .unwrap_or_else(|| catalog_type.to_string());
                Err(Error::not_found(
                    "catalog",
                    id,
                    format!("Елемент довідника «{label}» {id} не знайдено"),
                ))
            }
        }
    }

    /// Finds an organization's catalog item by code, skipping items marked for deletion, using the
    /// index `(type, org_id, code)`; if the code repeats, returns the first created.
    pub fn catalog_by_org_code(
        &self,
        catalog_type: &str,
        org: &Id,
        code: &str,
    ) -> Result<Option<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "catalog_by_org_code");
        // The type's cards of `org`: a card not found now may be created later.
        self.cards_read(catalog_type, Some(org));
        Ok(self
            .conn()
            .prepare_cached(&by_org_code_sql())?
            .query_row(params![catalog_type, org, code], row_to_item)
            .optional()?)
    }

    /// First non-deleted item of a type with the given code.
    pub fn catalog_by_code(&self, catalog_type: &str, code: &str) -> Result<Option<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read =
            crate::platform::verdict::capture::method(self.capture_key(), "catalog_by_code");
        // Every card of the type with the code, of any organization.
        self.cards_read(catalog_type, None);
        Ok(self
            .conn()
            .prepare_cached(&format!(
                    // The query names the type index because it covers the code too
                    // (`type, org_id, code`): the name index of the lists (`ix_name_key`) also
                    // leads with the type, and without statistics the planner breaks such a tie by
                    // index order (golden `plans`).
                    "SELECT {ITEM_COLS} FROM pri_core_catalog_items INDEXED BY pri_core_catalog_items__ix_type
                     WHERE type = ?1 AND code = ?2 AND deletion_mark = 0 ORDER BY created_at LIMIT 1"
                ))?
            .query_row(params![catalog_type, code],
                row_to_item,
            )
            .optional()?)
    }

    /// Like [`catalog_by_code`](Self::catalog_by_code) but fails with `NotFound`.
    pub fn require_catalog_by_code(&self, catalog_type: &str, code: &str) -> Result<CatalogItem> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(
            self.capture_key(),
            "require_catalog_by_code",
        );
        self.catalog_by_code(catalog_type, code)?.ok_or_else(|| {
            Error::not_found(
                "catalog",
                code,
                format!("У довіднику «{catalog_type}» немає елемента з кодом «{code}»"),
            )
        })
    }

    /// The organizations of the database (not marked for deletion), by name. The read is bounded: a
    /// database keeps a handful of organizations, and the list does not grow with its documents.
    pub fn organizations(&self) -> Result<Vec<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "organizations");
        self.catalog_items("organization", None)
    }

    /// All cards of one of the program's classifier catalogs, including those marked for deletion,
    /// by code: merging a reference data set (`platform::reference::apply`) compares them with the
    /// set's rows.
    pub(crate) fn classifier_cards(&self, catalog_type: &str) -> Result<Vec<CatalogItem>> {
        self.cards_read(catalog_type, None);
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {ITEM_COLS} FROM pri_core_catalog_items
             WHERE type = ?1 AND is_group = 0 ORDER BY code, created_at"
        ))?;
        let rows = stmt.query_map(params![catalog_type], row_to_item)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// All non-deleted, non-group items of a type (optionally of an organization), by name.
    pub fn catalog_items(&self, catalog_type: &str, org: Option<&Id>) -> Result<Vec<CatalogItem>> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "catalog_items");
        self.cards_read(catalog_type, org);
        let mut stmt = self.conn().prepare_cached(&format!(
            "SELECT {ITEM_COLS} FROM pri_core_catalog_items
             WHERE type = ?1 AND deletion_mark = 0 AND is_group = 0 AND (?2 IS NULL OR org_id = ?2)
             ORDER BY ulower(name), id"
        ))?;
        let rows = stmt.query_map(params![catalog_type, org], row_to_item)?;
        let items: Vec<CatalogItem> = rows.collect::<rusqlite::Result<_>>()?;
        Ok(items)
    }

    /// Paged list for `catalog.list`. Returns `(items, total)`; the total is counted up to
    /// [`crate::usecase::TOTAL_PROBE`].
    ///
    /// Field names in `data_in` / `data_not_in` / `order_by` are checked against the type metadata
    /// (1001 on `dataIn` / `orderBy`). A `data_in` / `data_not_in` field must be a search key of
    /// the type (otherwise 1001 «поле не індексоване») and is read through its index. Ordering by
    /// name uses the stored `name_key` (its index); `around` counts the rows before the item in the
    /// order, without numbering the list.
    pub fn catalog_list(&self, filter: &CatalogFilter) -> Result<(Vec<CatalogItem>, i64)> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "catalog_list");
        let meta = self.app().catalog_meta(&filter.catalog_type);
        let by_field = !filter.data_in.is_empty()
            && filter.search.as_deref().is_none_or(|s| s.trim().is_empty());
        let read = if by_field {
            Self::cards_read_by_field
        } else {
            Self::cards_read
        };
        read(
            self,
            &filter.catalog_type,
            filter
                .org
                .as_ref()
                .filter(|_| meta.is_some_and(|m| m.org_scoped)),
        );
        // The cards found by the values of their fields alone (no search, no other condition of the
        // cards): which values (`calc_reads::unnamed`).
        if by_field {
            capture::note_cards_by_field(self.capture_key(), &filter.catalog_type, &filter.data_in);
        }
        let CatalogListQuery {
            p,
            where_sql,
            where_params,
            order,
            order_sql,
            limit,
            select_params,
            around,
            indexed,
        } = self.catalog_list_query(filter)?;
        let refs = p.refs();
        // The count has no order that would make the planner choose the page's name index, so
        // without a key index it is given the type index instead of leaving a tie between the two
        // (golden `plans`). The same holds with a search: the planner reads the cards of the type
        // and checks each against the search matches (`id IN (…)`) using whichever of the two
        // type-leading indexes comes first, so the index is named.
        let count_indexed = if indexed.is_empty() {
            " INDEXED BY pri_core_catalog_items__ix_type"
        } else {
            indexed.as_str()
        };
        // The total is counted only up to `TOTAL_PROBE`: a big catalog shows «понад 10 000» instead
        // of counting every card on every call.
        let total: i64 = self
            .conn()
            .prepare_cached(&format!(
                // sql-text: catalog_list_query composes the conditions from table columns, key
                // generator texts and the placeholders of `p`, never from request values
                "SELECT COUNT(*) FROM (SELECT 1 FROM pri_core_catalog_items{count_indexed} WHERE {where_sql} LIMIT {})",
                sql::int(crate::usecase::TOTAL_PROBE)
            ))?
            .query_row(&refs[..where_params], |r| r.get(0))?;
        let offset = match around {
            // saturate: an optional parameter: from the first row
            None => filter.offset.unwrap_or(0).max(0),
            Some(ph) => {
                // The item's position is the number of list rows before it in the order: each sort
                // term is compared with the item's (`me`), without numbering every row.
                let me: Vec<String> = order
                    .iter()
                    .enumerate()
                    .map(|(i, (e, _))| format!("{e} AS k{i}"))
                    .collect();
                let before: Vec<String> = order
                    .iter()
                    .enumerate()
                    .map(|(i, (e, asc))| {
                        let op = if *asc { "<" } else { ">" };
                        let mut and: Vec<String> = order[..i]
                            .iter()
                            .enumerate()
                            .map(|(j, (ej, _))| format!("{ej} IS me.k{j}"))
                            .collect();
                        and.push(format!("{e} {op} me.k{i}"));
                        format!("({})", and.join(" AND "))
                    })
                    .collect();
                let before_count: i64 = self
                    .conn()
                    .prepare_cached(&format!(
                        // sql-text: catalog_list_query composes the conditions from table columns,
                        // key generator texts and the placeholders of `p`, never from request
                        // values; plus its sort terms and the item's placeholder
                        "SELECT COUNT(*) FROM pri_core_catalog_items, \
                         (SELECT {} FROM pri_core_catalog_items WHERE id = {ph} AND {where_sql}) me \
                         WHERE {where_sql} AND ({})",
                        me.join(", "),
                        before.join(" OR ")
                    ))?
                    .query_row(refs.as_slice(), |r| r.get(0))?;
                // The last page ends at the end of a list counted exactly.
                let last = if total < crate::usecase::TOTAL_PROBE {
                    total - limit
                } else {
                    i64::MAX
                };
                // saturate: an item not in the list counts no row before it: the first page
                (before_count - limit / 2).min(last).max(0)
            }
        };
        let mut stmt = self.conn().prepare_cached(&format!(
            // sql-text: catalog_list_query composes the conditions from table columns, key
            // generator texts and the placeholders of `p`, never from request values; plus its sort
            // terms
            "SELECT {ITEM_COLS} FROM pri_core_catalog_items{indexed} WHERE {where_sql}
             ORDER BY {order_sql} LIMIT {} OFFSET {}",
            sql::int(limit),
            sql::int(offset)
        ))?;
        let rows = stmt.query_map(&refs[..select_params], row_to_item)?;
        let items: Vec<CatalogItem> = rows.collect::<rusqlite::Result<_>>()?;
        Ok((items, total))
    }

    /// The SQL of [`ReadCtx::catalog_list`]: the conditions, the order, the parameters.
    fn catalog_list_query(&self, filter: &CatalogFilter) -> Result<CatalogListQuery> {
        let meta = self.app().catalog_meta(&filter.catalog_type);
        let mut p = SqlParams::new();
        let ph = p.push(filter.catalog_type.clone());
        let mut conds = vec![format!("type = {ph}")];
        let mut indexed = String::new();
        if let Some(o) = filter.org.filter(|_| meta.is_some_and(|m| m.org_scoped)) {
            let ph = p.push(o);
            conds.push(format!("org_id = {ph}"));
        }
        // For the ranking below: the trimmed search text, the columns of the `searchBy` references
        // (their code and name) and whether the type has other `searchBy` fields.
        let mut searched: Option<(String, Vec<String>, bool)> = None;
        if let Some(s) = filter
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            // «Введення за рядком» searches the name, the code and the `searchBy` fields (ЄДРПОУ,
            // article, IBAN…), not the item's whole JSON, where the text would also match reference
            // ids and service fields. Case and the kind of apostrophe do not matter
            // (`kernel::search`). Every word of the text must be found, each in any of the searched
            // texts: «м. Києві» finds «ГУ ДПС У М.КИЄВІ», which is written without the space. The
            // search uses the indexes of the cards' searched texts (`catalog::texts`): a word of 3
            // or more characters matches anywhere in them («банк» finds «ПриватБанк», as in
            // BAS/1С), a word of 1–2 characters only at the start of a word. Matches are read by an
            // index, not by reading every card of the type. A type without metadata (no catalog of
            // the application) searches its code and name.
            let refs = match meta {
                Some(m) => texts::referenced_requisites(m),
                None => Vec::new(),
            };
            let mut ref_keys = Vec::new();
            for (field, target) in &refs {
                let key = self
                    .app()
                    .card_field_key(&filter.catalog_type, field)
                    .ok_or_else(|| {
                        Error::internal(format!(
                            "довідник «{}»: поле пошуку «{field}» — посилання, що не є ключем картки",
                            filter.catalog_type
                        ))
                    })?;
                ref_keys.push((key, *target));
            }
            for word in kernel::search::words(s) {
                let Some(own) = texts::cards_with_sql(word, None, Some(&ph), &mut p) else {
                    continue;
                };
                let mut found = vec![own];
                // A reference of `searchBy` (the currency of a bank account): the cards of its
                // catalog that have the word, then the cards that name them, by the key.
                for (key, target) in &ref_keys {
                    let target = p.push((*target).to_string());
                    if let Some(named) = texts::cards_with_sql(word, None, Some(&target), &mut p) {
                        found.push(crate::sql!(
                            "SELECT id FROM pri_core_catalog_items INDEXED BY {} WHERE {} AND {} IN ({})",
                            sql::card_key_index(key).sql_text(),
                            sql::card_key_condition(key).sql_text(),
                            sql::card_key_expr(key).sql_text(),
                            named.sql_text()
                        ));
                    }
                }
                conds.push(format!(
                    "id IN ({})",
                    Sql::join(found, " UNION ").sql_text()
                ));
            }
            let mut columns = Vec::new();
            for (key, _) in &ref_keys {
                // The code and the name of the element it names (`USD`), for the rank.
                for column in ["code", "name"] {
                    columns.push(format!(
                        "COALESCE((SELECT usearch(r.{column}) FROM pri_core_catalog_items r \
                         WHERE r.id = {}), '')",
                        sql::card_key_value_of_row(key).sql_text()
                    ));
                }
            }
            let own = meta.is_some_and(|m| texts::own_requisites(m).next().is_some());
            searched = Some((s.to_string(), columns, own));
        }
        if let Some(parent) = filter.parent {
            let ph = p.push(parent);
            conds.push(format!("parent_id = {ph}"));
        }
        if !filter.include_deleted {
            conds.push("deletion_mark = 0".into());
        }
        if filter.groups_only {
            conds.push("is_group = 1".into());
        }
        if let Some(subtype) = &filter.subtype {
            let ph = p.push(subtype.clone());
            conds.push(format!("subtype = {ph}"));
        }
        if let Some(g) = filter.is_group {
            conds.push(format!("is_group = {}", i64::from(g)));
        }
        let data_field = |param: &str, name: &str| -> Result<&crate::meta::FieldMeta> {
            meta.and_then(|m| m.fields.iter().find(|f| f.name == name))
                .ok_or_else(|| {
                    Error::field(
                        param,
                        format!(
                            "Довідник «{}» не має реквізиту «{name}»",
                            // saturate: a catalog without metadata is named by its code in the message
                            meta.map_or(filter.catalog_type.as_str(), |m| m.label.as_str())
                        ),
                    )
                })
        };
        // «One of» and «none of» on data fields work only on the cards' search keys (form A): the
        // key texts let the planner use its index, while a non-key field would require reading the
        // data of every card of the type. A card that never wrote the field reads as its default
        // (`data_defaults`), so blank cards are then included in the list.
        for (negate, map) in [(false, &filter.data_in), (true, &filter.data_not_in)] {
            for (name, values) in map {
                data_field("dataIn", name)?;
                let key = self
                    .app()
                    .card_field_key(&filter.catalog_type, name)
                    .ok_or_else(|| {
                        Error::field(
                            "dataIn",
                            format!("За полем «{name}» відбір недоступний: поле не індексоване"),
                        )
                    })?;
                if values.is_empty() {
                    conds.push(if negate { "1" } else { "0" }.to_string());
                    continue;
                }
                let blank = filter
                    .data_defaults
                    .get(name)
                    .is_some_and(|d| values.contains(d));
                let expr = sql::card_key_expr(key);
                let e = expr.sql_text();
                let cond = p.json_in(e, values, negate);
                conds.push(match (negate, blank) {
                    // A filled value: the rows of the partial index (its condition, as a text).
                    (false, false) => {
                        if indexed.is_empty() {
                            indexed =
                                format!(" INDEXED BY {}", sql::card_key_index(key).sql_text());
                        }
                        format!("{} AND {cond}", sql::card_key_condition(key).sql_text())
                    }
                    (false, true) => format!(
                        "{} AND ({cond} OR {e} IS NULL)",
                        sql::card_key_types(key).sql_text()
                    ),
                    // `cond` keeps blank values (`IS NULL OR NOT IN`)
                    (true, false) => cond,
                    (true, true) => format!("({e} IS NOT NULL AND {cond})"),
                });
            }
        }
        if let Some(ids) = &filter.ids {
            conds.push(p.ids_in("id", ids, false));
        }
        if !filter.ids_not.is_empty() {
            conds.push(p.ids_in("id", &filter.ids_not, true));
        }
        let where_sql = conds.join(" AND ");
        let where_params = p.values.len();
        // saturate: the parameter is optional, so the order is ascending unless requested otherwise
        let ascending = filter.ascending.unwrap_or(true);
        // The sort terms, `(expression, ascending)`: groups first (as in 1C), then the requested
        // key, with ties broken by name and id.
        let mut order: Vec<(String, bool)> = Vec::new();
        let key: Vec<(String, bool)> = match filter.order_by.as_deref().map(str::trim) {
            None | Some("") | Some("name") => vec![("name_key".into(), ascending)],
            Some("code") => vec![
                ("(code = '')".into(), true),
                ("ukey(code)".into(), ascending),
            ],
            Some(name) => {
                if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                    return Err(Error::field(
                        "orderBy",
                        format!("Некоректне ім'я поля для сортування «{name}»"),
                    ));
                }
                let f = data_field("orderBy", name)?;
                // The server sorts a list by any of its columns (`summary`, the columns of the
                // client's list; «таблиці сортуються» covers every card of the list, not just the
                // loaded page) and by a card key: the field value comes from the key generator over
                // the list's cards (as the journal sorts by its sum).
                let sortable = f.summary
                    || self
                        .app()
                        .card_field_key(&filter.catalog_type, name)
                        .is_some();
                if !sortable {
                    return Err(Error::field(
                        "orderBy",
                        format!(
                            "За полем «{}» сортування недоступне: це не стовпець списку",
                            f.label
                        ),
                    ));
                }
                let Some(value) = sql::card_field_of_row(name) else {
                    return Err(Error::field(
                        "orderBy",
                        format!("Некоректне ім'я поля для сортування «{name}»"),
                    ));
                };
                p.order_by_key(value, f, ascending)
            }
        };
        // Typed text ranks the matches (Enter takes the highlighted row, which is the first):
        // - 0: the exact code;
        // - 1: the exact name or an exact `searchBy` field (ЄДРПОУ, РНОКПП, ІПН, article);
        // - 2: the code or the name starts with the text;
        // - 3: the name or another `searchBy` field has every word of the text as a whole word
        //   (`uwords`): «Київ» puts the offices of the city (region «М.КИЇВ») above those of the
        //   region «КИЇВСЬКА»;
        // - 4: another `searchBy` field starts with the text (the name of the КВЕД group);
        // - 5: the rest (the text inside).
        // «34567890» puts the counterparty with that ЄДРПОУ above one whose ІПН merely contains it;
        // «Комп'ютерне» puts 62.01 «Комп'ютерне програмування» above the other classes of the group
        // «Комп'ютерне програмування, консультування…». Within a rank the requested order
        // (`orderBy`) applies.
        let rank = match &searched {
            None => String::new(),
            Some((text, columns, own)) => {
                let exact = p.push(kernel::search::fold(text));
                let prefix = p.push(kernel::search::like_prefix(text));
                let raw = p.push(text.clone());
                // The other `searchBy` fields: the lines of the card's searched texts
                // (`catalog::texts`, folded, one field per line), then the code and name of the
                // referenced objects.
                let extra = texts::extra_of_row_sql();
                let x = extra.sql_text();
                let (mut any_exact, mut any_words, mut any_starts) =
                    (Vec::new(), Vec::new(), Vec::new());
                if *own {
                    any_exact.push(format!(
                        "instr(char(10) || {x} || char(10), char(10) || {exact} || char(10)) > 0"
                    ));
                    any_words.push(format!("uwordsln({x}, {raw})"));
                    any_starts.push(format!("instr(char(10) || {x}, char(10) || {exact}) > 0"));
                }
                for c in columns {
                    any_exact.push(format!("{c} = {exact}"));
                    any_words.push(format!("uwords({c}, {raw})"));
                    any_starts.push(format!("{c} LIKE {prefix} ESCAPE '\\'"));
                }
                // `<c> … OR <c> …` over the other searched fields, `0` if there are none
                let any = |terms: Vec<String>| {
                    if terms.is_empty() {
                        "0".to_string()
                    } else {
                        terms.join(" OR ")
                    }
                };
                let (any_exact, any_words, any_starts) =
                    (any(any_exact), any(any_words), any(any_starts));
                format!(
                    "CASE WHEN usearch(code) = {exact} THEN 0 \
                     WHEN usearch(name) = {exact} OR {any_exact} THEN 1 \
                     WHEN usearch(code) LIKE {prefix} ESCAPE '\\' \
                     OR usearch(name) LIKE {prefix} ESCAPE '\\' THEN 2 \
                     WHEN uwords(name, {raw}) OR {any_words} THEN 3 \
                     WHEN {any_starts} THEN 4 ELSE 5 END"
                )
            }
        };
        if !rank.is_empty() {
            order.push((rank, true));
        }
        order.push(("is_group".into(), false));
        order.extend(key);
        order.push(("name_key".into(), true));
        order.push(("id".into(), true));
        let order_sql = order
            .iter()
            .map(|(e, asc)| format!("{e} {}", sql::dir(*asc)))
            .collect::<Vec<_>>()
            .join(", ");
        // saturate: an optional parameter: the default size of a page
        let limit = filter.limit.unwrap_or(100).clamp(1, 10_000);
        let select_params = p.values.len();
        // The item the page opens on is the last parameter: only the position query reads it.
        let around = filter
            .around
            .as_ref()
            .filter(|_| filter.offset.is_none())
            .map(|id| p.push(*id));
        Ok(CatalogListQuery {
            p,
            where_sql,
            where_params,
            order,
            order_sql,
            limit,
            select_params,
            around,
            indexed,
        })
    }

    /// SQLite's plan for the page of `filter` (the details of `EXPLAIN QUERY PLAN` of the exact
    /// query [`ReadCtx::catalog_list`] runs), for the test «the query of a key reads its index»
    /// (`golden_tests` `key_plans`).
    #[doc(hidden)]
    pub fn catalog_list_plan(&self, filter: &CatalogFilter) -> Result<Vec<String>> {
        let q = self.catalog_list_query(filter)?;
        let refs = q.p.refs();
        let mut stmt = self.conn().prepare(&format!(
            // sql-text: the exact page query (catalog_list_query composes the conditions from table
            // columns, key generator texts and the placeholders of `p`, never from request values)
            "EXPLAIN QUERY PLAN SELECT {ITEM_COLS} FROM pri_core_catalog_items{} WHERE {} \
             ORDER BY {} LIMIT {}",
            q.indexed,
            q.where_sql,
            q.order_sql,
            sql::int(q.limit)
        ))?;
        let rows = stmt.query_map(&refs[..q.select_params], |r| r.get::<_, String>(3))?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Display text of any referenced object id (catalog item name, document title, or the id).
    pub fn repr(&self, id: &str) -> Result<String> {
        if id.is_empty() {
            return Ok(String::new());
        }
        // Uses what this call has already read (`CallMemo`), but not while a verdict captures its
        // inputs: a name taken from the call's memory would not record the class of the card the
        // verdict read (`platform::verdict::capture`).
        let capturing = crate::platform::verdict::capture::active(self.capture_key());
        if !capturing && let Some(text) = self.memo().and_then(|m| m.name(id)) {
            return Ok(text);
        }
        let text = self.repr_read(id)?;
        if let Some(memo) = self.memo() {
            memo.missed();
            memo.keep(id, &text);
        }
        Ok(text)
    }

    /// The presentation of a reference to `id` in a field that refers to the catalog `ref_type`
    /// (`field$` in responses). An item of a catalog whose presentation shows more than the name
    /// ([`CatalogTypeMeta::presentation`]; a classifier, for example, uses «{code} {name}»: «49.41
    /// Вантажний автомобільний транспорт») is formatted by that template ([`present`]). Any other
    /// object shows its name ([`ReadCtx::repr`]).
    pub fn ref_presentation(&self, ref_type: Option<&str>, id: &str) -> Result<String> {
        let template = ref_type
            .and_then(|t| self.app().catalog_meta(t))
            .and_then(|m| m.presentation.as_deref())
            .filter(|t| shows_more_than_name(t));
        let (Some(template), Ok(item_id)) = (template, Id::parse(id)) else {
            return self.repr(id);
        };
        match self.catalog_item_opt(&item_id)? {
            Some(item) => Ok(present(template, &item)),
            // saturate: an id that matches no item (removed, or another kind of object) gets the
            // name repr gives it
            None => self.repr(id),
        }
    }

    /// [`ReadCtx::repr`], read from the database.
    fn repr_read(&self, id: &str) -> Result<String> {
        // As for `repr` through a posting's reads: it reads the card it names (a document if no
        // card is found).
        let _read = capture::method(self.capture_key(), "repr");
        let card: Option<(String, String, Option<Id>)> = self
            .conn()
            .prepare_cached("SELECT name, type, org_id FROM pri_core_catalog_items WHERE id = ?1")?
            .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((n, catalog, org)) = card {
            capture::note_cards(
                self.capture_key(),
                &catalog,
                capture::Rows::of_card(org.as_ref()),
            );
            return Ok(n);
        }
        if let Ok(doc_id) = Id::parse(id)
            && let Some(title) = self.document_title(&doc_id)?
        {
            return Ok(title);
        }
        Ok(id.to_string())
    }

    /// A caching resolver of display names for report building.
    pub fn names(&self) -> Names<'_> {
        // Records what class of data this read depends on, for the verdict, just as a read through
        // the posting context does (the engine or a module calls the method directly;
        // `platform::verdict::capture::of_method`).
        let _read = crate::platform::verdict::capture::method(self.capture_key(), "names");
        Names {
            ctx: *self,
            cache: RefCell::new(HashMap::new()),
        }
    }

    /// Adds `key$` display values for reference fields of an object according to metadata.
    pub fn enrich_row(&self, fields: &[crate::meta::FieldMeta], row: &mut Row) -> Result<()> {
        validation::enrich(self, fields, row)
    }

    /// Warnings of an item: field checks of the metadata plus
    /// [`CatalogType::check`] in [`Phase::Edit`]. Saving is never blocked by them.
    pub fn catalog_item_warnings(&self, item: &CatalogItem) -> Result<crate::notice::Notices> {
        let mut out = Vec::new();
        if let Some(meta) = self.app().catalog_meta(&item.catalog_type) {
            validation::check_warnings(
                self.app(),
                &meta.fields,
                &item.data,
                "data",
                None,
                &mut out,
            );
            for t in &meta.tables {
                for (i, row) in table_rows(&item.data, &t.name) {
                    let label = format!("{}, рядок {}", t.label, i + 1);
                    validation::check_warnings(
                        self.app(),
                        &t.fields,
                        row,
                        &format!("data.{}[{i}]", t.name),
                        Some(&label),
                        &mut out,
                    );
                }
            }
        }
        if let Ok(ty) = self.app().catalog_type(&item.catalog_type) {
            out.extend(check_card_edit(self, ty, item)?);
        }
        for hook in self.app().catalog_warning_hooks(&item.catalog_type) {
            out.extend(hook(self, item)?);
        }
        for ext in self.app().catalog_extensions(&item.catalog_type) {
            if let Some(hook) = &ext.validate {
                hook(self, item, &mut Vec::new(), &mut out)?;
            }
        }
        if !item.is_group {
            let mut choice = Vec::new();
            crate::choice::validate_catalog_item(self, item, &mut Vec::new(), &mut choice)?;
            for w in choice {
                if !out
                    .iter()
                    .any(|o| o.field == w.field && o.message == w.message)
                {
                    out.push(w);
                }
            }
        }
        // The checks of the fields, the card, the hooks of the core and the extensions make notices
        // of catalogues only.
        Ok(crate::notice::Notices::made(out))
    }

    /// An item's JSON representation for the API, with `$` display fields and, if there are any,
    /// `warnings: [{field, message}]`. The data includes the type's computed fields
    /// ([`crate::AppBuilder::catalog_computed`], e.g. an organization's tax status as of today).
    pub fn catalog_item_json(&self, item: &CatalogItem) -> Result<Value> {
        self.item_json(item, shown_data(self, item)?)
    }

    /// [`Self::catalog_item_json`] of the data as stored, without the computed fields: a
    /// version of the item (`catalog.version.get`).
    pub fn catalog_item_stored_json(&self, item: &CatalogItem) -> Result<Value> {
        self.item_json(item, item.data.clone())
    }

    fn item_json(&self, item: &CatalogItem, mut data: Row) -> Result<Value> {
        if let Some(meta) = self.app().catalog_meta(&item.catalog_type) {
            self.enrich_row(&meta.fields, &mut data)?;
            for t in &meta.tables {
                if let Some(Value::Array(rows)) = data.get_mut(&t.name) {
                    for row in rows.iter_mut() {
                        if let Value::Object(r) = row {
                            self.enrich_row(&t.fields, r)?;
                        }
                    }
                }
            }
        }
        let warnings = self.catalog_item_warnings(item)?;
        let parent_repr = match &item.parent {
            Some(p) => Value::String(self.repr(&p.to_string())?),
            None => Value::Null,
        };
        let mut v = json!({
            "id": item.id,
            "type": item.catalog_type,
            "code": item.code,
            "name": item.name,
            "parent": item.parent,
            "parent$": parent_repr,
            "isGroup": item.is_group,
            "org": item.org,
            "deletionMark": item.deletion_mark,
            "data": data,
            "createdAt": item.created_at,
            "updatedAt": item.updated_at,
            "version": item.version,
            "createdBy": self.author_json(item.created_by.as_ref())?,
            "updatedBy": self.author_json(item.updated_by.as_ref())?,
        });
        // The item's type within a subtyped catalog (`analytic_object`) and the type's name
        // (`subtype$`, the card's title); absent in every other catalog.
        if let Some(subtype) = &item.subtype {
            v["subtype"] = Value::String(subtype.clone());
            let types = self
                .app()
                .catalog_meta(&item.catalog_type)
                .and_then(|m| m.subtype_catalog.clone());
            if let Some(types) = types
                && let Some(ty) = self.catalog_by_code(&types, subtype)?
            {
                v["subtype$"] = Value::String(ty.name);
            }
        }
        // An internal program code in place of the code is not for the reader, so a client leaves
        // it out.
        if predefined::has_internal_code(self.app(), &item.catalog_type, &item.code) {
            v["internalCode"] = Value::Bool(true);
        }
        if !warnings.is_empty() {
            v["warnings"] = serde_json::to_value(&warnings)?;
        }
        Ok(v)
    }

    /// `{id, name}` of an author, `null` when unknown (rows of earlier versions).
    pub fn author_json(&self, id: Option<&Id>) -> Result<Value> {
        Ok(match id {
            Some(id) => json!({"id": id, "name": self.user_name(Some(id))?}),
            None => Value::Null,
        })
    }
}

/// Caching name resolver (see [`ReadCtx::names`]).
pub struct Names<'a> {
    ctx: ReadCtx<'a>,
    cache: RefCell<HashMap<String, String>>,
}

impl Names<'_> {
    /// Display name for an id (empty for an empty id).
    pub fn get(&self, id: &str) -> String {
        if id.is_empty() {
            return String::new();
        }
        if let Some(v) = self.cache.borrow().get(id) {
            return v.clone();
        }
        let v = self.ctx.repr(id).unwrap_or_else(|_| id.to_string());
        self.cache.borrow_mut().insert(id.to_string(), v.clone());
        v
    }

    /// The Ukrainian alphabetical sort key of a name ([`uk_sort_key`] of [`Names::get`]). A list
    /// shown by names is sorted by it, never by the names themselves (the character codes of «і»,
    /// «ї», «є», «ґ» come after «я»).
    pub fn sort_key(&self, id: &str) -> String {
        uk_sort_key(&self.get(id))
    }

    pub fn opt(&self, id: Option<&str>) -> String {
        // saturate: without an id there is no name
        id.map(|i| self.get(i)).unwrap_or_default()
    }

    /// The name of an analytic value in a report row or a card: [`NOT_SPECIFIED`] for entries
    /// without a value (including an empty id), so no row is left unnamed.
    pub fn of_value(&self, id: Option<&str>) -> String {
        match id.filter(|i| !i.is_empty()) {
            Some(i) => self.get(i),
            None => NOT_SPECIFIED.to_string(),
        }
    }
}

/// The presentation template that shows only the name (the default of every catalog,
/// `meta::relations`).
pub(crate) const NAME_ONLY: &str = "{name}";

/// Whether a presentation template shows more than the name (a code, a data field).
fn shows_more_than_name(template: &str) -> bool {
    !template.is_empty() && template != NAME_ONLY
}

/// Formats an item with its catalog's presentation template: `{code}`, `{name}` and the fields of
/// its data ([`CatalogItem::attr_text`]; a missing field gives an empty string), collapsing the
/// spaces around omitted parts. If the template yields nothing, shows the name, or else the code.
/// The client shows a picked item by the same rule (`CatalogItem.presentedBy`).
pub fn present(template: &str, item: &CatalogItem) -> String {
    let mut out = String::new();
    let mut rest = template;
    // Templates are checked when the application is built (`meta::relations`), so every `{` is
    // closed.
    while let Some((before, after)) = rest.split_once('{')
        && let Some((field, tail)) = after.split_once('}')
    {
        out.push_str(before);
        out.push_str(&item.attr_text(field));
        rest = tail;
    }
    out.push_str(rest);
    let text = out.split_whitespace().collect::<Vec<_>>().join(" ");
    match (text.is_empty(), item.name.is_empty()) {
        (false, _) => text,
        (true, false) => item.name.clone(),
        (true, true) => item.code.clone(),
    }
}

/// «<не вказано>»: in a report or card broken down by an analytic, the name of the row for entries
/// without its value (23 without an item, 92 without a division; BAS «<...>»). Every report uses
/// this text: the trial balance and the analytic analysis with their breakdowns, the journal-order,
/// the register report and the report builder.
pub const NOT_SPECIFIED: &str = "<не вказано>";

/// The version of the [`uk_sort_key`] algorithm. It is part of a build's revision: a stored key
/// computed by another version is recomputed when the database is opened through the full path.
pub const UK_SORT_KEY_VERSION: u32 = 2;

/// A text's sort key in Ukrainian alphabetical order (ДСТУ 4772:2007 «Абетка»): digits, then Latin,
/// then Cyrillic «а б в г ґ д е є ж з и і ї й к … ь ю я», case-insensitive. Letters from other
/// Cyrillic alphabets sort next to the nearest Ukrainian ones (ё after е, ъ ы э after ь). The
/// apostrophe is not a letter and is ignored however it is typed («Марченко» before «Мар'яненко»,
/// «Мар’яненко»), as in the client's sorting (`compareUk`). The SQL function `ukey(text)` (see
/// [`SQL_FUNCTIONS`]) orders lists by it.
pub fn uk_sort_key(s: &str) -> String {
    const ABC: &str = "абвгґдеёєжзиіїйклмнопрстуфхцчшщьъыэюя";
    let mut out = String::with_capacity(s.len() * 3);
    for c in s
        .chars()
        .filter(|c| !kernel::search::APOSTROPHES.contains(c))
        .flat_map(char::to_lowercase)
    {
        match (0_u32..).zip(ABC.chars()).find(|&(_, a)| a == c) {
            // A private-use range above every other letter keeps the Cyrillic order
            // saturate: a code of the private-use range always exists (0xE000 + at most 33).
            Some((i, _)) => out.push(char::from_u32(0xE000 + i).unwrap_or(c)),
            None => out.push(c),
        }
    }
    out
}

/// The program's SQL helpers. Each connection's profile registers them once, when the connection is
/// prepared (`store::profile::install_functions`, `App::prepare_connection`), never from a query,
/// because registering drops the connection's prepared statements.
/// - `ukey(text)`: [`uk_sort_key`];
/// - `usearch(text)`: the text in the form every search compares ([`kernel::search::fold`]: lower
///   case, a single apostrophe), matched against [`kernel::search::like_contains`] under
///   `LIKE … ESCAPE '\'`;
/// - `uwords(text, query)`: [`kernel::search::has_words`];
/// - `uwordsln(text, query)`: the same for any single line of the text;
/// - `ulower(text)`: Unicode lower case.
pub const SQL_FUNCTIONS: &[store::profile::ScalarFn] = &[
    store::profile::ScalarFn {
        name: "usearch",
        args: 1,
        f: usearch,
    },
    store::profile::ScalarFn {
        name: "uwords",
        args: 2,
        f: uwords,
    },
    store::profile::ScalarFn {
        name: "uwordsln",
        args: 2,
        f: uwordsln,
    },
    store::profile::ScalarFn {
        name: "ukey",
        args: 1,
        f: ukey,
    },
    store::profile::ScalarFn {
        name: "ulower",
        args: 1,
        f: ulower,
    },
];

/// The text of an SQL value for searches: a number from a JSON field (`json_extract`) is searched
/// as text; `None` for `NULL` or a blob.
fn search_text(v: rusqlite::types::ValueRef<'_>) -> rusqlite::Result<Option<String>> {
    use rusqlite::types::ValueRef;
    Ok(match v {
        ValueRef::Text(t) => Some(
            std::str::from_utf8(t)
                .map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?
                .to_string(),
        ),
        ValueRef::Integer(i) => Some(i.to_string()),
        ValueRef::Real(r) => Some(r.to_string()),
        ValueRef::Null | ValueRef::Blob(_) => None,
    })
}

fn text_or_null(v: Option<String>) -> rusqlite::types::Value {
    rusqlite::types::Value::from(v)
}

fn usearch(ctx: &rusqlite::functions::Context<'_>) -> rusqlite::Result<rusqlite::types::Value> {
    use rusqlite::types::ValueRef;
    // Borrowed, because SQL calls this for every searched cell of every row.
    Ok(match ctx.get_raw(0) {
        ValueRef::Text(t) => text_or_null(Some(kernel::search::fold(
            std::str::from_utf8(t).map_err(|e| rusqlite::Error::UserFunctionError(Box::new(e)))?,
        ))),
        other @ (ValueRef::Null | ValueRef::Integer(_) | ValueRef::Real(_) | ValueRef::Blob(_)) => {
            text_or_null(search_text(other)?)
        }
    })
}

fn uwords(ctx: &rusqlite::functions::Context<'_>) -> rusqlite::Result<rusqlite::types::Value> {
    let Some(text) = search_text(ctx.get_raw(0))? else {
        return Ok(rusqlite::types::Value::Integer(0));
    };
    let query: String = ctx.get(1)?;
    Ok(rusqlite::types::Value::Integer(i64::from(
        kernel::search::has_words(&text, &query),
    )))
}

/// `uwordsln(text, query)`: whether some line of `text` has every word of `query` as a whole word
/// ([`kernel::search::has_words`]). A card's `searchBy` fields come one per line
/// (`catalog::texts`), and each is checked separately.
fn uwordsln(ctx: &rusqlite::functions::Context<'_>) -> rusqlite::Result<rusqlite::types::Value> {
    let text: Option<String> = ctx.get(0)?;
    let query: String = ctx.get(1)?;
    let found = text.is_some_and(|t| {
        t.split('\n')
            .any(|line| kernel::search::has_words(line, &query))
    });
    Ok(rusqlite::types::Value::Integer(i64::from(found)))
}

fn ukey(ctx: &rusqlite::functions::Context<'_>) -> rusqlite::Result<rusqlite::types::Value> {
    let v: Option<String> = ctx.get(0)?;
    Ok(text_or_null(v.map(|s| uk_sort_key(&s))))
}

fn ulower(ctx: &rusqlite::functions::Context<'_>) -> rusqlite::Result<rusqlite::types::Value> {
    let v: Option<String> = ctx.get(0)?;
    Ok(text_or_null(v.map(|s| s.to_lowercase())))
}

fn next_code(ctx: &WriteCtx<'_>, catalog_type: &str) -> Result<String> {
    let max: Option<i64> = ctx
        .conn()
        .prepare_cached(
            "SELECT MAX(CAST(code AS INTEGER)) FROM pri_core_catalog_items
         WHERE type = ?1 AND code GLOB '[0-9]*' AND code NOT GLOB '*[^0-9]*'",
        )?
        .query_row([catalog_type], |r| r.get(0))?;
    // saturate: the first code of a catalog without items is 00001
    Ok(format!("{:05}", max.unwrap_or(0) + 1))
}

/// A catalog type's code generator ([`crate::ModuleBuilder::code_generator`]): gives the code of a
/// new item saved without one (`None`: use the core numbering, [`next_code`]).
pub type CodeGeneratorFn = std::sync::Arc<
    dyn Fn(&dyn crate::PostingReads, &CatalogItem) -> Result<Option<String>> + Send + Sync,
>;

/// The code generators of the catalog types, by type.
#[derive(Default)]
pub(crate) struct CodeGenerators(pub(crate) Vec<(String, CodeGeneratorFn)>);

/// The code that the generator of `catalog_type` gives a new item saved without one.
fn generated_code(
    ctx: &WriteCtx<'_>,
    catalog_type: &str,
    item: &CatalogItem,
) -> Result<Option<String>> {
    let generator = ctx.app().slot::<CodeGenerators>().and_then(|g| {
        g.0.iter()
            .find(|(t, _)| t == catalog_type)
            .map(|(_, f)| f.clone())
    });
    match generator {
        Some(g) => g(&ctx.read(), item),
        None => Ok(None),
    }
}

/// A hook that runs in the transaction creating a new item of a catalog type
/// ([`crate::app::AppBuilder::catalog_after_create`]).
pub type CatalogCreatedFn =
    std::sync::Arc<dyn Fn(&mut WriteCtx<'_>, &CatalogItem) -> Result<()> + Send + Sync>;

/// Catalog item creation hooks, by type.
#[derive(Default)]
pub(crate) struct CatalogCreated(Vec<(String, CatalogCreatedFn)>);

impl crate::app::AppBuilder {
    /// Runs `hook` in the transaction that creates a new item of `catalog_type`, no matter what
    /// creates it (`catalog.save`, a wizard, a seeder, an import), to add the data a new item needs
    /// from the start (such as the typical accounting policy of a new organization). It does not
    /// run for an update or a restored version; an error cancels the creation.
    pub(crate) fn catalog_after_create<F>(&mut self, catalog_type: &str, hook: F) -> &mut Self
    where
        F: Fn(&mut WriteCtx<'_>, &CatalogItem) -> Result<()> + Send + Sync + 'static,
    {
        self.slot_mut::<CatalogCreated>()
            .0
            .push((catalog_type.to_string(), std::sync::Arc::new(hook)));
        self
    }
}

/// The action of a version of a catalog item (`pri_core_catalog_versions.action`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, crate::CodeEnum)]
pub enum CatalogVersionAction {
    /// The state before the first change of an item that had no versions yet.
    #[value(code = "INITIAL")]
    Initial,
    #[value(code = "CREATE")]
    Create,
    #[value(code = "SAVE")]
    Save,
    #[value(code = "MARK_DELETED")]
    MarkDeleted,
    #[value(code = "UNMARK_DELETED")]
    UnmarkDeleted,
    /// An earlier version restored.
    #[value(code = "RESTORE")]
    Restore,
}

impl WriteCtx<'_> {
    /// Validates and stores an item (create or update). Used by `catalog.save`, seeders and tests.
    pub fn save_catalog_item(
        &mut self,
        catalog_type: &str,
        input: CatalogItemInput,
    ) -> Result<CatalogItem> {
        self.save_catalog_item_from(catalog_type, input, None)
    }

    /// Restores the content of an old version of a catalog item as a new version
    /// (`catalog.version.restore`): code, name, group, data. The deletion mark is not restored; the
    /// item is validated as on a normal save.
    pub fn restore_catalog_version(
        &mut self,
        id: &Id,
        version: i64,
        expected: i64,
    ) -> Result<CatalogItem> {
        let current = self.catalog_item(id)?;
        if current.version != expected {
            return Err(self.catalog_conflict(&current, expected)?);
        }
        let old = crate::audit::diff::load_catalog_version(&self.read(), id, version)?;
        if version == current.version {
            return Err(Error::business("Ця версія вже поточна"));
        }
        let input = CatalogItemInput {
            id: Some(*id),
            code: Some(old.code.clone()),
            name: Some(old.name.clone()),
            parent: old.parent,
            is_group: Some(old.is_group),
            subtype: None,
            data: Some(old.data.clone()),
            version: Some(current.version),
        };
        self.save_catalog_item_from(&current.catalog_type, input, Some(version))
            .map_err(|e| {
                // Only field errors are prefixed with the version that cannot be restored; other
                // errors pass through unchanged.
                let Error::Validation { messages } = e else {
                    return e;
                };
                Error::Validation {
                    messages: messages
                        .into_iter()
                        .map(|m| {
                            FieldError::new(
                                m.field,
                                format!("Версію {version} не можна відновити: {}", m.message),
                            )
                        })
                        .collect(),
                }
            })
    }

    /// Runs the type's own rules on a card being saved: [`check_card_blocking`] in
    /// [`Phase::Commit`], the invariants of its structure, the codes of its XML tags, and the rules
    /// added by other modules (`AppBuilder::catalog_validate`) and by extensions. It also applies
    /// the choice conditions of its fields (`choice_errors`, the strict ones) and its
    /// `requiredWhen` / `readOnlyWhen` / hidden values to fields the rules did not report. Any
    /// error that is not about fields is returned as an error.
    fn card_rule_errors(
        &self,
        ty: &dyn CatalogType,
        meta: &CatalogTypeMeta,
        item: &CatalogItem,
        existing: Option<&CatalogItem>,
        choice_errors: Vec<FieldError>,
    ) -> Result<Vec<FieldError>> {
        let app = self.app();
        // The type's own messages come first, then the choice messages for fields the type did not
        // report (no field is repeated). Every message uses card paths ([`in_card_paths`]), because
        // a strict read in a rule names a field by its bare key
        let of_card = |m: Vec<FieldError>| m.into_iter().map(|m| in_card_path(meta, m));
        let mut card: Vec<FieldError> =
            match check_card_blocking(&self.read(), ty, item, Phase::Commit) {
                Ok(()) => Vec::new(),
                Err(Error::Validation { messages }) => of_card(messages).collect(),
                Err(e) => return Err(e),
            };
        // Card structure invariants (`typed::aggregate`), reported with the type's own messages.
        match crate::typed::aggregate::card_rules(&self.read(), item) {
            Ok(()) => {}
            Err(Error::Validation { messages }) => card.extend(of_card(messages)),
            Err(e) => return Err(e),
        }
        // A code written into an XML tag (`#[field(xml_tag = "…")]`) must match its type
        // (`kernel::XmlCode`): «шт» is not a КСПОВО code.
        for f in &meta.fields {
            if let (Some(x), Some(Value::String(text))) = (&f.xml_tag, item.data.get(&f.name))
                && let Some(problem) = (x.problem)(text)
                && !card.iter().any(|e| e.field == format!("data.{}", f.name))
            {
                card.push(FieldError::new(format!("data.{}", f.name), problem));
            }
        }
        // Rules that other modules add to the type (`AppBuilder::catalog_validate`), reported with
        // the type's own messages.
        for hook in app.catalog_validate_hooks(&item.catalog_type) {
            match hook(&self.read(), item) {
                Ok(()) => {}
                Err(Error::Validation { messages }) => card.extend(of_card(messages)),
                Err(e) => return Err(e),
            }
        }
        // Rules of other modules' catalog extensions, after the type's own.
        for ext in app.catalog_extensions(&item.catalog_type) {
            if let Some(hook) = &ext.validate {
                let mut ext_errors = Vec::new();
                hook(&self.read(), item, &mut ext_errors, &mut Vec::new())?;
                for e in of_card(ext_errors) {
                    if !card.iter().any(|g| g.field == e.field) {
                        card.push(e);
                    }
                }
            }
        }
        // `requiredWhen` and `readOnlyWhen` (crate::field_states) come after the type's own
        // messages, which are more specific for the same field.
        let mut states = crate::field_states::catalog_required_when(meta, item);
        if let Some(old) = existing
            && !item.is_group
        {
            states.extend(crate::field_states::read_only_errors(
                &meta.fields,
                &old.data,
                &item.data,
                "data",
            ));
        }
        // A new value an open list does not offer to the organization.
        if !item.is_group {
            let read = self.read();
            states.extend(crate::field_states::hidden_value_errors(
                &read,
                item.org.as_ref(),
                read.today(),
                &meta.fields,
                existing.map(|o| &o.data),
                &item.data,
                "data",
            )?);
            // A value that does not fit the card (`EnumValue::when`).
            states.extend(crate::field_states::form_value_errors(
                &meta.fields,
                &item.data,
                None,
                existing.map(|o| &o.data),
                "data",
            ));
        }
        for e in choice_errors.into_iter().chain(states) {
            if !card.iter().any(|g| g.field == e.field) {
                card.push(e);
            }
        }
        Ok(card)
    }

    fn save_catalog_item_from(
        &mut self,
        catalog_type: &str,
        input: CatalogItemInput,
        restored_from: Option<i64>,
    ) -> Result<CatalogItem> {
        let app = self.app();
        let meta = app
            .catalog_meta(catalog_type)
            .ok_or_else(|| {
                Error::not_found(
                    "catalogType",
                    catalog_type,
                    format!("Невідомий тип довідника «{catalog_type}»"),
                )
            })?
            .clone();
        let ty = app.catalog_type(catalog_type)?;
        let existing = match &input.id {
            Some(id) => self.catalog_item_opt(id)?,
            None => None,
        };
        if let Some(e) = &existing
            && e.catalog_type != catalog_type
        {
            return Err(Error::validation(format!(
                "Елемент {} належить до іншого довідника («{}»)",
                e.id, e.catalog_type
            )));
        }
        if let (Some(e), Some(expected)) = (&existing, input.version)
            && e.version != expected
        {
            return Err(self.catalog_conflict(e, expected)?);
        }
        let mut item = existing.clone().unwrap_or_else(|| {
            let mut i = CatalogItem::new(catalog_type, "");
            if let Some(id) = input.id {
                i.id = id;
            }
            i
        });
        if let Some(code) = input.code {
            item.code = code.trim().to_string();
        }
        if let Some(name) = input.name {
            item.name = name.trim().to_string();
        }
        if input.parent.is_some() || existing.is_none() {
            item.parent = input.parent;
        }
        if let Some(g) = input.is_group {
            item.is_group = g;
        }
        if let Some(subtype) = input.subtype {
            let subtype = subtype.trim().to_string();
            item.subtype = (!subtype.is_empty()).then_some(subtype);
            if item.subtype.is_some()
                && !self
                    .app()
                    .catalog_meta(catalog_type)
                    .is_some_and(|m| m.subtyped)
            {
                return Err(Error::field(
                    "subtype",
                    "Вид усередині довідника мають лише об'єкти аналітики",
                ));
            }
        }
        // Strict input: a data key that is not a field of the card (of its type or of a registered
        // extension) is rejected along with the card's other errors. Unknown keys that the stored
        // card already holds with the same value are dropped (a card saved by an earlier program
        // version), as are all unknown keys of a restored version (`crate::meta::unknown_keys`).
        let mut unknown = Vec::new();
        if let Some(mut data) = input.data {
            strip_display(&mut data);
            let stored = existing.as_ref().map(|e| &e.data);
            if restored_from.is_some() || stored.is_some() {
                crate::meta::unknown_keys::drop_catalog_keys(
                    &meta,
                    &mut data,
                    stored.filter(|_| restored_from.is_none()),
                );
            }
            unknown = crate::meta::unknown_keys::catalog_errors(&meta, &data);
            // The parts and the presentation of the composite fields (engine::typed::composite).
            crate::platform::typed::composite::normalize_row(app, &meta.fields, &mut data)?;
            item.data = data;
        }
        if existing.is_none() || !item.is_group {
            // Metadata defaults for fields the caller did not send, on an update too (a constant
            // default is declared in the metadata, not filled by the type «when blank»).
            for f in &meta.fields {
                if let Some(d) = &f.default
                    && !item.data.contains_key(&f.name)
                {
                    item.data.insert(f.name.clone(), d.clone());
                }
            }
        }

        // The card the item must reference (`CatalogType::linked_card`) is linked or created before
        // the checks, so that they see it (an employee's individual and the full name below). If
        // building the link fails on a card value it reads strictly (such as a malformed hire date
        // of an employee), no link is made; its messages are reported together with the card's
        // other errors (code 1001) and the save is rejected.
        let mut link_refusal = Vec::new();
        let link = if item.is_group {
            None
        } else {
            match ty.linked_card(&self.read(), &item) {
                Ok(link) => link,
                Err(Error::Validation { messages }) => {
                    link_refusal = messages
                        .into_iter()
                        .map(|m| in_card_path(&meta, m))
                        .collect();
                    None
                }
                Err(e) => return Err(e),
            }
        };
        if let Some(link) = link {
            let (field, id) = match link {
                LinkedCard::Existing { field, id } => (field, id),
                LinkedCard::New {
                    field,
                    catalog_type,
                    input,
                } => {
                    let label = match meta.fields.iter().find(|f| f.name == field) {
                        Some(f) => f.label.clone(),
                        None => field.to_string(),
                    };
                    // The linked card's messages, reported on the item field that links it.
                    let made = self.save_catalog_item(catalog_type, input).map_err(|e| {
                        let Error::Validation { messages } = e else {
                            return e;
                        };
                        Error::Validation {
                            messages: messages
                                .into_iter()
                                .map(|m| {
                                    FieldError::new(
                                        format!("data.{field}"),
                                        format!("Картку «{label}» не створено: {}", m.message),
                                    )
                                })
                                .collect(),
                        }
                    })?;
                    (field, made.id)
                }
            };
            item.data.insert(field.to_string(), json!(id.to_string()));
        }

        // The name comes from the object of the type's filling link (`nameFillFrom`): an employee's
        // full name is that of the chosen individual. The name is read-only on the form while an
        // individual is chosen (`fieldStates.name`), so the save writes it, even for a client
        // without the screen. Without a link the name is typed. A bracketed note on the record
        // stays («… (сумісництво)»): it distinguishes the records of one individual in one
        // organization, since all of them point to the same individual.
        if !item.is_group
            && let Some((_, name)) = linked_name(&self.read(), &meta, &item.data)?
        {
            item.name = with_record_note(name, &item.name);
        }

        // The save's checks only read, so the read-only windows of the extension hooks (`fill`,
        // `check(Commit)`) share one `query_only` switch up to the first write below
        // (`crate::posting::ReadOnlyPhase`).
        let checks = crate::posting::ReadOnlyPhase::begin(self.conn());
        // A card whose fill fails (on a value it reads strictly or a type rule in the fill, such as
        // a personnel number another employee already has) is still checked: the failing steps are
        // skipped as in the form ([`FillRun::Preview`]), and their messages are reported with the
        // card's other errors (code 1001).
        let mut filled = item.clone();
        let fill_refusal = match fill_card(&self.read(), ty, &mut filled, FillRun::Save) {
            Ok(()) => {
                item = filled;
                Vec::new()
            }
            Err(Error::Validation { messages }) => {
                fill_card(&self.read(), ty, &mut item, FillRun::Preview)?;
                messages
            }
            Err(e) => return Err(e),
        };

        let mut errors: Vec<FieldError> = unknown;
        if item.name.is_empty() {
            // Named as the card names it (`nameLabel`, «Назва»).
            errors.push(FieldError::new(
                "name",
                format!("Не заповнено поле «{}»", meta.name_label_text()),
            ));
        }
        // A predefined item keeps its code: postings and reports find it by the code, so with a
        // changed code it would be «not found», or be seeded again next to the renamed card.
        if let Some(e) = &existing
            && e.code != item.code
            && predefined::is_predefined(app, catalog_type, &e.code)
        {
            errors.push(predefined::code_kept(&e.name, &meta.label_plural, &e.code));
        }
        if item.is_group && !meta.hierarchical {
            errors.push(FieldError::new(
                "isGroup",
                format!("Довідник «{}» не підтримує групи", meta.label_plural),
            ));
        }
        if let Some(parent) = item.parent {
            if !meta.hierarchical {
                errors.push(FieldError::new(
                    "parent",
                    format!("Довідник «{}» не є ієрархічним", meta.label_plural),
                ));
            } else {
                match self.catalog_item_opt(&parent)? {
                    Some(p) if p.catalog_type == catalog_type && p.is_group => {
                        // Forbid cycles: the parent chain must not contain the item itself.
                        let mut cursor = Some(p);
                        while let Some(c) = cursor {
                            if c.id == item.id {
                                errors.push(FieldError::new(
                                    "parent",
                                    "Група не може бути вкладена сама в себе",
                                ));
                                break;
                            }
                            cursor = match c.parent {
                                Some(pid) => self.catalog_item_opt(&pid)?,
                                None => None,
                            };
                        }
                    }
                    _ => errors.push(FieldError::new("parent", "Батьківська група не знайдена")),
                }
            }
        }
        validation::validate_values(
            &self.read(),
            &meta.fields,
            &item.data,
            "data",
            None,
            !item.is_group,
            &mut errors,
        )?;
        for t in &meta.tables {
            match item.data.get_mut(&t.name) {
                None | Some(Value::Null) => {}
                Some(Value::Array(rows)) => {
                    for (i, row) in rows.iter_mut().enumerate() {
                        let path = format!("data.{}[{i}]", t.name);
                        let label = format!("{}, рядок {}", t.label, i + 1);
                        match row {
                            Value::Object(r) => {
                                strip_display(r);
                                validation::normalize_values(&t.fields, r);
                            }
                            Value::Null
                            | Value::Bool(_)
                            | Value::Number(_)
                            | Value::String(_)
                            | Value::Array(_) => errors.push(FieldError::new(
                                path,
                                format!("{label}: очікується набір полів"),
                            )),
                        }
                    }
                }
                Some(_) => errors.push(FieldError::new(
                    format!("data.{}", t.name),
                    format!("«{}»: очікується список рядків", t.label),
                )),
            }
            // Rows of a table whose fill failed are checked as a draft: the fill step that derives
            // their values (such as the days of an entitlement the law sets) did not run, so the
            // values it writes are blank here. A malformed value is still an error, but a blank
            // required one is not judged until the rejected value is fixed.
            let required = !item.is_group && !fill_refusal.iter().any(|m| names_table(m, &t.name));
            for (i, row) in table_rows(&item.data, &t.name) {
                let label = format!("{}, рядок {}", t.label, i + 1);
                validation::validate_values(
                    &self.read(),
                    &t.fields,
                    row,
                    &format!("data.{}[{i}]", t.name),
                    Some(&label),
                    required,
                    &mut errors,
                )?;
            }
        }
        // The values of the cost addresses and the blocks of the card the organization of the card
        // does not take, a kind of the chart beyond the account of an address.
        let card_org = if meta.org_scoped {
            // saturate(input): a damaged id of the organization is reported by the check of the reference field below; here it is none
            item.data.get_id("org").ok().flatten()
        } else {
            None
        };
        errors.extend(crate::platform::analytics::doc::card_block_errors(
            &self.read(),
            &meta.fields,
            &item.data,
            card_org.as_ref(),
        )?);
        item.org = card_org;
        // Choice parameters of the card fields and rows: strict violations are errors
        // (`data.<field>`), soft ones become warnings in `catalog_item_warnings`. A field already
        // reported by the generic checks is not repeated. They do not stop the type's own rules
        // below, so the accountant sees all the card's errors at once.
        let mut choice_errors = Vec::new();
        if !item.is_group {
            crate::choice::validate_catalog_item(
                &self.read(),
                &item,
                &mut choice_errors,
                &mut Vec::new(),
            )?;
            choice_errors.retain(|e| !errors.iter().any(|g| g.field == e.field));
        }
        if item.code.is_empty() {
            item.code = match generated_code(self, catalog_type, &item)? {
                Some(code) => code,
                None => next_code(self, catalog_type)?,
            };
        } else {
            let dup: Option<String> = self
                .conn()
                .prepare_cached(
                    // The type index covers the code too (as in `catalog_by_code`).
                    "SELECT name FROM pri_core_catalog_items INDEXED BY pri_core_catalog_items__ix_type
                     WHERE type = ?1 AND code = ?2 AND id <> ?3
                     AND deletion_mark = 0 AND COALESCE(org_id,'') = COALESCE(?4,'')",
                )?
                .query_row(params![catalog_type, item.code, item.id, item.org], |r| {
                    r.get(0)
                })
                .optional()?;
            if let Some(name) = dup {
                errors.push(FieldError::new(
                    "code",
                    format!("Код «{}» уже використовується: «{name}»", item.code),
                ));
            }
        }
        // The type's own rules run together with the generic card checks, so all field errors come
        // at once (code 1001). If any check has already rejected values, the rules run on a probe
        // without them ([`without_refused_values`]): their strict reads do not stop on a rejected
        // value, and a rule reading a rejected field sees it blank. Its message about that field is
        // dropped (one message per field, the rejection's stays), and a rule with nothing to
        // compare stays silent. The link, fill and generic check messages come first, one per
        // field, with the fill's before the generic one, because the type's rule names the value
        // more precisely (a personnel number another employee has, not «the code is used»). Then
        // come the type's own and the choice messages for fields not yet reported, card fields
        // before rows.
        let mut refused = link_refusal;
        for e in fill_refusal.into_iter().chain(errors) {
            if !refused.iter().any(|g| g.field == e.field) {
                refused.push(e);
            }
        }
        let mut card = if refused.is_empty() {
            self.card_rule_errors(ty, &meta, &item, existing.as_ref(), choice_errors)?
        } else {
            let mut probe = item.clone();
            without_refused_values(&mut probe, &refused);
            match self.card_rule_errors(ty, &meta, &probe, existing.as_ref(), choice_errors.clone())
            {
                Ok(found) => found,
                // A rule that cannot check the probe without the rejected values adds nothing.
                Err(e) if refuses_card(&e) => choice_errors,
                Err(e) => return Err(e),
            }
        };
        // A value the card structure cannot read (a code or a year the metadata keeps as a text,
        // `CatalogTypeMeta::data_checks`) is rejected, not stored, as in a document
        // (`posting::pipeline::validate_document`). This check runs after the type's rules, for
        // fields that neither they nor the generic checks named (one message per field; the rule
        // names the value more precisely, e.g. a SWIFT «не відповідає формату»).
        if !item.is_group {
            let read = self.read();
            let currencies = crate::platform::typed::Currencies::of(&read);
            let mut unreadable = Vec::new();
            for check in &meta.data_checks {
                (check.0)(&item.data, &currencies, &mut unreadable);
            }
            for e in unreadable {
                if !refused.iter().chain(&card).any(|g| g.field == e.field) {
                    card.push(e);
                }
            }
        }
        if !refused.is_empty() || !card.is_empty() {
            return Err(crate::posting::with_type_errors(
                Error::Validation { messages: refused },
                Err(Error::Validation { messages: card }),
            ));
        }

        checks.lower()?;
        drop(checks);
        let now = now_ts();
        let actor = self.actor().user_id;
        item.updated_by = Some(actor);
        if let Some(old) = &existing {
            self.store_catalog_update(old, &mut item)?;
        } else {
            item.created_at = now.clone();
            item.updated_at = now;
            item.version = 1;
            item.created_by = Some(actor);
            self.insert_catalog_row(&item)?;
        }
        let action = match (&existing, restored_from) {
            (_, Some(_)) => CatalogVersionAction::Restore,
            (Some(_), None) => CatalogVersionAction::Save,
            (None, None) => CatalogVersionAction::Create,
        };
        self.record_catalog_change(existing.as_ref(), &item, action, restored_from)?;
        if existing.is_none() && restored_from.is_none() {
            let hooks: Vec<CatalogCreatedFn> = app
                .slot::<CatalogCreated>()
                .map(|c| {
                    c.0.iter()
                        .filter(|(t, _)| t == catalog_type)
                        .map(|(_, f)| f.clone())
                        .collect()
                })
                // saturate: a type without metadata has no tables
                .unwrap_or_default();
            for hook in hooks {
                hook(self, &item)?;
            }
        }
        self.notify(crate::audit::AuditEntity::Catalog, item.id, "SAVED");
        Ok(item)
    }

    /// The conflict error for a stale form (1005).
    fn catalog_conflict(&self, current: &CatalogItem, expected: i64) -> Result<Error> {
        let last = crate::audit::diff::last_catalog_version(&self.read(), &current.id)?;
        let label = self.catalog_label(current);
        let (by_id, at, action) = match &last {
            Some(v) => (v.user_id, v.changed_at.clone(), v.action.clone()),
            None => (
                current.updated_by,
                current.updated_at.clone(),
                "SAVE".to_string(),
            ),
        };
        crate::audit::diff::conflict_error(
            &self.read(),
            &crate::audit::diff::StaleForm {
                entity: "catalog",
                id: &current.id,
                label: &label,
                current: current.version,
                yours: expected,
                by: by_id,
                at: &at,
                action: &action,
            },
        )
    }

    /// Version 1 `initial` with the state before the first change of an item that has no
    /// versions yet (seeded or created before the history existed).
    fn ensure_initial_catalog_version(&mut self, old: &CatalogItem) -> Result<()> {
        let has: bool = self
            .conn()
            .prepare_cached(
                "SELECT EXISTS(SELECT 1 FROM pri_core_catalog_versions WHERE item_id = ?1)",
            )?
            .query_row([old.id], |r| r.get(0))?;
        if has {
            return Ok(());
        }
        let json_1223 = serde_json::to_string(old)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_catalog_versions(item_id, version, action, body, user_id, op_id, changed_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6)",
            params![
                old.id,
                old.version,
                CatalogVersionAction::Initial.code(),
                json_1223,
                old.updated_by,
                old.updated_at
            ],
        )
        })?;
        Ok(())
    }

    /// Updates a stored item to `item` (code, name, group, organization and data, by the call's
    /// actor): records the `initial` version if the item has none yet, increments the version and
    /// writes the row. This is how a save writes a card change ([`Self::save_catalog_item`]); the
    /// caller records the new version ([`Self::record_catalog_change`]).
    fn store_catalog_update(&mut self, old: &CatalogItem, item: &mut CatalogItem) -> Result<()> {
        self.ensure_initial_catalog_version(old)?;
        let actor = self.actor().user_id;
        item.updated_by = Some(actor);
        item.updated_at = now_ts();
        item.version = old.version + 1;
        let data = serde_json::to_string(&item.data)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_catalog_items SET code=?2, name=?3, parent_id=?4, is_group=?5, org_id=?6, data=?7,
                 updated_at=?8, version=?9, updated_by=?10, subtype=?11, name_key=?12 WHERE id=?1",
                params![
                    item.id,
                    item.code,
                    item.name,
                    item.parent,
                    item.is_group,
                    item.org,
                    data,
                    item.updated_at,
                    item.version,
                    actor,
                    item.subtype,
                    uk_sort_key(&item.name)
                ],
            )
        })?;
        crate::platform::storage::projection::write_object(
            self.conn(),
            self.app(),
            crate::platform::storage::projection::Object::Card(item),
        )?;
        self.note_card(&old.catalog_type, old.org.as_ref());
        if item.org != old.org {
            self.note_card(&item.catalog_type, item.org.as_ref());
        }
        // The calculators that read the card replay the keys it touches (`calc_reads`).
        self.dirty_card_readers(old, item)
    }

    /// Records a `Card(catalog)` change for the card's organization (`None`: a card of the
    /// database, shared by the organizations), dated from the beginning. Any card change counts,
    /// not only a change of the fields the closing reads: a verdict's set of classes tells whether
    /// it read the card.
    fn note_card(&mut self, catalog: &str, org: Option<&Id>) {
        self.tx_changes_mut().note(
            crate::platform::ledger::writer::Scope::of(org),
            crate::platform::ledger::writer::InputClass::Card(catalog.to_string()),
            crate::platform::ledger::writer::ChangeFrom::Start,
        );
    }

    /// The version of an item in `pri_core_catalog_versions` and its record in the journal
    /// ([`CatalogVersionAction`]).
    pub(crate) fn record_catalog_change(
        &mut self,
        old: Option<&CatalogItem>,
        item: &CatalogItem,
        action: CatalogVersionAction,
        restored_from: Option<i64>,
    ) -> Result<()> {
        // Touches the module marks of the documents whose rule reads this card.
        self.touch_marks_of_card(item)?;
        let op = self.audit_op_id()?;
        let json_1248 = serde_json::to_string(item)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "INSERT INTO pri_core_catalog_versions(item_id, version, action, body, user_id, op_id, changed_at, restored_from)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                item.id,
                item.version,
                action.code(),
                json_1248,
                self.actor().user_id,
                op,
                now_ts(),
                restored_from
            ],
        )
        })?;
        let summary = match old {
            Some(old) => crate::audit::diff::catalog_summary(&self.read(), old, item)?,
            None => Value::Null,
        };
        let mut details = json!({"type": item.catalog_type, "name": item.name});
        if !summary.is_null() {
            details["summary"] = summary;
        }
        if let Some(n) = restored_from {
            details["restoredFrom"] = json!(n);
        }
        let org = if item.catalog_type == "organization" {
            Some(item.id)
        } else {
            item.org
        };
        self.audit_entry(crate::audit::AuditEntry {
            action: if action == CatalogVersionAction::Restore {
                "RESTORE_VERSION"
            } else {
                action.code()
            },
            entity: crate::audit::AuditEntity::Catalog.into(),
            entity_id: item.id.to_string(),
            object_type: item.catalog_type.clone(),
            label: self.catalog_label(item),
            org,
            version: Some(item.version),
            details,
        })
    }

    /// Low-level insert without validation, for seeders of well-known data. A row without an author
    /// gets the call's actor («Система» for the seeders), because a card's author is never empty
    /// (`pri_core_catalog_items.created_by` / `updated_by` are `NOT NULL`).
    pub(crate) fn insert_catalog_row(&mut self, item: &CatalogItem) -> Result<()> {
        let now = now_ts();
        let actor = self.actor().user_id;
        // A seeded row names no author: it is the actor's (not a fallback of a missing value).
        let created_by = match item.created_by {
            Some(by) => by,
            None => actor,
        };
        let updated_by = match item.updated_by {
            Some(by) => by,
            None => created_by,
        };
        let json_1302 = serde_json::to_string(&item.data)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            &format!(
                "INSERT INTO pri_core_catalog_items({ITEM_COLS}, name_key) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15,?16)"
            ),
            params![
                item.id,
                item.catalog_type,
                item.code,
                item.name,
                item.parent,
                item.is_group,
                item.org,
                json_1302,
                item.deletion_mark,
                if item.created_at.is_empty() {
                    &now
                } else {
                    &item.created_at
                },
                if item.updated_at.is_empty() {
                    &now
                } else {
                    &item.updated_at
                },
                item.version.max(1),
                created_by,
                updated_by,
                item.subtype,
                uk_sort_key(&item.name),
            ],
        )
        })?;
        crate::platform::storage::projection::write_object(
            self.conn(),
            self.app(),
            crate::platform::storage::projection::Object::Card(item),
        )?;
        self.note_card(&item.catalog_type, item.org.as_ref());
        Ok(())
    }

    /// Refreshes the name and data of a card in one of the program's classifiers (`kved`,
    /// `country`, `kzep`, the tax offices) from its data file. Like [`Self::insert_catalog_row`],
    /// it runs no card checks and records no history version, because the classifier belongs to the
    /// program. Verdicts that read the card see it as changed.
    pub(crate) fn refresh_classifier_row(
        &mut self,
        item: &CatalogItem,
        name: &str,
        data: &Row,
    ) -> Result<()> {
        let text = serde_json::to_string(data)?;
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
                "UPDATE pri_core_catalog_items SET name = ?2, data = ?3, name_key = ?4,
                   updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id = ?1",
                params![item.id, name, text, uk_sort_key(name)],
            )
        })?;
        // Updates the card's search texts for the new name and data.
        let refreshed = CatalogItem {
            name: name.to_string(),
            data: data.clone(),
            ..item.clone()
        };
        crate::platform::storage::projection::write_object(
            self.conn(),
            self.app(),
            crate::platform::storage::projection::Object::Card(&refreshed),
        )?;
        self.note_card(&item.catalog_type, item.org.as_ref());
        Ok(())
    }

    /// Convenience for seeders/tests: validated create of an item with a code, name and data.
    pub fn create_catalog_item(
        &mut self,
        catalog_type: &str,
        code: &str,
        name: &str,
        data: Value,
    ) -> Result<CatalogItem> {
        self.save_catalog_item(
            catalog_type,
            CatalogItemInput {
                id: None,
                code: if code.is_empty() {
                    None
                } else {
                    Some(code.to_string())
                },
                name: Some(name.to_string()),
                parent: None,
                is_group: Some(false),
                subtype: None,
                data: data.as_object().cloned(),
                version: None,
            },
        )
    }

    /// Sets or clears the deletion mark.
    pub fn mark_catalog_deleted(
        &mut self,
        catalog_type: &str,
        id: &Id,
        mark: bool,
    ) -> Result<CatalogItem> {
        let old = self.catalog_item_of(catalog_type, id)?;
        if old.deletion_mark == mark {
            return Ok(old);
        }
        // `check(Withdraw)` of the owner, then of the type's extensions, with all their errors at
        // once. `availableActions` uses this withdrawal rule to disable «Позначити на вилучення»,
        // and only its permit sets the mark
        let permit = if mark {
            Some(crate::platform::withdraw::card(&self.read(), catalog_type, &old)?.permit()?)
        } else {
            None
        };
        self.ensure_initial_catalog_version(&old)?;
        let mut item = old.clone();
        match permit {
            Some(permit) => permit.mark_card(&mut item),
            None => item.deletion_mark = false,
        }
        item.updated_at = now_ts();
        item.version = old.version + 1;
        item.updated_by = Some(self.actor().user_id);
        crate::platform::write_guard::platform_write(|| {
            self.conn().execute(
            "UPDATE pri_core_catalog_items SET deletion_mark=?2, updated_at=?3, version=?4, updated_by=?5 WHERE id=?1",
            params![item.id, mark, item.updated_at, item.version, item.updated_by],
        )
        })?;
        self.note_card(catalog_type, old.org.as_ref());
        self.record_catalog_change(
            Some(&old),
            &item,
            if mark {
                CatalogVersionAction::MarkDeleted
            } else {
                CatalogVersionAction::UnmarkDeleted
            },
            None,
        )?;
        self.notify(
            crate::audit::AuditEntity::Catalog,
            item.id,
            if mark { "DELETED" } else { "UNDELETED" },
        );
        Ok(item)
    }
}

/// The SQL of [`ReadCtx::catalog_by_org_code`] (`?1` the type, `?2` the organization, `?3` the
/// code), which uses the index `(type, org_id, code)`.
fn by_org_code_sql() -> String {
    format!(
        "SELECT {ITEM_COLS} FROM pri_core_catalog_items
         WHERE type = ?1 AND org_id = ?2 AND code = ?3 AND deletion_mark = 0
         ORDER BY created_at LIMIT 1"
    )
}

pub mod owners;
pub(crate) mod predefined;
pub mod texts;

#[cfg(test)]
mod plan_tests {
    fn plan(sql: &str, args: &[&str]) -> Vec<String> {
        let t = crate::testing::TestApp::new();
        t.conn
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap()
            .query_map(rusqlite::params_from_iter(args), |r| r.get::<_, String>(3))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }

    /// Finding an organization's item by code searches the type index `(type, org_id, code)` rather
    /// than scanning the catalog.
    #[test]
    fn an_item_of_an_organization_by_its_code_is_read_by_the_index_of_the_type() {
        let p = plan(&super::by_org_code_sql(), &["t", "o", "c"]);
        assert!(
            p.iter().any(|l| l.contains(
                "pri_core_catalog_items USING INDEX pri_core_catalog_items__ix_type (type=? AND org_id=? AND code=?)"
            )),
            "{p:?}"
        );
        assert!(!p.iter().any(|l| l.starts_with("SCAN")), "{p:?}");
    }

    /// An owner's items are read through the owner index and each item by its primary key, never by
    /// scanning the catalog or the index.
    #[test]
    fn the_items_of_an_owner_are_read_by_the_index_of_the_owners() {
        let p = plan(&super::owners::of_owner_sql(), &["o", "t"]);
        assert!(
            p.iter()
                .any(|l| l.contains("drv_core_catalog_owners__ix_owner (owner_id=? AND type=?)")),
            "{p:?}"
        );
        assert!(
            p.iter()
                .any(|l| l.contains("pri_core_catalog_items USING INDEX sqlite_autoindex_pri_core_catalog_items_1 (id=?)")
                    || l.contains("pri_core_catalog_items USING PRIMARY KEY (id=?)")),
            "{p:?}"
        );
        assert!(!p.iter().any(|l| l.starts_with("SCAN")), "{p:?}");
    }
}

#[cfg(test)]
mod presentation_tests {
    use super::{CatalogItem, present};
    use serde_json::json;

    #[test]
    fn a_classifier_is_shown_by_its_code_and_name() {
        let kved = CatalogItem::new("kved", "Вантажний автомобільний транспорт").with_code("49.41");
        assert_eq!(
            present("{code} {name}", &kved),
            "49.41 Вантажний автомобільний транспорт"
        );
        assert_eq!(
            present("{name}", &kved),
            "Вантажний автомобільний транспорт"
        );
        let cp = CatalogItem::new("counterparty", "ТОВ «Альфа»")
            .with_data(json!({"edrpou": "41000007"}));
        assert_eq!(present("{name} ({edrpou})", &cp), "ТОВ «Альфа» (41000007)");
        // A part without its value is left out with its space.
        let no_code = CatalogItem::new("kved", "Без коду");
        assert_eq!(present("{code} {name}", &no_code), "Без коду");
        // An empty template result falls back to the code.
        let only_code = CatalogItem::new("kved", "").with_code("01.11");
        assert_eq!(present("{name}", &only_code), "01.11");
    }
}

#[cfg(test)]
mod record_note_tests {
    use super::with_record_note;

    #[test]
    fn the_note_of_the_record_stays_with_the_linked_name() {
        let p = || "Бондар Олег Іванович".to_string();
        assert_eq!(
            with_record_note(p(), "Бондар Олег Іванович (сумісництво)"),
            "Бондар Олег Іванович (сумісництво)"
        );
        // Another person is chosen: their name, plus the record's note.
        assert_eq!(
            with_record_note(p(), "Литвин О. (ЦПХ)"),
            "Бондар Олег Іванович (ЦПХ)"
        );
        assert_eq!(with_record_note(p(), "Бондар О. І."), p());
        assert_eq!(with_record_note(p(), ""), p());
    }
}
/// Writes `name_key = ukey(name)` for every card whose key differs (a card written bypassing the
/// writer, or a key from another version of [`uk_sort_key`]) and returns how many were written. The
/// card writer owns the column (`writer-sql`); the full opening path and the rebuild call it
/// (`storage::tiers::rekey_names`).
pub(crate) fn rekey_names(conn: &rusqlite::Connection) -> Result<usize> {
    Ok(crate::platform::write_guard::platform_write(|| {
        conn.execute(
            "UPDATE pri_core_catalog_items SET name_key = ukey(name) WHERE name_key IS NOT ukey(name)",
            [],
        )
    })?)
}

#[cfg(test)]
mod tests {
    use super::uk_sort_key;

    /// Surnames sort in Ukrainian alphabetical order: «ґ» after «г», «є» after «е», «і», «ї» after
    /// «и»; the apostrophe, however typed, is not a letter («Мареш» and «Мар'яненко» on either side
    /// of «Марченко»). The client keeps the same list (`grid_sort_test.dart`).
    #[test]
    fn surnames_are_in_the_order_of_the_ukrainian_alphabet() {
        let sorted = [
            "Авраменко",
            "Гнатюк",
            "Ґалаґан",
            "Дем’яненко",
            "Ємець",
            "Єременко",
            "Жук",
            "Зінченко",
            "Іваненко",
            "Їжакевич",
            "Йосипенко",
            "Мареш",
            "Марченко",
            "Мар'яненко",
            "Марʼянчук",
            "Яценко",
        ];
        let mut v = sorted.to_vec();
        v.reverse();
        v.sort_by_cached_key(|s| uk_sort_key(s));
        assert_eq!(v, sorted);
        assert_eq!(uk_sort_key("Мар'яненко"), uk_sort_key("МАР’ЯНЕНКО"));
    }
}
