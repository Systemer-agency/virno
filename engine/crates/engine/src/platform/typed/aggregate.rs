//! Aggregates: a document (its header, table parts and totals) and a catalog item are aggregates.
//! The save transaction bounds their consistency, and their invariants live **in one place on the
//! typed structure**, not scattered across use cases and hand-written `validate(&Row)`:
//!
//! * [`DocInvariants`] / [`CatalogInvariants`]: the invariants of a document type / catalog type on
//!   its structure ([`Doc`] / [`DocDraft`], [`Card`] / [`CardDraft`]), registered with
//!   [`AppBuilder::document_invariants`] / [`AppBuilder::catalog_invariants`]. The save pipeline
//!   calls them together with the generic metadata checks (livr, `requiredWhen`, choice conditions)
//!   and the type's own `validate`: every error of every field at once, 1001, with field paths;
//! * [`FromBasis`]: the «на підставі» factory, a typed function that fills a new document from its
//!   base ([`Basis`]: a document of the module read by its structure, or another module's document
//!   by its capability, [`ByCap`]), registered with `TypedDocDecl::based_on` for
//!   `doc.new {basedOn}` next to the type's `new_draft`.
//!
//! The typed storage through which aggregates are read and saved (`ctx.load(r)`,
//! `ctx.find::<K>(…)`, `tx.save(&doc)`) is [`super::store`].
//!
//! ```ignore
//! impl DocInvariants for TemplateOperation {
//!     // a draft: every field may be blank, so the checks are reported with the generic errors
//!     type Reading = DocDraft<TemplateOperation>;
//!     // `r` reads, it cannot write; `check_reads` — the name for now, later `check`
//!     fn check_reads(doc: &Self::Reading, r: &dyn PostingReads, errors: &mut Vec<FieldError>) -> Result<()> {
//!         let goods = OperationTables::F.goods;
//!         for (i, l) in doc.tables.goods.iter().enumerate() {
//!             if !l.qty.unwrap_or(Qty::ZERO).is_positive() {
//!                 errors.push(goods.row_error(i, GoodsLine::F.qty, "кількість має бути більшою за нуль"));
//!             }
//!         }
//!         Ok(())
//!     }
//! }
//!
//! impl FromBasis<TemplateOperation> for TemplateOperation {
//!     fn from_basis(basis: &DocDraft<TemplateOperation>, taken: &Taken, _r: &dyn InteractiveReads, doc: &mut Document) -> Result<Remainder<()>> {
//!         doc.header.write(OperationHeader::F.kind, Operation::Return);
//!         doc.header.write_opt(OperationHeader::F.counterparty, basis.header.counterparty);
//!         Ok(())
//!     }
//! }
//!
//! m.document(Operation)
//!     .typed::<TemplateOperation>()
//!     .invariants()
//!     .based_on::<TemplateOperation>();
//! ```

use indexmap::IndexMap;

use crate::app::{App, AppBuilder, TypedCatDecl, TypedDocDecl};
use crate::catalog::CatalogItem;
use crate::ctx::ReadCtx;
use crate::document::fill::{Remainder, Take, Taken};
use crate::document::{Document, DocumentType, Phase};
use crate::error::{Error, FieldError, Result};
use crate::fields::Fields;
use crate::meta::FieldMeta;
use crate::meta::capabilities::Capability;
use crate::platform::api::interactive::InteractiveReads;
use crate::posting::PostingReads;

use super::currency::Currencies;
use super::refs::{CapKind, Kind};
use super::set::{FieldId, FieldName, FieldSet, TableId};
use super::store::{Card, Doc, DocDraft, TypedCatalog, TypedDocument, doc_in, draft_in};

// ---- readings of an aggregate ----

/// How a document type's invariants read the document ([`DocInvariants::Reading`]):
///
/// * [`Doc<K>`]: strictly, every required field filled. A document that cannot be read this way is
///   rejected with the reading errors (the same fields the generic checks report, one message per
///   field), and the invariants do not run. This suits invariants of a whole aggregate, which see
///   the document as posting reads it;
/// * [`DocDraft<K>`]: as a draft, where every field may be blank and a malformed one is blank and a
///   problem ([`DocDraft::problems`]). The invariants always run, so their errors come with the
///   generic ones (a blank amount and a blank purpose at once). This is how the hand-written
///   `validate` reads (`read_draft(…)`); a check that rejects a malformed value starts with
///   [`DocDraft::strict_problems`].
pub trait DocReading<K: TypedDocument>: Sized {
    /// Reads the document being validated (with the currencies of its amounts in a currency).
    fn read_doc(r: &dyn PostingReads, doc: &Document) -> Result<Self>;
}

impl<K: TypedDocument> DocReading<K> for Doc<K> {
    fn read_doc(r: &dyn PostingReads, doc: &Document) -> Result<Self> {
        doc_in::<K>(doc.clone(), &Currencies::of(r))
    }
}

impl<K: TypedDocument> DocReading<K> for DocDraft<K> {
    fn read_doc(r: &dyn PostingReads, doc: &Document) -> Result<Self> {
        Ok(draft_in::<K>(doc.clone(), &Currencies::of(r)))
    }
}

