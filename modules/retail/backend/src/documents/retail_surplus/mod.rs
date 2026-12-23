//! «Оприбуткування лишків у магазині» (`retail.surplus`).
//!
//! Surpluses found by a count are taken into account on 282 at the sale value (accounting price ×
//! quantity): Dt 282 [item, store] Ct 719 [surplus] = fair value (qty), other operating income; Dt
//! 282 Ct 285 = sale value − fair value (the markup). The fair value defaults to
//! `round2(sale × (1 − K_t))` (the cost the goods would have at the average markup) and can be
//! changed; it cannot exceed the sale value (Положення № 879: surpluses are valued at fair value,
//! (unverified: the item)).

/// Print forms of the document.
pub mod print {
    pub mod retail_surplus_act;
}

use engine::acc;
use engine::core_catalogs::IncomeItem;
use engine::kinds::Item;
use engine::links::Executes;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, FromBasis, Link, Remainder, Taken};
use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Kind, Ref, TypedRow};

use super::common::{
    GOODS_LABEL, check_store_item, path, rate_before, row_msg, s282, s285, scope_of,
    store_field_name, store_for_recalc, store_for_validation, store_of, with_qty_282,
};
use super::fields::{StoreField, inventory_choices, store_item};
use super::retail_inventory::{InventoryHeader, RetailInventory, count_rows};
use crate::model::catalogs::Store;
use crate::model::items::SURPLUS_ITEM;
use crate::model::policy::RetailPolicy;
use crate::queries::prices::current_price;
use crate::queries::stock::{doc_moment, stock_balances};
use crate::registers::{RetailStockRecord, stock_movement};

engine::document_kind!(
    /// «Оприбуткування лишків у магазині».
    pub RetailSurplus = "retail.surplus"
);
engine::typed_document!(
    RetailSurplus => header = SurplusHeader, tables = SurplusTables, totals = SurplusTotals
);

/// Code of the document type.
pub const RETAIL_SURPLUS: &str = RetailSurplus::CODE;

/// The header: the store and the count that found the surplus.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SurplusHeader {
    #[field(flatten)]
    pub store: StoreField,
    #[field(
        label = "Інвентаризація",
        meta = |f| inventory_choices(
            f,
            "Інвентаризацію проведено в іншому магазині",
            "Інвентаризація пізніша за дату оприбуткування",
        )
    )]
    pub inventory: Option<Link<Executes, RetailInventory>>,
}

/// The table parts: the goods taken into account.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct SurplusTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<SurplusRow>,
}

/// A row of the surplus.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SurplusRow {
    #[field(
        label = "Номенклатура",
        meta = store_item,
        hint = "Для магазину без обліку за номенклатурою (НТТ) не заповнюється"
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    #[field(
        label = "Сума в цінах продажу",
        hint = "Для АТТ — кількість × облікова ціна; для НТТ вводиться",
        default
    )]
    pub sale: Amount,
    #[field(
        label = "Справедлива вартість",
        hint = "Типово — сума в цінах продажу за вирахуванням середньої націнки"
    )]
    pub fair_value: Option<Amount>,
}

/// The totals (`fill`).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SurplusTotals {
    #[field(no_meta)]
    pub sale: Option<Amount>,
    #[field(no_meta)]
    pub fair_value: Option<Amount>,
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// A row taken into account.
#[derive(Debug, Clone, PartialEq)]
pub struct SurplusLine {
    pub row: usize,
    pub item: Option<Ref<Item>>,
    pub qty: Qty,
    pub sale: Amount,
    pub fair_value: Amount,
}

