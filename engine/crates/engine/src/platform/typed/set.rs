//! Field sets ([`FieldSet`]), table parts ([`TableSet`]), operations ([`Operation`]), enums of
//! codes ([`FieldEnum`]), the identifiers of fields and tables ([`FieldId`], [`TableId`]) and the
//! reading of a draft ([`Drafted`]).

use std::fmt;
use std::marker::PhantomData;

use crate::error::{Error, FieldError, Result};
use crate::fields::Row;
use crate::meta::{FieldMeta, TableMeta, TotalMeta};

use super::currency::Currencies;
use super::value::FieldValue;
use kernel::{Amount, CurAmount};

/// The name of a structure field, typed by its value and by the structure that declares it:
/// `BankPaymentHeader::F.amount` is a `FieldId<Amount, BankPaymentHeader>` naming `"amount"` with
/// the label «Сума». A typo in a field name is a compile error, the typed row accessors
/// ([`TypedRow`]) read and write a value of the field's type, and the error for a missing required
/// field names it by its label («Не заповнено поле «Сума»»).
///
/// **The owner `O`** is the `#[derive(DocFields)]` / `CatalogFields` / `ReportParams` / `DocTotals`
/// structure that declares the field (a flattened structure keeps its own). Identifiers of
/// operations, registers and report rows, and manually built fields, have [`AnyOwner`]. An API that
/// takes only the fields of one structure says so in its type (`engine::extension::Checks::error`
/// takes `FieldId<T, E::Fields>`, so a field of another structure does not compile); every other
/// API is generic over `O`. [`FieldId::any`] drops the owner (for a list of fields from several
/// structures).
///
/// **The compiler does not check which row a field is read from:**
/// `doc.header.read(BankReceiptOp::F.fee)` also compiles on a «Списання з банківського рахунку» and
/// reads `None`. Read a document of the module by its structure
/// (`BankPaymentHeader::read(&doc.header)?` and a `match` on the operation). [`TypedRow`] is for
/// one field of a structure the code already knows (a recalculation step that sets one field, a
/// core field read for every type).
pub struct FieldId<T: ?Sized, O = AnyOwner> {
    name: &'static str,
    label: fn() -> &'static str,
    _t: PhantomData<fn() -> T>,
    _o: PhantomData<fn() -> O>,
}

/// An untracked owner of a [`FieldId`] or a [`TableId`]: an identifier built manually, one of an
/// operation, a register or a report row, or one whose owner [`FieldId::any`] dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AnyOwner;

impl<T: ?Sized> FieldId<T, AnyOwner> {
    /// A manually created field with no owner ([`AnyOwner`]). Only the derives give a field its
    /// structure: an owner chosen by the caller could make a field of a core card look like its
    /// «own» to `engine::extension::ExtRow::write`.
    pub const fn new(name: &'static str, label: fn() -> &'static str) -> Self {
        FieldId::of_derive(name, label)
    }
}

impl<T: ?Sized, O> FieldId<T, O> {
    /// Creates a field of the structure `O`, for the derives only (`#[derive(CatalogFields)]` and
    /// the others): the xtask `module-api` forbids it in module source.
    #[doc(hidden)]
    pub const fn of_derive(name: &'static str, label: fn() -> &'static str) -> Self {
        FieldId {
            name,
            label,
            _t: PhantomData,
            _o: PhantomData,
        }
    }

    /// The JSON key.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The label of the field (used in its error messages).
    pub fn label(self) -> &'static str {
        (self.label)()
    }

    /// The name of the field without its type ([`FieldName`]), for a list of fields of different
    /// types: `&[F.employee.erased(), F.contract.erased()]`.
    pub const fn erased(self) -> FieldName {
        FieldName(self.name)
    }

    /// The name of the field without its type, with its owner ([`FieldKey`]): a list of fields
    /// of different types of one structure that an API checks by the structure.
    pub const fn key(self) -> FieldKey<O> {
        FieldKey::new(self.name)
    }

    /// The same field without its owner ([`AnyOwner`]), for a list or a variable that holds the
    /// fields of several structures.
    pub const fn any(self) -> FieldId<T, AnyOwner> {
        FieldId::of_derive(self.name, self.label)
    }

    /// The same field, with the same owner, read as a value of another type `U`: the stored JSON
    /// stays as it is, and `U` represents the same value.
    pub const fn as_value<U: ?Sized>(self) -> FieldId<U, O> {
        FieldId::of_derive(self.name, self.label)
    }
}

