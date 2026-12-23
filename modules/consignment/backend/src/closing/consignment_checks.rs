//! `consignment.checks`: month-end diagnostics of our inventories at commission agents and
//! processors; the step makes no entries. It runs after the month's costing (the milestone
//! `engine::stock::COSTING_CLOSED`) and before the closing of the income and expenses
//! (`close_income_expense`), when the month's cost is final. It names these steps (`after`,
//! `before`), and the core gives it its number.
//!
//! * `agent_stock_remains` (information): the balance at every agent (НП(С)БО 9 п. 29: the notes
//!   show the carrying amount of the inventories handed over for processing or on commission; the
//!   count of the inventories: Закон № 996-XIV ст. 10, the number of the part (unverified));
//! * `agent_report_overdue` (warning): goods handed over more than `reportTermDays` days before the
//!   end of the month are still at the agent (ЦКУ ст. 1022 ч. 1, 840 ч. 1–2; the term of the
//!   contract).

use std::collections::{BTreeMap, VecDeque};

use chrono::NaiveDate;
use engine::accounting::reports::PeriodParams;
use engine::closing::StepKind;
use engine::kinds::{Contract, Counterparty, Item};
use engine::notice::Notice;
use engine::prelude::*;
use engine::typed::{DimValue, FieldSet, Ref};
use kernel::Days;

use crate::documents::common::Agent;
use crate::model::AgentKind;
use crate::queries::agent_stock::place_filter;
use crate::registers::STOCK_AT_AGENTS;
use crate::registers::stock_at_agents::F;
use crate::reports::agent_stock_balance::{AgentStockBalance, AgentStockBalanceParams};
use crate::rules::notices::ConsignmentNotice;

/// The step runs after the month's costing (the costing protocol milestone that the provider's step
/// completes, so the balances at the agents are at cost) and before the income and expense accounts
/// are closed. It has no number of its own; the core places it.
pub const AFTER: &[&str] = &[engine::stock::COSTING_CLOSED];
/// See [`AFTER`].
pub const BEFORE: &[&str] = &[engine::closing::steps::code::CLOSE_INCOME_EXPENSE];

engine::closing_step_kind!(
    /// `consignment.checks`.
    pub ConsignmentChecksStep = "consignment.checks"
);

/// `consignment.checks`.
pub struct ConsignmentChecks;

/// The place of a balance: counterparty, contract, kind.
type Place = (Ref<Counterparty>, Ref<Contract>, Option<AgentKind>);

/// Reads a dimension from a row of the `consignment.stock_at_agents` balance (`None` if it is
/// blank; a value not of the requested type is a damaged row and an error).
fn dim<T: DimValue>(row: &RegRow, name: &str) -> Result<Option<T>> {
    T::from_dim(name, row.dim(name))
}

