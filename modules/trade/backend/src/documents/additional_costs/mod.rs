//! «Додаткові витрати на придбання» (`trade.additional_costs`): purchase costs that arrive after
//! the goods. Delivery, carriage insurance and forwarding (a supplier of the service), and the duty
//! and import VAT of a correction sheet of a customs declaration (the customs) are split between
//! the goods of one or several receipts and booked into the cost of their batches.
//!
//! **Basis.** НП(С)БО 9 п. 9: the first cost of stock bought for a fee includes «суми ввізного
//! мита» and «транспортно-заготівельні витрати (затрати на заготівлю запасів, оплата тарифів
//! (фрахту) за вантажно-розвантажувальні роботи і транспортування запасів усіма видами транспорту
//! до місця їх використання, включаючи витрати зі страхування ризиків транспортування запасів)» of
//! «тих запасів, яких вони стосуються». Costs that a receipt can no longer carry (its goods sold or
//! issued) follow the goods by the core rule [`engine::stock::batch_split`] (the cost of sales, the
//! account of the issue, the stock of the warehouse the goods went to). The tax credit for the VAT
//! on the services comes from the supplier's registered tax invoice on the first event, which this
//! document writes (ПКУ п. 198.2, 198.6, 201.10); the credit for the VAT on import comes from the
//! declaration (п. 187.8, 198.2, 201.12).
//!
//! **The distribution** ([`Allocation`]): in proportion to the amounts of the received goods
//! (without VAT, in hryvnias, from their own batch movements), to the quantities or to the weights
//! entered in the rows. Each share is rounded to the kopeck, and the last row takes the rest
//! ([`engine::stock::batch_split::allocate`]).
//!
//! **Limits** (the errors of [`commit_errors`]): a contract in a foreign currency is rejected (the
//! exchange differences of the debt need a separate decision), and so is a receipt into a shop at
//! sale prices (its value is changed by «Переоцінка» of «Роздріб»).

mod meta;
pub mod model;
mod posting;

pub mod print {
    pub mod allocation_note;
}

use engine::document::{BasedOnCheck, Phase};
use engine::kinds::{Item, Warehouse};
use engine::prelude::*;
use engine::stock::batch_split::{self, BatchCostSource, BatchCosts};
use engine::typed::{DocDraft, FieldSet, FromBasis, Ref, Remainder, Taken, TypedRow};
use kernel::{Exact, NetAmount, Rounding};

use super::codes::{ADDITIONAL_COSTS, PURCHASE_RECEIPT};
use super::common::counterparty_vat_payer;
use super::purchase_receipt::{PurchaseReceipt, PurchaseReceiptHeader};
use crate::rules::TradeNotice;
use engine::notice::Notice;
pub use model::{
    AdditionalCosts, AdditionalCostsHeader, AdditionalCostsRow, AdditionalCostsTables,
    AdditionalCostsTotals, Allocation, CostKind,
};

pub(super) const H: <AdditionalCostsHeader as FieldSet>::Ids = AdditionalCostsHeader::F;
pub(super) const R: <AdditionalCostsRow as FieldSet>::Ids = AdditionalCostsRow::F;
const GOODS: &str = "goods";

/// Registers the document type and its costs typed to batches (the calculator «Частка ТЗВ
/// вибулих запасів» of the core follows them).
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(AdditionalCostsType)
        .legal_paths(legal::DEAL)
        .moves_stock()
        .typed::<AdditionalCosts>()
        .based_on::<PurchaseReceipt>();
    m.contribute::<BatchCosts>(BatchCostSource {
        doc_type: ADDITIONAL_COSTS,
        rows: posting::batch_cost_rows,
    });
}

