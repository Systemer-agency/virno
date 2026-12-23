//! «Уцінка запасів до чистої вартості реалізації» (`inventory.writedowns`): the period's
//! write-downs and restorations by document, with drill-down to the document.

use std::collections::BTreeMap;

use engine::accounting::reports::PeriodParams;
use engine::core_catalogs::Warehouse;
use engine::prelude::*;
use engine::report::period_subtitle;
use engine::typed::{
    FieldSet, Ref, ReportParams, ReportRow as TypedReportRow, ReportRowValues, TypedRow,
};

use crate::documents::inventory_writedown::{InventoryWritedown, WRITEDOWN_ACCOUNT};
use crate::domain::costing::SOURCE;
use crate::model::SECTION;

/// Report parameters: the period and the warehouse (blank means all).
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub struct WritedownsParams {
    #[field(flatten)]
    pub period: PeriodParams,
    #[field(label = "Склад")]
    pub warehouse: Option<Ref<Warehouse>>,
}

/// The columns of the report: a document (its write-down and restoration) or an item of it.
// The structure only defines the columns. Rows are built cell by cell: in an item row the NRV cells
// come after the write-down and restoration, the order of the stored reports.
#[derive(TypedReportRow)]
struct WritedownColumns {
    #[column(label = "Документ / номенклатура")]
    name: String,
    #[column(label = "Кількість")]
    qty: Qty,
    #[column(label = "ЧВР одиниці")]
    nrv_price: Price,
    #[column(label = "Чиста вартість реалізації")]
    nrv_amount: Amount,
    #[column(label = "Уцінка (Дт 946)")]
    writedown: Amount,
    #[column(label = "Відновлення (Кт 71)")]
    restoration: Amount,
}

/// The class of other operating income a restoration is credited to (П(С)БО 9 п. 28).
const INCOME_CLASS: &str = "71";

/// Code of the report of write-downs to net realisable value.
pub const WRITEDOWNS_REPORT: &str = "inventory.writedowns";

/// «Уцінка запасів до чистої вартості реалізації»: the period's write-downs (Dt 946) and
/// restorations (Ct 71x) by document and item, with drill-down to the document. Figures come from
/// the entries the `inventory.costing` calculator wrote for posted `inventory.writedown` documents,
/// so they follow the final cost.
pub struct WritedownsReport;

impl Report for WritedownsReport {
    fn meta(&self) -> ReportMeta {
        let params = WritedownsParams::field_metas();
        ReportMeta::of(
            WRITEDOWNS_REPORT,
            "Уцінка запасів до чистої вартості реалізації",
        )
        .params(params)
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = WritedownsParams::from_params(params)?;
        let org = p.period.org();
        let (from, to) = p.period.range()?;
        let warehouse = p.warehouse;
        // The posted write-downs, read by their structure (`engine::typed`).
        let docs = ctx.find::<InventoryWritedown>(&DocFilter {
            org: Some(org),
            from: Some(from),
            to: Some(to),
            status: Some(DocStatus::Posted),
            ascending: true,
            ..Default::default()
        })?;
        let names = ctx.names();
        let mut result = ReportResult::new(
            "Уцінка запасів до чистої вартості реалізації",
            period_subtitle(from, to),
            WritedownColumns::columns(),
        );
        let c = WritedownColumns::F;
        let (mut total_down, mut total_up) = (Amount::ZERO, Amount::ZERO);
        for wd in docs {
            if warehouse.is_some_and(|w| w != wd.header.warehouse) {
                continue;
            }
            let doc = &wd.doc;
            let mut by_line: BTreeMap<i64, (Amount, Amount)> = BTreeMap::new();
            for e in ctx.recorder_entries(&doc.id)? {
                if e.source != SOURCE {
                    continue;
                }
                let slot = by_line.entry(e.line_no).or_default();
                if e.entry.dr == WRITEDOWN_ACCOUNT {
                    slot.0 += e.entry.amount;
                } else if e.entry.cr.starts_with(INCOME_CLASS) {
                    slot.1 += e.entry.amount;
                }
            }
            let drill = Drill::document(doc.id);
            let title = ctx
                .document_title(&doc.id)?
                .unwrap_or_else(|| doc.number.clone());
            let (mut doc_down, mut doc_up) = (Amount::ZERO, Amount::ZERO);
            let mut children = Vec::new();
            for (i, row) in wd.tables.goods.iter().enumerate() {
                let line = kernel::count::line_no(i);
                // saturate: a line without a revaluation movement (its net realisable value equals the cost) shows no writedown or restoration
                let (down, up) = by_line.get(&line).copied().unwrap_or_default();
                doc_down += down;
                doc_up += up;
                let qty = row.qty;
                let item = row.item.id().to_string();
                let mut r = ReportRow::new(1)
                    .cell(c.name.name(), names.get(&item))
                    .qty(c.qty.name(), qty)
                    .amount(c.writedown.name(), down)
                    .amount(c.restoration.name(), up);
                let nrv = row.nrv_price;
                r = r
                    .cell(c.nrv_price.name(), nrv)
                    .amount(c.nrv_amount.name(), nrv * qty);
                children.push(r.drill_row(
                    c.name.name(),
                    &[c.writedown.name(), c.restoration.name()],
                    &drill,
                ));
            }
            total_down += doc_down;
            total_up += doc_up;
            let mut row = ReportRow::new(0)
                .style(RowStyle::Group)
                .cell(c.name.name(), title)
                .amount(c.writedown.name(), doc_down)
                .amount(c.restoration.name(), doc_up)
                .drill_row(
                    c.name.name(),
                    &[c.writedown.name(), c.restoration.name()],
                    &drill,
                );
            row.children = children;
            result.rows.push(row);
        }
        result.totals.write(c.writedown, total_down);
        result.totals.write(c.restoration, total_up);
        Ok(result)
    }
}

/// Where the report appears in the menu, in order. Registered with the report as `Menu::place`: the
/// metadata do not place the type.
pub(crate) fn placements() -> [Placement; 1] {
    [Placement::new(SECTION, "reports", 30)]
}
