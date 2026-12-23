//! `retail.transit_check` (order 62): card payments and collected cash on 333 not refunded by the
//! bank within `transitDays` calendar days.

use std::collections::BTreeMap;

use engine::acc;
use engine::prelude::*;

use super::doc_link;
use crate::model::catalogs::Store;
use crate::model::policy::RetailPolicy;
use crate::rules::notices::RetailNotice;
use engine::notice::Notice;

engine::closing_step_kind!(
    /// `retail.transit_check`: checks the money in transit on 333.
    pub RetailTransitStep = "retail.transit_check"
);

/// Code of the 333 control step.
pub const TRANSIT_STEP: &str = <RetailTransitStep as engine::platform::closing::StepKind>::CODE;

/// `retail.transit_check` (order 62): card payments (and collected cash) on 333 not refunded by
/// the bank within `transitDays` calendar days.
pub struct RetailTransitCheck;

impl ClosingStep for RetailTransitCheck {
    fn version(&self) -> u32 {
        1
    }
    fn code(&self) -> &str {
        TRANSIT_STEP
    }

    fn label(&self) -> &str {
        "Контроль коштів у дорозі (еквайринг та інкасація)"
    }

    fn order(&self) -> u32 {
        62
    }

    fn scope(&self) -> StepScope {
        StepScope::EveryMonth
    }

    fn run(&self, cx: &mut StepCtx<'_, '_>, org: &Id, period: Period) -> Result<StepOutcome> {
        let read = cx.read();
        if Store::of_org(&read, org)?.is_empty() {
            return Ok(StepOutcome::skipped());
        }
        let policy = RetailPolicy::for_org(&read, org, period.last_day())?;
        let end = period.last_day();
        let cutoff = end - chrono::Duration::days(policy.transit_days.get());
        let transit = acc::CASH_IN_TRANSIT_UAH.code();
        let entries = read.gl_entries(&EntryQuery {
            org: Some(*org),
            to: Some(end),
            account: Some(transit.into()),
            ..Default::default()
        })?;
        // FIFO: what the bank refunded (credit of 333) settles the oldest amounts in transit first
        let mut debits: Vec<(Moment, Id, Amount)> = Vec::new();
        let mut credit = Amount::ZERO;
        for e in &entries {
            let dr = e.entry.dr.starts_with(transit);
            let cr = e.entry.cr.starts_with(transit);
            if dr && cr {
                continue;
            }
            let a = e.entry.amount;
            if dr {
                if a.is_negative() {
                    credit -= a;
                } else {
                    debits.push((e.moment, e.recorder_id, a));
                }
            } else if cr {
                if a.is_negative() {
                    debits.push((e.moment, e.recorder_id, -a));
                } else {
                    credit += a;
                }
            }
        }
        debits.sort_by_key(|(m, _, _)| *m);
        let mut open: BTreeMap<Id, (Date, Amount)> = BTreeMap::new();
        for (moment, recorder, amount) in debits {
            let settled = credit.min_of(amount);
            credit -= settled;
            let left = amount - settled;
            // «понад N днів»: an amount of exactly N days ago (the cutoff date) is still in time
            if left.is_positive() && moment.date < cutoff {
                let e = open.entry(recorder).or_insert((moment.date, Amount::ZERO));
                e.1 += left;
            }
        }
        let mut out = StepOutcome::default();
        if let Some(&first) = open.keys().next() {
            let total: Amount = open.values().map(|(_, a)| *a).sum();
            let mut list = Vec::new();
            for (id, (date, amount)) in &open {
                let name = read
                    .document_title(id)?
                    .unwrap_or_else(|| kernel::format_date_ua(*date));
                list.push(format!("{name} — {}", kernel::format_amount_ua(*amount)));
            }
            out.diagnostics.push(Diagnostic::from(
                Notice::new(
                    RetailNotice::TransitOverdue,
                    format!(
                        "Кошти в дорозі не відшкодовані банком понад {} дн.: {} ({})",
                        policy.transit_days.get(),
                        kernel::format_amount_ua(total),
                        list.join("; ")
                    ),
                )
                .cause("Банк-еквайр або інкасатор не зарахував кошти на рахунок, або відшкодування не відображено документом «Надходження на банківський рахунок»")
                .link(doc_link(first)),
            ));
        }
        out.skipped = out.diagnostics.is_empty();
        Ok(out)
    }
}
