//! `class8_writeoff` (8) «Списання рахунків класу 8»: the balance of 80–84 at the end of the month
//! goes to the function accounts 23 and 91–94, as Дт 23 / 91–94 Кт 80–84 (Інструкція № 291, клас 8
//! абз. 5: «з щомісячним списанням сальдо рахунків у кореспонденції з рахунком 23 і рахунками класу
//! 9»; кореспонденція 80–84 за кредитом — лише 23, 91, 92, 93, 94). It runs before the costing of
//! 23 and the allocation of 91 (32–40) and before the closing of class 9 (70), so they see the
//! expenses of the month.
//!
//! For each leaf account and subconto (expense item, division) of class 8:
//! 1. the part that belongs to a function account recorded with the entries
//!    ([`crate::gl::GlEntry::origin`]: under the scheme «класи 8 і 9», a module's «Дт 92 Кт 661»
//!    was written as «Дт 811 Кт 661») goes to that account with its subconto, its cost object and
//!    its set of dimensions (`origin_carrier`, `origin_dims`: the analytics R of the function
//!    account travel through 80x and come back, and never stand on 80x itself; grouping by the cost
//!    object is required);
//! 2. the rest (a manual operation, a document posted straight to 80–84) goes to the account of
//!    «Відповідність витрат класу 8» ([`crate::accounting::costs::function_account`]: the table,
//!    the cost centre, the expense item);
//! 3. what nothing maps stays: the rule `engine.class8_closed` of the step «Контрольні перевірки»
//!    stops the closing, naming the account and the amount, and this step says why.
//!
//! The write path writes off the entries of the closing steps immediately (the pair «Дт 831 Кт 131,
//! Дт 92 Кт 831»), so their order does not matter. Under the scheme «лише клас 9» the step also
//! writes off a manual entry on 80–84 by the mapping (the norm of the monthly write-off holds
//! whenever class 8 has a balance) and warns that the policy does not keep class 8.

use crate::acc;
use std::collections::BTreeMap;

use chrono::NaiveDate;

use crate::gl::{CarriedDims, CarriedSide};
use crate::prelude::*;

use super::code;
use crate::accounting::closing::document::MONTH_CLOSING;
use crate::accounting::closing::gl::{BalanceKey, end_of, net_by_side};
use crate::accounting::costs::element::{BYPASS_ACCOUNTS, FUNCTION_ACCOUNTS, INTERNAL};
use crate::accounting::costs::{
    CostScheme, TRANSIT_ACCOUNT, class8_transit, cost_scheme, function_account, sub_of,
    writeoff_entries,
};
use crate::accounting::format::money;
use crate::accounting::invariants::notices::EngineClosingNotice;
use crate::notice::Notice;

/// The accounts of class 8 (Інструкція № 291: 80–84; 85 excluded by the order № 148 of
/// 26.05.2022).
pub const CLASS8_ACCOUNTS: [&str; 5] = ["80", "81", "82", "83", "84"];

/// The accounts the step writes off to (Інструкція № 291: кредит 80–84 — лише 23, 91–94).
const TARGETS: [&str; 5] = ["23", "91", "92", "93", "94"];

pub struct Class8Writeoff;

impl ClosingStep for Class8Writeoff {
    // 2: the cost object and set of the function account come back from `origin_*`, and the R
    // values of the address of «Відповідність витрат класу 8» go to its side
    fn version(&self) -> u32 {
        2
    }
    fn code(&self) -> &str {
        code::CLASS8_WRITEOFF
    }

    /// Legal entity accounting (Закон № 996-XIV ст. 2 ч. 1): a step that did nothing for a ФОП is
    /// marked as not applying (it still runs, because the closing of a ФОП may need it).
    fn legal_entity_only(&self) -> bool {
        true
    }

    fn label(&self) -> &str {
        "Списання рахунків класу 8"
    }

    fn order(&self) -> u32 {
        8
    }

