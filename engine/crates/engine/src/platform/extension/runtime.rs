//! Where the extension hooks run. Each runs where the corresponding builder hook runs, so a builder
//! hook and an extension on the same target keep their registration order.
//!
//! | hook | card ([`super::Of`]) | documents ([`super::ByCap`]) |
//! |---|---|---|
//! | fields, tables, anchor | `catalog_extension*` | `document_extension_*` (with the body keys of `engine.body_matches_structure`) |
//! | `fill` | `catalog_before_save` | — |
//! | `check(Edit)` | `catalog_warnings` | `document_warnings("*")`, filtered by capability |
//! | `check(Commit)` | `catalog_validate` | stage 2 of posting, after the type's rules |
//! | `check(Withdraw)` | a card's deletion mark | stage 1 of unposting and of marking for deletion |
//! | `states` | `catalog_field_states` | the document's `fieldStates`, after the type's |
//! | `values` | `catalog_computed` (skipped after its first call when not implemented) | — (a document has no computed values) |
//! | `contribute` | — | stage 3, in `PostingCtx::build` after the type's `post` |
//! | `after` | `catalog_after_create` ([`super::Event::Created`]) | after stage 7 ([`super::Event::Posted`], `Unposted`, `Deleted`) |
//! | `MOVES` | — | `document_moves` and `document_records_info` |

use std::sync::Arc;

use super::hooks::{Hook, HookState, Window, misuse, reading};
use super::{Checks, Event, ExtRow, Extension, Moves, Phase, States, Subject, Target, Values};
use crate::app::{AppBuilder, CatalogExtension, FieldAnchor};
use crate::catalog::CatalogItem;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::{Document, MovementSet};
use crate::error::{Error, FieldError, Result};
use crate::field_states::FieldState;
use crate::meta::capabilities::Capability;
use crate::platform::acting::ModuleScope;
use crate::posting::PostingCtx;
use crate::typed::{FieldSet, TableSet};

type SubjectOf<E> = <<E as Extension>::On as Target>::Subject;

/// Runs `f` as the extension's module. This serves the guard of the modules' tables: a hook reads
/// its module's tables (`PostingReads::own_tables`), no matter which module's object it runs on.
/// `None` means an extension of the core or of a platform crate.
fn as_extension<R>(scope: Option<ModuleScope>, f: impl FnOnce() -> R) -> R {
    match scope {
        Some(s) => s.run(f),
        None => f(),
    }
}

/// `std::any::type_name` of the extension (its name in the errors).
fn name_of<E: Extension>() -> &'static str {
    std::any::type_name::<E>()
}

/// Whether a path of a message of `fill` is a field of the extension, of its tables or of
/// `E::GUARDS`.
fn allowed_path<E: Extension>(path: &str) -> bool {
    let prefix = <SubjectOf<E> as Subject>::PREFIX;
    let Some(rest) = path.strip_prefix(prefix) else {
        return false;
    };
    let head = match rest.split_once(['[', '.']) {
        Some((head, _)) => head,
        None => rest,
    };
    let mut tables = Vec::new();
    E::Tables::names(&mut tables);
    E::Fields::key_list().contains(&head)
        || tables.contains(&head)
        || E::GUARDS.iter().any(|g| g.name() == rest)
}

/// Splits the messages of a `fill` of `E` into input refusals, named as the object names them, and
/// the extension's own messages. A strict read of an object value (a card field, not the
/// extension's) rejects a malformed value with the bare field key (`kind`). This is an error in the
/// value the user typed (the generic save check names the same field), not a message the extension
/// put on a field outside its declaration. It gets the object path (`data.kind`), so the save
/// returns 1001 with the other field errors instead of an internal error. The extension's messages
/// are checked against its declaration: one on an object path outside it is a misuse.
fn input_refusals<E: Extension>(
    subject: &SubjectOf<E>,
    messages: Vec<FieldError>,
) -> (Vec<FieldError>, Vec<FieldError>) {
    let prefix = <SubjectOf<E> as Subject>::PREFIX;
    let (typed, own): (Vec<_>, Vec<_>) = messages.into_iter().partition(|m| {
        !prefix.is_empty() && !m.field.starts_with(prefix) && subject.head().contains_key(&m.field)
    });
    let typed = typed
        .into_iter()
        .map(|m| FieldError {
            field: format!("{prefix}{}", m.field),
            ..m
        })
        .collect();
    (typed, own)
}

