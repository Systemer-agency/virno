//! The pure costing state of one stock key (warehouse × item): FIFO layers or a moving average.
//!
//! The state is a deterministic function of the key's ordered events, so the incremental
//! recalculation (restore from a checkpoint, replay, write the diff) and the full one (replay from
//! scratch) produce the same result. Rules:
//!
//! * **Receipt** `(q, a)`, `q > 0`: first covers the open shortages ([`Short`], see below); with
//!   the rest, FIFO adds a layer and the average method adds to the running totals. The receipt
//!   becomes the reference unit cost. FIFO keeps the layers in the order of their arrival at the
//!   enterprise (`since`, the moment of the receipt that brought the goods in), not at the
//!   warehouse: a layer received by an internal transfer keeps the arrival moment of the layer it
//!   came from and takes its place among the older layers (НП(С)БО 9 п. 20: «у тій послідовності, у
//!   якій вони надходили до підприємства (відображені у бухгалтерському обліку)»; a transfer is no
//!   receipt to the enterprise). It also brings the write-down it carries (п. 28, see below).
//! * **Issue** `q` (a costing request):
//!   * FIFO consumes the oldest layers. A partially consumed layer gives
//!     `layer_amount × taken / layer_qty` rounded to kopecks (`Qty::share_of`), and a fully
//!     consumed one gives its whole remaining amount, so layers never leave rounding residue.
//!   * Average: `amount × q / qty` of the running totals; issuing the whole quantity takes the
//!     whole amount.
//!   * A shortage (when negative stock is allowed, or a back-dated document creates one) is written
//!     off at a provisional cost: the current average, else the reference unit cost (zero when
//!     there has never been a receipt). It stays open ([`Short`], with the request it belongs to)
//!     until receipts cover it.
//! * **Cover**: a receipt covers the open shortages in the order they arose (НП(С)БО 9 п. 20), each
//!   by the smaller of what is open and what the receipt has left. The covered units take the cost
//!   of the receipt (НП(С)БО 9 п. 9), so no price difference stays in the stock. The difference
//!   between that cost and the provisional one is a [`Cover`] of the issue: the calculator books it
//!   as a correction of the cost of that issue on the date of the receipt (НП(С)БО 6 п. 6–8: a
//!   change of an accounting estimate). The rule is the same for FIFO and the average. A shortage
//!   of a direct movement of another source (no request to correct) leaves the difference in the
//!   stock ([`CostState::residue`]).
//! * **Batch issue** (a return to the supplier of a receipt): FIFO takes the layers of the batch
//!   first and the rest by FIFO; the average method issues at the average.
//! * **Revaluation to net realisable value** (П(С)БО 9 п. 24–28): the carrying amount of `q` units
//!   (layers in FIFO order, or of one batch) is brought down to `q × NRV`; a later higher NRV
//!   restores the value within the earlier write-down that the layers still carry. Every layer
//!   keeps the write-down it carries (`writedown`); issues take their share of it along, and a
//!   transfer hands it to the receiving warehouse together with the carrying amount (the limit of
//!   п. 28 belongs to the goods, not to the place where they are kept).
//! * **Direct movements** of other sources with a fixed amount (rare: modules normally issue
//!   through costing requests) change the state by exactly their quantity and amount.
//! * Switching the method to average collapses the layers into totals; switching back to FIFO
//!   starts from one layer without a batch.

use std::collections::VecDeque;

use engine::InventoryMethod;
use kernel::{Amount, Id, Moment, Price, Qty};
use serde::{Deserialize, Serialize};

use super::chain::{Chain, Positions, Tag, add_tags, take_tags};

/// A FIFO layer; for the average method, the single aggregate layer without a batch.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Layer {
    /// Batch document id (`stock.batch`); `None` for the average method and for receipts that
    /// carry no batch.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub batch: Option<String>,
    /// When the goods of the layer arrived at the enterprise (with the receipt that brought them
    /// in; kept through internal transfers); it sets the FIFO order (НП(С)БО 9 п. 20). `None` for
    /// the aggregate of the average method (also the one carried into FIFO after a change of the
    /// method); such layers count as the oldest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Moment>,
    pub qty: Qty,
    pub amount: Amount,
    /// The write-down to net realisable value that the layer carries (≥ 0); it limits a later
    /// restoration (П(С)БО 9 п. 28).
    #[serde(default, skip_serializing_if = "amount_is_zero")]
    pub writedown: Amount,
    /// Provisional units of issues that the layer carries ([`super::chain`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<Tag>,
}

impl Layer {
    fn new(batch: Option<String>, qty: Qty, amount: Amount) -> Self {
        Layer {
            batch,
            since: None,
            qty,
            amount,
            writedown: Amount::ZERO,
            tags: Vec::new(),
        }
    }

    /// Takes `take ≤ qty` units and returns their amount, their share of the write-down and the
    /// provisional positions that leave with them.
    fn take(&mut self, take: Qty) -> (Amount, Amount, Vec<Tag>) {
        let cost = take.share_of(self.qty, self.amount);
        let wd = take.share_of(self.qty, self.writedown);
        let tags = take_tags(&mut self.tags, take, self.qty);
        self.qty -= take;
        self.amount -= cost;
        self.writedown -= wd;
        (cost, wd, tags)
    }

    /// The consumed part `(take, cost, wd, tags)` of this layer as a portion.
    fn portion(&self, qty: Qty, amount: Amount, writedown: Amount, tags: Vec<Tag>) -> Portion {
        Portion {
            batch: self.batch.clone(),
            since: self.since,
            qty,
            amount,
            writedown,
            tags,
        }
    }
}

/// A change that a revaluation makes to the carrying amount of part of a layer: negative is a
/// write-down (Dt 946 Ct stock), positive a restoration (Dt stock Ct 719).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revaluation {
    pub batch: Option<String>,
    /// Units revalued.
    pub qty: Qty,
    /// Carrying amount before.
    pub carrying: Amount,
    /// Signed change of the amount.
    pub delta: Amount,
}

/// Quantity and amount that define a unit cost (`amount / qty`, `qty > 0`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitCost {
    pub qty: Qty,
    pub amount: Amount,
}

impl UnitCost {
    /// Cost of `qty` units at this unit cost, rounded to kopecks.
    pub fn cost_of(self, qty: Qty) -> Amount {
        qty.share_of(self.qty, self.amount)
    }
}

/// A part of the stock that leaves a key (one written-off movement) or arrives at it (a
/// receipt; a transfer receipt is the portion issued by the sending key).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Portion {
    pub batch: Option<String>,
    /// Arrival at the enterprise (see [`Layer::since`]).
    pub since: Option<Moment>,
    pub qty: Qty,
    pub amount: Amount,
    /// Write-down to net realisable value that leaves with the portion (П(С)БО 9 п. 28).
    pub writedown: Amount,
    /// Provisional units of issues among the units of the portion ([`super::chain`]).
    pub tags: Vec<Tag>,
}

impl Portion {
    /// A portion without an arrival moment, a write-down and provisional units.
    pub fn new(batch: Option<String>, qty: Qty, amount: Amount) -> Self {
        Portion {
            batch,
            since: None,
            qty,
            amount,
            writedown: Amount::ZERO,
            tags: Vec::new(),
        }
    }

    /// Returns the portion with its arrival at the enterprise set to `since`.
    pub fn since(mut self, since: Option<Moment>) -> Self {
        self.since = since;
        self
    }
}

