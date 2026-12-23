//! Reads for the average trade markup percentage (П(С)БО 9 п. 22): the balances of 285 and 282 of a
//! scope, the sale value realized since the 1st of the month (`retail_sales.sale`), K(t) of a scope
//! at a moment and the markup of the goods on hand. The formula and the rounding are in
//! [`crate::domain::markup`].

use std::collections::{BTreeMap, HashMap};

use engine::acc;
use engine::kinds::Item;
use engine::prelude::*;
use engine::typed::{Ref, RegisterRecord};

use crate::closing::MARKUP_STEP;
use crate::domain::markup::{MarkupRate, average_rate, own_effect, realized_markup};
use crate::model::policy::PercentRounding;
use crate::model::scope::Scope;
use crate::registers::RetailSalesRecord;

/// The entries that the closing step `retail.markup` (their source) wrote in a month.
///
/// Every entry of the step credits 282 or 285 (`retail_markup::write_off`: Дт 285 Кт 282, Дт 902 Кт
/// 282 or Дт 902 Кт 285), so they are read through those two accounts, as the entries of an account
/// for the month and the source, using the indexes of the sides `(org, account, date)`
/// ([`BoundedReads::account_entries`]). They come in entry order. The golden test
/// `retail_month_rates::` compares them with reading by the source.
pub fn own_entries(
    read: &dyn engine::BoundedReads,
    org: &Id,
    period: Period,
) -> Result<Vec<StoredGlEntry>> {
    let mut out: Vec<StoredGlEntry> = Vec::new();
    for account in [
        engine::acc::GOODS_IN_RETAIL.code(),
        engine::acc::TRADE_MARKUP.code(),
    ] {
        out.extend(read.account_entries(
            org,
            account,
            period.first_day(),
            period.last_day(),
            Some(MARKUP_STEP),
        )?);
    }
    out.sort_by(|a, b| {
        (a.moment, a.recorder_id, a.line_no, a.id).cmp(&(b.moment, b.recorder_id, b.line_no, b.id))
    });
    out.dedup_by_key(|e| e.id);
    Ok(out)
}

/// Credit balance of 285 of a scope at a bound.
pub fn markup_balance(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    at: MomentBound,
) -> Result<Amount> {
    Ok(-ctx.account_net_of(org, &scope.markup_key(), at)?)
}

/// Debit balance of 282 of a scope at a bound.
pub fn stock_value(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    at: MomentBound,
) -> Result<Amount> {
    // 282 is kept by «item, warehouse»: an item of a store is one key; a store without the item
    // takes the balance by the second subconto alone.
    let account = acc::GOODS_IN_RETAIL.code();
    match scope.item {
        Some(item) => ctx.account_net_of(
            org,
            &SubcontoKey::new(account, item.id()).sub2(scope.warehouse.id()),
            at,
        ),
        None => ctx.account_net_by_second(org, account, scope.warehouse.into(), at),
    }
}

/// Sale value realized (sales − returns) of a scope from the start of `from` to the bound.
pub fn realized_sale(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    from: Date,
    at: MomentBound,
) -> Result<Amount> {
    Ok(realized_by_item(ctx, org, scope, from, at)?
        .values()
        .copied()
        .sum())
}

/// [`realized_sale`] by item (`None`: rows of a store without item accounting).
pub fn realized_by_item(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    from: Date,
    at: MomentBound,
) -> Result<BTreeMap<Option<Ref<Item>>, Amount>> {
    // The warehouse is the first dimension of `retail.sales`: a bounded read of one key.
    let mut key = RegKey::of(scope.warehouse.id());
    if let Some(item) = scope.item {
        key = key.eq(RetailSalesRecord::F.item.name(), item.id());
    }
    let movements = ctx.key_movements(
        RetailSalesRecord::CODE,
        org,
        &key,
        Some(MomentBound::start_of_day(from)),
        Some(at),
    )?;
    let mut out: BTreeMap<Option<Ref<Item>>, Amount> = BTreeMap::new();
    for m in movements {
        let r = RetailSalesRecord::from_reg_row(&m.row)?;
        let v = r.sale;
        let e = out.entry(r.item).or_default();
        if m.sign < 0 {
            *e -= v;
        } else {
            *e += v;
        }
    }
    Ok(out)
}

