//! `retail.markup_within_sale_value`: at the end of a month, the trade markup of a store is not
//! negative and not more than its goods at sale prices: 0 ≤ Кт-сальдо 285 ≤ Дт-сальдо 282 per
//! store.
//!
//! **Basis.** НП(С)БО 9 «Запаси» п. 22: the cost of goods sold at sale prices is the sale value
//! less the markup of the goods sold (the average percentage); Інструкція № 291, субрах. 282 (goods
//! in retail trade at sale prices), 285 «Торгова націнка» (the markup on the goods on hand, a part
//! of their sale value). The sale value is the cost plus the markup, so the markup of the goods on
//! hand is between zero and their sale value.
//!
//! **What is checked.** The check covers the end of every closed month of the area that has entries
//! on 285, after the closing step `retail.markup` (42) has written off the markup of the goods sold
//! in the month. Before that step 285 still carries the markup of the goods that left 282 at the
//! sale value, and «285 > 282» is the normal state of an open month (see scenario
//! `retail/natural-loss-two-writeoffs`). The check is per store (the subconto «Склад» of 282 and
//! 285), not per item: after the markup is written off at the average percentage, single items are
//! legally «negative». A month that «needs re-closing» is checked again after the re-closing.

use std::collections::{BTreeMap, BTreeSet};

use chrono::{Datelike, NaiveDate};
use engine::prelude::*;
use engine::{
    Area, Basis, CheckCtx, Cost, Finding, Gate, Invariant, InvariantKind, Level, Outcome, RuleMeta,
};

/// Code of the rule.
pub const CODE: &str = "retail.markup_within_sale_value";

const GOODS: &str = engine::stock::RETAIL_GOODS;
const MARKUP: &str = engine::stock::MARKUP;

/// See the module documentation.
pub struct MarkupWithinSaleValue;

/// The balances of an account per store (the subconto «Склад», found by kind).
fn by_store(
    ctx: &ReadCtx<'_>,
    chart: &Chart,
    org: &Id,
    account: &str,
    at: MomentBound,
) -> Result<BTreeMap<String, Amount>> {
    let mut out = BTreeMap::new();
    let Some(pos) = chart
        .get(account)
        .and_then(|a| a.subconto_index(<engine::kinds::Warehouse as engine::typed::Kind>::CODE))
    else {
        return Ok(out);
    };
    for r in ctx.account_balance(org, &AccountQuery::new(account).by_subconto(pos + 1), at)? {
        // saturate: a balance of 285 without the warehouse subconto is grouped under blank
        let wh = r.sub[pos].clone().unwrap_or_default();
        *out.entry(wh).or_insert(Amount::ZERO) += r.net();
    }
    Ok(out)
}

impl Invariant for MarkupWithinSaleValue {
    fn code(&self) -> &str {
        CODE
    }

    fn label(&self) -> &str {
        "Торгова націнка магазину не від'ємна й не більша за вартість товарів у цінах продажу"
    }

    fn norm(&self) -> &str {
        "НП(С)БО 9 «Запаси» п. 22; Інструкція № 291, субрах. 282, 285"
    }

    fn kind(&self) -> InvariantKind {
        InvariantKind::State
    }

    /// L3 of the module (`In·Warn`).
    fn meta(&self) -> RuleMeta {
        RuleMeta::of(self)
            .norm(Basis::verified("НП(С)БО 9 «Запаси»", "п. 22", 2023, 1, 1))
            .also(Basis::verified(
                "Інструкція № 291",
                "субрах. 282, 285",
                2025,
                12,
                23,
            ))
            .area("retail")
            .level(Level::L3)
            .gate(Gate::Integrity)
            .outcome(Outcome::Warn)
            .since("0.5.0")
            .cost(Cost::PerOrgPeriod)
            .accounts(&[GOODS, MARKUP])
    }

    fn check_state(
        &self,
        ctx: &CheckCtx<'_>,
        org: &Id,
        area: &Area,
        out: &mut Vec<Finding>,
    ) -> Result<()> {
        if ctx.chart.get(MARKUP).is_none() {
            return Ok(());
        }
        let Some(first) = engine::closing::accounting_start(&ctx.read, org)? else {
            return Ok(());
        };
        // saturate: an area without a start begins with the first month of the data
        let from = area.from.map_or(first, |f| f.max(first));
        let to = area.to.unwrap_or_else(|| ctx.read.today());
        if from > to {
            return Ok(());
        }
        let mut ends: BTreeSet<NaiveDate> = BTreeSet::new();
        for year in from.year()..=Period::of(to).last_day().year() {
            for m in engine::closing::status(&ctx.read, org, year)?.months {
                let end = m.period.last_day();
                if m.status == engine::closing::MonthStatus::Closed
                    && end >= from
                    && m.period.first_day() <= to
                {
                    ends.insert(end);
                }
            }
        }
        for end in ends {
            let at = MomentBound::end_of_day(end);
            let goods = by_store(&ctx.read, &ctx.chart, org, GOODS, at)?;
            let markup = by_store(&ctx.read, &ctx.chart, org, MARKUP, at)?;
            for (wh, m) in &markup {
                // 285 is a passive account: its credit balance is the markup
                let markup = -*m;
                // saturate: a warehouse with no goods at sale prices: zero, so any markup exceeds it (reported)
                let sale = goods.get(wh).copied().unwrap_or(Amount::ZERO);
                if !markup.is_negative() && markup <= sale {
                    continue;
                }
                let what = if markup.is_negative() {
                    "від'ємна торгова націнка"
                } else {
                    "торгова націнка більша за вартість товарів у цінах продажу"
                };
                out.push(
                    Finding::new(format!(
                        "Магазин «{}» на {}: {what} — Кт 285 {}, Дт 282 {}",
                        if wh.is_empty() { "без складу".to_string() } else { ctx.name(wh) },
                        kernel::format_date_ua(end),
                        kernel::format_amount_ua(markup),
                        kernel::format_amount_ua(sale),
                    ))
                    .cause("Націнку списано за середнім відсотком, розрахованим не на ті залишки (документи введено заднім числом), або 282 / 285 змінено ручною операцією")
                    .fix("Перепроведіть документи місяця й перезакрийте місяць; перевірте ручні операції з рахунками 282 і 285")
                    .at(end)
                    .key(json!({"warehouse": wh, "at": end}))
                    .details(json!({"warehouse": wh, "markup": markup, "sale": sale, "at": end})),
                );
            }
        }
        Ok(())
    }
}
