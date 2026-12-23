//! References that know what they point to: [`Ref<T>`] (a catalog item or a document of the type
//! `T`), [`CapRef<C>`] (a document of any type with the capability `C`), [`AnyDocRef`] (any
//! document) and [`Link<K, T>`] (a reference from a document field to another document, with the
//! link kind `K`). In the database and in JSON each reference is the same UUID; the type exists
//! only for the compiler.
//!
//! **Module boundaries**: a module writes `Ref<T>` only for a type its dependencies let it see: its
//! own or one of the core (`engine::accounting`). It reaches a document of another module by its
//! capability ([`ByCap`]) or as any document ([`AnyDoc`]).
//!
//! **A document field that refers to a document states the link kind**:
//! `Link<links::Pays, ByCap<InvoiceForPayment>>`, `Link<links::Returns, SalesInvoice>`,
//! `Vec<Link<links::Consolidates, AnyDoc>>`. [`Ref<T>`] is a field value only for a catalog marker
//! ([`CatalogKind`]), so `Ref<SalesInvoice>` in a structure does not compile. [`AnyDocRef`] and a
//! [`CapRef`] of a document capability remain field values in structures that are not part of a
//! document (report parameters, result rows, register records); `typed_document!` rejects them at
//! compile time in the header, tables and extensions of a document ([`FieldValue::BARE_DOC_REF`]).

use std::fmt;
use std::marker::PhantomData;

use kernel::Id;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

use crate::error::Result;
use crate::fields::value;
use crate::meta::capabilities::Capability;
use crate::meta::{FieldKind, FieldMeta};
use crate::platform::links::{LinkKind, LinkKindMarker, LinkSpec, LinkTo};

use super::aggregate::ByCap;
use super::set::FieldSet;
use super::value::FieldValue;

/// What a code of a [`Kind`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RefTarget {
    /// A catalog type (`counterparty`).
    Catalog,
    /// A document type (`cash.bank_payment`).
    Document,
}

/// A marker type of a catalog type or document type, carrying its code. Declared with
/// [`catalog_kind!`](crate::catalog_kind) / [`document_kind!`](crate::document_kind) next to the
/// type it names: `engine::kinds::Counterparty::CODE == "counterparty"`.
///
/// **Module boundaries**: the marker of a type is declared in the crate of the module that
/// registers the type (or of the core, `engine`). A module cannot name a marker of another module
/// (it does not depend on it). If it declares its own marker for a type of another module
/// (`document_kind!(pub SalesInvoice = "trade.sales_invoice")` in `mod-cash`), `App::build` fails
/// as soon as a field refers to it: «маркер типу `trade.sales_invoice` оголошено в крейті
/// `mod_cash`, а тип реєструє модуль `trade` (крейт `mod_trade`)». A marker of a type that no
/// module registers, and two markers of one code, are errors too.
pub trait Kind: 'static {
    /// The code of the type (`meta.catalogTypes[].code`, `meta.documentTypes[].code`).
    const CODE: &'static str;
    /// A catalog or a document.
    const TARGET: RefTarget;
    /// The module path where the marker is declared (`module_path!()` of the macro call); its first
    /// segment is the crate that owns the marker.
    const OWNER: &'static str;
}

/// A marker of a catalog type ([`catalog_kind!`](crate::catalog_kind)): [`Ref<T>`] of it is a
/// field value.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a catalog type: a field that refers to a document says the kind of the link",
    label = "a reference to a document: `Link<engine::links::<Kind>, {Self}>`",
    note = "the kinds of a link: Corrects, Returns, Pays, Consolidates, TaxDocument, Executes, Continues, Source, Mentions, BasedOn"
)]
pub trait CatalogKind: Kind {}

/// A marker of a document type ([`document_kind!`](crate::document_kind)): a target of a
/// [`Link`].
pub trait DocKind: Kind {}