impl<K: TypedDocument> DocDraft<K> {
    /// The problems of malformed fields as an error (1001), or nothing when every field is
    /// well-formed: `doc.strict_problems()?` does what `read_draft(…).strict()?` does in a
    /// hand-written check.
    pub fn strict_problems(&self) -> Result<()> {
        Error::check(self.problems.clone())
    }

    /// The problems of the listed fields as an error (1001), or nothing when they are well-formed.
    /// For a hand-written `validate` that reads these fields strictly (`read(…)?`: a malformed
    /// value is the error of its field and stops the type's own checks) and the others leniently (a
    /// malformed value reads as blank). `header`: header fields
    /// (`&[F.employee.erased(), F.contract.erased()]`); `rows`: fields of table part rows, in every
    /// row (`&[T::F.goods.column(L::F.qty)]`).
    pub fn strict_fields(&self, header: &[FieldName], rows: &[RowField]) -> Result<()> {
        strict_of(&self.problems, |path| {
            header.iter().any(|f| f.name() == path) || rows.iter().any(|r| r.matches(path))
        })
    }

    /// The problems of the rows of table part `table` as an error (1001), for rows read strictly
    /// (`table_draft(…).strict()?`).
    pub fn strict_table<T: ?Sized>(&self, table: TableId<T, impl Sized>) -> Result<()> {
        strict_of(&self.problems, |path| {
            path.strip_prefix(table.name())
                .is_some_and(|rest| rest.starts_with('['))
        })
    }

    /// Whether header field `field` is malformed (a draft problem): blank in the draft but not in
    /// the document.
    pub fn malformed<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> bool {
        self.problems.iter().any(|p| p.field == field.name())
    }

    /// Whether field `field` is malformed in row `index` (from 0) of table part `table`: a
    /// hand-written `validate` reports such a value with its own text.
    pub fn malformed_in_row<T: ?Sized, V: ?Sized>(
        &self,
        table: TableId<T, impl Sized>,
        index: usize,
        field: FieldId<V, impl Sized>,
    ) -> bool {
        let path = format!("{}[{index}].{}", table.name(), field.name());
        self.problems.iter().any(|p| p.field == path)
    }

    /// Reads a required header field strictly (`read_req`): returns its value, otherwise the strict
    /// reading error (the problem of a malformed value, or «Не заповнено поле «…»» for a blank
    /// one). The checks stop at it (`doc.required(&h.tax_invoice, F.tax_invoice)?`).
    pub fn required<T: Clone>(
        &self,
        value: &Option<T>,
        field: FieldId<T, impl Sized>,
    ) -> Result<T> {
        if let Some(v) = value {
            return Ok(v.clone());
        }
        let malformed: Vec<FieldError> = self
            .problems
            .iter()
            .filter(|p| p.field == field.name())
            .cloned()
            .collect();
        if malformed.is_empty() {
            return Err(Error::field(
                field.name(),
                format!("Не заповнено поле «{}»", field.label()),
            ));
        }
        Err(Error::Validation {
            messages: malformed,
        })
    }
}

/// A table part row field with its types erased (`T::F.goods.column(L::F.qty)`), so that one list
/// can hold row fields of different tables for [`DocDraft::strict_fields`].
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct RowField {
    table: &'static str,
    field: &'static str,
}

impl RowField {
    /// Whether `path` is this field of a row (`goods[3].qty`).
    fn matches(self, path: &str) -> bool {
        path.strip_prefix(self.table)
            .and_then(|rest| rest.strip_prefix('['))
            .and_then(|rest| rest.split_once("]."))
            .is_some_and(|(_, name)| name == self.field)
    }
}

/// The problems whose path `keep` accepts, as an error (1001).
fn strict_of(problems: &[FieldError], keep: impl Fn(&str) -> bool) -> Result<()> {
    Error::check(
        problems
            .iter()
            .filter(|p| keep(&p.field))
            .cloned()
            .collect(),
    )
}

/// A catalog item with its data read as a draft: every field may be blank, a malformed one is
/// blank and a problem.
#[derive(Debug, Clone)]
pub struct CardDraft<K: TypedCatalog> {
    pub item: CatalogItem,
    pub data: <K::Data as FieldSet>::Draft,
    /// The malformed fields of the data.
    pub problems: Vec<FieldError>,
}

impl<K: TypedCatalog> CardDraft<K> {
    /// The problems of the malformed fields as an error (1001) ([`DocDraft::strict_problems`]).
    pub fn strict_problems(&self) -> Result<()> {
        Error::check(self.problems.clone())
    }

    /// The problems of some fields of the data as an error (1001): the fields the hand-written
    /// `validate` read strictly ([`DocDraft::strict_fields`]).
    pub fn strict_fields(&self, fields: &[FieldName]) -> Result<()> {
        strict_of(&self.problems, |path| {
            fields.iter().any(|f| f.name() == path)
        })
    }
}

