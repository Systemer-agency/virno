//! Typed storage over `ReadCtx` / `WriteCtx`: `ctx.load(r)`, `ctx.find::<K>(&filter)` and
//! `tx.save(&card)` instead of a repository per aggregate (a new one comes from `Doc::new(…)` or
//! `Card::new(…)`); the typed parts of a document (`doc.table(…)`, `doc.ext::<E>()`) and of a
//! catalog item (`item.data::<D>()`); the metadata and the registration of the application by
//! types. The invariants of an aggregate and the «на підставі» factory are in [`super::aggregate`].

use chrono::NaiveDate;
use kernel::Id;

use crate::catalog::{CatalogFilter, CatalogItem, CatalogItemInput};
use crate::ctx::{ReadCtx, WriteCtx};
use crate::document::{DocFilter, Document};
use crate::error::{Error, FieldError, Result};
use crate::meta::{CatalogTypeMeta, DocumentTypeMeta, FieldMeta, TableMeta};
use crate::posting::PostingReads;

use super::currency::Currencies;
use super::refs::{Kind, Ref};
use super::set::{CatalogData, Drafted, FieldSet, TableId, TableSet, Totals};
use super::value::FieldValue;

/// A catalog type with typed data: `typed_catalog!(Counterparty => CounterpartyData)`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a typed catalog",
    label = "a marker with data: `typed_catalog!({Self} => <Data>)`"
)]
pub trait TypedCatalog: Kind {
    /// The structure of `data`.
    type Data: CatalogData;
}

/// A document type with a typed body:
/// `typed_document!(BankPayment => header = BankPaymentHeader, totals = MoneyTotals)` (`tables = …`
/// gives the table parts; an omitted part is [`super::NoTables`] / [`super::NoFields`]).
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a typed document",
    label = "a marker with a body: `typed_document!({Self} => header = <Header>, …)`"
)]
pub trait TypedDocument: Kind {
    /// The structure of the header.
    type Header: FieldSet;
    /// The table parts ([`super::NoTables`] if none).
    type Tables: TableSet;
    /// The structure of the totals ([`super::NoFields`] if none).
    type Totals: Totals;
}

/// A catalog item with its typed data.
#[derive(Debug, Clone)]
pub struct Card<K: TypedCatalog> {
    pub item: CatalogItem,
    pub data: K::Data,
}

impl<K: TypedCatalog> Card<K> {
    /// The reference to the item.
    pub fn r(&self) -> Ref<K> {
        Ref::new(self.item.id)
    }

    /// A new, unsaved item named `name` with the data `data` (it gets the next free code):
    /// `tx.save(&Card::<TemplateItem>::new("Склад № 1", data))?`.
    pub fn new(name: &str, data: K::Data) -> Self {
        Card {
            item: CatalogItem::new(K::CODE, name),
            data,
        }
    }

    /// [`Card::new`] of a catalog kept per organization (`org_scoped`): the item of `org`.
    pub fn new_in(org: Id, name: &str, data: K::Data) -> Self {
        let mut item = CatalogItem::new(K::CODE, name);
        item.org = Some(org);
        item.data
            .insert(ORG.to_string(), serde_json::Value::String(org.to_string()));
        Card { item, data }
    }
}

/// The key of the organization in the data of a card of a per-organization catalog; `catalog.save`
/// takes the organization of the item from it.
const ORG: &str = "org";

/// A document with its typed header, table parts and totals.
#[derive(Debug, Clone)]
pub struct Doc<K: TypedDocument> {
    pub doc: Document,
    pub header: K::Header,
    pub tables: K::Tables,
    pub totals: K::Totals,
}

/// A draft with its typed parts: every field may be blank ([`Drafted`]).
#[derive(Debug, Clone)]
pub struct DocDraft<K: TypedDocument> {
    pub doc: Document,
    pub header: <K::Header as FieldSet>::Draft,
    pub tables: <K::Tables as TableSet>::Draft,
    pub totals: <K::Totals as FieldSet>::Draft,
    /// The malformed fields from all parts.
    pub problems: Vec<FieldError>,
}

