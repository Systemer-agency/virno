//! `closing.overhead_allocation` (40): distribution of overhead (91, загальновиробничі витрати) at
//! the end of the month (П(С)БО 16).
//!
//! * When 91 has a balance and production (23) has direct costs in the month, every overhead
//!   expense item is allocated to the objects of costs of 23 (the division and the item (service,
//!   project, product) of the direct costs) in proportion to their debit turnover (П(С)БО 16 п. 16:
//!   «розподіляються на кожен об'єкт витрат з використанням бази розподілу (… прямих витрат …)»).
//!   On 23 the overhead keeps its own expense item, apart from the direct costs (п. 11: «змінні
//!   загальновиробничі та постійні розподілені загальновиробничі витрати» are a separate component
//!   of the cost): Дт 23 <overhead item, division and item of the object> Кт 91 <overhead item,
//!   division>.
//! * Without direct costs there is nothing to allocate to: the overhead is written off to the cost
//!   of sales (Дт 901 Кт 91) and a diagnostic explains why.
//!
//! **The credit of 91 goes by its balance rows (rule П2).** The amount of an expense item on each
//! target is computed by the item alone (П1), and only then split between the balance rows of the
//! item on 91 (expense item × division, the subconto as read) in proportion to what each row has
//! left. Every row is credited exactly its balance, so 91 closes to 0,00 by every item and
//! division, not only in total: Інструкція № 291, рах. 91 («Аналітичний облік ведеться за місцями
//! виникнення, центрами і статтями (видами) витрат»), Закон № 996-XIV ст. 9 ч. 3 (analytical
//! accounts equal the synthetic one at the end of every month). An accounting scenario covers this.
//! A row of 91 is a side as read: the slots, the cost object and the set
//! (`engine::gl::CarriedSide`). The credit carries the set of the row. A share of a target is split
//! between the regulated rows (item × division) first and between their sets after
//! (`engine::gl::allocate_table_regulated`, П1: to the kopeck, a target takes of a division what it
//! would take without the sets; an accounting scenario covers this). The debit of 23 is the object
//! of costs of the base by its key ([`engine::ports::cost_object_key`]: the cost object, else the
//! item) with the division, never the set of 91 (П3): the dimensions of the debit are those derived
//! from its cost object at the date of the entry (`GlEntry::dr_cost_object`, `analytics_derived`;
//! an accounting scenario covers this). Without a base, the debit of 901 keeps the set of the row
//! of 91 unchanged.
//!
//! The next step, `closing.services_cost` (41), handles what is left on 23 after the allocation:
//! the cost of the services provided and the work in progress. The warning about the balance of 23
//! belongs to that step.
//!
//! **With the production module.** When the production module works for the organization, it
//! distributes 91 itself (steps 34–38, fixed overhead with the normal capacity, П(С)БО 16 п. 16)
//! and the balance of 23 is a legitimate work in progress. The step then does nothing and says so.
//! To learn whether the module works, the step asks the port of the core
//! `engine::ports::OverheadDistributor` (its provider decides by the profile flag `hasProduction`
//! of the organization or its posted production documents up to the end of the month,
//! `engine::closing::applicability::module_runs`). Without a provider in the application, nobody
//! else distributes 91, and this step is the fallback.

use std::collections::BTreeMap;

use crate::rules::notices::ClosingNotice;
use engine::gl::{CarriedSide, SideRead, allocate_table_regulated};
use engine::notice::Notice;
use engine::ports::{CostObjectKey, KeyRef, OverheadDistributor, cost_object_key};
use engine::prelude::*;
use kernel::CurAmount;

use crate::domain::format::{money, period_title};
use engine::closing::gl::{acc, end_of};
use engine::platform::closing::StepKind;

pub struct OverheadAllocation;

engine::closing_step_kind!(
    /// The step `closing.overhead_allocation` (40).
    pub OverheadAllocationStep = "closing.overhead_allocation"
);