/// A field name without its type, for a list of fields of different types passed to a builder that
/// takes names (`computed_from`, `control_negative`). It is created only from a [`FieldId`], so
/// every name in such a list is still a structure field.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[repr(transparent)]
pub struct FieldName(&'static str);

impl FieldName {
    /// The JSON key.
    pub const fn name(self) -> &'static str {
        self.0
    }
}

impl<T: ?Sized, O> From<FieldId<T, O>> for FieldName {
    fn from(id: FieldId<T, O>) -> Self {
        id.erased()
    }
}

impl AsRef<str> for FieldName {
    fn as_ref(&self) -> &str {
        self.0
    }
}

impl fmt::Display for FieldName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.0)
    }
}

/// The name of a field of the structure `O`, without its type: from [`FieldId::key`], or from
/// [`FieldKey::find`] for a name that a check computed (a path of a message). An API that takes
/// fields of one structure with different types accepts it (`engine::extension::Checks::error`).
#[repr(transparent)]
pub struct FieldKey<O> {
    name: &'static str,
    _o: PhantomData<fn() -> O>,
}

impl<O> FieldKey<O> {
    const fn new(name: &'static str) -> Self {
        FieldKey {
            name,
            _o: PhantomData,
        }
    }

    /// The JSON key.
    pub const fn name(self) -> &'static str {
        self.name
    }
}

impl<O: FieldSet> FieldKey<O> {
    /// The field of `O` with the JSON key `name`, or `None` if `O` has no such field. Turns a path
    /// that a check computed into a field of the structure.
    pub fn find(name: &str) -> Option<Self> {
        O::key_list()
            .into_iter()
            .find(|k| *k == name)
            .map(FieldKey::new)
    }
}

impl<T: ?Sized, O> From<FieldId<T, O>> for FieldKey<O> {
    fn from(id: FieldId<T, O>) -> Self {
        id.key()
    }
}

impl<O> Clone for FieldKey<O> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<O> Copy for FieldKey<O> {}
impl<O> PartialEq for FieldKey<O> {
    fn eq(&self, other: &Self) -> bool {
        self.name == other.name
    }
}
impl<O> Eq for FieldKey<O> {}
impl<O> fmt::Debug for FieldKey<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FieldKey({})", self.name)
    }
}
impl<O> fmt::Display for FieldKey<O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

impl<T: ?Sized, O> Clone for FieldId<T, O> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: ?Sized, O> Copy for FieldId<T, O> {}
impl<T: ?Sized, O> fmt::Debug for FieldId<T, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FieldId({})", self.name)
    }
}
impl<T: ?Sized, O> fmt::Display for FieldId<T, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}
/// A field identifier works wherever the metadata builders take a field name
/// (`Condition::field_in`, `ChoiceParam::field`, `fill_from`, …).
impl<T: ?Sized, O> AsRef<str> for FieldId<T, O> {
    fn as_ref(&self) -> &str {
        self.name
    }
}
impl<T: ?Sized, O> PartialEq<str> for FieldId<T, O> {
    fn eq(&self, other: &str) -> bool {
        self.name == other
    }
}
impl<T: ?Sized, O> PartialEq<&str> for FieldId<T, O> {
    fn eq(&self, other: &&str) -> bool {
        self.name == *other
    }
}

/// The name of a table part, typed by the structure of its rows `T` and by the table parts
/// structure `O` that declares it (`#[derive(DocTables)]`; [`AnyOwner`] for a table part of a
/// register or one built manually): `doc.table(SalesInvoiceTables::F.goods)`.
pub struct TableId<T: ?Sized, O = AnyOwner> {
    name: &'static str,
    label: fn() -> &'static str,
    _t: PhantomData<fn() -> T>,
    _o: PhantomData<fn() -> O>,
}

