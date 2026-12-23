//! The typed domain model: a Rust structure is the only source of the fields of a document, a
//! catalog card, a register record or a report. The derives of `engine-macros`, re-exported here,
//! generate the metadata, the typed reading and writing, and the field identifiers.
//!
//! ```
//! use engine::typed::*;
//! use kernel::Amount;
//!
//! use engine::kinds::Counterparty;
//!
//! #[derive(DocFields, Debug, Clone, PartialEq)]
//! pub struct Header {
//!     #[field(label = "Контрагент")]
//!     pub counterparty: Ref<Counterparty>,
//!     #[field(label = "Сума", hint = "У гривнях")]
//!     pub amount: Amount,
//!     #[field(label = "Коментар")]
//!     pub note: Option<String>,
//! }
//!
//! let metas = Header::field_metas();
//! assert_eq!(metas[0].ref_type.as_deref(), Some("counterparty"));
//! assert!(metas[1].required);
//! assert_eq!(Header::F.amount.name(), "amount");
//!
//! let row = serde_json::json!({"amount": "10,5"}).as_object().unwrap().clone();
//! let err = Header::read(&row).unwrap_err();
//! assert_eq!(err.to_string(), "Не заповнено поле «Контрагент»");
//! let draft = Header::read_draft(&row).value;
//! assert_eq!(draft.amount, Some("10.50".parse::<Amount>().unwrap()));
//! ```
//!
//! * values: [`FieldValue`] (`Amount`, `Qty`, `Price`, `Rate`, `Decimal`, `i64`, `NaiveDate`,
//!   `Period`, `bool`, `String`, the references, the composites, a code enum
//!   `#[derive(FieldEnum)]`, [`Account`], [`SubcontoValue`], [`Code<K>`], `Vec<T>` for multiple
//!   values);
//! * references: [`Ref<T>`], [`CapRef<C>`], [`AnyDocRef`]; the marker types [`Kind`], [`CapKind`]
//!   ([`catalog_kind!`](crate::catalog_kind), [`document_kind!`](crate::document_kind),
//!   [`cap_kind!`](crate::cap_kind));
//! * structures: [`FieldSet`] (`DocFields`, `CatalogFields`, `ReportParams`, `DocTotals`); table
//!   parts: [`TableSet`] (`DocTables`); operations: [`Operation`] (`DocOperation`); code enums:
//!   [`FieldEnum`]; identifiers: [`FieldId`], [`TableId`]; reading a draft: [`Drafted`]; typed
//!   access to one field of a row: [`TypedRow`];
//! * registers: [`RegisterRecord`], [`InfoRecordValue`] (`RegisterRecord`); report rows:
//!   [`ReportRowValues`] (`ReportRow`);
//! * the composite field: [`Composite`] ([`composite`]);
//! * typed storage: `ctx.load(r)`, `ctx.find::<K>(&filter)`, `tx.save(&x)` (a new aggregate comes
//!   from `Doc::new` or `Card::new`), `doc.table(…)`, `doc.ext::<E>()`, `item.data::<D>()`
//!   ([`store`]), and the table parts of a card's data, `item.table(…)` ([`DataTables`]);
//! * aggregates: the invariants of a document or catalog type on its structure ([`DocInvariants`],
//!   [`CatalogInvariants`]) and the «на підставі» factory ([`FromBasis`], [`Basis`], [`ByCap`]),
//!   registered with `app.document_invariants::<K>()`, `app.catalog_invariants::<K>()`,
//!   `m.document(X).typed::<T>().based_on::<B>()` ([`aggregate`]);
//! * a `doc.save` / `catalog.save` body written field by field, in the key order and JSON forms of
//!   the demo database snapshots: [`Body`];
//! * the rule «тіло відповідає структурі»: [`bodies`]; what `App::build` checks of the generated
//!   metadata (module boundaries, declarations, repeated keys): `checks`.

pub mod aggregate;
pub mod bodies;
mod body;
pub(crate) mod checks;
pub mod composite;
mod currency;
mod data_tables;
mod kernel_values;
mod key;
mod line_ref;
pub mod origin;
mod record;
mod refs;
mod set;
pub mod store;
mod value;

#[doc(hidden)]
#[path = "private.rs"]
pub mod __private;

pub use crate::document::fill::{Remainder, Taken};
pub use crate::platform::ledger::columns::{
    BookColumn, BookColumns, DataClass, Logical, book_sql_name,
};
pub use aggregate::{
    Basis, BasisFieldFill, ByCap, CapSource, CardDraft, CardReading, CatalogInvariants,
    DocInvariants, DocReading, FromBasis, RowField, check_card, check_document,
    fill_from_basis_field,
};
pub use body::{Body, Decimals, NumForm};
pub use composite::{Composite, composite_meta, read_composite, write_composite};
pub use currency::{Currencies, CurrencyField, CurrencyOf, CurrencySource, InCurrency};
pub use data_tables::DataTables;
pub use engine_macros::{
    BookColumns, CatalogFields, DocFields, DocOperation, DocTables, DocTotals, FieldEnum,
    RegisterRecord, ReportParams, ReportRow, ReportTotals,
};
pub use kernel::XmlCode;
/// The bound of `#[field(xml_tag = "…")]`: the type of a field that goes into a tag of the XML of
/// the ДПС.
pub use key::{Key, KeyCond, KeyFilter};
pub use line_ref::{LineRef, LineSpace};
pub use origin::TypedOrigin;
pub use record::{
    ColumnValue, DimValue, InfoParts, InfoRecordValue, OrderedDim, RegisterRecord, ReportRowValues,
    ReportTotalsValues, ResourceValue,
};
pub use refs::{
    AnyDoc, AnyDocRef, AnyItemRef, CapKind, CapRef, CatalogKind, DocKind, Kind, Link, LinkTarget,
    Ref, RefTarget, doc_kind_meta, link_kind_of,
};
pub use set::{
    AnyOwner, CatalogData, Drafted, FieldEnum, FieldId, FieldKey, FieldName, FieldSet, NoFields,
    NoTables, Operation, ReportParams, TableId, TableSet, Tables, Totals, TypedRow,
};
pub use store::{
    Card, Doc, DocDraft, Loadable, Saveable, TypedCatalog, TypedDocument, doc_in, doc_of, draft_in,
    draft_of, find_cards, find_docs, load_card, load_doc,
};
pub use value::{Account, Code, FieldValue, PostingAccount, SubcontoValue, labeled};
