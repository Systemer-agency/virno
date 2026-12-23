//! The events of a stock key in processing order: what the calculator replays
//! ([`crate::queries::costing_events::load_events`] puts them together).

use engine::prelude::*;

use super::chain::{CoverUnits, Tag};

/// What happens on a key, in processing order.
#[derive(Debug, Clone)]
pub enum EventKind {
    /// A movement of another source (purchase, opening balance, surplus, …): signed change.
    Input {
        batch: Option<String>,
        qty: Qty,
        amount: Amount,
    },
    /// A derived receipt written by a transfer from another key. The goods keep their arrival at
    /// the enterprise (`since`) and the write-down they carry. `since` is `None` for a portion of
    /// the average aggregate, which has no arrival; the transfer moment is used then.
    TransferIn {
        batch: Option<String>,
        since: Option<Moment>,
        qty: Qty,
        amount: Amount,
        writedown: Amount,
        /// Provisional units of issues among them ([`super::chain`]).
        tags: Vec<Tag>,
    },
    /// A correction of the cost of provisional units this key received (`coverTo`):
    /// the positions of `source` it is about and the signed amount ([`super::chain`]).
    Correction { units: CoverUnits, amount: Amount },
    /// A costing request of this key.
    Request(Box<StoredCostingRequest>),
}

/// The processing order of an event: moment, recorder, phase, line, sub, origin, stored row
/// ([`Event::sort_key`]).
pub type SortKey = (Moment, Id, u8, i64, u8, Option<(Id, i64)>, i64);

/// An event with its position. Within one moment and recorder the order is: receipts of other
/// sources, then costing lines in line order (a transfer receipt before a request of the same
/// line), then direct expenses of other sources, then the corrections of the cost of goods this key
/// received, which the document made by covering a shortage of the sending key. This order makes
/// every result depend only on strictly earlier positions, so transfer chains (even A → B → A
/// inside one document) never form cycles.
#[derive(Debug, Clone)]
pub struct Event {
    pub moment: Moment,
    pub recorder: Id,
    pub phase: u8,
    pub line: i64,
    pub sub: u8,
    /// The request line that wrote a correction (`(document, line)`; `None` for any other event).
    /// Corrections from different lines with the same moment, covering document and depth are
    /// ordered by it, not by the stored row (`id`), whose order changes whenever a line is
    /// rewritten.
    pub origin: Option<(Id, i64)>,
    pub id: i64,
    pub kind: EventKind,
}

impl Event {
    /// The processing order (see [`Event`]). It depends only on what the rows say, never on the
    /// order they were stored in: `id` orders only the rows of one write of one request line (the
    /// order that write made them in). The corrections a pass makes follow the order of its events,
    /// and a line whose rows differ only in order is rewritten. If the corrections of two lines
    /// were ordered by their stored rows, two keys correcting each other at one moment would
    /// rewrite each other's lines forever, each rewrite reordering the events of the other key.
    pub fn sort_key(&self) -> SortKey {
        (
            self.moment,
            self.recorder,
            self.phase,
            self.line,
            self.sub,
            self.origin,
            self.id,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::NaiveDate;

    #[test]
    fn events_sort_receipts_first_then_lines_then_direct_expenses() {
        let moment = Moment::new(NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), 1);
        let rec = Id::new();
        let ev = |phase, line, sub, id| Event {
            moment,
            recorder: rec,
            phase,
            line,
            sub,
            origin: None,
            id,
            kind: EventKind::Input {
                batch: None,
                qty: Qty::ZERO,
                amount: Amount::ZERO,
            },
        };
        let mut events = [
            ev(2, 1, 0, 1),
            ev(1, 2, 1, 2),
            ev(1, 2, 0, 3),
            ev(1, 1, 1, 4),
            ev(0, 5, 0, 5),
        ];
        events.sort_by_key(Event::sort_key);
        let ids: Vec<i64> = events.iter().map(|e| e.id).collect();
        // receipt; line 1 request; line 2 transfer receipt then request; direct expense
        assert_eq!(ids, vec![5, 4, 3, 2, 1]);
    }

    #[test]
    fn corrections_of_one_depth_sort_by_the_line_that_wrote_them_not_by_the_stored_row() {
        let moment = Moment::new(NaiveDate::from_ymd_opt(1, 1, 1).unwrap(), 1);
        let (by, a, b) = (Id::new(), Id::new(), Id::new());
        let (a, b) = if a < b { (a, b) } else { (b, a) };
        let ev = |origin: (Id, i64), id| Event {
            moment,
            recorder: by,
            phase: 3,
            line: 1,
            sub: 0,
            origin: Some(origin),
            id,
            kind: EventKind::Input {
                batch: None,
                qty: Qty::ZERO,
                amount: Amount::ZERO,
            },
        };
        // The rows of line (a, 1) are stored after those of (b, 1) and (a, 2): rewriting a line
        // gives its rows new ids, but the order stays the same.
        for ids in [[1, 2, 3, 4], [4, 3, 2, 1], [3, 4, 1, 2]] {
            let mut events = [
                ev((b, 1), ids[0]),
                ev((a, 2), ids[1]),
                ev((a, 1), ids[2]),
                ev((a, 1), ids[3]),
            ];
            events.sort_by_key(Event::sort_key);
            let order: Vec<(Id, i64)> = events.iter().filter_map(|e| e.origin).collect();
            assert_eq!(order, vec![(a, 1), (a, 1), (a, 2), (b, 1)]);
        }
    }
}
