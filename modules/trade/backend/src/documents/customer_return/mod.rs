//! «Повернення товарів від покупця» (`trade.customer_return`).
//!
//! The posting is in `posting.rs`, the reversal of the minimum VAT base of the returned goods in
//! [`min_base`]. Its print form «Накладна на повернення» also prints a return to a supplier.

mod invariants;
pub mod min_base;
pub mod model;
pub(crate) mod posting;

pub(crate) use posting::{credit_as_advance, credit_attrs};

pub mod print {
    pub mod return_waybill;
}

use engine::document::Phase;
use engine::prelude::*;
use engine::typed::{DocDraft, FromBasis, Remainder, Taken, TypedRow};

use super::codes::{CUSTOMER_RETURN, SALES_INVOICE};
use super::common::{
    GOODS, ReturnBase, fill_prices_from_base, fill_return_from_base, recalc_tables,
    return_price_posting_warnings, return_price_warnings,
};
use super::model::TradeTotals;
use super::sales_invoice::SalesInvoice;
pub use model::{CustomerReturn, CustomerReturnHeader, CustomerReturnTables};

/// Registers the document type.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    use crate::documents::legal;
    use engine::stock::MovesStock;
    m.document(CustomerReturnType)
        .legal_paths(legal::DEAL)
        .legal_path(legal::FX_DIFFERENCE)
        .moves_stock()
        .typed::<CustomerReturn>()
        .supply_lines(&[engine::vat::supply::SellerCap::Sells])
        .invariants()
        .based_on::<SalesInvoice>()
        .basis_field::<SalesInvoice, _>(
            CustomerReturnHeader::F.sale,
            &[CustomerReturnTables::F
                .goods
                .column(model::CustomerReturnGoodsRow::F.item)],
        );
}

/// «Повернення від покупця» entered на підставі «Реалізації»: the buyer, contract, warehouse and
/// VAT mode of the sale, and its goods left to return (`common::fill_return_from_base`). The same
/// factory fills a return when the user chooses its sale in the field «Реалізація» and on the
/// command «Заповнити за реалізацією» (`basis_field` of the type's handle).
impl FromBasis<SalesInvoice> for CustomerReturn {
    fn from_basis(
        basis: &DocDraft<SalesInvoice>,
        taken: &Taken,
        ctx: &dyn engine::InteractiveReads,
        doc: &mut Document,
    ) -> Result<Remainder<()>> {
        let h = &basis.header;
        let base = ReturnBase {
            doc: &basis.doc,
            counterparty: h.counterparty,
            contract: h.contract,
            vat_mode: h.prices.vat_mode,
            goods: &basis.tables.goods,
        };
        // The warehouse is derived: of the sale, else the default one
        // (`common::returns::WAREHOUSE_RULE`).
        fill_return_from_base(ctx, &base, taken, doc, CUSTOMER_RETURN)
    }
}

/// «Повернення товарів від покупця»: Dt 704 Ct 361 (with VAT), Dt 643 Ct 704 (VAT), stock receipt
/// at cost Dt 281 Ct 902 (the row cost if entered, otherwise the cost of the original sale,
/// otherwise the current average), the overpayment Dt 361 Ct 681, `settlements` (−), `vat_events`
/// (out, return). With `creditAsAdvance` the money paid for the returned goods is credited as an
/// advance: its VAT is Dt 643 Ct 641 (п. 187.1 «а» ПКУ), and the events carry
/// `attrs.creditAsAdvance`.
pub struct CustomerReturnType;

impl CustomerReturnType {
    pub(super) fn sale(ctx: &dyn engine::BoundedReads, doc: &Document) -> Result<Option<Document>> {
        match doc.header.read(CustomerReturnHeader::F.sale)? {
            Some(sale) => Ok(Some(ctx.document(&sale.id())?)),
            None => Ok(None),
        }
    }
}

/// The cost at which a row without an entered cost comes back: its share of the cost at which the
/// sale wrote the item off (the same share the posting asks the calculator for,
/// `posting::valued_by_sale`). It is shown in the read-only column «Собівартість за реалізацією»,
/// so the accountant sees the cost of the Dt 281 Ct 902 entry in the row. The column stays empty if
/// a cost is entered or the sale has no cost for the item.
fn fill_sale_cost(ctx: &dyn engine::BoundedReads, doc: &mut Document) -> Result<()> {
    let costs = match CustomerReturnType::sale(ctx, doc)? {
        Some(sale) if sale.is_posted() => {
            crate::documents::sales_invoice::costs::sale_costs(ctx, &sale)?
        }
        _ => Default::default(),
    };
    for row in doc.rows_mut(GOODS) {
        let share = match (row.get_id("item"), row.opt_amount("cost")) {
            (Ok(Some(item)), Ok(None)) => costs
                .get(&item)
                .filter(|(qty, _)| qty.is_positive())
                .map(|(qty, amount)| row.get_qty("qty").map(|q| q.share_of(*qty, *amount)))
                .transpose()?,
            _ => None,
        };
        match share {
            Some(cost) => row.put("saleCost", cost),
            None => {
                row.remove("saleCost");
            }
        }
    }
    Ok(())
}

