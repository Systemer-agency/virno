//! An extension: the fields and the behaviour a module adds to an object it does not own — a
//! catalog of the core (`Of<K>`) or every document type with a capability (`ByCap<C>`). One trait
//! covers the fields, the checks, the states, the values and the movements:
//!
//! ```ignore
//! impl Extension for LocalTaxOnBankPayment {
//!     type On = ByCap<TaxPaymentBank>;            // the documents with the capability
//!     type Fields = Self;                         // its own fields (`NoFields` — none)
//!     type Tables = NoTables;                     // its own table parts
//!     const ANCHOR: Anchor = Anchor::After("tax"); // where its fields stand in the form
//!     const MOVES: &'static [RegisterKey] = &[RegisterKey::of::<LocalTaxSettlement>()];
//!     fn check(r: &dyn PostingReads, on: &Read<Self>, ext: &Draft<Self>, phase: Phase,
//!              out: &mut Checks<Self>) -> Result<()> { … }
//!     fn contribute(r: &PostingCtx<'_>, on: &Read<Self>, ext: &Draft<Self>,
//!                   out: &mut Moves<Self>) -> Result<()> { … }
//! }
//! m.extend::<LocalTaxOnBankPayment>();
//! ```
//!
//! **Where the code lives.** `impl Extension for` stands only in `src/extensions/` of the module
//! (`<area>/extensions/` in a big one), one file per target (`cargo xtask check-deps layout`,
//! `module-tree`).
//!
//! **What it may.** No instance: every method is associated, the engine keeps monomorphized
//! function pointers. Every hook writes only its own, and the types say which: the fields of the
//! extension are `FieldId<T, E::Fields>` ([`Checks::error`], [`ExtRow::write`] take no other — a
//! field of another structure does not compile), its tables `TableId<R, E::Tables>`, the fields of
//! the owner it names [`TargetField<E::On>`] (`GUARDS`, `FILLS`), its registers [`RegisterKey`]
//! (`MOVES`). Only the membership in a list — an owner field outside `GUARDS` / `FILLS`, a movement
//! of a register outside `MOVES` — is checked at the call, an internal error naming the extension:
//!
//! | hook | when | gets | may |
//! |---|---|---|---|
//! | [`Extension::fill`] | before the checks of a save (the place of `catalog_before_save`) | `&dyn PostingReads` under `query_only` | its own fields and tables ([`ExtRow`]) (an extension of the core only, for a field of [`Extension::FILLS`] it computes on read, the value of the stored card — `ExtRow::keep_stored`, `pub(crate)`); an [`Error::Validation`] only on its own fields and [`Extension::GUARDS`] |
//! | [`Extension::check`] | [`Phase::Edit`] — every JSON of the object (warnings); [`Phase::Commit`] — the save of a card, stage 2 of posting; [`Phase::Withdraw`] — stage 1 of unposting, the deletion mark | `&dyn BoundedReads` | an error on its own fields or [`Extension::GUARDS`], a warning anywhere |
//! | [`Extension::states`] | `fieldStates` only: the form of a card (`catalog.get`) or of a document | `&dyn BoundedReads` | the states of any field ([`States`]) |
//! | [`Extension::values`] | every card the API returns, each row of `catalog.list` too (a card only) | `&dyn PostingReads` | the values the API shows for its own fields and the fields of [`Extension::FILLS`] ([`Values`]; a document has none — `Values::value` exists only for a card target) |
//! | [`Extension::contribute`] | stage 3 of posting, after the `post` of the owner, in the same read-only window; its rows go before those of the owner | [`PostingCtx`] | movements and information records of [`Extension::MOVES`] only; no entries of the ledger (no method) |
//! | [`Extension::after`] | after stage 7, in the transaction, as the module of the extension | [`WriteCtx`] (no raw API of the books) in the scope `DerivedWriter::After` | its own tables, information records, cards; a movement or an entry is refused (`engine.derived_write_scope`) |
//!
//! **Order.** The owner first, then the extensions in the order of the modules and, inside a
//! module, of the calls of `extend`. Each extension hook runs where the corresponding builder hook
//! runs, so a builder hook and an extension on one target keep the order of their registration.

