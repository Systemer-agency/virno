//! «Оприбуткування лишків» (`inventory.stock_surplus`): surplus goods are taken into stock at their
//! value: Dt the stock account of the item's kind (281 goods, 201 materials, …) Ct 719 (income
//! item), and a `stock` receipt that opens a FIFO batch of this document. It can be entered «на
//! підставі» an inventory count.

/// Print forms of the document.
pub mod print {
    pub mod surplus_act;
}

use engine::acc;
use engine::core_catalogs::IncomeItem;
use engine::kinds::{Item, Warehouse};

use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::StockMove;
use engine::stock::register::StockRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, FromBasis, Kind, Ref,
    Remainder, TableSet, Taken, TypedRow,
};

use super::common::{GOODS_LABEL, GoodsRow, check_goods_rows, stock_item};
use super::inventory_count::{InventoryCount, count_lines};
use crate::model::accounts::{StockAccounts, refuse_sale_store};

engine::document_kind!(
    /// «Оприбуткування лишків».
    pub StockSurplus = "inventory.stock_surplus"
);
engine::typed_document!(
    StockSurplus => header = StockSurplusHeader, tables = StockSurplusTables, totals = SurplusTotals
);

/// The header of «Оприбуткування лишків».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct StockSurplusHeader {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    /// The income item of the surplus (Ct 719; «Оприбуткування лишків» by default).
    #[field(
        label = "Стаття доходів",
        derived(super::derived::SURPLUS_INCOME_ITEM, &["org"])
    )]
    pub income_item: Ref<IncomeItem>,
}

/// A goods row of a surplus: the item, its quantity and its value per unit. The value is the
/// accounting price, which may be replaced by the net realisable value or the value of possible use
/// (МР № 2 п. 2.14); the fair value of НП(С)БО 9 п. 12 applies to stock received free of charge.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct SurplusLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Ціна",
        hint = "Облікова ціна одиниці; можна замінити чистою вартістю реалізації або оцінкою можливого використання (МР № 2, п. 2.14)"
    )]
    pub price: Price,
    #[field(label = "Сума", read_only)]
    pub amount: Option<Amount>,
}

/// The table parts of «Оприбуткування лишків».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct StockSurplusTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<SurplusLine>,
}

/// The totals of a surplus: the value of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct SurplusTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// «Оприбуткування лишків».
pub struct StockSurplusType;

impl DocumentType for StockSurplusType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            StockSurplus::CODE,
            "Оприбуткування лишків",
            "Оприбуткування лишків")
.total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[StockRecord::CODE])
        .number_prefix("ОП-")
        .printable()
        .based_on_type::<InventoryCount>()
        // The surplus is taken on stock after the count found it.
        .base_date(BaseDate::consumes("оприбутковують надлишок, виявлений цією інвентаризацією"))
        // The same rule applies to the warehouse: a document «на підставі» an inventory count
        // records the results of that count, that is, of its warehouse (the closing check
        // `inventory_*_open` takes it as settling the count, and the print form names the count and
        // its commission). The field is read-only while the count is the base.
        .base_side(
            BaseSide::header(StockSurplusHeader::F.warehouse)
                .fixed()
                .message("Документ введено на підставі «{base}» складу «{expected}»: він відображає надлишки саме цієї інвентаризації, а не складу «{value}»"),
        )
        .header_of::<StockSurplusHeader>()
        .tables_of::<StockSurplusTables>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let l = SurplusLine::F;
        let mut total = Amount::ZERO;
        let rows = doc
            .tables
            .entry(StockSurplusTables::F.goods.name().to_string())
            .or_default();
        for row in rows.iter_mut() {
            // saturate: a blank field of a draft recalculates as zero
            let price = row.read(l.price)?.unwrap_or_default();
            // saturate: a blank quantity of a draft recalculates as zero
            let qty = row.read(l.qty)?.unwrap_or_default();
            let amount = price * qty;
            row.write(l.amount, amount);
            total += amount;
        }
        doc.totals.write(SurplusTotals::F.total, total);
        Ok(())
    }

    /// The warnings under the goods rows that cover a negative balance of their item on the
    /// receiving warehouse (`engine::stock::negative_cover_warnings`).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: engine::document::Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == engine::document::Phase::Commit
            && out.shows_warnings()
            && let Some(warehouse) = doc.header.read(StockSurplusHeader::F.warehouse)?
        {
            out.notices(engine::stock::negative_cover_row_warnings(
                ctx,
                doc,
                (
                    StockSurplusTables::F.goods.name(),
                    SurplusLine::F.item.name(),
                ),
                "Товари",
                warehouse.id(),
            )?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = StockSurplusHeader::read(&doc.header)?;
        let goods = StockSurplusTables::read(&doc.tables)?.goods;
        let warehouse = h.warehouse.id();
        let fifo = ctx.policy()?.inventory_method == InventoryMethod::Fifo;
        let content = format!("Оприбуткування лишків {}", doc.number);
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        let mut set = MovementSet::new();
        for row in goods {
            let item = row.item.id();
            let qty = row.qty;
            let amount = row.price * qty;
            set.movement(
                StockMove::typed(1, Some(h.warehouse), Some(row.item))
                    .batch_opt(fifo.then_some(doc.id))
                    .qty(qty)
                    .amount(amount)
                    .movement(),
            );
            set.entry(
                GlEntry::between(
                    stock.of(ctx, &item)?.into_account(),
                    acc::OTHER_OPERATING_INCOME_ITEMS.account(),
                    amount,
                )
                .dr_by_kind(&chart, [(Item::CODE, item), (Warehouse::CODE, warehouse)])
                .dr_qty(qty)
                .cr_subs([h.income_item.id()])
                .content(content.clone()),
            );
        }
        Ok(set)
    }
}