    fn posts_to(&self) -> &[&str] {
        const {
            &[
                acc::MATERIAL_COSTS.code(),
                acc::LABOR_COSTS.code(),
                acc::SOCIAL_CONTRIBUTIONS.code(),
                acc::AMORTIZATION.code(),
                acc::OTHER_OPERATING_COSTS.code(),
                acc::ELEMENT_COSTS_TRANSIT.code(),
                acc::PRODUCTION.code(),
                acc::OVERHEADS.code(),
                acc::ADMINISTRATIVE_EXPENSES.code(),
                acc::SELLING_EXPENSES.code(),
                acc::OTHER_OPERATING_EXPENSES.code(),
            ]
        }
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        let chart = read.chart()?;
        let to = period.last_day();
        let mut balances: BTreeMap<BalanceKey, Amount> = BTreeMap::new();
        for account in CLASS8_ACCOUNTS {
            if chart.get(account).is_some() {
                balances.extend(net_by_side(&read, org, account, end_of(period))?);
            }
        }
        let scheme = cost_scheme(&read, org, to)?;
        // Through the technical account 899.
        let transit = class8_transit(&read, org, to)? && chart.get(TRANSIT_ACCOUNT).is_some();
        // Writes off to the function account `target` on its side `target_side` (slots, cost
        // object, set), so the side of the function account gets them back.
        let writeoff = |account: &str,
                        sub: &[Option<String>; 3],
                        target: &str,
                        target_side: &CarriedSide,
                        amount: Amount| {
            writeoff_entries(
                &chart,
                account,
                sub,
                target,
                target_side.sub.clone(),
                amount,
                transit,
            )
            .into_iter()
            .map(|e| {
                if e.dr.code() == target {
                    e.dr_carried(target_side)
                } else if e.cr.code() == target {
                    e.cr_carried(target_side)
                } else {
                    e
                }
            })
            .collect::<Vec<GlEntry>>()
        };
        let mut out = StepOutcome::default();
        // A primary expense posted straight to 23 / 91–94 in a month with class 8 turnovers: the
        // section III of form № 2 and the analytics of the elements mix two schemes.
        let class8_turnover = CLASS8_ACCOUNTS.iter().try_fold(false, |any, a| {
            Ok::<bool, Error>(
                any || (chart.get(a).is_some()
                    && read
                        .corr_turnovers(org, a, period.first_day(), to)?
                        .iter()
                        .any(|r| !r.dr.is_zero())),
            )
        })?;
        if class8_turnover {
            let mut direct = Amount::ZERO;
            for a in FUNCTION_ACCOUNTS {
                if chart.get(a).is_none() {
                    continue;
                }
                for r in read.corr_turnovers(org, a, period.first_day(), to)? {
                    let internal = INTERNAL.iter().any(|p| r.corr.starts_with(p));
                    let bypass = BYPASS_ACCOUNTS.iter().any(|p| r.account.starts_with(p));
                    if !internal && !bypass {
                        direct += r.dr;
                    }
                }
            }
            if !direct.is_zero() {
                out.diagnostics.push(
                    Notice::new(
                        EngineClosingNotice::Class8Mixed,
                        format!(
                            "{}: витрати проведено і на рахунки класу 8, і прямо на 23, 91–94 ({}): розділ III форми № 2 і аналітика елементів витрат складаються з двох схем",
                            crate::accounting::format::period_title(period),
                            money(direct)
                        ),
                    )
                    .cause(if scheme.keeps_class8() {
                        "Частину витрат проведено до зміни облікової політики на «Класи 8 і 9» або ручною операцією зі списанням класу 8"
                    } else {
                        "Облікова політика — «Лише клас 9», але частину витрат проведено на рахунки класу 8"
                    })
                    .into(),
                );
            }
        }
        if balances.is_empty() {
            out.skipped = out.diagnostics.is_empty();
            return Ok(out);
        }
        // Collects what belongs to a recorded function account, per leaf account and subconto,
        // since the last closing. That closing left 80–84 without a balance
        // (`engine.class8_closed`), and its write-off through 899 «Дт 899 Кт 811» names no function
        // account, so it would not net against the expenses of its month (the next month would
        // write them off again and reverse them). The closing being written is left out for the
        // same reason.
        let (since, skip) = closing_window(&read, org, period)?;
        type Origin = (String, CarriedSide);
        let mut tagged: BTreeMap<BalanceKey, BTreeMap<Origin, Amount>> = BTreeMap::new();
        let mut credits = Vec::new();
        for account in CLASS8_ACCOUNTS {
            if chart.get(account).is_none() {
                continue;
            }
            for r in read.origin_turnovers(org, account, since, to, skip)? {
                let key = (r.account.clone(), CarriedSide::plain(r.sub.clone()));
                let origin = (
                    r.origin.account.to_string(),
                    CarriedSide::new(
                        r.origin.sub.clone(),
                        r.origin.carrier,
                        CarriedDims::of(r.origin.dims),
                    ),
                );
                if r.debit {
                    *tagged.entry(key).or_default().entry(origin).or_default() += r.amount;
                } else {
                    credits.push((key, origin, r.amount));
                }
            }
        }
        for (key, origin, amount) in credits {
            if let Some(v) = tagged.get_mut(&key).and_then(|m| m.get_mut(&origin)) {
                *v -= amount;
            }
        }
        let mut total = Amount::ZERO;
        let mut by_mapping = Amount::ZERO;
        for ((account, side), balance) in &balances {
            let sub = &side.sub;
            let mut rest = *balance;
            if let Some(origins) = tagged.get(&(account.clone(), side.clone())) {
                for ((target, target_side), amount) in origins {
                    if amount.is_zero() || !TARGETS.iter().any(|t| target.starts_with(t)) {
                        continue;
                    }
                    for e in writeoff(account, sub, target, target_side, *amount) {
                        out.movements.entry(e);
                    }
                    rest -= *amount;
                    total += *amount;
                }
            }
            if rest.is_zero() {
                continue;
            }
            let item = sub_of(&chart, account, sub, "expense_item");
            let division = sub_of(&chart, account, sub, "division");
            // A subconto that is not an id means a damaged database; the error names it by its
            // analytics.
            let item_name = match crate::document::stored_subconto(
                read.app(),
                "expense_item",
                Some(account),
                item.as_deref(),
            )? {
                Some(id) => read
                    .catalog_item_opt(&id)?
                    .map(|i| format!("стаття «{}»", i.name))
                    .unwrap_or_else(|| "статтю не вказано".into()),
                None => "статтю не вказано".into(),
            };
            match function_account(&read, org, to, item.as_deref(), division.as_deref())? {
                Some(mapped) => {
                    let target = mapped.account();
                    let values: Vec<(&str, String)> =
                        [("expense_item", item.clone()), ("division", division.clone())]
                            .into_iter()
                            .filter_map(|(k, v)| v.map(|v| (k, v)))
                            .collect();
                    let target_sub = crate::analytics::resolve::slots_of(&chart, target, &values);
                    // The R values of the row's address go to the side of the function account (the
                    // core splits them at write time by the rules of the organization); the expense
                    // item and division are those of the class 8 side, already in the slots.
                    let address = if mapped.address.analytics.is_empty() {
                        crate::analytics::Analytics::new()
                    } else {
                        // As when reading the item name above, a subconto that is not an id means a
                        // damaged database, reported by its analytics.
                        let id = |kind: &str, v: &Option<String>| {
                            crate::document::stored_subconto(
                                read.app(),
                                kind,
                                Some(account),
                                v.as_deref(),
                            )
                        };
                        crate::analytics::Analytics::of([
                            ("expense_item", id("expense_item", &item)?),
                            ("division", id("division", &division)?),
                        ])?
                        .over(&mapped.address.analytics)
                    };
                    let address = &address;
                    for e in writeoff(
                        account,
                        sub,
                        target,
                        &CarriedSide::plain(target_sub),
                        rest,
                    ) {
                        let e = if address.is_empty() {
                            e
                        } else if e.dr.code() == target {
                            e.dr_analytics(&chart, address)
                        } else {
                            e.cr_analytics(&chart, address)
                        };
                        out.movements.entry(e);
                    }
                    total += rest;
                    by_mapping += rest;
                    out.diagnostics.push(
                        Notice::new(
                            EngineClosingNotice::Class8Mapped,
                            format!(
                                "{account} / {item_name} / {}: списано на рахунок {} за {}",
                                money(rest),
                                mapped.account(),
                                mapped.by
                            ),
                        )
                        .into(),
                    );
                }
                None => out.diagnostics.push(
                    Notice::new(
                        EngineClosingNotice::Class8NotMapped,
                        format!(
                            "{account} / {item_name} / {}: не визначено рахунок витрат, на який списати витрати класу 8",
                            money(rest)
                        ),
                    )
                    .cause("Проводка на рахунок класу 8 не має рахунку витрат документа, а стаття витрат і підрозділ не мають відповідності")
                    .into(),
                ),
            }
        }
        if scheme == CostScheme::Class9 && !by_mapping.is_zero() {
            out.diagnostics.push(
                Notice::new(
                    EngineClosingNotice::Class8NotKept,
                    format!(
                        "За обліковою політикою рахунки класу 8 не ведуться, але на них є витрати {}: їх списано на рахунки витрат за відповідністю",
                        money(by_mapping)
                    ),
                )
                .cause("Ручна операція чи документ провели витрати на рахунок класу 8 «Витрати за елементами»")
                .into(),
            );
        }
        if !total.is_zero() {
            out.diagnostics.push(
                Notice::new(
                    EngineClosingNotice::Class8WrittenOff,
                    format!(
                        "Витрати за елементами {} списано на рахунки 23, 91–94{}",
                        money(total),
                        if transit {
                            " через технічний рахунок 899"
                        } else {
                            ""
                        }
                    ),
                )
                .into(),
            );
        }
        Ok(out)
    }
}

/// The window of the origin turnovers for month `period` ([`ReadCtx::origin_turnovers`]): it starts
/// the day after the last posted month closing before it (`None` if no month was closed: from the
/// beginning). Also gives the closing document of the month itself, if it is already written, so
/// that it can be left out (its steps before this one wrote their expenses to class 8 and off
/// immediately).
fn closing_window(
    read: &ReadCtx<'_>,
    org: &Id,
    period: Period,
) -> Result<(Option<NaiveDate>, Option<Id>)> {
    let since = read
        .all_documents(&DocFilter {
            org: Some(*org),
            types: Some(vec![MONTH_CLOSING.into()]),
            to: period.first_day().pred_opt(),
            ..Default::default()
        })?
        .iter()
        .filter(|d| d.status == DocStatus::Posted)
        .map(|d| d.date)
        .max()
        .and_then(|d| d.succ_opt());
    // This is the same document that the orchestrator writes the closing of the month to.
    let skip = crate::accounting::closing::orchestrator::closing_document(read, org, period)?;
    Ok((since, skip))
}