impl<K: TypedDocument> Doc<K> {
    /// The reference to the document.
    pub fn r(&self) -> Ref<K> {
        Ref::new(self.doc.id)
    }

    /// A new, unsaved document of `org` dated `date` with its parts (saving gives it the next free
    /// number): `tx.save(&Doc::<K>::new(org, date, header, tables, totals))?`.
    pub fn new(
        org: Id,
        date: NaiveDate,
        header: K::Header,
        tables: K::Tables,
        totals: K::Totals,
    ) -> Self {
        Doc {
            doc: Document::new(K::CODE, org, date),
            header,
            tables,
            totals,
        }
    }
}

/// What `ctx.load(r)` and `ctx.find::<K>(&filter)` return for a kind: typed storage of its
/// aggregates without a repository per type. Implemented by
/// [`typed_catalog!`](crate::typed_catalog) ([`Card`], [`CatalogFilter`]) and
/// [`typed_document!`](crate::typed_document) ([`Doc`], [`DocFilter`]).
pub trait Loadable: Kind {
    /// The aggregate: [`Card<Self>`] or [`Doc<Self>`].
    type Loaded;
    /// The filter of [`ReadCtx::find`]: [`CatalogFilter`] or [`DocFilter`] (the catalog type or
    /// document type in it is that of the kind).
    type Filter;
    fn load_by(ctx: &ReadCtx<'_>, id: &Id) -> Result<Self::Loaded>;
    fn find_by(ctx: &ReadCtx<'_>, filter: &Self::Filter) -> Result<Vec<Self::Loaded>>;
}

/// Loads a catalog item of `K` with its typed data.
pub fn load_card<K: TypedCatalog>(ctx: &ReadCtx<'_>, id: &Id) -> Result<Card<K>> {
    let item = ctx.catalog_item(id)?;
    if item.catalog_type != K::CODE {
        return Err(Error::validation(format!(
            "Елемент {id} належить до іншого довідника («{}»)",
            item.catalog_type
        )));
    }
    let data = K::Data::read_in(&item.data, &ctx.currencies())?;
    Ok(Card { item, data })
}

fn document_of<K: TypedDocument>(ctx: &ReadCtx<'_>, id: &Id) -> Result<Document> {
    let doc = ctx.document(id)?;
    if doc.doc_type != K::CODE {
        return Err(Error::validation(format!(
            "Документ {id} іншого виду («{}»)",
            doc.doc_type
        )));
    }
    Ok(doc)
}

/// Reads a stored document of `K` strictly ([`FieldSet::read`], [`TableSet::read`]): every
/// error of every part at once. An amount in a currency of a filled currency field needs the
/// database: [`doc_in`].
pub fn doc_of<K: TypedDocument>(doc: Document) -> Result<Doc<K>> {
    doc_in::<K>(doc, &Currencies::none())
}

/// [`doc_of`] with the currencies of the amounts in a currency (`Currencies::of(ctx)`): the rows
/// and the totals can take a currency field from the header.
pub fn doc_in<K: TypedDocument>(doc: Document, currencies: &Currencies<'_>) -> Result<Doc<K>> {
    let mut errors = Vec::new();
    let (header, tables, totals) = {
        let inner = currencies.with_header(&doc.header);
        (
            K::Header::read_from_in(&doc.header, currencies, &mut errors),
            K::Tables::read_from_in(&doc.tables, &inner, &mut errors),
            K::Totals::read_from_in(&doc.totals, &inner, &mut errors),
        )
    };
    match (header, tables, totals) {
        (Some(header), Some(tables), Some(totals)) if errors.is_empty() => Ok(Doc {
            doc,
            header,
            tables,
            totals,
        }),
        _ => super::__private::finish(None, errors),
    }
}

/// Reads a stored document of `K` as a draft.
pub fn draft_of<K: TypedDocument>(doc: Document) -> DocDraft<K> {
    draft_in::<K>(doc, &Currencies::none())
}

/// [`draft_of`] with the currencies of the amounts in a currency.
pub fn draft_in<K: TypedDocument>(doc: Document, currencies: &Currencies<'_>) -> DocDraft<K> {
    let mut problems = Vec::new();
    let (header, tables, totals) = {
        let inner = currencies.with_header(&doc.header);
        (
            K::Header::read_draft_from_in(&doc.header, currencies, &mut problems),
            K::Tables::read_draft_from_in(&doc.tables, &inner, &mut problems),
            K::Totals::read_draft_from_in(&doc.totals, &inner, &mut problems),
        )
    };
    DocDraft {
        doc,
        header,
        tables,
        totals,
        problems,
    }
}

/// The largest page of [`ReadCtx::catalog_list`] (as a `limit` and as a length).
const CATALOG_PAGE: i64 = 10_000;
const CATALOG_PAGE_LEN: usize = 10_000;

/// The items of the catalog `K` that the filter selects, each with its data read strictly; a
/// malformed card is an error. `filter.catalog_type` is set to `K::CODE`; without a `limit`, all
/// items are read, page by page.
pub fn find_cards<K: TypedCatalog>(
    ctx: &ReadCtx<'_>,
    filter: &CatalogFilter,
) -> Result<Vec<Card<K>>> {
    let mut filter = CatalogFilter {
        catalog_type: K::CODE.to_string(),
        around: None,
        ..filter.clone()
    };
    let items = if filter.limit.is_some() {
        ctx.catalog_list(&filter)?.0
    } else {
        let mut all = Vec::new();
        filter.limit = Some(CATALOG_PAGE);
        loop {
            filter.offset = Some(i64::try_from(all.len()).map_err(|_| {
                Error::internal("the catalog has more items than a page offset can hold")
            })?);
            let (page, _) = ctx.catalog_list(&filter)?;
            let last = page.len() < CATALOG_PAGE_LEN;
            all.extend(page);
            if last {
                break all;
            }
        }
    };
    let currencies = ctx.currencies();
    items
        .into_iter()
        .map(|item| {
            let data = K::Data::read_in(&item.data, &currencies)?;
            Ok(Card { item, data })
        })
        .collect()
}

/// The documents of `K` that the filter selects, every part read strictly. `filter.types` is set to
/// `[K::CODE]`, and the filter's paging is ignored (all documents are returned). A draft with a
/// blank required field is an error, so a search that may meet drafts filters on `status`.
pub fn find_docs<K: TypedDocument>(ctx: &ReadCtx<'_>, filter: &DocFilter) -> Result<Vec<Doc<K>>> {
    let filter = DocFilter {
        types: Some(vec![K::CODE.to_string()]),
        ..filter.clone()
    };
    let currencies = ctx.currencies();
    ctx.all_documents(&filter)?
        .into_iter()
        .map(|doc| doc_in::<K>(doc, &currencies))
        .collect()
}

/// Loads a document of `K` with every part read strictly ([`FieldSet::read`]), so a draft with a
/// blank required field is an error here; load a draft with `ctx.load_draft(r)`.
pub fn load_doc<K: TypedDocument>(ctx: &ReadCtx<'_>, id: &Id) -> Result<Doc<K>> {
    doc_in::<K>(document_of::<K>(ctx, id)?, &ctx.currencies())
}

impl ReadCtx<'_> {
    /// The object of a typed reference: `ctx.load(counterparty)?.data.edrpou`.
    pub fn load<K: Loadable>(&self, r: Ref<K>) -> Result<K::Loaded> {
        K::load_by(self, &r.id())
    }

    /// The objects of the kind `K` that the filter selects, read as `load` reads them:
    /// `ctx.find::<TemplateItem>(&CatalogFilter { org: Some(org), ..Default::default() })?`,
    /// `ctx.find::<SalesInvoice>(&DocFilter { org: Some(org), status: Some(DocStatus::Posted),
    /// ..Default::default() })?`.
    pub fn find<K: Loadable>(&self, filter: &K::Filter) -> Result<Vec<K::Loaded>> {
        K::find_by(self, filter)
    }

    /// Loads the document of a typed reference as a draft (for the form or «на підставі»).
    pub fn load_draft<K: TypedDocument>(&self, r: Ref<K>) -> Result<DocDraft<K>> {
        Ok(draft_in::<K>(
            document_of::<K>(self, &r.id())?,
            &self.currencies(),
        ))
    }
}

/// Typed storage over the reads of a hook that cannot write (`DocInvariants::check_reads`,
/// `FromBasis::from_basis`, `DocumentType::check`): the same `load`, `find` and `load_draft` as on
/// [`ReadCtx`], read-only.
impl dyn PostingReads + '_ {
    /// The object of a typed reference ([`ReadCtx::load`]).
    pub fn load<K: Loadable>(&self, r: Ref<K>) -> Result<K::Loaded> {
        crate::posting::read_ctx(self).load(r)
    }