/// How the invariants of a catalog type read the item ([`CatalogInvariants::Reading`]): [`Card<K>`]
/// strictly, [`CardDraft<K>`] as a draft (the rules of [`DocReading`]).
pub trait CardReading<K: TypedCatalog>: Sized {
    /// Reads the item being validated.
    fn read_card(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Self>;
}

impl<K: TypedCatalog> CardReading<K> for Card<K> {
    fn read_card(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Self> {
        let data = K::Data::read_in(&item.data, &ctx.currencies())?;
        Ok(Card {
            item: item.clone(),
            data,
        })
    }
}

impl<K: TypedCatalog> CardReading<K> for CardDraft<K> {
    fn read_card(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<Self> {
        let drafted = K::Data::read_draft_in(&item.data, &ctx.currencies());
        Ok(CardDraft {
            item: item.clone(),
            data: drafted.value,
            problems: drafted.problems,
        })
    }
}

// ---- invariants ----

/// A document type's invariants on its structure (`impl DocInvariants for BankPayment`): what the
/// metadata cannot express, such as an amount greater than zero, a deadline no earlier than the act
/// date, a field the operation or the policy requires, or a check against a catalog. Registered
/// with [`AppBuilder::document_invariants`]. The pipeline runs them where it runs
/// [`DocumentType::check`] in `Phase::Commit`, that is, when the document is posted
/// (`doc.save {post}`, `doc.post`, saving a posted document, reposting), after the type's own check
/// and along with the generic checks: every error at once (1001); a field the generic checks
/// reported keeps their message.
///
/// Errors go to `errors` with field paths (`F.amount.error(…)`,
/// `T::F.goods.row_error(i, L::F.qty, …)`); an `Err` stops the save: a database error, or an
/// [`Error::Validation`] whose messages join the others.
///
/// **The invariants only read**: the core calls [`DocInvariants::check_reads`] with
/// `&dyn PostingReads`, which has no connection, and its only route to SQL, `own_tables()`, rejects
/// a statement that writes:
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// # use engine::typed::*;
/// engine::document_kind!(P = "p");
/// #[derive(DocFields, Debug, Clone, PartialEq)]
/// struct PHeader {
///     #[field(label = "Примітка")]
///     note: Option<String>,
/// }
/// #[derive(DocTables, Debug, Clone, PartialEq)]
/// struct PTables {}
/// engine::typed_document!(P => header = PHeader, tables = PTables);
/// impl DocInvariants for P {
///     type Reading = DocDraft<P>;
///     fn check_reads(_: &DocDraft<P>, r: &dyn PostingReads, _: &mut Vec<FieldError>) -> Result<()> {
///         r.conn().execute("INSERT INTO p_data (v) VALUES ('x')", [])?;
///         Ok(())
///     }
/// }
/// ```
///
/// **Until every module moves**, the old signature stays: [`DocInvariants::check`] with `&ReadCtx`,
/// which the default `check_reads` calls (the read context behind `r`). A type that uses it still
/// has the connection; the `doc-readctx-hooks` counter of `cargo xtask check-deps` lists such types
/// and only goes down. Then the old method goes away and `check_reads` is renamed `check`.
#[diagnostic::on_unimplemented(
    message = "the document type `{Self}` has no invariants",
    label = "`.invariants()` needs `impl DocInvariants for {Self}`",
    note = "the invariants of a typed document are an `impl DocInvariants for <marker>` in its `rules/` or `invariants/`"
)]
pub trait DocInvariants: TypedDocument + Sized {
    /// What the invariants read: [`Doc<Self>`] or [`DocDraft<Self>`] ([`DocReading`]).
    type Reading: DocReading<Self>;

    /// Checks the document; `r` reads catalogs, balances and the policy as of the document date,
    /// and cannot write. The core calls only this method. By default it calls the old
    /// [`DocInvariants::check`] (during the transition; afterwards this method is named `check`).
    fn check_reads(
        doc: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        Self::check(doc, crate::posting::read_ctx(r), errors)
    }

    /// The old signature, with the read context and its connection, for a type that has not moved
    /// to [`DocInvariants::check_reads`] yet (counted by `doc-readctx-hooks`; to be removed). The
    /// core calls it only through the default `check_reads`; by default it checks nothing.
    fn check(
        _doc: &Self::Reading,
        _ctx: &dyn crate::posting::BoundedReads,
        _errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        Ok(())
    }
}

/// A catalog type's invariants on the structure of its card
/// (`impl CatalogInvariants for TemplateItem`), registered with [`AppBuilder::catalog_invariants`].
/// They run on `catalog.save` with the generic card checks (on the card without the values those
/// reject), right after the type's own [`crate::catalog::CatalogType::check`] in `Phase::Commit`
/// (every card error at once, 1001, `data.<field>`).
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// # use engine::typed::*;
/// engine::catalog_kind!(P = "p");
/// #[derive(CatalogFields, Debug, Clone, PartialEq)]
/// struct PData {
///     #[field(label = "Примітка")]
///     note: Option<String>,
/// }
/// engine::typed_catalog!(P => PData);
/// impl CatalogInvariants for P {
///     type Reading = Card<P>;
///     fn check(_: &Card<P>, r: &dyn PostingReads, _: &mut Vec<FieldError>) -> Result<()> {
///         r.conn().execute("INSERT INTO yy_data (v) VALUES ('x')", [])?;
///         Ok(())
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "the catalog type `{Self}` has no invariants",
    label = "`.invariants()` needs `impl CatalogInvariants for {Self}`"
)]
pub trait CatalogInvariants: TypedCatalog + Sized {
    /// What the invariants read: [`Card<Self>`] or [`CardDraft<Self>`] ([`CardReading`]).
    type Reading: CardReading<Self>;

