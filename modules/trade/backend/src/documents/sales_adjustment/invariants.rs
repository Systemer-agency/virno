//! Invariants of «Коригування реалізації» over its structure (`engine::typed::DocInvariants`): the
//! sale (posted, of the organization, not later), every row against its row of the sale, and the
//! direction of the change (a price decrease or increase; the quantity of goods changes only
//! through a return). The pipeline runs them on posting with the generic checks, reporting all
//! errors together (1001).

use std::collections::BTreeSet;

use engine::format;
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{DocDraft, DocInvariants, Kind, Ref, TableId, draft_in};
use engine::vat::VatRate;

use super::lines::line_index;
use super::model::{
    AdjustmentGoodsRow, AdjustmentGoodsRowDraft, AdjustmentKind, AdjustmentServiceRowDraft,
    SalesAdjustment, SalesAdjustmentHeader, SalesAdjustmentTables,
};
use crate::documents::common::{
    LineDraft, Side, VatMode, collect, compute_line, doc_vat_mode, effective_rate_of, load_deal,
};
use crate::documents::sales_invoice::SalesInvoice;

/// An adjustment row read as a draft, for goods and services alike: the sale row it changes, and
/// the quantity and price before and after.
trait AdjustmentLine {
    fn item(&self) -> Option<Ref<Item>>;
    fn sale_line(&self) -> Option<i64>;
    fn qty(&self) -> Option<Qty>;
    fn qty_before(&self) -> Option<Qty>;
    fn price(&self) -> Option<Price>;
    fn price_before(&self) -> Option<Price>;
    fn rate(&self) -> Option<VatRate>;
}

macro_rules! adjustment_line {
    ($($draft:ty),*) => {
        $(
            impl AdjustmentLine for $draft {
                fn item(&self) -> Option<Ref<Item>> {
                    self.item
                }
                fn sale_line(&self) -> Option<i64> {
                    self.sale_line
                }
                fn qty(&self) -> Option<Qty> {
                    self.qty
                }
                fn qty_before(&self) -> Option<Qty> {
                    self.qty_before
                }
                fn price(&self) -> Option<Price> {
                    self.price
                }
                fn price_before(&self) -> Option<Price> {
                    self.price_before
                }
                fn rate(&self) -> Option<VatRate> {
                    self.change.vat_rate
                }
            }
        )*
    };
}
adjustment_line!(AdjustmentGoodsRowDraft, AdjustmentServiceRowDraft);

/// A number in a row: zero if missing or empty, as `Fields` reads numbers
/// (`engine::meta::fields::value`).
fn qty_of(q: Option<Qty>) -> Qty {
    // saturate: a missing or empty number of a row is zero (the lenient reading)
    q.unwrap_or(Qty::ZERO)
}

/// [`qty_of`] of a price.
fn price_of(p: Option<Price>) -> Price {
    // saturate: a missing or empty price of a row is zero (the lenient reading)
    p.unwrap_or(Price::ZERO)
}

/// The adjustment's sale read as a draft (its rows by table).
type SaleDraft = DocDraft<SalesInvoice>;

/// Read as a draft: its errors are reported together with the generic ones.
impl DocInvariants for SalesAdjustment {
    type Reading = DocDraft<SalesAdjustment>;

