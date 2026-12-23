//! Where the provisional cost of an issue went (situation 3 of a cover: «якщо одиниці ще там,
//! інакше далі за їхнім вибуттям»).
//!
//! An issue that takes more than its key has writes the missing units off at a provisional cost
//! ([`super::Short`]); a later receipt corrects that cost on its own date. When the issue is a
//! transfer, the missing units arrived at another key at the provisional cost, and that key may
//! have issued them since. The correction must reach them where they are at its date: the units
//! still on hand, or the cost of the issue of the receiving key that took them (a sale: Дт 902; a
//! write-off: its account; a further transfer passes it on).
//!
//! **Positions.** The provisional units of an issue are numbered `[0, n)` ([`Positions`]). A
//! receipt covers them in order, so a correction concerns a definite set of positions. A layer that
//! carries provisional units knows their source and positions ([`Tag`]), and an issue of the key
//! that takes some of them is recorded with the positions it took ([`Taken`], [`Chain`]). A
//! correction of positions `Q` is split by the number of positions of `Q` each holder has
//! ([`CostState::correct`]), and the positions are corrected once: they leave the tags and the
//! records. A position is at one place at a time, so a correction is never counted twice: when
//! units come back to a key that issued them, they leave the record of the issue that took them
//! ([`CostState::arrive`]), and units that come back to the issue's own key and cover its own
//! shortage cancel their positions (`CostState::cover`).
//!
//! **A transfer whose shortage provisional units covered** (both keys in the minus). The units of
//! `source` that cover the shortage of a transfer `M` stand for the provisional units `M` has
//! already passed on: `M` holds them with the positions of its own units they stand for
//! ([`Taken::alias`]). A correction of them reaches `M` and moves on, on the date of the
//! correction, as a correction of those positions of `M` to the key `M` sent them to, the same way
//! `M` passes on a correction of its own shortage; the units `M` passed on are never rewritten at
//! the moment of `M`. The cover itself corrects those positions of `M` by the provisional cost of
//! the covering units. That correction is not final, so it leaves the positions with their holders
//! ([`CoverUnits::keep`]); the final one, which comes with the receipt of `source`, takes them.
//! Every correction goes forward: the units of `source` arrived after `M` took its units beyond the
//! stock, so `M` never holds a correction of units it passed on to where they came from.
//!
//! **Products.** A receipt valued by its issue (the products of processing, `receiveAs`) receives
//! the cost of the material, not the units: every product unit carries a share of it. The issue
//! itself becomes the source of the product lot, every unit of the product a position, and a
//! correction of its cost is spread over all of them without using them up (`whole`).
//!
//! **End of a chain.** Once the shortage of the source is covered in full, no more corrections
//! come. The pass that writes the rows of the source knows that moment (`until`), and the tags and
//! records of the source are dropped after it ([`CostState::prune`]).

use kernel::{Amount, Moment, Qty};
use serde::{Deserialize, Serialize};

use super::state::{CostState, Cover, IssueRef};
use engine::InventoryMethod;

/// A set of positions of provisional units: disjoint half-open ranges `[lo, hi)` in units,
/// in ascending order.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Positions(Vec<(Qty, Qty)>);

impl Positions {
    /// `[0, qty)`; empty for a non-positive quantity.
    pub fn span(qty: Qty) -> Self {
        if qty.is_positive() {
            Positions(vec![(Qty::ZERO, qty)])
        } else {
            Positions::default()
        }
    }