impl<T: ?Sized> TableId<T, AnyOwner> {
    /// The table part `name` (labelled `label`) with rows of `T`, of no owner ([`AnyOwner`]):
    /// only the derives give a table part its structure (see [`FieldId::new`]).
    pub const fn new(name: &'static str, label: fn() -> &'static str) -> Self {
        TableId::of_derive(name, label)
    }
}

impl<T: ?Sized, O> TableId<T, O> {
    /// Creates a table part of the structure `O`, for the derives only (see
    /// [`FieldId::of_derive`]).
    #[doc(hidden)]
    pub const fn of_derive(name: &'static str, label: fn() -> &'static str) -> Self {
        TableId {
            name,
            label,
            _t: PhantomData,
            _o: PhantomData,
        }
    }

    /// The name of the table part.
    pub const fn name(self) -> &'static str {
        self.name
    }

    /// The label of the table part («Товари»: «Товари, рядок 2: …» in the errors of a row).
    pub fn label(self) -> &'static str {
        (self.label)()
    }

    /// The same table part without its owner ([`AnyOwner`]).
    pub const fn any(self) -> TableId<T, AnyOwner> {
        TableId::of_derive(self.name, self.label)
    }
}
impl<T: ?Sized, O> Clone for TableId<T, O> {
    fn clone(&self) -> Self {
        *self
    }
}
impl<T: ?Sized, O> Copy for TableId<T, O> {}
impl<T: ?Sized, O> fmt::Debug for TableId<T, O> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "TableId({})", self.name)
    }
}
impl<T: ?Sized, O> AsRef<str> for TableId<T, O> {
    fn as_ref(&self) -> &str {
        self.name
    }
}

/// The result of reading a draft: the value, in which every blank **or malformed** field is `None`,
/// and the problems of the malformed ones. Reading a draft skips a malformed value, so the form,
/// `fieldStates`, the recalculation and «на підставі» use [`Drafted::value`]. The rule «тіло
/// відповідає структурі» and a check that must reject a malformed value use [`Drafted::problems`]
/// or [`Drafted::strict`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Drafted<D> {
    /// The draft: a malformed field is blank.
    pub value: D,
    /// The malformed fields, with the error texts of [`FieldSet::read`], bound to their keys.
    pub problems: Vec<FieldError>,
}

impl<D> Drafted<D> {
    /// The draft, or all problems together (1001): rejects a malformed value, as a getter
    /// `Fields::get_*()?` does.
    pub fn strict(self) -> Result<D> {
        Error::check(self.problems)?;
        Ok(self.value)
    }

    /// The draft without its problems.
    pub fn into_value(self) -> D {
        self.value
    }

    /// Whether every field is well-formed.
    pub fn is_clean(&self) -> bool {
        self.problems.is_empty()
    }
}

/// A structure of fields: a document header, a table row, the data of a catalog card, the
/// parameters of a report, the fields another module adds. Derived: `#[derive(DocFields)]`,
/// `CatalogFields`, `ReportParams`, `DocTotals`.
///
/// * [`FieldSet::field_metas`]: the metadata of the fields, in the order of the structure;
/// * [`FieldSet::read`]: the structure for a posted document, a calculation or a print; a blank
///   required field is the error «Не заповнено поле «…»» on its key, and all errors are reported
///   together (1001);
/// * [`FieldSet::read_draft`]: the same fields, each of which may be blank; a malformed one is
///   blank with a problem ([`Drafted`]). For the form, `fieldStates`, `doc.recalculate`, «на
///   підставі»;
/// * [`FieldSet::write`]: changes only the keys of the structure and keeps the JSON of unchanged
///   values. A value equal to the stored one leaves the stored JSON as it is (a number stays a
///   number, an old name of an `alias` stays); `None`, or a `default` value equal to the default,
///   leaves a blank or missing key as it is and removes a filled one; a changed value is written
///   under its key and its old names are removed. The other keys of the row (fields of other
///   modules or of old documents) stay.
///
/// Reading ignores unknown keys.
pub trait FieldSet: Sized {
    /// The identifiers of the fields (`T::F`).
    type Ids: Copy + 'static;
    /// The structure of a draft.
    type Draft: Default + Clone + fmt::Debug;
    /// The identifiers of the fields.
    const F: Self::Ids;

    /// The metadata of the fields.
    fn field_metas() -> Vec<FieldMeta>;

