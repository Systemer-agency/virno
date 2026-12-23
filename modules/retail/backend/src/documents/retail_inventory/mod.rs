//! «Інвентаризація товарів у магазині» (`retail.inventory`): book balances at sale prices against
//! the counted ones. It makes no movements: shortages are written off and surpluses taken into
//! account by documents entered «на підставі» it (`retail.writeoff`, `retail.surplus`). Положення
//! про інвентаризацію активів та зобов'язань (наказ Мінфіну від 02.09.2014 № 879): a store kept at
//! sale prices is counted at sale prices.
//!
//! The form command `retail.inventory.fill` fills the rows with the book balances.

/// Print forms of the document.
pub mod print {
    pub mod retail_count_comparison;
    pub mod retail_inventory_list;
}

mod fill;

pub use fill::{FILL_INVENTORY, fill_inventory};

use engine::kinds::Item;
use engine::links::Continues;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, Link};
use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Kind, Ref, TypedRow};

use super::common::{
    GOODS_LABEL, check_store_item, path, row_msg, store_field_name, store_for_recalc,
    store_for_validation,
};
use super::fields::{StoreField, inventory_choices, store_item};
use crate::domain::balance::Balance;
use crate::model::catalogs::{RetailStore, Store};
use crate::queries::prices::current_price;
use crate::queries::stock::{doc_moment, stock_balances, stock_total};

engine::document_kind!(
    /// «Інвентаризація товарів у магазині».
    pub RetailInventory = "retail.inventory"
);
engine::typed_document!(
    RetailInventory => header = InventoryHeader, tables = InventoryTables, totals = InventoryTotals
);

/// Code of the document type.
pub const RETAIL_INVENTORY: &str = RetailInventory::CODE;

/// The header: the store, the count order and the previous count (the commission is in the core's
/// table).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct InventoryHeader {
    #[field(flatten)]
    pub store: StoreField,
    #[field(label = "Номер наказу про інвентаризацію")]
    pub order_number: Option<String>,
    #[field(label = "Дата наказу")]
    pub order_date: Option<Date>,
    #[field(
        label = "Попередня інвентаризація",
        meta = |f| inventory_choices(
            f,
            "Попередня інвентаризація проведена в іншому магазині",
            "Попередня інвентаризація має бути раніше за цю",
        ),
        hint = "Початок періоду товарообороту для норм природного убутку; якщо не змінено вручну — остання інвентаризація магазину",
        derived(PREVIOUS_INVENTORY, &["store", "date"])
    )]
    pub previous_inventory: Option<Link<Continues, RetailInventory>>,
}

/// The table parts: the counted goods and the commission that counts them (employee records of the
/// organization, `engine::people::CommissionMember`).
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct InventoryTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<InventoryLine>,
    #[table(label = engine::people::COMMISSION_LABEL)]
    pub commission: Vec<engine::people::CommissionMember>,
}

/// A row: the book balance and the counted one (АТТ: the quantity, НТТ: the amount).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct InventoryLine {
    #[field(
        label = "Номенклатура",
        meta = store_item,
        hint = "Для магазину без обліку за номенклатурою (НТТ) не заповнюється"
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Облікова ціна", read_only, default)]
    pub price: Price,
    #[field(label = "Кількість за обліком", read_only, default)]
    pub qty_book: Qty,
    #[field(label = "Сума за обліком", read_only, default)]
    pub sale_book: Amount,
    #[field(label = "Кількість фактична")]
    pub qty_actual: Option<Qty>,
    #[field(
        label = "Сума фактична",
        hint = "Для АТТ розраховується; для НТТ вводиться"
    )]
    pub sale_actual: Option<Amount>,
    #[field(label = "Відхилення, к-сть", read_only, default)]
    pub diff_qty: Qty,
    #[field(label = "Відхилення, сума", read_only, default)]
    pub diff_sale: Amount,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct InventoryTotals {
    #[field(no_meta)]
    pub sale_book: Amount,
    #[field(no_meta)]
    pub sale_actual: Amount,
    #[field(no_meta)]
    pub shortage: Amount,
    #[field(no_meta)]
    pub surplus: Amount,
    #[field(no_meta)]
    pub total: Amount,
}

