//! The month-end calculation of the trade markup of a scope (П(С)БО 9 п. 22): the scopes of a
//! store, ТН, Т_кін and Т_real at the month end, and the markup that the step `retail.markup`
//! writes off. It is read by the step, by «Розрахунок середнього відсотка торгової націнки» (with
//! the receipts and other disposals of the month, [`markup_row`]) and by «Роздрібні продажі за
//! товарами».

use std::collections::{BTreeMap, BTreeSet};

use engine::acc;
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Kind, Ref, RegisterRecord};

use super::markup::{markup_balance, realized_by_item, stock_value};
use crate::closing::MARKUP_STEP;
use crate::documents::retail_sales_report::RetailSalesReport;
use crate::domain::markup::{MarkupRate, average_rate, on_scope, own_effect, realized_markup};
use crate::model::catalogs::Store;
use crate::model::policy::RetailPolicy;
use crate::model::scope::Scope;
use crate::registers::RetailStockRecord;
use crate::registers::retail_stock::is_revaluation;

/// The month-end calculation of a scope.
#[derive(Debug, Clone, PartialEq)]
pub struct ScopeCalc {
    pub scope: Scope,
    /// Т_real by item.
    pub realized: BTreeMap<Option<Ref<Item>>, Amount>,
    pub realized_total: Amount,
    /// Т_end.
    pub stock_end: Amount,
    /// ТН (without the step of the month).
    pub markup: Amount,
    pub rate: Option<MarkupRate>,
    /// ТН_real.
    pub written_off: Option<Amount>,
}

/// The scopes of a store at the month end.
pub fn store_scopes(
    read: &dyn PostingReads,
    org: &Id,
    store: &Store,
    policy: &RetailPolicy,
    period: Period,
) -> Result<Vec<Scope>> {
    if !policy.per_item(store.item_accounting) {
        return Ok(vec![Scope::store(store.warehouse)]);
    }
    let end = MomentBound::end_of_day(period.last_day());
    let mut items: BTreeSet<Ref<Item>> = BTreeSet::new();
    for (item, _) in realized_by_item(
        read,
        org,
        &Scope::store(store.warehouse),
        period.first_day(),
        end,
    )? {
        items.extend(item);
    }
    for r in read.account_balance(
        org,
        &Scope::store(store.warehouse).markup_query().by_subconto(2),
        end,
    )? {
        if let Some(i) =
            engine::stored_id(r.sub[1].as_deref(), "аналітика «Номенклатура» рахунку 285")?
        {
            items.insert(Ref::new(i));
        }
    }
    Ok(items
        .into_iter()
        .map(|i| Scope::item(store.warehouse, i))
        .collect())
}

/// The month-end calculation of a scope (also used by the report «Розрахунок середнього відсотка
/// торгової націнки» before the month is closed).
pub fn month_calc(
    read: &dyn PostingReads,
    org: &Id,
    scope: &Scope,
    policy: &RetailPolicy,
    period: Period,
    own: &[StoredGlEntry],
) -> Result<ScopeCalc> {
    let end = MomentBound::end_of_day(period.last_day());
    let realized = realized_by_item(read, org, scope, period.first_day(), end)?;
    let realized_total: Amount = realized.values().copied().sum();
    let stock_end = stock_value(read, org, scope, end)?;
    let markup = markup_balance(read, org, scope, end)? - own_effect(own, scope);
    let rate = average_rate(
        markup,
        stock_end,
        realized_total,
        policy.avg_percent_rounding,
    );
    Ok(ScopeCalc {
        scope: *scope,
        realized_total,
        stock_end,
        markup,
        rate,
        written_off: realized_markup(
            markup,
            stock_end,
            realized_total,
            policy.avg_percent_rounding,
        ),
        realized,
    })
}