    /// Appends the JSON keys of the structure (including those of the variants of an operation).
    fn keys(out: &mut Vec<&'static str>);

    /// Reads the structure, appending the errors of the fields; `None` means there was an error.
    fn read_from(row: &Row, errors: &mut Vec<FieldError>) -> Option<Self>;

    /// Reads the draft, appending the errors of malformed values.
    fn read_draft_from(row: &Row, errors: &mut Vec<FieldError>) -> Self::Draft;

    /// Writes the keys of the structure into the row.
    fn write(&self, row: &mut Row);

    /// Set when every field declares its class (`#[fields(classified)]`), as on the card of an
    /// organization and the fields its extensions add ([`FieldSet::field_classes`]).
    const CLASSIFIED: bool = false;

    /// The number of the fields that refer to a document without a kind of link
    /// ([`FieldValue::BARE_DOC_REF`](super::FieldValue::BARE_DOC_REF)): `typed_document!` and the
    /// extensions require 0 at compile time.
    const BARE_DOC_REFS: usize = 0;

    /// Appends the links to documents the fields declare ([`Link<K, T>`](super::Link)), those
    /// the form does not show (`no_meta`) too, with the fields of an operation and of a
    /// `flatten` block.
    fn links(out: &mut Vec<crate::platform::links::LinkDecl>) {
        let _ = out;
    }

    /// The JSON keys of the fields with their classes, in the order of the structure (a
    /// structure with `#[fields(classified)]`; none otherwise).
    fn field_classes(out: &mut Vec<(&'static str, crate::typed::DataClass)>) {
        let _ = out;
    }

    /// [`FieldSet::read_from`] with the currencies of the amounts in a currency
    /// (`#[field(currency_of = …)]`, [`Currencies`]); a structure without such amounts reads as
    /// with [`FieldSet::read_from`].
    fn read_from_in(
        row: &Row,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Option<Self> {
        let _ = currencies;
        Self::read_from(row, errors)
    }

    /// [`FieldSet::read_draft_from`] with the currencies of the amounts in a currency.
    fn read_draft_from_in(
        row: &Row,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Self::Draft {
        let _ = currencies;
        Self::read_draft_from(row, errors)
    }

    /// Reads the structure, reporting all field errors together. An amount with a filled currency
    /// field needs the database: see [`FieldSet::read_in`].
    fn read(row: &Row) -> Result<Self> {
        let mut errors = Vec::new();
        let v = Self::read_from(row, &mut errors);
        super::__private::finish(v, errors)
    }

    /// Reads the structure with the currencies of its amounts in a currency:
    /// `H::read_in(&doc.header, &Currencies::of(ctx))?` (for a row or the totals, use
    /// `Currencies::of(ctx).with_header(&doc.header)`).
    fn read_in(row: &Row, currencies: &Currencies<'_>) -> Result<Self> {
        let mut errors = Vec::new();
        let v = Self::read_from_in(row, currencies, &mut errors);
        super::__private::finish(v, errors)
    }

    /// Reads the draft: every field may be blank; a malformed one is blank with a problem.
    fn read_draft(row: &Row) -> Drafted<Self::Draft> {
        let mut problems = Vec::new();
        let value = Self::read_draft_from(row, &mut problems);
        Drafted { value, problems }
    }

    /// Reads the draft with the currencies of its amounts in a currency (a currency that cannot
    /// be read is a problem of the amount).
    fn read_draft_in(row: &Row, currencies: &Currencies<'_>) -> Drafted<Self::Draft> {
        let mut problems = Vec::new();
        let value = Self::read_draft_from_in(row, currencies, &mut problems);
        Drafted { value, problems }
    }

    /// The JSON keys of the structure.
    fn key_list() -> Vec<&'static str> {
        let mut out = Vec::new();
        Self::keys(&mut out);
        out
    }
}

/// The totals of a document (`Document.totals`): `#[derive(DocTotals)]`. A field with a label is a
/// total shown under the form (`meta.documentTypes[].totals`); a `#[field(no_meta)]` total is kept
/// but not shown.
pub trait Totals: FieldSet {
    /// The labels of the shown totals, in the order of the structure.
    fn total_metas() -> Vec<TotalMeta>;
}

/// The `data` of a catalog card: `#[derive(CatalogFields)]`.
pub trait CatalogData: FieldSet {}

/// The parameters of a report or a processing: `#[derive(ReportParams)]`.
pub trait ReportParams: FieldSet {
    /// The parameters of a call (`null` means none): `report.run {params}`.
    fn from_params(params: &serde_json::Value) -> Result<Self> {
        let row = crate::fields::as_object(params.clone())?;
        Self::read(&row)
    }
}

/// A code enum (`#[derive(FieldEnum)]`, and `<Op>Kind` of `#[derive(DocOperation)]`), the value of
/// an enumeration field: the document stores its code, and it has a label. A `match` on it has no
/// `_ =>`.
pub trait FieldEnum: Copy + Eq + fmt::Debug + 'static {
    /// Every value.
    const ALL: &'static [Self];
    /// The code stored in the document.
    fn code(self) -> &'static str;
    /// The label shown to the accountant.
    fn label(self) -> &'static str;
    /// The explanation of the value (`EnumValue::hint`).
    fn hint(self) -> Option<&'static str> {
        None
    }
    /// The value with the given code.
    fn parse(code: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|k| k.code() == code)
    }
    /// The offered values: a `(code, label)` pair for every value.
    fn options() -> Vec<(&'static str, &'static str)> {
        Self::ALL.iter().map(|k| (k.code(), k.label())).collect()
    }
}

