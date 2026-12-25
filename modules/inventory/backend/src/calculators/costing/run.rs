//! A costing run: the worklist of dirty keys, replay from checkpoints, writing the diff, and
//! propagation through transfers with early cutoff. A key is a place in any valued register
//! (`engine::stock::ValuedRegister`: a warehouse of `stock`, a commission agent or a processor of
//! `consignment.stock_at_agents`) × item. A transfer moves layers between places of the same or of
//! another valued register. A receipt valued by its issues (`attrs.receiveAs`, the products of
//! processing) receives the cost of an issue as another item.
//!
//! For every key the run restores the state from the latest checkpoint on or before the dirty
//! moment (incremental mode) or from scratch (full mode), replays the events up to the dirty moment
//! without writing, then recomputes every costing request from the dirty moment on and rewrites
//! only the requests whose derived movements or entries differ. A transfer whose derived receipt
//! changed makes the target key dirty from the transfer moment; when the receipt did not change,
//! propagation stops there (early cutoff).
//!
//! When the accounting policy forbids negative stock, an issue line never takes goods that its
//! place does not hold at that line. A document is rejected ([`EarlyIssue`]) if one of its lines
//! issues from a place that a later line brings the goods to (a transfer both ways within one
//! document). The control of negative balances checks the balance after the whole document. By FIFO
//! an issue costs what the units on hand cost (НП(С)БО 9 п. 16, 20), and valuing a shortage at the
//! last cost is part of the policy that allows negative stock.
//!
//! A check that compares the cost of one key with the cost another key gives it (the returnable
//! waste of a processing against the cost of its raw material, `attrs.less`) runs only when the
//! worklist is empty, like the rejection of [`EarlyIssue`]. A key may be processed while the key
//! its goods came from does not have its final cost yet (a key of a processor before the second
//! pass of the warehouse that sent the raw material to it), and the order of the keys at one moment
//! ([`KeyOrder`]) must not change the result: a full recalculation in either order gives the same
//! cost (`inventory.costing.check {reverseKeyOrder: true}`).
//!
//! A receipt that covers a shortage (units an issue took beyond the stock) corrects the cost of
//! that issue on the receipt's own date (НП(С)БО 6 п. 6–8). The correction rows belong to the
//! issue's request (by the costing protocol, the derived rows of the calculator are the rows of a
//! request line), are dated at the receipt and have no quantity ([`CostingRun::cover_rows`]). A
//! pass that would change a correction of an issue made before its dirty moment starts again from
//! that issue ([`CostingRun::restart`]), so the rows of a request are always rewritten whole.
//!
//! A customer return of a sale (`attrs.returnOf`) is a receipt request: the goods come back at
//! their share of the cost the sale has *now*, so a back-dated change of the sale's cost reaches
//! the returned layer and everything issued from it (П(С)БО 9 п. 16; the return reverses the cost
//! of sales, Інструкція 291: Дт 281 Кт 902). A sale on the same key is replayed before its return.
//! A return to another warehouse becomes dirty when the sale's cost changes, or when the sale no
//! longer issues anything (unposted: the core deleted its rows itself).
//!
//! Why a run ends. A pass over a key writes each request line of the key at most once, with its
//! final rows. An issue that left a shortage open is written at the end of the pass, with every
//! correction; a return on the same key reads what such a sale wrote off before it from the pass
//! itself, not from its stale stored rows. A line whose rows equal the stored ones is not written,
//! so a pass over unchanged inputs writes nothing and makes no key dirty. A key becomes dirty only
//! through its own events (a transfer receipt, a correction on the receiving key `coverTo`, a
//! return of a sale of another key), never through a correction on the issue's own key (`coverOf`).
//! What one key gives another flows forward along the order of events: a return takes the cost of
//! its sale strictly before its own moment, and a correction on a receiving key comes after
//! everything the covering document does at its moment (phase 3). The guard in
//! [`CostingRun::sync_request`] rejects a second write of a line in one pass; the property
//! `customer_returns_and_negative_stock_settle` (tests) drives returns, transfers and back-dated
//! receipts over negative stock against it.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use chrono::NaiveDate;
use engine::InventoryMethod;
use engine::kinds::Item;
use engine::prelude::*;
use engine::stock::{CR_SUB, DR_CURRENCY, PROVISIONAL, ValuedLayout};
use engine::typed::{AnyDocRef, Ref};
use engine::{Shortage, ShortageDocument};

use crate::domain::costing::rows::{canonical_movement, merge_by_batch};
use crate::domain::costing::{
    ARRIVED, CostState, DrCurrencyAttrs, EntryRow, Event, EventKind, MovRow, Outcome, Portion,
    Positions, RETURN_OF, REVALUE_MARK, ReceiveSpec, RequestKind, Revaluation, STOCK, StockKey,
    Tag, Target, WRITEDOWN, apply_event, issue_ref, request_kind, transfer_target,
};
use crate::queries::costing_state::{Unwritten, return_cost};
use engine::stock::store::{self, Layouts};

use crate::model::policy::MethodCache;

mod cover;
mod marks;
mod restart;
use crate::queries::{costing_checkpoints as checkpoints, costing_events};
use marks::{attr, transfer_mark, transfer_origin};

/// Upper bound of key recalculations in one run (a safety net against a defect, not a limit
/// that real data reaches: every propagation moves strictly forward along the event order).
const MAX_STEPS: usize = 500_000;

/// `false` books the debit by amount only. In messages the field is named after the flag on the
/// store card.
const DEBIT_QTY: &str = "debitQty";
const DEBIT_QTY_LABEL: &str = "Облік за номенклатурою (АТТ)";
/// A checkpoint is also stored after this many events since the previous one, so that the
/// replay before a dirty moment stays short even in a busy month.
pub const CHECKPOINT_EVERY: usize = 256;

/// An issue line that takes more than its place holds at that position in the document, while a
/// later line of the same document brings goods to the place (a transfer both ways within one
/// document). Under a policy that forbids negative stock it is rejected when the worklist is empty:
/// only the last pass of a key counts, because it sees the final receipts of the other keys.
#[derive(Debug, Clone)]
struct EarlyIssue {
    moment: Moment,
    recorder: Id,
    line: i64,
    on_hand: Qty,
    qty: Qty,
}

/// A receipt valued by its issue whose returnable waste is worth more than the raw material cost of
/// the line at the pass of its key. It is rejected only when the worklist is empty, because a later
/// pass of the key the raw material came from may still change its cost.
#[derive(Debug, Clone)]
struct WasteExcess {
    moment: Moment,
    line: i64,
    waste: Amount,
    total: Amount,
}

/// The order in which the worklist takes keys that are dirty from the same moment: the [`StockKey`]
/// order (the core's `stock` first) or the reverse one, which checks that the result does not
/// depend on the order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum KeyOrder {
    #[default]
    Natural,
    Reversed,
}

/// A key in the worklist, ordered by its run's [`KeyOrder`].
#[derive(Debug, Clone, PartialEq, Eq)]
struct Queued {
    key: StockKey,
    order: KeyOrder,
}