/// Registers the document type with its print form.
pub(super) fn register(m: &mut ModuleBuilder<'_>) {
    m.document(StockSurplusType)
        .print(print::surplus_act::SurplusAct)
        .moves_stock()
        .typed::<StockSurplus>()
        .invariants()
        .based_on::<InventoryCount>();
}

/// The invariants of «Оприбуткування лишків» (`engine::typed::DocInvariants`): the
/// goods rows at a positive price, the warehouse not a shop at sale prices.
impl DocInvariants for StockSurplus {
    type Reading = DocDraft<StockSurplus>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let goods = StockSurplusTables::F.goods;
        let rows = &doc.tables.goods;
        let l = SurplusLine::F;
        let goods_rows: Vec<GoodsRow> = rows
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero here: `check_goods_rows` reports a quantity that is not positive
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        check_goods_rows(ctx, goods, (l.item, l.qty), &goods_rows, errors)?;
        let f = StockSurplusHeader::F;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse, doc.header.warehouse, errors)?;
        for (i, row) in rows.iter().enumerate() {
            // saturate: a blank price is zero here and is rejected right below as not positive
            if !row.price.unwrap_or_default().is_positive() {
                errors.push(goods.row_error(i, l.price, "ціна має бути більшою за нуль"));
            }
        }
        Ok(())
    }
}

/// «Оприбуткування лишків» на підставі «Інвентаризація товарів»: takes the surpluses of the count:
/// its warehouse and date, and one row per item in surplus at the price of the count.
impl FromBasis<InventoryCount> for StockSurplus {
    fn from_basis(
        count: &DocDraft<InventoryCount>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        // The lines read the count strictly (a count without a warehouse is an error).
        let lines = count_lines(ctx, &count.doc)?;
        let surpluses: Vec<_> = lines.iter().filter(|l| l.diff.is_positive()).collect();
        if surpluses.is_empty() {
            return Err(Error::business(format!(
                "В інвентаризації {} немає надлишків — оприбутковувати нічого",
                count.doc.number
            )));
        }
        let f = StockSurplusHeader::F;
        doc.date = count.doc.date;
        doc.header.write_opt(f.warehouse, count.header.warehouse);
        doc.comment = format!("Надлишки за інвентаризацією {}", count.doc.number);
        let l = SurplusLine::F;
        let rows = doc
            .tables
            .entry(StockSurplusTables::F.goods.name().to_string())
            .or_default();
        rows.clear();
        // What the documents of the count took is no longer a surplus: the offsets of a regrading
        // (Положення № 879, розд. IV п. 5) and the surpluses already posted on it, of any date
        // (otherwise a second «на підставі» would offer the same surpluses).
        let left = taken.rest(|docs| {
            // What the offsets of the regrading and the other posted surpluses took, by item.
            let (_, mut done) = crate::documents::regrading_offset::offsets_in(docs)?;
            for d in docs.iter().filter(|d| d.doc_type == StockSurplus::CODE) {
                for g in d.table_draft(StockSurplusTables::F.goods).strict()? {
                    if let (Some(item), Some(q)) = (g.item, g.qty) {
                        *done.entry(item).or_insert(Qty::ZERO) += q;
                    }
                }
            }
            Ok(surpluses
                .iter()
                .map(|c| {
                    // saturate: an item nothing took has nothing taken
                    let took = done.get(&c.item).copied().unwrap_or(Qty::ZERO);
                    (c.item, c.diff - took, c.price)
                })
                .collect::<Vec<_>>())
        })?;
        for (item, qty, price) in left.get() {
            if !qty.is_positive() {
                continue;
            }
            let mut row = Row::new();
            row.write(l.item, *item);
            row.write(l.qty, *qty);
            row.write(l.price, *price);
            rows.push(row);
        }
        Ok(left.map(|_| ()))
    }
}