/// A document operation: an enum whose variants hold only the fields of that operation
/// (`#[derive(DocOperation)]`). A structure declares it as `#[field(op)] operation: MyOp`. The
/// fields of the variants become flat fields of the form with `visibleWhen` (the operations whose
/// variant has the field) and `requiredWhen` (those where it is not an `Option`).
pub trait Operation: Sized {
    /// The operations without their fields, a field value in its own right: `F.operation` of the
    /// structure reads it.
    type Kind: FieldEnum + FieldValue;
    /// A draft operation: the fields of the variant may be blank.
    type Draft: Clone + fmt::Debug + PartialEq;
    /// The identifiers of the fields of the variants.
    type Ids: Copy + 'static;
    /// The identifiers of the fields of the variants.
    const F: Self::Ids;

    /// The operation.
    fn kind(&self) -> Self::Kind;
    /// The operation of a draft.
    fn draft_kind(draft: &Self::Draft) -> Self::Kind;
    /// The options of the operation field: `(code, label)` of every operation.
    fn options() -> Vec<(&'static str, &'static str)>;
    /// The metadata of the variant fields, for the operation field `field`.
    fn variant_metas(field: &str) -> Vec<FieldMeta>;
    /// Appends the keys of the variant fields.
    fn variant_keys(out: &mut Vec<&'static str>);
    /// The codes of the operations whose variant has the field `name`, for the conditions of choice
    /// parameters: `.when(Condition::field_in(F.operation, &MyOp::codes_having("contract")))`.
    fn codes_having(name: &str) -> Vec<&'static str>;

    /// [`FieldSet::BARE_DOC_REFS`] for the variant fields.
    const BARE_DOC_REFS: usize = 0;

    /// Appends the document links of the variant fields ([`FieldSet::links`]).
    fn variant_links(out: &mut Vec<crate::platform::links::LinkDecl>) {
        let _ = out;
    }
    /// Reads the operation from the field `field` and the fields of its variant.
    fn read_op(row: &Row, field: &str, label: &str, errors: &mut Vec<FieldError>) -> Option<Self>;
    /// Reads the operation of a draft: `None` if blank or unknown; an unknown code is also a
    /// problem.
    fn read_op_draft(
        row: &Row,
        field: &str,
        label: &str,
        errors: &mut Vec<FieldError>,
    ) -> Option<Self::Draft>;
    /// Writes the code and the fields of the variant (the fields of other variants stay).
    fn write_op(&self, row: &mut Row, field: &str);

    /// [`Operation::read_op`] with the currencies of the amounts in a currency in the variants.
    fn read_op_in(
        row: &Row,
        field: &str,
        label: &str,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Option<Self> {
        let _ = currencies;
        Self::read_op(row, field, label, errors)
    }

    /// [`Operation::read_op_draft`] with the currencies of the amounts in a currency.
    fn read_op_draft_in(
        row: &Row,
        field: &str,
        label: &str,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Option<Self::Draft> {
        let _ = currencies;
        Self::read_op_draft(row, field, label, errors)
    }
}

/// Typed access to one field of a row by its identifier: `doc.header.read(F.amount)?`,
/// `doc.header.write(F.vat_amount, vat)`, `doc.header.write_cur(F.amount, cur)` (an amount in a
/// currency), `doc.header.unset(F.rate)`. The rules are those of [`FieldValue`] (the lenient
/// reading of `Fields`), and an error names the field by the label of its identifier. To read a
/// whole document, use its structure ([`FieldSet::read`]); see [`FieldId`].
pub trait TypedRow {
    /// The value of the field, `None` if blank.
    fn read<T: FieldValue>(&self, field: FieldId<T, impl Sized>) -> Result<Option<T>>;
    /// The value of a required field; a blank one is the error «Не заповнено поле «…»» with the
    /// label of the field.
    fn read_req<T: FieldValue>(&self, field: FieldId<T, impl Sized>) -> Result<T>;
    /// The value of the field, or the default of the type if blank (`""`, `false`, a zero), for a
    /// print or a check that treats a blank field as empty. A damaged value gives the same error as
    /// [`TypedRow::read`], not the default.
    fn read_or_default<T: FieldValue + Default>(&self, field: FieldId<T, impl Sized>) -> Result<T>;
    /// The code of the value of an enum field, empty if blank. The code is one of the enum's list:
    /// an unknown one is the error of [`TypedRow::read`].
    fn read_code<K: FieldEnum + FieldValue>(&self, field: FieldId<K, impl Sized>)
    -> Result<String>;
    /// The text of the field as given, not as its type reads it (a wizard draft names a reference
    /// by its code; a check reads an enum code before parsing it). A blank field gives `""`; an
    /// object or a list is the error of [`crate::fields::value::text`], naming the field by the
    /// label of its identifier.
    fn text_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<String>;
    /// [`TypedRow::text_at`], but `None` if blank.
    fn opt_text_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<Option<String>>;
    /// [`TypedRow::opt_flag_at`], but `false` if blank (the flag is not set).
    fn flag_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<bool>;
    /// The flag of the field as [`crate::fields::value::boolean`] reads it, `None` if blank; an
    /// error names the field by the label of its identifier.
    fn opt_flag_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<Option<bool>>;
    /// Sets the field (a value equal to the stored one keeps the stored JSON).
    fn write<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T);
    /// Sets the field, or removes a filled one for `None`.
    fn write_opt<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: Option<T>);
    /// Sets the field, writing even a blank value (`false` of a `bool`, a zero) to a missing key:
    /// the JSON of a manual `Fields::put(…)`. A value the stored JSON already reads as is not
    /// rewritten ([`TypedRow::write`] leaves a missing key missing for a blank value).
    fn write_explicit<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T);
    /// Sets an amount in a currency (`#[field(currency_of = …)]`). Like writing the whole
    /// structure, it writes only the number. The currency is another field, which this does not
    /// check, because writing one field has no currencies; an amount equal to the stored one keeps
    /// the stored JSON.
    fn write_cur(&mut self, field: FieldId<CurAmount, impl Sized>, value: CurAmount);
    /// Sets an amount in a currency, or removes a filled one for `None`.
    fn write_cur_opt(&mut self, field: FieldId<CurAmount, impl Sized>, value: Option<CurAmount>);
    /// The number of an amount in a currency (`#[field(currency_of = …)]`) without its currency, to
    /// check a draft before the currency is known (the sign, the presence; the wizard of
    /// `org.create` later finds the currency of a row by its code or card).
    fn read_number(&self, field: FieldId<CurAmount, impl Sized>) -> Result<Option<Amount>>;
    /// Removes the field (the other keys keep their order).
    fn unset<T: ?Sized>(&mut self, field: FieldId<T, impl Sized>);
    /// Whether the field is blank (missing, `null`, spaces).
    fn blank_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> bool;
    /// The stored JSON of the field (`None` if there is no key), for any type: used to quote a
    /// malformed value in a message, or to tell a `null` from a blank text.
    fn stored_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Option<&serde_json::Value>;
}