/// The draft of the extension's own fields.
fn draft<E: Extension>(ctx: &ReadCtx<'_>, subject: &SubjectOf<E>) -> super::Draft<E> {
    // saturate(input): `draft` reads the input of a form, card or draft before it is saved; the
    // generic save check names a malformed field
    E::Fields::read_draft_in(subject.head(), &ctx.currencies()).value
}

/// `fill` of `E` over the object (a card before its checks).
pub(crate) fn fill<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &mut SubjectOf<E>,
) -> Result<()> {
    let name = name_of::<E>();
    state
        .run(Hook::Fill, || {
            let on = E::On::read(ctx, subject)?;
            let mut row = ExtRow::<E>::new(subject);
            let result = reading(ctx.conn(), Window::ReadOnly, name, || {
                E::fill(ctx, &on, &mut row)
            });
            if !row.misuse.is_empty() {
                return Err(misuse(name, &row.misuse));
            }
            match result {
                Err(Error::Validation { messages }) => {
                    let (typed, messages) = input_refusals::<E>(subject, messages);
                    let outside: Vec<String> = messages
                        .iter()
                        .filter(|m| !allowed_path::<E>(&m.field))
                        .map(|m| {
                            format!("помилка на полі «{}» поза своїми полями й GUARDS", m.field)
                        })
                        .collect();
                    if !outside.is_empty() {
                        return Err(misuse(name, &outside));
                    }
                    Err(Error::Validation {
                        messages: typed.into_iter().chain(messages).collect(),
                    })
                }
                r => r,
            }
        })
        .map(|_| ())
}

/// Runs `check` of `E` in `phase` and `window` and returns the messages in call order; `true` marks
/// an error. The window reflects the purpose of the call, not its phase. A save (`fill`,
/// `check(Commit)`, and `check(Withdraw)` before the write) uses [`Window::ReadOnly`]. Showing an
/// object uses [`Window::Watched`] (`hooks.rs`): `check(Edit)`, and `check(Withdraw)` for the
/// `availableActions` of `doc.get`, of every `doc.list` row and of a save response.
pub(crate) fn check<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &SubjectOf<E>,
    phase: Phase,
    window: Window,
) -> Result<Vec<(bool, FieldError)>> {
    let name = name_of::<E>();
    let checked = state
        .run(Hook::Check, || {
            let on = E::On::read(ctx, subject)?;
            let ext = draft::<E>(ctx, subject);
            let mut out = Checks::<E>::new(phase);
            reading(ctx.conn(), window, name, || {
                E::check(ctx, &on, &ext, phase, &mut out)
            })?;
            if !out.misuse.is_empty() {
                return Err(misuse(name, &out.misuse));
            }
            Ok(out.out)
        })?
        // A hook not implemented: no message.
        .unwrap_or_else(Vec::new);
    if phase != Phase::Commit {
        return Ok(checked);
    }
    // Checks that scan the books run at commit only, not on the form or on withdrawal, which
    // `availableActions` shows on every journal row.
    let books = state
        .run(Hook::CheckBooks, || {
            let on = E::On::read(ctx, subject)?;
            let ext = draft::<E>(ctx, subject);
            let mut out = Checks::<E>::new(phase);
            reading(ctx.conn(), window, name, || {
                E::check_books(ctx, &on, &ext, phase, &mut out)
            })?;
            if !out.misuse.is_empty() {
                return Err(misuse(name, &out.misuse));
            }
            Ok(out.out)
        })?
        .unwrap_or_else(Vec::new);
    Ok(checked.into_iter().chain(books).collect())
}