    /// The objects of the kind `K` the filter selects ([`ReadCtx::find`]).
    pub fn find<K: Loadable>(&self, filter: &K::Filter) -> Result<Vec<K::Loaded>> {
        crate::posting::read_ctx(self).find::<K>(filter)
    }

    /// A document of a typed reference as a draft ([`ReadCtx::load_draft`]).
    pub fn load_draft<K: TypedDocument>(&self, r: Ref<K>) -> Result<DocDraft<K>> {
        crate::posting::read_ctx(self).load_draft(r)
    }
}

/// Typed storage over the bounded reads ([`BoundedReads`]): loads an object by reference or a
/// draft, but has no `find`, which scans.
impl dyn crate::posting::BoundedReads + '_ {
    /// The object of a typed reference ([`ReadCtx::load`]).
    pub fn load<K: Loadable>(&self, r: Ref<K>) -> Result<K::Loaded> {
        crate::posting::bounded_read_ctx(self).load(r)
    }

    /// A document of a typed reference as a draft ([`ReadCtx::load_draft`]).
    pub fn load_draft<K: TypedDocument>(&self, r: Ref<K>) -> Result<DocDraft<K>> {
        crate::posting::bounded_read_ctx(self).load_draft(r)
    }
}

/// What `tx.save(&x)` stores.
pub trait Saveable {
    type Saved;
    fn save_with(&self, tx: &mut WriteCtx<'_>) -> Result<Self::Saved>;
}

/// Saves the card: writes its data over `item.data` (the keys of other modules stay), with the
/// version of the item, so a concurrent change is a conflict.
impl<K: TypedCatalog> Saveable for Card<K> {
    type Saved = Card<K>;
    fn save_with(&self, tx: &mut WriteCtx<'_>) -> Result<Card<K>> {
        let mut data = self.item.data.clone();
        self.data.write(&mut data);
        let item = tx.save_catalog_item(
            K::CODE,
            CatalogItemInput {
                id: Some(self.item.id),
                code: Some(self.item.code.clone()),
                name: Some(self.item.name.clone()),
                parent: self.item.parent,
                is_group: Some(self.item.is_group),
                subtype: self.item.subtype.clone(),
                data: Some(data),
                version: Some(self.item.version),
            },
        )?;
        let data = K::Data::read_in(&item.data, &Currencies::of(&*tx))?;
        Ok(Card { item, data })
    }
}

/// Saves the document as a draft (`doc.save` without posting; a posted one is reposted), its
/// header, table parts and totals written over the stored ones.
impl<K: TypedDocument> Saveable for Doc<K> {
    type Saved = Document;
    fn save_with(&self, tx: &mut WriteCtx<'_>) -> Result<Document> {
        let mut doc = self.doc.clone();
        self.header.write(&mut doc.header);
        self.tables.write(&mut doc.tables);
        self.totals.write(&mut doc.totals);
        tx.save_document(doc, false)
    }
}

impl WriteCtx<'_> {
    /// Stores a typed card or document.
    pub fn save<S: Saveable>(&mut self, value: &S) -> Result<S::Saved> {
        value.save_with(self)
    }
}