impl TypedRow for Row {
    fn read<T: FieldValue>(&self, field: FieldId<T, impl Sized>) -> Result<Option<T>> {
        T::read_labeled(field.name(), field.label(), self.get(field.name()))
    }
    fn read_req<T: FieldValue>(&self, field: FieldId<T, impl Sized>) -> Result<T> {
        TypedRow::read(self, field)?.ok_or_else(|| {
            Error::field(
                field.name(),
                format!("Не заповнено поле «{}»", field.label()),
            )
        })
    }
    fn read_or_default<T: FieldValue + Default>(&self, field: FieldId<T, impl Sized>) -> Result<T> {
        // saturate: this reader treats a blank field as empty; a malformed value is an error
        // (`read`)
        Ok(TypedRow::read(self, field)?.unwrap_or_default())
    }
    fn read_code<K: FieldEnum + FieldValue>(
        &self,
        field: FieldId<K, impl Sized>,
    ) -> Result<String> {
        Ok(match TypedRow::read(self, field)? {
            Some(k) => k.code().to_string(),
            None => String::new(),
        })
    }
    fn text_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<String> {
        // saturate: this reader treats a blank text as the empty text (opt_text_at reports the
        // absence)
        Ok(self.opt_text_at(field)?.unwrap_or_default())
    }
    fn opt_text_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<Option<String>> {
        crate::fields::value::text(field.name(), field.label(), self.get(field.name()))
    }
    fn flag_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<bool> {
        // saturate: this reader treats a blank flag as not set (opt_flag_at reports the absence)
        Ok(self.opt_flag_at(field)?.unwrap_or(false))
    }
    fn opt_flag_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Result<Option<bool>> {
        crate::fields::value::boolean(field.name(), field.label(), self.get(field.name()))
    }
    fn write<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T) {
        super::__private::write_req(self, field.name(), &value);
    }
    fn write_opt<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: Option<T>) {
        super::__private::write_opt(self, field.name(), &value);
    }
    fn write_explicit<T: FieldValue>(&mut self, field: FieldId<T, impl Sized>, value: T) {
        super::__private::write_explicit(self, field.name(), &value);
    }
    fn write_cur(&mut self, field: FieldId<CurAmount, impl Sized>, value: CurAmount) {
        super::__private::write_cur_req(self, field.name(), &value);
    }
    fn write_cur_opt(&mut self, field: FieldId<CurAmount, impl Sized>, value: Option<CurAmount>) {
        super::__private::write_cur_opt(self, field.name(), &value);
    }
    fn read_number(&self, field: FieldId<CurAmount, impl Sized>) -> Result<Option<Amount>> {
        <<CurAmount as super::InCurrency>::Number as FieldValue>::read_labeled(
            field.name(),
            field.label(),
            self.get(field.name()),
        )
    }
    fn unset<T: ?Sized>(&mut self, field: FieldId<T, impl Sized>) {
        self.shift_remove(field.name());
    }
    fn blank_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> bool {
        crate::fields::value::is_blank(self.get(field.name()))
    }
    fn stored_at<T: ?Sized>(&self, field: FieldId<T, impl Sized>) -> Option<&serde_json::Value> {
        self.get(field.name())
    }
}

