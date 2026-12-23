//! «Виконання виробничих замовлень» (`production.orders_progress`): every posted production order
//! dated up to the end of the period with its plan, the output that refers to it up to the end of
//! the period and the remainder. With `overdueOnly`, only the orders that are not closed, whose
//! «Строк виконання» passed before the end of the period while part of the plan is not produced
//! (the «Замовлення після строку» signal of «Виробництво» opens the report this way, as of today).

use std::collections::BTreeMap;

use chrono::NaiveDate;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{FieldSet, RegisterRecord};

use engine::typed::ReportParams;
use serde_json::json;

use super::{RangeParams, name_of, org_range, read_params};
use crate::documents::PRODUCTION_ORDER;
use crate::documents::production_order::{OrderStatus, ProductionOrderHeader};
use crate::model::divisions;
use crate::registers::{OutputRecord, ReleaseKind};

static ORDER: ColumnKey<String> = ColumnKey::flow("order");
static DIVISION: ColumnKey<String> = ColumnKey::flow("division");
static PRODUCT: ColumnKey<String> = ColumnKey::flow("product");
static DUE_DATE: ColumnKey<NaiveDate> = ColumnKey::flow("dueDate");
static STATUS: ColumnKey<String> = ColumnKey::flow("status");
static PLAN: ColumnKey<Qty> = ColumnKey::flow("plan");
static OUTPUT: ColumnKey<Qty> = ColumnKey::flow("output");
/// What is left to produce: a state, 0 when the plan is done.
static REMAINDER: ColumnKey<Qty> = ColumnKey::state("remainder");

/// The parameters: the period and «only after the due date».
#[derive(ReportParams, Debug, Clone, PartialEq)]
pub(crate) struct OrdersProgressParams {
    #[field(flatten)]
    pub range: RangeParams,
    #[field(
        label = "Лише після строку",
        hint = "Невиконані замовлення, строк виконання яких минув до кінця періоду, а продукцію за планом випущено не всю",
        default_value(json!(false))
    )]
    pub overdue_only: bool,
}

pub struct OrdersProgress;

impl Report for OrdersProgress {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            "production.orders_progress",
            "Виконання виробничих замовлень",
        )
        .params(OrdersProgressParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p: OrdersProgressParams = read_params(params)?;
        let (org, from, to) = org_range(&p.range)?;
        let names = ctx.names();
        let mut r = ReportResult::new(
            "Виконання виробничих замовлень",
            engine::report::period_subtitle(from, to),
            vec![
                ORDER.column("Замовлення"),
                DIVISION.column("Підрозділ"),
                PRODUCT.column("Продукт"),
                DUE_DATE.column("Строк"),
                STATUS.column("Стан"),
                PLAN.column("План"),
                OUTPUT.column("Випущено"),
                REMAINDER.column("Залишок"),
            ],
        );
        for o in order_lines(ctx, &org, from, to)?
            .into_iter()
            .filter(|o| !p.overdue_only || o.overdue_on(to))
        {
            let h = &o.header;
            let title = ctx
                .document_title(&o.doc.id)?
                .unwrap_or_else(|| o.doc.number.clone());
            let status = if o.closed() {
                "виконане"
            } else {
                "відкрите"
            };
            let mut row = ReportRow::new(0)
                .put(&ORDER, &title)
                .put(
                    &DIVISION,
                    &name_of(
                        &names,
                        &h.division.map(|i| i.to_string()),
                        divisions::NO_DIVISION,
                    ),
                )
                .put(
                    &PRODUCT,
                    &name_of(&names, &h.product.map(|i| i.to_string()), ""),
                )
                .put(&STATUS, &status.to_string())
                .put(&PLAN, &o.plan())
                .put(&OUTPUT, &o.output)
                .put(&REMAINDER, &o.remainder())
                .drill(&ORDER, Drill::document(o.doc.id));
            if let Some(due) = h.due_date {
                row = row.put(&DUE_DATE, &due);
            }
            r.rows.push(row);
        }
        Ok(r)
    }
}

/// A posted production order with the output referring to it up to the end of the period.
pub(crate) struct OrderLine {
    pub doc: Document,
    pub header: <ProductionOrderHeader as FieldSet>::Draft,
    /// The output of the order's product (by-products and other products are not the order's).
    pub output: Qty,
}

impl OrderLine {
    /// The order is closed («Виконане»).
    pub fn closed(&self) -> bool {
        self.header.status == Some(OrderStatus::Closed)
    }

    /// The planned quantity.
    pub fn plan(&self) -> Qty {
        // saturate: a blank order quantity counts as none
        self.header.qty.unwrap_or(Qty::ZERO)
    }

    /// What is left to produce: 0 when the plan is done.
    pub fn remainder(&self) -> Qty {
        (self.plan() - self.output).max_of(Qty::ZERO)
    }

    /// Not closed, a part of the plan not produced and «Строк виконання» before `day`: the rows
    /// of the filter «Лише після строку» and of the signal «Замовлення після строку» (on today).
    pub fn overdue_on(&self, day: NaiveDate) -> bool {
        !self.closed()
            && self.remainder().is_positive()
            && self.header.due_date.is_some_and(|d| d < day)
    }
}

/// The posted orders dated up to `to`, excluding those marked for deletion (a closed order only if
/// it is dated in the period), with their output up to the end of `to`. The «Виконання виробничих
/// замовлень» report and the «Замовлення після строку» signal read the same lines.
pub(crate) fn order_lines(
    ctx: &ReadCtx<'_>,
    org: &Id,
    from: NaiveDate,
    to: NaiveDate,
) -> Result<Vec<OrderLine>> {
    // Output by (order, product): an output document of an order may carry other products too
    // (by-products are excluded, other rows are not the order's product).
    let mut done: BTreeMap<(String, String), Qty> = BTreeMap::new();
    for m in ctx.movements(
        &MovementQuery::new(OutputRecord::CODE, *org).through(MomentBound::end_of_day(to)),
    )? {
        let o = OutputRecord::from_reg_row(&m.row)?;
        if o.kind == Some(ReleaseKind::ByProduct) {
            continue;
        }
        if let (Some(order), Some(item)) = (o.order, o.item) {
            *done
                .entry((order.to_string(), item.to_string()))
                .or_default() += o.qty;
        }
    }
    let orders = ctx.all_documents(&DocFilter {
        org: Some(*org),
        types: Some(vec![PRODUCTION_ORDER.into()]),
        to: Some(to),
        status: Some(DocStatus::Posted),
        ascending: true,
        ..Default::default()
    })?;
    let mut out = Vec::new();
    for o in orders.into_iter().filter(|d| !d.deletion_mark) {
        let header = ProductionOrderHeader::read_draft(&o.header).strict()?;
        if header.status == Some(OrderStatus::Closed) && o.date < from {
            continue;
        }
        let output = header
            .product
            .map(|i| i.to_string())
            .and_then(|p| done.get(&(o.id.to_string(), p)).copied())
            // saturate: a blank order quantity counts as none
            .unwrap_or(Qty::ZERO);
        out.push(OrderLine {
            doc: o,
            header,
            output,
        });
    }
    Ok(out)
}
