//! «Коригування реалізації» (`trade.sales_adjustment`): a decrease of the price of goods or
//! services (and of the volume of services) after the shipment, agreed by the parties: a discount,
//! a price concession for quality, a bonus tied to the sale.
//!
//! The document is entered on the basis of a posted `trade.sales_invoice`. Every row refers to a
//! row of the sale (`saleLine`) and keeps the quantity and the price before the adjustment and
//! after it (`qty`, `price`). `qtyBefore` and `priceBefore` come from the latest earlier posted
//! adjustment, or else from the sale; for goods, `qtyBefore` is the shipped quantity less what was
//! returned. The row amounts `amount`, `vat`, `total` are the **decrease** (before − after),
//! computed in the VAT mode of the sale.
//!
//! Posting (Інструкція № 291, рахунок 704 «Вирахування з доходу»; П(С)БО 15 «Дохід», п. 8: revenue
//! is measured at the fair value of the consideration less the discounts granted):
//! * Dt 704 Ct 361 (362 in a foreign currency): the decrease with VAT; revenue of other current
//!   assets (712) is reversed directly, as on a return;
//! * Dt 643 Ct 704: the VAT of the decrease;
//! * Dt 361 Ct 681: the part of the decrease above the buyer's debt (an overpayment becomes an
//!   advance received);
//! * `settlements` (−, customer);
//! * `vat_events` (out, `RETURN`) for a VAT payer: the decrease lowers the shipments of the
//!   contract, so `vat.taxInvoice.generate` issues a «Розрахунок коригування» that decreases the
//!   liabilities of the sale's tax invoice (п. 192.1 ПКУ), unless the buyer's payment still covers
//!   the original amount (the first event is then the payment, ПКУ п. 187.1). The events carry
//!   `attrs.adjustmentReason` (`PRICE` / `QTY`) and `attrs.sale`.
//!
//! **Increase of the price** (`kind = INCREASE`, a later revision of the price agreed by the
//! parties, п. 192.1 ПКУ; Порядок № 1307, п. 21, 23): the row amounts are the increase (after −
//! before). The entries are Dt 361 Ct 70x for the increase with VAT and Dt 70x Ct 641 for its VAT
//! (Ct 643 for the part an earlier payment of the buyer covers, with Dt 681 Ct 361: its liability
//! arose on the date of that payment), with `settlements` (+) and `vat_events` (out,
//! `PRICE_INCREASE`, `attrs.sale`): `mod-vat` issues a «Розрахунок коригування» that increases the
//! liabilities of the sale's tax invoice (registered by the supplier). The quantity of goods
//! changes only with «Повернення товарів від покупця»,
//! which brings the goods back to the warehouse at cost.
//!
//! **The difference of a price in the equivalent of a foreign currency** (`equivalentDifference`,
//! [`equivalent`]): the same change on the payment date, booked on 719 (Dt 361 Ct 719, Dt 719 Ct
//! 641) or 949 (Dt 949 Ct 361, Dt 643 Ct 949), not on the revenue.
//!
//! The metadata are in `meta.rs`, the states of the rows of a sale after its adjustments and
//! returns in [`lines`], the checks in `invariants.rs` and `warnings.rs`, the posting in
//! `posting.rs`.

pub(crate) mod equivalent;
mod invariants;
pub mod lines;
mod meta;
mod min_base;
pub mod model;
pub(crate) mod posting;
mod warnings;

pub mod print {
    pub mod adjustment_act;
}

use std::collections::{BTreeMap, BTreeSet};

use crate::documents::common::TradeHeader;
use engine::document::Phase;
use engine::prelude::*;

use super::common::rows::LineDraft;
use super::common::{GOODS, LineAmounts, SERVICES, copy_header, doc_vat_mode, line_no};
use super::model::{LineFields, TradeTotals, VatMode};
use super::sales_invoice::SalesInvoice;
use engine::typed::{DocDraft, FromBasis, Link, Remainder, Taken, TypedRow};
use kernel::CurAmount;
use lines::{
    Cutoff, LineKey, LineState, adjustments_of, doc_changes, line_states, sale_line, sale_of,
};
pub use model::{
    AdjustmentGoodsRow, AdjustmentKind, ChangeFields, SalesAdjustment, SalesAdjustmentHeader,
    SalesAdjustmentTables,
};