/// The table parts of a document (`#[derive(DocTables)]`), each a `Vec` of rows of a [`FieldSet`].
/// Reading reports all errors of all rows together, with the error paths and texts of the save
/// (`goods[0].qty`, «Товари, рядок 1: не заповнено поле «Кількість»»). Writing writes each row over
/// the stored row with the same index (the keys of other modules stay), appends new rows and drops
/// the rest.
pub trait TableSet: Sized {
    /// The identifiers of the tables (`T::F`).
    type Ids: Copy + 'static;
    /// The tables of a draft.
    type Draft: Default + Clone + fmt::Debug;
    /// The identifiers of the tables.
    const F: Self::Ids;

    /// The metadata of the tables, in the order of the structure.
    fn table_metas() -> Vec<TableMeta>;
    /// Appends the names of the tables.
    fn names(out: &mut Vec<&'static str>);

    /// [`FieldSet::BARE_DOC_REFS`] for the rows of all tables.
    const BARE_DOC_REFS: usize = 0;

    /// Appends the document links of the rows of all tables ([`FieldSet::links`]), with the table
    /// name.
    fn links(out: &mut Vec<crate::platform::links::LinkDecl>) {
        let _ = out;
    }
    /// Reads the tables, appending the errors; `None` means there was an error.
    fn read_from(tables: &Tables, errors: &mut Vec<FieldError>) -> Option<Self>;
    /// Reads the tables of a draft, appending the problems of malformed values.
    fn read_draft_from(tables: &Tables, errors: &mut Vec<FieldError>) -> Self::Draft;
    /// Writes the tables.
    fn write(&self, tables: &mut Tables);

    /// [`TableSet::read_from`] with the currencies of the amounts in a currency in the rows (pass
    /// their header with [`Currencies::with_header`]).
    fn read_from_in(
        tables: &Tables,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Option<Self> {
        let _ = currencies;
        Self::read_from(tables, errors)
    }

    /// [`TableSet::read_draft_from`] with the currencies of the amounts in a currency.
    fn read_draft_from_in(
        tables: &Tables,
        currencies: &Currencies<'_>,
        errors: &mut Vec<FieldError>,
    ) -> Self::Draft {
        let _ = currencies;
        Self::read_draft_from(tables, errors)
    }

    /// Reads the tables with the currencies of the amounts of their rows.
    fn read_in(tables: &Tables, currencies: &Currencies<'_>) -> Result<Self> {
        let mut errors = Vec::new();
        let v = Self::read_from_in(tables, currencies, &mut errors);
        super::__private::finish(v, errors)
    }

    /// Reads the tables of a draft with the currencies of the amounts of their rows.
    fn read_draft_in(tables: &Tables, currencies: &Currencies<'_>) -> Drafted<Self::Draft> {
        let mut problems = Vec::new();
        let value = Self::read_draft_from_in(tables, currencies, &mut problems);
        Drafted { value, problems }
    }

    /// Reads the tables, reporting all errors together.
    fn read(tables: &Tables) -> Result<Self> {
        let mut errors = Vec::new();
        let v = Self::read_from(tables, &mut errors);
        super::__private::finish(v, errors)
    }

    /// Reads the tables of a draft.
    fn read_draft(tables: &Tables) -> Drafted<Self::Draft> {
        let mut problems = Vec::new();
        let value = Self::read_draft_from(tables, &mut problems);
        Drafted { value, problems }
    }
}

/// The table parts of a stored document.
pub type Tables = indexmap::IndexMap<String, Vec<Row>>;

/// A document without table parts.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NoTables;

impl TableSet for NoTables {
    type Ids = ();
    type Draft = NoTables;
    const F: () = ();
    fn table_metas() -> Vec<TableMeta> {
        Vec::new()
    }
    fn names(_out: &mut Vec<&'static str>) {}
    fn read_from(_tables: &Tables, _errors: &mut Vec<FieldError>) -> Option<Self> {
        Some(NoTables)
    }
    fn read_draft_from(_tables: &Tables, _errors: &mut Vec<FieldError>) -> Self::Draft {
        NoTables
    }
    fn write(&self, _tables: &mut Tables) {}
}

/// The structure with no fields (a document without totals).
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct NoFields;

impl FieldSet for NoFields {
    type Ids = ();
    type Draft = NoFields;
    const F: () = ();
    // No field without a class: an extension without fields adds none to a classified card.
    const CLASSIFIED: bool = true;
    fn field_metas() -> Vec<FieldMeta> {
        Vec::new()
    }
    fn keys(_out: &mut Vec<&'static str>) {}
    fn read_from(_row: &Row, _errors: &mut Vec<FieldError>) -> Option<Self> {
        Some(NoFields)
    }
    fn read_draft_from(_row: &Row, _errors: &mut Vec<FieldError>) -> Self::Draft {
        NoFields
    }
    fn write(&self, _row: &mut Row) {}
}

impl Totals for NoFields {
    fn total_metas() -> Vec<TotalMeta> {
        Vec::new()
    }
}
