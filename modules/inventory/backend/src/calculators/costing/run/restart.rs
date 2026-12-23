//! Where a pass over a key starts ([`CostingRun::restart`]): the rows of a request are always
//! rewritten whole, so a pass that may change what an issue before its dirty moment wrote starts
//! from that issue.

use engine::prelude::*;

use super::{CostingRun, receives};
use crate::domain::costing::{CostState, Event, EventKind, StockKey};
use crate::queries::costing_events;

impl CostingRun<'_, '_, '_> {
    /// The moment a pass from `from` must start at instead (`None` if `from` will do). That is
    /// needed when a shortage of an issue before `from` is still open at `from` and a receipt from
    /// `from` on may make its correction, or its stored correction from `from` on may disappear.
    /// The rows of its request are rewritten whole, so the pass starts from the earliest such
    /// issue. The same applies to an issue before `from` that took provisional units of another
    /// issue ([`crate::domain::costing::chain`]).
    pub(super) fn restart(
        &mut self,
        key: &StockKey,
        state: &CostState,
        from: Moment,
        rest: &[Event],
    ) -> Result<Option<Moment>> {
        // Finds the issue made before `from` that took the last units of a key that now has no
        // goods: a correction from `from` on is passed on to it, or its stored correction from
        // `from` on may disappear (`CostState::last_out`).
        let emptied = state
            .last_out
            .filter(|i| state.without_goods() && i.moment < from)
            .map(|i| i.moment);
        let earliest = state
            .short
            .iter()
            .filter_map(|s| s.issue)
            .map(|i| i.moment)
            .chain(state.earliest_taker())
            .filter(|m| *m < from)
            .min();
        let Some(earliest) = earliest else {
            if let Some(at) = emptied
                && (rest
                    .iter()
                    .any(|e| matches!(e.kind, EventKind::Correction { .. }))
                    || costing_events::has_cover_rows(
                        self.tx,
                        &self.layouts,
                        &self.org,
                        key,
                        from,
                    )?)
            {
                return Ok(Some(at));
            }
            return Ok(None);
        };
        let earliest = match emptied {
            Some(at) => earliest.min(at),
            None => earliest,
        };
        // An issue that moves the goods while its shortage is still open passes on its provisional
        // units with the moment the shortage closes (`until`). The rows record that moment, so they
        // are rewritten whenever the pass might change it; unposting a receipt also reopens the
        // shortage.
        let moving_open = state
            .short
            .iter()
            .any(|s| s.moves && s.issue.is_some_and(|i| i.moment < from));
        let mut received_later = false;
        for ev in rest {
            if receives(ev)? {
                received_later = true;
                break;
            }
        }
        if moving_open
            || received_later
            || costing_events::has_cover_rows(self.tx, &self.layouts, &self.org, key, from)?
        {
            return Ok(Some(earliest));
        }
        Ok(None)
    }
}