/// The errors of `check` of `E` in a blocking phase (`Commit`, `Withdraw`), in `window`.
fn errors<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &SubjectOf<E>,
    phase: Phase,
    window: Window,
) -> Result<Vec<FieldError>> {
    Ok(check::<E>(state, ctx, subject, phase, window)?
        .into_iter()
        .filter(|(error, _)| *error)
        .map(|(_, m)| m)
        .collect())
}

/// All messages of `check(Edit)` of `E`: the response warnings.
fn warnings<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &SubjectOf<E>,
) -> Result<Vec<FieldError>> {
    Ok(
        check::<E>(state, ctx, subject, Phase::Edit, Window::Watched)?
            .into_iter()
            .map(|(_, m)| m)
            .collect(),
    )
}

/// What an extension's `states` gives: field states by path.
type Stated = Vec<(String, FieldState)>;

/// `states` of `E` over the object.
fn states<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &SubjectOf<E>,
) -> Result<Stated> {
    let name = name_of::<E>();
    Ok(state
        .run(Hook::States, || {
            let on = E::On::read(ctx, subject)?;
            let ext = draft::<E>(ctx, subject);
            let mut out = States::<E>::new();
            reading(ctx.conn(), Window::Watched, name, || {
                E::states(ctx, &on, &ext, &mut out)
            })?;
            Ok(out.states)
        })?
        // A hook not implemented: no state.
        .unwrap_or_else(Vec::new))
}

/// `values` of `E` over a card: the values the API shows for its fields.
fn values<E: Extension>(
    state: &HookState,
    ctx: &ReadCtx<'_>,
    subject: &SubjectOf<E>,
) -> Result<Vec<(String, serde_json::Value)>> {
    let name = name_of::<E>();
    Ok(state
        .run(Hook::Values, || {
            let on = E::On::read(ctx, subject)?;
            let ext = draft::<E>(ctx, subject);
            let mut out = Values::<E>::new();
            reading(ctx.conn(), Window::Watched, name, || {
                E::values(ctx, &on, &ext, &mut out)
            })?;
            if !out.misuse.is_empty() {
                return Err(misuse(name, &out.misuse));
            }
            Ok(out.values)
        })?
        // A hook not implemented: no value.
        .unwrap_or_else(Vec::new))
}

/// `after` of `E` on an event of the object: as the module of the extension, in the scope
/// `DerivedWriter::After` (no movement, no entry).
fn after<E: Extension>(
    state: &HookState,
    tx: &mut WriteCtx<'_>,
    subject: &SubjectOf<E>,
    event: Event,
    module: &str,
) -> Result<()> {
    let name = name_of::<E>();
    state
        .run(Hook::After, || {
            let read = tx.read();
            let on = E::On::read(&read, subject)?;
            let ext = draft::<E>(&read, subject);
            tx.as_module(module, |c| {
                c.in_after_scope(name, module, |c| E::after(c, &on, &ext, event))
            })
        })
        .map(|_| ())
}