/// The rows with the sale value and the fair value (the default when not entered).
pub fn surplus_lines(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    store: &Store,
    policy: &RetailPolicy,
) -> Result<Vec<SurplusLine>> {
    let at = MomentBound::Before(doc_moment(doc));
    let mut balances = stock_balances(ctx, &doc.org, store.warehouse, at)?;
    let mut out = Vec::new();
    let rows = doc.table_draft(SurplusTables::F.goods).strict()?;
    for (i, row) in rows.into_iter().enumerate() {
        let item = row.item.filter(|_| store.item_accounting);
        if store.item_accounting && item.is_none() {
            continue;
        }
        // saturate: a blank quantity is rejected by the row check (validate: not positive)
        let qty = row.qty.unwrap_or_default();
        let sale = match item {
            Some(it) => {
                let b = balances.entry(Some(it)).or_default();
                let price = current_price(ctx, &doc.org, store.warehouse, it, *b, doc.date)?;
                b.receive(qty, price)
            }
            // saturate: a blank sales value is rejected by the row check (validate: not positive)
            None => row.sale.unwrap_or_default(),
        };
        let fair_value = match row.fair_value {
            Some(v) => v,
            None => {
                let rate = rate_before(ctx, doc, policy, &scope_of(store, policy, item))?.rate;
                // saturate: no markup rate before the date (no goods at sale prices yet): no markup on hand: the fair value is the whole sales value
                sale - rate.map(|k| k.markup_of(sale)).unwrap_or_default()
            }
        };
        out.push(SurplusLine {
            row: i,
            item,
            qty,
            sale,
            fair_value,
        });
    }
    Ok(out)
}

pub struct RetailSurplusType;

impl DocumentType for RetailSurplusType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_SURPLUS,
            "Оприбуткування лишків у магазині",
            "Оприбуткування лишків у магазинах")
.total_labels(&[("sale", "У цінах продажу"), ("fairValue", "Справедлива вартість"), engine::meta::total_labels::TOTAL])
        .moves(&[RetailStockRecord::CODE])
        .number_prefix("ОЛР-")
        .based_on_type::<RetailInventory>()
        // The surplus is taken on stock after the count found it.
        .base_date(
            BaseDate::consumes("оприбутковують надлишок, виявлений цією інвентаризацією")
                .field(SurplusHeader::F.inventory.name())
                .message("Інвентаризація «{base}» пізніша за дату оприбуткування {date}: {reason}. Оберіть інвентаризацію не пізніше {date} або змініть дату оприбуткування"),
        )
        // The count only fills the store, the field «Інвентаризація» and the rows. That field is
        // checked against the store and is what the accounting reads, not the base.
        .base_side_none("the count only fills the store, the field «Інвентаризація» and the rows; that field is checked against the store and is what the accounting reads")
        .header_of::<SurplusHeader>()
        .tables_of::<SurplusTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = SurplusHeader::read_draft(&doc.header).value;
        let Some(store) = store_for_recalc(ctx, doc, h.store.store)? else {
            return Ok(());
        };
        if !store.at_sale_prices {
            return Ok(());
        }
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let lines = surplus_lines(ctx, doc, &store, &policy)?;
        let (mut sale, mut fair) = (Amount::ZERO, Amount::ZERO);
        let f = SurplusRow::F;
        let goods = SurplusTables::F.goods.name();
        for l in &lines {
            if let Some(row) = doc.rows_mut(goods).get_mut(l.row) {
                if store.item_accounting {
                    row.write(f.sale, l.sale);
                }
                row.write(f.fair_value, l.fair_value);
            }
            sale += l.sale;
            fair += l.fair_value;
        }
        let t = SurplusTotals::F;
        doc.totals.write(t.sale, sale);
        doc.totals.write(t.fair_value, fair);
        doc.totals.write(t.total, sale);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = SurplusHeader::read(&doc.header)?;
        let store = store_of(ctx, doc, h.store.store)?;
        store.require_sale_prices(store_field_name())?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let income = ctx.require_catalog_by_code(IncomeItem::CODE, SURPLUS_ITEM)?;
        let income: Ref<IncomeItem> = Ref::new(income.id);
        let mut set = MovementSet::new();
        for l in surplus_lines(ctx, doc, &store, &policy)? {
            let qty = if store.item_accounting {
                l.qty
            } else {
                Qty::ZERO
            };
            set.entry(with_qty_282(
                acc::entry(
                    s282(&store, l.item),
                    acc::OTHER_OPERATING_INCOME_ITEMS.with(Some(income)),
                    l.fair_value,
                )
                .content(format!("Оприбуткування лишків товарів, {}", doc.number)),
                &store,
                qty,
                true,
            ));
            set.entry(
                acc::entry(
                    s282(&store, l.item),
                    s285(&store, &policy, l.item),
                    l.sale - l.fair_value,
                )
                .content(format!("Торгова націнка на лишки, {}", doc.number)),
            );
            set.movement(stock_movement(store.warehouse, l.item, 1, qty, l.sale));
        }
        Ok(set)
    }
}

