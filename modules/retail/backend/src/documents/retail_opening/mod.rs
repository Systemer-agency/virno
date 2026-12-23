//! «Введення залишків роздробу» (`retail.opening`): opening balances of a store at sale prices.
//!
//! Per row: Dt 282 [item, store] Ct 00 for the sale value (with the quantity in an itemised store);
//! Dt 00 Ct 285 [store, item?] for the markup = sale − cost. `retail.stock` + (qty, sale); the
//! price goes to `retail.prices`. The sale value cannot be below cost: a price below cost must
//! first be written down (946, П(С)БО 9 п. 25, 28).

/// Print forms of the document.
pub mod print {
    pub mod retail_opening_list;
}

use engine::acc;
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants};
use engine::typed::{DocFields, DocTables, DocTotals, FieldSet, Ref, TypedRow};

use super::common::{
    GOODS_LABEL, check_store_item, path, row_msg, s282, s285, store_for_recalc,
    store_for_validation, store_of, with_qty_282,
};
use super::fields::{AT_COST_STORE, SalePriceStoreField, store_item};
use crate::model::policy::RetailPolicy;
use crate::registers::{RetailStockRecord, price_write, stock_movement};

engine::document_kind!(
    /// «Введення залишків роздробу».
    pub RetailOpening = "retail.opening"
);
engine::typed_document!(
    RetailOpening => header = RetailOpeningHeader, tables = RetailOpeningTables, totals = RetailOpeningTotals
);

/// Code of the document type.
pub const RETAIL_OPENING: &str = <RetailOpening as engine::typed::Kind>::CODE;

/// The header: the store.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct RetailOpeningHeader {
    #[field(flatten)]
    pub store: SalePriceStoreField,
}

/// The table parts: the goods of the store.
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct RetailOpeningTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<OpeningLine>,
}

/// A goods row: the balance at the sale price and its cost.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct OpeningLine {
    #[field(
        label = "Номенклатура",
        meta = store_item,
        hint = "Для магазину без обліку за номенклатурою (НТТ) не заповнюється"
    )]
    pub item: Option<Ref<Item>>,
    #[field(label = "Кількість", default)]
    pub qty: Qty,
    #[field(label = "Роздрібна ціна", default)]
    pub price: Price,
    #[field(
        label = "Продажна вартість",
        hint = "Кількість × ціна; для НТТ вводиться сумою",
        default
    )]
    pub sale: Amount,
    #[field(label = "Собівартість")]
    pub cost: Amount,
    #[field(label = "Торгова націнка", read_only, default)]
    pub markup: Amount,
}

/// The totals (`fill`; not shown under the form).
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct RetailOpeningTotals {
    #[field(no_meta)]
    pub sale: Amount,
    #[field(no_meta)]
    pub cost: Amount,
    #[field(no_meta)]
    pub markup: Amount,
    #[field(no_meta)]
    pub total: Amount,
}

pub struct RetailOpeningType;

impl DocumentType for RetailOpeningType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            RETAIL_OPENING,
            "Введення залишків роздробу",
            "Введення залишків роздробу",
        )
        .total_labels(&[
            ("sale", "У цінах продажу"),
            ("cost", "Собівартість"),
            ("markup", "Торгова націнка"),
            engine::meta::total_labels::TOTAL,
        ])
        .moves(&[RetailStockRecord::CODE])
        .number_prefix("ВЗР-")
        .header_of::<RetailOpeningHeader>()
        .tables_of::<RetailOpeningTables>()
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
        // check on save reports a malformed field
        let h = RetailOpeningHeader::read_draft(&doc.header).value;
        let itemised = store_for_recalc(ctx, doc, h.store.store)?.is_none_or(|s| s.item_accounting);
        let f = OpeningLine::F;
        let (mut sale_total, mut cost_total) = (Amount::ZERO, Amount::ZERO);
        for row in doc.rows_mut(RetailOpeningTables::F.goods.name()) {
            // saturate(input): `fill` reads a form, a card or a draft before it is saved; the generic
            // check on save reports a malformed field
            let l = OpeningLine::read_draft(row).value;
            let sale = if itemised {
                // saturate: a blank price or quantity of a draft counts as zero in the
                // recalculation, as the form shows it
                let sale = l.price.unwrap_or_default() * l.qty.unwrap_or_default();
                row.write(f.sale, sale);
                sale
            } else {
                // saturate: a blank sales value of a draft is zero, as the form shows it
                l.sale.unwrap_or_default()
            };
            // saturate: a blank cost of a draft is zero, as the form shows it
            let cost = l.cost.unwrap_or_default();
            row.write(f.markup, sale - cost);
            sale_total += sale;
            cost_total += cost;
        }
        let t = RetailOpeningTotals::F;
        doc.totals.write(t.sale, sale_total);
        doc.totals.write(t.cost, cost_total);
        doc.totals.write(t.markup, sale_total - cost_total);
        doc.totals.write(t.total, sale_total);
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = RetailOpeningHeader::read(&doc.header)?;
        let store = store_of(ctx, doc, h.store.store)?;
        let policy = RetailPolicy::for_org(ctx, &doc.org, doc.date)?;
        let content = format!("Введення залишків роздробу {}, {}", doc.number, store.name);
        let mut set = MovementSet::new();
        for row in doc.table(RetailOpeningTables::F.goods)? {
            let item = row.item.filter(|_| store.item_accounting);
            let qty = if store.item_accounting {
                row.qty
            } else {
                Qty::ZERO
            };
            let sale = row.sale;
            let markup = sale - row.cost;
            // Інструкція № 291: the opening balances go through the auxiliary account 00
            set.entry(with_qty_282(
                acc::entry(s282(&store, item), acc::OPENING_BALANCES.side(), sale)
                    .content(content.clone()),
                &store,
                qty,
                true,
            ));
            set.entry(
                acc::entry(
                    acc::OPENING_BALANCES.side(),
                    s285(&store, &policy, item),
                    markup,
                )
                .content(format!("Торгова націнка залишку, {}", doc.number)),
            );
            set.movement(stock_movement(store.warehouse, item, 1, qty, sale));
            if let Some(item) = item {
                set.info(price_write(doc, store.warehouse, item, row.price, doc.seq));
            }
        }
        Ok(set)
    }
}