/// The inputs and the result of the average percentage at a moment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RateAt {
    /// ТН — credit balance of 285.
    pub markup: Amount,
    /// Т_on — debit balance of 282.
    pub stock: Amount,
    /// Т_real — sale value realized since the 1st of the month.
    pub realized: Amount,
    /// K; `None` when there is no sale value to compute it from.
    pub rate: Option<MarkupRate>,
}

/// K(t) of a scope at a bound inside the month of `date`.
pub fn rate_at(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    date: Date,
    at: MomentBound,
    rounding: PercentRounding,
) -> Result<RateAt> {
    let own = own_entries(ctx, org, Period::of(date))?;
    rate_at_with(ctx, org, scope, date, at, rounding, &own)
}

/// [`rate_at`] taking the step's own entries for the month of `date`, already read
/// ([`own_entries`]), so that a check of many documents of one month reads them once.
pub fn rate_at_with(
    ctx: &dyn engine::BoundedReads,
    org: &Id,
    scope: &Scope,
    date: Date,
    at: MomentBound,
    rounding: PercentRounding,
    month_own: &[StoredGlEntry],
) -> Result<RateAt> {
    // The markup written off by the closing step of this month is not part of ТН(t).
    let own: Vec<StoredGlEntry> = month_own
        .iter()
        .filter(|e| at.includes(e.moment))
        .cloned()
        .collect();
    let markup = markup_balance(ctx, org, scope, at)? - own_effect(&own, scope);
    let stock = stock_value(ctx, org, scope, at)?;
    let realized = realized_sale(ctx, org, scope, Period::of(date).first_day(), at)?;
    Ok(RateAt {
        markup,
        stock,
        realized,
        rate: average_rate(markup, stock, realized, rounding),
    })
}

/// Markup of a scope's goods ON HAND at a bound (П(С)БО 9 п. 22).
///
/// If the closing step of the month falls within the bound, 285 holds only the markup of the goods
/// on hand, and that balance is returned. Before it (a date inside the month, or an unclosed month)
/// 285 still holds the markup of the goods sold since the 1st, which the step writes off only at
/// the month end. The result is then the 285 balance less what the step would write off at this
/// moment (`ТН − ТН_real(t)`, the same formula and rounding as the step, so on the last day of an
/// unclosed month it equals the estimate of «Розрахунок середнього відсотка»).
pub fn markup_on_hand(
    ctx: &dyn PostingReads,
    org: &Id,
    scope: &Scope,
    date: Date,
    at: MomentBound,
    rounding: PercentRounding,
) -> Result<Amount> {
    let balance = markup_balance(ctx, org, scope, at)?;
    let step_done = own_entries(ctx, org, Period::of(date))?
        .iter()
        .any(|e| at.includes(e.moment));
    if step_done {
        return Ok(balance);
    }
    let stock = stock_value(ctx, org, scope, at)?;
    let realized = realized_sale(ctx, org, scope, Period::of(date).first_day(), at)?;
    Ok(match realized_markup(balance, stock, realized, rounding) {
        Some(sold) => balance - sold,
        None => balance,
    })
}

/// K(t) of the scopes of one month at many moments, reading each scope once (for the check «продаж
/// нижче ціни придбання» of `retail.checks`).
///
/// [`rate_at_with`] sums 285 and 282 of the scope from the start of the books at every moment: two
/// readings of the whole history of the accounts for every Z-report of the month, up to 2 s of the
/// step per month on a full database, growing with the books. Here the balances at the start of the
/// month are read once per scope ([`account_net`](PostingReads::account_net) at the start of its
/// first day), and so are the month's entries that move them. The balance at a moment inside the
/// month is the balance at its start plus the entries of the month before the moment: the same rows
/// that reading from the start of the books sums (`(date, seq)` before the moment, the accounts of
/// the subtree, the subconto of the scope, every source). The sale value realized since the 1st and
/// the step's own entries are taken as [`rate_at_with`] takes them, and the formula is the same
/// ([`average_rate`]), so the answer is the same to the kopeck and the hundredth of a percent. The
/// golden test `retail_month_rates::` compares the two at every moment of the documents of a demo
/// database.
pub struct MonthRates<'a> {
    ctx: &'a dyn PostingReads,
    org: Id,
    period: Period,
    month_own: &'a [StoredGlEntry],
    chart: Chart,
    scopes: HashMap<Scope, ScopeMonth>,
}