impl Document {
    /// The rows of a table part as structures. All errors of all rows are reported together, with
    /// the paths and texts of the save (`goods[0].qty`, «Товари, рядок 1: …»).
    pub fn table<T: FieldSet>(&self, table: TableId<T, impl Sized>) -> Result<Vec<T>> {
        let mut errors: Vec<FieldError> = Vec::new();
        let rows = super::__private::read_rows::<T>(
            &self.tables,
            table.name(),
            table.label(),
            &mut errors,
        );
        super::__private::finish(rows, errors)
    }

    /// The rows of a table part with the currencies of their amounts in a currency (from the
    /// currency field of the row, else of the document header).
    pub fn table_in<T: FieldSet>(
        &self,
        table: TableId<T, impl Sized>,
        currencies: &Currencies<'_>,
    ) -> Result<Vec<T>> {
        let mut errors: Vec<FieldError> = Vec::new();
        let rows = super::__private::read_rows_in::<T>(
            &self.tables,
            table.name(),
            table.label(),
            &currencies.with_header(&self.header),
            &mut errors,
        );
        super::__private::finish(rows, errors)
    }

    /// The rows of a table part of a draft with the currencies of their amounts.
    pub fn table_draft_in<T: FieldSet>(
        &self,
        table: TableId<T, impl Sized>,
        currencies: &Currencies<'_>,
    ) -> Drafted<Vec<T::Draft>> {
        let mut problems: Vec<FieldError> = Vec::new();
        let value = super::__private::read_rows_draft_in::<T>(
            &self.tables,
            table.name(),
            table.label(),
            &currencies.with_header(&self.header),
            &mut problems,
        );
        Drafted { value, problems }
    }

