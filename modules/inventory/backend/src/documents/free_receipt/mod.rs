//! «Безоплатне отримання запасів» (`inventory.free_receipt`): goods, materials or products received
//! from another person free of charge (a gift, or bonus goods of a supplier, handled this way
//! temporarily while the question is open) and taken into stock at their fair value.
//!
//! * Дт <the stock account of the item> [номенклатура; склад] Кт 718 [стаття доходів] at the fair
//!   value of the rows (НП(С)БО 9 п. 12: «Первісною вартістю запасів, одержаних підприємством
//!   безоплатно, визнається їх справедлива вартість»; Інструкція № 291, субрах. 718 «доходи від
//!   безоплатно одержаних оборотних активів»; НП(С)БО 15 п. 5: income from the increase of the
//!   asset), and a `stock` receipt that opens a FIFO batch of this document;
//! * no settlements with the donor (an additional party) and no VAT: a free receipt gives no tax
//!   credit (ПКУ п. 198.3, 198.6; the donor's tax invoice of type 15 «отримувачу (покупцю) не
//!   надається», Порядок № 1307 п. 15).
//!
//! A receipt from a supplier at a price of 0,00 (`trade.purchase_receipt`) is rejected with a hint
//! to use this document: stock at 0,00 contradicts НП(С)БО 9 п. 8, 9, 12. The accountant sets the
//! fair value: by НП(С)БО 19 додаток п. 3, goods are valued at their sale price less the costs of
//! the sale and the margin, and materials at their replacement cost.

/// Print forms of the document.
pub mod print {
    pub mod free_receipt_act;
}

use crate::rules::notices::InventoryNotice;
use engine::acc;
use engine::core_catalogs::{IncomeItem, IncomeItemData};
use engine::document::Phase;
use engine::kinds::{Counterparty, Item, Warehouse};
use engine::notice::Notice;
use engine::prelude::*;
use engine::stock::MovesStock;
use engine::stock::StockMove;
use engine::stock::register::StockRecord;
use engine::typed::{
    DocDraft, DocFields, DocInvariants, DocTables, DocTotals, FieldSet, Kind, Ref, TableSet,
    TypedRow,
};

use super::common::{GOODS_LABEL, GoodsRow, check_goods_rows, stock_item};
use crate::model::accounts::{StockAccounts, refuse_sale_store};

engine::document_kind!(
    /// «Безоплатне отримання запасів».
    pub FreeReceipt = "inventory.free_receipt"
);
engine::typed_document!(
    FreeReceipt => header = FreeReceiptHeader, tables = FreeReceiptTables, totals = FreeReceiptTotals
);

/// The header of «Безоплатне отримання запасів».
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FreeReceiptHeader {
    #[field(label = "Склад")]
    pub warehouse: Ref<Warehouse>,
    /// The donor: an additional party (no settlements).
    #[field(
        label = "Дарувальник",
        party(role = crate::model::roles::DONOR, extra)
    )]
    pub donor: Ref<Counterparty>,
    /// The income item of the receipt (Кт 718; «Безоплатно отримані запаси» by default).
    #[field(
        label = "Стаття доходів",
        meta = income_item_of_718,
        hint = "Стаття рахунку 718 «Дохід від безоплатно одержаних оборотних активів»",
        derived(super::derived::FREE_RECEIPT_INCOME_ITEM, &["org"])
    )]
    pub income_item: Ref<IncomeItem>,
    #[field(
        label = "Підтвердний документ",
        hint = "Договір дарування, накладна чи акт дарувальника, умови акції постачальника"
    )]
    pub supporting_document: Option<String>,
}

/// A goods row: the item, its quantity and its fair value per unit.
#[derive(DocFields, Debug, Clone, PartialEq)]
pub struct FreeReceiptLine {
    #[field(label = "Номенклатура", meta = stock_item)]
    pub item: Ref<Item>,
    #[field(label = "Кількість")]
    pub qty: Qty,
    #[field(
        label = "Справедлива вартість",
        hint = "Вартість одиниці, за якою її можна продати за звичайних умов (НП(С)БО 9 п. 12, НП(С)БО 19): товари — ціна продажу без витрат на збут і націнки, матеріали — відновлювальна вартість"
    )]
    pub fair_value: Price,
    #[field(label = "Сума", read_only)]
    pub amount: Option<Amount>,
}

