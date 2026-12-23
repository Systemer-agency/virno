//! The events of a key of any valued register in processing order
//! ([`crate::domain::costing::Event`]): the key's stored movements and costing requests, read by
//! the core's valuation storage (`engine::stock::store`) and classified for the algorithm as
//! receipts and expenses from other sources, transfer receipts the calculator derived itself, and
//! requests. There is no SQL here.

use engine::prelude::*;
use engine::stock::store::{self, Layouts};
use engine::typed::AnyDocRef;

use engine::stock::{COVER_OF, COVER_TO, COVER_UNITS, PROVISIONAL};

use crate::domain::costing::{
    ADJUSTS_RECORDER, CoverUnits, Event, EventKind, RETURN_OF, REVALUE_MARK, SOURCE, StockKey, Tag,
    lot_attrs,
};

/// Events of a key with `lower <= moment < upper` (both optional), excluding the movements and
/// requests of `exclude` (a document being edited), in processing order.
pub fn load_events(
    ctx: &dyn engine::BoundedReads,
    layouts: &Layouts,
    org: &Id,
    key: &StockKey,
    lower: Option<Moment>,
    upper: Option<Moment>,
    exclude: Option<&AnyDocRef>,
) -> Result<Vec<Event>> {
    let movements = store::key_movements(ctx, layouts, org, key, lower, upper, exclude.copied())?;
    let mut events = Vec::with_capacity(movements.len());
    for m in movements {
        let mut recorder = m.recorder;
        let mut line = m.line;
        let mut origin = None;
        let (phase, sub, kind) = if m.written_by == SOURCE {
            if let Some(cover) = m.attr(COVER_TO) {
                // This movement corrects the cost of provisional units that this key received from
                // a key whose shortage a receipt covered. It is an amount without quantity and
                // comes after everything the covering document does at its moment (sort key:
                // moment, the covering document, phase 3), so the costs of that document never
                // depend on it.
                recorder = cover
                    .as_str()
                    .map(Id::parse)
                    .transpose()
                    .map_err(|e| Error::internal(format!("«{COVER_TO}» руху {}: {e}", m.id)))?
                    .ok_or_else(|| {
                        Error::internal(format!("«{COVER_TO}» руху {} — не документ", m.id))
                    })?;
                let units: CoverUnits = m
                    .attr(COVER_UNITS)
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .map_err(|e| Error::internal(format!("«{COVER_UNITS}» руху {}: {e}", m.id)))?
                    .ok_or_else(|| Error::internal(format!("рух {} без «{COVER_UNITS}»", m.id)))?;
                let amount = if m.sign < 0 { -m.amount } else { m.amount };
                // The corrections of one moment on the key in the order they cause one another,
                // those of one depth by the line that wrote them (`Event::sort_key`).
                origin = Some((m.recorder, m.line));
                line = i64::from(units.depth);
                (3, 0, EventKind::Correction { units, amount })
            } else if m.sign < 0
                || m.attr(REVALUE_MARK).is_some()
                || m.attr(RETURN_OF).is_some()
                || m.attr(COVER_OF).is_some()
            {
                // Skips the results of this key's own requests (an issue, a revaluation, a customer
                // return valued at the cost of its sale, a correction of the cost of an issue).
                continue;
            } else {
                let (since, writedown) = lot_attrs(m.attrs.as_ref()).map_err(|e| {
                    Error::internal(format!(
                        "рух {} регістру запасів: реквізити не читаються ({e})",
                        m.id
                    ))
                })?;
                // Reads the provisional units among the received ones; a receipt without the
                // attribute carries none.
                let tags: Vec<Tag> = match m.attr(PROVISIONAL) {
                    Some(v) => serde_json::from_value(v.clone()).map_err(|e| {
                        Error::internal(format!("«{PROVISIONAL}» руху {}: {e}", m.id))
                    })?,
                    None => Vec::new(),
                };
                (
                    1,
                    0,
                    EventKind::TransferIn {
                        batch: m.batch,
                        since,
                        qty: m.qty,
                        amount: m.amount,
                        writedown,
                        tags,
                    },
                )
            }
        } else if m.sign > 0 {
            // A batch cost adjustment of another document B (`attrs.adjustsRecorder`, e.g. the
            // production step correcting an output to the actual cost) is applied right after
            // the receipts of B, before anything issued after them: sort key (moment_B, recorder_B, phase 0, line MAX).
            if let Some(b) = engine::stored_id(
                m.attr(ADJUSTS_RECORDER).and_then(Value::as_str),
                "документ, собівартість партій якого коригує рух запасів",
            )? {
                recorder = b;
                line = i64::MAX;
            }
            (
                0,
                0,
                EventKind::Input {
                    batch: m.batch,
                    qty: m.qty,
                    amount: m.amount,
                },
            )
        } else {
            (
                2,
                0,
                EventKind::Input {
                    batch: m.batch,
                    qty: -m.qty,
                    amount: -m.amount,
                },
            )
        };
        events.push(Event {
            moment: m.moment,
            recorder,
            phase,
            line,
            sub,
            origin,
            id: m.id,
            kind,
        });
    }
    // saturate: no upper bound: up to the open end of the books
    let hi = upper.unwrap_or(Moment::end_of(kernel::dates::OPEN_END));
    for r in store::key_requests(ctx, org, key, lower)? {
        if r.moment >= hi || exclude.is_some_and(|d| d.id() == r.recorder_id) {
            continue;
        }
        events.push(Event {
            moment: r.moment,
            recorder: r.recorder_id,
            phase: 1,
            line: r.request.line_no,
            sub: 1,
            origin: None,
            id: r.id,
            kind: EventKind::Request(Box::new(r)),
        });
    }
    events.sort_by_key(Event::sort_key);
    Ok(events)
}

/// Whether the key has corrections of its issue costs at or after `from`. A pass starting at `from`
/// that keeps the earlier issues would leave these corrections as they are (`CostingRun::restart`).
pub fn has_cover_rows(
    tx: &mut DerivedTx<'_, '_>,
    layouts: &Layouts,
    org: &Id,
    key: &StockKey,
    from: Moment,
) -> Result<bool> {
    Ok(!store::cover_recorders_shared(tx, layouts, org, key, from)?.is_empty())
}