    /// The number of units.
    pub fn len(&self) -> Qty {
        self.0.iter().map(|(lo, hi)| *hi - *lo).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// Removes the first `k` units and returns them.
    pub fn take_first(&mut self, k: Qty) -> Positions {
        let mut out = Vec::new();
        let mut rest = k;
        while rest.is_positive() {
            let Some(&(lo, hi)) = self.0.first() else {
                break;
            };
            if hi - lo <= rest {
                out.push((lo, hi));
                rest -= hi - lo;
                self.0.drain(..1);
            } else {
                out.push((lo, lo + rest));
                self.0[0].0 = lo + rest;
                rest = Qty::ZERO;
            }
        }
        Positions(out)
    }

    /// The positions present in both sets.
    pub fn intersect(&self, other: &Positions) -> Positions {
        let mut out = Vec::new();
        for &(a, b) in &self.0 {
            for &(c, d) in &other.0 {
                let (lo, hi) = (a.max(c), b.min(d));
                if lo < hi {
                    out.push((lo, hi));
                }
            }
        }
        let mut p = Positions(out);
        p.normalize();
        p
    }

    /// Removes the positions of `other`.
    pub fn remove(&mut self, other: &Positions) {
        let mut out = Vec::new();
        for &(a, b) in &self.0 {
            let mut parts = vec![(a, b)];
            for &(c, d) in &other.0 {
                parts = parts
                    .into_iter()
                    .flat_map(|(lo, hi)| {
                        let mut v = Vec::new();
                        if c >= hi || d <= lo {
                            v.push((lo, hi));
                        } else {
                            if lo < c {
                                v.push((lo, c));
                            }
                            if d < hi {
                                v.push((d, hi));
                            }
                        }
                        v
                    })
                    .collect();
            }
            out.extend(parts);
        }
        self.0 = out;
        self.normalize();
    }

    /// Adds the positions of `other`.
    pub fn add(&mut self, other: Positions) {
        self.0.extend(other.0);
        self.normalize();
    }

    /// The positions of `onto` at the ranks the positions `sub` have in `self` (both ascending:
    /// the `k`-th unit of `self` stands for the `k`-th unit of `onto`); positions of `sub` outside
    /// `self` or beyond the length of `onto` map to nothing.
    pub fn map_onto(&self, onto: &Positions, sub: &Positions) -> Positions {
        let mut out = Vec::new();
        let mut rank = Qty::ZERO;
        for &(lo, hi) in &self.0 {
            for &(c, d) in &sub.0 {
                let (a, b) = (lo.max(c), hi.min(d));
                if a < b {
                    out.extend(onto.slice(rank + (a - lo), rank + (b - lo)).0);
                }
            }
            rank += hi - lo;
        }
        let mut p = Positions(out);
        p.normalize();
        p
    }

    /// The units of ranks `[from, to)` (the first unit has rank 0).
    fn slice(&self, from: Qty, to: Qty) -> Positions {
        let mut out = Vec::new();
        let mut rank = Qty::ZERO;
        for &(lo, hi) in &self.0 {
            let len = hi - lo;
            let (a, b) = (from.max(rank), to.min(rank + len));
            if a < b {
                out.push((lo + (a - rank), lo + (b - rank)));
            }
            rank += len;
        }
        Positions(out)
    }

    fn normalize(&mut self) {
        self.0.retain(|(lo, hi)| lo < hi);
        self.0.sort();
        let mut out: Vec<(Qty, Qty)> = Vec::with_capacity(self.0.len());
        for (lo, hi) in self.0.drain(..) {
            match out.last_mut() {
                Some(last) if lo <= last.1 => last.1 = last.1.max(hi),
                _ => out.push((lo, hi)),
            }
        }
        self.0 = out;
    }
}

/// Provisional units of the issue `source` that a layer carries (or a portion moves): their cost is
/// still provisional, and a correction of `source` reaches them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub source: IssueRef,
    pub positions: Positions,
    /// The product of a receipt valued by its issue: a correction of `source` is spread over all
    /// its positions and uses none of them.
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
    /// The moment the shortage of `source` was covered in full (no correction comes after it);
    /// `None` while still open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Moment>,
}

/// An issue of the key that took provisional positions of a source. `by: None` means a movement of
/// another source (the run rejects it, `CostingRun::pass`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Taken {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub by: Option<IssueRef>,
    pub positions: Positions,
    /// If the units covered the shortage of `by`, an issue that moves the goods, these are the
    /// positions of the provisional units of `by` that they stand for, rank by rank (as many as
    /// `positions`). A correction of them moves on as a correction of these. Empty if `by` took the
    /// units themselves.
    #[serde(default, skip_serializing_if = "Positions::is_empty")]
    pub alias: Positions,
}