    /// Checks the item; `r` reads catalogs, parameters and the policy, and cannot write.
    fn check(
        item: &Self::Reading,
        r: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()>;
}

/// Runs the invariants of `K` on `doc`: every error at once. The pipeline calls it for a
/// registered type; a test (or a use case that checks without saving) calls it directly.
pub fn check_document<K: DocInvariants>(r: &dyn PostingReads, doc: &Document) -> Result<()> {
    let reading = K::Reading::read_doc(r, doc)?;
    let mut errors = Vec::new();
    collect(K::check_reads(&reading, r, &mut errors), &mut errors)?;
    Error::check(errors)
}

/// Runs the invariants of `K` on `item`: every error at once.
pub fn check_card<K: CatalogInvariants>(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<()> {
    let reading = K::Reading::read_card(ctx, item)?;
    let mut errors = Vec::new();
    collect(K::check(&reading, ctx, &mut errors), &mut errors)?;
    Error::check(errors)
}

/// Moves the messages of an [`Error::Validation`] into the list; any other error stops.
fn collect(res: Result<()>, errors: &mut Vec<FieldError>) -> Result<()> {
    match res {
        Ok(()) => Ok(()),
        Err(Error::Validation { messages }) => {
            errors.extend(messages);
            Ok(())
        }
        Err(e) => Err(e),
    }
}

/// Joins two results of rules: the messages of both (the first ones first); the first error that
/// is not a validation stops.
fn join(first: Result<()>, second: Result<()>) -> Result<()> {
    let mut errors = Vec::new();
    collect(first, &mut errors)?;
    collect(second, &mut errors)?;
    Error::check(errors)
}

impl<T: ?Sized, O> FieldId<T, O> {
    /// An error of this field: `F.amount.error("Сума має бути більшою за нуль")`.
    pub fn error(self, text: impl Into<String>) -> FieldError {
        FieldError::new(self.name(), text)
    }
}

impl<T: ?Sized, O> TableId<T, O> {
    /// An error of the field `field` of the row `index` (from 0) of this table part, with the
    /// path and the text of the generic checks: `goods[0].qty`, «Товари, рядок 1: …».
    pub fn row_error<V: ?Sized>(
        self,
        index: usize,
        field: FieldId<V, impl Sized>,
        text: impl AsRef<str>,
    ) -> FieldError {
        FieldError::new(
            format!("{}[{index}].{}", self.name(), field.name()),
            format!("{}, рядок {}: {}", self.label(), index + 1, text.as_ref()),
        )
    }

    /// [`TableId::row_error`] of a part of the field `field` of the row (a part of a cost address:
    /// `services[3].expense.account`, `….expense.analytics.item`).
    pub fn row_part_error<V: ?Sized>(
        self,
        index: usize,
        field: FieldId<V, impl Sized>,
        part: &str,
        text: impl AsRef<str>,
    ) -> FieldError {
        FieldError::new(
            format!("{}[{index}].{}.{part}", self.name(), field.name()),
            format!("{}, рядок {}: {}", self.label(), index + 1, text.as_ref()),
        )
    }

    /// Field `field` of every row of this table part, with its types erased ([`RowField`]).
    pub const fn column<V: ?Sized>(self, field: FieldId<V, impl Sized>) -> RowField {
        RowField {
            table: self.name(),
            field: field.name(),
        }
    }
}

// ---- «на підставі» ----

/// The base of a document entered «на підставі» ([`FromBasis`]): which documents qualify and how
/// they are read for filling.
///
/// * a document type of the module is its marker (`typed_document!` implements `Basis`): the base
///   is read as a draft, [`DocDraft`] (the «на підставі» reading);
/// * another module's document is [`ByCap<C>`]: any type with the capability of marker `C`, read
///   through the marker's view (`C::View`, a core structure: `engine::cash::DealView`), never
///   through its module's structure.
pub trait Basis: 'static {
    /// What [`FromBasis::from_basis`] gets.
    type Read;
    /// The base type's code, if the base is a single type: `AppBuilder::from_basis` adds it to the
    /// document's `based_on` (unless the metadata already list it).
    fn code() -> Option<&'static str>;
    /// Whether a `doc_type` document is such a base.
    fn matches(app: &App, doc_type: &str) -> bool;
    /// Reads the base.
    fn read(r: &dyn InteractiveReads, src: &Document) -> Result<Self::Read>;
    /// What `AppBuilder::from_basis` registers for the base besides the factory: for a [`ByCap`]
    /// base, its marker, so that its view is checked.
    #[doc(hidden)]
    fn declare(_app: &mut AppBuilder) {}
}

/// Another module's base: any document type with the capability of marker `C`, read through the
/// view `C::View`, a core structure whose fields every type with the capability has (`App::build`
/// checks this; [`NoFields`] means only the document itself). The marker, not the consumer, chooses
/// the view: a field outside it does not compile.
pub struct ByCap<C: CapKind>(std::marker::PhantomData<fn() -> C>);

/// Another module's document read through a core view ([`ByCap`]).
#[derive(Debug, Clone)]
pub struct CapSource<V: FieldSet> {
    /// The document (its number, date, organization, totals of the core).
    pub doc: Document,
    /// The view's fields, read as a draft. The type has every field (`App::build` checks this),
    /// except the marker's optional ones ([`CapKind::OPTIONAL`]), which read as blank.
    pub view: V::Draft,
    /// View fields with malformed values.
    pub problems: Vec<FieldError>,
}

impl<C: CapKind> Basis for ByCap<C> {
    type Read = CapSource<C::View>;
    fn code() -> Option<&'static str> {
        None
    }
    fn matches(app: &App, doc_type: &str) -> bool {
        app.document_has(doc_type, C::capability())
    }
    fn read(r: &dyn InteractiveReads, src: &Document) -> Result<CapSource<C::View>> {
        let drafted = <C::View as FieldSet>::read_draft_in(&src.header, &Currencies::of(r));
        Ok(CapSource {
            doc: src.clone(),
            view: drafted.value,
            problems: drafted.problems,
        })
    }
    fn declare(app: &mut AppBuilder) {
        app.cap_view::<C>();
    }
}