/// Header field: the sale being adjusted.
pub const SALE: &str = SalesAdjustmentHeader::F.sale.name();
/// Header field: the agreement of the parties the change of the price rests on.
pub const BASIS: &str = SalesAdjustmentHeader::F.basis.name();
/// Header field: the price is lowered because of the low quality of the goods or a warranty
/// replacement. For reference only: without a return of the goods it does not lower the liabilities
/// of a supply to a non-payer either (п. 192.2 ПКУ).
pub const QUALITY: &str = SalesAdjustmentHeader::F.quality_defect.name();

/// Returns whether a decrease lowers the VAT liabilities. ПКУ п. 192.2 абз. 2: «Зменшення суми
/// податкових зобов'язань платника податку - постачальника в разі зміни суми компенсації вартості
/// товарів/послуг, наданих особам, що не були платниками цього податку на дату такого постачання,
/// дозволяється лише при поверненні раніше поставлених товарів у власність постачальника з наданням
/// отримувачу повної грошової компенсації їх вартості, у тому числі при перегляді цін, пов'язаних з
/// гарантійною заміною товарів або низькоякісних товарів відповідно до закону або договору». «У
/// тому числі» belongs to the return with the full compensation: a price revision for low quality
/// or a warranty replacement lowers the liabilities only as part of such a return. A discount to a
/// buyer that was not a VAT payer on the date of the sale, even for low quality ([`QUALITY`]),
/// keeps the liabilities (no Dt 643 Ct 704, no tax adjustment): the VAT stays in the decrease of
/// revenue (ЗІР 101.15 № 31214: «незалежно від причин такого зменшення»). A return of goods to the
/// supplier («Повернення товарів від покупця») is a different document.
///
/// For an export (the contract of the sale «Експорт»: tax invoice of type 07, base in р. 2.1) the
/// decrease lowers the liabilities as usual. A nonresident buyer under a contract of an ordinary
/// mode is a buyer that is not a VAT payer (its tax invoice is of type 02 or 21), so the rule of
/// п. 192.2 applies to it as to any non-payer: the contract mode decides, not the buyer's
/// residence.
pub fn decrease_lowers_liabilities(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<bool> {
    let Some(sale) = (match doc.header.get_id(SALE)? {
        Some(id) => ctx.document_opt(&id)?,
        None => None,
    }) else {
        return Ok(true);
    };
    if let Some(contract) = sale.header.read(TradeHeader::F.contract)?
        && engine::core_catalogs::is_export_contract(ctx, &contract.id())?
    {
        return Ok(true);
    }
    let Some(cp) = sale.header.read(TradeHeader::F.counterparty)? else {
        return Ok(true);
    };
    Ok(match ctx.catalog_item_opt(&cp.id())? {
        Some(item) => engine::vat::counterparty_vat_payer_on(&item.data, sale.date)?,
        None => true,
    })
}

/// Returns whether the overpayment that the decrease creates is credited as the payment for future
/// supplies (the header field `creditAsAdvance`, [`engine::vat::cover::CREDIT_AS_ADVANCE`]): an
/// advance received, with its tax invoice on the date of the document. Otherwise the overpayment is
/// the seller's debt to the buyer until it is refunded.
pub fn credit_as_advance(doc: &Document) -> engine::Result<bool> {
    doc.header
        .read_or_default(SalesAdjustmentHeader::F.credit_as_advance)
}

/// Header field: the direction of the change (`decrease`, the default, or `increase`).
pub const KIND: &str = SalesAdjustmentHeader::F.kind.name();
pub const KINDS: &[(&str, &str)] = AdjustmentKind::OPTIONS;

/// Whether the adjustment raises the price.
pub fn is_increase(doc: &Document) -> engine::Result<bool> {
    Ok(doc.header.read(SalesAdjustmentHeader::F.kind)? == Some(AdjustmentKind::Increase))
}

/// Row field: 1-based number of the row in the same table of the sale.
pub const SALE_LINE: &str = AdjustmentGoodsRow::F.sale_line.name();
/// Row field: quantity before the adjustment.
pub const QTY_BEFORE: &str = AdjustmentGoodsRow::F.qty_before.name();
/// Row field: price before the adjustment.
pub const PRICE_BEFORE: &str = AdjustmentGoodsRow::F.price_before.name();

/// Tables of an adjustment (the same as in the sale).
pub const TABLES: [&str; 2] = [GOODS, SERVICES];

fn copy_sale_header(sale: &Document, doc: &mut Document) {
    let h = SalesAdjustmentHeader::F;
    copy_header(
        sale,
        doc,
        &[
            h.counterparty.erased(),
            h.contract.erased(),
            h.vat_mode.erased(),
        ],
    );
}

/// Fills an adjustment from its sale (read by its structure): the buyer, the contract and the VAT
/// mode of the sale, and one row per sale row still shipped (less what the buyer returned) with the
/// quantity and price before the adjustment (after the earlier posted adjustments) and the same
/// values after it, for the accountant to change the price. This is the adjustment's «на підставі»
/// factory, called by «Ввести на підставі», by choosing the sale in the field of an adjustment
/// without rows, and by the command «Заповнити за реалізацією» (the type handle's `basis_field`).
fn fill_from_sale(
    ctx: &dyn engine::BoundedReads,
    sale: &DocDraft<SalesInvoice>,
    doc: &mut Document,
) -> Result<()> {
    let (h, s) = (SalesAdjustmentHeader::F, &sale.header);
    if let Some(v) = s.counterparty {
        doc.header.write(h.counterparty, v);
    }
    if let Some(v) = s.contract {
        doc.header.write(h.contract, v);
    }
    if let Some(v) = s.prices.vat_mode {
        doc.header.write(h.vat_mode, v);
    }
    doc.header.write(h.sale, Link::new(sale.doc.id));
    let states = line_states(ctx, &sale.doc, Cutoff::before(doc))?;
    let rows = adjustment_rows(GOODS, &sale.tables.goods, &states);
    doc.tables.insert(GOODS.to_string(), rows);
    let rows = adjustment_rows(SERVICES, &sale.tables.services, &states);
    doc.tables.insert(SERVICES.to_string(), rows);
    Ok(())
}

/// Builds the rows of the adjustment's table `table` from the rows of the same table of its sale:
/// the item, the sale row, its rate, and the quantity and price before and after.
fn adjustment_rows<R: LineDraft>(
    table: &'static str,
    sale_rows: &[R],
    states: &BTreeMap<LineKey, LineState>,
) -> Vec<Row> {
    let (f, rate) = (AdjustmentGoodsRow::F, ChangeFields::F.vat_rate);
    let mut rows = Vec::new();
    for (i, src) in sale_rows.iter().enumerate() {
        let Some(state) = states.get(&(table, i)) else {
            continue;
        };
        if !state.qty.is_positive() {
            continue;
        }
        let mut row = Row::new();
        if let Some(item) = src.item() {
            row.write(f.item, item);
        }
        row.put(SALE_LINE, line_no(i));
        // Copies the rate of the sale row (none for a row without one; `fill` writes it the same
        // way).
        row.write_opt(rate, src.line().vat_rate);
        row.put(QTY_BEFORE, state.qty);
        row.put(PRICE_BEFORE, state.price);
        row.write_explicit(f.qty, state.qty);
        row.write_explicit(f.price, state.price);
        rows.push(row);
    }
    rows
}

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    // The item, the quantity and the price after of a row from the sale.
    m.derive_rule(
        ROW_FROM_SALE,
        engine::meta::derived::or_gone(derive_row_from_sale),
    );
    m.document(SalesAdjustmentType)
        .place("sales", 25)
        .legal_paths(legal::ADJUSTMENT)
        .legal_path(legal::FX_DIFFERENCE)
        .typed::<SalesAdjustment>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        .based_on::<SalesInvoice>()
        .basis_field::<SalesInvoice, _>(
            SalesAdjustmentHeader::F.sale,
            &[
                SalesAdjustmentTables::F
                    .goods
                    .column(AdjustmentGoodsRow::F.item),
                SalesAdjustmentTables::F
                    .services
                    .column(model::AdjustmentServiceRow::F.item),
            ],
        );
}