/// A marker type of a document capability with its view: the pair «what the document is»
/// (`Cap::Supply(Side::Supplier)`) and «which fields of it the consumer reads» (a core structure,
/// `engine::cash::DealView`; [`NoFields`](super::NoFields) means only the document itself). The
/// core declares it with [`cap_kind!`](crate::cap_kind); one capability may have several markers,
/// one per view (`SupplySupplierDeal`, `SupplySupplierPaid`).
///
/// `App::build` checks that every document type with the capability has in its header every field
/// of the view, with the same kind and reference, except those in [`CapKind::OPTIONAL`]: a type
/// that lacks a field the consumer reads is a build error, not a blank read. The check covers the
/// markers the core registers (`AppBuilder::cap_view`) and those a consumer names
/// (`.based_on::<ByCap<C>>()` registers `C`).
pub trait CapKind: 'static {
    /// The fields a consumer reads of a document with the capability.
    type View: FieldSet;
    /// The JSON names of view fields that a type with the capability may lack (they read as blank);
    /// if present, they still have the kind of the view.
    const OPTIONAL: &'static [&'static str] = &[];
    /// What carries the capability: a document type (the default) or a catalog type
    /// (`CatalogTypeMeta::capability`; the view of a catalog marker is
    /// [`NoFields`](super::NoFields)).
    const TARGET: RefTarget = RefTarget::Document;
    /// The capability.
    fn capability() -> Capability;
}

/// A reference to an item of the catalog `T` or to a document of the type `T`.
///
/// ```
/// use engine::typed::{Ref, FieldValue};
/// engine::catalog_kind!(pub Counterparty = "counterparty");
/// let id = kernel::Id::new();
/// let r: Ref<Counterparty> = Ref::new(id);
/// assert_eq!(r.id(), id);
/// assert_eq!(Ref::<Counterparty>::field_meta("cp", "Контрагент").ref_type.as_deref(), Some("counterparty"));
/// ```
///
/// Zero cost: `#[repr(transparent)]`, so a `Ref<T>` is laid out as its [`Id`].
#[repr(transparent)]
pub struct Ref<T: ?Sized> {
    id: Id,
    _t: PhantomData<fn() -> T>,
}

impl<T: ?Sized> Ref<T> {
    /// The reference to the object with the id.
    pub fn new(id: Id) -> Self {
        Ref {
            id,
            _t: PhantomData,
        }
    }

    /// The id (the generic code of the core works with any object by its `Id`).
    pub fn id(&self) -> Id {
        self.id
    }
}

impl<T: ?Sized> Clone for Ref<T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: ?Sized> Copy for Ref<T> {}
impl<T: ?Sized> PartialEq for Ref<T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<T: ?Sized> Eq for Ref<T> {}
impl<T: ?Sized> std::hash::Hash for Ref<T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
impl<T: ?Sized> PartialOrd for Ref<T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
/// The order of the ids (the order of their text).
impl<T: ?Sized> Ord for Ref<T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl<T: ?Sized> fmt::Debug for Ref<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Ref({})", self.id)
    }
}
impl<T: ?Sized> fmt::Display for Ref<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.id, f)
    }
}
impl<T: ?Sized> From<Ref<T>> for Id {
    fn from(r: Ref<T>) -> Id {
        r.id
    }
}
impl<T: ?Sized> Serialize for Ref<T> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.id.serialize(s)
    }
}
impl<'de, T: ?Sized> Deserialize<'de> for Ref<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Id::deserialize(d).map(Ref::new)
    }
}

fn id_value(id: &Id) -> Value {
    Value::String(id.to_string())
}

/// `refType` is the code of the catalog `T`. A reference to a document is a [`Link`], which states
/// the link kind, so `Ref<T>` of a document marker is not a field value.
impl<T: CatalogKind> FieldValue for Ref<T> {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        let mut f = FieldMeta::reference(name, label, T::CODE);
        f.typed.marker::<T>();
        f
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::get_id(key, v)?.map(Ref::new))
    }
    fn write_value(&self) -> Value {
        id_value(&self.id)
    }
}

/// A reference to a document of any type with the capability `C` (a document of another module,
/// such as the invoice a payment pays, `Cap::InvoiceForPayment`). Its content is read through the
/// core views for the capability, not through the structure of the other module.
#[repr(transparent)]
pub struct CapRef<C: ?Sized> {
    id: Id,
    _c: PhantomData<fn() -> C>,
}