/// Whether another module distributes the overhead of the organization itself: the
/// provider of `OverheadDistributor`, when the application has one.
pub fn overhead_distributed_elsewhere(ctx: &dyn PostingReads, org: &Id, at: Date) -> Result<bool> {
    match ctx.app().port::<dyn OverheadDistributor>() {
        Some(distributor) => distributor.distributes_overhead(ctx, org, at),
        None => Ok(false),
    }
}

impl ClosingStep for OverheadAllocation {
    // 2: the overhead follows the full analytics of the direct costs; the balance of 23 belongs to
    // step 41. 3: 91 is credited by its balance rows (item × division). 4: the debit of 23 takes
    // the dimensions derived from its cost object (П3)
    fn version(&self) -> u32 {
        4
    }
    fn code(&self) -> &str {
        OverheadAllocationStep::CODE
    }

    fn label(&self) -> &str {
        "Розподіл загальновиробничих витрат"
    }

    fn order(&self) -> u32 {
        40
    }

    fn posts_to(&self) -> &[&str] {
        &[acc::PRODUCTION, acc::OVERHEAD, acc::UNALLOCATED_OVERHEAD]
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        if overhead_distributed_elsewhere(&read, org, period.last_day())? {
            let mut out = StepOutcome::skipped();
            out.diagnostics.push(Diagnostic::from(Notice::new(
                ClosingNotice::OverheadByProduction,
                "Розподіл ЗВВ виконав модуль Виробництво",
            )));
            return Ok(out);
        }
        let at = end_of(period);
        let names = read.names();
        // Overhead to distribute: the balance rows of 91 (the subconto as read — expense item,
        // division), grouped by expense item. A row is kept even when its item nets to zero in
        // total (a correction moved it between divisions): the row still has to close.
        let mut overhead: BTreeMap<Option<String>, Vec<Row>> = BTreeMap::new();
        for row in read.account_balance_by_side(org, &AccountQuery::new(acc::OVERHEAD), at)? {
            overhead
                .entry(row.side.sub[0].clone())
                .or_default()
                .push(Row {
                    side: row.side,
                    net: row.net,
                });
        }
        let total: Amount = overhead.values().flatten().map(|r| r.net).sum();

        // Direct costs of the month by object of costs (division and item of 23, not the expense
        // item, because the base is the object, П(С)БО 16 п. 16), except allocations from 91.
        let mut direct: BTreeMap<(Option<String>, CostObjectKey), Amount> = BTreeMap::new();
        for e in read.gl_entries(&EntryQuery {
            org: Some(*org),
            from: Some(period.first_day()),
            to: Some(period.last_day()),
            dr: Some(acc::PRODUCTION.to_string()),
            ..Default::default()
        })? {
            if e.entry.cr.starts_with(acc::OVERHEAD) {
                continue;
            }
            let key = cost_object_key(&SideRead {
                sub: &e.entry.dr_sub,
                carrier: e.entry.dr_carrier.as_ref(),
            });
            *direct.entry((e.entry.dr_sub[1].clone(), key)).or_default() += e.entry.amount;
        }
        direct.retain(|_, v| v.is_positive());
        let base: Amount = direct.values().copied().sum();

        let mut out = StepOutcome::default();
        if !overhead.is_empty() {
            if base.is_positive() {
                let targets: Vec<(&(Option<String>, CostObjectKey), &Amount)> =
                    direct.iter().collect();
                // In proportion to the direct costs in hryvnias.
                let weights: Vec<CurAmount> =
                    targets.iter().map(|(_, a)| CurAmount::uah(**a)).collect();
                for (item, rows) in &overhead {
                    let amount: Amount = rows.iter().map(|r| r.net).sum();
                    // П1: the amount of the item on every target is computed by the item alone.
                    let shares = Amount::allocate_by(amount, &weights)
                        .map_err(|e| Error::internal(e.to_string()))?;
                    // П2: every share credits the balance rows of the item, each row exactly its
                    // balance. П1: the regulated rows (item × division) are split first and their
                    // sets after, so a target takes of a division what it would take without the
                    // sets.
                    let nets: Vec<(CarriedSide, Amount)> =
                        rows.iter().map(|r| (r.side.regulated(), r.net)).collect();
                    let cells = allocate_table_regulated(&shares, &nets)?;
                    for (((division, key), _), by_row) in targets.iter().zip(cells) {
                        // П3: the object of costs of the target is its cost object, else its item
                        // in the slot «Номенклатура»; the set of 91 does not go to 23.
                        let (object, carrier) = match key.of() {
                            KeyRef::CostObject(id) => (None, Some(*id)),
                            KeyRef::Item(item) => (Some(item.to_string()), None),
                            KeyRef::Pool => (None, None),
                        };
                        let debit =
                            CarriedSide::plain([item.clone(), division.clone(), object.clone()]);
                        let on = match key.of() {
                            KeyRef::CostObject(id) => {
                                format!("«{}»", names.opt(Some(&id.to_string())))
                            }
                            KeyRef::Item(item) => format!("«{}»", names.opt(Some(item))),
                            KeyRef::Pool => "витрати без об'єкта витрат".to_string(),
                        };
                        let content = format!(
                            "Розподіл ЗВВ «{}» на {on} пропорційно прямим витратам",
                            names.opt(item.as_deref())
                        );
                        for (row, part) in rows.iter().zip(by_row) {
                            if part.is_zero() {
                                continue;
                            }
                            let mut entry = GlEntry::between(
                                engine::acc::PRODUCTION.account(),
                                engine::acc::OVERHEADS.account(),
                                part,
                            )
                            .dr_carried(&debit)
                            .cr_carried(&row.side)
                            .content(content.clone());
                            // П3: the cost object of the receiver with the dimensions derived
                            // from it at the date of the entry
                            if let Some(object) = carrier {
                                entry = entry.dr_cost_object(engine::typed::AnyItemRef(object));
                            }
                            out.movements.entry(entry);
                        }
                    }
                }
                out.diagnostics.push(Diagnostic::from(Notice::new(ClosingNotice::OverheadAllocated,
                    format!(
                        "Розподілено загальновиробничі витрати {} на рахунок 23 пропорційно прямим витратам {}",
                        money(total),
                        money(base)
                    ))));
            } else {
                // П2: every balance row of 91 is written off by itself (a negative one as a red
                // storno).
                for (item, row) in overhead
                    .iter()
                    .flat_map(|(item, rows)| rows.iter().map(move |r| (item, r)))
                {
                    out.movements.entry(
                        GlEntry::between(
                            engine::acc::COST_OF_FINISHED_GOODS_SOLD.account(),
                            engine::acc::OVERHEADS.account(),
                            row.net,
                        )
                        // The set of the row of 91 goes unchanged, without a cost object.
                        .dr_carried(&row.side.without_sub().without_carrier())
                        .cr_carried(&row.side)
                        .content(format!(
                            "Нерозподілені ЗВВ «{}» списано на собівартість реалізації",
                            names.opt(item.as_deref())
                        )),
                    );
                }
                out.diagnostics.push(
                    Diagnostic::from(Notice::new(ClosingNotice::OverheadBaseZero,
                        format!(
                            "Розподіл ЗВВ, {}: база «прямі витрати на рахунку 23» дорівнює нулю, а на рахунку 91 — {}",
                            period_title(period).to_lowercase(),
                            money(total)
                        )))
                    .cause("У місяці немає прямих витрат виробництва (дебетових оборотів рахунку 23), тож загальновиробничі витрати нема на що розподілити. Їх списано на собівартість реалізації (Дт 901 Кт 91).")
                    .link(super::links::account_card(
                        org,
                        period.first_day(),
                        period.last_day(),
                        acc::OVERHEAD,
                    )),
                );
            }
        }

        if out.movements.is_empty() && out.diagnostics.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        out.skipped = out.movements.is_empty();
        Ok(out)
    }
}

/// A balance row of 91 as read: its side (expense item, division, the set) and its net balance.
struct Row {
    side: CarriedSide,
    net: Amount,
}