/// «Коригування реалізації» на підставі «Реалізації» ([`fill_from_sale`]). The same factory fills
/// an adjustment whose sale the user chooses in the field, and serves the command «Заповнити за
/// реалізацією» (the type handle's `basis_field`).
impl FromBasis<SalesInvoice> for SalesAdjustment {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        fill_from_sale(ctx, basis, doc)?;
        Ok(taken.whole())
    }
}

/// «Коригування реалізації» — see the module documentation.
pub struct SalesAdjustmentType;

impl DocumentType for SalesAdjustmentType {
    /// The withdrawal rule reads the later adjustments of its sale (field `sale`) by the reference
    /// key: «… далі змінює …».
    fn withdrawal_reads_referrers(&self) -> bool {
        true
    }

    fn meta(&self) -> DocumentTypeMeta {
        meta::meta()
    }

    /// The hryvnia VAT base and VAT of a document in its contract's currency (`totals.baseUah`,
    /// `totals.vatUah`) come from the document's own supply events. The advance it offsets changes
    /// them, so they are derived again before every posting, including a group repost after the
    /// advance has changed (`common::put_uah_vat`).
    fn derive_totals(&self, ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
        super::common::put_uah_vat(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        if let Some(sale) = sale_of(ctx, doc)? {
            copy_sale_header(&sale, doc);
            let states = line_states(ctx, &sale, Cutoff::before(doc))?;
            for table in TABLES {
                let sale_rows = sale.rows(table);
                let lines = matched_lines(sale_rows, doc.rows(table), usize::MAX)?;
                let g = AdjustmentGoodsRow::F;
                for (row, line) in doc.rows_mut(table).iter_mut().zip(lines) {
                    let Some(i) = line else {
                        continue;
                    };
                    let src = &sale_rows[i];
                    row.write(g.sale_line, line_no(i));
                    // Copies the rate of the sale row.
                    row.write_opt(ChangeFields::F.vat_rate, src.read(LineFields::F.vat_rate)?);
                    // The item, the quantity and the price after are derived from the sale row
                    // ([`ROW_FROM_SALE`]).
                    if let Some(state) = states.get(&(table, i)) {
                        row.write(g.qty_before, state.qty);
                        row.write(g.price_before, state.price);
                    }
                }
            }
        }
        // The direction of a difference of the equivalent of the price is that of its rates.
        if equivalent::is_difference(&doc.header)?
            && let Some(sale) = sale_of(ctx, doc)?
            && let Ok(rates) = equivalent::rates(ctx, &doc.header, &sale, doc.date)?
        {
            doc.header.write(
                SalesAdjustmentHeader::F.kind,
                if rates.raises() {
                    AdjustmentKind::Increase
                } else {
                    AdjustmentKind::Decrease
                },
            );
        }
        let mode = doc_vat_mode(ctx, doc)?;
        let rates = engine::vat::VatRates::on(ctx, doc.date)?;
        let increase = is_increase(doc)?;
        let mut totals = LineAmounts::default();
        let currency = super::common::rows::document_currency(ctx, doc)?;
        let cur = |a: Amount| CurAmount::new(a, currency);
        let c = ChangeFields::F;
        // Before and after are each one document, the VAT of a rate over its rows.
        let changes = doc_changes(&rates, doc, mode)?;
        for table in TABLES {
            for (i, row) in doc.rows_mut(table).iter_mut().enumerate() {
                let (_, _, d) = changes
                    .get(&(table, i))
                    .copied()
                    .ok_or_else(|| Error::internal("a row of the adjustment without its change"))?;
                let d = if increase { d.negated() } else { d };
                row.write_cur(c.amount, cur(d.amount));
                row.write_cur(c.vat, cur(d.vat));
                row.write_cur(c.total, cur(d.total));
                totals.amount += d.amount;
                totals.vat += d.vat;
                totals.total += d.total;
            }
        }
        let t = TradeTotals::F;
        doc.totals.write_cur(t.amount, cur(totals.amount));
        doc.totals.write_cur(t.vat, cur(totals.vat));
        doc.totals.write_cur(t.total, cur(totals.total));
        // Fills in the hryvnia base and VAT of an adjustment under a contract in a foreign
        // currency.
        super::common::put_uah_vat(ctx, doc)
    }

    /// [`Phase::Edit`]: the adjustment's warnings ([`warnings::warnings`]).
    fn check(
        &self,
        ctx: &dyn engine::BoundedReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Edit {
            out.notices(warnings::warnings(ctx, doc)?);
        }
        Ok(())
    }

    /// [`Phase::Withdraw`] refuses while a later adjustment of the same sale is posted
    /// ([`unpost_refusal`]); posting gives the warnings that read other documents
    /// ([`warnings::posting_warnings`]).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        match phase {
            Phase::Withdraw => unpost_refusal(ctx, doc),
            Phase::Commit if out.shows_warnings() => {
                out.notices(warnings::posting_warnings(ctx, doc)?);
                Ok(())
            }
            Phase::Commit | Phase::Edit => Ok(()),
        }
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// Refuses to unpost an adjustment, or mark it for deletion, while a later adjustment of the same
/// sale is posted, because the later one takes its prices «до коригування» from this one.
fn unpost_refusal(ctx: &dyn PostingReads, doc: &Document) -> Result<()> {
    let Some(sale) = sale_of(ctx, doc)? else {
        return Ok(());
    };
    let later: Vec<Document> = adjustments_of(ctx, &sale)?
        .into_iter()
        .filter(|d| d.id != doc.id && (d.date, d.seq) > (doc.date, doc.seq))
        .collect();
    let Some(next) = later.first() else {
        return Ok(());
    };
    let title = ctx
        .document_title(&next.id)?
        .unwrap_or_else(|| next.number.clone());
    Err(Error::business(format!(
        "Ціну цієї реалізації далі змінює {title}: його ціни «до коригування» взято з цього документа. Спершу скасуйте проведення пізнішого коригування"
    )))
}

/// The lines of a «Коригування реалізації» for its adjustment calculation: only the changed rows,
/// each with the change of its amount with VAT. A quantity change (`qtyBefore` ≠ `qty`) appears as
/// the changed quantity, a price change as the quantity whose price changed. A row with no change
/// (the delivery on a sale whose goods got cheaper) is no line: the adjustment holds the
/// differences in the tax invoice's rows (п. 23 Порядку № 1307), not a share of the whole decrease.
impl engine::vat::supply::SupplyLines for SalesAdjustment {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        use engine::typed::{Currencies, doc_in};
        use engine::vat::supply::LineChange;
        let typed = doc_in::<SalesAdjustment>(doc.clone(), &Currencies::of(ctx))?;
        let tables = SalesAdjustmentTables::F;
        // The change with VAT of the row («Усього зміни з ПДВ», in the contract currency), its
        // price before and after.
        let change_of = |table: &str, row: usize| -> Option<(CurAmount, Option<Price>, Price)> {
            if table == tables.goods.name() {
                let r = typed.tables.goods.get(row)?;
                Some((r.change.total, r.price_before, r.price))
            } else if table == tables.services.name() {
                let r = typed.tables.services.get(row)?;
                Some((r.change.total, r.price_before, r.price))
            } else {
                None
            }
        };
        // Prices with VAT are not the prices of a tax invoice (графа 7 — «без урахування ПДВ»),
        // prices in a currency — not in hryvnias.
        let net_prices = matches!(
            typed.header.vat_mode,
            Some(VatMode::Excluded | VatMode::None)
        ) && engine::fx::foreign_currency(ctx, &typed.header.contract.id())?
            .is_none();
        let mut out = Vec::new();
        for mut line in engine::vat::supply::item_lines(ctx, doc, &[])? {
            let (change, price_before, price) =
                change_of(&line.table, line.row).ok_or_else(|| {
                    engine::error::Error::internal(format!(
                        "Коригування реалізації: немає рядка {} таблиці «{}»",
                        line.row + 1,
                        line.table
                    ))
                })?;
            let change = change.amount().abs();
            if change.is_zero() {
                continue;
            }
            line.weight = kernel::Exact::from(change);
            if line.change == LineChange::Supply {
                line.change = LineChange::Price;
            }
            // The change of the price the parties agreed on, not the change of the amount per unit:
            // 0,125 кг × (218,37 − 200,03) = 2,30, and 2,30 / 0,125 = 18,40.
            line.net_price = match (line.change, price_before) {
                (LineChange::Price, Some(before)) if net_prices => {
                    Some(Price::new((before.decimal() - price.decimal()).abs()))
                }
                _ => None,
            };
            out.push(line);
        }
        Ok(out)
    }
}