    // Invariants run when the document is saved or posted (Phase::Commit), with posting reads.
    fn check_reads(
        doc: &Self::Reading,
        ctx: &dyn engine::PostingReads,
        errors: &mut Vec<FieldError>,
    ) -> Result<()> {
        let (h, t) = (SalesAdjustmentHeader::F, SalesAdjustmentTables::F);
        let sale = match doc.header.sale {
            None => {
                errors.push(h.sale.error("Вкажіть реалізацію, ціну якої коригуєте"));
                None
            }
            Some(r) => match ctx.document_opt(&r.id())? {
                Some(d) if d.doc_type == SalesInvoice::CODE => Some(d),
                Some(_) | None => {
                    errors.push(
                        h.sale
                            .error("Коригувати можна лише документ «Реалізація товарів і послуг»"),
                    );
                    None
                }
            },
        };
        if let Some(sale) = &sale {
            check_sale(ctx, &doc.doc, sale, errors)?;
            super::equivalent::check(ctx, &doc.doc, sale, errors)?;
        }
        collect(
            errors,
            load_deal(
                ctx,
                &doc.doc,
                Side::Customer,
                h.counterparty.name(),
                h.contract.name(),
            ),
        )?;
        let (goods, services) = (&doc.tables.goods, &doc.tables.services);
        if goods.is_empty() && services.is_empty() {
            errors.push(FieldError::new(
                t.goods.name(),
                "Додайте рядки реалізації, ціна яких зменшується",
            ));
        }
        let sale = sale.map(|s| draft_in::<SalesInvoice>(s, &engine::typed::Currencies::of(ctx)));
        let rows = Rows {
            mode: doc_vat_mode(ctx, &doc.doc)?,
            rates: engine::vat::VatRates::on(ctx, doc.doc.date)?,
            increase: doc.header.kind == Some(AdjustmentKind::Increase),
            sale: sale.as_ref(),
        };
        let mut decrease = Amount::ZERO;
        let sale_goods = sale.as_ref().map(|s| s.tables.goods.as_slice());
        let sale_services = sale.as_ref().map(|s| s.tables.services.as_slice());
        decrease += rows.check(t.goods, goods, sale_goods, true, errors);
        decrease += rows.check(t.services, services, sale_services, false, errors);
        if errors.is_empty() && !decrease.is_positive() {
            let table = if goods.is_empty() {
                t.services.name()
            } else {
                t.goods.name()
            };
            errors.push(FieldError::new(
                table,
                if rows.increase {
                    "Ціна не змінилася: збільшувати нічого. Вкажіть нову ціну в колонці «Ціна після»"
                } else {
                    "Ціна і кількість не змінилися: зменшувати нічого. Вкажіть нову ціну в колонці «Ціна після»"
                },
            ));
        }
        Ok(())
    }
}

/// The checks of the rows of an adjustment.
struct Rows<'a> {
    /// The VAT mode of the adjustment (of its sale).
    mode: VatMode,
    /// VAT rates on the adjustment date.
    rates: engine::vat::VatRates,
    /// The price is raised (`kind = INCREASE`).
    increase: bool,
    /// The sale, when it is a sale.
    sale: Option<&'a SaleDraft>,
}