/// «Додаткові витрати» entered на підставі «Надходження»: one row per item of the receipt's goods.
/// The supplier of the service is a different party, so the accountant chooses it.
impl FromBasis<PurchaseReceipt> for AdditionalCosts {
    fn from_basis(
        basis: &DocDraft<PurchaseReceipt>,
        taken: &Taken,
        _ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let mut seen = Vec::new();
        let mut rows = Vec::new();
        for r in &basis.tables.goods {
            let Some(item) = r.item else {
                continue;
            };
            if seen.contains(&item.id()) {
                continue;
            }
            seen.push(item.id());
            let mut row = Row::new();
            row.write(R.receipt, engine::typed::Link::new(basis.doc.id));
            row.write(R.item, item);
            rows.push(row);
        }
        *doc.rows_mut(GOODS) = rows;
        Ok(taken.whole())
    }
}

/// The quantity and the amount (hryvnias) that the receipt brought to `(warehouse, item)` as its
/// own batch, from its own `stock` movements. The amount is that of the goods without VAT; the duty
/// of a declaration and other costs are not counted.
fn received(
    ctx: &dyn engine::BoundedReads,
    receipt: &Document,
    warehouse: Ref<Warehouse>,
    item: Ref<Item>,
) -> Result<(Qty, Amount)> {
    let f = engine::stock::register::StockRecord::F;
    let (wh, it, own) = (
        warehouse.to_string(),
        item.to_string(),
        receipt.id.to_string(),
    );
    let (mut qty, mut amount) = (Qty::ZERO, Amount::ZERO);
    for m in ctx.recorder_movements(&receipt.id)?.iter().filter(|m| {
        m.register == engine::stock::STOCK
            && m.sign > 0
            && m.row.dim(f.warehouse.name()) == Some(wh.as_str())
            && m.row.dim(f.item.name()) == Some(it.as_str())
            && m.row.dim(f.batch.name()) == Some(own.as_str())
    }) {
        qty += m.row.qty(f.qty.name())?;
        amount += m.row.amount(f.amount.name())?;
    }
    Ok((qty, amount))
}

/// The kind of the costs. A blank field means its default value, «Послуги» (`default_value` of the
/// field).
pub(super) fn kind_of(doc: &Document) -> Result<CostKind> {
    Ok(match doc.header.read(H.kind)? {
        Some(k) => k,
        None => CostKind::Services,
    })
}

/// The method of distribution. A blank field means its default value, «За сумою».
fn allocation_of(doc: &Document) -> Result<Allocation> {
    Ok(match doc.header.read(H.allocation)? {
        Some(a) => a,
        None => Allocation::ByAmount,
    })
}

/// A header amount of a draft. Blank means it is not typed yet, so there is nothing to distribute.
fn typed_or_zero(v: Option<Amount>) -> Amount {
    match v {
        Some(a) => a,
        None => Amount::ZERO,
    }
}

/// The warehouse of a receipt.
fn warehouse_of(receipt: &Document) -> Result<Option<Ref<Warehouse>>> {
    receipt.header.read(PurchaseReceiptHeader::F.warehouse)
}

/// Whether the VAT of the document is a tax credit; otherwise it joins the cost of the goods
/// (НП(С)БО 9 п. 9: «непрямі податки», which are not reimbursed). It is a credit if the
/// organization is a VAT payer on the date and, for services, the supplier is not known to be a
/// non-payer (п. 198.6 ПКУ: a supplier who is not a payer issues no tax invoice).
pub(super) fn vat_is_credit(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    kind: CostKind,
) -> Result<bool> {
    if !ctx.is_vat_payer(&doc.org, doc.date)? {
        return Ok(false);
    }
    Ok(match kind {
        CostKind::Services => counterparty_vat_payer(ctx, doc)? != Some(false),
        CostKind::Customs => true,
    })
}

/// The supply events of VAT apply: services of a VAT payer bought by a VAT payer with a rate.
pub(super) fn writes_events(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let kind = kind_of(doc)?;
    Ok(kind == CostKind::Services
        && doc.header.read(H.vat_rate)?.is_some()
        && vat_is_credit(ctx, doc, kind)?)
}

/// «Додаткові витрати на придбання» — see the module documentation.
pub struct AdditionalCostsType;