/// The costing request that an issue was made by: a later correction of its cost belongs to that
/// request (the derived rows of the calculator are the rows of a request line, by the core's
/// costing protocol).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IssueRef {
    pub recorder: Id,
    pub line: i64,
    /// When the issue was made: a correction in a later year goes to other operating income or
    /// expenses (situation 2 of a cover).
    pub moment: Moment,
}

/// Units an issue took beyond the stock of the key: written off at a provisional cost until
/// receipts cover them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Short {
    /// The issue; `None` for a direct expense of another source at a fixed amount, whose cost the
    /// calculator does not correct (the difference stays in the stock, [`CostState::residue`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub issue: Option<IssueRef>,
    /// The units not covered yet (> 0).
    pub qty: Qty,
    /// Their provisional cost.
    pub amount: Amount,
    /// Which of the provisional units of the issue are still open (`[0, n)` when it arose; a
    /// receipt covers the first of them, units of the issue that come back cancel theirs).
    #[serde(default, skip_serializing_if = "Positions::is_empty")]
    pub positions: Positions,
    /// Whether the issue moves the goods to another key (a transfer, a receipt valued by the
    /// issue). Provisional units of another issue that cover its shortage then stand for the
    /// provisional units it has passed on ([`super::chain::Taken::alias`]), and a correction of
    /// them moves on to where those went ([`super::chain`]).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub moves: bool,
}

/// A change of the cost of `issue` on the date of a receipt. Either the receipt covered `qty` units
/// of the issue's own shortage (`source == issue`; they cost `actual`, their share of the receipt,
/// not the `provisional` cost the issue wrote them off at), or `issue` took provisional units of
/// `source` that another key passed to this one, and the correction of `source` reached them
/// ([`super::chain`]). `positions` says which provisional units of `source` it concerns: a transfer
/// passes the correction on to where they went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cover {
    pub issue: IssueRef,
    pub source: IssueRef,
    /// Whose provisional positions `positions` are: those of `source`, or of `issue` itself when
    /// the units of `source` covered its shortage and stand for its own
    /// ([`super::chain::Taken::alias`]).
    pub of: IssueRef,
    pub positions: Positions,
    /// Those of `positions` whose correction is not final yet: their holders keep them
    /// ([`super::chain::CoverUnits::keep`]).
    pub keep: Positions,
    /// Whether this is the correction of the product of a receipt valued by its issue
    /// ([`super::chain::Tag`]).
    pub whole: bool,
    pub qty: Qty,
    /// Positive is an additional charge, negative a reversal.
    pub delta: Amount,
    /// For the issue's own shortage: the provisional cost of the covered units and their share of
    /// the receipt.
    pub prices: Option<(Amount, Amount)>,
    /// The provisional cost of the units the correction concerns: those of the issue's own
    /// shortage, or its share of what the correction of another issue carried
    /// ([`super::chain::CoverUnits::provisional`]).
    pub provisional: Option<Amount>,
    /// The issues that passed the correction on as their own positions
    /// ([`super::chain::CoverUnits::path`]).
    pub path: Vec<super::chain::Passed>,
    /// How many keys the correction has passed (0 is the cover itself,
    /// [`super::chain::CoverUnits`]).
    pub depth: u32,
    /// For the own shortage of an issue that moves the goods, covered by provisional units of other
    /// issues: when the chain of each of them ends (`None` while still open). The chain of the
    /// issue's units that they stand for ends no sooner.
    pub standing: Vec<Option<Moment>>,
}

/// Costing state of a key.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CostState {
    /// Layers with positive quantity in FIFO order.
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    pub layers: VecDeque<Layer>,
    /// The open shortages in the order they arose; non-empty only when there are no layers.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub short: Vec<Short>,
    /// An amount without units: what a direct movement of another source left beyond the layers
    /// (its fixed amount differs from their cost), or a correction of a cost that reached a key
    /// without goods. It joins the next layer.
    #[serde(default, skip_serializing_if = "amount_is_zero")]
    pub residue: Amount,
    /// Unit cost used to value shortages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reference: Option<UnitCost>,
    /// The issues of the key that took provisional units of another issue, by that issue
    /// ([`super::chain`]).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub chains: Vec<Chain>,
    /// The issue that took the last units of the key, leaving neither layers nor open shortages
    /// (`None` if a movement of another source took them). A correction that reaches the key while
    /// it has no goods is passed on to it ([`CostState::correct`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_out: Option<IssueRef>,
}

impl CostState {
    /// Total quantity (layers − open shortages).
    pub fn qty(&self) -> Qty {
        self.layers.iter().map(|l| l.qty).sum::<Qty>() - self.short.iter().map(|s| s.qty).sum()
    }

    /// Total amount (layers + residue − the provisional cost of the open shortages).
    pub fn amount(&self) -> Amount {
        self.layers.iter().map(|l| l.amount).sum::<Amount>() + self.residue
            - self.short.iter().map(|s| s.amount).sum()
    }

    /// Write-down to net realisable value carried by the stock.
    pub fn writedown(&self) -> Amount {
        self.layers.iter().map(|l| l.writedown).sum()
    }

    /// Whether the state carries nothing at all.
    pub fn is_empty(&self) -> bool {
        self.layers.is_empty()
            && self.short.is_empty()
            && self.residue.is_zero()
            && self.reference.is_none()
            && self.chains.is_empty()
            && self.last_out.is_none()
    }

    /// The quantity, amount, write-down and provisional units of the layers (the pool of the
    /// average method).
    fn pool(&self) -> (Qty, Amount, Amount, Vec<Tag>) {
        let mut tags = Vec::new();
        let (q, a, w) =
            self.layers
                .iter()
                .fold((Qty::ZERO, Amount::ZERO, Amount::ZERO), |(q, a, w), l| {
                    add_tags(&mut tags, l.tags.iter().cloned());
                    (q + l.qty, a + l.amount, w + l.writedown)
                });
        (q, a, w, tags)
    }

    /// Replaces the layers with one aggregate of `qty ≥ 0` (average method); an amount left
    /// without units is the residue.
    fn set_pool(&mut self, qty: Qty, amount: Amount, writedown: Amount, tags: Vec<Tag>) {
        self.layers.clear();
        if qty.is_positive() {
            let mut layer = Layer::new(None, qty, amount);
            layer.writedown = writedown.max_of(Amount::ZERO);
            layer.tags = tags;
            self.layers.push_back(layer);
        } else {
            self.residue += amount;
        }
    }

    /// Brings the state to the shape of the method (average → one aggregate layer).
    fn normalize(&mut self, method: InventoryMethod) {
        if method == InventoryMethod::Average
            && (self.layers.len() > 1 || self.layers.front().is_some_and(|l| l.batch.is_some()))
        {
            let (qty, amount, writedown, tags) = self.pool();
            self.set_pool(qty, amount, writedown, tags);
        }
    }

    /// Average method: after every event the current average becomes the reference unit cost.
    pub(super) fn remember_average(&mut self, method: InventoryMethod) {
        if method == InventoryMethod::Average {
            let qty = self.qty();
            if qty.is_positive() {
                self.reference = Some(UnitCost {
                    qty,
                    amount: self.amount(),
                });
            }
        }
    }