use std::marker::PhantomData;

use crate::catalog::CatalogItem;
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::Document;
use crate::error::Result;
use crate::fields::Row;
use crate::meta::capabilities::Capability;
use crate::posting::{PostingCtx, PostingReads};
use crate::typed::{
    Basis, ByCap, CapKind, CapSource, CardDraft, CardReading, FieldId, FieldSet, Kind, TableSet,
    TypedCatalog,
};

mod checks;
mod decl;
#[doc(hidden)]
pub mod hooks;
mod moves;
mod registry;
mod row;
pub(crate) mod runtime;

pub use checks::{Checks, States, Values};
pub use decl::ExtDecl;
pub use moves::{Moves, RegisterKey};
pub(crate) use registry::{ExtensionBook, register};
pub use registry::{ExtensionInfo, ExtensionTarget};
pub use row::ExtRow;

/// The fields and the behaviour a module adds to an object of another module or of the core
/// (see the module documentation). Registered with `m.extend::<E>()`.
pub trait Extension: Sized + 'static {
    /// The target: a core catalog [`Of<K>`] or the documents with a capability [`ByCap<C>`] (its
    /// view is what the extension reads of them). There is no `"*"`: a target is a type or a
    /// capability. For several targets, register one generic extension several times.
    // surface: The target
    type On: Target;
    /// The extension's own fields (a `#[derive(DocFields)]` / `CatalogFields` structure, often
    /// `Self`); [`crate::typed::NoFields`] if none. The hooks take only its identifiers
    /// (`FieldId<T, Self::Fields>`).
    // surface: The extension's own fields (a `#[derive(DocFields)]` / `CatalogFields` structure,
    // often `Self`)
    type Fields: FieldSet;
    /// The extension's own table parts (`#[derive(DocTables)]`); [`crate::typed::NoTables`] if
    /// none. The hooks take only its identifiers (`TableId<R, Self::Tables>`).
    // surface: The extension's own table parts (`#[derive(DocTables)]`)
    type Tables: TableSet;
    /// Where the extension's fields are placed in the form of the target.
    // surface: Where the extension's fields are placed in the form of the target
    const ANCHOR: Anchor = Anchor::End;
    /// The fields of the target that the extension may put an error on (a module blocks a save or a
    /// posting of another module's object only on its own fields and on these):
    /// `&[TargetField::owner(VehicleData::F.reg_number)]`.
    // surface: The fields of the target the extension may put an error on
    const GUARDS: &'static [TargetField<Self::On>] = &[];
    /// The owner fields whose values the extension computes on read ([`Values`]; a save keeps the
    /// stored value: `ExtRow::keep_stored` of the core). The extension writes no owner field: an
    /// owner field value that depends on other fields is a derived field
    /// (`ModuleBuilder::derive_field`), and the code of a new card comes from a code generator
    /// (`ModuleBuilder::code_generator`).
    // surface: The owner fields whose values the extension computes on read
    const FILLS: &'static [TargetField<Self::On>] = &[];
    /// The registers of its module (accumulation and information) that [`Extension::contribute`]
    /// moves: they join the `related` of the target types (the permission of
    /// `engine.movement_register_granted`): `&[RegisterKey::of::<IncomeRecord>()]`.
    // surface: The registers of its module (accumulation and information) that
    // [`Extension::contribute`] moves
    const MOVES: &'static [RegisterKey] = &[];

    /// What the extension declares about its target while the application is built: its place in
    /// the menu, a choice condition, a related object ([`ExtDecl`]).
    // surface: What the extension declares about its target while the application is built
    fn declare(_d: &mut ExtDecl<'_, Self>) {}

    /// Fills the extension's own fields before the object is checked, after the owner's
    /// `before_save` / `fill`.
    // surface: Fills the extension's own fields before the object is checked
    fn fill(_r: &dyn PostingReads, _on: &Read<Self>, _ext: &mut ExtRow<'_, Self>) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// Checks the object in a phase ([`Phase`]). The reads are bounded: a check that scans the
    /// books goes in [`Extension::check_books`].
    // surface: Checks the object in a phase ([`Phase`])
    fn check(
        _r: &dyn crate::posting::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        _out: &mut Checks<Self>,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// Checks of the object that read the history of the books (the scans of [`PostingReads`]).
    /// They run only in [`Phase::Commit`], after [`Extension::check`], never for the form and never
    /// for a withdrawal: `availableActions` of every row of a journal shows whether unposting or a
    /// deletion mark is allowed, so that rule reads by the key.
    // surface: the checks of an extension that scan other documents run on posting
    // (`&dyn PostingReads`), while `check` of the form gets the bounded reads (`&dyn BoundedReads`)
    fn check_books(
        _r: &dyn PostingReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _phase: Phase,
        _out: &mut Checks<Self>,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// The states of the object's fields (`fieldStates`). Only where the form is shown
    /// (`catalog.get` of a card, every response of a document), never on list rows, so what it
    /// reads costs nothing in `catalog.list`.
    // surface: The states of the fields of the object (`fieldStates`)
    fn states(
        _r: &dyn crate::posting::BoundedReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _out: &mut States<Self>,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// The values the API shows for card fields instead of the stored ones, on every card the API
    /// returns, **including each row of `catalog.list`** (the tax status of an organization). Only
    /// a card has them ([`Values::value`] exists only for a target [`Of<K>`]). An extension that
    /// does not implement it costs nothing in a list: the engine skips an unimplemented hook after
    /// its first call ([`hooks`]).
    // surface: The values the API shows for the fields of a card instead of the stored ones
    fn values(
        _r: &dyn PostingReads,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _out: &mut Values<Self>,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// The movements of [`Extension::MOVES`] a document of the target adds to its posting.
    // surface: The movements of [`Extension::MOVES`] a document of the target adds to its posting
    fn contribute(
        _r: &PostingCtx<'_>,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _out: &mut Moves<Self>,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }

    /// What the module does after an event of the object, in the same transaction.
    // surface: What the module does after an event of the object, in the same transaction
    fn after(
        _tx: &mut WriteCtx<'_>,
        _on: &Read<Self>,
        _ext: &Draft<Self>,
        _e: Event,
    ) -> Result<()> {
        hooks::default_hook();
        Ok(())
    }
}

/// Where the fields of an extension are placed in the form of the target. Extensions with the same
/// anchor follow the order of `extend`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Anchor {
    /// After the last field.
    End,
    /// Right after the field (the owner's, or that of an extension registered earlier).
    After(&'static str),
    /// Right before the field.
    Before(&'static str),
}

/// The phase of [`Extension::check`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// The object is shown (`doc.get`, `doc.save`, `doc.post` …, `catalog.get`, `catalog.list`):
    /// everything the check adds is a warning of the response.
    Edit,
    /// The card is saved, the document is posted (stage 2): an error blocks (1001). The warnings
    /// of the response are those of [`Phase::Edit`], which the response runs itself.
    Commit,
    /// The document is unposted or marked for deletion (stage 1), the card is marked for
    /// deletion: an error blocks.
    Withdraw,
}

/// An event of [`Extension::after`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// A new card is created (`catalog_after_create` of the old API).
    Created,
    /// The document is posted (also reposted).
    Posted,
    /// The document is unposted.
    Unposted,
    /// The document is marked for deletion.
    Deleted,
}

/// The extension's own fields as a draft: every field may be blank, and a malformed one is blank.
pub type Draft<E> = <<E as Extension>::Fields as FieldSet>::Draft;

/// The target as the extension reads it: [`CardDraft<K>`] of a card, [`CapSource<C::View>`] of a
/// document.
pub type Read<E> = <<E as Extension>::On as Target>::Read;

/// The owner fields of the target: `K::Data` for a card, `C::View` for the documents of a
/// capability.
pub type OwnerFields<E> = <<E as Extension>::On as Target>::Fields;

/// A field in the form of the target `On` that an extension names in [`Extension::GUARDS`] or
/// [`Extension::FILLS`]. It is a field of the owner ([`TargetField::owner`]: `K::Data` for a card,
/// `C::View` for a capability), a field of another extension of the same target
/// ([`TargetField::extension`]: a module can name the fields of its extensions, but not those of
/// another module, because there is no Cargo edge), or the standard code of a card
/// ([`TargetField::CODE`]). A field of another structure does not compile.
#[repr(transparent)]
pub struct TargetField<On> {
    name: &'static str,
    _on: PhantomData<fn() -> On>,
}

impl<On: Target> TargetField<On> {
    /// A field of the owner of the target.
    pub const fn owner<T: ?Sized>(field: FieldId<T, On::Fields>) -> Self {
        TargetField {
            name: field.name(),
            _on: PhantomData,
        }
    }

    /// A field of the extension `X` of the same target (an extension of the module, registered
    /// earlier, whose field is in the same form).
    pub const fn extension<X: Extension<On = On>, T: ?Sized>(field: FieldId<T, X::Fields>) -> Self {
        TargetField {
            name: field.name(),
            _on: PhantomData,
        }
    }

    /// The JSON key of the field (`code` for the standard code of a card).
    pub const fn name(self) -> &'static str {
        self.name
    }
}

impl<K: TypedCatalog> TargetField<Of<K>> {
    /// The standard code of a card (`code`, not a field of `data`): only a card has it.
    pub const CODE: Self = TargetField {
        name: "code",
        _on: PhantomData,
    };
}

impl<On: Target, T: ?Sized> From<FieldId<T, On::Fields>> for TargetField<On> {
    fn from(field: FieldId<T, On::Fields>) -> Self {
        TargetField::owner(field)
    }
}

impl<On> Clone for TargetField<On> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<On> Copy for TargetField<On> {}
impl<On> PartialEq for TargetField<On> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}
impl<On> std::fmt::Debug for TargetField<On> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "TargetField({})", self.name)
    }
}