/// A marker of a capability with its view, registered for the check of `App::build`
/// (`platform::declare::cap_view`).
pub(crate) struct CapView {
    marker: std::any::TypeId,
    /// The capability of the marker.
    pub capability: Capability,
    /// The name of the view (`DealView`).
    pub view: &'static str,
    /// The fields of the view.
    pub fields: fn() -> Vec<FieldMeta>,
    /// View fields that a type may lack ([`CapKind::OPTIONAL`]).
    pub optional: &'static [&'static str],
}

/// Markers with a view that the application knows, in registration order.
#[derive(Default)]
pub(crate) struct CapViews(pub Vec<CapView>);

impl AppBuilder {
    /// Registers capability marker `C` with its view: `App::build` checks that every document type
    /// with the capability has the view's fields. The core registers its markers next to their
    /// declarations; a consumer's `from_basis::<T, ByCap<C>>()` registers `C` itself. Once per
    /// marker.
    pub(crate) fn cap_view<C: CapKind>(&mut self) -> &mut Self {
        let marker = std::any::TypeId::of::<C>();
        let views = self.slot_mut::<CapViews>();
        if !views.0.iter().any(|v| v.marker == marker) {
            // The last segment of the view's path (`DealView`); a name with no path is taken whole.
            let path = std::any::type_name::<C::View>();
            let view = match path.rsplit_once("::") {
                Some((_, name)) => name,
                None => path,
            };
            views.0.push(CapView {
                marker,
                capability: C::capability(),
                view,
                fields: <C::View as FieldSet>::field_metas,
                optional: C::OPTIONAL,
            });
        }
        self
    }
}