    /// Covers the open shortages with the receipt `lot`, in the order they arose (НП(С)БО 9 п. 20,
    /// situation 1 of a cover): each by the smaller of what is open and what the receipt has left,
    /// with the covered units at their share of the receipt.
    fn cover(&mut self, lot: &mut Layer) -> Vec<Cover> {
        let mut out = Vec::new();
        while lot.qty.is_positive() {
            let Some(open) = self.short.first_mut() else {
                break;
            };
            let take = lot.qty.min_of(open.qty);
            // The write-down of the covered units leaves with them, because they are gone.
            let (actual, _, tags) = lot.take(take);
            let provisional = take.share_of(open.qty, open.amount);
            open.qty -= take;
            open.amount -= provisional;
            let issue = open.issue;
            let moves = open.moves;
            // Provisional units of the issue itself that came back cancel their positions, those
            // still open; the rest of the receipt covers its first open positions
            // ([`super::chain`]). Own units whose positions an earlier part of the receipt has
            // covered already (a transfer both ways in one document: the units of the receipt come
            // in portions) are units like any other: they cover the next open positions and stand
            // for them (`home`), so a correction that follows them home moves on.
            let mut own = Qty::ZERO;
            let mut home: Vec<Tag> = Vec::new();
            for t in tags.iter().filter(|t| Some(t.source) == issue) {
                let still = t.positions.intersect(&open.positions);
                open.positions.remove(&still);
                own += still.len();
                let mut covered = t.positions.clone();
                covered.remove(&still);
                if !covered.is_empty() {
                    home.push(Tag {
                        positions: covered,
                        ..t.clone()
                    });
                }
            }
            let positions = open.positions.take_first((take - own).max_of(Qty::ZERO));
            if open.qty.is_zero() {
                // `share_of` gives the whole amount for the whole quantity, so nothing is left.
                self.residue -= open.amount;
                self.short.remove(0);
            }
            // The whole receipt went to the shortage of `issue`: its units are the last ones gone,
            // and an amount without units that the key had kept moves on with them.
            if lot.qty.is_zero() {
                self.note_last_out(issue);
                if let Some(by) = issue
                    && self.without_goods()
                {
                    out.extend(self.residue_cover(by));
                }
            }
            // Provisional units of other issues now stand for the units of this one. An expense
            // simply holds them. An issue that moved the goods holds them in place of the
            // provisional units it passed on, so this cover's correction of those units is not
            // final (`Short::moves`).
            let (keep, standing) = match issue {
                Some(by) if moves => {
                    let others: Vec<Tag> =
                        tags.iter().filter(|t| t.source != by).cloned().collect();
                    let standing = others.iter().map(|t| t.until).collect();
                    let stand: Vec<Tag> = others.into_iter().chain(home).collect();
                    (self.record_standing(by, &stand, &positions), standing)
                }
                _ => {
                    self.record_taken(issue, &tags);
                    (Positions::default(), Vec::new())
                }
            };
            match issue {
                Some(issue) => out.push(Cover {
                    issue,
                    source: issue,
                    of: issue,
                    positions,
                    keep,
                    whole: false,
                    qty: take,
                    delta: actual - provisional,
                    prices: Some((provisional, actual)),
                    provisional: Some(provisional),
                    path: Vec::new(),
                    depth: 0,
                    standing,
                }),
                // There is no request to correct, so the difference stays in the stock.
                None => self.residue += actual - provisional,
            }
        }
        out
    }

    /// Receives `p.qty > 0` for `p.amount` (with the write-down it carries). The receipt covers the
    /// open shortages first ([`Cover`]), and the rest becomes a layer; FIFO places it after every
    /// layer that arrived at the enterprise no later than `p.since`.
    pub fn receive(&mut self, method: InventoryMethod, p: Portion) -> Vec<Cover> {
        let Portion {
            batch,
            since,
            qty,
            amount,
            writedown,
            tags,
        } = p;
        debug_assert!(qty.is_positive());
        self.normalize(method);
        self.reference = Some(UnitCost { qty, amount });
        self.arrive(&tags);
        let mut lot = Layer::new(batch, qty, amount);
        lot.since = since;
        lot.writedown = writedown.max_of(Amount::ZERO);
        lot.tags = tags;
        let covers = self.cover(&mut lot);
        if lot.qty.is_positive() {
            lot.amount += std::mem::take(&mut self.residue);
            match method {
                InventoryMethod::Fifo => {
                    let at = self
                        .layers
                        .iter()
                        .position(|l| l.since > since)
                        // saturate: with no later layer, the new one goes last
                        .unwrap_or(self.layers.len());
                    self.layers.insert(at, lot);
                }
                InventoryMethod::Average => {
                    let (q, a, w, mut t) = self.pool();
                    add_tags(&mut t, lot.tags);
                    self.set_pool(q + lot.qty, a + lot.amount, w + lot.writedown, t);
                }
            }
        }
        self.remember_average(method);
        covers
    }

    /// Issues `qty > 0` at cost for the request `by`. Returns the consumed portions (adjacent
    /// portions of the same batch are merged); their quantities always add up to `qty`. The part
    /// the stock does not have becomes an open shortage of `by` at the provisional cost.
    pub fn issue(
        &mut self,
        method: InventoryMethod,
        qty: Qty,
        by: Option<IssueRef>,
    ) -> Vec<Portion> {
        debug_assert!(qty.is_positive());
        self.normalize(method);
        let mut out = Vec::new();
        match method {
            InventoryMethod::Fifo => {
                let mut rest = qty;
                while rest.is_positive() {
                    let Some(mut front) = self.layers.pop_front() else {
                        break;
                    };
                    let take = rest.min_of(front.qty);
                    let (cost, wd, tags) = front.take(take);
                    self.record_taken(by, &tags);
                    push_portion(&mut out, front.portion(take, cost, wd, tags));
                    if front.qty.is_zero() {
                        // share_of returns the whole amount for the whole quantity, so the
                        // amount is zero; keep any residue defensively.
                        self.residue += front.amount;
                    } else {
                        self.layers.push_front(front);
                    }
                    rest -= take;
                }
                if rest.is_positive() {
                    let cost = self
                        .reference
                        .map(|r| r.cost_of(rest))
                        // saturate: with nothing received yet to price the rest, its provisional
                        // cost is zero; it is kept as a `Short`, which the stock balance shows and
                        // the next receipt revalues
                        .unwrap_or(Amount::ZERO);
                    self.short.push(Short {
                        issue: by,
                        qty: rest,
                        amount: cost,
                        positions: own_positions(by, rest),
                        moves: false,
                    });
                    let mut p = Portion::new(None, rest, cost);
                    p.tags = own_tags(by, rest);
                    push_portion(&mut out, p);
                }
            }
            InventoryMethod::Average => {
                let (pool_qty, pool_amount, writedown, mut tags) = self.pool();
                let p = if pool_qty >= qty {
                    let cost = qty.share_of(pool_qty, pool_amount);
                    let wd_left = if pool_qty > qty {
                        writedown - qty.share_of(pool_qty, writedown)
                    } else {
                        Amount::ZERO
                    };
                    let taken = take_tags(&mut tags, qty, pool_qty);
                    self.set_pool(pool_qty - qty, pool_amount - cost, wd_left, tags);
                    self.record_taken(by, &taken);
                    let mut p = Portion::new(None, qty, cost);
                    p.writedown = (writedown - wd_left).max_of(Amount::ZERO);
                    p.tags = taken;
                    p
                } else {
                    // The whole pool, the rest at its average (or the last reference).
                    let short = qty - pool_qty;
                    let provisional = if pool_qty.is_positive() {
                        short.share_of(pool_qty, pool_amount)
                    } else {
                        self.reference
                            .map(|r| r.cost_of(short))
                            // saturate: with nothing received yet to price the rest, its
                            // provisional cost is zero; it is kept as a `Short`, which the stock
                            // balance shows and the next receipt revalues
                            .unwrap_or(Amount::ZERO)
                    };
                    self.layers.clear();
                    self.short.push(Short {
                        issue: by,
                        qty: short,
                        amount: provisional,
                        positions: own_positions(by, short),
                        moves: false,
                    });
                    self.record_taken(by, &tags);
                    let mut p = Portion::new(None, qty, pool_amount + provisional);
                    p.writedown = writedown.max_of(Amount::ZERO);
                    add_tags(&mut tags, own_tags(by, short));
                    p.tags = tags;
                    p
                };
                out.push(p);
            }
        }
        self.note_last_out(by);
        self.hand_over_residue(by, &mut out);
        self.remember_average(method);
        out
    }