    /// The totals of the document as a structure, with the currencies of their amounts in a
    /// currency, taken from a currency field of the header (the totals of a money document are in
    /// the currency of its bank account).
    pub fn totals_in<T: FieldSet>(&self, currencies: &Currencies<'_>) -> Result<T> {
        T::read_in(&self.totals, &currencies.with_header(&self.header))
    }

    /// The rows of a table part of a draft.
    pub fn table_draft<T: FieldSet>(
        &self,
        table: TableId<T, impl Sized>,
    ) -> Drafted<Vec<T::Draft>> {
        let mut problems: Vec<FieldError> = Vec::new();
        let value = super::__private::read_rows_draft::<T>(
            &self.tables,
            table.name(),
            table.label(),
            &mut problems,
        );
        Drafted { value, problems }
    }

    /// Writes the rows of a table part over the stored ones by index: the keys of other modules
    /// stay, new rows are appended and surplus rows are dropped.
    pub fn set_table<T: FieldSet>(&mut self, table: TableId<T, impl Sized>, rows: &[T]) {
        super::__private::write_rows(&mut self.tables, table.name(), rows);
    }

    /// The fields another module adds to the header (`document_extension_fields::<E>`), read
    /// strictly.
    pub fn ext<E: FieldSet>(&self) -> Result<E> {
        E::read(&self.header)
    }

    /// The fields another module adds to the header, of a draft.
    pub fn ext_draft<E: FieldSet>(&self) -> Drafted<E::Draft> {
        E::read_draft(&self.header)
    }

    /// The fields another module adds to the header, with the currencies of their amounts.
    pub fn ext_in<E: FieldSet>(&self, currencies: &Currencies<'_>) -> Result<E> {
        E::read_in(&self.header, currencies)
    }
}

impl CatalogFilter {
    /// A «One of» condition on a search key of the data (`data_in`):
    /// `filter.key_in(Data::K.kind, &[Kind::A])`. A key exists only for a `#[field(key)]` field, so
    /// filtering by a field that is not a key does not compile.
    pub fn key_in<T: FieldValue>(mut self, key: super::Key<T, impl Sized>, values: &[T]) -> Self {
        self.data_in.insert(
            key.name().to_string(),
            values.iter().map(FieldValue::write_value).collect(),
        );
        self
    }
}

impl CatalogItem {
    /// The typed data of the item: `item.data::<CounterpartyData>()?`.
    pub fn data<D: FieldSet>(&self) -> Result<D> {
        D::read(&self.data)
    }

    /// The data of the item as a draft: every field may be blank.
    pub fn data_draft<D: FieldSet>(&self) -> Drafted<D::Draft> {
        D::read_draft(&self.data)
    }

    /// The typed data with the currencies of its amounts in a currency (the limit of a contract in
    /// the contract currency).
    pub fn data_in<D: FieldSet>(&self, currencies: &Currencies<'_>) -> Result<D> {
        D::read_in(&self.data, currencies)
    }
}