impl<C: ?Sized> CapRef<C> {
    pub fn new(id: Id) -> Self {
        CapRef {
            id,
            _c: PhantomData,
        }
    }
    pub fn id(&self) -> Id {
        self.id
    }
}
impl<C: ?Sized> Clone for CapRef<C> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<C: ?Sized> Copy for CapRef<C> {}
impl<C: ?Sized> PartialEq for CapRef<C> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<C: ?Sized> Eq for CapRef<C> {}
impl<C: ?Sized> std::hash::Hash for CapRef<C> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
impl<C: ?Sized> PartialOrd for CapRef<C> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<C: ?Sized> Ord for CapRef<C> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl<C: ?Sized> fmt::Debug for CapRef<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CapRef({})", self.id)
    }
}
impl<C: ?Sized> fmt::Display for CapRef<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.id, f)
    }
}
impl<C: ?Sized> Serialize for CapRef<C> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.id.serialize(s)
    }
}
impl<'de, C: ?Sized> Deserialize<'de> for CapRef<C> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Id::deserialize(d).map(CapRef::new)
    }
}
impl<C: ?Sized> From<CapRef<C>> for Id {
    fn from(r: CapRef<C>) -> Id {
        r.id
    }
}

/// The metadata is `FieldMeta::document_ref_with(name, label, C::capability())`
/// (`FieldMeta::catalog_ref_with` for a catalog marker), and `App::build` resolves the type. A
/// document capability is a bare reference to a document ([`FieldValue::BARE_DOC_REF`]): in a
/// document, such a field is a [`Link<K, ByCap<C>>`](Link).
impl<C: CapKind> FieldValue for CapRef<C> {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    const BARE_DOC_REF: bool = matches!(C::TARGET, RefTarget::Document);
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        match C::TARGET {
            RefTarget::Document => FieldMeta::document_ref_with(name, label, C::capability()),
            RefTarget::Catalog => FieldMeta::catalog_ref_with(name, label, C::capability()),
        }
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::get_id(key, v)?.map(CapRef::new))
    }
    fn write_value(&self) -> Value {
        id_value(&self.id)
    }
}

/// A reference to a document of any type, such as a base document or the recorder of a movement.
/// The type is checked when the document is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct AnyDocRef(pub Id);

impl AnyDocRef {
    pub fn id(&self) -> Id {
        self.0
    }
}

/// A reference to an item of a catalog of any type, for platform reads that take an item of unknown
/// kind next to an organization: the reference index (a keyed field, a party), the subconto of an
/// account, the item of a costing request. It is used there instead of a second bare `Id` beside
/// the organization. Made from the [`Ref<K>`] of its kind (`Ref<Vehicle>` → `AnyItemRef`) or, if
/// the kind is unknown, from a stored id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
#[repr(transparent)]
pub struct AnyItemRef(pub Id);

impl AnyItemRef {
    pub fn id(&self) -> Id {
        self.0
    }
}

impl<K: CatalogKind> From<Ref<K>> for AnyItemRef {
    fn from(r: Ref<K>) -> Self {
        AnyItemRef(r.id)
    }
}

impl fmt::Display for AnyItemRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// The metadata is `FieldMeta::document_ref(name, label, "document")`: a bare reference to a
/// document ([`FieldValue::BARE_DOC_REF`]), such as the recorder of a record or a report parameter.
/// In a document, such a field is a [`Link<K, AnyDoc>`](Link).
impl FieldValue for AnyDocRef {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    const BARE_DOC_REF: bool = true;
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::document_ref(name, label, "document")
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::get_id(key, v)?.map(AnyDocRef))
    }
    fn write_value(&self) -> Value {
        id_value(&self.0)
    }
}

/// The target of a [`Link`]: a document type of the module or of the core (its marker,
/// [`document_kind!`](crate::document_kind)), any document type with a capability ([`ByCap<C>`], a
/// document of another module) or any document ([`AnyDoc`]).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a target of a link to a document",
    label = "a document marker of the module, `ByCap<C>` of a capability or `AnyDoc`"
)]
pub trait LinkTarget: 'static {
    /// What the link refers to.
    fn to() -> LinkTo;
    /// The metadata of a field that refers to it (the kind of the link is set by [`Link`]).
    fn field_meta(name: &str, label: &str) -> FieldMeta;
}

/// The metadata of a field that refers to a document of the type `T` (`document_kind!`).
#[doc(hidden)]
pub fn doc_kind_meta<T: Kind>(name: &str, label: &str) -> FieldMeta {
    let mut f = FieldMeta::document_ref(name, label, T::CODE);
    f.typed.marker::<T>();
    f
}

/// Any document: the target of a [`Link`] to a document of any type (the first-event document of a
/// tax invoice, the source of an accrual).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AnyDoc;