impl ClosingStep for ConsignmentChecks {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        ConsignmentChecksStep::CODE
    }

    fn label(&self) -> &str {
        "Запаси в комісіонерів і переробників"
    }

    fn after(&self) -> &[&str] {
        AFTER
    }

    fn before(&self) -> &[&str] {
        BEFORE
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let ctx = cx.read();
        let end = period.last_day();
        let at = MomentBound::end_of_day(end);
        let rows = ctx.balance(
            STOCK_AT_AGENTS,
            org,
            at,
            &DimFilter::new(),
            &[
                F.counterparty.name(),
                F.contract.name(),
                F.kind.name(),
                F.item.name(),
            ],
        )?;
        let mut places: BTreeMap<Place, Vec<(Ref<Item>, Qty, Amount)>> = BTreeMap::new();
        for r in &rows {
            let qty = r.qty(F.qty.name())?;
            let amount = r.amount(F.amount.name())?;
            if qty.is_zero() && amount.is_zero() {
                continue;
            }
            let (Some(cp), Some(contract), Some(item)) = (
                dim::<Ref<Counterparty>>(r, F.counterparty.name())?,
                dim::<Ref<Contract>>(r, F.contract.name())?,
                dim::<Ref<Item>>(r, F.item.name())?,
            ) else {
                continue;
            };
            let kind = dim::<AgentKind>(r, F.kind.name())?;
            places
                .entry((cp, contract, kind))
                .or_default()
                .push((item, qty, amount));
        }
        let mut out = StepOutcome::default();
        if places.is_empty() {
            out.skipped = true;
            return Ok(out);
        }
        let names = ctx.names();
        let params = AgentStockBalanceParams {
            period: PeriodParams {
                org: Ref::new(*org),
                from: period.first_day(),
                to: end,
            },
            kind: None,
            counterparty: None,
        };
        let mut link_params = Row::new();
        params.write(&mut link_params);
        let link = Link::Report {
            code: AgentStockBalance::CODE.into(),
            params: Value::Object(link_params),
        };
        for ((cp, contract, kind), items) in &places {
            let (cp_name, contract_name) = (
                names.get(&cp.id().to_string()),
                names.get(&contract.id().to_string()),
            );
            // saturate: a balance without a kind shows blank
            let kind_label = kind.map_or("", AgentKind::label);
            let qty: Qty = items.iter().map(|i| i.1).sum();
            let amount: Amount = items.iter().map(|i| i.2).sum();
            out.diagnostics.push(
                Notice::new(
                    ConsignmentNotice::AgentStockRemains,
                    format!(
                        "На кінець місяця у {} за договором «{}»: {} {} на {}",
                        cp_name,
                        contract_name,
                        kind_label.to_lowercase(),
                        engine::format::qty(qty),
                        engine::format::money(amount)
                    ),
                )
                .link(link.clone())
                .into(),
            );
            let Some(c) = ctx.catalog_item_opt(&contract.id())? else {
                continue;
            };
            let agent = Agent::of_contract(&ctx, *cp, &c, end)?;
            if !agent.report_term.is_positive() {
                continue;
            }
            for (item, _, _) in items {
                let Some((since, qty, amount)) = oldest_at_agent(&ctx, org, &agent, *item, at)?
                else {
                    continue;
                };
                let Some(due) = due_date(since, agent.report_term) else {
                    continue;
                };
                if due >= end {
                    continue;
                }
                out.diagnostics.push(
                    Notice::new(
                        ConsignmentNotice::AgentReportOverdue,
                        format!(
                            "{}, договір «{}»: {} {} на {} передано {}, строк звіту ({} дн.) минув {}",
                            cp_name,
                            contract_name,
                            names.get(&item.id().to_string()),
                            engine::format::qty(qty),
                            engine::format::money(amount),
                            engine::format::date(since),
                            agent.report_term,
                            engine::format::date(due)
                        ),
                    )
                    .cause("Контрагент не прозвітував про продаж чи використання переданих запасів у строк договору (ЦКУ ст. 1022 ч. 1, 840 ч. 1)")
                    .link(link.clone())
                    .into(),
                );
            }
        }
        Ok(out)
    }
}

/// Returns the day the agent's report is due: `term` calendar days after the day the goods were
/// handed over (ЦКУ ст. 1022 ч. 1, 840 ч. 2; the term of the contract). `None` if that falls
/// outside the calendar.
fn due_date(since: NaiveDate, term: Days) -> Option<NaiveDate> {
    let days = u64::try_from(term.get()).ok()?;
    since.checked_add_days(chrono::Days::new(days))
}

/// The oldest part of an item still at an agent at `at`: the date it was handed over, its
/// quantity and amount (FIFO of the receipts at the agent against the issues).
fn oldest_at_agent(
    ctx: &ReadCtx<'_>,
    org: &Id,
    agent: &Agent,
    item: Ref<Item>,
    at: MomentBound,
) -> Result<Option<(NaiveDate, Qty, Amount)>> {
    let filter = place_filter(agent).dim(F.item, &item);
    let mut q = MovementQuery::new(STOCK_AT_AGENTS, *org).filter(filter);
    q.through = Some(at);
    let mut receipts: VecDeque<(NaiveDate, Qty, Amount)> = VecDeque::new();
    let mut issued = Qty::ZERO;
    let mut movements = ctx.movements(&q)?;
    movements.sort_by_key(|m| (m.moment, m.id));
    for m in movements {
        let qty = m.row.qty(F.qty.name())?;
        if m.sign > 0 {
            receipts.push_back((m.moment.date, qty, m.row.amount(F.amount.name())?));
        } else {
            issued += qty;
        }
    }
    while issued.is_positive() {
        let Some(front) = receipts.front_mut() else {
            break;
        };
        if front.1 <= issued {
            issued -= front.1;
            receipts.pop_front();
        } else {
            let left = front.1 - issued;
            front.2 = left.share_of(front.1, front.2);
            front.1 = left;
            issued = Qty::ZERO;
        }
    }
    Ok(receipts.into_iter().find(|r| r.1.is_positive()))
}
