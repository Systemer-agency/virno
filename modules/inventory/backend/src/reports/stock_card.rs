//! «Картка складського обліку» (`inventory.stock_card`): the movements of the period with a running
//! balance, drill-down to the document.

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::accounting::reports::PeriodParams;
use engine::core_catalogs::{Item, Warehouse};
use engine::prelude::*;
use engine::report::{period_subtitle, std_params};
use engine::stock::register::StockRecord;
use engine::typed::{
    FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, TypedRow,
};

use super::{stock_filter, stock_item_param};

/// Code of the report.
pub const STOCK_CARD: &str = "inventory.stock_card";

/// Label of the [`engine::stock::STORNO`] mark of a movement, used in the error for a damaged one.
const STORNO_LABEL: &str = "Червоне сторно собівартості";

/// «Картка складського обліку».
pub struct StockCard;

/// Card parameters: the period, the warehouse and the item (blank means all).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct StockCardParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Склад")]
    pub warehouse: Option<Ref<Warehouse>>,
    #[field(label = "Номенклатура", meta = stock_item_param)]
    pub item: Option<Ref<Item>>,
}

/// Builds the card parameters for a warehouse and an item over a period (for a drill-down or a link
/// from a closing diagnostic): the organization and the period, plus the warehouse and the item if
/// given.
pub fn card_params(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    warehouse: Option<Ref<Warehouse>>,
    item: Option<Ref<Item>>,
) -> Value {
    let f = StockCardParams::F;
    let mut extra = Row::new();
    extra.write_opt(f.warehouse, warehouse);
    extra.write_opt(f.item, item);
    std_params(org, from, to, Value::Object(extra))
}

/// Builds the drill-down to the card of `item` in `warehouse` (values of the dimensions of `stock`)
/// over a period: the card that reports of other modules open (`engine::stock::StockCardExt`).
pub(crate) fn card_drill(
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
    warehouse: &str,
    item: &str,
) -> Drill {
    let f = StockCardParams::F;
    let mut extra = Row::new();
    extra.insert(
        f.warehouse.name().to_string(),
        Value::String(warehouse.to_string()),
    );
    extra.insert(f.item.name().to_string(), Value::String(item.to_string()));
    Drill::report(STOCK_CARD, std_params(org, from, to, Value::Object(extra)))
}

/// The columns of the card (М-12): the date, the document, the warehouse and the item (when the
/// parameters do not fix them), the receipt, the issue and the remainder after each movement.
// The structure only defines the columns. Rows are built cell by cell: in a movement row the
// warehouse and item cells come after the balance, the order of the stored reports.
#[derive(TypedReportRow)]
struct CardColumns {
    #[column(label = "Дата")]
    date: NaiveDate,
    #[column(label = "Документ")]
    document: String,
    #[column(label = "Склад")]
    warehouse: String,
    #[column(label = "Номенклатура")]
    item: String,
    #[column(label = "Надходження, к-сть")]
    in_qty: Qty,
    #[column(label = "Надходження, сума")]
    in_amount: Amount,
    #[column(label = "Витрата, к-сть")]
    out_qty: Qty,
    #[column(label = "Витрата, сума")]
    out_amount: Amount,
    /// The remainder after each movement (М-12 «Залишок»): a state, shown at zero too.
    #[column(label = "Залишок, к-сть", state)]
    bal_qty: Qty,
    #[column(label = "Залишок, сума", state)]
    bal_amount: Amount,
}

#[derive(Default)]
struct CardLine {
    in_qty: Qty,
    in_amount: Amount,
    out_qty: Qty,
    out_amount: Amount,
}