/// A counted row.
#[derive(Debug, Clone, PartialEq)]
pub struct CountRow {
    pub item: Option<Ref<Item>>,
    pub price: Price,
    pub qty_book: Qty,
    pub sale_book: Amount,
    pub qty_actual: Option<Qty>,
    pub sale_actual: Option<Amount>,
    /// `actual − book` (negative for a shortage).
    pub diff_qty: Qty,
    pub diff_sale: Amount,
}

/// The commission of the count `inventory` that an act (the write-off, the surplus, the regrading
/// offset) is entered «на підставі»: under Положення № 879, розд. IV п. 5, the count's commission
/// formalizes its results. Empty if there is no count or the count is gone, which leaves blank
/// places.
pub fn count_commission(
    ctx: &engine::PrintCtx<'_>,
    inventory: Option<kernel::Id>,
) -> Result<Vec<engine::people::CommissionMember>> {
    let Some(id) = inventory else {
        return Ok(Vec::new());
    };
    match ctx.document_opt(&id)? {
        Some(count) => count.table(InventoryTables::F.commission),
        None => Ok(Vec::new()),
    }
}

/// The rows of a count with the book balances at its moment.
pub fn count_rows(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: &Store,
) -> Result<Vec<CountRow>> {
    let at = MomentBound::Before(doc_moment(doc));
    let rows = doc.table_draft(InventoryTables::F.goods).strict()?;
    let mut out = Vec::new();
    if store.item_accounting {
        let books = stock_balances(ctx, &doc.org, store.warehouse, at)?;
        for row in &rows {
            let Some(item) = row.item else {
                continue;
            };
            // saturate: an item with no stock in the store has zero book figures, so all of its
            // count is surplus
            let b: Balance = books.get(&Some(item)).copied().unwrap_or_default();
            let price = current_price(ctx, &doc.org, store.warehouse, item, b, doc.date)?;
            let qty_actual = row.qty_actual;
            let (sale_actual, diff_qty, diff_sale) = match qty_actual {
                Some(actual) => {
                    let diff = actual - b.qty;
                    let diff_sale = if diff.is_zero() {
                        Amount::ZERO
                    } else if diff.is_negative() {
                        // A shortage is valued as an issue at the accounting price.
                        let mut copy = b;
                        -copy.issue(-diff, price).0
                    } else {
                        price * diff
                    };
                    (Some(b.sale + diff_sale), diff, diff_sale)
                }
                None => (None, Qty::ZERO, Amount::ZERO),
            };
            out.push(CountRow {
                item: Some(item),
                price,
                qty_book: b.qty,
                sale_book: b.sale,
                qty_actual,
                sale_actual,
                diff_qty,
                diff_sale,
            });
        }
    } else {
        let total = stock_total(ctx, &doc.org, store.warehouse, at)?;
        for row in &rows {
            let sale_actual = row.sale_actual;
            out.push(CountRow {
                item: None,
                price: Price::ZERO,
                qty_book: Qty::ZERO,
                sale_book: total.sale,
                qty_actual: None,
                sale_actual,
                diff_qty: Qty::ZERO,
                // saturate: the actual sales value not counted yet: no difference
                diff_sale: sale_actual.map(|a| a - total.sale).unwrap_or_default(),
            });
        }
    }
    Ok(out)
}

/// The latest count of a store before a document (its «previous inventory»).
pub fn previous_inventory(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: Ref<RetailStore>,
) -> Result<Option<Document>> {
    // Finds the store's counts through the index of references.
    let mut found: Option<Document> = None;
    for d in ctx.documents_naming(&doc.org, store.into(), RETAIL_INVENTORY, store_field_name())? {
        if d.id == doc.id || d.deletion_mark || d.moment() >= doc_moment(doc) {
            continue;
        }
        if found.as_ref().is_none_or(|f| f.moment() < d.moment()) {
            found = Some(d);
        }
    }
    Ok(found)
}

