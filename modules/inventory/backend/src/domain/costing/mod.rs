//! The pure costing algorithm of the calculator `inventory.costing` (no `ctx`, НП(С)БО 9 п. 16–28):
//!
//! * [`state`]: the state of one stock key (a place of a valued register × item: the warehouse of
//!   `stock`, the commission agent or the processor of `consignment.stock_at_agents`): FIFO layers
//!   or the moving weighted average, issues, batch issues, revaluations to net realisable value;
//! * [`event`]: what happens on a key, in processing order;
//! * [`request`]: what a costing request asks for and how an event changes the state;
//! * [`rows`]: the derived movements and entries in canonical form (for diffs) and the subconto of
//!   a stock account.
//!
//! The constants below are the protocol of the derived rows: the source the calculator writes
//! under, the stock register and the attributes it writes and reads back. The calculator
//! ([`crate::calculators::costing`]) replays the events of a key through this algorithm. Storage
//! access goes through the core's valuation storage (`engine::stock::store`), the events of a key
//! are put together by [`crate::queries::costing_events`], and the checkpoints are
//! [`crate::queries::costing_checkpoints`].

pub mod chain;
pub mod event;
pub mod request;
pub mod rows;
pub mod state;

pub use chain::{Chain, CoverUnits, Positions, Tag, Taken};
pub use event::{Event, EventKind};
pub use request::{
    Applied, BATCH_ATTR, DrCurrencyAttrs, LessSpec, Outcome, REVALUE_ATTR, ReceiveSpec,
    RequestKind, RevalueAttrs, RevalueSpec, TRANSFER_FROM, Target, apply_event, apply_request,
    issue_ref, place_of, request_kind, transfer_target,
};
pub use rows::{EntryRow, MovRow, lot_attrs, stock_subs};
pub use state::{CostState, Cover, IssueRef, Layer, Portion, Revaluation, Short, UnitCost};

/// Source of the derived movements and entries written by the calculator (the core's code:
/// the calculators of other modules that read the cost name it, `engine::stock::COSTING`).
pub const SOURCE: &str = engine::stock::COSTING;
/// Attribute of a batch cost adjustment: the document whose receipt it corrects (the
/// costing protocol of the core).
pub use engine::stock::ADJUSTS_RECORDER;
/// Attribute marking the derived movements of a revaluation (they belong to the key itself and
/// are not transfer receipts).
pub const REVALUE_MARK: &str = "revalue";
/// The label of [`REVALUE_MARK`] in the error about a damaged mark.
pub const REVALUE_LABEL: &str = "Переоцінка запасів";
/// Attribute of a costing request that receives goods returned by a customer at the cost of
/// the original issue (`{"returnOf": "<sale id>", "crSub"?: [..]}`, the costing protocol of
/// the core), and of its derived receipt (which belongs to the key itself and is not a
/// transfer receipt).
pub use engine::stock::RETURN_OF;
/// The stock register.
pub use engine::stock::STOCK;
/// A costing key: a place of a valued register × item (the core's, `engine::stock::StockKey`).
pub use engine::stock::StockKey;
/// Attributes of a transfer receipt, from the core's costing protocol: the moment the goods arrived
/// at the enterprise, kept from the layer they left (НП(С)БО 9 п. 20), and the write-down to net
/// realisable value they carry (П(С)БО 9 п. 28).
pub use engine::stock::{ARRIVED, WRITEDOWN};