/// Registers the extension `E` of a card of the core `code` at the places of the old functions.
pub(crate) fn lower_card<E>(
    app: &mut AppBuilder,
    code: &'static str,
    state: Arc<HookState>,
    module: &str,
) where
    E: Extension,
    E::On: Target<Subject = CatalogItem>,
{
    let fields = E::Fields::field_metas();
    let tables = E::Tables::table_metas();
    if !fields.is_empty() || !tables.is_empty() {
        let anchor = match E::ANCHOR {
            super::Anchor::End => None,
            super::Anchor::After(f) => Some(FieldAnchor::After(f.to_string())),
            super::Anchor::Before(f) => Some(FieldAnchor::Before(f.to_string())),
        };
        app.push_catalog_extension(
            code,
            anchor,
            CatalogExtension {
                module: String::new(),
                fields,
                tables,
                validate: None,
                data_checks: vec![crate::meta::DataCheck(
                    crate::platform::typed::store::unreadable_data::<E::Fields>,
                )],
            },
        );
    }
    let scope = app.registering_module().map(ModuleScope::of);
    let s = state.clone();
    app.catalog_before_save(code, move |ctx, item| {
        as_extension(scope, || fill::<E>(&s, ctx, item))
    });
    let s = state.clone();
    app.catalog_validate(code, move |ctx, item| {
        as_extension(scope, || {
            Error::check(errors::<E>(&s, ctx, item, Phase::Commit, Window::ReadOnly)?)
        })
    });
    let s = state.clone();
    app.catalog_warnings(code, move |ctx, item| {
        as_extension(scope, || warnings::<E>(&s, ctx, item))
    });
    let s = state.clone();
    app.catalog_field_states(code, move |ctx, item| {
        as_extension(scope, || states::<E>(&s, ctx, item))
    });
    // The values apply to every card the API returns (each `catalog.list` row): an extension that
    // does not implement `values` is skipped after the first call (`HookState`), so what its
    // `states` reads costs nothing in a list.
    let s = state.clone();
    app.catalog_computed(code, move |ctx, item, data| {
        for (k, v) in as_extension(scope, || values::<E>(&s, ctx, item))? {
            data.insert(k, v);
        }
        Ok(())
    });
    let s = state.clone();
    let m = module.to_string();
    app.catalog_after_create(code, move |tx, item| {
        after::<E>(&s, tx, item, Event::Created, &m)
    });
    let s = state.clone();
    app.slot_mut::<CardWithdraw>().0.push((
        code,
        Arc::new(
            move |ctx: &ReadCtx<'_>, item: &CatalogItem, window: Window| {
                as_extension(scope, || {
                    errors::<E>(&s, ctx, item, Phase::Withdraw, window)
                })
            },
        ),
    ));
    let s = state;
    app.slot_mut::<CardSaveWarnings>().0.push((
        code,
        Arc::new(move |ctx: &ReadCtx<'_>, item: &CatalogItem| {
            as_extension(scope, || {
                Ok(check::<E>(&s, ctx, item, Phase::Commit, Window::ReadOnly)?
                    .into_iter()
                    .filter_map(|(error, m)| (!error).then_some(m))
                    .collect())
            })
        }),
    ));
}

