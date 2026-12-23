//! «Коригування надходження» (`trade.purchase_adjustment`): a change, agreed with the supplier
//! after the goods came, of the price of the goods of a posted receipt: a discount (a decrease) or
//! a price rise.
//!
//! **Basis.** НП(С)БО 9 п. 9: the first cost of the stock is what is paid to the supplier «за
//! вирахуванням непрямих податків та знижок, наданих постачальником (продавцем)» (ред. наказу
//! Мінфіну № 320, from 01.01.2023; before it «суми, що сплачуються згідно з договором», which gives
//! the same numbers, so there is no switch); п. 16 requires one method for the issues, so the
//! change is split between the goods still in stock and the goods gone, by the method of the policy
//! ([`split`]). ПКУ пп. «б» пп. 192.1.1, п. 192.1 абз. 5: the buyer lowers the tax credit by the
//! adjustment he registers himself («Вхідний розрахунок коригування» на підставі this document,
//! `vat`).
//!
//! **The goods already gone** follow the principle «the change of the price follows the cost»: the
//! change corrects the item the cost went to. For goods sold in the year of the adjustment it is a
//! red storno of the cost of sales; for goods issued otherwise in that year, a storno of the
//! account of the issue (a write-off: 92, 93, 949; production: 23; НП(С)БО 9 п. 9 books transport
//! costs the same way, by analogy). Goods transferred to another warehouse are still stock, the
//! stock of that warehouse (Кт 281 of it, and what was sold or written off there follows that
//! issue). Goods gone in an earlier year go to other operating income 719 (expenses 949 for a
//! rise), as does an issue whose account a register keeps (a return to the supplier), with a
//! warning. Other operating income for the goods sold in the year (`OTHER_INCOME`, a retired
//! option) is not recognised («а не визнання іншого операційного доходу»).
//!
//! **Limits** (the errors of [`commit_errors`]): a contract in a foreign currency is rejected (the
//! exchange differences need a separate decision), and so is a receipt into a shop at sale prices
//! (its value is changed by «Переоцінка» of «Роздріб»).

pub mod model;
mod posting;
pub mod split;

pub mod print {
    pub mod adjustment_note;
}

use chrono::Datelike;
use engine::document::Phase;
use engine::format;
use engine::prelude::*;
use engine::typed::{DocDraft, FieldSet, FromBasis, Link, Remainder, Taken, TypedRow};
use engine::vat::VatRate;

use super::codes::{PURCHASE_ADJUSTMENT, PURCHASE_RECEIPT};
use super::common::{
    VatMode, compute_line, counterparty_vat_payer, doc_vat_mode, effective_rate_of,
};
use super::model::LineFields;
use super::purchase_receipt::{PurchaseReceipt, ReceiptGoodsRow};
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{
    AdjustmentRow, PriceChange, PurchaseAdjustment, PurchaseAdjustmentHeader,
    PurchaseAdjustmentTables, PurchaseAdjustmentTotals,
};

pub(super) const H: <PurchaseAdjustmentHeader as FieldSet>::Ids = PurchaseAdjustmentHeader::F;
pub(super) const R: <AdjustmentRow as FieldSet>::Ids = AdjustmentRow::F;
const GOODS: &str = "goods";

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(PurchaseAdjustmentType)
        .legal_paths(legal::DEAL)
        .moves_stock()
        .typed::<PurchaseAdjustment>()
        .based_on::<PurchaseReceipt>();
}

/// «Коригування надходження» на підставі «Надходження»: the supplier, the contract, the warehouse
/// and the goods of the receipt, each with its price as the new one to change.
impl FromBasis<PurchaseReceipt> for PurchaseAdjustment {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let b = &basis.header;
        if let Some(cp) = b.counterparty {
            doc.header.write(H.counterparty, cp);
        }
        if let Some(c) = b.contract {
            doc.header.write(H.contract, c);
        }
        if let Some(w) = b.warehouse {
            doc.header.write(H.warehouse, w);
        }
        doc.header.write(H.receipt, Link::new(basis.doc.id));
        // The kind: «Зменшення ціни», the `default_value` of the field `doc.new` put.
        let rows: Vec<Row> = basis
            .tables
            .goods
            .iter()
            .filter_map(|r| {
                let (item, qty, price) = (r.item?, r.line.qty?, r.line.price?);
                let mut row = Row::new();
                row.write(R.item, item);
                row.write(R.qty, qty);
                row.write(R.new_price, price);
                Some(row)
            })
            .collect();
        *doc.rows_mut(GOODS) = rows;
        Ok(taken.whole())
    }
}

/// The adjustment increases the price.
pub(super) fn is_increase(doc: &Document) -> Result<bool> {
    Ok(doc.header.read(H.kind)? == Some(PriceChange::Increase))
}