/// The JSON keys of a list of [`TargetField`] (the registry, the checks of `build`).
pub(crate) fn names<On>(fields: &[TargetField<On>]) -> Vec<&'static str> {
    fields.iter().map(|f| f.name).collect()
}

/// The target «the catalog `K` of the core»: `type On = Of<Vehicle>`. A marker of a type of another
/// module cannot be named (no Cargo edge). The marker of the module's own type is error D06 of
/// `build`: a module does not extend its own type, it declares it.
pub struct Of<K: TypedCatalog>(PhantomData<fn() -> K>);

mod sealed {
    pub trait Sealed {}
}

impl<K: TypedCatalog> sealed::Sealed for Of<K> {}
impl<C: CapKind> sealed::Sealed for ByCap<C> {}
impl sealed::Sealed for CatalogItem {}
impl sealed::Sealed for Document {}

/// A target of an extension: [`Of<K>`] or [`ByCap<C>`] (sealed).
pub trait Target: sealed::Sealed + 'static {
    /// How the extension reads the target.
    type Read;
    /// The owner fields of the target ([`OwnerFields`]): the names that [`TargetField::owner`]
    /// takes.
    type Fields: FieldSet;
    /// The target object the engine holds: a card or a document.
    #[doc(hidden)]
    type Subject: Subject;
    /// What the target is, for the registry and the checks of `build`.
    #[doc(hidden)]
    fn spec() -> TargetSpec;
    /// Reads the target for a hook.
    #[doc(hidden)]
    fn read(ctx: &ReadCtx<'_>, subject: &Self::Subject) -> Result<Self::Read>;
    /// What the target registers itself (`ByCap<C>` registers its marker with the view).
    #[doc(hidden)]
    fn declare(_app: &mut crate::app::AppBuilder) {}
    /// Registers the fields and the hooks of the extension `E` at the places of the old
    /// registration functions ([`runtime`]).
    #[doc(hidden)]
    fn lower<E: Extension<On = Self>>(
        app: &mut crate::app::AppBuilder,
        state: std::sync::Arc<hooks::HookState>,
        module: &str,
    );
}