/// The invariants of «Введення залишків роздробу» (`engine::typed::DocInvariants`): the store keeps
/// goods at sale prices; the rows (an item, a quantity and a price, or the sale value for an
/// amount-only store); the cost does not exceed the sale value.
impl DocInvariants for RetailOpening {
    type Reading = DocDraft<RetailOpening>;

    fn check_reads(
        draft: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        draft.strict_problems()?;
        let doc = &draft.doc;
        let h = &draft.header;
        let store = store_for_validation(ctx, doc, h.store.store, errors)?;
        // The same rule as the field's picker (`fields::sale_price_store`): a store at cost keeps
        // its goods on 281, and its balances are entered by «Введення залишків».
        if let Some(s) = &store
            && !s.at_sale_prices
        {
            errors.push(FieldError::new(
                super::common::store_field_name(),
                AT_COST_STORE.replace("{value}", &s.name),
            ));
        }
        let itemised = store.as_ref().is_none_or(|s| s.item_accounting);
        let goods = RetailOpeningTables::F.goods;
        let rows = &draft.tables.goods;
        if rows.is_empty() {
            errors.push(FieldError::new(
                goods.name(),
                "Додайте хоча б один рядок товарів",
            ));
        }
        let f = OpeningLine::F;
        let at = |i: usize, field: &str| path(goods, i, field);
        let msg = |i: usize| move |m: &str| row_msg(GOODS_LABEL, i, m);
        for (i, row) in rows.iter().enumerate() {
            if itemised {
                match row.item {
                    Some(item) => {
                        check_store_item(ctx, item, at(i, f.item.name()), msg(i), errors)?
                    }
                    None => errors.push(FieldError::new(
                        at(i, f.item.name()),
                        row_msg(GOODS_LABEL, i, "не заповнено поле «Номенклатура»"),
                    )),
                }
                // saturate: a blank quantity is zero here and rejected just below as not positive
                if !row.qty.unwrap_or_default().is_positive() {
                    errors.push(FieldError::new(
                        at(i, f.qty.name()),
                        row_msg(GOODS_LABEL, i, "кількість має бути більшою за нуль"),
                    ));
                }
                // saturate: a blank price is zero here and rejected just below as not positive
                if !row.price.unwrap_or_default().is_positive() {
                    errors.push(FieldError::new(
                        at(i, f.price.name()),
                        row_msg(GOODS_LABEL, i, "роздрібна ціна має бути більшою за нуль"),
                    ));
                }
            // saturate: a blank sales value is zero here and rejected just below as not positive
            } else if !row.sale.unwrap_or_default().is_positive() {
                errors.push(FieldError::new(
                    at(i, f.sale.name()),
                    row_msg(GOODS_LABEL, i, "продажна вартість має бути більшою за нуль"),
                ));
            }
            // saturate: a blank cost is zero: goods received at no cost have the whole sales value
            // as markup (checked below)
            let cost = row.cost.unwrap_or_default();
            // saturate: a blank sales value is rejected above; zero here
            let sale = row.sale.unwrap_or_default();
            if cost.is_negative() {
                errors.push(FieldError::new(
                    at(i, f.cost.name()),
                    row_msg(GOODS_LABEL, i, "собівартість не може бути від'ємною"),
                ));
            } else if sale < cost {
                // П(С)БО 9 п. 25, 28: goods are not carried above their net realisable value
                errors.push(FieldError::new(
                    at(i, f.cost.name()),
                    row_msg(
                        GOODS_LABEL,
                        i,
                        "Продажна вартість нижча за собівартість: спершу відобразіть уцінку (946)",
                    ),
                ));
            }
        }
        Ok(())
    }
}

/// Registers the document type.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(RetailOpeningType)
        .place(crate::model::MODULE, 5)
        // «Введення залишків роздробу» is an opening: Дт 282 Кт 00 (a store's stock at sale value)
        // and Дт 00 Кт 285 (its markup), against the auxiliary account 00 of opening balances.
        .legal_path(engine::invariants::OPENING_ACCOUNT_ONLY_OPENING_DOCS)
        .typed::<RetailOpening>()
        .invariants()
        // An opening is a manual entry, so it is excluded from the «Роздріб» bricks and granted by
        // `manual_entries`.
        .restricted();
    m.contribute::<engine::access::Grants>(OPENING_TO_MANUAL_ENTRIES);
}

/// Grants every action of «Введення залишків роздрібу» through the core brick «Ручні операції й
/// введення залишків».
const OPENING_TO_MANUAL_ENTRIES: engine::access::Grant = engine::access::Grant::into_brick(
    engine::access::bricks::MANUAL_ENTRIES,
    &[engine::access::Part::doc::<RetailOpening>(
        engine::access::Level::Work,
    )],
);

/// Registers the print forms of the document.
pub(super) fn register_print_forms(m: &mut ModuleBuilder<'_>) {
    m.print_form(print::retail_opening_list::OpeningList);
}