/// The receipt of the adjustment.
pub(super) fn receipt_of(ctx: &dyn PostingReads, doc: &Document) -> Result<Document> {
    let id = doc.header.read_req(H.receipt)?.id();
    ctx.document(&id)
}

/// Whether the tax credit changes with the price (the VAT entry and the VAT events): the
/// organization is a VAT payer on the date, and the supplier is not known to be a non-payer
/// (п. 198.6 ПКУ: a supplier who is not a payer issues no tax invoice).
pub(super) fn vat_events_apply(ctx: &dyn PostingReads, doc: &Document) -> Result<bool> {
    Ok(ctx.is_vat_payer(&doc.org, doc.date)? && counterparty_vat_payer(ctx, doc)? != Some(false))
}

/// A row of the receipt: its price and the code of its VAT rate under the mode of the receipt.
struct ReceiptRow {
    qty: Qty,
    price: Price,
    rate: String,
}

/// The receipt's rows of `item`: the first one gives the price and the rate, and the quantity is
/// that of all of them.
fn receipt_row(
    ctx: &dyn engine::BoundedReads,
    receipt: &Document,
    item: Id,
) -> Result<Option<ReceiptRow>> {
    let mode = doc_vat_mode(ctx, receipt)?;
    let mut out: Option<ReceiptRow> = None;
    for row in receipt.rows(GOODS) {
        if row.read(ReceiptGoodsRow::F.item)?.map(|i| i.id()) != Some(item) {
            continue;
        }
        // The receipt is posted, so every row has its quantity and price.
        let qty = row.read_req(LineFields::F.qty)?;
        match out.as_mut() {
            Some(r) => r.qty += qty,
            None => {
                out = Some(ReceiptRow {
                    qty,
                    price: row.read_req(LineFields::F.price)?,
                    rate: effective_rate_of(row.read(LineFields::F.vat_rate)?, mode),
                });
            }
        }
    }
    Ok(out)
}

/// The VAT rate code of `item` in the receipt.
pub(super) fn row_rate(
    ctx: &dyn engine::BoundedReads,
    receipt: &Document,
    item: Id,
) -> Result<String> {
    Ok(receipt_row(ctx, receipt, item)?
        .map(|r| r.rate)
        .unwrap_or_else(|| VatRate::Twenty.code().to_string()))
}

/// The price of `item` before the adjustment: the price of the receipt, or the new price of the
/// last posted adjustment of the same receipt before this one (a second adjustment changes the
/// already changed price).
fn price_before(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    receipt: &Document,
    item: Id,
) -> Result<Option<Price>> {
    let Some(base) = receipt_row(ctx, receipt, item)? else {
        return Ok(None);
    };
    let mut price = base.price;
    // Reads the posted adjustments of the receipt from the link index (bounded), in the order of
    // the books; a posted document is never marked for deletion.
    for other in ctx.documents_referring(&receipt.id, PURCHASE_ADJUSTMENT, H.receipt.name())? {
        if other.status != DocStatus::Posted || other.org != doc.org {
            continue;
        }
        if other.id == doc.id || (other.date, other.seq) >= (doc.date, doc.seq) {
            continue;
        }
        for row in other.rows(GOODS) {
            if row.read(R.item)?.map(|i| i.id()) == Some(item)
                && let Some(p) = row.read(R.new_price)?
            {
                price = p;
            }
        }
    }
    Ok(Some(price))
}

/// «Коригування надходження» — see the module documentation.
pub struct PurchaseAdjustmentType;