impl Ord for Queued {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        match self.order {
            KeyOrder::Natural => self.key.cmp(&other.key),
            KeyOrder::Reversed => other.key.cmp(&self.key),
        }
    }
}

impl PartialOrd for Queued {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Whether a later event of the same document at the same moment brings goods to the key.
fn brought_later(
    rest: &[crate::domain::costing::Event],
    recorder: Id,
    moment: Moment,
) -> Result<bool> {
    for e in rest
        .iter()
        .take_while(|e| e.moment == moment && e.recorder == recorder)
    {
        let brings = match &e.kind {
            EventKind::TransferIn { qty, .. } => qty.is_positive(),
            EventKind::Request(r) => {
                matches!(request_kind(&r.request)?, RequestKind::ReturnOf(_))
                    && r.request.qty.is_positive()
            }
            EventKind::Input { .. } | EventKind::Correction { .. } => false,
        };
        if brings {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The rows of a request line written in a pass: its own result and the later corrections of its
/// cost made by the receipts that covered its shortage.
struct ReqRows {
    req: StoredCostingRequest,
    target: Option<Target>,
    movements: Vec<RegMovement>,
    entries: Vec<GlEntry>,
    /// The issue left a shortage of its own open.
    own_short: bool,
    /// For each source of the provisional units the issue took, the moment its shortage is covered
    /// in full (`None` while still open). These determine when the chain of the issue's product
    /// ends ([`cover::stamp_until`]).
    taken_until: Vec<Option<Moment>>,
}

/// Whether an event may change the cost of an issue before it: it brings goods to its key (a
/// receipt covers the open shortages first) or corrects provisional units an issue took.
fn receives(ev: &Event) -> Result<bool> {
    Ok(match &ev.kind {
        EventKind::Input { qty, .. } | EventKind::TransferIn { qty, .. } => qty.is_positive(),
        EventKind::Correction { .. } => true,
        EventKind::Request(r) => {
            matches!(request_kind(&r.request)?, RequestKind::ReturnOf(_))
                && r.request.qty.is_positive()
        }
    })
}

/// How a run restores the state of a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// From the latest checkpoint (normal operation after every posting).
    Incremental,
    /// From scratch, ignoring and rebuilding checkpoints (the oracle and the repair tool).
    Full,
}

/// One costing run over an organization.
pub struct CostingRun<'c, 't, 'a> {
    tx: &'c mut DerivedTx<'t, 'a>,
    org: Id,
    mode: Mode,
    layouts: Layouts,
    chart: Chart,
    methods: MethodCache,
    /// The last day of the former rule of [`super::EARLIER_YEAR_COVER`]: read by the first cover of
    /// a shortage of an earlier year, which most runs do not have.
    former_cover_through: std::cell::OnceCell<Option<chrono::NaiveDate>>,
    order: KeyOrder,
    queue: BTreeSet<(Moment, Queued)>,
    pending: HashMap<StockKey, Moment>,
    probes: HashMap<StockKey, Vec<Moment>>,
    probe_states: HashMap<(StockKey, Moment), CostState>,
    /// Customer returns by the sale they return goods of (loaded when a sale's cost changes).
    returns: Option<HashMap<Id, Vec<(StockKey, Moment)>>>,
    /// Issue lines ahead of their own document's receipts, by key ([`EarlyIssue`]).
    early: BTreeMap<StockKey, Vec<EarlyIssue>>,
    /// Returnable waste worth more than its raw material at the last pass of a key
    /// ([`WasteExcess`]).
    waste: BTreeMap<StockKey, Vec<WasteExcess>>,
    /// The first issue of more than its key had on hand, by key, at the last pass of the key
    /// (the cost of what it issued lacks the missing units).
    short: BTreeMap<StockKey, Moment>,
    /// The request lines the current pass has written ([`CostingRun::sync_request`]). Each is
    /// written at most once, with its final rows; a pass over unchanged inputs writes nothing and
    /// makes no key dirty, so the run ends.
    written: BTreeSet<(Id, i64)>,
    /// Keys recalculated at least once.
    pub keys: BTreeSet<StockKey>,
    /// Requests whose derived movements were rewritten.
    pub changed: usize,
    steps: usize,
}

impl<'c, 't, 'a> CostingRun<'c, 't, 'a> {
    /// Whether a cover on `date` follows the former rule of [`super::EARLIER_YEAR_COVER`].
    fn former_cover_rule(&self, date: chrono::NaiveDate) -> Result<bool> {
        let last = match self.former_cover_through.get() {
            Some(last) => *last,
            None => {
                let last = engine::rule_start::fixed_through(
                    &self.tx.read(),
                    &self.org,
                    &super::EARLIER_YEAR_COVER,
                )?;
                *self.former_cover_through.get_or_init(|| last)
            }
        };
        Ok(last.is_some_and(|last| date <= last))
    }

    pub fn new(tx: &'c mut DerivedTx<'t, 'a>, org: Id, mode: Mode) -> Result<Self> {
        let layouts = Layouts::of(tx.app())?;
        let chart = tx.chart()?;
        Ok(CostingRun {
            tx,
            org,
            mode,
            layouts,
            chart,
            methods: MethodCache::new(org),
            former_cover_through: std::cell::OnceCell::new(),
            order: KeyOrder::Natural,
            queue: BTreeSet::new(),
            pending: HashMap::new(),
            probes: HashMap::new(),
            probe_states: HashMap::new(),
            returns: None,
            early: BTreeMap::new(),
            waste: BTreeMap::new(),
            short: BTreeMap::new(),
            written: BTreeSet::new(),
            keys: BTreeSet::new(),
            changed: 0,
            steps: 0,
        })
    }

    /// Sets the `order` in which keys dirty from the same moment are processed
    /// ([`KeyOrder::Natural`] by default). Call it before the first [`CostingRun::enqueue`].
    pub fn set_order(&mut self, order: KeyOrder) {
        self.order = order;
    }

    /// Moments at which the state of keys must be captured (the stored checkpoints that a
    /// verification compares): the state just before the moment.
    pub fn set_probes(&mut self, probes: HashMap<StockKey, Vec<Moment>>) {
        self.probes = probes;
        for moments in self.probes.values_mut() {
            moments.sort();
            moments.dedup();
        }
    }

    /// Captured probe states.
    pub fn take_probe_states(&mut self) -> HashMap<(StockKey, Moment), CostState> {
        std::mem::take(&mut self.probe_states)
    }

    /// Marks a key dirty from a moment (the earliest moment wins).
    pub fn enqueue(&mut self, key: StockKey, from: Moment) {
        let queued = |key: &StockKey| Queued {
            key: key.clone(),
            order: self.order,
        };
        match self.pending.get(&key) {
            Some(&old) if old <= from => {}
            Some(&old) => {
                self.queue.remove(&(old, queued(&key)));
                self.queue.insert((from, queued(&key)));
                self.pending.insert(key, from);
            }
            None => {
                self.queue.insert((from, queued(&key)));
                self.pending.insert(key, from);
            }
        }
    }

    /// Processes the worklist until it is empty.
    pub fn run(&mut self) -> Result<()> {
        // A sale leaves a key only when its own document changes, and the core reports such keys as
        // the ones this run starts with.
        let initial: Vec<(StockKey, Moment)> =
            self.pending.iter().map(|(k, m)| (k.clone(), *m)).collect();
        for (key, from) in initial {
            self.enqueue_returns_of_vanished(&key, from)?;
        }
        while let Some((from, Queued { key, .. })) = self.queue.pop_first() {
            self.pending.remove(&key);
            self.steps += 1;
            if self.steps > MAX_STEPS {
                return Err(Error::internal(
                    "перерахунок собівартості не завершився: забагато повторних перерахунків ключів",
                ));
            }
            self.keys.insert(key.clone());
            self.process_key(key, from)?;
        }
        self.refuse_early_issues()?;
        self.refuse_waste_excess()
    }

    /// Rejects the first receipt whose returnable waste is worth more than its raw material at the
    /// final pass of its key (НП(С)БО 16 п. 12: the waste decreases the direct material costs, but
    /// not below zero).
    ///
    /// The check is skipped while the run has issued more than a key had on hand where the policy
    /// forbids negative balances of it (the receipt or the transfer that brought the raw material
    /// was unposted). The cost of the raw material then lacks the missing units, wherever up the
    /// chain they went missing, and the control of negative balances rejects the transition and
    /// reports what is missing (1003). A waste error would name a consequence, not the cause.
    fn refuse_waste_excess(&self) -> Result<()> {
        let first = self
            .waste
            .values()
            .flatten()
            .min_by_key(|w| (w.moment, w.line));
        let Some(w) = first else {
            return Ok(());
        };
        for (key, moment) in &self.short {
            if self.forbids_negative(key, moment.date)? {
                return Ok(());
            }
        }
        Err(Error::business(format!(
            "Вартість зворотних відходів ({}) більша за собівартість сировини рядка {} ({})",
            engine::format::amount(w.waste),
            w.line,
            engine::format::amount(w.total)
        )))
    }

    /// Whether the control of negative balances refuses a shortage of `key` on `date`: its
    /// register is controlled and the policy does not allow negative balances of it then.
    fn forbids_negative(&self, key: &StockKey, date: chrono::NaiveDate) -> Result<bool> {
        let def = self.tx.app().register_def(key.register)?;
        let allowed = self
            .tx
            .read()
            .negative_allowed_on(key.register, &self.org, date)?;
        Ok(def.control_negative && !allowed)
    }

    /// Rejects the first issue line that runs ahead of the receipts of its document on a date when
    /// the policy forbids negative balances of its register (`allowNegativeStock` for `stock`).
    fn refuse_early_issues(&self) -> Result<()> {
        let read = self.tx.read();
        let app = self.tx.app();
        let mut first: Option<(&StockKey, &EarlyIssue)> = None;
        for (key, issues) in &self.early {
            for e in issues {
                if first.is_none_or(|(_, f)| (e.moment, e.line) < (f.moment, f.line))
                    && self.forbids_negative(key, e.moment.date)?
                {
                    first = Some((key, e));
                }
            }
        }
        let Some((key, e)) = first else {
            return Ok(());
        };
        let def = app.register_def(key.register)?;
        let valued = engine::stock::valued_register(app, key.register)
            .ok_or_else(|| Error::internal(format!("регістр «{}» не оцінюваний", key.register)))?;
        let label_of = |name: &str| -> Result<String> {
            def.dims
                .iter()
                .find(|x| x.name == name)
                .map(|x| x.label.clone())
                .ok_or_else(|| {
                    Error::internal(format!(
                        "вимір «{name}» регістру «{}» не знайдено",
                        def.code
                    ))
                })
        };
        let names = read.names();
        let mut parts = Vec::new();
        let mut dims = serde_json::Map::new();
        let values = key
            .location
            .values()
            .iter()
            .cloned()
            .chain(std::iter::once(key.item.to_string()));
        for (d, v) in valued
            .location
            .iter()
            .copied()
            .chain(std::iter::once(valued.item))
            .zip(values)
        {
            parts.push(format!("{}: {}", label_of(d)?, names.get(&v)));
            dims.insert(d.to_string(), json!(v));
        }
        let resource = def
            .resources
            .iter()
            .find(|r| r.name == valued.qty)
            .map(|r| r.label.clone())
            .ok_or_else(|| {
                Error::internal(format!("кількість регістру «{}» не знайдено", def.code))
            })?;
        let title = read.document_title(&e.recorder)?.ok_or_else(|| {
            Error::not_found(
                "document",
                e.recorder,
                format!("Документ {} не знайдено", e.recorder),
            )
        })?;
        let balance = e.on_hand - e.qty;
        Err(Error::InsufficientStock {
            register: def.code.clone(),
            register_label: def.label.clone(),
            shortages: vec![Shortage {
                key: parts.join("; "),
                resource,
                balance: balance.to_string(),
                balance_text: format!(
                    "{} — рядок списує {}, а на цей момент є {}: товар, який документ привозить сюди нижчими рядками, ще не надійшов; змініть порядок рядків або розділіть документ",
                    engine::format::qty(balance),
                    engine::format::qty(e.qty),
                    engine::format::qty(e.on_hand)
                ),
                dims,
                document: Some(ShortageDocument {
                    id: e.recorder,
                    title: format!("{title}, рядок {}", e.line),
                    date: e.moment.date,
                }),
            }],
        })
    }

    fn method(&mut self, date: NaiveDate) -> Result<InventoryMethod> {
        let read = self.tx.read();
        self.methods.get(&read, date)
    }

    /// Recalculates a key from `from`, and starts again from an earlier moment when a pass would
    /// change a correction of an issue made before `from` ([`CostingRun::restart`]).
    fn process_key(&mut self, key: StockKey, from: Moment) -> Result<()> {
        let mut from = from;
        while let Some(earlier) = self.pass(&key, from)? {
            from = earlier;
        }
        Ok(())
    }

    /// Makes one pass over a key from `from`. If the pass has to start again, returns the moment to
    /// start from ([`CostingRun::restart`]); nothing of the key is written in that case.
    fn pass(&mut self, key: &StockKey, from: Moment) -> Result<Option<Moment>> {
        let key = key.clone();
        let org = self.org;
        self.written.clear();
        let read = self.tx.read();
        let (start, mut state) = match self.mode {
            Mode::Incremental => {
                match checkpoints::checkpoint_at_or_before(&read, &org, &key, from)? {
                    Some((m, s)) => (Some(m), s),
                    None => (None, CostState::default()),
                }
            }
            Mode::Full => (None, CostState::default()),
        };
        let keep_until = match self.mode {
            Mode::Incremental => Some(from),
            Mode::Full => None,
        };
        checkpoints::delete_checkpoints_after(self.tx, &org, &key, keep_until)?;
        if let Some(early) = self.early.get_mut(&key) {
            early.retain(|e| e.moment < from);
        }
        if let Some(waste) = self.waste.get_mut(&key) {
            waste.retain(|w| w.moment < from);
        }
        if self.short.get(&key).is_some_and(|m| *m >= from) {
            self.short.remove(&key);
        }
        let events =
            costing_events::load_events(&read, &self.layouts, &org, &key, start, None, None)?;
        // saturate: a key with no requested probes has no checkpoints to record
        let probes = self.probes.remove(&key).unwrap_or_default();
        let mut next_probe = 0;
        let mut month = start.map(|m| Period::of(m.date));
        let mut since_checkpoint = 0usize;
        let mut previous: Option<Moment> = None;
        let mut checked = false;
        let mut rows: BTreeMap<(Id, i64), ReqRows> = BTreeMap::new();
        // Collects the moments when the shortages of the pass's issues were covered in full, and
        // the chain ends of the provisional units of other issues that covered them.
        let mut closed: BTreeMap<(Id, i64), Moment> = BTreeMap::new();
        let mut standing: BTreeMap<(Id, i64), Vec<Option<Moment>>> = BTreeMap::new();
        for (i, ev) in events.iter().enumerate() {
            if !checked && ev.moment >= from {
                checked = true;
                if let Some(earlier) = self.restart(&key, &state, from, &events[i..])? {
                    self.probes.insert(key.clone(), probes);
                    return Ok(Some(earlier));
                }
            }
            while next_probe < probes.len() && probes[next_probe] <= ev.moment {
                self.probe_states
                    .insert((key.clone(), probes[next_probe]), state.clone());
                next_probe += 1;
            }
            // Checkpoints are taken only before the first event of a moment: the state then
            // contains exactly the events before that moment.
            if previous != Some(ev.moment) {
                let ev_month = Period::of(ev.moment.date);
                if month.is_some_and(|m| ev_month > m) {
                    let at = Moment::start_of(ev_month.first_day());
                    checkpoints::save_checkpoint(self.tx, &org, &key, at, &state)?;
                    since_checkpoint = 0;
                } else if since_checkpoint >= CHECKPOINT_EVERY {
                    checkpoints::save_checkpoint(self.tx, &org, &key, ev.moment, &state)?;
                    since_checkpoint = 0;
                }
                month = Some(ev_month);
                previous = Some(ev.moment);
            }
            since_checkpoint += 1;
            let method = self.method(ev.moment.date)?;
            let cost = match &ev.kind {
                EventKind::Request(req) => match request_kind(&req.request)? {
                    RequestKind::ReturnOf(of) => {
                        // The return takes its share of what the sale has written off before it.
                        // Sale lines that this pass still holds (an open shortage) are read from
                        // the pass, not from their stale stored rows.
                        let unwritten = self.unwritten(
                            &rows,
                            &AnyDocRef(of),
                            &Ref::new(req.request.item),
                            ev.moment,
                        )?;
                        return_cost(&self.tx.read(), &self.layouts, req, &of, &unwritten)?
                    }
                    RequestKind::Issue | RequestKind::Batch(_) | RequestKind::Revalue(_) => None,
                },
                EventKind::Input { .. }
                | EventKind::TransferIn { .. }
                | EventKind::Correction { .. } => None,
            };
            // An issue of more than is on hand before it (its cost lacks the missing units).
            let short = match &ev.kind {
                EventKind::Request(req) => {
                    matches!(
                        request_kind(&req.request)?,
                        RequestKind::Issue | RequestKind::Batch(_)
                    ) && req.request.qty > state.qty()
                }
                EventKind::Input { .. }
                | EventKind::TransferIn { .. }
                | EventKind::Correction { .. } => false,
            };
            if short && ev.moment >= from {
                self.short.entry(key.clone()).or_insert(ev.moment);
            }
            if let EventKind::Request(req) = &ev.kind
                && ev.moment >= from
                && short
                && brought_later(&events[i + 1..], ev.recorder, ev.moment)?
            {
                self.early.entry(key.clone()).or_default().push(EarlyIssue {
                    moment: ev.moment,
                    recorder: ev.recorder,
                    line: req.request.line_no,
                    on_hand: state.qty(),
                    qty: req.request.qty,
                });
            }
            let unanswered = state.unanswered();
            let applied = apply_event(&mut state, method, ev, cost)?;
            if ev.moment >= from {
                if state.unanswered() > unanswered {
                    return Err(self.unanswered_movement(&key, ev)?);
                }
                self.book_covers(&key, &mut rows, ev, &applied.covers)?;
                for c in applied.covers.iter().filter(|c| c.issue == c.source) {
                    if !c.standing.is_empty() {
                        standing
                            .entry((c.issue.recorder, c.issue.line))
                            .or_default()
                            .extend(c.standing.iter().copied());
                    }
                    // Records the moment the shortage was covered in full. A later amount that the
                    // key passes on to the issue without positions (`CostState::last_out`) does not
                    // move this moment, because the issue's provisional positions are dropped from
                    // then on (`CostState::prune`).
                    if !state.short.iter().any(|s| s.issue == Some(c.issue)) {
                        closed
                            .entry((c.issue.recorder, c.issue.line))
                            .or_insert(ev.moment);
                    }
                }
            }
            let (EventKind::Request(req), Some(outcome)) = (&ev.kind, applied.outcome) else {
                continue;
            };
            if ev.moment < from {
                continue;
            }
            match outcome {
                Outcome::Issued(portions) => {
                    // A transfer that moved (another receiver or moment) or disappeared has lost
                    // its previous derived receipt along with the document's movements. The engine
                    // reports the receiver's key to this calculator, so nothing is tracked here.
                    let target = transfer_target(self.tx.app(), req)?;
                    if let Some(Target::Receive(spec)) = target.as_ref()
                        && spec.fixed.is_none()
                    {
                        let total: Amount = portions.iter().map(|p| p.amount).sum();
                        let waste: Amount = spec.less.iter().map(|w| w.amount).sum();
                        if (total - waste).is_negative() {
                            self.waste
                                .entry(key.clone())
                                .or_default()
                                .push(WasteExcess {
                                    moment: ev.moment,
                                    line: req.request.line_no,
                                    waste,
                                    total,
                                });
                        }
                    }
                    let movements = self.cost_movements(&key, req, &portions, target.as_ref())?;
                    let entries = self.cost_entries(&key, req, &portions, target.as_ref())?;
                    // An issue that left a shortage open or took provisional units of another issue
                    // is written at the end of the pass, because a receipt may still correct its
                    // cost. Any other issue is written immediately.
                    let by = issue_ref(req);
                    let own_short = state.short.iter().any(|s| s.issue == Some(by));
                    // The same applies to an issue that took the last units: a correction that
                    // reaches the key when it has no goods is passed on to it
                    // (`CostState::last_out`).
                    if own_short || state.is_taker(by) || state.last_out == Some(by) {
                        let taken_until = portions
                            .iter()
                            .flat_map(|p| &p.tags)
                            .filter(|t| t.source != by)
                            .map(|t| t.until)
                            .collect();
                        rows.insert(
                            (req.recorder_id, req.request.line_no),
                            ReqRows {
                                req: (**req).clone(),
                                target,
                                movements,
                                entries,
                                own_short,
                                taken_until,
                            },
                        );
                    } else {
                        self.sync_request(&key, req, movements, entries, target.as_ref())?;
                    }
                }
                Outcome::Revalued(revs) => {
                    let movements = self.revalue_movements(&key, req, &revs)?;
                    let entries = self.revalue_entries(&key, req, &revs)?;
                    self.sync_request(&key, req, movements, entries, None)?;
                }
                Outcome::Received(p) => {
                    let movements = vec![self.return_movement(&key, req, &p)?];
                    let entries: Vec<GlEntry> =
                        self.return_entry(&key, req, &p)?.into_iter().collect();
                    self.sync_request(&key, req, movements, entries, None)?;
                }
            }
        }
        if !checked && let Some(earlier) = self.restart(&key, &state, from, &[])? {
            self.probes.insert(key.clone(), probes);
            return Ok(Some(earlier));
        }
        self.flush(&key, rows, &state, &closed, &standing)?;
        for &m in &probes[next_probe..] {
            self.probe_states.insert((key.clone(), m), state.clone());
        }
        Ok(None)
    }

    /// Writes the rows of the pass's issues that left a shortage open or took provisional units:
    /// once, whole, at the end of the pass. The rows include every correction the pass's receipts
    /// made, and the moment when the chain of the provisional units the issue passed on ends: when
    /// its own shortage is covered in full, and no sooner than the chains of the provisional units
    /// of other issues that covered it (they stand for its own, `domain::costing::chain`).
    fn flush(
        &mut self,
        key: &StockKey,
        rows: BTreeMap<(Id, i64), ReqRows>,
        state: &CostState,
        closed: &BTreeMap<(Id, i64), Moment>,
        standing: &BTreeMap<(Id, i64), Vec<Option<Moment>>>,
    ) -> Result<()> {
        for mut r in rows.into_values() {
            let own = issue_ref(&r.req);
            let at = (own.recorder, own.line);
            let own_until = r.own_short.then(|| {
                if state.short.iter().any(|s| s.issue == Some(own)) {
                    return None;
                }
                // Provisional units of another issue covered it. They stand for its own and their
                // correction may still come, so the chain stays open: its end would depend on the
                // end of theirs, and two transfers whose units covered each other's shortage would
                // wait for one another forever.
                if standing.get(&at).is_some_and(|v| !v.is_empty()) {
                    return None;
                }
                closed.get(&at).copied()
            });
            cover::stamp_until(&mut r.movements, own, own_until, &r.taken_until)?;
            self.sync_request(key, &r.req, r.movements, r.entries, r.target.as_ref())?;
        }
        Ok(())
    }

    /// How much of `item` the lines of the sale `of` that this pass holds unwritten ([`ReqRows`])
    /// wrote off before `before`. Applies the rule of [`store::issued_cost`] to the rows of the
    /// pass: expenses, plus corrections on the sale's own key (an additional charge is an expense,
    /// a reversal a receipt without quantity).
    fn unwritten(
        &self,
        rows: &BTreeMap<(Id, i64), ReqRows>,
        of: &AnyDocRef,
        item: &Ref<Item>,
        before: Moment,
    ) -> Result<Unwritten> {
        let layout = self.layout(STOCK)?;
        let mut out = Unwritten::default();
        for ((_, line), r) in rows.range((of.id(), i64::MIN)..=(of.id(), i64::MAX)) {
            out.lines.push(*line);
            for m in self.canonical(&r.movements, r.req.moment)? {
                if m.register != STOCK
                    || m.moment >= before
                    || m.dim(layout.item) != Some(item.to_string().as_str())
                {
                    continue;
                }
                if m.sign < 0 {
                    out.qty += m.qty;
                    out.amount += m.amount;
                } else if m.cover_of {
                    out.amount -= m.amount;
                }
            }
        }
        Ok(out)
    }

    fn layout(&self, register: &str) -> Result<&ValuedLayout> {
        self.layouts.get(register)
    }

    /// The entry Дт `dr` Кт `cr` for the account codes that a costing request or rule carries, both
    /// checked against the chart of accounts.
    pub(super) fn entry(&self, dr: &str, cr: &str, amount: Amount) -> Result<GlEntry> {
        Ok(GlEntry::between(
            self.account(dr)?,
            self.account(cr)?,
            amount,
        ))
    }

    /// The account for a code that a costing request or rule carries, checked against the chart of
    /// accounts.
    pub(super) fn account(&self, code: &str) -> Result<engine::typed::Account> {
        engine::typed::Account::parse(code, &self.chart)
    }

    /// The derived GL entries of an issue. An issue or a transfer gets one entry Dt `dr_account` Ct
    /// the account of the key. A receipt valued by the issue gets the entry of the product (the
    /// cost without the waste) and one entry per returnable waste; entries that carry nothing are
    /// left out.
    fn cost_entries(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        portions: &[Portion],
        target: Option<&Target>,
    ) -> Result<Vec<GlEntry>> {
        let r = &req.request;
        let total: Amount = portions.iter().map(|p| p.amount).sum();
        let layout = self.layout(key.register)?;
        let dr = self.chart.get(&r.dr_account);
        let cr = self.chart.get(&r.cr_account);
        let cr_sub = layout.subs(cr, key);
        let debit_subs = |to: &StockKey| -> Result<[Option<String>; 3]> {
            Ok(if r.dr_sub.iter().all(Option::is_none) {
                self.layout(to.register)?.subs(dr, to)
            } else {
                r.dr_sub.clone()
            })
        };
        let mut out = Vec::new();
        match target {
            Some(Target::Receive(spec)) if spec.fixed.is_some() => {
                if let Some(fixed) = &spec.fixed {
                    out.extend(self.fixed_entries(req, total, spec, fixed, cr_sub, &debit_subs)?);
                }
            }
            Some(Target::Receive(spec)) => {
                let waste: Amount = spec.less.iter().map(|w| w.amount).sum();
                // A negative product is a state that is not final yet: the entry waits for the next
                // pass of the key, the run refuses it when the worklist is empty
                // ([`CostingRun::refuse_waste_excess`]).
                let product = total - waste;
                let product = if product.is_negative() {
                    Amount::ZERO
                } else {
                    product
                };
                let mut e = self.entry(&r.dr_account, &r.cr_account, product)?;
                e.dr_sub = debit_subs(&spec.key)?;
                e.cr_sub = cr_sub.clone();
                if dr.is_some_and(|a| a.quantitative) && spec.qty.is_positive() {
                    e = e.dr_qty(spec.qty);
                }
                if cr.is_some_and(|a| a.quantitative) {
                    e = e.cr_qty(r.qty);
                }
                let content = if r.content.trim().is_empty() {
                    "Оприбуткування продукції з переробки".to_string()
                } else {
                    r.content.clone()
                };
                let e = e.content(content).line(r.line_no).at(req.moment);
                if !e.is_empty() {
                    out.push(e);
                }
                for w in &spec.less {
                    let wdr = self.chart.get(&w.account);
                    let mut e = self.entry(&w.account, &r.cr_account, w.amount)?;
                    e.dr_sub = self.layout(w.key.register)?.subs(wdr, &w.key);
                    e.cr_sub = cr_sub.clone();
                    if wdr.is_some_and(|a| a.quantitative) && w.qty.is_positive() {
                        e = e.dr_qty(w.qty);
                    }
                    let e = e
                        .content("Оприбуткування зворотних відходів")
                        .line(r.line_no)
                        .at(req.moment);
                    if !e.is_empty() {
                        out.push(e);
                    }
                }
            }
            Some(Target::Transfer(_)) | None => {
                let mut e = self.entry(&r.dr_account, &r.cr_account, total)?;
                e = match target {
                    Some(Target::Transfer(to)) => {
                        e.dr_sub = debit_subs(to)?;
                        e
                    }
                    // The debit of the request as the core resolved it: its slots, cost object and
                    // set.
                    Some(Target::Receive(_)) | None => e.dr_resolved_of(r),
                };
                e.cr_sub = cr_sub;
                // `debitQty: false` books the debit by amount only (282 of a kiosk without item
                // accounting); a blank value books it by quantity; a value that is not a yes/no
                // mark is an error.
                let v = r.attrs.as_ref().and_then(|a| a.get(DEBIT_QTY));
                let debit_qty =
                    engine::fields::value::boolean(DEBIT_QTY, DEBIT_QTY_LABEL, v)? != Some(false);
                if debit_qty && dr.is_some_and(|a| a.quantitative) {
                    e = e.dr_qty(r.qty);
                }
                if cr.is_some_and(|a| a.quantitative) {
                    e = e.cr_qty(r.qty);
                }
                // `attrs.drCurrency: {"currency": "USD", "amount": "100"}`: the debit is a currency
                // account, and the request names its currency amount. A return to the supplier
                // under a currency contract reduces the debt on 632 in currency at the cost of the
                // goods.
                if let Some(c) = r
                    .attrs
                    .as_ref()
                    .and_then(|a| a.get(DR_CURRENCY))
                    .and_then(Value::as_object)
                    && let Some((code, cur)) = DrCurrencyAttrs::of(c)?
                {
                    e = e.dr_cur_read(kernel::Currency::parse(&code), cur);
                }
                let content = if !r.content.trim().is_empty() {
                    r.content.clone()
                } else if target.is_some() {
                    "Переміщення запасів".to_string()
                } else {
                    "Списання запасів за собівартістю".to_string()
                };
                let e = e.content(content).line(r.line_no).at(req.moment);
                if !e.is_empty() {
                    out.push(e);
                }
            }
        }
        Ok(out)
    }

    /// A movement of the register of `key` with a batch and the resources of a portion.
    fn movement_at(
        &self,
        m: RegMovement,
        key: &StockKey,
        batch: Option<&str>,
        qty: Qty,
        amount: Amount,
        req: &StoredCostingRequest,
    ) -> Result<RegMovement> {
        let layout = self.layout(key.register)?;
        let mut m = m;
        for (name, value) in layout.dims(key, batch) {
            m = m.dim(name, value);
        }
        Ok(m.qty(layout.qty_name, qty)
            .amount(layout.amount_name, amount)
            .line(req.request.line_no)
            .at(req.moment))
    }

    /// The derived movements of a request: expenses of the key, plus receipts. A transfer gets
    /// receipts of the target key, one per portion, preserving batches. A receipt valued by the
    /// issue gets receipts of the product and its waste, in a batch of the document.
    fn cost_movements(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        portions: &[Portion],
        target: Option<&Target>,
    ) -> Result<Vec<RegMovement>> {
        // Portions of one batch that arrived at different moments stay apart only for a
        // transfer, whose receipts keep the arrival; an issue writes one movement per batch.
        let merged;
        let portions = if matches!(target, Some(Target::Transfer(_))) {
            portions
        } else {
            merged = merge_by_batch(portions);
            &merged[..]
        };
        let mut out = Vec::with_capacity(portions.len() * 2);
        for p in portions {
            let mut m = self.movement_at(
                RegMovement::expense(key.register),
                key,
                p.batch.as_deref(),
                p.qty,
                p.amount,
                req,
            )?;
            let mut attrs = match target {
                Some(Target::Transfer(to)) => Some(transfer_mark(key, to)),
                Some(Target::Receive(_)) | None => None,
            };
            // Records the write-down to net realisable value that the units leave with (НП(С)БО 9
            // п. 28). The cost written off plus this write-down is their cost before the
            // write-down: the purchase price that the minimum VAT base is compared with (п. 188.1
            // ПКУ).
            if !p.writedown.is_zero() {
                let mut a = match attrs.take() {
                    Some(Value::Object(o)) => o,
                    Some(_) | None => Row::new(),
                };
                a.insert(
                    WRITEDOWN.to_string(),
                    Value::String(p.writedown.to_string()),
                );
                attrs = Some(Value::Object(a));
            }
            if let Some(attrs) = attrs {
                m = m.attrs(attrs);
            }
            out.push(m);
        }
        match target {
            Some(Target::Transfer(to)) => {
                for p in portions {
                    // The goods keep their arrival at the enterprise and their write-down (НП(С)БО
                    // 9 п. 20, 28).
                    let mut attrs = transfer_origin(key, to);
                    if let Some(since) = p.since {
                        attrs[ARRIVED] = json!(since);
                    }
                    if !p.writedown.is_zero() {
                        attrs[WRITEDOWN] = json!(p.writedown.to_string());
                    }
                    // The provisional units among them (`domain::costing::chain`).
                    if !p.tags.is_empty() {
                        attrs[PROVISIONAL] = serde_json::to_value(&p.tags).map_err(|e| {
                            Error::internal(format!("«{PROVISIONAL}» переміщення: {e}"))
                        })?;
                    }
                    out.push(
                        self.movement_at(
                            RegMovement::receipt(to.register),
                            to,
                            p.batch.as_deref(),
                            p.qty,
                            p.amount,
                            req,
                        )?
                        .attrs(attrs),
                    );
                }
            }
            Some(Target::Receive(spec)) => {
                out.extend(self.receive_movements(req, portions, spec)?);
            }
            None => {}
        }
        Ok(out)
    }

    /// The entries of a receipt at a fixed amount (a regrading in a count, Положення № 879,
    /// розд. IV п. 5). The smaller of the cost and the amount goes Dt the account of the received
    /// goods [its subconto] Ct the account of the issued goods. An excess of the cost goes Dt the
    /// loss account Ct the account of the issued goods (a shortage beyond the norms); an excess of
    /// the amount goes Dt the account of the received goods Ct the income account.
    fn fixed_entries(
        &self,
        req: &StoredCostingRequest,
        total: Amount,
        spec: &ReceiveSpec,
        fixed: &engine::stock::FixedSpec,
        cr_sub: [Option<String>; 3],
        debit_subs: &dyn Fn(&StockKey) -> Result<[Option<String>; 3]>,
    ) -> Result<Vec<GlEntry>> {
        let r = &req.request;
        let dr = self.chart.get(&r.dr_account);
        let cr = self.chart.get(&r.cr_account);
        let received_subs = debit_subs(&spec.key)?;
        let offset = if total < fixed.amount {
            total
        } else {
            fixed.amount
        };
        let mut out = Vec::new();
        let mut e = self.entry(&r.dr_account, &r.cr_account, offset)?;
        e.dr_sub = received_subs.clone();
        e.cr_sub = cr_sub.clone();
        if dr.is_some_and(|a| a.quantitative) && spec.qty.is_positive() {
            e = e.dr_qty(spec.qty);
        }
        if cr.is_some_and(|a| a.quantitative) {
            e = e.cr_qty(r.qty);
        }
        let content = if r.content.trim().is_empty() {
            "Залік пересортиці".to_string()
        } else {
            r.content.clone()
        };
        out.push(e.content(content).line(r.line_no).at(req.moment));
        if total > fixed.amount {
            let mut e = self.entry(&fixed.loss_account, &r.cr_account, total - fixed.amount)?;
            e.dr_sub = fixed.loss_sub.clone();
            e.cr_sub = cr_sub;
            out.push(
                e.content("Сумова різниця пересортиці — нестача понад норми")
                    .line(r.line_no)
                    .at(req.moment),
            );
        } else if fixed.amount > total {
            let mut e = self.entry(&r.dr_account, &fixed.income_account, fixed.amount - total)?;
            e.dr_sub = received_subs;
            e.cr_sub = fixed.income_sub.clone();
            out.push(
                e.content("Перевищення вартості лишку пересортиці над нестачею")
                    .line(r.line_no)
                    .at(req.moment),
            );
        }
        Ok(out)
    }

    /// The receipt movements of a receipt valued by its issue. The product takes the cost of the
    /// issue minus the returnable waste plus the amount the document adds; each waste takes its own
    /// amount. The batch is the document, and the goods arrive at the enterprise at its moment
    /// (НП(С)БО 9 п. 20; Інструкція № 291, субрах. 206: the products of processing).
    fn receive_movements(
        &self,
        req: &StoredCostingRequest,
        portions: &[Portion],
        spec: &ReceiveSpec,
    ) -> Result<Vec<RegMovement>> {
        let total: Amount = portions.iter().map(|p| p.amount).sum();
        let waste: Amount = spec.less.iter().map(|w| w.amount).sum();
        let batch = req.recorder_id.to_string();
        let mut out = Vec::with_capacity(1 + spec.less.len());
        // A receipt at a fixed amount takes that amount regardless of the issue's cost (a
        // regrading); [`CostingRun::fixed_entries`] books the difference.
        let product = match &spec.fixed {
            Some(f) => f.amount,
            None => total - waste + spec.plus,
        };
        if spec.qty.is_positive() || !product.is_zero() {
            let mut m = self.movement_at(
                RegMovement::receipt(spec.key.register),
                &spec.key,
                Some(&batch),
                spec.qty,
                product,
                req,
            )?;
            // The product contains the cost of provisional units: each of its units carries a
            // share, and the issue is the source of the lot (`domain::costing::chain`). The moment
            // its chain ends is stamped when the rows are written ([`cover::stamp_until`]).
            if spec.fixed.is_none()
                && spec.qty.is_positive()
                && portions.iter().any(|p| !p.tags.is_empty())
            {
                let tag = Tag {
                    source: issue_ref(req),
                    positions: Positions::span(spec.qty),
                    whole: true,
                    until: None,
                };
                m = m.attrs(attr(
                    PROVISIONAL,
                    serde_json::to_value(vec![tag])
                        .map_err(|e| Error::internal(format!("«{PROVISIONAL}» продукції: {e}")))?,
                ));
            }
            out.push(m);
        }
        for w in &spec.less {
            out.push(self.movement_at(
                RegMovement::receipt(w.key.register),
                &w.key,
                Some(&batch),
                w.qty,
                w.amount,
                req,
            )?);
        }
        Ok(out)
    }

    /// Derived receipt of a customer return: the layer of the return document, marked with the
    /// sale so that it is read as the request's own result, not as a transfer receipt.
    fn return_movement(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        p: &Portion,
    ) -> Result<RegMovement> {
        let of = match request_kind(&req.request)? {
            RequestKind::ReturnOf(of) => of.to_string(),
            RequestKind::Issue | RequestKind::Batch(_) | RequestKind::Revalue(_) => String::new(),
        };
        Ok(self
            .movement_at(
                RegMovement::receipt(key.register),
                key,
                p.batch.as_deref(),
                p.qty,
                p.amount,
                req,
            )?
            .attrs(attr(RETURN_OF, Value::String(of.to_string()))))
    }

    /// Derived entry of a customer return: Dt the stock account (`dr_account`, item and
    /// warehouse, quantity) Ct the cost of sales (`cr_account`, subconto `attrs.crSub`).
    fn return_entry(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        p: &Portion,
    ) -> Result<Option<GlEntry>> {
        let r = &req.request;
        let layout = self.layout(key.register)?;
        let dr = self.chart.get(&r.dr_account);
        let cr = self.chart.get(&r.cr_account);
        let mut e = self.entry(&r.dr_account, &r.cr_account, p.amount)?;
        e.dr_sub = layout.subs(dr, key);
        e.cr_sub = match r
            .attrs
            .as_ref()
            .and_then(|a| a.get(CR_SUB))
            .and_then(Value::as_array)
        {
            Some(subs) => {
                let mut out: [Option<String>; 3] = Default::default();
                for (slot, v) in out.iter_mut().zip(subs) {
                    *slot = v.as_str().filter(|s| !s.is_empty()).map(str::to_string);
                }
                out
            }
            None => layout.subs(cr, key),
        };
        if dr.is_some_and(|a| a.quantitative) {
            e = e.dr_qty(p.qty);
        }
        let content = if r.content.trim().is_empty() {
            "Оприбуткування повернених товарів".to_string()
        } else {
            r.content.clone()
        };
        let e = e.content(content).line(r.line_no).at(req.moment);
        Ok((!e.is_empty()).then_some(e))
    }

    /// Marks the customer returns of `issue` on other keys of the item of `key` dirty from their
    /// moments, because the cost they take their share of has changed. A return on the same key is
    /// replayed later in the same pass.
    fn enqueue_returns_of(&mut self, issue: &Id, key: &StockKey) -> Result<()> {
        if self.returns.is_none() {
            self.returns = Some(store::returns_by_issue(&self.tx.read(), &self.org)?);
        }
        let targets: Vec<(StockKey, Moment)> = self
            .returns
            .as_ref()
            .and_then(|m| m.get(issue))
            .map(|v| {
                v.iter()
                    .filter(|(k, _)| k.item == key.item && k != key)
                    .cloned()
                    .collect()
            })
            // saturate: an issue with no customer returns enqueues none
            .unwrap_or_default();
        for (k, m) in targets {
            self.enqueue(k, m);
        }
        Ok(())
    }

    /// Marks dirty the customer returns, on other keys of the item of `key` and from `from` on, of
    /// a sale that no longer issues any of the item (unposted, deleted, or its line removed). The
    /// core deleted the rows of the sale itself, so no write of this run reports them
    /// ([`CostingRun::enqueue_returns_of`]), and the cost of the returns (their share of what the
    /// sale writes off) is gone. The key is dirty because such a sale left it. The run checks this
    /// for the keys it starts with ([`CostingRun::run`]).
    fn enqueue_returns_of_vanished(&mut self, key: &StockKey, from: Moment) -> Result<()> {
        if key.register != STOCK {
            return Ok(());
        }
        let read = self.tx.read();
        let mut by_sale: BTreeMap<Id, Vec<(StockKey, Moment)>> = BTreeMap::new();
        for r in read.costing_requests(
            &self.org,
            None,
            Some(engine::typed::AnyItemRef(key.item)),
            Some(MomentBound::Before(from)),
        )? {
            let RequestKind::ReturnOf(sale) = request_kind(&r.request)? else {
                continue;
            };
            if let Some(k) = StockKey::of_request(read.app(), &r.request)
                && &k != key
            {
                by_sale.entry(sale).or_default().push((k, r.moment));
            }
        }
        let mut vanished = Vec::new();
        for (sale, returns) in by_sale {
            let issues = read
                .recorder_costing_requests(&sale)?
                .iter()
                .any(|r| r.request.item == key.item);
            if !issues {
                vanished.extend(returns);
            }
        }
        for (k, m) in vanished {
            self.enqueue(k, m);
        }
        Ok(())
    }

    /// Derived movements of a revaluation: amount-only expenses (write-downs) and receipts
    /// (restorations) of the key by batch, marked so that they are not read as transfers.
    fn revalue_movements(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        revs: &[Revaluation],
    ) -> Result<Vec<RegMovement>> {
        revs.iter()
            .map(|r| {
                let m = if r.delta.is_negative() {
                    RegMovement::expense(key.register)
                } else {
                    RegMovement::receipt(key.register)
                };
                Ok(self
                    .movement_at(m, key, r.batch.as_deref(), Qty::ZERO, r.delta.abs(), req)?
                    .attrs(attr(REVALUE_MARK, Value::Bool(true))))
            })
            .collect()
    }

    /// Derived entries of a revaluation: the write-down Dt `dr_account` (946) Ct stock and the
    /// restoration Dt stock Ct `gainAccount` (719) (Інструкція 291; П(С)БО 9 п. 26, 28).
    fn revalue_entries(
        &self,
        key: &StockKey,
        req: &StoredCostingRequest,
        revs: &[Revaluation],
    ) -> Result<Vec<GlEntry>> {
        let r = &req.request;
        let RequestKind::Revalue(spec) = request_kind(r)? else {
            return Ok(Vec::new());
        };
        let down: Amount = revs
            .iter()
            .filter(|x| x.delta.is_negative())
            .map(|x| -x.delta)
            .sum();
        let up: Amount = revs
            .iter()
            .filter(|x| x.delta.is_positive())
            .map(|x| x.delta)
            .sum();
        let stock = self
            .layout(key.register)?
            .subs(self.chart.get(&r.cr_account), key);
        let mut out = Vec::new();
        if down.is_positive() {
            let mut e = self
                .entry(&r.dr_account, &r.cr_account, down)?
                .dr_resolved_of(r);
            e.cr_sub = stock.clone();
            let content = if r.content.trim().is_empty() {
                "Уцінка запасів до чистої вартості реалізації".to_string()
            } else {
                r.content.clone()
            };
            out.push(e.content(content).line(r.line_no).at(req.moment));
        }
        if up.is_positive() {
            let mut e = self.entry(&r.cr_account, &spec.gain_account, up)?;
            e.dr_sub = stock;
            e.cr_sub = [spec.gain_sub.clone(), None, None];
            let content = if spec.gain_content.trim().is_empty() {
                "Відновлення вартості запасів у межах попередньої уцінки".to_string()
            } else {
                spec.gain_content.clone()
            };
            out.push(e.content(content).line(r.line_no).at(req.moment));
        }
        Ok(out)
    }

    /// The canonical form of movements about to be written.
    fn canonical(&self, movements: &[RegMovement], moment: Moment) -> Result<Vec<MovRow>> {
        movements
            .iter()
            .map(|m| {
                let (layout, def) = self.layouts.with_def(&m.register).ok_or_else(|| {
                    Error::internal(format!("регістр «{}» не є оцінюваним", m.register))
                })?;
                canonical_movement(m, moment, def, layout)
            })
            .collect()
    }

    fn sync_request(
        &mut self,
        key: &StockKey,
        req: &StoredCostingRequest,
        movements: Vec<RegMovement>,
        entries: Vec<GlEntry>,
        target: Option<&Target>,
    ) -> Result<()> {
        let line = req.request.line_no;
        if !self.written.insert((req.recorder_id, line)) {
            return Err(Error::internal(format!(
                "перерахунок собівартості: рядок {line} документа {} записано двічі за один прохід",
                req.recorder_id
            )));
        }
        let desired_movs = self.canonical(&movements, req.moment)?;
        // A cost correction is dated at the receipt that made it.
        let desired_entries: Vec<EntryRow> = entries
            .iter()
            // saturate: an entry without its own moment takes the moment of its request
            .map(|e| EntryRow::of(e, e.moment.unwrap_or(req.moment)))
            .collect();
        let read = self.tx.read();
        let existing_movs = store::derived_movements(&read, &self.layouts, &req.recorder_id, line)?;
        let existing_entries = store::derived_entries(&read, &req.recorder_id, line)?;
        if existing_movs == desired_movs && existing_entries == desired_entries {
            return Ok(());
        }
        // Picks the rows that are events of a key (`costing_events`): the receipts, and every row
        // on another key (a correction there, `coverTo`, is an expense when the covering receipt
        // was cheaper). A correction on the issue's own key (`coverOf`) is a result of the request,
        // not an event, so it never makes a key dirty, least of all the key of the pass.
        let is_event = |m: &MovRow| -> Result<bool> {
            Ok(!m.cover_of && (m.sign > 0 || self.layouts.key_of(m)?.is_some_and(|k| &k != key)))
        };
        let events = |rows: &[MovRow]| -> Result<Vec<MovRow>> {
            let kept = rows.iter().map(|m| Ok(is_event(m)?.then(|| m.clone())));
            kept.filter_map(Result::transpose).collect()
        };
        let (before, after) = (events(&existing_movs)?, events(&desired_movs)?);
        let target_changed = before != after;
        self.tx.delete_movements(&req.recorder_id, Some(line))?;
        self.tx.delete_gl_entries(&req.recorder_id, Some(line))?;
        let rec = req.recorder();
        for m in &movements {
            self.tx.insert_movement(&rec, m)?;
        }
        for e in &entries {
            self.tx.insert_gl_entry(&rec, e, &self.chart)?;
        }
        self.changed += 1;
        let issue = request_kind(&req.request)? == RequestKind::Issue;
        if target.is_none() && issue {
            self.enqueue_returns_of(&req.recorder_id, key)?;
        }
        if target_changed && (target.is_some() || issue) {
            // Collects the keys that received the goods (or their corrections) before and those
            // that receive them now.
            let mut targets: BTreeSet<StockKey> = BTreeSet::new();
            for m in before.iter().chain(&after) {
                targets.extend(self.layouts.key_of(m)?);
            }
            if let Some(t) = target {
                targets.insert(t.key().clone());
            }
            if let Some(Target::Receive(spec)) = target {
                targets.extend(spec.less.iter().map(|w| w.key.clone()));
            }
            for k in targets {
                self.enqueue(k, req.moment);
            }
        }
        Ok(())
    }
}