/// Warnings of `check(Commit)` and `check_books` of card extensions, by catalog type, in
/// registration order ([`card_save_warnings`]).
#[derive(Default)]
pub(crate) struct CardSaveWarnings(Vec<(&'static str, SaveWarningsFn)>);

/// The extension warnings for a card a user saved, computed after the save (read-only window).
type SaveWarningsFn =
    Arc<dyn Fn(&ReadCtx<'_>, &CatalogItem) -> Result<Vec<FieldError>> + Send + Sync>;

/// The extension warnings for a card a user saved, for the `catalog.save` response.
pub(crate) fn card_save_warnings(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Vec<FieldError>> {
    let Some(hooks) = ctx.app().slot::<CardSaveWarnings>() else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for (code, f) in &hooks.0 {
        if *code == item.catalog_type {
            out.extend(f(ctx, item)?);
        }
    }
    Ok(out)
}

/// The check of a card marked for deletion (`check(Withdraw)`), in the window of its purpose.
type WithdrawFn =
    Arc<dyn Fn(&ReadCtx<'_>, &CatalogItem, Window) -> Result<Vec<FieldError>> + Send + Sync>;

/// The checks of the cards marked for deletion, by catalog type, in registration order.
#[derive(Default)]
pub(crate) struct CardWithdraw(Vec<(&'static str, WithdrawFn)>);

/// `check(Withdraw)` of the extensions of a card the user marks for deletion; `window` reflects the
/// purpose (the mark itself, or `availableActions` showing it). All their errors come at once
/// (1001).
pub(crate) fn withdraw_card(ctx: &ReadCtx<'_>, item: &CatalogItem, window: Window) -> Result<()> {
    let Some(hooks) = ctx.app().slot::<CardWithdraw>() else {
        return Ok(());
    };
    let mut out = Vec::new();
    // The windows of the extensions share one switch of `query_only` (`ReadOnlyPhase`).
    let _hold = held(ctx, window);
    for (code, f) in &hooks.0 {
        if *code == item.catalog_type {
            out.extend(f(ctx, item, window)?);
        }
    }
    Error::check(out)
}

/// Holds the read-only windows of one save (`ReadOnlyPhase`); a watched window needs no hold,
/// because it switches nothing.
fn held<'c>(ctx: &'c ReadCtx<'_>, window: Window) -> Option<crate::posting::ReadOnlyPhase<'c>> {
    match window {
        Window::ReadOnly => Some(crate::posting::ReadOnlyPhase::begin(ctx.conn())),
        Window::Watched => None,
    }
}

/// The hooks of an extension of the documents with a capability (monomorphized for `E`).
pub(crate) struct DocHook {
    cap: Capability,
    module: String,
    /// The module that owns the hook code ([`as_extension`]).
    scope: Option<ModuleScope>,
    state: Arc<HookState>,
    /// All messages of `check` (and of `check_books` in a blocking phase) as
    /// `(is an error, message)`.
    messages: DocMessages,
    states: fn(&HookState, &ReadCtx<'_>, &Document) -> Result<Stated>,
    contribute: fn(&HookState, &PostingCtx<'_>, &Document, &mut MovementSet) -> Result<()>,
    after: fn(&HookState, &mut WriteCtx<'_>, &Document, Event, &str) -> Result<()>,
}

/// `check` of an extension of a document in a phase: `(is an error, message)` in order.
type DocMessages =
    fn(&HookState, &ReadCtx<'_>, &Document, Phase, Window) -> Result<Vec<(bool, FieldError)>>;

/// Document extension hooks, in registration order.
#[derive(Default)]
pub(crate) struct DocHooks(Vec<DocHook>);

fn doc_messages<E>(
    s: &HookState,
    ctx: &ReadCtx<'_>,
    doc: &Document,
    p: Phase,
    w: Window,
) -> Result<Vec<(bool, FieldError)>>
where
    E: Extension,
    E::On: Target<Subject = Document>,
{
    check::<E>(s, ctx, doc, p, w)
}

fn doc_states<E>(s: &HookState, ctx: &ReadCtx<'_>, doc: &Document) -> Result<Stated>
where
    E: Extension,
    E::On: Target<Subject = Document>,
{
    states::<E>(s, ctx, doc)
}

fn doc_contribute<E>(
    s: &HookState,
    r: &PostingCtx<'_>,
    doc: &Document,
    set: &mut MovementSet,
) -> Result<()>
where
    E: Extension,
    E::On: Target<Subject = Document>,
{
    let name = name_of::<E>();
    s.run(Hook::Contribute, || {
        let read = r.read();
        let on = E::On::read(read, doc)?;
        let ext = draft::<E>(read, doc);
        let mut out = Moves::<E>::new();
        E::contribute(r, &on, &ext, &mut out)?;
        if !out.misuse.is_empty() {
            return Err(misuse(name, &out.misuse));
        }
        set.regs.extend(out.regs);
        set.info.extend(out.info);
        Ok(())
    })
    .map(|_| ())
}

fn doc_after<E>(
    s: &HookState,
    tx: &mut WriteCtx<'_>,
    doc: &Document,
    e: Event,
    module: &str,
) -> Result<()>
where
    E: Extension,
    E::On: Target<Subject = Document>,
{
    after::<E>(s, tx, doc, e, module)
}

/// Registers the extension `E` of the documents with `cap` at the places of the old functions.
pub(crate) fn lower_documents<E>(
    app: &mut AppBuilder,
    cap: Capability,
    state: Arc<HookState>,
    module: &str,
) where
    E: Extension,
    E::On: Target<Subject = Document>,
{
    // The registers first: the `related` of the types, as `document_moves`.
    if !E::MOVES.is_empty() {
        let moves = super::moves::codes(E::MOVES);
        app.document_moves(cap.clone(), &moves);
        app.document_records_info(cap.clone(), &moves);
    }
    // An extension field that refers to a document declares its link kind
    const {
        assert!(
            <E::Fields as crate::typed::FieldSet>::BARE_DOC_REFS == 0
                && <E::Tables as crate::typed::TableSet>::BARE_DOC_REFS == 0,
            "a field of the extension refers to a document without a kind of link (`AnyDocRef`, `CapRef` of a document): write `Link<engine::links::<Kind>, …>`"
        )
    };
    let fields = E::Fields::field_metas();
    if !fields.is_empty() {
        app.document_extension_at(cap.clone(), E::ANCHOR, fields);
        crate::platform::typed::bodies::register_ext::<E::Fields>(app, cap.clone());
    }
    let tables = E::Tables::table_metas();
    if !tables.is_empty() {
        app.document_extension_tables(cap.clone(), tables);
        let mut links = Vec::new();
        <E::Tables as crate::typed::TableSet>::links(&mut links);
        if !links.is_empty() {
            app.slot_mut::<crate::platform::typed::bodies::TypedBodies>()
                .extension_links
                .push((cap.clone(), links));
        }
    }
    let scope = app.registering_module().map(ModuleScope::of);
    let s = state.clone();
    let c = cap.clone();
    app.document_warnings("*", move |reads, doc| {
        if !reads.app().document_has(&doc.doc_type, c.clone()) {
            return Ok(Vec::new());
        }
        // The engine's own context behind the bounded reads; the extension's `check(Edit)` receives
        // it as `&dyn BoundedReads` again.
        let ctx = crate::posting::bounded_read_ctx(reads);
        as_extension(scope, || warnings::<E>(&s, ctx, doc))
    });
    app.slot_mut::<DocHooks>().0.push(DocHook {
        cap,
        module: module.to_string(),
        scope,
        state,
        messages: doc_messages::<E>,
        states: doc_states::<E>,
        contribute: doc_contribute::<E>,
        after: doc_after::<E>,
    });
}

/// The extension hooks for the type of `doc`.
fn doc_hooks<'a>(app: &'a crate::App, doc: &'a Document) -> impl Iterator<Item = &'a DocHook> + 'a {
    let meta = app.document_meta(&doc.doc_type);
    let hooks: &[DocHook] = match app.slot::<DocHooks>() {
        Some(h) => &h.0,
        // No extension of documents in the application.
        None => &[],
    };
    hooks
        .iter()
        .filter(move |h| meta.is_some_and(|m| m.capabilities.contains(&h.cap)))
}

/// Whether the type of `doc` has an extension.
fn extended(app: &crate::App, doc: &Document) -> bool {
    doc_hooks(app, doc).next().is_some()
}

/// All messages of `check(phase)` (and `check_books`) of document extensions in `window`, as
/// `(is an error, message)` in registration order. `Commit` is stage 2, `Withdraw` stage 1.
fn document_messages(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    phase: Phase,
    window: Window,
) -> Result<Vec<(bool, FieldError)>> {
    let app = ctx.app();
    let mut out = Vec::new();
    if !extended(app, doc) {
        return Ok(out);
    }
    // The windows of the extensions share one switch of `query_only` (`ReadOnlyPhase`).
    let _hold = held(ctx, window);
    for h in doc_hooks(app, doc) {
        out.extend(as_extension(h.scope, || {
            (h.messages)(&h.state, ctx, doc, phase, window)
        })?);
    }
    Ok(out)
}

/// Errors of `check(phase)` of document extensions in `window`, in registration order (`Commit` is
/// stage 2, `Withdraw` stage 1).
pub(crate) fn document_errors(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    phase: Phase,
    window: Window,
) -> Result<Vec<FieldError>> {
    Ok(document_messages(ctx, doc, phase, window)?
        .into_iter()
        .filter_map(|(error, m)| error.then_some(m))
        .collect())
}

/// Warnings of `check(Commit)` and `check_books` from the extensions of a document a user posts,
/// computed after its movements are written.
pub(crate) fn document_warnings_of_posting(
    ctx: &ReadCtx<'_>,
    doc: &Document,
) -> Result<Vec<FieldError>> {
    Ok(
        document_messages(ctx, doc, Phase::Commit, Window::ReadOnly)?
            .into_iter()
            .filter_map(|(error, m)| (!error).then_some(m))
            .collect(),
    )
}

/// Adds the errors of the extensions' `check(Commit)` after those of the document type's rules
/// (stage 2), so all errors come at once. The extension warnings go into `warnings` (the posting
/// warnings).
pub(crate) fn with_commit_errors(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    own: Result<()>,
    warnings: &mut Vec<FieldError>,
) -> Result<()> {
    // A type rule error other than a field error ends the stage as is.
    if matches!(own, Err(ref e) if !matches!(e, Error::Validation { .. })) {
        return own;
    }
    let mut extra = Vec::new();
    for (error, m) in document_messages(ctx, doc, Phase::Commit, Window::ReadOnly)? {
        if error {
            extra.push(m);
        } else {
            warnings.push(m);
        }
    }
    if extra.is_empty() {
        return own;
    }
    match own {
        Ok(()) => Err(Error::Validation { messages: extra }),
        Err(Error::Validation { mut messages }) => {
            messages.extend(extra);
            Err(Error::Validation { messages })
        }
        Err(e) => Err(e),
    }
}

/// `check(Withdraw)` of the extensions of a document being unposted or marked for deletion;
/// `window` reflects the purpose (the write, or `availableActions` showing it).
pub(crate) fn withdraw_document(ctx: &ReadCtx<'_>, doc: &Document, window: Window) -> Result<()> {
    Error::check(document_errors(ctx, doc, Phase::Withdraw, window)?)
}

/// Field states from the `states` of document extensions, after those of the document type. A
/// document has no computed values: `Values::value` exists only for a card target.
pub(crate) fn document_states(
    ctx: &ReadCtx<'_>,
    doc: &Document,
    put: &mut dyn FnMut(String, FieldState),
) -> Result<()> {
    let app = ctx.app();
    for h in doc_hooks(app, doc) {
        for (p, s) in as_extension(h.scope, || (h.states)(&h.state, ctx, doc))? {
            put(p, s);
        }
    }
    Ok(())
}

/// Runs the `contribute` of each extension for the document in `r`: their movements join `set`
/// (stage 3, inside the read-only window of `post`) **before** the owner's movements, in
/// registration order. This keeps the line numbers written when the owner posted a module's
/// movement through a port at the start of its plan (`BudgetPayments`: the community's debt, then
/// the account's money).
pub(crate) fn contribute(r: &PostingCtx<'_>, doc: &Document, set: &mut MovementSet) -> Result<()> {
    let app = r.app();
    let mut ext = MovementSet::new();
    // The document type's module: its rows are the posting's own.
    let owner = app.document_meta(&doc.doc_type).map(|m| m.module.as_str());
    for h in doc_hooks(app, doc) {
        let (regs, info) = (ext.regs.len(), ext.info.len());
        as_extension(h.scope, || (h.contribute)(&h.state, r, doc, &mut ext))?;
        // Rows from another module's extension are authored by that module
        // (`ledger::writer::author`).
        let by = (Some(h.module.as_str()) != owner).then(|| h.module.clone());
        for m in &mut ext.regs[regs..] {
            m.by.clone_from(&by);
        }
        ext.info_by
            .extend(std::iter::repeat_n(by, ext.info.len() - info));
    }
    if !ext.regs.is_empty() {
        ext.regs.append(&mut set.regs);
        set.regs = ext.regs;
    }
    if !ext.info.is_empty() {
        ext.info.append(&mut set.info);
        set.info = ext.info;
        // The authors of these records go before the owner's (`None` means the writer of the set).
        ext.info_by.append(&mut set.info_by);
        set.info_by = ext.info_by;
    }
    Ok(())
}

/// Runs the `after` of document extensions on an event (after stage 7).
pub(crate) fn after_document(tx: &mut WriteCtx<'_>, doc: &Document, event: Event) -> Result<()> {
    let app = tx.app();
    if !extended(app, doc) {
        return Ok(());
    }
    let hooks: Vec<&DocHook> = doc_hooks(app, doc).collect();
    for h in hooks {
        (h.after)(&h.state, tx, doc, event, &h.module)?;
    }
    Ok(())
}