impl DocumentType for PurchaseAdjustmentType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            PURCHASE_ADJUSTMENT,
            "Коригування надходження",
            "Коригування надходжень",
        )
        .total_labels(&engine::meta::total_labels::WITH_VAT)
        .moves(&["stock", "settlements", "vat_events"])
        .capability(Cap::SupplyPriceChange(engine::settlements::Side::Supplier))
        .capability(Cap::VatSide(engine::caps::VatSide::SUPPLIER))
        .number_prefix("КН-")
        .printable()
        .based_on(&[PURCHASE_RECEIPT])
        // An adjustment changes the deal price of its receipt.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        // The adjustment changes the price of the goods the receipt brought: not before them.
        .base_date(
            BaseDate::consumes("змінюють ціну товарів, отриманих цим надходженням")
                .field("receipt")
                .message("Документ «{base}» пізніший за дату коригування {date}. Оберіть документ надходження не пізніше {date} або змініть дату коригування."),
        )
        // The price change applies to that very supply: of its supplier under its contract.
        .base_side(
            BaseSide::header(H.counterparty)
                .fixed()
                .message("Коригування введено на підставі «{base}», де постачальник — «{expected}»: воно змінює ціну саме цієї поставки, а не «{value}»"),
        )
        .base_side(
            BaseSide::header(H.contract)
                .fixed()
                .message("Коригування має бути за тим самим договором, що й {base}: «{expected}», а не «{value}»"),
        )
        .header_of::<PurchaseAdjustmentHeader>()
        .facet("Підстава", &[H.receipt.name(), H.supplier_number.name(), H.supplier_date.name()])
        .tables_of::<PurchaseAdjustmentTables>()
        .totals_of::<PurchaseAdjustmentTotals>()
    }

    /// Fills the price before (from the receipt or from its last adjustment) and, for each row, the
    /// change without VAT, its VAT and total by the VAT mode of the receipt (negative for a
    /// decrease). The totals are the sizes of the change (the journal shows a decrease with «−»).
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let receipt = match doc.header.read(H.receipt)? {
            Some(r) => ctx.document_opt(&r.id())?,
            None => None,
        };
        let mode = match &receipt {
            Some(r) => doc_vat_mode(ctx, r)?,
            None => VatMode::Excluded,
        };
        let snapshot = doc.clone();
        // The percent of a rate code comes from the `vat_rates` norm on the date of the adjustment.
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let (mut amount, mut vat, mut total) = (Amount::ZERO, Amount::ZERO, Amount::ZERO);
        for row in doc.rows_mut(GOODS).iter_mut() {
            let (Some(receipt), Some(item)) = (&receipt, row.read(R.item)?) else {
                continue;
            };
            let Some(old) = price_before(ctx, &snapshot, receipt, item.id())? else {
                continue;
            };
            row.write(R.old_price, old);
            let rate = row_rate(ctx, receipt, item.id())?;
            // A draft row without its quantity or new price has no change yet.
            let (Some(qty), Some(new)) = (row.read(R.qty)?, row.read(R.new_price)?) else {
                continue;
            };
            let (before, after) = (
                compute_line(&rates, qty, old, &rate, mode),
                compute_line(&rates, qty, new, &rate, mode),
            );
            let net = after.net() - before.net();
            let v = after.vat - before.vat;
            row.write(R.amount, net);
            row.write(R.vat, v);
            row.write(R.total, net + v);
            amount += net;
            vat += v;
            total += net + v;
        }
        let t = PurchaseAdjustmentTotals::F;
        doc.totals.write(t.amount, amount.abs());
        doc.totals.write(t.vat, vat.abs());
        doc.totals.write(t.total, total.abs());
        Ok(())
    }

    /// On [`Phase::Commit`] checks the limits and the rows against the receipt and its earlier
    /// adjustments ([`commit_errors`]) before the movements are written. The goods gone in an
    /// earlier year or by an issue that is not a sale ([`posting_warnings`]) give warnings of the
    /// posting (they follow the batch through other documents).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Commit if out.shows_warnings() => posting_warnings(ctx, doc, out),
            Phase::Commit => commit_errors(ctx, doc, out),
            Phase::Edit | Phase::Withdraw => Ok(()),
        }
    }

    /// A decrease shows its total with «−» in the journal.
    fn journal_sign(&self, doc: &Document) -> Result<i32> {
        Ok(if is_increase(doc)? { 1 } else { -1 })
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The errors that refuse the adjustment: the limits of the type and the rows against the receipt.
fn commit_errors(ctx: &dyn PostingReads, doc: &Document, out: &mut DocChecks) -> Result<()> {
    let Some(receipt_ref) = doc.header.read(H.receipt)? else {
        return Ok(());
    };
    let receipt = ctx.document(&receipt_ref.id())?;
    if let Some(c) = doc.header.read(H.contract)? {
        let card = ctx.catalog_item(&c.id())?;
        if engine::fx::is_foreign(&engine::fx::currency_of(ctx, &card)?) {
            out.error(H.contract.error(
                "Коригування надходження за договором у валюті поки не підтримується (курсові різниці — окреме рішення)",
            ));
        }
    }
    if let Some(w) = doc.header.read(H.warehouse)?
        && crate::ports::retail_pricing::sale_store(ctx, &doc.org, &w)?.is_some()
    {
        out.error(H.warehouse.error(
            "Коригування надходження в магазин у цінах продажу не підтримується: змініть вартість через «Переоцінку» (модуль «Роздріб») і ручною операцією",
        ));
    }
    let rows = doc.rows(GOODS);
    if rows.is_empty() {
        out.error(super::common::no_rows(
            PurchaseAdjustmentTables::F.goods,
            false,
        ));
    }
    let increase = is_increase(doc)?;
    let t = PurchaseAdjustmentTables::F;
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        let Some(item) = row.read(R.item)? else {
            continue;
        };
        let Some(base) = receipt_row(ctx, &receipt, item.id())? else {
            out.error(t.goods.row_error(
                i,
                R.item,
                format!(
                    "Рядок {n}: товару немає в надходженні «{}»",
                    ctx.repr(&receipt.id.to_string())?
                ),
            ));
            continue;
        };
        let Some(qty) = row.read(R.qty)? else {
            continue;
        };
        if !qty.is_positive() || qty > base.qty {
            out.error(t.goods.row_error(
                i,
                R.qty,
                format!(
                    "Рядок {n}: кількість має бути більшою за нуль і не більшою за кількість у надходженні ({})",
                    format::qty(base.qty)
                ),
            ));
        }
        let (Some(old), Some(new)) = (
            price_before(ctx, doc, &receipt, item.id())?,
            row.read(R.new_price)?,
        ) else {
            continue;
        };
        if new.is_negative() {
            let before = old * qty;
            out.error(t.goods.row_error(
                i,
                R.new_price,
                format!(
                    "Рядок {n}: нова сума не може бути від'ємною (було {}, зміна {})",
                    format::amount(before),
                    format::amount(new * qty - before)
                ),
            ));
        } else if increase && new <= old {
            out.error(t.goods.row_error(
                i,
                R.new_price,
                format!("Рядок {n}: для збільшення ціни нова ціна має бути більшою за ціну до коригування ({})", format::price(old)),
            ));
        } else if !increase && new >= old {
            out.error(t.goods.row_error(
                i,
                R.new_price,
                format!("Рядок {n}: для зменшення ціни нова ціна має бути меншою за ціну до коригування ({})", format::price(old)),
            ));
        }
    }
    Ok(())
}