/// The rule of the bank account of an adjustment (`fields::ADJUSTMENT_RECEIVING_ACCOUNT`):
/// the account of the sale it adjusts, else the default of its contract
/// (`engine::cash::receiving::derive_receiving_account`).
pub(crate) fn derive_receiving_account(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    if let Some(sale) = scope.id(SALE)
        && let Some(account) = ctx
            .document_opt(&sale)?
            .filter(|d| d.doc_type == crate::documents::codes::SALES_INVOICE)
            .and_then(|d| {
                d.header
                    .get(engine::cash::receiving::RECEIVING_ACCOUNT)
                    .cloned()
            })
            .filter(|v| !engine::meta::derived::blank(v))
    {
        return Ok(Some(account));
    }
    engine::cash::receiving::derive_receiving_account(ctx, scope)
}

/// The rule for the item, the quantity and the price after of an adjustment row: they come from the
/// sale row that it adjusts ([`matched_lines`]), namely the item of that row and the quantity and
/// price before the adjustment (after the earlier posted adjustments and the returns), until the
/// accountant changes them.
pub const ROW_FROM_SALE: &str = "trade.adjustmentRowFromSale";

/// Returns the sale row that each adjustment row adjusts, by row index (up to `upto`): the one in
/// its «Рядок реалізації», or else, for a row added by hand, the first free sale row with its item
/// (the rows of both tables name the item, the rate and the quantities alike).
fn matched_lines(sale_rows: &[Row], rows: &[Row], upto: usize) -> Result<Vec<Option<usize>>> {
    let g = AdjustmentGoodsRow::F;
    let mut used: BTreeSet<usize> = BTreeSet::new();
    for row in rows {
        if let Some(i) = sale_line(row)? {
            used.insert(i);
        }
    }
    let mut lines = Vec::new();
    for row in rows.iter().take(upto.saturating_add(1)) {
        // A row added by hand is matched to the first free sale row of its item (the rows of both
        // tables name the item alike); a damaged value is an error of its field.
        let line = match (sale_line(row)?, row.read(g.item)?) {
            (Some(i), _) => Some(i),
            (None, None) => None,
            (None, Some(item)) => {
                let mut free = None;
                for (i, r) in sale_rows.iter().enumerate() {
                    if !used.contains(&i) && r.read(g.item)? == Some(item) {
                        free = Some(i);
                        break;
                    }
                }
                if let Some(i) = free {
                    used.insert(i);
                }
                free
            }
        };
        lines.push(line.filter(|i| *i < sale_rows.len()));
    }
    Ok(lines)
}