/// The «на підставі» factory: fills a new document from its base `B`
/// (`impl FromBasis<BankReceipt> for BankPayment`). Registered with `TypedDocDecl::based_on`.
/// `doc.new {basedOn}` calls it after the metadata defaults and the type's
/// [`DocumentType::new_draft`] (the default holder, the date) and before field links and
/// recalculation, so what it fills is linked and recalculated like entered values. The base's
/// availability (`based_on_check`), side (`base_side`) and date (`base_date`) remain metadata
/// declarations.
///
/// `doc` is the new draft, and filling writes the type's fields by their identifiers
/// (`doc.header.write(F.counterparty, r)`, `doc.set_table(T::F.goods, &rows)`): a draft has blank
/// fields, so it is filled field by field rather than built as a whole structure.
///
/// **The factory only reads, and only by key**: the core calls [`FromBasis::from_basis`] with
/// `&dyn InteractiveReads`, which has no connection and no scan:
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// # use engine::typed::*;
/// engine::document_kind!(P = "p");
/// #[derive(DocFields, Debug, Clone, PartialEq)]
/// struct PHeader {
///     #[field(label = "Примітка")]
///     note: Option<String>,
/// }
/// #[derive(DocTables, Debug, Clone, PartialEq)]
/// struct PTables {}
/// engine::typed_document!(P => header = PHeader, tables = PTables);
/// impl FromBasis<P> for P {
///     fn from_basis(
///         _: &DocDraft<P>,
///         taken: &engine::document::fill::Taken,
///         r: &dyn InteractiveReads,
///         _: &mut Document,
///     ) -> Result<engine::document::fill::Remainder<()>> {
///         r.conn().execute("INSERT INTO p_data (v) VALUES ('x')", [])?;
///         Ok(taken.whole())
///     }
/// }
/// ```
///
/// A scan of a period's documents does not compile either:
///
/// ```compile_fail,E0599
/// # use engine::prelude::*;
/// # use engine::typed::*;
/// engine::document_kind!(P = "p");
/// #[derive(DocFields, Debug, Clone, PartialEq)]
/// struct PHeader {
///     #[field(label = "Примітка")]
///     note: Option<String>,
/// }
/// #[derive(DocTables, Debug, Clone, PartialEq)]
/// struct PTables {}
/// engine::typed_document!(P => header = PHeader, tables = PTables);
/// impl FromBasis<P> for P {
///     fn from_basis(
///         _: &DocDraft<P>,
///         taken: &engine::document::fill::Taken,
///         r: &dyn InteractiveReads,
///         _: &mut Document,
///     ) -> Result<engine::document::fill::Remainder<()>> {
///         r.all_documents(&engine::document::DocFilter::default())?;
///         Ok(taken.whole())
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "the document type `{Self}` cannot be created «на підставі» `{B}`",
    label = "`.based_on::<{B}>()` needs `impl FromBasis<{B}> for {Self}`",
    note = "a base of another module is named by its capability, `ByCap<marker>`, never by its type"
)]
pub trait FromBasis<B: Basis>: TypedDocument {
    /// Fills `doc` with the **remainder** of the base: the base less what the posted documents
    /// referring to it took (`taken`, of any date, excluding the draft), which the core builds
    /// ([`Taken::of`]). Only [`Taken::rest`] produces the remainder; the type's «Заповнити»
    /// computes its remainder with the same function. A document that takes nothing from its base
    /// declares so with [`Taken::whole`]. `r` reads but cannot write, and its reads are bounded
    /// ([`InteractiveReads`]): the factory runs in `doc.new` and `doc.recalculate`, a form's
    /// interactive reads, so a scan of the documents or the books does not compile here. Anything
    /// that needs one is a «Заповнити» command of the form ([`DocumentType::fill_command`], a
    /// [`crate::usecase::SlowOnLargeData`] read).
    fn from_basis(
        basis: &B::Read,
        taken: &Taken,
        r: &dyn InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>>;
}

/// The result of [`fill_from_basis_field`], a form's «Заповнити за …» command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BasisFieldFill {
    /// The type has no header field naming a base ([`AppBuilder::basis_field`]).
    NoField,
    /// Field `field` is blank or names no document, so there is nothing to fill from.
    Blank { field: &'static str },
    /// Filled by the «на підставі» factory (nothing is filled if the field's document is not of the
    /// base type).
    Filled,
}

// ---- registration ----

type DocRuleFn = fn(&dyn PostingReads, &Document) -> Result<()>;
type CardRuleFn = fn(&ReadCtx<'_>, &CatalogItem) -> Result<()>;
type FillFn = fn(&dyn InteractiveReads, &Document, &mut Document) -> Result<Take>;

/// A registered factory «на підставі».
struct BasisFill {
    target: &'static str,
    basis: &'static str,
    code: Option<&'static str>,
    matches: fn(&App, &str) -> bool,
    fill: FillFn,
}

/// A registered header field that names the document's base ([`AppBuilder::basis_field`]).
struct BasisField {
    target: &'static str,
    basis: &'static str,
    field: &'static str,
    /// The table parts the base fills, each given by the column that tells whether a row is filled.
    rows: Vec<RowField>,
    matches: fn(&App, &str) -> bool,
    fill: FillFn,
}

/// The application's extension slot for aggregates.
#[derive(Default)]
pub(crate) struct Aggregates {
    docs: IndexMap<&'static str, DocRuleFn>,
    cards: IndexMap<&'static str, CardRuleFn>,
    bases: Vec<BasisFill>,
    fields: Vec<BasisField>,
    errors: Vec<String>,
    step: bool,
}

fn fill<T: FromBasis<B>, B: Basis>(
    r: &dyn InteractiveReads,
    src: &Document,
    doc: &mut Document,
) -> Result<Take> {
    let basis = B::read(r, src)?;
    // What the posted documents referring to the base took from it.
    let taken = Taken::of(r, super::AnyDocRef(src.id), &doc.id)?;
    Ok(T::from_basis(&basis, &taken, r, doc)?.take())
}

impl AppBuilder {
    fn aggregates(&mut self) -> &mut Aggregates {
        if !self.slot_mut::<Aggregates>().step {
            self.slot_mut::<Aggregates>().step = true;
            self.build_step(check_registrations);
        }
        self.slot_mut::<Aggregates>()
    }
}

impl<K: TypedDocument> TypedDocDecl<'_, K> {
    /// The invariants of the type ([`DocInvariants`]): the pipeline runs them with the type's
    /// `validate` on posting. Once per type.
    // surface: The invariants of the type ([`DocInvariants`])
    pub fn invariants(self) -> Self
    where
        K: DocInvariants,
    {
        let module = self.app.current_module.clone();
        let a = self.app.aggregates();
        if a.docs.insert(K::CODE, check_document::<K>).is_some() {
            a.errors.push(crate::platform::declare::d02_unique::twice(
                &module,
                "інваріанти типу документа",
                K::CODE,
                None,
            ));
        }
        self
    }

    /// Registers the type's «на підставі» factory from base `B` ([`FromBasis`]). A single-type base
    /// is added to the type's `based_on` if its metadata do not list it (the base's side and date
    /// are still declared there: `App::build` rejects a source without them). Registering a base
    /// twice for one type is an error.
    // surface: The type's «на підставі» factory from base `B` ([`FromBasis`])
    pub fn based_on<B: Basis>(self) -> Self
    where
        K: FromBasis<B>,
    {
        B::declare(self.app);
        let basis = std::any::type_name::<B>();
        let module = self.app.current_module.clone();
        let a = self.app.aggregates();
        if a.bases
            .iter()
            .any(|b| b.target == K::CODE && b.basis == basis)
        {
            a.errors.push(crate::platform::declare::d02_unique::twice(
                &module,
                &format!("«на підставі» з «{basis}» типу документа"),
                K::CODE,
                None,
            ));
            return self;
        }
        a.bases.push(BasisFill {
            target: K::CODE,
            basis,
            code: B::code(),
            matches: B::matches,
            fill: fill::<K, B>,
        });
        self
    }

    /// Declares the type's header field `field` that names its base `B` (a return names its sale, a
    /// customs declaration its receipt). A base the user chooses in the field fills the document
    /// while the table parts `rows` have no filled row (`K::F.goods.column(L::F.item)`: a row with
    /// this column blank is not filled), and the form's «Заповнити за …» command refills it
    /// ([`fill_from_basis_field`]). Both use the same «на підставі» factory ([`FromBasis`],
    /// registered with [`TypedDocDecl::based_on`]) that `doc.new {basedOn}` calls. One field per
    /// type. The field is a [`Link`](super::Link) to `B`, so the base it names appears in the tree
    /// of related documents with its kind.
    // surface: The header field `field` of the type that names its base `B` (a return names its
    // sale, a customs declaration its receipt)
    pub fn basis_field<B: Basis + Kind, L: crate::platform::links::LinkKindMarker>(
        self,
        field: FieldId<super::Link<L, B>, impl Sized>,
        rows: &[RowField],
    ) -> Self
    where
        K: FromBasis<B>,
    {
        let basis = std::any::type_name::<B>();
        let module = self.app.current_module.clone();
        let a = self.app.aggregates();
        if a.fields.iter().any(|f| f.target == K::CODE) {
            a.errors.push(crate::platform::declare::d02_unique::twice(
                &module,
                "поле підстави типу документа",
                K::CODE,
                None,
            ));
            return self;
        }
        a.fields.push(BasisField {
            target: K::CODE,
            basis,
            field: field.name(),
            rows: rows.to_vec(),
            matches: B::matches,
            fill: fill::<K, B>,
        });
        self
    }
}

impl<K: TypedCatalog> TypedCatDecl<'_, K> {
    /// Registers the type's invariants ([`CatalogInvariants`]): `catalog.save` runs them after the
    /// type's own `validate`. Once per type.
    // surface: The invariants of the type ([`CatalogInvariants`])
    pub fn invariants(self) -> Self
    where
        K: CatalogInvariants,
    {
        let module = self.app.current_module.clone();
        let a = self.app.aggregates();
        if a.cards.insert(K::CODE, check_card::<K>).is_some() {
            a.errors.push(crate::platform::declare::d02_unique::twice(
                &module,
                "інваріанти довідника",
                K::CODE,
                None,
            ));
        }
        self
    }
}