    /// Whether the key has no goods: neither layers nor open shortages.
    pub fn without_goods(&self) -> bool {
        self.layers.is_empty() && self.short.is_empty()
    }

    /// After an issue by `by`: if it took the last units of the key, remembers it
    /// ([`CostState::last_out`]), so that a correction reaching the key while it has no goods is
    /// passed on to this issue.
    fn note_last_out(&mut self, by: Option<IssueRef>) {
        if self.without_goods() {
            self.last_out = by;
        }
    }

    /// If an issue by `by` took the last units of the key, it also takes the amount without units
    /// that the key kept (`residue`: corrections that reached it while it had no layers). A key
    /// without goods carries no value (L3 `engine.stock_zero_qty_zero_amount`), and that value is
    /// the cost of the units the issue took (НП(С)БО 9 п. 16).
    fn hand_over_residue(&mut self, by: Option<IssueRef>, out: &mut [Portion]) {
        if by.is_none() || !self.without_goods() || self.residue.is_zero() {
            return;
        }
        if let Some(last) = out.last_mut() {
            last.amount += std::mem::take(&mut self.residue);
        }
    }

    /// Turns the amount without units that the key kept into a correction of the cost of `by`, when
    /// a receipt has just covered the shortage of `by` using all of its units and the key has no
    /// goods after it. The correction has no positions, like a correction that reaches a key
    /// without goods ([`CostState::correct`]).
    fn residue_cover(&mut self, by: IssueRef) -> Option<Cover> {
        if self.residue.is_zero() {
            return None;
        }
        let delta = std::mem::take(&mut self.residue);
        Some(Cover {
            issue: by,
            source: by,
            of: by,
            positions: Positions::default(),
            keep: Positions::default(),
            whole: false,
            qty: Qty::ZERO,
            delta,
            prices: None,
            provisional: None,
            path: vec![super::chain::Passed {
                issue: by,
                positions: Positions::default(),
            }],
            depth: 0,
            standing: Vec::new(),
        })
    }

    /// Issue of `qty > 0` of one batch first (FIFO): the layers of `batch` in their order, then
    /// the rest by FIFO. The average method issues at the average.
    pub fn issue_batch(
        &mut self,
        method: InventoryMethod,
        qty: Qty,
        batch: &str,
        by: Option<IssueRef>,
    ) -> Vec<Portion> {
        debug_assert!(qty.is_positive());
        if method == InventoryMethod::Average {
            return self.issue(method, qty, by);
        }
        self.normalize(method);
        let mut out = Vec::new();
        let mut rest = qty;
        let mut i = 0;
        while rest.is_positive() && i < self.layers.len() {
            if self.layers[i].batch.as_deref() != Some(batch) {
                i += 1;
                continue;
            }
            // `i` is in range (the condition of the loop)
            let Some(mut layer) = self.layers.remove(i) else {
                break;
            };
            let take = rest.min_of(layer.qty);
            let (cost, wd, tags) = layer.take(take);
            self.record_taken(by, &tags);
            push_portion(&mut out, layer.portion(take, cost, wd, tags));
            rest -= take;
            if layer.qty.is_zero() {
                self.residue += layer.amount;
            } else {
                self.layers.insert(i, layer);
                i += 1;
            }
        }
        if rest.is_positive() {
            for p in self.issue(method, rest, by) {
                push_portion(&mut out, p);
            }
        }
        self.note_last_out(by);
        self.hand_over_residue(by, &mut out);
        out
    }

    /// Returns the carrying amount of `qty` units (the units of `batch` if given, else in FIFO
    /// order) without changing the state; units beyond the stock count as nothing.
    pub fn carrying(&self, method: InventoryMethod, qty: Qty, batch: Option<&str>) -> Amount {
        let mut rest = qty;
        let mut out = Amount::ZERO;
        for layer in &self.layers {
            if !rest.is_positive() {
                break;
            }
            if method == InventoryMethod::Fifo && batch.is_some() && layer.batch.as_deref() != batch
            {
                continue;
            }
            let take = rest.min_of(layer.qty);
            rest -= take;
            out += take.share_of(layer.qty, layer.amount);
        }
        out
    }

    /// Revalues `qty` units to the net realisable value `nrv` per unit (П(С)БО 9 п. 24–28): the
    /// units of `batch` if given, else the layers in FIFO order (the units that leave first). A
    /// part whose carrying amount exceeds `units × nrv` is written down to it. A part carried below
    /// it is restored up to it, within the write-down the layer carries. Units beyond the stock are
    /// ignored. Returns the changes with a non-zero `delta`.
    pub fn revalue(
        &mut self,
        method: InventoryMethod,
        qty: Qty,
        nrv: Price,
        batch: Option<&str>,
    ) -> Vec<Revaluation> {
        self.normalize(method);
        let mut out = Vec::new();
        let mut rest = qty;
        for layer in self.layers.iter_mut() {
            if !rest.is_positive() {
                break;
            }
            if method == InventoryMethod::Fifo && batch.is_some() && layer.batch.as_deref() != batch
            {
                continue;
            }
            let take = rest.min_of(layer.qty);
            rest -= take;
            let carrying = take.share_of(layer.qty, layer.amount);
            let target = nrv * take;
            let delta = if carrying > target {
                // write-down: Dt 946 Ct stock (п. 24, 26)
                target - carrying
            } else {
                // Restoration within the earlier write-down: Dt stock Ct 719 (п. 28).
                let carried = take.share_of(layer.qty, layer.writedown);
                (target - carrying).min_of(carried)
            };
            if delta.is_zero() {
                continue;
            }
            layer.amount += delta;
            layer.writedown -= delta;
            out.push(Revaluation {
                batch: layer.batch.clone(),
                qty: take,
                carrying,
                delta,
            });
        }
        self.remember_average(method);
        out
    }