impl TableMeta {
    /// The table part `table` with the rows of `R` (to refine it further: `matrix`).
    pub fn of<R: FieldSet>(table: TableId<R, impl Sized>, label: &str) -> TableMeta {
        TableMeta::new(table.name(), label, R::field_metas()).service_keys_of::<R>()
    }

    /// Records in [`TableMeta::service_keys`] the keys of the rows of `R` that are not form fields
    /// (`no_meta`).
    pub fn service_keys_of<R: FieldSet>(mut self) -> TableMeta {
        add_service_keys::<R>(&self.fields, &mut self.service_keys);
        self
    }
}

/// Appends the keys of `S` that are no fields of `fields` to `out`.
fn add_service_keys<S: FieldSet>(fields: &[FieldMeta], out: &mut Vec<String>) {
    let mut keys = Vec::new();
    S::keys(&mut keys);
    for k in keys {
        if !fields.iter().any(|f| f.name == k) && !out.iter().any(|o| o == k) {
            out.push(k.to_string());
        }
    }
}

impl DocumentTypeMeta {
    /// The header fields of the structure `H`, after the fields already added.
    pub fn header_of<H: FieldSet>(self) -> Self {
        let mut meta = self.fields(H::field_metas());
        add_service_keys::<H>(&meta.fields, &mut meta.service_keys);
        meta
    }

    /// Adds the labels of the shown totals of the structure `T` ([`Self::total`]).
    pub fn totals_of<T: Totals>(mut self) -> Self {
        for t in T::total_metas() {
            self = self.total(&t.key, &t.label);
        }
        self
    }

    /// The table part `table` with the rows of `R`.
    pub fn table_of<R: FieldSet>(self, table: TableId<R, impl Sized>, label: &str) -> Self {
        self.table(TableMeta::of(table, label))
    }

    /// Adds every table part of the structure `T` (`#[derive(DocTables)]`), in its order.
    pub fn tables_of<T: TableSet>(mut self) -> Self {
        for t in T::table_metas() {
            self = self.table(t);
        }
        self
    }

    /// Adds a «на підставі» source of the type `K` (a type of the same module).
    pub fn based_on_type<K: Kind>(self) -> Self {
        self.based_on(&[K::CODE])
    }
}

impl CatalogTypeMeta {
    /// Adds the fields of the `data` structure `D`, after the fields already added.
    pub fn data_of<D: CatalogData>(self) -> Self {
        let mut meta = self.fields(D::field_metas());
        add_service_keys::<D>(&meta.fields, &mut meta.service_keys);
        // The save refuses what the structure cannot read (`CatalogTypeMeta::data_checks`).
        meta.data_checks
            .push(crate::meta::DataCheck(unreadable_data::<D>));
        meta
    }
}

/// The values in a card's data `row` that the structure `D` cannot read as a draft (a blank
/// required field is not an error here), named by card paths (`data.<field>`). This is the
/// [`crate::meta::DataCheck`] for the structure of a card type and of a card extension.
pub(crate) fn unreadable_data<D: FieldSet>(
    row: &crate::fields::Row,
    currencies: &Currencies<'_>,
    out: &mut Vec<FieldError>,
) {
    for m in D::read_draft_in(row, currencies).problems {
        out.push(FieldError {
            field: format!("data.{}", m.field),
            ..m
        });
    }
}

/// The metadata of the fields of `S` (a helper for code that builds a form manually).
pub fn metas_of<S: FieldSet>() -> Vec<FieldMeta> {
    S::field_metas()
}