/// Applies [`ROW_FROM_SALE`] to the row field of `scope`.
pub(crate) fn derive_row_from_sale(
    ctx: &ReadCtx<'_>,
    scope: &engine::meta::derived::DeriveScope<'_>,
) -> Result<Option<Value>> {
    let (Some(table), Some(index), Some(tables), Some(date)) =
        (scope.table, scope.row_index, scope.tables, scope.date)
    else {
        return Ok(None);
    };
    let Some(table) = TABLES.into_iter().find(|t| *t == table) else {
        return Ok(None);
    };
    let Some(sale) = scope
        .id(SALE)
        .map(|id| ctx.document_opt(&id))
        .transpose()?
        .flatten()
        .filter(|d| d.doc_type == crate::documents::codes::SALES_INVOICE)
    else {
        return Ok(None);
    };
    let sale_rows = sale.rows(table);
    // saturate: a form without the table has no rows
    let mut rows: Vec<Row> = tables.get(table).cloned().unwrap_or_default();
    // The row as the pass has it (a field derived before this one).
    if let (Some(row), Some(slot)) = (scope.row, rows.get_mut(index)) {
        *slot = row.clone();
    }
    let Some(Some(i)) = matched_lines(sale_rows, &rows, index)?.get(index).copied() else {
        return Ok(None);
    };
    let g = AdjustmentGoodsRow::F;
    if scope.field == g.item.name() {
        return Ok(sale_rows[i]
            .read(g.item)?
            .map(|item| engine::typed::FieldValue::write_value(&item)));
    }
    // The cutoff of the stored adjustment is the posted documents before it.
    let mut view = match scope
        .id
        .map(|id| ctx.document_opt(&id))
        .transpose()?
        .flatten()
    {
        Some(stored) => stored,
        None => Document::new(scope.form, sale.org, date),
    };
    view.date = date;
    let states = line_states(ctx, &sale, Cutoff::before(&view))?;
    let Some(state) = states.get(&(table, i)) else {
        return Ok(None);
    };
    let mut r = Row::new();
    if scope.field == g.qty.name() {
        r.write(g.qty, state.qty);
    } else if scope.field == g.price.name() {
        let price = if equivalent::is_difference(scope.header)? {
            equivalent::price_after(ctx, scope.header, &sale, &view, *state)?
        } else {
            None
        };
        // saturate: the price before until the rates of the difference are known (the posting names
        // them)
        r.write(g.price, price.unwrap_or(state.price));
    }
    Ok(r.remove(scope.field))
}
