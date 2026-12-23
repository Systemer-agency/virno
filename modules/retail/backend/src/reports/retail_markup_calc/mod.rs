//! «Розрахунок середнього відсотка торгової націнки» `retail.markup_calc` (П(С)БО 9 п. 22): the
//! calculation for a month by store (and item). Before the month is closed it is an estimate; after
//! that it shows the markup that the step wrote off.

/// Print forms of the report.
pub mod print {
    pub mod retail_markup_note;
}

use engine::acc;
use engine::prelude::*;
use engine::report::ColumnKey;
use engine::typed::{DocFields, FieldSet, ReportParams};

use super::{
    GOODS_REPORT, SALES_ANALYSIS, StoreMonthParams, account_card, store_params, stores_of, sub,
};
use crate::domain::markup::MarkupRate;
use crate::model::policy::PercentRounding;
use crate::model::policy::RetailPolicy;
use crate::queries::markup::own_entries;
use crate::queries::month_markup::{MarkupRow, markup_row, store_scopes};

/// Code of «Розрахунок середнього відсотка торгової націнки».
pub const MARKUP_CALC: &str = "retail.markup_calc";

/// Registers the report and its print form.
pub(crate) fn register(m: &mut ModuleBuilder<'_>) {
    m.report(MarkupCalc)
        .place("retail", 20)
        .print(print::retail_markup_note::MarkupNote);
}

/// «Розрахунок середнього відсотка торгової націнки».
pub struct MarkupCalc;

pub(super) static NAME: ColumnKey<String> = ColumnKey::flow("name");
pub(super) static STOCK_START: ColumnKey<Amount> = ColumnKey::flow("stockStart");
pub(super) static MARKUP_START: ColumnKey<Amount> = ColumnKey::flow("markupStart");
pub(super) static STOCK_IN: ColumnKey<Amount> = ColumnKey::flow("stockIn");
pub(super) static MARKUP_IN: ColumnKey<Amount> = ColumnKey::flow("markupIn");
pub(super) static STOCK_OTHER: ColumnKey<Amount> = ColumnKey::flow("stockOther");
pub(super) static MARKUP_OTHER: ColumnKey<Amount> = ColumnKey::flow("markupOther");
pub(super) static REALIZED: ColumnKey<Amount> = ColumnKey::flow("realized");
pub(super) static STOCK_END: ColumnKey<Amount> = ColumnKey::flow("stockEnd");
/// K as text (`30,0000 %`).
pub(super) static RATE: ColumnKey<String> = ColumnKey::flow("rate");
pub(super) static WRITTEN_OFF: ColumnKey<Amount> = ColumnKey::flow("writtenOff");
pub(super) static COST: ColumnKey<Amount> = ColumnKey::flow("cost");
pub(super) static MARKUP_END: ColumnKey<Amount> = ColumnKey::flow("markupEnd");
pub(super) static STATUS: ColumnKey<String> = ColumnKey::flow("status");

/// The totals of the report (read by its print form).
#[derive(DocFields, Debug, Clone, PartialEq)]
pub(super) struct MarkupTotals {
    #[field(no_meta)]
    pub stock_start: Option<Amount>,
    #[field(no_meta)]
    pub markup_start: Option<Amount>,
    #[field(no_meta)]
    pub stock_in: Option<Amount>,
    #[field(no_meta)]
    pub markup_in: Option<Amount>,
    #[field(no_meta)]
    pub stock_other: Option<Amount>,
    #[field(no_meta)]
    pub markup_other: Option<Amount>,
    #[field(no_meta)]
    pub realized: Option<Amount>,
    #[field(no_meta)]
    pub stock_end: Option<Amount>,
    #[field(no_meta)]
    pub written_off: Option<Amount>,
    #[field(no_meta)]
    pub cost: Option<Amount>,
    #[field(no_meta)]
    pub markup_end: Option<Amount>,
}

fn markup_report_row(
    level: u32,
    name: String,
    r: &MarkupRow,
    drills: &[(&ColumnKey<Amount>, Drill)],
) -> ReportRow {
    let status = if r.closed {
        "списано кроком закриття"
    } else {
        "оцінка"
    };
    let mut row = ReportRow::new(level)
        .put(&NAME, &name)
        .put(&STOCK_START, &r.stock_start)
        .put(&MARKUP_START, &r.markup_start)
        .put(&STOCK_IN, &r.stock_in)
        .put(&MARKUP_IN, &r.markup_in)
        .put(&STOCK_OTHER, &r.stock_other)
        .put(&MARKUP_OTHER, &r.markup_other)
        .put(&REALIZED, &r.realized)
        .put(&STOCK_END, &r.stock_end)
        // saturate: no markup rate for the period: blank
        .put(&RATE, &r.rate.map(|k| k.text()).unwrap_or_default())
        .put(&WRITTEN_OFF, &r.written_off)
        .put(&COST, &(r.realized - r.written_off))
        .put(&MARKUP_END, &(r.markup - r.written_off))
        .put(&STATUS, &status.to_string());
    for (col, d) in drills {
        row = row.drill(col.key(), d.clone());
    }
    row
}

