//! «Валовий прибуток за номенклатурою» (`trade.sales_gross_profit`): revenue without VAT minus
//! returns and the cost of sales, by item (with its unit), with drill-down to the documents.
//!
//! The figures come from the ledger entries (both primary and calculator ones) of the posted sales,
//! customer returns and sales adjustments (discounts after the shipment) in the period: revenue is
//! the net credit of 70x except 704/705, returns and discounts are the net debit of 704, and cost
//! is the net debit of 90x. Sales of materials and low-value items (other current assets,
//! Інструкція 291: revenue 712, cost 943) are included too. Their entries carry income and expense
//! items, so the revenue of a document is spread over its rows of materials and low-value items by
//! their amounts without VAT, and the cost goes to the row of its costing request.

use std::collections::BTreeMap;

use engine::accounting::reports::PeriodParams;
use engine::accounting::reports::params::read;
use engine::core_catalogs::ItemData;
use engine::kinds::Counterparty;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::stock::COSTING;
use engine::typed::{
    FieldSet, Ref, ReportParams, ReportRow, ReportRowValues, ReportTotals, TypedRow,
};

use crate::documents::codes::{CUSTOMER_RETURN, SALES_ADJUSTMENT, SALES_INVOICE};
use crate::documents::common::{GOODS, SERVICES};
use crate::documents::model::GoodsRow;
use crate::documents::sales_adjustment::AdjustmentGoodsRow;

/// Report code.
const CODE: &str = "trade.sales_gross_profit";
/// The report title.
const TITLE: &str = "Валовий прибуток за номенклатурою";

pub struct GrossProfitReport;

/// The report parameters: the period and the counterparty (blank for all of them).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct GrossProfitParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Контрагент")]
    pub counterparty: Option<Ref<Counterparty>>,
}

/// A row of the report: an item (the group: its name, its unit and its totals) or a document
/// of it.
#[derive(ReportRow, Debug, Default, Clone)]
struct GrossProfitRow {
    #[column(label = "Номенклатура / документ")]
    name: String,
    /// An item's quantity is in its unit (кг, шт, послуга), because a number alone does not say
    /// what was sold; only the item row has the unit cell.
    #[column(label = "Од.")]
    unit: Option<String>,
    #[column(label = "Кількість")]
    qty: Option<Qty>,
    #[column(label = "Виручка без ПДВ")]
    revenue: Option<Amount>,
    #[column(label = "Повернення без ПДВ")]
    returns: Option<Amount>,
    #[column(label = "Собівартість")]
    cost: Option<Amount>,
    #[column(label = "Валовий прибуток")]
    profit: Option<Amount>,
    #[column(label = "Рентабельність, %")]
    margin: Option<Amount>,
}

/// The report totals over all items, zeros kept.
#[derive(ReportTotals, Debug, Default, Clone)]
#[totals(of = GrossProfitRow)]
struct GrossProfitTotals {
    qty: Option<Qty>,
    revenue: Option<Amount>,
    returns: Option<Amount>,
    cost: Option<Amount>,
    profit: Option<Amount>,
    margin: Option<Amount>,
}

/// A turnover cell: a zero is blank.
fn flow<T: ColumnZero>(v: T) -> Option<T> {
    (!v.is_zero_value()).then_some(v)
}

/// A value whose zero shows as a blank cell in a turnover column.
trait ColumnZero: Copy {
    fn is_zero_value(&self) -> bool;
}

impl ColumnZero for Amount {
    fn is_zero_value(&self) -> bool {
        self.is_zero()
    }
}

impl ColumnZero for Qty {
    fn is_zero_value(&self) -> bool {
        self.is_zero()
    }
}