/// The table parts of «Безоплатне отримання запасів».
#[derive(DocTables, Debug, Clone, PartialEq)]
pub struct FreeReceiptTables {
    #[table(label = GOODS_LABEL)]
    pub goods: Vec<FreeReceiptLine>,
}

/// The totals: the fair value of the rows.
#[derive(DocTotals, Debug, Clone, PartialEq)]
pub struct FreeReceiptTotals {
    #[field(no_meta)]
    pub total: Option<Amount>,
}

/// The choice of «Стаття доходів» offers the items of 718; an item of another
/// account is refused at the save: stock received free is the income of 718 (Інструкція № 291).
fn income_item_of_718(f: FieldMeta) -> FieldMeta {
    f.choice(
        ChoiceParam::values(
            IncomeItemData::F.account.name(),
            &[acc::DONATED_CURRENT_ASSETS_INCOME.code()],
        ).message(
            "Стаття «{value}» — рахунку {actual}; безоплатно отримані запаси — дохід рахунку 718 (Інструкція № 291)",
        ),
    )
}

/// The warning for a receipt with no confirming document.
pub const NO_DOCUMENT_WARNING: &str = "Не вказано підтвердний документ (договір дарування, накладна чи акт дарувальника, умови акції постачальника): це підстава запису (ч. 1 ст. 9 Закону № 996-XIV)";

/// The warning of a payer of the single tax (п. 292.3 ПКУ; the program does not add the value to
/// the income of the single tax).
pub const SINGLE_TAX_INCOME_WARNING: &str = "Організація — платник єдиного податку: вартість безоплатно отриманих товарів включається до доходу звітного періоду (п. 292.3 ПКУ). Програма сама її до доходу єдиного податку не додає — врахуйте її в декларації";

/// «Безоплатне отримання запасів».
pub struct FreeReceiptType;

/// The account on the card of an income item, or none if the card has no account.
fn income_account(
    ctx: &dyn PostingReads,
    item: Ref<IncomeItem>,
) -> Result<Option<engine::typed::Account>> {
    let Some(card) = ctx.catalog_item_opt(&item.id())? else {
        return Ok(None);
    };
    // A card without an account leaves 718 of the document; a malformed account is an error.
    card.data.read(IncomeItemData::F.account)
}