impl DocumentType for CustomerReturnType {
    fn meta(&self) -> DocumentTypeMeta {
        DocumentTypeMeta::of(
            CUSTOMER_RETURN,
            "Повернення товарів від покупця",
            "Повернення товарів від покупців"
        )
.total_labels(&crate::documents::model::TradeTotals::LABELS)
        .moves(&["stock", "settlements", "vat_events"])
        // For a posted return «Собівартість за реалізацією» is the cost its Dt 281 Ct 902 entries
        // took from the sale: a back-dated correction of the sale changes the column along with the
        // entries. A row with a hand-entered cost shows none.
        .cost_column_of_valued_rows(GOODS, model::CustomerReturnGoodsRow::F.sale_cost.name(), engine::stock::COSTING)
        // A return of goods supplied to a customer (ст. 9 Закону № 996-XIV; п. 192.1 ПКУ): the
        // rules of other modules name it by this meaning (`inventory.return_cost_from_sale`).
        .capability(Cap::SupplyReturn(engine::settlements::Side::Customer))
        .number_prefix("ПП-")
        .printable()
        .based_on(&[SALES_INVOICE])
        // A return settles the deal of the sale it returns.
        .capability(engine::Cap::Basis(engine::caps::BasisDeal::Sets))
        // A return gives back the goods of its sale, so it cannot be dated before the sale (П(С)БО
        // 15 п. 8: the revenue of that supply is decreased). The error is on «Реалізація», where
        // another sale is picked.
        .base_date(
            BaseDate::consumes("повертають товари, продані цією реалізацією")
                .field("sale")
                .message("Документ «{base}» пізніший за дату повернення {date}. Оберіть документ реалізації не пізніше {date} або змініть дату повернення."),
        )
        // A return «на підставі» a sale is the return of that very supply, with its buyer and
        // contract (the base document prints as «Підстава» of the return waybill, and the VAT
        // adjustment looks for the tax invoices of the base document); they are read-only while the
        // sale is its base document. Goods of another buyer come back through a separate return.
        .base_side(
            BaseSide::header("counterparty")
                .fixed()
                .message("Повернення введено на підставі «{base}», де покупець — «{expected}»: воно повертає товари саме цієї реалізації, а не «{value}»"),
        )
        .base_side(
            BaseSide::header("contract")
                .fixed()
                .message("Повернення має бути за тим самим договором, що й {base}: «{expected}», а не «{value}»"),
        )
        .command(
            DocumentCommand::new(crate::usecases::BASIS_FILL, "Заповнити за реалізацією")
                .hint("Рядки — товари реалізації, ще не повернуті покупцем, за цінами реалізації (з урахуванням коригувань); наявні рядки замінюються (Alt+F)")
                .needs(&["sale"]),
        )
        .header_of::<CustomerReturnHeader>()
        // Semantic groups; the buyer, the contract and the warehouse are the return itself, the
        // sale is its basis.
        .facet("Підстава", &["sale", "reason"])
        .facet("Податки", &["vatMode"])
        .facet("Розрахунки", &["currency", "currencyRate", "creditAsAdvance"])
        .tables_of::<CustomerReturnTables>()
        .totals_of::<TradeTotals>()
    }

    /// The hryvnia VAT base and VAT of a document in the currency of its contract
    /// (`totals.baseUah`, `totals.vatUah`) come from the document's supply events. The advance it
    /// offsets changes them, so they are derived again before every posting, including a group
    /// repost after the advance changed (`common::put_uah_vat`).
    fn derive_totals(&self, ctx: &ReadCtx<'_>, doc: &mut Document) -> Result<()> {
        super::common::put_uah_vat(ctx, doc)
    }

    fn fill(&self, ctx: &dyn engine::InteractiveReads, doc: &mut Document) -> Result<()> {
        fill_prices_from_base(ctx, doc, CUSTOMER_RETURN)?;
        recalc_tables(ctx, doc, &[GOODS])?;
        fill_sale_cost(ctx, doc)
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
        out.notices(return_price_warnings(ctx, doc, CUSTOMER_RETURN)?);
        // With no NBU rate on the date, shows the very text with which posting rejects the
        // document.
        out.notices(super::common::currency_rate_warning(ctx, doc)?);
        Ok(())
    }

    /// On posting, compares the prices of a return of a sale with the prices after the sale's
    /// posted adjustments ([`return_price_posting_warnings`], which reads other documents).
    fn check_books(
        &self,
        ctx: &dyn PostingReads,
        doc: &Document,
        phase: Phase,
        out: &mut DocChecks,
    ) -> Result<()> {
        if phase == Phase::Commit && out.shows_warnings() {
            out.notices(return_price_posting_warnings(ctx, doc, CUSTOMER_RETURN)?);
            // The goods back cover a negative balance of their item.
            if let Some(warehouse) = doc.header.read(model::CustomerReturnHeader::F.warehouse)? {
                out.notices(engine::stock::negative_cover_row_warnings(
                    ctx,
                    doc,
                    (
                        model::CustomerReturnTables::F.goods.name(),
                        model::CustomerReturnGoodsRow::F.item.name(),
                    ),
                    "Товари",
                    warehouse.id(),
                )?);
            }
        }
        Ok(())
    }

    fn post(&self, ctx: &PostingCtx<'_>, doc: &Document) -> Result<MovementSet> {
        posting::post(ctx, doc)
    }
}

/// The document's supply lines for its tax invoice (`engine::vat::supply`): the returned goods.
impl engine::vat::supply::SupplyLines for CustomerReturn {
    fn supply_lines(
        ctx: &dyn engine::BoundedReads,
        doc: &engine::document::Document,
    ) -> engine::error::Result<Vec<engine::vat::supply::SupplyLine>> {
        engine::vat::supply::item_lines(ctx, doc, &[])
    }
}