/// The item's unit name (`кг`), or empty if it has no unit.
fn unit_of(ctx: &ReadCtx<'_>, item: &Id) -> Result<String> {
    Ok(match ctx.catalog_item_opt(item)? {
        Some(it) => match it.data.read(ItemData::F.unit)? {
            Some(u) => ctx.repr(&u.id().to_string())?,
            None => String::new(),
        },
        None => String::new(),
    })
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Figures {
    pub qty: Qty,
    pub revenue: Amount,
    pub returns: Amount,
    pub cost: Amount,
}

impl Figures {
    pub fn profit(&self) -> Amount {
        self.revenue - self.returns - self.cost
    }

    /// Gross margin in percent of net revenue (revenue − returns); zero without revenue.
    pub fn margin(&self) -> Amount {
        let net = self.revenue - self.returns;
        if net.is_zero() {
            return Amount::ZERO;
        }
        Amount::new(self.profit().decimal() * Decimal::from(100) / net.decimal())
    }

    fn add(&mut self, o: &Figures) {
        self.qty += o.qty;
        self.revenue += o.revenue;
        self.returns += o.returns;
        self.cost += o.cost;
    }

    /// The row of these figures, named `name` (zeros blank).
    fn row(&self, name: String, unit: Option<String>) -> GrossProfitRow {
        GrossProfitRow {
            name,
            unit,
            qty: flow(self.qty),
            revenue: flow(self.revenue),
            returns: flow(self.returns),
            cost: flow(self.cost),
            profit: flow(self.profit()),
            margin: flow(self.margin()),
        }
    }

    /// These figures as totals (zeros kept).
    fn totals(&self) -> GrossProfitTotals {
        GrossProfitTotals {
            qty: Some(self.qty),
            revenue: Some(self.revenue),
            returns: Some(self.returns),
            cost: Some(self.cost),
            profit: Some(self.profit()),
            margin: Some(self.margin()),
        }
    }
}

/// Classifies one side of an entry: adds its amount to the figures of the item in `sub`.
fn classify(
    chart: &Chart,
    account: &str,
    sub: Option<&str>,
    debit: bool,
    amount: Amount,
    out: &mut BTreeMap<Id, Figures>,
) -> Result<()> {
    if account.is_empty() {
        return Ok(());
    }
    let returns = chart.is_under(account, engine::acc::REVENUE_DEDUCTIONS.code());
    let revenue = !returns
        && chart.is_under(account, engine::acc::SALES_REVENUE.code())
        && !chart.is_under(account, engine::acc::REINSURANCE.code());
    let cost = chart.is_under(account, engine::acc::COST_OF_SALES.code());
    if !(returns || revenue || cost) {
        return Ok(());
    }
    // The analytics of 70, 704 and 90 is a reference to an item (the chart, `(Option<Item>,)`).
    // Blank means the entry is not by item. A text that is not an id means damaged books and is an
    // error, not «not by item», which would drop the sum from the report.
    let Some(item) = engine::stored_id(sub, "аналітика рахунку «Номенклатура» проводки")?
    else {
        return Ok(());
    };
    let signed = if debit { amount } else { -amount };
    let fig = out.entry(item).or_default();
    if returns {
        fig.returns += signed;
    } else if revenue {
        fig.revenue -= signed;
    } else {
        fig.cost += signed;
    }
    Ok(())
}

/// Revenue (712) and cost (943) of materials and low-value items in a sale or a return. The revenue
/// and primary cost entries are spread over the rows of such items by their amounts without VAT; a
/// costing entry goes to the row of its request (line = row + 1).
fn other_current_assets(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    doc: &Document,
    is_return: bool,
    out: &mut BTreeMap<Id, Figures>,
) -> Result<()> {
    let rows = doc.rows(GOODS);
    let mut weights: Vec<Decimal> = Vec::with_capacity(rows.len());
    let mut items: Vec<Option<Id>> = Vec::with_capacity(rows.len());
    for row in rows {
        let item = row.read(GoodsRow::F.item)?.map(|r| r.id());
        let other = match item {
            Some(id) => match ctx.catalog_item_opt(&id)? {
                Some(it) => matches!(
                    engine::core_catalogs::ItemKind::of(&it)?,
                    engine::core_catalogs::ItemKind::Material
                        | engine::core_catalogs::ItemKind::LowValue
                ),
                None => false,
            },
            None => false,
        };
        // The amounts of the row are in the currency of the contract (a sale, a return, an
        // adjustment: rows of three structures), the number is taken.
        let net = row.get_amount("total")? - row.get_amount("vat")?;
        weights.push(if other { net.decimal() } else { Decimal::ZERO });
        items.push(if other { item } else { None });
    }
    if items.iter().all(Option::is_none) {
        return Ok(());
    }
    let (mut revenue, mut spread_cost) = (Amount::ZERO, Amount::ZERO);
    for e in ctx.recorder_entries(&doc.id)? {
        let (dr, cr, a) = (&e.entry.dr, &e.entry.cr, e.entry.amount);
        if chart.is_under(cr, engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.code()) {
            revenue += a;
        }
        if chart.is_under(dr, engine::acc::OTHER_CURRENT_ASSET_SALES_INCOME.code()) {
            revenue -= a;
        }
        if chart.is_under(dr, engine::acc::COST_OF_MATERIALS_SOLD.code()) {
            match usize::try_from(e.line_no - 1)
                // saturate: a costing entry of line 0 (the header) is spread over the items, like
                // an entry with no line
                .ok()
                .filter(|_| e.source == COSTING)
                .and_then(|i| items.get(i).copied().flatten())
            {
                Some(item) => out.entry(item).or_default().cost += a,
                None => spread_cost += a,
            }
        }
        if chart.is_under(cr, engine::acc::COST_OF_MATERIALS_SOLD.code()) {
            spread_cost -= a;
        }
    }
    let spread = |total: Amount| -> Result<Vec<Amount>> {
        if total.is_zero() || weights.iter().all(|w| w.is_zero()) {
            return Ok(vec![Amount::ZERO; weights.len()]);
        }
        Ok(Amount::allocate(total, &weights)?)
    };
    for ((item, r), c) in items.iter().zip(spread(revenue)?).zip(spread(spread_cost)?) {
        let Some(item) = item else { continue };
        let fig = out.entry(*item).or_default();
        if is_return {
            fig.returns -= r;
        } else {
            fig.revenue += r;
        }
        fig.cost += c;
    }
    Ok(())
}

impl Report for GrossProfitReport {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(CODE, TITLE)
            .keywords(&[
                "продажі",
                "продали",
                "виручка",
                "собівартість",
                "кількість проданого",
            ])
            .params(GrossProfitParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: GrossProfitParams = read(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let docs = ctx.all_documents(&DocFilter {
            org: Some(org),
            types: Some(vec![
                SALES_INVOICE.into(),
                CUSTOMER_RETURN.into(),
                SALES_ADJUSTMENT.into(),
            ]),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            counterparty: p.counterparty.map(|c| c.id()),
            ascending: true,
            ..Default::default()
        })?;
        let chart = ctx.chart()?;
        // Item → document → figures.
        let mut by_item: BTreeMap<Id, Vec<(Document, Figures)>> = BTreeMap::new();
        for doc in docs {
            let mut figs: BTreeMap<Id, Figures> = BTreeMap::new();
            for e in ctx.recorder_entries(&doc.id)? {
                let e = e.entry;
                classify(
                    &chart,
                    &e.dr,
                    e.dr_sub[0].as_deref(),
                    true,
                    e.amount,
                    &mut figs,
                )?;
                classify(
                    &chart,
                    &e.cr,
                    e.cr_sub[0].as_deref(),
                    false,
                    e.amount,
                    &mut figs,
                )?;
            }
            let adjustment = doc.doc_type == SALES_ADJUSTMENT;
            let is_return = doc.doc_type == CUSTOMER_RETURN || adjustment;
            other_current_assets(ctx, &chart, &doc, is_return, &mut figs)?;
            let f = AdjustmentGoodsRow::F;
            let qty_at = |row: &Row, field| -> Result<Qty> {
                // saturate: a missing quantity in a saved row reads as zero (the lenient reading)
                Ok(row.read(field)?.unwrap_or(Qty::ZERO))
            };
            for table in [GOODS, SERVICES] {
                for row in doc.rows(table) {
                    if let Some(item) = row.read(GoodsRow::F.item)? {
                        let item = item.id();
                        let q = qty_at(row, f.qty)?;
                        // An adjustment changes the volume of services only (after − before).
                        figs.entry(item).or_default().qty += if adjustment {
                            q - qty_at(row, f.qty_before)?
                        } else if is_return {
                            -q
                        } else {
                            q
                        };
                    }
                }
            }
            for (item, f) in figs {
                by_item.entry(item).or_default().push((doc.clone(), f));
            }
        }
        let names = ctx.names();
        let mut result =
            ReportResult::new(TITLE, period_subtitle(from, to), GrossProfitRow::columns());
        let c = GrossProfitRow::F;
        // A document row leads to its document from all these cells, but only the name looks like a
        // link.
        let drilled = [
            c.qty.name(),
            c.revenue.name(),
            c.returns.name(),
            c.cost.name(),
            c.profit.name(),
        ];
        let mut total = Figures::default();
        let mut rows: Vec<(String, ReportRow)> = Vec::new();
        for (item, docs) in by_item {
            let mut item_total = Figures::default();
            let mut children = Vec::new();
            for (doc, f) in docs {
                item_total.add(&f);
                let title = ctx
                    .document_title(&doc.id)?
                    .unwrap_or_else(|| doc.number.clone());
                children.push(ReportRow::of(1, &f.row(title, None)).drill_row(
                    c.name.name(),
                    &drilled,
                    &Drill::document(doc.id),
                ));
            }
            total.add(&item_total);
            let name = names.get(&item.to_string());
            let mut row =
                ReportRow::of(0, &item_total.row(name.clone(), Some(unit_of(ctx, &item)?)))
                    .style(RowStyle::Group);
            row.children = children;
            rows.push((name, row));
        }
        rows.sort_by_cached_key(|(name, _)| engine::catalog::uk_sort_key(name));
        result.rows = rows.into_iter().map(|(_, r)| r).collect();
        result.set_totals(&total.totals());
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::testing::amount;

    #[test]
    fn profit_and_margin() {
        let f = Figures {
            qty: Qty::from_int(3),
            revenue: amount("1000"),
            returns: amount("200"),
            cost: amount("500"),
        };
        // 1000 − 200 − 500 = 300; 300 / 800 = 37.5 %
        assert_eq!(f.profit(), amount("300"));
        assert_eq!(f.margin(), amount("37.50"));
        assert_eq!(Figures::default().margin(), Amount::ZERO);
    }
}