impl Rows<'_> {
    /// Checks the rows of table `table` against `sale_rows`, the rows of the same table in the
    /// sale; returns the decrease of the rows checked to the end (negative for an increase).
    fn check<T, R: AdjustmentLine, S: LineDraft>(
        &self,
        table: TableId<T, impl Sized>,
        rows: &[R],
        sale_rows: Option<&[S]>,
        goods: bool,
        errors: &mut Vec<FieldError>,
    ) -> Amount {
        let f = AdjustmentGoodsRow::F;
        let label = table.label();
        let mut decrease = Amount::ZERO;
        let mut seen: BTreeSet<usize> = BTreeSet::new();
        for (i, row) in rows.iter().enumerate() {
            if let (Some(sale), Some(sale_rows)) = (self.sale, sale_rows) {
                let line = line_index(row.sale_line());
                match line.and_then(|n| sale_rows.get(n).map(|src| (n, src))) {
                    None => {
                        errors.push(table.row_error(
                            i,
                            f.item,
                            format!(
                                "такого рядка немає на вкладці «{label}» реалізації {}. Створіть коригування на підставі реалізації",
                                sale.doc.number
                            ),
                        ));
                        continue;
                    }
                    Some((n, src)) if src.item() != row.item() => {
                        errors.push(table.row_error(
                            i,
                            f.item,
                            format!(
                                "номенклатура відрізняється від рядка {} реалізації {}",
                                n + 1,
                                sale.doc.number
                            ),
                        ));
                        continue;
                    }
                    Some(_) => {}
                }
                if let Some(n) = line
                    && !seen.insert(n)
                {
                    errors.push(table.row_error(
                        i,
                        f.item,
                        format!(
                            "рядок {} реалізації вже коригується в цьому документі",
                            n + 1
                        ),
                    ));
                }
            }
            let (qty, before_qty) = (qty_of(row.qty()), qty_of(row.qty_before()));
            let (price, before_price) = (price_of(row.price()), price_of(row.price_before()));
            if qty.is_negative() {
                errors.push(table.row_error(i, f.qty, "кількість не може бути від'ємною"));
            }
            if price.is_negative() {
                errors.push(table.row_error(i, f.price, "ціна не може бути від'ємною"));
            }
            if goods && qty != before_qty {
                errors.push(table.row_error(
                    i,
                    f.qty,
                    format!(
                        "кількість відвантаженого товару цим документом не змінюється ({}). Товар, який покупець повертає, оформіть документом «Повернення товарів від покупця»",
                        format::qty(before_qty)
                    ),
                ));
            } else if qty > before_qty {
                errors.push(table.row_error(
                    i,
                    f.qty,
                    format!(
                        "обсяг послуги після коригування ({}) більший, ніж до нього ({}). Додаткові послуги оформіть новою реалізацією",
                        format::qty(qty),
                        format::qty(before_qty)
                    ),
                ));
            }
            // Computes the row's own decrease (before − after). Its sign is that of the change
            // `lines::doc_changes` posts: computing the VAT of a rate over the rows moves only
            // kopecks, never against the change of the volume.
            let rate = effective_rate_of(row.rate(), self.mode);
            let change = compute_line(&self.rates, before_qty, before_price, &rate, self.mode)
                .total
                - compute_line(&self.rates, qty, price, &rate, self.mode).total;
            if self.increase {
                if price < before_price {
                    errors.push(table.row_error(
                        i,
                        f.price,
                        format!(
                            "нова ціна ({}) нижча за ціну до коригування ({}). Для зменшення ціни оберіть вид «Зменшення ціни (кількості послуг)»",
                            format::price(price),
                            format::price(before_price)
                        ),
                    ));
                }
                if !goods && qty != before_qty {
                    errors.push(table.row_error(
                        i,
                        f.qty,
                        format!(
                            "у виді «Збільшення ціни» обсяг послуги не змінюється ({}). Додаткові послуги оформіть новою реалізацією",
                            format::qty(before_qty)
                        ),
                    ));
                }
                decrease -= change;
                continue;
            }
            if price > before_price {
                errors.push(table.row_error(
                    i,
                    f.price,
                    format!(
                        "нова ціна ({}) вища за ціну до коригування ({}). Для збільшення ціни оберіть вид «Збільшення ціни»",
                        format::price(price),
                        format::price(before_price)
                    ),
                ));
            }
            decrease += change;
        }
        decrease
    }
}

/// Checks that the sale is posted, belongs to the same organization and is not later than the
/// adjustment.
fn check_sale(
    ctx: &dyn engine::BoundedReads,
    doc: &Document,
    sale: &Document,
    errors: &mut Vec<FieldError>,
) -> Result<()> {
    let field = SalesAdjustmentHeader::F.sale;
    let title = ctx
        .document_title(&sale.id)?
        .unwrap_or_else(|| sale.number.clone());
    if sale.org != doc.org {
        errors.push(field.error(format!("{title} належить іншій організації")));
        return Ok(());
    }
    if !sale.is_posted() {
        errors.push(field.error(format!(
            "{title} не проведено: коригують лише проведену реалізацію"
        )));
    }
    // The engine checks for a sale dated after the adjustment (`.base_date(…).field(SALE)`), on the
    // same field with the same text.
    Ok(())
}