/// The rule of «Попередня інвентаризація»: the latest count of the store before this
/// one ([`previous_inventory`]) until the accountant chooses another.
pub const PREVIOUS_INVENTORY: &str = "retail.previousInventory";

/// [`PREVIOUS_INVENTORY`] for the form of `scope`.
pub(crate) fn derive_previous_inventory(
    ctx: &engine::ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<serde_json::Value>> {
    let (Some(org), Some(date), Some(store)) =
        (scope.org, scope.date, scope.id(store_field_name()))
    else {
        return Ok(None);
    };
    // Uses the stored count's moment, so that only the counts before it are considered.
    let mut view = match scope
        .id
        .map(|id| ctx.document_opt(&id))
        .transpose()?
        .flatten()
    {
        Some(stored) => stored,
        None => Document::new(scope.form, org, date),
    };
    view.date = date;
    Ok(previous_inventory(ctx, &view, Ref::new(store))?
        .map(|prev| serde_json::Value::String(prev.id.to_string())))
}

pub struct RetailInventoryType;

impl DocumentType for RetailInventoryType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_INVENTORY,
            "Інвентаризація товарів у магазині",
            "Інвентаризації товарів у магазинах")
.total_labels(&[("saleBook", "За обліком (у цінах продажу)"), ("saleActual", "Фактично (у цінах продажу)"), ("shortage", "Нестача"), ("surplus", "Лишки"), engine::meta::total_labels::TOTAL])
        .number_prefix("ІНР-")
        .not_postable()
        .command(
            DocumentCommand::new(FILL_INVENTORY, "Заповнити за обліковими залишками")
                .hint("Додає всі товари з обліковим залишком магазину; фактична кількість нових рядків дорівнює обліковій")
                .needs(&[store_field_name()]),
        )
        .header_of::<InventoryHeader>()
        .tables_of::<InventoryTables>()
    }

    fn new_draft(
        &self,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
        _based_on: Option<&Document>,
    ) -> Result<()> {
        if let [only] = Store::of_org(ctx, &doc.org)?.as_slice() {
            doc.header.write(StoreField::F.store, only.id);
        }
        Ok(())
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = InventoryHeader::read_draft(&doc.header).value;
        let Some(store) = store_for_recalc(ctx, doc, h.store.store)? else {
            return Ok(());
        };
        // The previous count of the store is derived ([`PREVIOUS_INVENTORY`]).
        let rows = count_rows(ctx, doc, &store)?;
        let (mut book, mut actual, mut shortage, mut surplus) =
            (Amount::ZERO, Amount::ZERO, Amount::ZERO, Amount::ZERO);
        let mut rows = rows.into_iter();
        let f = InventoryLine::F;
        for row in doc.rows_mut(InventoryTables::F.goods.name()) {
            if store.item_accounting && row.read(f.item)?.is_none() {
                continue;
            }
            let Some(c) = rows.next() else { break };
            if store.item_accounting {
                row.write(f.price, c.price);
                row.write(f.qty_book, c.qty_book);
                match c.qty_actual {
                    Some(_) => {
                        row.write(f.diff_qty, c.diff_qty);
                        // saturate: a row not counted yet writes zero actual sales value, as the form shows it
                        row.write(f.sale_actual, c.sale_actual.unwrap_or_default());
                    }
                    None => {
                        row.unset(f.diff_qty);
                        row.unset(f.sale_actual);
                    }
                }
            }
            row.write(f.sale_book, c.sale_book);
            row.write(f.diff_sale, c.diff_sale);
            book += c.sale_book;
            // saturate: a row not counted yet counts at its book value (no difference)
            actual += c.sale_actual.unwrap_or(c.sale_book);
            if c.diff_sale.is_negative() {
                shortage -= c.diff_sale;
            } else {
                surplus += c.diff_sale;
            }
        }
        let t = InventoryTotals::F;
        doc.totals.write(t.sale_book, book);
        doc.totals.write(t.sale_actual, actual);
        doc.totals.write(t.shortage, shortage);
        doc.totals.write(t.surplus, surplus);
        doc.totals.write(t.total, book);
        Ok(())
    }
}