/// The `App::build` step that checks that the registered types exist, a single-type base is in its
/// document's `based_on`, and a field naming the base is a header field whose base has a registered
/// factory.
fn check_registrations(app: &mut AppBuilder, errors: &mut Vec<String>) {
    let Some(a) = app.slot_ref::<Aggregates>() else {
        return;
    };
    errors.extend(a.errors.iter().cloned());
    for f in &a.fields {
        if !a
            .bases
            .iter()
            .any(|b| b.target == f.target && b.basis == f.basis)
        {
            errors.push(format!(
                "the field `{}` of document `{}` names its base `{}` without the factory «на підставі» (`from_basis`)",
                f.field, f.target, f.basis
            ));
        }
        match app.documents.get(f.target) {
            None => errors.push(format!(
                "the base in a field of unknown document type `{}`",
                f.target
            )),
            Some(entry) => {
                if entry.meta.header_field(f.field).is_none() {
                    errors.push(format!(
                        "document `{}` has no field `{}` naming its base",
                        f.target, f.field
                    ));
                }
                for r in &f.rows {
                    let column = entry
                        .meta
                        .tables
                        .iter()
                        .find(|t| t.name == r.table)
                        .is_some_and(|t| t.fields.iter().any(|c| c.name == r.field));
                    if !column {
                        errors.push(format!(
                            "document `{}` has no column `{}[].{}` its base fills",
                            f.target, r.table, r.field
                        ));
                    }
                }
            }
        }
    }
    let docs: Vec<&'static str> = a.docs.keys().copied().collect();
    let cards: Vec<&'static str> = a.cards.keys().copied().collect();
    let bases: Vec<(&'static str, Option<&'static str>)> =
        a.bases.iter().map(|b| (b.target, b.code)).collect();
    for code in docs {
        if !app.documents.contains_key(code) {
            errors.push(format!("invariants of unknown document type `{code}`"));
        }
    }
    for code in cards {
        if !app.catalogs.contains_key(code) {
            errors.push(format!("invariants of unknown catalog type `{code}`"));
        }
    }
    for (target, code) in bases {
        match app.documents.get_mut(target) {
            None => errors.push(format!("«на підставі» of unknown document type `{target}`")),
            Some(entry) => {
                if let Some(code) = code
                    && !entry.meta.based_on.iter().any(|s| s == code)
                {
                    entry.meta.based_on.push(code.to_string());
                }
            }
        }
    }
}