impl Taken {
    /// Removes the positions `p` (and the positions of `by` they stand for).
    fn remove(&mut self, p: &Positions) {
        if !self.alias.is_empty() {
            let gone = self.positions.map_onto(&self.alias, p);
            self.alias.remove(&gone);
        }
        self.positions.remove(p);
    }
}

/// The issues of a key that took provisional positions of `source`, in the order they took them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chain {
    pub source: IssueRef,
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<Moment>,
    pub takers: Vec<Taken>,
}

/// The value of the attribute `coverUnits` of a correction on the receiving key
/// (`engine::stock::COVER_UNITS`): which provisional units of which issue it is about.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CoverUnits {
    pub source: IssueRef,
    pub positions: Positions,
    #[serde(default, skip_serializing_if = "is_false")]
    pub whole: bool,
    /// The positions whose correction is not final yet (provisional units of another issue
    /// covered them, [`Taken::alias`]): their holders keep them for the final one.
    #[serde(default, skip_serializing_if = "Positions::is_empty")]
    pub keep: Positions,
    /// The provisional cost of the units at these positions (what the issues that hold them wrote
    /// off): the liabilities of п. 198.5 ПКУ on them follow the tax credit the covering receipt
    /// brings (`engine::vat::conditional`). `None` for the product of an issue.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provisional: Option<Amount>,
    /// The issues that passed the correction on as their own provisional positions
    /// ([`Taken::alias`]), with the positions each passed. An issue passes the same positions of
    /// its own on only once: otherwise provisional units that covered one another's shortages in a
    /// ring (A → Б covers Б → В, В → А covers А → Б with the units of Б → В) would pass them around
    /// forever. Other positions of the issue move on as usual.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub path: Vec<Passed>,
    /// How many keys the correction has passed since the receipt that made it (0 is the cover
    /// itself). Corrections of one moment on a key are applied in this order, so a correction that
    /// another one caused comes after it ([`super::Event::sort_key`]).
    #[serde(default, skip_serializing_if = "is_zero")]
    pub depth: u32,
}

/// The issue's own provisional positions that it passed a correction on as ([`CoverUnits::path`]).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Passed {
    pub issue: IssueRef,
    pub positions: Positions,
}