/// What a target is: a catalog code with the module path of its marker, or a capability.
#[doc(hidden)]
#[derive(Debug, Clone)]
pub enum TargetSpec {
    Catalog {
        code: &'static str,
        /// `Kind::OWNER` of the marker: its first segment is the crate that declared it.
        owner: &'static str,
    },
    Capability {
        cap: Capability,
        /// The fields of the marker's view (the names `GUARDS` and `FILLS` may use).
        view: fn() -> Vec<crate::meta::FieldMeta>,
    },
}

impl<K: TypedCatalog> Target for Of<K> {
    type Read = CardDraft<K>;
    type Fields = K::Data;
    type Subject = CatalogItem;
    fn spec() -> TargetSpec {
        TargetSpec::Catalog {
            code: K::CODE,
            owner: <K as Kind>::OWNER,
        }
    }
    fn read(ctx: &ReadCtx<'_>, subject: &CatalogItem) -> Result<CardDraft<K>> {
        CardDraft::<K>::read_card(ctx, subject)
    }
    fn lower<E: Extension<On = Self>>(
        app: &mut crate::app::AppBuilder,
        state: std::sync::Arc<hooks::HookState>,
        module: &str,
    ) {
        // The fields an extension adds to a classified card (the card of an organization) declare
        // their classes too, because the closing fingerprint reads only the `closing_input` fields
        // of the card and of its extensions.
        const {
            assert!(
                !<K::Data as FieldSet>::CLASSIFIED || <E::Fields as FieldSet>::CLASSIFIED,
                "an extension of a classified card declares the class of every field it adds: `#[fields(classified)]` and `#[field(…, closing_input | posting_input | protected | technical)]`"
            )
        };
        if <K::Data as FieldSet>::CLASSIFIED {
            let mut classes = Vec::new();
            <E::Fields as FieldSet>::field_classes(&mut classes);
            app.card_field_classes(K::CODE, module, classes);
        }
        runtime::lower_card::<E>(app, K::CODE, state, module);
    }
}