impl Report for MarkupCalc {
    fn meta(&self) -> ReportMeta {
        ReportMeta::of(
            MARKUP_CALC,
            "Розрахунок середнього відсотка торгової націнки",
        )
        .params(StoreMonthParams::field_metas())
    }

    fn run(&self, ctx: &ReadCtx<'_>, params: &Value) -> Result<ReportResult> {
        let p = StoreMonthParams::from_params(params)?;
        let org = p.org.id();
        let period = p.period;
        let policy = RetailPolicy::for_org(ctx, &org, period.last_day())?;
        let own = own_entries(ctx, &org, period)?;
        let mut r = ReportResult::new(
            "Розрахунок середнього відсотка торгової націнки",
            format!(
                "за {} (НП(С)БО 9 «Запаси», п. 22)",
                ::print::format::period(period)
            ),
            vec![
                NAME.column("Магазин (товар)"),
                STOCK_START.column("Т поч"),
                MARKUP_START.column("ТН поч"),
                STOCK_IN.column("Т надх"),
                MARKUP_IN.column("ТН надх"),
                STOCK_OTHER.column("Інше вибуття: Т"),
                MARKUP_OTHER.column("Інше вибуття: ТН"),
                REALIZED.column("Т реалізації"),
                STOCK_END.column("Т кін"),
                RATE.column("K, %"),
                WRITTEN_OFF.column("ТН реалізації"),
                COST.column("Собівартість реалізованих"),
                MARKUP_END.column("ТН кін"),
                STATUS.column("Стан"),
            ],
        );
        let (from, to) = (period.first_day(), period.last_day());
        let mut total = MarkupRow::default();
        for store in stores_of(ctx, &org, p.store)?
            .into_iter()
            .filter(|s| s.at_sale_prices)
        {
            let card282 = account_card(
                &org,
                from,
                to,
                acc::GOODS_IN_RETAIL.code(),
                sub(2, &store.warehouse),
            );
            let card285 = account_card(
                &org,
                from,
                to,
                acc::TRADE_MARKUP.code(),
                sub(1, &store.warehouse),
            );
            let sales = Drill::report(SALES_ANALYSIS, store_params(&org, from, to, &store));
            let drills = [
                (&STOCK_START, card282.clone()),
                (&STOCK_END, card282.clone()),
                (
                    &STOCK_IN,
                    Drill::report(GOODS_REPORT, store_params(&org, from, to, &store)),
                ),
                (&MARKUP_START, card285.clone()),
                (&MARKUP_IN, card285.clone()),
                (&MARKUP_OTHER, card285.clone()),
                (&WRITTEN_OFF, card285.clone()),
                (&REALIZED, sales),
            ];
            let scopes = store_scopes(ctx, &org, &store, &policy, period)?;
            if scopes.len() == 1 && scopes[0].item.is_none() {
                let row = markup_row(ctx, &org, &scopes[0], &policy, period, &own)?;
                total.add(&row);
                r.rows
                    .push(markup_report_row(0, store.name.clone(), &row, &drills));
            } else {
                let mut store_total = MarkupRow::default();
                let mut children = Vec::new();
                for scope in scopes {
                    let row = markup_row(ctx, &org, &scope, &policy, period, &own)?;
                    store_total.add(&row);
                    // saturate: a scope of the store (not of an item) gets a blank name
                    let name = ctx.repr(&scope.item.map(|i| i.to_string()).unwrap_or_default())?;
                    children.push(markup_report_row(1, name, &row, &drills));
                }
                // The percentage of the store is unrounded (the rows of its items carry their own).
                store_total.rate = MarkupRate::of(
                    store_total.markup,
                    store_total.realized + store_total.stock_end,
                    PercentRounding::None,
                );
                total.add(&store_total);
                let mut group = markup_report_row(0, store.name.clone(), &store_total, &drills)
                    .style(RowStyle::Group);
                for c in children {
                    group = group.child(c);
                }
                r.rows.push(group);
            }
        }
        MarkupTotals {
            stock_start: Some(total.stock_start),
            markup_start: Some(total.markup_start),
            stock_in: Some(total.stock_in),
            markup_in: Some(total.markup_in),
            stock_other: Some(total.stock_other),
            markup_other: Some(total.markup_other),
            realized: Some(total.realized),
            stock_end: Some(total.stock_end),
            written_off: Some(total.written_off),
            cost: Some(total.realized - total.written_off),
            markup_end: Some(total.markup - total.written_off),
        }
        .write(&mut r.totals);
        Ok(r)
    }
}
