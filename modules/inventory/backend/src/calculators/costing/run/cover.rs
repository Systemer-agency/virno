//! Cost corrections of the issues whose shortages a receipt covered. They are rows of the issue's
//! request dated at the receipt ([`CostingRun::cover_rows`]), added to the rows of the pass
//! ([`CostingRun::book_covers`]).

use std::collections::BTreeMap;

use chrono::Datelike;
use engine::acc;
use engine::prelude::*;
use engine::stock::{COVER_COST, COVER_OF, COVER_TO, COVER_UNITS, PROVISIONAL, STORNO};

use super::marks::{attr, transfer_origin};
use super::{CostingRun, ReqRows};
use crate::domain::costing::{
    Cover, CoverUnits, Event, EventKind, IssueRef, Positions, StockKey, Tag, Target, issue_ref,
};

impl CostingRun<'_, '_, '_> {
    /// Adds the cost corrections of the issues whose shortages the event `ev` covered to the rows
    /// of each issue's request; [`CostingRun::flush`] writes them.
    pub(super) fn book_covers(
        &mut self,
        key: &StockKey,
        rows: &mut BTreeMap<(Id, i64), ReqRows>,
        ev: &Event,
        covers: &[Cover],
    ) -> Result<()> {
        for c in covers {
            let Some(r) = rows.get_mut(&(c.issue.recorder, c.issue.line)) else {
                return Err(Error::internal(format!(
                    "перерахунок собівартості: нестачу рядка {} документа {} покрито, але рядок не перераховувався",
                    c.issue.line, c.issue.recorder
                )));
            };
            let (movements, entries) =
                self.cover_rows(key, &r.req, r.target.as_ref(), c, ev.recorder, ev.moment)?;
            if movements.is_empty() && entries.is_empty() {
                continue;
            }
            r.movements.extend(movements);
            r.entries.extend(entries);
        }
        Ok(())
    }

    /// The rows of the correction of the cost of the issue `req` the document `by` made at `at` by
    /// covering `c.qty` of its shortage (НП(С)БО 6 п. 6–8 — the date of the receipt):
    /// the key of the issue changes by the difference without quantity, and the other side is
    /// where the cost of the issue went — the debit of the request (Дт 902, 23, 91–93 with its
    /// subconto: situations 1–3 of a cover); a transfer or a receipt valued by the
    /// issue — the stock of the key that received the goods, which changes too; the shortage of a
    /// regrading at a fixed amount — its loss account. An issue of an earlier year is corrected
    /// the same way (situation 2): a receipt of the new year is a new operation, its difference is
    /// the cost of the goods sold of the current period (НП(С)БО 6 п. 6–8). Positive —
    /// an additional charge, negative — a red reversal. In a period closed before the update that
    /// brought this rule it stays on Дт 949 or Кт 719 ([`super::super::EARLIER_YEAR_COVER`]).
    fn cover_rows(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        target: Option<&Target>,
        c: &Cover,
        by: Id,
        at: Moment,
    ) -> Result<(Vec<RegMovement>, Vec<GlEntry>)> {
        let delta = c.delta;
        if delta.is_zero() {
            return Ok((Vec::new(), Vec::new()));
        }
        let r = &req.request;
        let layout = self.layout(key.register)?;
        let stock_sub = layout.subs(self.chart.get(&r.cr_account), key);
        let content = self.cover_content(c, by)?;
        // On the key of the issue, this is the amount it loses (an additional charge) or gets back.
        let own = if delta.is_positive() {
            RegMovement::expense(key.register)
        } else {
            RegMovement::receipt(key.register)
        };
        // A reversal is a red storno of the cost (Дт 902 Кт 281 −): the card of the key shows it as
        // a negative issue, as the turnovers of the account have it.
        let former = c.issue.moment.date.year() < at.date.year()
            && target_is_expense(target)
            && self.former_cover_rule(at.date)?;
        let storno = delta.is_negative() && !former;
        let mut own_attrs = attr(COVER_OF, json!(by));
        if storno {
            own_attrs[STORNO] = json!(true);
        }
        // Records the units and their provisional cost (its own shortage, or provisional units
        // another key passed on), because the liabilities of п. 198.5 ПКУ on them follow the tax
        // credit the receipt brings (`engine::vat::conditional`).
        if let Some(provisional) = c.provisional {
            own_attrs[COVER_COST] = serde_json::to_value(engine::stock::CoverCost {
                qty: c.qty,
                provisional,
            })
            .map_err(|e| Error::internal(format!("«{COVER_COST}»: {e}")))?;
        }
        let mut movements = vec![
            self.cover_movement(own, key, delta.abs(), req, at)?
                .attrs(own_attrs),
        ];
        let received = |to: &StockKey| -> Result<RegMovement> {
            let m = if delta.is_positive() {
                RegMovement::receipt(to.register)
            } else {
                RegMovement::expense(to.register)
            };
            self.cover_movement(m, to, delta.abs(), req, at)
        };
        let debit_subs = |to: &StockKey| -> Result<[Option<String>; 3]> {
            Ok(if r.dr_sub.iter().all(Option::is_none) {
                self.layout(to.register)?
                    .subs(self.chart.get(&r.dr_account), to)
            } else {
                r.dr_sub.clone()
            })
        };
        let units = |u: CoverUnits| -> Result<Value> {
            serde_json::to_value(u)
                .map_err(|e| Error::internal(format!("«{COVER_UNITS}» коригування: {e}")))
        };
        let (dr, dr_sub) = match target {
            Some(Target::Transfer(to)) => {
                // The provisional units the correction concerns move on with the transfer: the
                // receiving key passes the correction to whoever holds them
                // (`domain::costing::chain`).
                let mut attrs = transfer_origin(key, to);
                attrs[COVER_TO] = json!(by);
                attrs[COVER_UNITS] = units(CoverUnits {
                    source: c.of,
                    positions: c.positions.clone(),
                    keep: c.keep.clone(),
                    provisional: c.provisional,
                    path: c.path.clone(),
                    whole: c.whole,
                    depth: c.depth,
                })?;
                if storno {
                    // The receiving key: a red storno of the receipt.
                    attrs[STORNO] = json!(true);
                }
                movements.push(received(to)?.attrs(attrs));
                (r.dr_account.clone(), debit_subs(to)?)
            }
            Some(Target::Receive(spec)) => match &spec.fixed {
                Some(fixed) => (fixed.loss_account.clone(), fixed.loss_sub.clone()),
                None => {
                    // Corrects the product of the issue: every unit of the lot takes its share.
                    let mut attrs = attr(COVER_TO, json!(by));
                    attrs[COVER_UNITS] = units(CoverUnits {
                        source: issue_ref(req),
                        positions: Positions::span(spec.qty),
                        keep: Positions::default(),
                        provisional: None,
                        path: Vec::new(),
                        whole: true,
                        depth: c.depth,
                    })?;
                    if storno {
                        attrs[STORNO] = json!(true);
                    }
                    movements.push(received(&spec.key)?.attrs(attrs));
                    (r.dr_account.clone(), debit_subs(&spec.key)?)
                }
            },
            None => (r.dr_account.clone(), r.dr_sub.clone()),
        };
        let e = if !former {
            let mut e = self.entry(&dr, &r.cr_account, delta)?;
            e.dr_sub = dr_sub;
            e.cr_sub = stock_sub;
            e
        } else if delta.is_positive() {
            let mut e = GlEntry::between(
                acc::OTHER_OPERATING_EXPENSE_ITEMS.account(),
                self.account(&r.cr_account)?,
                delta,
            );
            e.cr_sub = stock_sub;
            e
        } else {
            let mut e = GlEntry::between(
                self.account(&r.cr_account)?,
                acc::OTHER_OPERATING_INCOME_ITEMS.account(),
                delta.abs(),
            );
            e.dr_sub = stock_sub;
            e
        };
        Ok((movements, vec![e.content(content).line(r.line_no).at(at)]))
    }

    /// The content of a correction ([`CostingRun::cover_rows`]): what was covered, by what, and
    /// the costs.
    fn cover_content(&self, c: &Cover, by: Id) -> Result<String> {
        let title = self.title(by)?;
        if c.qty.is_zero() && c.source == c.issue {
            // A correction that reached the key after this issue had taken its last units
            // (`CostState::last_out`).
            return Ok(format!(
                "Коригування собівартості: документ «{title}» змінив вартість товару, який уже вибув за цим рядком, — {}",
                engine::format::amount(c.delta),
            ));
        }
        Ok(match c.prices {
            Some((provisional, actual)) => format!(
                "Коригування собівартості списаного понад залишок {}: {} покрито документом «{title}» — {} замість тимчасових {}",
                engine::format::date(c.issue.moment.date),
                engine::format::qty(c.qty),
                engine::format::amount(actual),
                engine::format::amount(provisional),
            ),
            // Situation 3 of a cover: the units went further.
            None => format!(
                "Коригування собівартості: {} з тимчасовою вартістю за документом «{}» (там списано понад залишок) покрито документом «{title}» — {}",
                engine::format::qty(c.qty),
                self.title(c.source.recorder)?,
                engine::format::amount(c.delta),
            ),
        })
    }

    fn title(&self, id: Id) -> Result<String> {
        self.tx
            .read()
            .document_title(&id)?
            .ok_or_else(|| Error::not_found("document", id, format!("Документ {id} не знайдено")))
    }

    /// The error for a movement from another source with a fixed amount that takes units beyond the
    /// stock of its key, or units whose cost is still provisional. The calculator cannot adjust its
    /// amount to the price of the receipt that covers them, so the difference would stay in the
    /// stock without units. No document of the program makes such a movement: they all issue
    /// through costing requests.
    pub(super) fn unanswered_movement(&self, key: &StockKey, ev: &Event) -> Result<Error> {
        let EventKind::Input { qty, .. } = &ev.kind else {
            return Err(Error::internal(
                "перерахунок собівартості: рух без запиту — не прямий рух",
            ));
        };
        let item = self.tx.read().names().get(&key.item.to_string());
        Ok(Error::business(format!(
            "Документ «{}» списує {} «{}» сумою, заданою в самому документі, понад залишок або з товару, собівартість якого ще тимчасова (його списано понад залишок і надходження його ще не покрило): таку суму програма не може довести до ціни надходження. Оформіть списання документом, що списує за собівартістю",
            self.title(ev.recorder)?,
            engine::format::qty(-*qty),
            item,
        )))
    }

    /// A movement of a correction: zero quantity, the amount, at the moment of the receipt.
    fn cover_movement(
        &self,
        m: RegMovement,
        key: &StockKey,
        amount: Amount,
        req: &StoredCostingRequest,
        at: Moment,
    ) -> Result<RegMovement> {
        let layout = self.layout(key.register)?;
        let mut m = m;
        for (name, value) in layout.dims(key, None) {
            m = m.dim(name, value);
        }
        Ok(m.qty(layout.qty_name, Qty::ZERO)
            .amount(layout.amount_name, amount)
            .line(req.request.line_no)
            .at(at))
    }
}