/// Warnings on posting about goods already gone: in an earlier year (other income, a possible event
/// after the balance date, НП(С)БО 6) and by an issue that is not a sale.
fn posting_warnings(ctx: &dyn PostingReads, doc: &Document, out: &mut DocChecks) -> Result<()> {
    let (Some(receipt_ref), Some(warehouse)) =
        (doc.header.read(H.receipt)?, doc.header.read(H.warehouse)?)
    else {
        return Ok(());
    };
    let Some(receipt) = ctx.document_opt(&receipt_ref.id())? else {
        return Ok(());
    };
    let policy = ctx.policy(&doc.org, doc.date)?;
    let method = policy.inventory_method;
    let registers = engine::register_side::RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    let increase = is_increase(doc)?;
    let (account, side) = if increase {
        ("інші операційні витрати (949)", "збільшення ціни")
    } else {
        ("інші операційні доходи (719)", "знижки")
    };
    let receipt_title = ctx.repr(&receipt.id.to_string())?;
    let t = PurchaseAdjustmentTables::F;
    for (i, row) in doc.rows(GOODS).iter().enumerate() {
        let Some(item) = row.read(R.item)? else {
            continue;
        };
        let (Some(qty), Some(change)) = (row.read(R.qty)?, row.read(R.amount)?) else {
            continue;
        };
        let parts = split::follow(
            ctx, &registers, doc, &receipt, method, warehouse, item, qty, change,
        )?;
        let (mut earlier, mut other) = (Amount::ZERO, Amount::ZERO);
        for p in &parts {
            match p {
                split::Lies::Earlier(a) => earlier += *a,
                split::Lies::Other(a) => other += *a,
                split::Lies::Stock { .. } | split::Lies::Sales(_) | split::Lies::Account { .. } => {
                }
            }
        }
        let name = ctx.repr(&item.id().to_string())?;
        if !earlier.is_zero() {
            let year = doc.date.year() - 1;
            out.notice(Notice::on(TradeNotice::PurchaseAdjustmentEarlierYear, t.goods.row_error(
                i,
                R.amount,
                format!(
                    "Частину товару «{name}» з {receipt_title} продано в попередніх роках: {} {side} віднесено на {account}. Якщо зміну ціни погоджено до затвердження річної звітності за {year} рік і вона стосується поставок {year} року, перевірте, чи не є вона подією після дати балансу (НП(С)БО 6)",
                    format::amount(earlier.abs())
                ),
            )));
        }
        if !other.is_zero() {
            out.notice(Notice::on(TradeNotice::PurchaseAdjustmentOtherIssue, t.goods.row_error(
                i,
                R.amount,
                format!(
                    "Частина товару «{name}» з {receipt_title} вибула не реалізацією й не на витрати (повернення постачальнику, передача на комісію чи в переробку тощо): {} {side} віднесено на {account}, а не на рахунок того вибуття",
                    format::amount(other.abs())
                ),
            )));
        }
    }
    Ok(())
}