impl<C: CapKind> Target for ByCap<C> {
    type Read = CapSource<C::View>;
    type Fields = C::View;
    type Subject = Document;
    fn spec() -> TargetSpec {
        TargetSpec::Capability {
            cap: C::capability(),
            view: <C::View as FieldSet>::field_metas,
        }
    }
    fn read(ctx: &ReadCtx<'_>, subject: &Document) -> Result<CapSource<C::View>> {
        <ByCap<C> as Basis>::read(ctx, subject)
    }
    fn declare(app: &mut crate::app::AppBuilder) {
        app.cap_view::<C>();
    }
    fn lower<E: Extension<On = Self>>(
        app: &mut crate::app::AppBuilder,
        state: std::sync::Arc<hooks::HookState>,
        module: &str,
    ) {
        runtime::lower_documents::<E>(app, C::capability(), state, module);
    }
}

/// The object a hook works on: a card (its fields under `data.`) or a document (its header).
#[doc(hidden)]
pub trait Subject: sealed::Sealed + 'static {
    /// The path prefix of the fields in errors (`data.` for a card).
    const PREFIX: &'static str;
    /// The fields.
    fn head(&self) -> &Row;
    /// The fields, for writing.
    fn head_mut(&mut self) -> &mut Row;
    /// The rows of a table part (`label` is its label in errors). A card keeps a table as a JSON
    /// array in its data. A value that is not a list, or a row that is not a set of fields, is
    /// `Error::Validation` with the texts and paths of the card save check
    /// (`ReadCtx::validate_catalog_item`), not a skipped row: a `fill` that writes the rows back
    /// would save the card without it.
    fn rows(&self, table: &str, label: &str) -> Result<Vec<Row>>;
    /// Replaces the rows of a table part.
    fn set_rows(&mut self, table: &str, rows: Vec<Row>);
    /// Removes a table part (a card: the key of its data, as `DataTables::unset_table` does).
    fn unset_rows(&mut self, table: &str);
    /// The fields of the stored card, or `Ok(None)` if it is not stored yet. `None` means a
    /// document, which has no computed owner fields (`ExtRow::keep_stored`).
    fn stored_head(&self, r: &dyn PostingReads) -> Option<Result<Option<Row>>>;
}