/// The invariants of «Інвентаризація товарів у магазині» (`engine::typed::DocInvariants`): the
/// store keeps goods at sale prices; the rows (one per item, or one amount row for an amount-only
/// store); the previous count is earlier and of the same store.
impl DocInvariants for RetailInventory {
    type Reading = DocDraft<RetailInventory>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        // The store's materially responsible person signs separately, not as a member (Положення
        // № 879 розд. II п. 2.4).
        engine::people::check_commission(
            InventoryTables::F.commission,
            &draft.tables.commission,
            store.as_ref().and_then(|s| s.responsible),
            errors,
        );
        if let Some(s) = &store
            && let Err(Error::Validation { messages }) = s.require_sale_prices(store_field_name())
        {
            errors.extend(messages);
        }
        let itemised = store.as_ref().is_none_or(|s| s.item_accounting);
        let goods = InventoryTables::F.goods;
        let f = InventoryLine::F;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів або заповніть інвентаризацію за залишками",
            ));
        }
        if !itemised && rows.len() > 1 {
            errors.push(FieldError::new(
                goods.name(),
                "Магазин без обліку за номенклатурою (НТТ): інвентаризація має один рядок із фактичною сумою",
            ));
        }
        let mut seen: Vec<(Ref<Item>, usize)> = Vec::new();
        for (i, row) in rows.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            if itemised {
                match row.item {
                    Some(item) => {
                        check_store_item(ctx, item, path(goods, i, f.item), msg, errors)?;
                        if let Some((_, first)) = seen.iter().find(|(id, _)| *id == item) {
                            errors.push(FieldError::new(
                                path(goods, i, f.item),
                                msg(&format!(
                                    "номенклатура «{}» уже є в рядку {}",
                                    ctx.repr(&item.to_string())?,
                                    first + 1
                                )),
                            ));
                        } else {
                            seen.push((item, i));
                        }
                    }
                    None => errors.push(FieldError::new(
                        path(goods, i, f.item),
                        msg("не заповнено поле «Номенклатура»"),
                    )),
                }
                match row.qty_actual {
                    None => errors.push(FieldError::new(
                        path(goods, i, f.qty_actual),
                        msg("не заповнено фактичну кількість"),
                    )),
                    Some(q) if q.is_negative() => errors.push(FieldError::new(
                        path(goods, i, f.qty_actual),
                        msg("фактична кількість не може бути від'ємною"),
                    )),
                    Some(_) => {}
                }
            } else {
                match row.sale_actual {
                    None => errors.push(FieldError::new(
                        path(goods, i, f.sale_actual),
                        msg("не заповнено фактичну суму"),
                    )),
                    Some(a) if a.is_negative() => errors.push(FieldError::new(
                        path(goods, i, f.sale_actual),
                        msg("фактична сума не може бути від'ємною"),
                    )),
                    Some(_) => {}
                }
            }
        }
        let prev_field = InventoryHeader::F.previous_inventory.name();
        if let Some(prev) = h.previous_inventory
            && let Some(p) = ctx.document_opt(&prev.id())?
        {
            if p.date > doc.date || p.id == doc.id {
                errors.push(FieldError::new(
                    prev_field,
                    "Попередня інвентаризація має бути раніше за цю",
                ));
            } else if store.as_ref().is_some_and(|s| {
                // saturate(input): `check_reads` reads a form, a card or a draft before it is
                // saved; the generic check on save reports a malformed field
                InventoryHeader::read_draft(&p.header).value.store.store != Some(s.id)
            }) {
                errors.push(FieldError::new(
                    prev_field,
                    "Попередня інвентаризація проведена в іншому магазині",
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailInventoryType)
        .place(crate::model::MODULE, 50)
        // The counts of a store are read by the index of the references (`previous_inventory`).
        .typed::<RetailInventory>()
        .invariants();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_inventory_list::InventoryList)
        .print_form(print::retail_count_comparison::CountComparison);
}