/// A document type's own rules: [`DocumentType::check`] in [`Phase::Commit`], then the registered
/// invariants ([`DocInvariants`]), with the messages of both.
pub(crate) fn document_rules(
    r: &dyn PostingReads,
    ty: &dyn DocumentType,
    doc: &Document,
) -> Result<Vec<crate::error::FieldError>> {
    let (own, warnings) = match crate::document::hooks::check_blocking(r, ty, doc, Phase::Commit) {
        Ok(warnings) => (Ok(()), warnings),
        Err(e) => (Err(e), Vec::new()),
    };
    match r
        .app()
        .slot::<Aggregates>()
        .and_then(|a| a.docs.get(doc.doc_type.as_str()))
    {
        Some(rule) => join(own, rule(r, doc)),
        None => own,
    }
    .map(|()| warnings)
}

/// The registered invariants of a catalog item ([`CatalogInvariants`]); `Ok` without them.
pub(crate) fn card_rules(ctx: &ReadCtx<'_>, item: &CatalogItem) -> Result<()> {
    match ctx
        .app()
        .slot::<Aggregates>()
        .and_then(|a| a.cards.get(item.catalog_type.as_str()))
    {
        Some(rule) => rule(ctx, item),
        None => Ok(()),
    }
}

/// Fills a new draft from its base with its type's registered factory ([`FromBasis`]): the first
/// registration whose base matches the type of `src`. With no match it does nothing (`None`).
/// Returns what the factory took from the base: its remainder or the whole base.
pub(crate) fn fill_from_basis(
    r: &dyn InteractiveReads,
    doc: &mut Document,
    src: &Document,
) -> Result<Option<Take>> {
    let app = r.app();
    let Some(a) = app.slot::<Aggregates>() else {
        return Ok(None);
    };
    match a
        .bases
        .iter()
        .find(|b| b.target == doc.doc_type && (b.matches)(app, &src.doc_type))
    {
        Some(b) => (b.fill)(r, src, doc).map(Some),
        None => Ok(None),
    }
}

/// The registered base-naming field of document type `doc_type`.
fn basis_field_of<'a>(app: &'a App, doc_type: &str) -> Option<&'a BasisField> {
    app.slot::<Aggregates>()
        .and_then(|a| a.fields.iter().find(|f| f.target == doc_type))
}

/// The document named by field `f` of `doc`; `None` while the field is blank, malformed or names no
/// document.
fn base_in_field(
    r: &dyn InteractiveReads,
    doc: &Document,
    f: &BasisField,
) -> Result<Option<Document>> {
    match doc.header.get_id(f.field)? {
        Some(id) => r.document_opt(&id),
        None => Ok(None),
    }
}

/// Fills `doc` from the document `base` in its field with the «на підставі» factory; does nothing
/// for a document that is not of the base type.
fn fill_from_field(
    r: &dyn InteractiveReads,
    f: &BasisField,
    base: &Document,
    doc: &mut Document,
) -> Result<()> {
    if !(f.matches)(r.app(), &base.doc_type) {
        return Ok(());
    }
    (f.fill)(r, base, doc).map(|_| ())
}

/// The `doc.recalculate {changed}` hook, run before the type's `fields_changed`: a base the user
/// chose in the base-naming field ([`AppBuilder::basis_field`]) fills a document whose table parts
/// have no filled row yet, so nothing the user entered is replaced.
pub(crate) fn fill_on_change(
    r: &dyn InteractiveReads,
    doc: &mut Document,
    changed: &[String],
) -> Result<()> {
    let app = r.app();
    let Some(f) = basis_field_of(app, &doc.doc_type) else {
        return Ok(());
    };
    let empty = f
        .rows
        .iter()
        .all(|r| doc.rows(r.table).iter().all(|row| row.is_blank(r.field)));
    if !changed.iter().any(|c| c == f.field) || !empty {
        return Ok(());
    }
    match base_in_field(r, doc, f)? {
        Some(base) => fill_from_field(r, f, &base, doc),
        None => Ok(()),
    }
}

/// A form's «Заповнити за …» command (Alt+F): fills `doc` from the base its field names
/// ([`AppBuilder::basis_field`]) with the «на підставі» factory, regardless of what its rows
/// contain: the factory replaces them. The command's use case recalculates the document and, if the
/// field is blank, names it as the field to fill.
pub fn fill_from_basis_field(
    r: &dyn InteractiveReads,
    doc: &mut Document,
) -> Result<BasisFieldFill> {
    let app = r.app();
    let Some(f) = basis_field_of(app, &doc.doc_type) else {
        return Ok(BasisFieldFill::NoField);
    };
    match base_in_field(r, doc, f)? {
        Some(base) => {
            fill_from_field(r, f, &base, doc)?;
            Ok(BasisFieldFill::Filled)
        }
        None => Ok(BasisFieldFill::Blank { field: f.field }),
    }
}