/// Whether the cost of an issue to `target` is an expense of its period rather than the stock of a
/// key that received the goods.
fn target_is_expense(target: Option<&Target>) -> bool {
    match target {
        None => true,
        Some(Target::Receive(spec)) => spec.fixed.is_some(),
        Some(Target::Transfer(_)) => false,
    }
}

/// Stamps, on the tags that the rows of `own` pass on ([`PROVISIONAL`], `domain::costing::chain`),
/// the moment when the chain of `own`'s provisional units ends. For provisional units that a
/// transfer passes on, it is when `own`'s shortage is covered (`own_until`: `None` if there was
/// none, `Some(None)` if still open). On the product of a receipt valued by the issue, it is the
/// latest of that moment and those of the sources of the provisional units the issue took
/// (`taken`), and it stays open while any of them is open.
pub(super) fn stamp_until(
    movements: &mut [RegMovement],
    own: IssueRef,
    own_until: Option<Option<Moment>>,
    taken: &[Option<Moment>],
) -> Result<()> {
    let ends: Vec<Option<Moment>> = taken.iter().copied().chain(own_until).collect();
    let product_until = if ends.iter().any(Option::is_none) {
        None
    } else {
        ends.into_iter().flatten().max()
    };
    for m in movements {
        let Some(value) = m.attrs.as_mut().and_then(|a| a.get_mut(PROVISIONAL)) else {
            continue;
        };
        let mut tags: Vec<Tag> = serde_json::from_value(value.clone())
            .map_err(|e| Error::internal(format!("«{PROVISIONAL}»: {e}")))?;
        for t in tags.iter_mut().filter(|t| t.source == own) {
            if t.whole {
                t.until = product_until;
            } else if let Some(u) = own_until {
                t.until = u;
            }
        }
        *value = serde_json::to_value(&tags)
            .map_err(|e| Error::internal(format!("«{PROVISIONAL}»: {e}")))?;
    }
    Ok(())
}