impl Subject for CatalogItem {
    const PREFIX: &'static str = "data.";
    fn head(&self) -> &Row {
        &self.data
    }
    fn head_mut(&mut self) -> &mut Row {
        &mut self.data
    }
    fn rows(&self, table: &str, label: &str) -> Result<Vec<Row>> {
        use serde_json::Value;
        let rows = match self.data.get(table) {
            // A table not yet in the data has no rows.
            None | Some(Value::Null) => return Ok(Vec::new()),
            Some(Value::Array(rows)) => rows,
            Some(Value::Bool(_) | Value::Number(_) | Value::String(_) | Value::Object(_)) => {
                return Err(crate::error::Error::field(
                    format!("{}{table}", Self::PREFIX),
                    format!("«{label}»: очікується список рядків"),
                ));
            }
        };
        let mut out = Vec::with_capacity(rows.len());
        let mut errors = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            match row {
                Value::Object(r) => out.push(r.clone()),
                Value::Null
                | Value::Bool(_)
                | Value::Number(_)
                | Value::String(_)
                | Value::Array(_) => errors.push(crate::error::FieldError::new(
                    format!("{}{table}[{i}]", Self::PREFIX),
                    format!("{label}, рядок {}: очікується набір полів", i + 1),
                )),
            }
        }
        crate::error::Error::check(errors)?;
        Ok(out)
    }
    fn set_rows(&mut self, table: &str, rows: Vec<Row>) {
        self.data.insert(
            table.to_string(),
            serde_json::Value::Array(rows.into_iter().map(serde_json::Value::Object).collect()),
        );
    }
    fn unset_rows(&mut self, table: &str) {
        // Removes it the same way as `DataTables::unset_table` does in the data of a card.
        self.data.remove(table);
    }
    fn stored_head(&self, r: &dyn PostingReads) -> Option<Result<Option<Row>>> {
        Some(
            r.catalog_item_opt(&self.id)
                .map(|stored| stored.map(|i| i.data)),
        )
    }
}

impl Subject for Document {
    const PREFIX: &'static str = "";
    fn head(&self) -> &Row {
        &self.header
    }
    fn head_mut(&mut self) -> &mut Row {
        &mut self.header
    }
    fn rows(&self, table: &str, _label: &str) -> Result<Vec<Row>> {
        // A table not yet in the document has no rows; the rows of a document are sets of fields by
        // their type.
        Ok(match self.tables.get(table) {
            Some(rows) => rows.clone(),
            None => Vec::new(),
        })
    }
    fn set_rows(&mut self, table: &str, rows: Vec<Row>) {
        self.tables.insert(table.to_string(), rows);
    }
    fn unset_rows(&mut self, table: &str) {
        // The other tables keep their order.
        self.tables.shift_remove(table);
    }
    fn stored_head(&self, _r: &dyn PostingReads) -> Option<Result<Option<Row>>> {
        None
    }
}

impl<'a> crate::app::ModuleBuilder<'a> {
    /// Registers the extension `E` of the module: its fields join the form of the target, its hooks
    /// run where the corresponding builder hooks run, and its registers join the `related` of the
    /// target types (first `MOVES`, then the `related` of [`Extension::declare`]). The same
    /// extension twice is D02. `build` reports D05 / D06 after checking the target, the anchors,
    /// that the fields of `GUARDS` and `FILLS` are in the form and that the registers of `MOVES`
    /// are registered (the compiler checks their structures).
    // surface: Registers the extension `E` of the module
    pub fn extend<E: Extension>(&mut self) -> &mut Self {
        register::<E>(self.app());
        self
    }
}

impl crate::app::App {
    /// The extensions of the application in registration order (the source of the generated table
    /// of the module guide: who extends which object).
    pub fn extensions(&self) -> &[ExtensionInfo] {
        match self.slot::<ExtensionBook>() {
            Some(b) => &b.list,
            None => &[],
        }
    }
}

/// Whether two strings are equal, at compile time (for `const` checks that a constant names the
/// field of an extension, `accounting::extensions::organization`).
#[doc(hidden)]
pub const fn same_str(a: &str, b: &str) -> bool {
    let (mut a, mut b) = (a.as_bytes(), b.as_bytes());
    loop {
        match (a.split_first(), b.split_first()) {
            (None, None) => return true,
            (Some((x, ra)), Some((y, rb))) => {
                if *x != *y {
                    return false;
                }
                a = ra;
                b = rb;
            }
            (Some(_), None) | (None, Some(_)) => return false,
        }
    }
}