impl LinkTarget for AnyDoc {
    fn to() -> LinkTo {
        LinkTo::Any
    }
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        FieldMeta::document_ref(name, label, "document")
    }
}

/// Every document type with the capability of `C`: `App::build` lists them in `refTypes` (if there
/// is only one, in `refType`). A link cannot target a catalog capability (an error of
/// `App::build`).
impl<C: CapKind> LinkTarget for ByCap<C> {
    fn to() -> LinkTo {
        LinkTo::Capability(C::capability())
    }
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        match C::TARGET {
            RefTarget::Document => FieldMeta::document_ref_with(name, label, C::capability()),
            RefTarget::Catalog => {
                let mut f = FieldMeta::catalog_ref_with(name, label, C::capability());
                f.typed.problem(format!(
                    "the field `{name}` is a link to the capability «{}» of a catalog: a link refers to a document",
                    C::capability()
                ));
                f
            }
        }
    }
}

/// A reference from a document field to another document, with the link kind `K`:
/// `Link<links::Pays, ByCap<InvoiceForPayment>>` is the invoice a payment pays. The kind is part of
/// the type, so a document reference without a kind does not compile. The core reads the links of
/// every field (`FieldValue::link`, the derives) into the link index and the tree of related
/// documents.
///
/// ```
/// use engine::links::Returns;
/// use engine::typed::{FieldValue, Link};
/// engine::document_kind!(pub Sale = "test_sale");
/// let id = kernel::Id::new();
/// let l: Link<Returns, Sale> = Link::new(id);
/// assert_eq!(l.id(), id);
/// let f = Link::<Returns, Sale>::field_meta("sale", "Реалізація");
/// assert_eq!(f.ref_type.as_deref(), Some("test_sale"));
/// assert_eq!(f.link, Some(engine::links::LinkKind::Returns));
/// ```
///
/// Zero cost: `#[repr(transparent)]`, laid out as its [`Id`] and serialized as the UUID.
#[repr(transparent)]
pub struct Link<K, T> {
    id: Id,
    _p: PhantomData<fn() -> (K, T)>,
}

impl<K, T> Link<K, T> {
    /// The link to the document with the id.
    pub fn new(id: Id) -> Self {
        Link {
            id,
            _p: PhantomData,
        }
    }

    /// The id of the document.
    pub fn id(&self) -> Id {
        self.id
    }
}

impl<K, T: DocKind> Link<K, T> {
    /// The typed reference to the document (`ctx.load(header.sale.r())`).
    pub fn r(&self) -> Ref<T> {
        Ref::new(self.id)
    }
}

impl<K, T: DocKind> From<Ref<T>> for Link<K, T> {
    fn from(r: Ref<T>) -> Self {
        Link::new(r.id())
    }
}
impl<K, C: CapKind> From<CapRef<C>> for Link<K, ByCap<C>> {
    fn from(r: CapRef<C>) -> Self {
        Link::new(r.id())
    }
}
impl<K> From<AnyDocRef> for Link<K, AnyDoc> {
    fn from(r: AnyDocRef) -> Self {
        Link::new(r.0)
    }
}
impl<K, T> From<Link<K, T>> for Id {
    fn from(l: Link<K, T>) -> Id {
        l.id
    }
}
impl<K, T> Clone for Link<K, T> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<K, T> Copy for Link<K, T> {}
impl<K, T> PartialEq for Link<K, T> {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}
impl<K, T> Eq for Link<K, T> {}
impl<K, T> std::hash::Hash for Link<K, T> {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.id.hash(state);
    }
}
impl<K, T> PartialOrd for Link<K, T> {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
impl<K, T> Ord for Link<K, T> {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.id.cmp(&other.id)
    }
}
impl<K, T> fmt::Debug for Link<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Link({})", self.id)
    }
}
impl<K, T> fmt::Display for Link<K, T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(&self.id, f)
    }
}
impl<K, T> Serialize for Link<K, T> {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        self.id.serialize(s)
    }
}
impl<'de, K, T> Deserialize<'de> for Link<K, T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        Id::deserialize(d).map(Link::new)
    }
}