impl DocumentType for AdditionalCostsType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            ADDITIONAL_COSTS,
            "Додаткові витрати на придбання",
            "Додаткові витрати на придбання",
        )
        .total_labels(&engine::meta::total_labels::WITH_VAT)
        .moves(&["stock", "settlements", "vat_events", "trade.customs_vat"])
        // A purchase of services (акт отриманих послуг): paid to the supplier «на підставі» it, the
        // first event of the tax credit its tax invoice is registered on (п. 198.2 ПКУ).
        .capability(Cap::Supply(engine::settlements::Side::Supplier))
        .capability(Cap::VatFirstEvent(engine::settlements::Side::Supplier))
        .number_prefix("ДВП-")
        .printable()
        .based_on(&[PURCHASE_RECEIPT])
        // The receipt only fills in the batches; the costs are settled with their own supplier
        // under its contract.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Fills))
        // The costs join the cost of goods already received: not before them.
        .base_date(
            BaseDate::consumes("відносять витрати до вартості товарів, отриманих цим надходженням")
                .column(GOODS, R.receipt.name())
                .message("Документ «{base}» пізніший за дату додаткових витрат {date}. Оберіть надходження не пізніше {date} або змініть дату документа."),
        )
        // The side of the costs is their supplier (a carrier, an insurer, the customs), not the
        // supplier of the goods: the receipt only fills the rows.
        .base_side_none("the receipt only fills the rows (the batches); the side of the costs is the supplier of the service or the customs, another party than the supplier of the goods")
        .header_of::<AdditionalCostsHeader>()
        .facet(
            "Підстава",
            &[
                H.supplier_number.name(),
                H.supplier_date.name(),
                H.declaration_number.name(),
            ],
        )
        .tables_of::<AdditionalCostsTables>()
        .totals_of::<AdditionalCostsTotals>()
    }

    /// «На підставі» a posted receipt of goods.
    fn based_on_check(
        &self,
        _ctx: &dyn engine::InteractiveReads,
        src: &Document,
    ) -> Result<BasedOnCheck> {
        if src.doc_type != PURCHASE_RECEIPT {
            return Ok(BasedOnCheck::available());
        }
        Ok(BasedOnCheck::available().needs_post().reason(
            "Спершу проведіть надходження товарів: додаткові витрати відносять до вартості вже оприбуткованої партії.",
        ))
    }

    /// Fills in the VAT of the header; the warehouse, quantity and amount of every row from its
    /// receipt; every row's share of the costs ([`Allocation`]); and the totals.
    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let kind = kind_of(doc)?;
        let amount = typed_or_zero(doc.header.read(H.amount)?);
        let percent = doc.header.read(H.vat_rate)?.and_then(|r| rates.percent(r));
        let base = match kind {
            CostKind::Services => amount,
            CostKind::Customs => typed_or_zero(doc.header.read(H.vat_base)?),
        };
        let vat = match percent {
            Some(p) => NetAmount::from_amount(base)
                .with_vat(p, Rounding::Kopeck)
                .vat(),
            None => Amount::ZERO,
        };
        doc.header.write(H.vat, vat);
        // The VAT that is no tax credit is a part of the cost (НП(С)БО 9 п. 9).
        let capitalized = if vat_is_credit(ctx, doc, kind)? {
            amount
        } else {
            amount + vat
        };
        let allocation = allocation_of(doc)?;
        let mut weights = Vec::new();
        for row in doc.rows_mut(GOODS).iter_mut() {
            let mut weight = Exact::ZERO;
            if let (Some(r), Some(item)) = (row.read(R.receipt)?, row.read(R.item)?)
                && let Some(receipt) = ctx.document_opt(&r.id())?
                && let Some(wh) = warehouse_of(&receipt)?
            {
                row.write(R.warehouse, wh);
                let (qty, sum) = received(ctx, &receipt, wh, item)?;
                row.write(R.qty, qty);
                row.write(R.received, sum);
                weight = match allocation {
                    Allocation::ByAmount => Exact::from(sum),
                    Allocation::ByQty => Exact::from(qty),
                    Allocation::ByWeight => match row.read(R.weight)? {
                        Some(w) => Exact::from(w),
                        // A row without its weight takes no share (posting rejects it).
                        None => Exact::ZERO,
                    },
                };
            }
            weights.push(weight);
        }
        let shares = batch_split::allocate(&weights, capitalized);
        for (row, share) in doc.rows_mut(GOODS).iter_mut().zip(shares) {
            row.write(R.cost_share, share);
        }
        let t = AdditionalCostsTotals::F;
        doc.totals.write(t.amount, amount);
        // The VAT of the totals is that of the supply events (the tax credit by the supplier's tax
        // invoice): the customs VAT and a VAT without a credit write none.
        if writes_events(ctx, doc)? {
            doc.totals.write(t.vat, vat);
        } else {
            doc.totals.unset(t.vat);
        }
        doc.totals.write(t.total, amount + vat);
        Ok(())
    }

    /// On [`Phase::Commit`] checks the limits and the rows ([`commit_errors`]: the batches of the
    /// receipts, the shop of a warehouse) and the share of the goods gone in an earlier year or by
    /// an issue that cannot take it ([`share_warnings`], which follows the batch through the books
    /// of other documents). These are reads of the posting, not of the form.
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase != Phase::Commit {
            return Ok(());
        }
        commit_errors(ctx, doc, out)?;
        if out.shows_warnings() {
            share_warnings(ctx, doc, out)?;
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The errors that refuse the document: the header (the amount, the declaration of a refined
/// customs payment, the contract in a currency) and the rows against their receipts.
fn commit_errors(ctx: &dyn PostingReads, doc: &Document, out: &mut DocChecks) -> Result<()> {
    let kind = kind_of(doc)?;
    if !doc.header.read(H.amount)?.is_some_and(|a| a.is_positive()) {
        out.error(H.amount.error("Вкажіть суму витрат (більше нуля)"));
    }
    if let Some(c) = doc.header.read(H.contract)? {
        let card = ctx.catalog_item(&c.id())?;
        if engine::fx::is_foreign(&engine::fx::currency_of(ctx, &card)?) {
            out.error(H.contract.error(
                "Додаткові витрати за договором у валюті поки не підтримуються (курсові різниці боргу — окреме рішення): відобразіть їх ручною операцією з полем «Партія»",
            ));
        }
    }
    if kind == CostKind::Customs {
        match doc
            .header
            .read(H.declaration_number)?
            .as_deref()
            .map(str::trim)
        {
            None | Some("") => {
                out.error(
                    H.declaration_number.error(
                        "Вкажіть номер митної декларації, до якої складено аркуш коригування",
                    ),
                );
            }
            Some(n) if !engine::vat::customs_number_ok(n) => {
                out.error(
                    H.declaration_number
                        .error(engine::vat::CUSTOMS_NUMBER_FORMAT),
                );
            }
            Some(_) => {}
        }
        if doc.header.read(H.vat_rate)?.is_some()
            && !doc
                .header
                .read(H.vat_base)?
                .is_some_and(|b| b.is_positive())
        {
            out.error(H.vat_base.error(
                "Вкажіть базу ПДВ доплати за аркушем коригування (митна вартість з митом, п. 190.1 ПКУ)",
            ));
        }
    }
    let t = AdditionalCostsTables::F;
    let rows = doc.rows(GOODS);
    if rows.is_empty() {
        out.error(super::common::no_rows(t.goods, false));
    }
    let allocation = allocation_of(doc)?;
    let mut seen: Vec<(Id, Id)> = Vec::new();
    let mut any_weight = false;
    // Set when a row has an error: the distribution base is judged only when the rows are valid.
    let mut row_errors = false;
    for (i, row) in rows.iter().enumerate() {
        let n = i + 1;
        let (Some(r), Some(item)) = (row.read(R.receipt)?, row.read(R.item)?) else {
            continue;
        };
        if seen.contains(&(r.id(), item.id())) {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.item,
                format!("Рядок {n}: цей товар цього надходження вже є в документі"),
            ));
            continue;
        }
        seen.push((r.id(), item.id()));
        let Some(receipt) = ctx.document_opt(&r.id())? else {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.receipt,
                format!("Рядок {n}: надходження не знайдено"),
            ));
            continue;
        };
        let title = ctx
            .document_title(&receipt.id)?
            .unwrap_or_else(|| receipt.number.clone());
        if receipt.doc_type != PURCHASE_RECEIPT || receipt.org != doc.org {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.receipt,
                format!("Рядок {n}: «{title}» не є надходженням товарів цієї організації"),
            ));
            continue;
        }
        if !receipt.is_posted() || receipt.deletion_mark {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.receipt,
                format!("Рядок {n}: «{title}» не проведено. Проведіть надходження товарів, а потім додаткові витрати."),
            ));
            continue;
        }
        let Some(wh) = warehouse_of(&receipt)? else {
            continue;
        };
        if crate::ports::retail_pricing::sale_store(ctx, &doc.org, &wh)?.is_some() {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.receipt,
                format!("Рядок {n}: «{title}» — надходження в магазин у цінах продажу; його вартість змінюють «Переоцінкою» (модуль «Роздріб»)"),
            ));
            continue;
        }
        // The batch is the receipt of this item on this warehouse.
        let (qty, sum) = received(ctx, &receipt, wh, item)?;
        if !qty.is_positive() {
            row_errors = true;
            out.error(t.goods.row_error(
                i,
                R.item,
                format!(
                    "Рядок {n}: «{title}» не приносило на склад товару «{}» — додаткові витрати відносять лише до партії цього надходження",
                    ctx.repr(&item.id().to_string())?
                ),
            ));
            continue;
        }
        let weight = match allocation {
            Allocation::ByAmount => sum.is_positive(),
            Allocation::ByQty => true,
            Allocation::ByWeight => {
                let positive = row.read(R.weight)?.is_some_and(|w| w.is_positive());
                if !positive {
                    row_errors = true;
                    out.error(t.goods.row_error(
                        i,
                        R.weight,
                        format!("Рядок {n}: для розподілу за вагою вкажіть вагу товару рядка"),
                    ));
                }
                positive
            }
        };
        any_weight |= weight;
    }
    if !rows.is_empty() && !any_weight && !row_errors {
        out.error(FieldError::new(
            t.goods.name(),
            "Немає бази розподілу: суми (кількості, ваги) рядків нульові — оберіть інший спосіб розподілу",
        ));
    }
    Ok(())
}

/// Warns about the share of the goods already gone in an earlier year or by an issue whose account
/// cannot take it: the share goes to other operating expenses (949), and the accountant moves it if
/// needed.
fn share_warnings(ctx: &dyn PostingReads, doc: &Document, out: &mut DocChecks) -> Result<()> {
    let lines = posting::cost_lines(ctx, doc)?;
    let accounts = engine::register_side::RegisterAccounts::load(ctx, &doc.org, doc.date)?;
    for (i, line) in lines {
        if let Some(parts) = batch_split::cost_parts(ctx, doc, &accounts, &line)?
            && !batch_split::unfollowed(&parts).is_zero()
        {
            out.notice(Notice::on(TradeNotice::AdditionalCostsUnfollowed, AdditionalCostsTables::F.goods.row_error(
                i,
                R.cost_share,
                format!(
                    "Рядок {}: частина партії вибула в минулому році або так, що частку витрат не можна віднести на рахунок того вибуття (повернення постачальнику, передача на комісію чи в переробку): її віднесено на інші витрати (Дт 949); за потреби перенесіть її (НП(С)БО 9 п. 9)",
                    i + 1
                ),
            )));
        }
    }
    Ok(())
}