impl DocumentType for FreeReceiptType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            FreeReceipt::CODE,
            "Безоплатне отримання запасів",
            "Безоплатні отримання запасів",
        )
        .total_labels(&[engine::meta::total_labels::TOTAL])
        .moves(&[StockRecord::CODE])
        .number_prefix("БО-")
        .printable()
        .header_of::<FreeReceiptHeader>()
        .tables_of::<FreeReceiptTables>()
    }

    fn fill(&self, _ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let l = FreeReceiptLine::F;
        let mut total = Amount::ZERO;
        let rows = doc
            .tables
            .entry(FreeReceiptTables::F.goods.name().to_string())
            .or_default();
        for row in rows.iter_mut() {
            // saturate: a blank price of a draft is zero, which the invariants reject
            let price = row.read(l.fair_value)?.unwrap_or_default();
            // saturate: a blank quantity of a draft is zero, which the invariants reject
            let qty = row.read(l.qty)?.unwrap_or_default();
            let amount = price * qty;
            row.write(l.amount, amount);
            total += amount;
        }
        doc.totals.write(FreeReceiptTotals::F.total, total);
        Ok(())
    }

    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Edit => {}
            Phase::Commit | Phase::Withdraw => return Ok(()),
        }
        let f = FreeReceiptHeader::F;
        if doc.header.blank_at(f.supporting_document)
            && !doc.rows(FreeReceiptTables::F.goods.name()).is_empty()
        {
            out.notice(
                Notice::new(InventoryNotice::FreeReceiptNoDocument, NO_DOCUMENT_WARNING)
                    .at(f.supporting_document.name()),
            );
        }
        // п. 292.3 ПКУ: the value of goods received free of charge is income of a single tax payer
        // of groups 1–3, but the program does not add it to the income in the declaration. Group 4
        // pays on its land (ст. 292-1 ПКУ), so there is no income to add.
        let income_payer = match ctx.tax_profile(&doc.org, doc.date)?.tax_system {
            engine::TaxSystem::SingleTax { group } => (1..=3).contains(&group),
            engine::TaxSystem::General => false,
        };
        if income_payer && !doc.rows(FreeReceiptTables::F.goods.name()).is_empty() {
            out.notice(
                Notice::new(
                    InventoryNotice::FreeReceiptSingleTaxIncome,
                    SINGLE_TAX_INCOME_WARNING,
                )
                .at(FreeReceiptTables::F.goods.name()),
            );
        }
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
            && let Some(warehouse) = doc.header.read(FreeReceiptHeader::F.warehouse)?
        {
            out.notices(engine::stock::negative_cover_row_warnings(
                ctx,
                doc,
                (
                    FreeReceiptTables::F.goods.name(),
                    FreeReceiptLine::F.item.name(),
                ),
                "Товари",
                warehouse.id(),
            )?);
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        let h = FreeReceiptHeader::read(&doc.header)?;
        let goods = FreeReceiptTables::read(&doc.tables)?.goods;
        let warehouse = h.warehouse.id();
        let fifo = ctx.policy()?.inventory_method == InventoryMethod::Fifo;
        let content = format!(
            "Безоплатне отримання запасів {}: {}",
            doc.number,
            ctx.repr(&h.donor.id().to_string())?
        );
        let stock = StockAccounts::for_posting(ctx)?;
        let chart = ctx.chart()?;
        // 718 or the sub-account of it the income item names (the invariants refuse another)
        let income = match income_account(ctx, h.income_item)? {
            Some(a) if chart.is_under(a.code(), acc::DONATED_CURRENT_ASSETS_INCOME.code()) => a,
            Some(_) | None => acc::DONATED_CURRENT_ASSETS_INCOME.account(),
        };
        let mut set = MovementSet::new();
        for row in goods {
            let item = row.item.id();
            let qty = row.qty;
            let amount = row.fair_value * qty;
            set.movement(
                StockMove::typed(1, Some(h.warehouse), Some(row.item))
                    .batch_opt(fifo.then_some(doc.id))
                    .qty(qty)
                    .amount(amount)
                    .movement(),
            );
            set.entry(
                GlEntry::between(stock.of(ctx, &item)?.into_account(), income.clone(), amount)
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
    m.document(FreeReceiptType)
        .print(print::free_receipt_act::FreeReceiptAct)
        .moves_stock()
        .typed::<FreeReceipt>()
        .invariants();
}

/// Invariants of «Безоплатне отримання запасів»: goods rows at a fair value above zero (stock at
/// 0,00 contradicts НП(С)БО 9 п. 12), a warehouse that is not a shop at sale prices, and an income
/// item of 718.
impl DocInvariants for FreeReceipt {
    type Reading = DocDraft<FreeReceipt>;

    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        doc.strict_problems()?;
        let goods = FreeReceiptTables::F.goods;
        let rows = &doc.tables.goods;
        let l = FreeReceiptLine::F;
        let goods_rows: Vec<GoodsRow> = rows
            .iter()
            .map(|r| GoodsRow {
                item: r.item,
                // saturate: a blank quantity is zero, which the row check rejects
                qty: r.qty.unwrap_or_default(),
            })
            .collect();
        check_goods_rows(ctx, goods, (l.item, l.qty), &goods_rows, errors)?;
        let f = FreeReceiptHeader::F;
        refuse_sale_store(ctx, &doc.doc.org, f.warehouse, doc.header.warehouse, errors)?;
        for (i, row) in rows.iter().enumerate() {
            // saturate: a blank price is no fair value
            if !row.fair_value.unwrap_or_default().is_positive() {
                errors.push(goods.row_error(
                    i,
                    l.fair_value,
                    "справедлива вартість має бути більшою за нуль (НП(С)БО 9 п. 12)",
                ));
            }
        }
        Ok(())
    }
}