fn is_zero(d: &u32) -> bool {
    *d == 0
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// `of × part / whole` rounded to the precision of quantities; `of` itself for the whole.
pub fn qty_share(part: Qty, whole: Qty, of: Qty) -> Qty {
    if part >= whole || whole.is_zero() {
        return of;
    }
    Qty::new(of.decimal() * part.decimal() / whole.decimal())
}

/// Takes the share of `take` out of `whole` units from every tag (the first positions of each):
/// what leaves with the units.
pub fn take_tags(tags: &mut Vec<Tag>, take: Qty, whole: Qty) -> Vec<Tag> {
    let mut out = Vec::new();
    for t in tags.iter_mut() {
        let k = qty_share(take, whole, t.positions.len());
        let positions = t.positions.take_first(k);
        if !positions.is_empty() {
            out.push(Tag {
                source: t.source,
                positions,
                whole: t.whole,
                until: t.until,
            });
        }
    }
    tags.retain(|t| !t.positions.is_empty());
    out
}

/// Adds tags to a list, joining those of one source.
pub fn add_tags(into: &mut Vec<Tag>, tags: impl IntoIterator<Item = Tag>) {
    for t in tags {
        match into
            .iter_mut()
            .find(|x| x.source == t.source && x.whole == t.whole)
        {
            Some(x) => x.positions.add(t.positions),
            None => into.push(t),
        }
    }
}

/// The holder of positions a correction reaches.
enum Holder {
    Taker(usize, usize),
    Layer(usize, usize),
}

impl CostState {
    /// Records that `by` took the provisional positions `tags` (an issue, or a receipt covering a
    /// shortage of `by` with them). Positions of `by`'s own shortage are not recorded (they cancel,
    /// `CostState::cover`).
    pub(crate) fn record_taken(&mut self, by: Option<IssueRef>, tags: &[Tag]) {
        for t in tags {
            if by == Some(t.source) {
                continue;
            }
            let i = match self.chains.iter().position(|c| c.source == t.source) {
                Some(i) => i,
                None => {
                    self.chains.push(Chain {
                        source: t.source,
                        whole: t.whole,
                        until: t.until,
                        takers: Vec::new(),
                    });
                    self.chains.len() - 1
                }
            };
            let chain = &mut self.chains[i];
            match chain.takers.last_mut() {
                Some(last) if last.by == by && last.alias.is_empty() => {
                    last.positions.add(t.positions.clone())
                }
                _ => chain.takers.push(Taken {
                    by,
                    positions: t.positions.clone(),
                    alias: Positions::default(),
                }),
            }
        }
    }

    /// Records that the provisional units `tags` covered the shortage of `by`, an issue that moves
    /// the goods, and stand for its own provisional positions `covered` (the first of them for the
    /// first tag, and so on). They are units of other issues, or its own units whose positions were
    /// covered already (`CostState::cover`). `by` holds them, and a correction of them moves on as
    /// a correction of those positions ([`Taken::alias`]). Returns the positions of `by` that stand
    /// for other units: their correction by this cover is not final.
    pub(crate) fn record_standing(
        &mut self,
        by: IssueRef,
        tags: &[Tag],
        covered: &Positions,
    ) -> Positions {
        let mut rest = covered.clone();
        let mut standing = Positions::default();
        for t in tags {
            let alias = rest.take_first(t.positions.len());
            if alias.is_empty() {
                continue;
            }
            let mut positions = t.positions.clone();
            let positions = positions.take_first(alias.len());
            standing.add(alias.clone());
            let i = match self.chains.iter().position(|c| c.source == t.source) {
                Some(i) => i,
                None => {
                    self.chains.push(Chain {
                        source: t.source,
                        whole: t.whole,
                        until: t.until,
                        takers: Vec::new(),
                    });
                    self.chains.len() - 1
                }
            };
            self.chains[i].takers.push(Taken {
                by: Some(by),
                positions,
                alias,
            });
        }
        standing
    }

    /// Provisional positions arrive at the key: if an issue of the key took them before, they are
    /// back and no longer with that issue.
    pub(crate) fn arrive(&mut self, tags: &[Tag]) {
        for t in tags {
            if let Some(chain) = self.chains.iter_mut().find(|c| c.source == t.source) {
                for taker in &mut chain.takers {
                    taker.remove(&t.positions);
                }
                chain.takers.retain(|x| !x.positions.is_empty());
            }
        }
    }

    /// Drops the tags and records of sources whose shortage was covered in full before `at`.
    pub fn prune(&mut self, at: Moment) {
        let done = |until: Option<Moment>| until.is_some_and(|u| u < at);
        self.chains.retain(|c| !done(c.until));
        for l in &mut self.layers {
            l.tags.retain(|t| !done(t.until));
        }
    }

    /// Whether `by` holds provisional positions whose correction may still come.
    pub fn is_taker(&self, by: IssueRef) -> bool {
        self.chains
            .iter()
            .any(|c| c.takers.iter().any(|t| t.by == Some(by)))
    }

    /// The earliest issue that holds provisional positions.
    pub fn earliest_taker(&self) -> Option<Moment> {
        self.chains
            .iter()
            .flat_map(|c| c.takers.iter().filter_map(|t| t.by.map(|b| b.moment)))
            .min()
    }

    /// Units moved without a costing request that the calculator cannot answer for: taken beyond
    /// the stock or with provisional positions (`CostingRun::pass` refuses such a movement).
    pub fn unanswered(&self) -> Qty {
        let short: Qty = self
            .short
            .iter()
            .filter(|s| s.issue.is_none())
            .map(|s| s.qty)
            .sum();
        let taken: Qty = self
            .chains
            .iter()
            .flat_map(|c| c.takers.iter().filter(|t| t.by.is_none()))
            .map(|t| t.positions.len())
            .sum();
        short + taken
    }

    /// Corrects the cost of the provisional positions `q` of `source` by `amount` (the rows of the
    /// source, or of an issue that passed them on, on the key that received them). The amount is
    /// split among the current holders by the number of positions each has: the issues of the key
    /// that took them get a [`Cover`] (the calculator corrects their cost on the same date; a
    /// transfer whose shortage they covered passes it on as a correction of its own positions,
    /// [`Taken::alias`]), and the units on hand take their share. The positions are corrected once,
    /// except those of `keep` (a correction that is not final yet) and of a `whole` (the product of
    /// an issue), which stay with their holders. If nothing of `q` is here (a defect of the data),
    /// the stock takes the amount.
    pub fn correct(
        &mut self,
        method: InventoryMethod,
        units: &CoverUnits,
        amount: Amount,
    ) -> Vec<Cover> {
        let CoverUnits {
            source,
            positions: q,
            keep,
            whole,
            provisional,
            path,
            depth,
        } = units;
        let (source, whole, provisional, depth) = (*source, *whole, *provisional, *depth);
        let mut holders: Vec<(Holder, Positions)> = Vec::new();
        if let Some(ci) = self.chains.iter().position(|c| c.source == source) {
            for (ti, t) in self.chains[ci].takers.iter().enumerate() {
                let p = t.positions.intersect(q);
                if !p.is_empty() {
                    holders.push((Holder::Taker(ci, ti), p));
                }
            }
        }
        for (li, l) in self.layers.iter().enumerate() {
            for (gi, g) in l.tags.iter().enumerate() {
                if g.source == source {
                    let p = g.positions.intersect(q);
                    if !p.is_empty() {
                        holders.push((Holder::Layer(li, gi), p));
                    }
                }
            }
        }
        // Splits over all the positions of `q`: those that nobody here holds any more (a defect of
        // the data) leave their share with the stock of the key.
        let mut left_qty: Qty = q.len();
        if left_qty.is_zero() || holders.is_empty() {
            let out = self.stay(method, amount, path, depth).into_iter().collect();
            self.remember_average(method);
            return out;
        }
        let mut left = amount;
        let mut left_provisional = provisional;
        let mut out = Vec::new();
        let mut on_hand = Amount::ZERO;
        for (h, p) in &holders {
            let n = p.len();
            let part = n.share_of(left_qty, left);
            let part_provisional = left_provisional.map(|l| n.share_of(left_qty, l));
            left -= part;
            if let (Some(l), Some(x)) = (left_provisional.as_mut(), part_provisional) {
                *l -= x;
            }
            left_qty -= n;
            match *h {
                Holder::Taker(ci, ti) => {
                    let t = &self.chains[ci].takers[ti];
                    match t.by {
                        Some(by) if !part.is_zero() => {
                            // What the issue passes on: the same positions of `source` or, if the
                            // units stood for its own provisional ones, those of its own, except
                            // those it has passed on already (a ring); their share stays here.
                            let mut passed = path.clone();
                            let (of, positions, kept, delta, carried, qty) = if t.alias.is_empty() {
                                let kept = if whole {
                                    Positions::default()
                                } else {
                                    p.intersect(keep)
                                };
                                (source, p.clone(), kept, part, part_provisional, n)
                            } else {
                                let mapped = t.positions.map_onto(&t.alias, p);
                                let mut before = Positions::default();
                                for x in path.iter().filter(|x| x.issue == by) {
                                    before.add(x.positions.clone());
                                }
                                let mut onward = mapped.clone();
                                onward.remove(&before);
                                let (go, all) = (onward.len(), mapped.len());
                                let delta = go.share_of(all, part);
                                on_hand += part - delta;
                                let carried = part_provisional.map(|x| go.share_of(all, x));
                                let kept = if whole {
                                    onward.clone()
                                } else {
                                    t.positions
                                        .map_onto(&t.alias, &p.intersect(keep))
                                        .intersect(&onward)
                                };
                                passed.push(Passed {
                                    issue: by,
                                    positions: onward.clone(),
                                });
                                (by, onward, kept, delta, carried, go)
                            };
                            if !delta.is_zero() {
                                out.push(Cover {
                                    issue: by,
                                    source,
                                    of,
                                    positions,
                                    keep: kept,
                                    whole: whole && t.alias.is_empty(),
                                    qty,
                                    delta,
                                    prices: None,
                                    provisional: carried,
                                    path: passed,
                                    depth: depth + 1,
                                    standing: Vec::new(),
                                });
                            }
                        }
                        Some(_) => {}
                        // A movement of another source (the run rejects it): the stock takes it.
                        None => on_hand += part,
                    }
                }
                Holder::Layer(li, _) => self.layers[li].amount += part,
            }
        }
        if !whole {
            for (h, p) in &holders {
                let mut gone = p.clone();
                gone.remove(keep);
                match *h {
                    Holder::Taker(ci, ti) => self.chains[ci].takers[ti].remove(&gone),
                    Holder::Layer(li, gi) => self.layers[li].tags[gi].positions.remove(&gone),
                }
            }
            for c in &mut self.chains {
                c.takers.retain(|t| !t.positions.is_empty());
            }
            for l in &mut self.layers {
                l.tags.retain(|t| !t.positions.is_empty());
            }
        }
        on_hand += left;
        out.extend(self.stay(method, on_hand, path, depth));
        self.remember_average(method);
        out
    }

    /// The part of a correction that stays at the key (positions nobody here holds, the share of a
    /// ring, the rounding): the stock takes it while the key has goods. A key without goods has
    /// nothing to carry it (L3 `engine.stock_zero_qty_zero_amount`), so the issue that took its
    /// last units takes it ([`CostState::last_out`]): a transfer passes it on to the key it brought
    /// them to, and any other issue adds it to its cost (these are the units whose cost it is,
    /// НП(С)БО 9 п. 16). Each issue does so once along the way of the correction (`path`, with
    /// empty positions). Without such an issue the residue keeps it for the next layer.
    fn stay(
        &mut self,
        method: InventoryMethod,
        amount: Amount,
        path: &[Passed],
        depth: u32,
    ) -> Option<Cover> {
        if amount.is_zero() {
            return None;
        }
        let by = self.last_out.filter(|by| {
            self.without_goods()
                && !path
                    .iter()
                    .any(|x| x.issue == *by && x.positions.is_empty())
        });
        let Some(by) = by else {
            self.adjust_amount(method, None, amount);
            return None;
        };
        let mut passed = path.to_vec();
        passed.push(Passed {
            issue: by,
            positions: Positions::default(),
        });
        Some(Cover {
            issue: by,
            source: by,
            of: by,
            positions: Positions::default(),
            keep: Positions::default(),
            whole: false,
            qty: Qty::ZERO,
            delta: amount,
            prices: None,
            provisional: None,
            path: passed,
            depth: depth + 1,
            standing: Vec::new(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn q(s: &str) -> Qty {
        s.parse().unwrap()
    }
    fn p(ranges: &[(&str, &str)]) -> Positions {
        Positions(ranges.iter().map(|(a, b)| (q(a), q(b))).collect())
    }

    #[test]
    fn positions_take_intersect_remove_add() {
        let mut s = Positions::span(q("30"));
        assert_eq!(s.take_first(q("10")), p(&[("0", "10")]));
        assert_eq!(s, p(&[("10", "30")]));
        assert_eq!(s.len(), q("20"));
        assert_eq!(
            s.intersect(&p(&[("0", "15"), ("25", "40")])),
            p(&[("10", "15"), ("25", "30")])
        );
        s.remove(&p(&[("12", "14")]));
        assert_eq!(s, p(&[("10", "12"), ("14", "30")]));
        s.add(p(&[("12", "14"), ("0", "10")]));
        assert_eq!(s, Positions::span(q("30")));
        assert!(Positions::span(Qty::ZERO).is_empty());
    }

    use crate::domain::costing::state::Portion;
    use kernel::{Amount, Id};

    const FIFO: InventoryMethod = InventoryMethod::Fifo;

    fn a(s: &str) -> Amount {
        s.parse().unwrap()
    }
    fn at(day: u32) -> Moment {
        Moment::new(
            chrono::NaiveDate::from_ymd_opt(2026, 1, day).unwrap(),
            i64::from(day),
        )
    }
    /// The correction a cover of the provisional units of `source` passes on (depth 0).
    fn units_of(source: IssueRef, c: &Cover) -> CoverUnits {
        CoverUnits {
            source,
            positions: c.positions.clone(),
            whole: false,
            keep: c.keep.clone(),
            provisional: c.provisional,
            path: Vec::new(),
            depth: 0,
        }
    }
    fn by(n: u128, day: u32) -> IssueRef {
        IssueRef {
            recorder: Id::from_u128(n),
            line: 1,
            moment: at(day),
        }
    }
    /// The portions of a transfer as the receiving key gets them (as `apply_event` does: a portion
    /// with no arrival takes the moment of the transfer).
    fn arrive(to: &mut CostState, portions: Vec<Portion>, day: u32) {
        for p in portions {
            let since = p.since.or(Some(at(day)));
            to.receive(FIFO, p.since(since));
        }
    }

    #[test]
    fn a_correction_reaches_the_issues_that_took_the_units() {
        // Situation 3 of a cover: A has 10 × 30,00 and transfers 40 to B (30 beyond the stock at
        // 30,00); B sells 20: 10 on hand and 10 of the provisional ones.
        let (s, sale) = (by(1, 10), by(2, 20));
        let mut sender = CostState::default();
        sender.receive(
            FIFO,
            Portion::new(None, q("10"), a("300")).since(Some(at(1))),
        );
        let mut b = CostState::default();
        arrive(&mut b, sender.issue(FIFO, q("40"), Some(s)), 10);
        let sold: Amount = b
            .issue(FIFO, q("20"), Some(sale))
            .iter()
            .map(|p| p.amount)
            .sum();
        assert_eq!(sold, a("600"));
        assert!(b.is_taker(sale));
        // the receipt on A covers the 30 at 32,00: +60,00 for the positions [0, 30) of the transfer
        let covers = sender.receive(FIFO, Portion::new(None, q("100"), a("3200")));
        assert_eq!(
            (covers[0].delta, &covers[0].positions),
            (a("60"), &Positions::span(q("30")))
        );
        // On B, 10 of them went with the sale (20,00 to its cost), and 20 are on hand (40,00).
        let chained = b.correct(FIFO, &units_of(s, &covers[0]), covers[0].delta);
        assert_eq!(chained.len(), 1);
        assert_eq!(
            (
                chained[0].issue,
                chained[0].qty,
                chained[0].delta,
                chained[0].prices
            ),
            (sale, q("10"), a("20"), None)
        );
        assert_eq!((b.qty(), b.amount()), (q("20"), a("640")));
        // Corrected once: nothing is held any more.
        assert!(!b.is_taker(sale));
        assert!(b.layers.iter().all(|l| l.tags.is_empty()));
    }

    #[test]
    fn units_that_come_back_leave_the_issue_that_took_them() {
        // B passes the provisional units to C, and C brings them back before the correction: they
        // are on hand at B and the transfer B → C holds nothing, so the correction is counted once.
        let (s, there, back) = (by(1, 10), by(2, 11), by(3, 12));
        let mut sender = CostState::default();
        let mut b = CostState::default();
        let mut c = CostState::default();
        arrive(&mut b, sender.issue(FIFO, q("30"), Some(s)), 10);
        arrive(&mut c, b.issue(FIFO, q("30"), Some(there)), 11);
        assert!(b.is_taker(there));
        arrive(&mut b, c.issue(FIFO, q("30"), Some(back)), 12);
        assert!(!b.is_taker(there));
        let covers = sender.receive(FIFO, Portion::new(None, q("30"), a("90")));
        assert!(
            b.correct(FIFO, &units_of(s, &covers[0]), covers[0].delta)
                .is_empty()
        );
        assert_eq!((b.qty(), b.amount()), (q("30"), a("90")));
    }

    #[test]
    fn units_that_come_home_cancel_their_own_shortage() {
        // A transfers 10 it does not have (reference 3,00) to B, and B sends 4 of them back. They
        // cover 4 of the transfer's own shortage at its own provisional cost, so there is no
        // correction to route; the next receipt covers the other 6 positions.
        let (s, back) = (by(1, 10), by(2, 11));
        let mut a_key = CostState::default();
        a_key.receive(FIFO, Portion::new(None, q("1"), a("3")).since(Some(at(1))));
        a_key.issue(FIFO, q("1"), None);
        let mut b = CostState::default();
        arrive(&mut b, a_key.issue(FIFO, q("10"), Some(s)), 10);
        let home = b.issue(FIFO, q("4"), Some(back));
        let mut covers = Vec::new();
        for p in home {
            covers.extend(a_key.receive(FIFO, p.since(Some(at(11)))));
        }
        assert_eq!(covers.len(), 1);
        assert_eq!(
            (covers[0].delta, covers[0].positions.is_empty()),
            (Amount::ZERO, true)
        );
        // B's record of the transfer back holds the cancelled positions; the receipt covers the
        // remaining six, which are on hand at B.
        let covers = a_key.receive(FIFO, Portion::new(None, q("6"), a("24")));
        assert_eq!(covers[0].positions.len(), q("6"));
        assert!(
            b.correct(FIFO, &units_of(s, &covers[0]), covers[0].delta)
                .is_empty()
        );
        // 6 × 3,00 + 6 × 1,00 = 24,00
        assert_eq!((b.qty(), b.amount()), (q("6"), a("24")));
    }

    #[test]
    fn a_receipt_covers_in_order_and_its_own_units_cancel_their_positions() {
        // Average method: a sale and a transfer of 2 are taken beyond the stock of an empty key; 6
        // units come back, 0,923 of them the transfer's own provisional units (positions [ 0;
        // 0,923)). The sale (1 of 6) takes 0,154 of them; the transfer (2 of the 5 left) takes
        // 0,308 of its own, which cancel, and its correction concerns the other open positions.
        const AVG: InventoryMethod = InventoryMethod::Average;
        let (sale, t1) = (by(1, 1), by(2, 18));
        let mut key = CostState::default();
        key.issue(AVG, q("1"), Some(sale));
        key.issue(AVG, q("2"), Some(t1));
        let mut lot = Portion::new(None, q("6"), a("27.66"));
        lot.tags = vec![Tag {
            source: t1,
            positions: Positions(vec![(q("0"), q("0.923"))]),
            whole: false,
            until: None,
        }];
        let covers = key.receive(AVG, lot);
        // 27,66 / 6 = 4,61 for the sale; 2 / 5 × 23,05 = 9,22 for the transfer
        assert_eq!((covers[0].issue, covers[0].delta), (sale, a("4.61")));
        assert_eq!((covers[1].issue, covers[1].delta), (t1, a("9.22")));
        assert_eq!(covers[1].positions, p(&[("0", "0.154"), ("0.462", "2")]));
        assert!(key.is_taker(sale));
        assert_eq!(key.layers[0].tags[0].positions, p(&[("0.462", "0.923")]));
    }

    #[test]
    fn shares_of_tags_follow_the_units_taken() {
        assert_eq!(qty_share(q("10"), q("40"), q("30")), q("7.5"));
        assert_eq!(qty_share(q("40"), q("40"), q("30")), q("30"));
        let source = IssueRef {
            recorder: kernel::Id::from_u128(7),
            line: 1,
            moment: Moment::start_of(chrono::NaiveDate::from_ymd_opt(2026, 1, 10).unwrap()),
        };
        let mut tags = vec![Tag {
            source,
            positions: Positions::span(q("30")),
            whole: false,
            until: None,
        }];
        let out = take_tags(&mut tags, q("20"), q("40"));
        assert_eq!(out[0].positions, p(&[("0", "15")]));
        assert_eq!(tags[0].positions, p(&[("15", "30")]));
        add_tags(&mut tags, out);
        assert_eq!(tags[0].positions, Positions::span(q("30")));
    }
}