/// One scope of [`MonthRates`]: Dt − Kt of 285 and 282 at the start of the month and the entries of
/// the month that move them (each as its moment and the change of Dt − Kt).
struct ScopeMonth {
    markup_open: Amount,
    stock_open: Amount,
    markup_rows: Vec<(Moment, Amount)>,
    stock_rows: Vec<(Moment, Amount)>,
}

impl<'a> MonthRates<'a> {
    /// The reader for the month `period` of `org`; `month_own` are the [`own_entries`] of the
    /// month.
    pub fn new(
        ctx: &'a dyn PostingReads,
        org: &Id,
        period: Period,
        month_own: &'a [StoredGlEntry],
    ) -> Result<MonthRates<'a>> {
        Ok(MonthRates {
            ctx,
            org: *org,
            period,
            month_own,
            chart: ctx.chart()?,
            scopes: HashMap::new(),
        })
    }

    /// K(t) of `scope` at bound `at` of `date`: the same result as [`rate_at_with`] gives with the
    /// same arguments. A date outside the month is read as [`rate_at_with`] reads it.
    pub fn rate_at(
        &mut self,
        scope: &Scope,
        date: Date,
        at: MomentBound,
        rounding: PercentRounding,
    ) -> Result<RateAt> {
        if Period::of(date) != self.period {
            return rate_at_with(
                self.ctx,
                &self.org,
                scope,
                date,
                at,
                rounding,
                self.month_own,
            );
        }
        if !self.scopes.contains_key(scope) {
            let month = self.read_scope(scope)?;
            self.scopes.insert(*scope, month);
        }
        let Some(month) = self.scopes.get(scope) else {
            return Err(Error::internal("MonthRates: the scope just read is gone"));
        };
        let before = |rows: &[(Moment, Amount)]| -> Amount {
            rows.iter()
                .filter(|(m, _)| at.includes(*m))
                .map(|(_, a)| *a)
                .sum()
        };
        let own: Vec<StoredGlEntry> = self
            .month_own
            .iter()
            .filter(|e| at.includes(e.moment))
            .cloned()
            .collect();
        let markup = -(month.markup_open + before(&month.markup_rows)) - own_effect(&own, scope);
        let stock = month.stock_open + before(&month.stock_rows);
        let realized = realized_sale(self.ctx, &self.org, scope, self.period.first_day(), at)?;
        Ok(RateAt {
            markup,
            stock,
            realized,
            rate: average_rate(markup, stock, realized, rounding),
        })
    }

    fn read_scope(&self, scope: &Scope) -> Result<ScopeMonth> {
        let start = MomentBound::start_of_day(self.period.first_day());
        let (mq, sq) = (scope.markup_query(), scope.stock_query());
        Ok(ScopeMonth {
            markup_open: self.ctx.account_net(&self.org, &mq, start)?,
            stock_open: self.ctx.account_net(&self.org, &sq, start)?,
            markup_rows: self.month_rows(&mq)?,
            stock_rows: self.month_rows(&sq)?,
        })
    }

    /// The entries of the month on the account of `q` (with its subtree) and its subconto, as the
    /// moment and Dt − Kt of the account. Each side counts when it matches (the balance sums the
    /// debit and the credit separately).
    fn month_rows(&self, q: &AccountQuery) -> Result<Vec<(Moment, Amount)>> {
        let entries = self.ctx.gl_entries(&EntryQuery {
            org: Some(self.org),
            from: Some(self.period.first_day()),
            to: Some(self.period.last_day()),
            account: Some(q.account.clone()),
            sub_filter: q.sub_filter.clone(),
            ..Default::default()
        })?;
        let on = |account: &str, sub: &[Option<String>; 3]| {
            !account.is_empty()
                && self.chart.is_under(account, &q.account)
                && q.sub_filter
                    .iter()
                    .zip(sub)
                    .all(|(f, v)| f.as_ref().is_none_or(|f| v.as_ref() == Some(f)))
        };
        Ok(entries
            .iter()
            .filter_map(|e| {
                let g = &e.entry;
                let mut net = Amount::ZERO;
                if on(&g.dr, &g.dr_sub) {
                    net += g.amount;
                }
                if on(&g.cr, &g.cr_sub) {
                    net -= g.amount;
                }
                (!net.is_zero()).then_some((e.moment, net))
            })
            .collect())
    }
}