/// The invariants of «Оприбуткування лишків у магазині» (`engine::typed::DocInvariants`):
/// the store at sale prices, the rows, the fair value within the sale value.
impl DocInvariants for RetailSurplus {
    type Reading = DocDraft<RetailSurplus>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        if let Some(s) = &store
            && let Err(Error::Validation { messages }) = s.require_sale_prices(store_field_name())
        {
            errors.extend(messages);
        }
        let itemised = store.as_ref().is_none_or(|s| s.item_accounting);
        let goods = SurplusTables::F.goods;
        let f = SurplusRow::F;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів",
            ));
        }
        for (i, row) in rows.iter().enumerate() {
            let msg = |m: &str| row_msg(GOODS_LABEL, i, m);
            if itemised {
                match row.item {
                    Some(item) => check_store_item(ctx, item, path(goods, i, f.item), msg, errors)?,
                    None => errors.push(FieldError::new(
                        path(goods, i, f.item),
                        msg("не заповнено поле «Номенклатура»"),
                    )),
                }
                // saturate: a blank quantity is zero here and rejected just below as not positive
                if !row.qty.unwrap_or_default().is_positive() {
                    errors.push(FieldError::new(
                        path(goods, i, f.qty),
                        msg("кількість має бути більшою за нуль"),
                    ));
                }
            // saturate: a blank sales value is zero here and rejected just below as not positive
            } else if !row.sale.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    path(goods, i, f.sale),
                    msg("вкажіть суму лишку в цінах продажу"),
                ));
            }
        }
        if !errors.is_empty() {
            return Ok(());
        }
        let Some(store) = store else { return Ok(()) };
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        for l in surplus_lines(ctx, doc, &store, &policy)? {
            if l.fair_value.is_negative() {
                errors.push(FieldError::new(
                    path(goods, l.row, f.fair_value),
                    row_msg(
                        GOODS_LABEL,
                        l.row,
                        "справедлива вартість не може бути від'ємною",
                    ),
                ));
            } else if l.fair_value > l.sale {
                errors.push(FieldError::new(
                    path(goods, l.row, f.fair_value),
                    row_msg(
                        GOODS_LABEL,
                        l.row,
                        &format!(
                            "справедлива вартість ({}) не може перевищувати суму в цінах продажу ({})",
                            kernel::format_amount_ua(l.fair_value),
                            kernel::format_amount_ua(l.sale)
                        ),
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// «Оприбуткування лишків у магазині» на підставі «Інвентаризації товарів у магазині»: the store
/// and the count, and a row for each surplus the count found (the item quantity less what the
/// count's regrading offsets took; the sale value for an amount-only store).
impl FromBasis<RetailInventory> for RetailSurplus {
    fn from_basis(
        basis: &DocDraft<RetailInventory>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // The header of the count is read strictly: its store is the store of the document.
        let keys = InventoryHeader::key_list();
        Error::check(
            basis
                .problems
                .iter()
                .filter(|p| keys.contains(&p.field.as_str()))
                .cloned()
                .collect(),
        )?;
        let Some(store_ref) = basis.header.store.store else {
            return Ok(taken.whole());
        };
        let store = Store::load(ctx, &doc.org, &store_ref, store_field_name())?;
        doc.header.write(StoreField::F.store, store.id);
        doc.header
            .write(SurplusHeader::F.inventory, Link::new(basis.doc.id));
        let f = SurplusRow::F;
        // Computes what the count's regrading offsets left.
        let left = taken.rest(|took| {
            crate::documents::retail_regrading_offset::surplus_left(ctx, &basis.doc, &store, took)
        })?;
        let rows = doc.rows_mut(SurplusTables::F.goods.name());
        rows.clear();
        for c in count_rows(ctx, &basis.doc, &store)? {
            if !c.diff_sale.is_positive() {
                continue;
            }
            let mut r = Row::new();
            if let Some(item) = c.item {
                // saturate: an item no offset took keeps its whole surplus
                let qty = left.get().get(&item).copied().unwrap_or(c.diff_qty);
                if !qty.is_positive() {
                    continue;
                }
                r.write(f.item, item);
                r.write(f.qty, qty);
            } else {
                r.write(f.sale, c.diff_sale);
            }
            rows.push(r);
        }
        Ok(left.map(|_| ()))
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailSurplusType)
        .place(crate::model::MODULE, 70)
        .typed::<RetailSurplus>()
        .invariants()
        .based_on::<RetailInventory>();
}

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_surplus_act::SurplusAct);
}