/// One row of the calculation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct MarkupRow {
    pub stock_start: Amount,
    pub markup_start: Amount,
    pub stock_in: Amount,
    pub markup_in: Amount,
    pub stock_other: Amount,
    pub markup_other: Amount,
    pub realized: Amount,
    pub stock_end: Amount,
    pub markup: Amount,
    pub rate: Option<MarkupRate>,
    pub written_off: Amount,
    /// The month is closed: the written-off markup is that of the closing step.
    pub closed: bool,
}

impl MarkupRow {
    /// Adds the amounts of another row (a store of several scopes, the total).
    pub fn add(&mut self, o: &MarkupRow) {
        self.stock_start += o.stock_start;
        self.markup_start += o.markup_start;
        self.stock_in += o.stock_in;
        self.markup_in += o.markup_in;
        self.stock_other += o.stock_other;
        self.markup_other += o.markup_other;
        self.realized += o.realized;
        self.stock_end += o.stock_end;
        self.markup += o.markup;
        self.written_off += o.written_off;
        self.closed = self.closed || o.closed;
    }
}

/// The calculation of a scope for a month.
pub fn markup_row(
    ctx: &dyn PostingReads,
    org: &Id,
    scope: &Scope,
    policy: &RetailPolicy,
    period: Period,
    own: &[StoredGlEntry],
) -> Result<MarkupRow> {
    let start = MomentBound::start_of_day(period.first_day());
    let end = MomentBound::end_of_day(period.last_day());
    let calc = month_calc(ctx, org, scope, policy, period, own)?;
    let mut row = MarkupRow {
        stock_start: stock_value(ctx, org, scope, start)?,
        markup_start: markup_balance(ctx, org, scope, start)?,
        realized: calc.realized_total,
        stock_end: calc.stock_end,
        markup: calc.markup,
        rate: calc.rate,
        ..Default::default()
    };
    // Receipts and other disposals at sale prices: retail_stock of documents other than Z-reports.
    let f = RetailStockRecord::F;
    let movements = ctx.movements(
        &MovementQuery::new(RetailStockRecord::CODE, *org)
            .filter(
                DimFilter::new()
                    .dim(f.warehouse, &scope.warehouse)
                    .dim_opt(f.item, scope.item.as_ref()),
            )
            .after(start)
            .through(end),
    )?;
    let mut types: BTreeMap<Id, bool> = BTreeMap::new();
    for m in movements {
        let is_z = match types.get(&m.recorder_id) {
            Some(z) => *z,
            None => {
                let z = ctx
                    .document_opt(&m.recorder_id)?
                    .is_some_and(|d| d.doc_type == RetailSalesReport::CODE);
                types.insert(m.recorder_id, z);
                z
            }
        };
        // A Z-report moves goods sold and returned (Т_real); only its revaluation of goods a
        // customer returned after a price change is a receipt / other disposal.
        let revaluation = is_revaluation(m.attrs.as_ref())?;
        if is_z && !revaluation {
            continue;
        }
        let sale = RetailStockRecord::from_reg_row(&m.row)?.sale;
        if m.sign > 0 {
            row.stock_in += sale;
        } else {
            row.stock_other += sale;
        }
    }
    let turns = ctx.account_turnovers(
        org,
        &scope.markup_query().exclude_source(MARKUP_STEP),
        period.first_day(),
        period.last_day(),
    )?;
    for t in turns {
        row.markup_in += t.cr;
        row.markup_other += t.dr;
    }
    // For a closed month, takes what the step actually wrote off.
    let mut actual = Amount::ZERO;
    let mut any = false;
    let markup = acc::TRADE_MARKUP.code();
    for e in own {
        if e.entry.dr.starts_with(markup) && on_scope(&e.entry.dr_sub, scope) {
            actual += e.entry.amount;
            any = true;
        } else if e.entry.cr.starts_with(markup) && on_scope(&e.entry.cr_sub, scope) {
            actual -= e.entry.amount;
            any = true;
        }
    }
    if any {
        row.closed = true;
        row.written_off = actual;
    } else {
        // saturate: a calculation without the written-off markup: zero
        row.written_off = calc.written_off.unwrap_or_default();
    }
    Ok(row)
}