/// Declares that the catalog kind `K` has the data `D` (`TypedCatalog`, `ctx.load`, `ctx.find`).
#[macro_export]
macro_rules! typed_catalog {
    ($kind:ty => $data:ty) => {
        impl $crate::typed::TypedCatalog for $kind {
            type Data = $data;
        }
        impl $crate::typed::Loadable for $kind {
            type Loaded = $crate::typed::Card<$kind>;
            type Filter = $crate::catalog::CatalogFilter;
            fn load_by(
                ctx: &$crate::ctx::ReadCtx<'_>,
                id: &$crate::kernel::Id,
            ) -> $crate::error::Result<Self::Loaded> {
                $crate::typed::load_card::<$kind>(ctx, id)
            }
            fn find_by(
                ctx: &$crate::ctx::ReadCtx<'_>,
                filter: &Self::Filter,
            ) -> $crate::error::Result<::std::vec::Vec<Self::Loaded>> {
                $crate::typed::find_cards::<$kind>(ctx, filter)
            }
        }
    };
}

/// Declares the typed body of the document kind `K`: `TypedDocument`, `ctx.load`, `ctx.find` and a
/// «на підставі» base document (`Basis`, read as a draft):
///
/// ```ignore
/// engine::typed_document!(BankPayment => header = BankPaymentHeader, totals = MoneyTotals);
/// engine::typed_document!(SalesInvoice => header = SalesInvoiceHeader, tables = SalesInvoiceTables);
/// ```
///
/// `header` is required; `tables` (default [`NoTables`](crate::typed::NoTables)) and `totals`
/// (default [`NoFields`](crate::typed::NoFields)) follow in this order when given.
#[macro_export]
macro_rules! typed_document {
    ($kind:ty => header = $header:ty $(,)?) => {
        $crate::typed_document!(@impl $kind, $header, $crate::typed::NoTables, $crate::typed::NoFields);
    };
    ($kind:ty => header = $header:ty, tables = $tables:ty $(,)?) => {
        $crate::typed_document!(@impl $kind, $header, $tables, $crate::typed::NoFields);
    };
    ($kind:ty => header = $header:ty, totals = $totals:ty $(,)?) => {
        $crate::typed_document!(@impl $kind, $header, $crate::typed::NoTables, $totals);
    };
    ($kind:ty => header = $header:ty, tables = $tables:ty, totals = $totals:ty $(,)?) => {
        $crate::typed_document!(@impl $kind, $header, $tables, $totals);
    };
    (@impl $kind:ty, $header:ty, $tables:ty, $totals:ty) => {
        // A document field that refers to a document must state the link kind
        const _: () = ::core::assert!(
            <$header as $crate::typed::FieldSet>::BARE_DOC_REFS == 0
                && <$tables as $crate::typed::TableSet>::BARE_DOC_REFS == 0,
            "a field of the document refers to a document without a kind of link (`AnyDocRef`, `CapRef` of a document): write `Link<engine::links::<Kind>, …>`"
        );
        impl $crate::typed::TypedDocument for $kind {
            type Header = $header;
            type Tables = $tables;
            type Totals = $totals;
        }
        impl $crate::typed::Loadable for $kind {
            type Loaded = $crate::typed::Doc<$kind>;
            type Filter = $crate::document::DocFilter;
            fn load_by(
                ctx: &$crate::ctx::ReadCtx<'_>,
                id: &$crate::kernel::Id,
            ) -> $crate::error::Result<Self::Loaded> {
                $crate::typed::load_doc::<$kind>(ctx, id)
            }
            fn find_by(
                ctx: &$crate::ctx::ReadCtx<'_>,
                filter: &Self::Filter,
            ) -> $crate::error::Result<::std::vec::Vec<Self::Loaded>> {
                $crate::typed::find_docs::<$kind>(ctx, filter)
            }
        }
        impl $crate::typed::Basis for $kind {
            type Read = $crate::typed::DocDraft<$kind>;
            fn code() -> ::core::option::Option<&'static str> {
                ::core::option::Option::Some(<$kind as $crate::typed::Kind>::CODE)
            }
            fn matches(_app: &$crate::app::App, doc_type: &str) -> bool {
                doc_type == <$kind as $crate::typed::Kind>::CODE
            }
            fn read(
                r: &dyn $crate::InteractiveReads,
                src: &$crate::document::Document,
            ) -> $crate::error::Result<Self::Read> {
                ::core::result::Result::Ok($crate::typed::draft_in::<$kind>(
                    src.clone(),
                    &$crate::typed::Currencies::of(r),
                ))
            }
        }
    };
}