    /// Applies a direct expense of `qty > 0` for a fixed `amount` (a movement of another source).
    /// FIFO takes the layers of `batch` first. The difference between `amount` and the layer costs
    /// stays in the stock, so the state follows the register exactly. Units beyond the stock are a
    /// shortage without a request, whose cost is the part of `amount` that the layers did not give.
    pub fn remove(
        &mut self,
        method: InventoryMethod,
        batch: Option<&str>,
        qty: Qty,
        amount: Amount,
    ) {
        debug_assert!(qty.is_positive());
        self.normalize(method);
        match method {
            InventoryMethod::Fifo => {
                let mut rest = qty;
                let mut removed = Amount::ZERO;
                if let Some(b) = batch {
                    let mut i = 0;
                    while rest.is_positive() && i < self.layers.len() {
                        if self.layers[i].batch.as_deref() != Some(b) {
                            i += 1;
                            continue;
                        }
                        // `i` is in range (the condition of the loop)
                        let Some(mut layer) = self.layers.remove(i) else {
                            break;
                        };
                        let take = rest.min_of(layer.qty);
                        let (cost, _, tags) = layer.take(take);
                        self.record_taken(None, &tags);
                        removed += cost;
                        rest -= take;
                        if layer.qty.is_zero() {
                            removed += layer.amount;
                        } else {
                            self.layers.insert(i, layer);
                            i += 1;
                        }
                    }
                }
                while rest.is_positive() {
                    let Some(mut front) = self.layers.pop_front() else {
                        break;
                    };
                    let take = rest.min_of(front.qty);
                    let (cost, _, tags) = front.take(take);
                    self.record_taken(None, &tags);
                    removed += cost;
                    rest -= take;
                    if front.qty.is_zero() {
                        removed += front.amount;
                    } else {
                        self.layers.push_front(front);
                    }
                }
                if rest.is_positive() {
                    self.short.push(Short {
                        issue: None,
                        qty: rest,
                        amount: amount - removed,
                        positions: Positions::default(),
                        moves: false,
                    });
                } else {
                    // What the layers gave up differs from the movement amount: the difference
                    // stays in the stock.
                    self.adjust_amount(method, None, removed - amount);
                }
            }
            InventoryMethod::Average => {
                let (pool_qty, pool_amount, writedown, mut tags) = self.pool();
                if pool_qty >= qty {
                    let wd_left = if pool_qty > qty {
                        writedown - qty.share_of(pool_qty, writedown)
                    } else {
                        Amount::ZERO
                    };
                    let taken = take_tags(&mut tags, qty, pool_qty);
                    self.record_taken(None, &taken);
                    self.set_pool(pool_qty - qty, pool_amount - amount, wd_left, tags);
                } else {
                    self.layers.clear();
                    self.record_taken(None, &tags);
                    self.short.push(Short {
                        issue: None,
                        qty: qty - pool_qty,
                        amount: amount - pool_amount,
                        positions: Positions::default(),
                        moves: false,
                    });
                }
            }
        }
        self.remember_average(method);
    }

    /// Applies a change of the amount only (a movement with zero quantity): it goes to the layer of
    /// `batch`, else to the newest layer, else into the residue.
    pub fn adjust_amount(&mut self, method: InventoryMethod, batch: Option<&str>, delta: Amount) {
        if delta.is_zero() {
            return;
        }
        self.normalize(method);
        let target = batch
            .and_then(|b| {
                self.layers
                    .iter()
                    .rposition(|l| l.batch.as_deref() == Some(b))
            })
            .or_else(|| self.layers.len().checked_sub(1));
        match target {
            Some(i) => self.layers[i].amount += delta,
            None => self.residue += delta,
        }
        self.remember_average(method);
    }

    /// Applies a signed change of a movement of another source (`sign × resources`) made at
    /// `at` (a receipt arrives at the enterprise then); a receipt returns the shortages it
    /// covered.
    pub fn apply_delta(
        &mut self,
        method: InventoryMethod,
        batch: Option<&str>,
        at: Option<Moment>,
        qty: Qty,
        amount: Amount,
    ) -> Vec<Cover> {
        if qty.is_positive() {
            return self.receive(
                method,
                Portion::new(batch.map(str::to_string), qty, amount).since(at),
            );
        }
        if qty.is_negative() {
            self.remove(method, batch, -qty, -amount);
        } else {
            self.adjust_amount(method, batch, amount);
        }
        Vec::new()
    }
}

fn amount_is_zero(a: &Amount) -> bool {
    a.is_zero()
}

/// Adds a consumed portion, merging it with the adjacent one if the batch and the arrival are the
/// same.
fn push_portion(out: &mut Vec<Portion>, p: Portion) {
    if let Some(last) = out.last_mut()
        && last.batch == p.batch
        && last.since == p.since
    {
        last.qty += p.qty;
        last.amount += p.amount;
        last.writedown += p.writedown;
        add_tags(&mut last.tags, p.tags);
        return;
    }
    out.push(p);
}

/// The positions of the provisional units of the issue `by` that took `qty` beyond the stock
/// (none for a movement of another source).
fn own_positions(by: Option<IssueRef>, qty: Qty) -> Positions {
    match by {
        Some(_) => Positions::span(qty),
        None => Positions::default(),
    }
}