/// The metadata is that of the target, with the kind in `link`; [`FieldValue::link`] gives the
/// declaration the core indexes.
impl<K: LinkKindMarker, T: LinkTarget> FieldValue for Link<K, T> {
    const KINDS: &'static [FieldKind] = &[FieldKind::Ref];
    fn field_meta(name: &str, label: &str) -> FieldMeta {
        let mut f = T::field_meta(name, label);
        f.link = Some(K::KIND);
        f
    }
    fn read_value(key: &str, v: Option<&Value>) -> Result<Option<Self>> {
        Ok(value::get_id(key, v)?.map(Link::new))
    }
    fn write_value(&self) -> Value {
        id_value(&self.id)
    }
    fn link() -> Option<LinkSpec> {
        Some(LinkSpec {
            kind: K::KIND,
            to: T::to(),
        })
    }
}

/// The link kind of a field of type `L` (`None` if it is not a link).
pub fn link_kind_of<L: FieldValue>() -> Option<LinkKind> {
    L::link().map(|s| s.kind)
}

/// Declares the marker type of a catalog type: `catalog_kind!(pub Counterparty = "counterparty");`.
#[macro_export]
macro_rules! catalog_kind {
    ($(#[$m:meta])* $vis:vis $name:ident = $code:expr) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis struct $name;
        impl $crate::typed::Kind for $name {
            const CODE: &'static str = $code;
            const TARGET: $crate::typed::RefTarget = $crate::typed::RefTarget::Catalog;
            const OWNER: &'static str = ::core::module_path!();
        }
        impl $crate::typed::CatalogKind for $name {}
    };
}

/// Declares the marker type of a document type: `document_kind!(pub BankPayment = "cash.bank_payment");`.
#[macro_export]
macro_rules! document_kind {
    ($(#[$m:meta])* $vis:vis $name:ident = $code:expr) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis struct $name;
        impl $crate::typed::Kind for $name {
            const CODE: &'static str = $code;
            const TARGET: $crate::typed::RefTarget = $crate::typed::RefTarget::Document;
            const OWNER: &'static str = ::core::module_path!();
        }
        impl $crate::typed::DocKind for $name {}
        impl $crate::typed::LinkTarget for $name {
            fn to() -> $crate::links::LinkTo {
                $crate::links::LinkTo::Type(<$name as $crate::typed::Kind>::CODE)
            }
            fn field_meta(name: &str, label: &str) -> $crate::meta::FieldMeta {
                $crate::typed::doc_kind_meta::<$name>(name, label)
            }
        }
    };
}

/// Declares the marker type of a capability with its view ([`CapKind`]):
///
/// ```ignore
/// cap_kind!(pub InvoiceForPayment = Cap::InvoiceForPayment);                 // the document only
/// cap_kind!(pub SupplySupplierDeal = Cap::Supply(Side::Supplier), view = DealView);
/// cap_kind!(pub SupplySupplierPaid = Cap::Supply(Side::Supplier), view = PaidDealView,
///           optional = [bank_account]);                                      // may be absent
/// ```
///
/// `optional` names view fields by their identifiers (`V::F.bank_account`), so a name the view
/// lacks does not compile. A capability of a catalog type
/// (`cap_kind!(pub NaturalLossNorm = Cap::NaturalLossNorms, catalog)`) reads the item only.
#[macro_export]
macro_rules! cap_kind {
    ($(#[$m:meta])* $vis:vis $name:ident = $cap:expr, view = $view:ty
        $(, optional = [$($opt:ident),* $(,)?])? $(,)?) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis struct $name;
        impl $crate::typed::CapKind for $name {
            type View = $view;
            const OPTIONAL: &'static [&'static str] =
                &[$($(<$view as $crate::typed::FieldSet>::F.$opt.name()),*)?];
            fn capability() -> $crate::meta::capabilities::Capability {
                ($cap).into()
            }
        }
    };
    ($(#[$m:meta])* $vis:vis $name:ident = $cap:expr, catalog $(,)?) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        $vis struct $name;
        impl $crate::typed::CapKind for $name {
            type View = $crate::typed::NoFields;
            const TARGET: $crate::typed::RefTarget = $crate::typed::RefTarget::Catalog;
            fn capability() -> $crate::meta::capabilities::Capability {
                ($cap).into()
            }
        }
    };
    ($(#[$m:meta])* $vis:vis $name:ident = $cap:expr) => {
        $crate::cap_kind!($(#[$m])* $vis $name = $cap, view = $crate::typed::NoFields);
    };
}