impl Report for StockCard {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(STOCK_CARD, "Картка складського обліку")
            .params(StockCardParams::field_metas())
            // Chronological with the balance after each movement: rows are not sorted.
            .sortable(false)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StockCardParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let (warehouse, item) = (p.warehouse, p.item);
        let filter = stock_filter(warehouse, item);
        let names = ctx.names();
        let s = StockRecord::F;
        let start = MomentBound::start_of_day(from);
        let opening = ctx.balance_total(StockRecord::CODE, &org, start, &filter)?;
        let movements = ctx.movements(
            &MovementQuery::new(StockRecord::CODE, org)
                .filter(filter)
                .after(start)
                .through(MomentBound::end_of_day(to)),
        )?;
        // One line per (moment, document, warehouse, item) in timeline order.
        let mut lines: BTreeMap<(Moment, Id, String, String), CardLine> = BTreeMap::new();
        for m in movements {
            let wh = m
                .row
                .dim(s.warehouse.name())
                // saturate: the stock register always writes the warehouse and the item
                .unwrap_or_default()
                .to_string();
            // saturate: the stock register always writes the item
            let it = m.row.dim(s.item.name()).unwrap_or_default().to_string();
            let line = lines.entry((m.moment, m.recorder_id, wh, it)).or_default();
            let (q, a) = (m.row.qty(s.qty.name())?, m.row.amount(s.amount.name())?);
            // A red storno of the cost (a correction of an issue by a cheaper receipt) is a
            // negative issue (or a negative receipt), as in the turnovers of the stock account, not
            // a movement the other way.
            let storno = engine::fields::value::boolean(
                engine::stock::STORNO,
                STORNO_LABEL,
                m.attrs.as_ref().and_then(|x| x.get(engine::stock::STORNO)),
            )? == Some(true);
            match (m.sign > 0, storno) {
                (true, false) => {
                    line.in_qty += q;
                    line.in_amount += a;
                }
                (false, false) => {
                    line.out_qty += q;
                    line.out_amount += a;
                }
                (true, true) => line.out_amount -= a,
                (false, true) => line.in_amount -= a,
            }
        }
        let mut subtitle = period_subtitle(from, to);
        for id in [warehouse.map(|w| w.id()), item.map(|i| i.id())]
            .into_iter()
            .flatten()
        {
            subtitle.push_str(", ");
            subtitle.push_str(&names.get(&id.to_string()));
        }
        let c = CardColumns::F;
        // The warehouse and the item are columns only when the parameters do not fix them.
        let columns: Vec<Column> = CardColumns::columns()
            .into_iter()
            .filter(|col| {
                (col.key != c.warehouse.name() || warehouse.is_none())
                    && (col.key != c.item.name() || item.is_none())
            })
            .collect();
        let mut result = ReportResult::new("Картка складського обліку", subtitle, columns);
        let mut bal_qty = opening.qty(s.qty.name())?;
        let mut bal_amount = opening.amount(s.amount.name())?;
        result.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Group)
                .cell(c.document.name(), "Залишок на початок періоду")
                .state_qty(c.bal_qty.name(), bal_qty)
                .state(c.bal_amount.name(), bal_amount),
        );
        let mut total = CardLine::default();
        for ((moment, recorder, wh, it), l) in lines {
            bal_qty += l.in_qty - l.out_qty;
            bal_amount += l.in_amount - l.out_amount;
            total.in_qty += l.in_qty;
            total.in_amount += l.in_amount;
            total.out_qty += l.out_qty;
            total.out_amount += l.out_amount;
            let title = ctx
                .document_title(&recorder)?
                .unwrap_or_else(|| recorder.to_string());
            let drill = Drill::document(recorder);
            let mut row = ReportRow::new(0)
                .cell(c.date.name(), moment.date)
                .cell(c.document.name(), title)
                .qty(c.in_qty.name(), l.in_qty)
                .amount(c.in_amount.name(), l.in_amount)
                .qty(c.out_qty.name(), l.out_qty)
                .amount(c.out_amount.name(), l.out_amount)
                .state_qty(c.bal_qty.name(), bal_qty)
                .state(c.bal_amount.name(), bal_amount)
                .drill_row(
                    c.document.name(),
                    &[
                        c.in_qty.name(),
                        c.in_amount.name(),
                        c.out_qty.name(),
                        c.out_amount.name(),
                    ],
                    &drill,
                );
            if warehouse.is_none() {
                row = row.cell(c.warehouse.name(), names.get(&wh));
            }
            if item.is_none() {
                row = row.cell(c.item.name(), names.get(&it));
            }
            result.rows.push(row);
        }
        result.rows.push(
            ReportRow::new(0)
                .style(RowStyle::Total)
                .cell(c.document.name(), "Залишок на кінець періоду")
                .qty(c.in_qty.name(), total.in_qty)
                .amount(c.in_amount.name(), total.in_amount)
                .qty(c.out_qty.name(), total.out_qty)
                .amount(c.out_amount.name(), total.out_amount)
                .state_qty(c.bal_qty.name(), bal_qty)
                .state(c.bal_amount.name(), bal_amount),
        );
        let t = &mut result.totals;
        t.write(c.in_qty, total.in_qty);
        t.write(c.in_amount, total.in_amount);
        t.write(c.out_qty, total.out_qty);
        t.write(c.out_amount, total.out_amount);
        t.write(c.bal_qty, bal_qty);
        t.write(c.bal_amount, bal_amount);
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_drill_of_other_modules_is_the_card_of_the_warehouse_and_the_item() {
        let (org, wh, item) = (Id::new(), Id::new(), Id::new());
        let (from, to) = (
            NaiveDate::from_ymd_opt(2026, 11, 1).unwrap(),
            NaiveDate::from_ymd_opt(2026, 11, 30).unwrap(),
        );
        // A drill from another module passes the card the same parameters as the drill-downs of
        // this module (`inventory.stock_balance`): the period, the warehouse and the item.
        assert_eq!(
            card_drill(&org, from, to, &wh.to_string(), &item.to_string()),
            Drill::report(
                STOCK_CARD,
                card_params(&org, from, to, Some(Ref::new(wh)), Some(Ref::new(item)))
            )
        );
    }
}