/// The provisional units of the issue `by` among the units it issued ([`super::chain`]).
fn own_tags(by: Option<IssueRef>, qty: Qty) -> Vec<Tag> {
    match by {
        Some(source) if qty.is_positive() => vec![Tag {
            source,
            positions: Positions::span(qty),
            whole: false,
            until: None,
        }],
        Some(_) | None => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    const FIFO: InventoryMethod = InventoryMethod::Fifo;
    const AVG: InventoryMethod = InventoryMethod::Average;

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }
    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
    fn b(s: &str) -> Option<String> {
        Some(s.to_string())
    }
    fn portion(batch: Option<&str>, qty: &str, amount: &str) -> Portion {
        Portion::new(batch.map(str::to_string), q(qty), a(amount))
    }

    #[test]
    fn fifo_consumes_oldest_layers_first() {
        let mut s = CostState::default();
        // 10 × 10.00 = 100.00, then 5 × 12.00 = 60.00
        s.receive(FIFO, Portion::new(b("r1"), q("10"), a("100")));
        s.receive(FIFO, Portion::new(b("r2"), q("5"), a("60")));
        // Issue 12: 10 from r1 (100.00) + 2 from r2 (60 × 2/5 = 24.00) = 124.00.
        let out = s.issue(FIFO, q("12"), None);
        assert_eq!(
            out,
            vec![
                portion(Some("r1"), "10", "100"),
                portion(Some("r2"), "2", "24")
            ]
        );
        // remaining: 3 units of r2 for 60 − 24 = 36.00
        assert_eq!(s.qty(), q("3"));
        assert_eq!(s.amount(), a("36"));
        assert_eq!(s.layers.len(), 1);
        // Issuing the rest takes exactly the remaining amount.
        let out = s.issue(FIFO, q("3"), None);
        assert_eq!(out, vec![portion(Some("r2"), "3", "36")]);
        assert_eq!(s.qty(), Qty::ZERO);
        assert_eq!(s.amount(), Amount::ZERO);
    }

    #[test]
    fn fifo_partial_layer_rounding_never_leaves_residue() {
        let mut s = CostState::default();
        // 3 units for 10.00: unit cost 3.3333…
        s.receive(FIFO, Portion::new(b("r1"), q("3"), a("10")));
        // 1 unit: 10 × 1/3 = 3.333… → 3.33
        assert_eq!(s.issue(FIFO, q("1"), None)[0].amount, a("3.33"));
        // 1 unit of the remaining 2 for 6.67: 6.67 / 2 = 3.335 → 3.34 (away from zero)
        assert_eq!(s.issue(FIFO, q("1"), None)[0].amount, a("3.34"));
        // The last unit takes the rest: 10.00 − 3.33 − 3.34 = 3.33.
        assert_eq!(s.issue(FIFO, q("1"), None)[0].amount, a("3.33"));
        assert_eq!(s.amount(), Amount::ZERO);
        assert!(s.layers.is_empty());
    }

    #[test]
    fn average_moving_weighted_cost() {
        let mut s = CostState::default();
        // 10 × 10.00 = 100.00; 10 × 13.00 = 130.00 → 20 units, 230.00, average 11.50
        s.receive(AVG, Portion::new(b("r1"), q("10"), a("100")));
        s.receive(AVG, Portion::new(b("r2"), q("10"), a("130")));
        assert_eq!(s.layers.len(), 1, "average keeps one aggregate");
        // Issue 4: 230 × 4/20 = 46.00.
        assert_eq!(s.issue(AVG, q("4"), None), vec![portion(None, "4", "46")]);
        // 16 units, 184.00; receipt 4 × 14.00 = 56 → 20 units, 240.00, average 12.00
        s.receive(AVG, Portion::new(None, q("4"), a("56")));
        // Issue 5: 240 × 5/20 = 60.00.
        assert_eq!(s.issue(AVG, q("5"), None)[0].amount, a("60"));
        // The remaining 15 units take exactly the rest: 240 − 60 = 180.00.
        assert_eq!(s.issue(AVG, q("15"), None)[0].amount, a("180"));
        assert_eq!((s.qty(), s.amount()), (Qty::ZERO, Amount::ZERO));
    }

    #[test]
    fn average_rounding_of_fractional_quantities() {
        let mut s = CostState::default();
        // 3 kg for 10.00
        s.receive(AVG, Portion::new(None, q("3"), a("10")));
        // 0.5 kg: 10 × 0.5 / 3 = 1.6666… → 1.67
        assert_eq!(s.issue(AVG, q("0.5"), None)[0].amount, a("1.67"));
        // 2.5 kg for 8.33 remain
        assert_eq!(s.amount(), a("8.33"));
        // 1.25 kg: 8.33 × 1.25 / 2.5 = 4.165 → 4.17
        assert_eq!(s.issue(AVG, q("1.25"), None)[0].amount, a("4.17"));
    }

    fn by(line: i64) -> Option<IssueRef> {
        Some(IssueRef {
            recorder: Id::from_u128(1),
            line,
            moment: at(1, line).unwrap(),
        })
    }

    /// The provisional units an issue `by(line)` took beyond the stock, as a portion it issued.
    fn short_portion(line: i64, qty: &str, amount: &str) -> Portion {
        let mut p = portion(None, qty, amount);
        p.tags = own_tags(by(line), q(qty));
        p
    }

    fn cover(line: i64, qty: &str, provisional: &str, actual: &str) -> Cover {
        Cover {
            issue: by(line).unwrap(),
            source: by(line).unwrap(),
            of: by(line).unwrap(),
            positions: Positions::span(q(qty)),
            keep: Positions::default(),
            whole: false,
            qty: q(qty),
            delta: a(actual) - a(provisional),
            prices: Some((a(provisional), a(actual))),
            provisional: Some(a(provisional)),
            path: Vec::new(),
            depth: 0,
            standing: Vec::new(),
        }
    }

    #[test]
    fn fifo_shortage_at_reference_cost_is_covered_at_the_cost_of_the_next_receipt() {
        let mut s = CostState::default();
        // 2 × 5.00 = 10.00
        s.receive(FIFO, Portion::new(b("r1"), q("2"), a("10")));
        // Issue 5: 2 from r1 (10.00) + shortage 3 at the reference 10/2 = 5.00 → 15.00.
        let out = s.issue(FIFO, q("5"), by(1));
        assert_eq!(
            out,
            vec![portion(Some("r1"), "2", "10"), short_portion(1, "3", "15")]
        );
        assert_eq!((s.qty(), s.amount()), (q("-3"), a("-15")));
        // The receipt 4 × 6.00 = 24 covers the 3 short units at 6.00, so the issue costs 3 × (6.00
        // − 5.00) = 3.00 more. The layer is 1 unit for 6.00, and no difference stays.
        assert_eq!(
            s.receive(FIFO, Portion::new(b("r2"), q("4"), a("24"))),
            vec![cover(1, "3", "15", "18")]
        );
        assert_eq!(
            s.layers,
            VecDeque::from(vec![Layer::new(b("r2"), q("1"), a("6"))])
        );
        assert!(s.short.is_empty());
        assert_eq!(s.residue, Amount::ZERO);
    }

    #[test]
    fn shortage_without_any_receipt_is_free_and_an_exact_cover_leaves_no_residue() {
        let mut s = CostState::default();
        assert_eq!(
            s.issue(FIFO, q("2"), by(1)),
            vec![short_portion(1, "2", "0")]
        );
        // Receipt 2 × 7.00 covers the shortage exactly: the issue costs 14.00 more.
        assert_eq!(
            s.receive(FIFO, Portion::new(b("r1"), q("2"), a("14"))),
            vec![cover(1, "2", "0", "14")]
        );
        assert!(s.layers.is_empty());
        assert_eq!((s.qty(), s.amount()), (Qty::ZERO, Amount::ZERO));
        s.receive(FIFO, Portion::new(b("r2"), q("1"), a("3")));
        assert_eq!(s.layers[0].amount, a("3"));
        assert_eq!(s.reference.unwrap().cost_of(q("2")), a("6"));
    }

    #[test]
    fn average_shortage_uses_current_average_then_last_reference() {
        let mut s = CostState::default();
        // 4 × 2.50 = 10.00
        s.receive(AVG, Portion::new(None, q("4"), a("10")));
        // Issue 6: all 10.00 + 2 short × 2.50 = 15.00.
        assert_eq!(s.issue(AVG, q("6"), by(1))[0].amount, a("15"));
        assert_eq!((s.qty(), s.amount()), (q("-2"), a("-5")));
        // Further issue of 1 with no stock: at the last positive average 2.50.
        assert_eq!(s.issue(AVG, q("1"), by(2))[0].amount, a("2.5"));
        // Receipt 5 × 3.00 = 15 covers the shortages in their order at 3.00: 2 × 0.50 = 1.00 and 1
        // × 0.50 = 0.50; 2 units for 6.00 are left.
        assert_eq!(
            s.receive(AVG, Portion::new(None, q("5"), a("15"))),
            vec![cover(1, "2", "5", "6"), cover(2, "1", "2.5", "3")]
        );
        assert_eq!((s.qty(), s.amount()), (q("2"), a("6")));
    }

    #[test]
    fn the_worked_example_by_both_methods_and_both_directions() {
        // 50 kg × 30.00; 80 kg sold (30 short at 30.00 = 900.00)
        for method in [FIFO, AVG] {
            for (price, delta, left) in [("3200", "60", "2240"), ("2800", "-60", "1960")] {
                let mut s = CostState::default();
                s.receive(method, Portion::new(b("r0"), q("50"), a("1500")));
                let issued: Amount = s
                    .issue(method, q("80"), by(1))
                    .iter()
                    .map(|p| p.amount)
                    .sum();
                assert_eq!(issued, a("2400"));
                let covers = s.receive(method, Portion::new(b("r1"), q("100"), a(price)));
                // 30 × (32.00 − 30.00) = 60.00; 30 × (28.00 − 30.00) = −60.00
                assert_eq!(covers.len(), 1);
                assert_eq!(covers[0].delta, a(delta), "{method:?} {price}");
                // 70 × 32.00 = 2 240.00; 70 × 28.00 = 1 960.00
                assert_eq!(
                    (s.qty(), s.amount()),
                    (q("70"), a(left)),
                    "{method:?} {price}"
                );
            }
        }
    }

    #[test]
    fn partial_covers_follow_the_order_of_the_shortages() {
        // Situation 1 of a cover: 50 × 30.00; sale A 70 (20 short), sale B 10 (short).
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r0"), q("50"), a("1500")));
        s.issue(FIFO, q("70"), by(1));
        s.issue(FIFO, q("10"), by(2));
        assert_eq!((s.qty(), s.amount()), (q("-30"), a("-900")));
        // 20 × 32.00 covers sale A: 640.00 − 600.00 = 40.00
        assert_eq!(
            s.receive(FIFO, Portion::new(b("r1"), q("20"), a("640"))),
            vec![cover(1, "20", "600", "640")]
        );
        assert_eq!((s.qty(), s.amount()), (q("-10"), a("-300")));
        // 50 × 33.00 covers sale B: 330.00 − 300.00 = 30.00; 40 × 33.00 = 1 320.00 left
        assert_eq!(
            s.receive(FIFO, Portion::new(b("r2"), q("50"), a("1650"))),
            vec![cover(2, "10", "300", "330")]
        );
        assert_eq!((s.qty(), s.amount()), (q("40"), a("1320")));
        // A receipt smaller than one shortage covers a part of it.
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r0"), q("1"), a("10")));
        s.issue(FIFO, q("4"), by(1));
        assert_eq!(
            s.receive(FIFO, Portion::new(b("r1"), q("1"), a("12"))),
            vec![cover(1, "1", "10", "12")]
        );
        assert_eq!(s.short[0].qty, q("2"));
    }

    #[test]
    fn a_shortage_of_a_direct_movement_keeps_the_difference_in_the_stock() {
        // There is no request to correct, so the receipt that covers the shortage leaves the
        // difference in its layer.
        let mut s = CostState::default();
        s.apply_delta(FIFO, None, None, q("-2"), a("-20"));
        assert_eq!((s.qty(), s.amount()), (q("-2"), a("-20")));
        assert!(
            s.apply_delta(FIFO, Some("r1"), None, q("5"), a("60"))
                .is_empty()
        );
        // 5 × 12.00 − 2 × 12.00 = 36.00 + (24.00 − 20.00) = 40.00 for 3 units
        assert_eq!((s.qty(), s.amount()), (q("3"), a("40")));
    }

    #[test]
    fn method_switches_keep_totals() {
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r1"), q("1"), a("10")));
        s.receive(FIFO, Portion::new(b("r2"), q("1"), a("20")));
        // Switch to average: one layer 2 units 30.00; issue 1 → 15.00.
        assert_eq!(s.issue(AVG, q("1"), None)[0].amount, a("15"));
        // Back to FIFO: one layer without batch (1 unit, 15.00), then a new layer.
        s.receive(FIFO, Portion::new(b("r3"), q("1"), a("40")));
        let out = s.issue(FIFO, q("2"), None);
        assert_eq!(
            out,
            vec![portion(None, "1", "15"), portion(Some("r3"), "1", "40")]
        );
    }

    #[test]
    fn adjacent_portions_of_the_same_batch_merge() {
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("x"), q("1"), a("1")));
        s.receive(FIFO, Portion::new(b("x"), q("1"), a("2")));
        s.receive(FIFO, Portion::new(b("y"), q("1"), a("4")));
        s.receive(FIFO, Portion::new(b("x"), q("1"), a("8")));
        let out = s.issue(FIFO, q("4"), None);
        assert_eq!(
            out,
            vec![
                portion(Some("x"), "2", "3"),
                portion(Some("y"), "1", "4"),
                portion(Some("x"), "1", "8")
            ]
        );
    }

    #[test]
    fn direct_movements_follow_the_register_exactly() {
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r1"), q("10"), a("100")));
        s.receive(FIFO, Portion::new(b("r2"), q("10"), a("200")));
        // Direct expense of 5 units of batch r2 for 90.00 (layer cost would be 100.00).
        s.apply_delta(FIFO, Some("r2"), None, q("-5"), a("-90"));
        assert_eq!(s.qty(), q("15"));
        // 300 − 90 = 210.00
        assert_eq!(s.amount(), a("210"));
        // Amount-only adjustment of batch r1: +6.00.
        s.apply_delta(FIFO, Some("r1"), None, Qty::ZERO, a("6"));
        assert_eq!(s.layers[0].amount, a("106"));
        assert_eq!(s.amount(), a("216"));
        // Direct expense beyond the stock: 20 units for 250.00 → a shortage of 5, amount −34.00.
        s.apply_delta(FIFO, None, None, q("-20"), a("-250"));
        assert_eq!((s.qty(), s.amount()), (q("-5"), a("-34")));
        assert!(s.layers.is_empty());
        // average: totals change by the movement
        let mut avg = CostState::default();
        avg.apply_delta(AVG, None, None, q("4"), a("40"));
        avg.apply_delta(AVG, None, None, q("-1"), a("-12"));
        assert_eq!((avg.qty(), avg.amount()), (q("3"), a("28")));
        avg.apply_delta(AVG, None, None, Qty::ZERO, a("2"));
        assert_eq!(avg.amount(), a("30"));
        // 30 × 1 / 3 = 10.00
        assert_eq!(avg.issue(AVG, q("1"), None)[0].amount, a("10"));
    }

    #[test]
    fn batch_issue_takes_the_returned_batch_first() {
        let mut s = CostState::default();
        // 532 kg × 150.00 = 79 800.00, then the receipt r2: 10 kg × 160.00
        s.receive(FIFO, Portion::new(b("r1"), q("532"), a("79800")));
        s.receive(FIFO, Portion::new(b("r2"), q("10"), a("1600")));
        // Returning 10 kg of r2 takes r2, not the oldest layer.
        assert_eq!(
            s.issue_batch(FIFO, q("10"), "r2", None),
            vec![portion(Some("r2"), "10", "1600")]
        );
        assert_eq!((s.qty(), s.amount()), (q("532"), a("79800")));
        // A batch partly gone: 4 of r3 are left; the other 2 go by FIFO from r1 at 150.00.
        s.receive(FIFO, Portion::new(b("r3"), q("6"), a("1020")));
        s.issue_batch(FIFO, q("2"), "r3", None);
        assert_eq!(
            s.issue_batch(FIFO, q("6"), "r3", None),
            vec![
                portion(Some("r3"), "4", "680"),
                portion(Some("r1"), "2", "300")
            ]
        );
        // An unknown batch falls back to FIFO entirely.
        assert_eq!(
            s.issue_batch(FIFO, q("1"), "zz", None),
            vec![portion(Some("r1"), "1", "150")]
        );
        // The average method ignores the batch.
        let mut avg = CostState::default();
        avg.receive(AVG, Portion::new(b("r1"), q("532"), a("79800")));
        avg.receive(AVG, Portion::new(b("r2"), q("10"), a("1600")));
        // 81 400 × 10 / 542 = 1 501.845… → 1 501.85
        assert_eq!(
            avg.issue_batch(AVG, q("10"), "r2", None)[0].amount,
            a("1501.85")
        );
    }

    #[test]
    fn revaluation_to_net_realisable_value_and_restoration() {
        let mut s = CostState::default();
        // 100 kg of coffee at 200.00 = 20 000.00, NRV 150.00 → write-down 5 000.00
        s.receive(FIFO, Portion::new(b("r1"), q("100"), a("20000")));
        let r = s.revalue(FIFO, q("100"), "150".parse().unwrap(), None);
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].carrying, r[0].delta), (a("20000"), a("-5000")));
        assert_eq!((s.amount(), s.writedown()), (a("15000"), a("5000")));
        // NRV up to 180.00: restoration 100 × 30 = 3 000.00 within the 5 000.00 written down
        let r = s.revalue(FIFO, q("100"), "180".parse().unwrap(), None);
        assert_eq!(r[0].delta, a("3000"));
        assert_eq!((s.amount(), s.writedown()), (a("18000"), a("2000")));
        // NRV 250.00: restored only up to the cost 20 000.00 (the remaining 2 000.00)
        let r = s.revalue(FIFO, q("100"), "250".parse().unwrap(), None);
        assert_eq!(r[0].delta, a("2000"));
        assert_eq!((s.amount(), s.writedown()), (a("20000"), Amount::ZERO));
        // NRV above cost with no earlier write-down changes nothing.
        assert!(
            s.revalue(FIFO, q("100"), "300".parse().unwrap(), None)
                .is_empty()
        );
    }

    #[test]
    fn issues_take_the_writedown_share_along() {
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r1"), q("100"), a("20000")));
        s.revalue(FIFO, q("100"), "150".parse().unwrap(), None);
        // Selling 40 kg: 15 000 × 40 / 100 = 6 000.00; the write-down left is 3 000.00.
        assert_eq!(s.issue(FIFO, q("40"), None)[0].amount, a("6000"));
        assert_eq!((s.amount(), s.writedown()), (a("9000"), a("3000")));
        // Restoration of the 60 kg left to 190.00: 60 × 40 = 2 400.00 ≤ 3 000.00.
        assert_eq!(
            s.revalue(FIFO, q("60"), "190".parse().unwrap(), None)[0].delta,
            a("2400")
        );
        // average: the aggregate keeps the write-down
        let mut avg = CostState::default();
        avg.receive(AVG, Portion::new(None, q("10"), a("1000")));
        avg.revalue(AVG, q("10"), "80".parse().unwrap(), None);
        assert_eq!((avg.amount(), avg.writedown()), (a("800"), a("200")));
        avg.receive(AVG, Portion::new(None, q("10"), a("1000")));
        assert_eq!(avg.writedown(), a("200"));
        // Half the stock leaves with half the write-down.
        avg.issue(AVG, q("10"), None);
        assert_eq!(avg.writedown(), a("100"));
    }

    #[test]
    fn partial_revaluation_follows_fifo_or_the_batch() {
        let mut s = CostState::default();
        s.receive(FIFO, Portion::new(b("r1"), q("10"), a("1000")));
        s.receive(FIFO, Portion::new(b("r2"), q("10"), a("1200")));
        // 15 units at NRV 90: r1 10 × 100 → 900 (−100), r2 5 of 120 each → 450 (−150)
        let r = s.revalue(FIFO, q("15"), "90".parse().unwrap(), None);
        assert_eq!(
            r.iter().map(|x| x.delta).collect::<Vec<_>>(),
            vec![a("-100"), a("-150")]
        );
        assert_eq!(s.amount(), a("1950"));
        // Only the batch r2 is revalued: its layer carries 1 050.00 for 10 units (1 200 − 150), and
        // NRV 100 → 1 000.00 gives a further write-down of 50.00.
        let r = s.revalue(FIFO, q("10"), "100".parse().unwrap(), Some("r2"));
        assert_eq!(r.len(), 1);
        assert_eq!(r[0].delta, a("-50"));
    }

    fn at(day: u32, seq: i64) -> Option<Moment> {
        Some(Moment::new(
            chrono::NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            seq,
        ))
    }

    #[test]
    fn transferred_layer_keeps_its_arrival_at_the_enterprise() {
        // НП(С)БО 9 п. 20: the receiving warehouse has 10 × 100.00 that arrived on 05.01; the
        // 5 × 60.00 transferred in arrived at the enterprise on 03.01 and go out first
        let mut s = CostState::default();
        s.receive(
            FIFO,
            Portion::new(b("r2"), q("10"), a("1000")).since(at(5, 2)),
        );
        s.receive(
            FIFO,
            Portion::new(b("r1"), q("5"), a("300")).since(at(3, 1)),
        );
        assert_eq!(
            s.issue(FIFO, q("5"), None),
            vec![portion(Some("r1"), "5", "300").since(at(3, 1))]
        );
        // Equal arrival: after the layer already there (stable).
        s.receive(FIFO, Portion::new(b("r2"), q("1"), a("90")).since(at(5, 2)));
        assert_eq!(
            s.layers.iter().map(|l| l.amount).collect::<Vec<_>>(),
            vec![a("1000"), a("90")]
        );
        // A layer without an arrival (the average aggregate after a change of the method) counts as
        // the oldest.
        s.layers.push_back(Layer::new(b("old"), q("1"), a("1")));
        s.receive(FIFO, Portion::new(b("r3"), q("1"), a("2")).since(at(6, 3)));
        assert_eq!(s.layers.back().unwrap().batch, b("r3"));
    }

    #[test]
    fn issued_portions_carry_the_writedown_and_receipts_keep_it() {
        // П(С)БО 9 п. 28: 10 × 100.00 is written down to 80.00 (200.00). The whole stock leaves by
        // a transfer with its write-down, and the receiving key restores within it.
        let mut s = CostState::default();
        s.receive(
            FIFO,
            Portion::new(b("r1"), q("10"), a("1000")).since(at(1, 1)),
        );
        s.revalue(FIFO, q("10"), "80".parse().unwrap(), None);
        let out = s.issue(FIFO, q("10"), None);
        assert_eq!((out[0].amount, out[0].writedown), (a("800"), a("200")));
        assert_eq!(s.writedown(), Amount::ZERO);
        let mut to = CostState::default();
        to.receive(FIFO, out[0].clone());
        // NRV 100.00: 1 000.00 − 800.00 = 200.00 ≤ 200.00 carried
        assert_eq!(
            to.revalue(FIFO, q("10"), "100".parse().unwrap(), None)[0].delta,
            a("200")
        );
        // Part of a layer: 4 of 10 take 4/10 of the write-down; average likewise.
        let mut s = CostState::default();
        s.receive(
            FIFO,
            Portion::new(b("r1"), q("10"), a("1000")).since(at(1, 1)),
        );
        s.revalue(FIFO, q("10"), "80".parse().unwrap(), None);
        assert_eq!(s.issue(FIFO, q("4"), None)[0].writedown, a("80"));
        let mut avg = CostState::default();
        avg.receive(AVG, Portion::new(None, q("10"), a("1000")));
        avg.revalue(AVG, q("10"), "80".parse().unwrap(), None);
        assert_eq!(avg.issue(AVG, q("4"), None)[0].writedown, a("80"));
        let mut avg_to = CostState::default();
        let mut p = Portion::new(None, q("4"), a("320"));
        p.writedown = a("80");
        avg_to.receive(AVG, p);
        assert_eq!(avg_to.writedown(), a("80"));
    }

    #[test]
    fn serializes_compactly_and_round_trips() {
        let mut s = CostState::default();
        assert!(s.is_empty());
        assert_eq!(serde_json::to_string(&s).unwrap(), "{}");
        s.receive(FIFO, Portion::new(b("r1"), q("1.5"), a("10")));
        let json = serde_json::to_value(&s).unwrap();
        assert_eq!(
            json,
            serde_json::json!({"layers": [{"batch": "r1", "qty": "1.500", "amount": "10.00"}],
                               "reference": {"qty": "1.500", "amount": "10.00"}})
        );
        let back: CostState = serde_json::from_value(json).unwrap();
        assert_eq!(back, s);
    }
}
